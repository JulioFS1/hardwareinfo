//! Estado central: recebe os eventos da coleta e atende à interface.

use std::{collections::HashMap, fs, io, path::PathBuf, time::Duration};

use chrono::{Local, TimeDelta, Utc};

use super::{
    data_dir, format,
    navigation::Page,
    settings::{self, Settings},
};
use crate::{
    collectors::{self, CollectorInfo},
    core::{
        compat::CompatReport,
        metrics::{DeviceId, Metric, MetricSample, SampleStatus, metric},
    },
    monitoring::{
        history::{MetricStore, effective_status},
        probes::ProbeRun,
        scheduler::{Event, Health, Monitor, Notify},
    },
    platform,
};

pub struct AppState {
    pub page: Page,
    pub settings: Settings,
    pub store: MetricStore,
    pub probes: ProbeRun,
    /// Aviso da última ação, exibido no cabeçalho.
    pub notice: Option<String>,
    collectors: Vec<CollectorInfo>,
    health: HashMap<&'static str, Health>,
    monitor: Monitor,
    paused: bool,
    notify: Notify,
    settings_path: Option<PathBuf>,
}

impl AppState {
    pub fn new(notify: Notify) -> Self {
        let settings_path = settings::default_path();
        let settings = settings_path
            .as_deref()
            .map(settings::load)
            .unwrap_or_default();
        let collectors = collectors::all();
        let infos = collectors.iter().map(|c| c.info()).collect();
        Self {
            page: Page::default(),
            store: MetricStore::new(retention(&settings)),
            probes: ProbeRun::start(platform::probes(), notify.clone()),
            notice: None,
            collectors: infos,
            health: HashMap::new(),
            monitor: Monitor::start(collectors, &settings.interval_map(), notify.clone()),
            paused: false,
            notify,
            settings_path,
            settings,
        }
    }

    /// Aplica o que chegou das threads de coleta. Nunca bloqueia.
    pub fn poll(&mut self) {
        for event in self.monitor.try_events() {
            match event {
                Event::Health(id, health) => {
                    self.health.insert(id, health);
                }
                Event::Inventory(samples) => {
                    samples
                        .into_iter()
                        .for_each(|s| self.store.insert_inventory(s));
                }
                Event::Samples(samples) => {
                    samples.into_iter().for_each(|s| self.store.push(s));
                }
            }
        }
        self.probes.poll();
    }

    pub fn collectors(&self) -> impl Iterator<Item = (CollectorInfo, &Health)> {
        self.collectors
            .iter()
            .map(|info| (*info, self.health.get(info.id).unwrap_or(&Health::Starting)))
    }

    pub fn interval(&self, info: CollectorInfo) -> Duration {
        let chosen = self.settings.intervals.get(info.id);
        chosen
            .map_or(info.default_interval, |s| Duration::from_secs(*s))
            .max(info.min_interval)
    }

    /// Estado de uma leitura dinâmica, considerando sua idade.
    pub fn status(&self, collector: &str, sample: &MetricSample) -> SampleStatus {
        let info = self.collectors.iter().find(|info| info.id == collector);
        let interval = info.map_or(Duration::from_secs(1), |info| self.interval(*info));
        effective_status(sample, interval, Utc::now())
    }

    pub fn text(&self, device: &DeviceId, name: Metric) -> Option<String> {
        format::sample(self.store.latest(device, name)?)
    }

    pub fn paused(&self) -> bool {
        self.paused
    }

    pub fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
        self.monitor.set_paused(paused);
    }

    pub fn restart_probes(&mut self) {
        self.probes = ProbeRun::start(platform::probes(), self.notify.clone());
    }

    /// Aplica e grava novas preferências.
    pub fn update_settings(&mut self, settings: Settings) {
        if settings == self.settings {
            return;
        }
        self.settings = settings;
        self.store.set_retention(retention(&self.settings));
        for info in &self.collectors {
            self.monitor.set_interval(info.id, self.interval(*info));
        }
        let Some(path) = &self.settings_path else {
            return;
        };
        if let Err(error) = settings::save(path, &self.settings) {
            tracing::warn!(%error, "não foi possível gravar as configurações");
            self.notice = Some(format!("Configurações não gravadas: {error}"));
        }
    }

    pub fn compat_report(&self) -> CompatReport {
        let text = |device, name| {
            let missing = || "não identificado".into();
            self.text(&device, name).unwrap_or_else(missing)
        };
        self.probes.report(
            text(DeviceId::SYSTEM, metric::OS_NAME),
            text(DeviceId::CPU, metric::CPU_BRAND),
        )
    }

    pub fn save_compat_report(&self) -> io::Result<PathBuf> {
        let dir = data_dir()
            .ok_or_else(|| io::Error::other("pasta do usuário inacessível"))?
            .join("relatorios");
        fs::create_dir_all(&dir)?;
        let name = Local::now().format("diagnostico-%Y%m%d-%H%M%S.json");
        let path = dir.join(name.to_string());
        fs::write(&path, serde_json::to_string_pretty(&self.compat_report())?)?;
        Ok(path)
    }
}

fn retention(settings: &Settings) -> TimeDelta {
    TimeDelta::minutes(i64::from(settings.history_minutes))
}
