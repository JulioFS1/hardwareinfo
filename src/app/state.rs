//! Estado central: recebe os eventos da coleta e atende à interface.

use std::{
    collections::{BTreeMap, HashMap},
    fs, io,
    path::PathBuf,
    time::Duration,
};

use chrono::{Local, TimeDelta, Utc};

use super::{
    data_dir,
    disk_usage::DiskUsage,
    format,
    navigation::Page,
    settings::{self, Settings},
};
use crate::{
    collectors::{self, CollectorInfo},
    core::{
        compat::CompatReport,
        metrics::{DeviceId, Metric, MetricSample, Outcome, SampleStatus, metric},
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
    pub disk: DiskUsage,
    /// Filtro da lista de aplicativos. Não é gravado.
    pub app_filter: String,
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
            disk: DiskUsage::new(notify.clone()),
            app_filter: String::new(),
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
                Event::Samples(id, samples) => self.store.apply(id, samples),
            }
        }
        self.probes.poll();
        self.disk.poll();
    }

    pub fn collectors(&self) -> impl Iterator<Item = (CollectorInfo, &Health)> {
        self.collectors
            .iter()
            .map(|info| (*info, self.health.get(info.id).unwrap_or(&Health::Starting)))
    }

    /// Intervalo de coleta, ou `None` para coletores só de inventário.
    pub fn interval(&self, info: CollectorInfo) -> Option<Duration> {
        let default = info.default_interval?;
        let chosen = self.settings.intervals.get(info.id);
        let interval = chosen.map_or(default, |s| Duration::from_secs(*s));
        Some(interval.max(info.min_interval))
    }

    /// Estado de uma leitura dinâmica, considerando sua idade.
    pub fn status(&self, sample: &MetricSample) -> SampleStatus {
        let owner = self.store.owner(&sample.device, sample.metric);
        let info = self.collectors.iter().find(|info| Some(info.id) == owner);
        match info.and_then(|info| self.interval(*info)) {
            Some(interval) => effective_status(sample, interval, Utc::now()),
            None => sample.status(),
        }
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
            if let Some(interval) = self.interval(*info) {
                self.monitor.set_interval(info.id, interval);
            }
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
        CompatReport {
            app_version: env!("CARGO_PKG_VERSION"),
            generated_at: Utc::now(),
            os: text(DeviceId::SYSTEM, metric::OS_NAME),
            cpu: text(DeviceId::CPU, metric::CPU_BRAND),
            probes: self.probes.entries(),
            collectors: self
                .collectors()
                .map(|(info, health)| (info.id, health.to_string()))
                .collect(),
            inventory: self.report_inventory(),
        }
    }

    /// Se todos os coletores já responderam, com sucesso ou não.
    pub fn collected(&self) -> bool {
        self.collectors()
            .all(|(_, health)| *health != Health::Starting)
    }

    /// Leituras em formato curto, sem identificadores nem dados de uso pessoal.
    fn report_inventory(&self) -> BTreeMap<String, BTreeMap<&'static str, String>> {
        let mut inventory: BTreeMap<String, BTreeMap<_, _>> = BTreeMap::new();
        for sample in self.store.snapshot() {
            // A carga de cada thread ocuparia dezenas de linhas sem ajudar.
            let thread_load = sample.metric == metric::CPU_USAGE && sample.device != DeviceId::CPU;
            if sample.metric.is_sensitive() || thread_load {
                continue;
            }
            let value = match sample.outcome() {
                Outcome::Missing { status, detail } => format!("[{}] {detail}", status.label()),
                Outcome::Value(_) => format::sample(sample).unwrap_or_default(),
            };
            let device = inventory.entry(sample.device.0.to_string()).or_default();
            device.insert(sample.metric.0, value);
        }
        inventory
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
