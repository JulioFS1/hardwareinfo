//! Estado central: recebe os eventos da coleta e atende à interface.

use std::{
    collections::{BTreeMap, HashMap},
    fs, io,
    path::PathBuf,
    time::{Duration, Instant},
};

use chrono::{DateTime, Local, TimeDelta, Utc};

use super::{
    alerts::{Alerts, Condition, Occurrence, Reading, Severity},
    benchmarks::Benchmarks,
    closing::Closing,
    data_dir,
    devices::Devices,
    disk_usage::DiskUsage,
    energy::EnergyUse,
    exports::{Exports, Ready},
    fingerprints::{self, Fingerprints},
    format,
    navigation::Page,
    past::Past,
    report::{Contents, Report},
    sensors,
    settings::{self, Settings},
    watch,
};
use crate::{
    collectors::{self, CollectorInfo, SensorLink, SensorRequest},
    core::{
        compat::CompatReport,
        fingerprint::Fingerprint,
        metrics::{DeviceId, Metric, MetricSample, Outcome, SampleStatus, metric},
        trial,
    },
    monitoring::{
        archive::{AlertRecord, Archive, Key, Reply, Size},
        history::{MetricStore, effective_status},
        probes::ProbeRun,
        scheduler::{Event, Health, Monitor, Notify},
    },
    platform::{self, Autostart},
};

pub struct AppState {
    pub page: Page,
    pub settings: Settings,
    pub store: MetricStore,
    pub probes: ProbeRun,
    pub disk: DiskUsage,
    pub devices: Devices,
    /// Aplicativo que o usuário pediu para fechar.
    pub closing: Closing,
    pub alerts: Alerts,
    /// Aba aberta na página de sensores.
    pub showing_alerts: bool,
    /// O aviso de risco do modo seguro está aberto.
    pub confirming_trial: bool,
    /// Filtro da lista de aplicativos. Não é gravado.
    pub app_filter: String,
    /// Aviso da última ação, exibido no cabeçalho.
    pub notice: Option<String>,
    pub fingerprints: Fingerprints,
    pub exports: Exports,
    /// Período exibido na página de monitoramento.
    pub past: Past,
    pub energy: EnergyUse,
    pub benchmarks: Benchmarks,
    /// Histórico em disco, ou `None` se está desligado ou falhou.
    pub archive: Option<Archive>,
    pub archive_size: Size,
    pub archive_error: Option<String>,
    pub autostart: Autostart,
    /// Até quando os avisos do Windows ficam calados.
    pub silenced_until: Option<DateTime<Utc>>,
    /// Avisos ainda não entregues ao Windows.
    toasts: Vec<Toast>,
    fingerprint_at: Option<Instant>,
    collectors: Vec<CollectorInfo>,
    health: HashMap<&'static str, Health>,
    monitor: Monitor,
    sensors: SensorLink,
    /// Pedidos de autorização para ler os sensores internos.
    sensor_attempts: u32,
    paused: bool,
    notify: Notify,
    settings_path: Option<PathBuf>,
}

/// Aviso para mostrar fora da janela.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Toast {
    pub title: String,
    pub text: String,
    pub urgent: bool,
}

/// Opção com que o aplicativo abre junto com o Windows, só com o ícone.
pub const MINIMIZED_FLAG: &str = "--minimizado";

/// Espera antes de tentar de novo uma assinatura com leituras que falharam.
const FINGERPRINT_RETRY: Duration = Duration::from_secs(60);

impl AppState {
    /// Não grava nada além das preferências até [`Self::open_files`].
    pub fn new(notify: Notify) -> Self {
        let settings_path = settings::default_path();
        let settings = settings_path
            .as_deref()
            .map(settings::load)
            .unwrap_or_default();
        let sensors = SensorLink::default();
        sensors.set(sensor_request(&settings, 0));
        let collectors = collectors::all(sensors.clone());
        let infos = collectors.iter().map(|c| c.info()).collect();
        Self {
            page: Page::default(),
            store: MetricStore::new(retention(&settings)),
            probes: ProbeRun::start(platform::probes(), notify.clone()),
            disk: DiskUsage::new(notify.clone()),
            devices: Devices::new(notify.clone()),
            closing: Closing::new(notify.clone()),
            alerts: Alerts::default(),
            showing_alerts: false,
            confirming_trial: false,
            app_filter: String::new(),
            notice: None,
            fingerprints: Fingerprints::default(),
            exports: Exports::new(notify.clone()),
            past: Past::default(),
            energy: EnergyUse::default(),
            benchmarks: Benchmarks::new(notify.clone()),
            archive: None,
            archive_size: Size::default(),
            archive_error: None,
            autostart: Autostart::Unsupported,
            silenced_until: None,
            toasts: Vec::new(),
            fingerprint_at: None,
            collectors: infos,
            health: HashMap::new(),
            monitor: Monitor::start(collectors, &settings.interval_map(), notify.clone()),
            sensors,
            sensor_attempts: 0,
            paused: false,
            notify,
            settings_path,
            settings,
        }
    }

    /// Abre o que fica guardado entre uma sessão e outra.
    pub fn open_files(&mut self) {
        self.fingerprints = Fingerprints::open(data_dir().map(|dir| dir.join("assinaturas")));
        self.benchmarks
            .open(data_dir().map(|dir| dir.join("desempenho.json")));
        self.open_archive();
        self.autostart = platform::autostart();
        // O programa pode ter mudado de pasta ou de nome desde que foi ligado.
        if let Autostart::On { command } = &self.autostart
            && startup_command().is_some_and(|current| current != *command)
        {
            self.set_autostart(true);
        }
    }

    fn open_archive(&mut self) {
        self.archive_error = None;
        // Fecha o anterior antes, para não haver dois no mesmo arquivo.
        self.archive = None;
        self.archive = data_dir()
            .filter(|_| self.settings.archive_days > 0)
            .map(|dir| {
                let keep = TimeDelta::days(self.settings.archive_days.into());
                Archive::start(dir.join("historico.db"), keep, self.notify.clone())
            });
        self.past.forget();
        self.energy = EnergyUse::default();
    }

    pub fn clear_archive(&mut self) {
        if let Some(archive) = &mut self.archive {
            archive.clear();
        }
        self.alerts.clear_ended();
        self.past.forget();
        self.energy = EnergyUse::default();
    }

    pub fn clear_alerts(&mut self) {
        self.alerts.clear_ended();
        if let Some(archive) = &self.archive {
            archive.forget_alerts();
            for occurrence in self.alerts.active() {
                save_alert(archive, occurrence);
            }
        }
    }

    pub fn set_autostart(&mut self, on: bool) {
        let command = startup_command().filter(|_| on);
        if let Err(error) = platform::set_autostart(command.as_deref()) {
            self.notice = Some(format!("O Windows não aceitou a mudança: {error}"));
        }
        self.autostart = platform::autostart();
    }

    /// Resumo para a dica do ícone na bandeja, em até 127 letras.
    pub fn tray_tip(&self) -> String {
        if self.paused {
            return "Hardware Monitor, monitoramento pausado".into();
        }
        let readings = [
            ("CPU", DeviceId::CPU, metric::CPU_USAGE),
            ("RAM", DeviceId::MEMORY, metric::MEM_USAGE),
            ("GPU", DeviceId::numbered("gpu", 0), metric::GPU_USAGE),
            ("GPU", DeviceId::numbered("gpu", 0), metric::GPU_TEMPERATURE),
        ];
        let mut tip = String::from("Hardware Monitor");
        for (name, device, metric) in readings {
            let sample = self.store.latest(&device, metric);
            let current = sample.filter(|s| self.status(s) == SampleStatus::Available);
            if let Some(number) = current.and_then(MetricSample::number) {
                let unit = if metric == metric::GPU_TEMPERATURE {
                    "°C"
                } else {
                    "%"
                };
                tip += &format!("\n{name} {number:.0} {unit}");
            }
        }
        match self.alerts.active().count() {
            0 => {}
            1 => tip += "\n1 alerta ativo",
            count => tip += &format!("\n{count} alertas ativos"),
        }
        tip
    }

    pub fn take_toasts(&mut self) -> Vec<Toast> {
        std::mem::take(&mut self.toasts)
    }

    pub fn is_silenced(&self) -> bool {
        self.silenced_until.is_some_and(|until| Utc::now() < until)
    }

    /// Aplica o que chegou das threads de coleta. Nunca bloqueia.
    pub fn poll(&mut self) {
        let events: Vec<_> = self.monitor.try_events().collect();
        for event in events {
            match event {
                Event::Health(id, health) => {
                    self.health.insert(id, health);
                }
                Event::Inventory(samples) => {
                    samples
                        .into_iter()
                        .for_each(|s| self.store.insert_inventory(s));
                }
                Event::Samples(id, samples) => self.receive(id, samples),
            }
        }
        trial::tick();
        self.probes.poll();
        self.disk.poll();
        self.devices.poll();
        self.closing.poll();
        let mut alerts = std::mem::take(&mut self.alerts);
        alerts.update(&self.settings.alerts, |condition| self.reading(condition));
        let changed = alerts.take_changed();
        self.alerts = alerts;
        self.poll_archive();
        for occurrence in changed {
            self.alert_changed(&occurrence);
        }
        self.past.poll(self.archive.as_ref());
        self.energy
            .poll(self.archive.as_ref(), self.page == Page::Power);
        self.benchmarks.poll();
        self.poll_fingerprint();
        if let Some(ready) = self.exports.poll(self.archive.as_ref()) {
            self.export(ready);
        }
    }

    fn receive(&mut self, collector: &'static str, samples: Vec<MetricSample>) {
        let archived: Vec<_> = samples
            .iter()
            .filter(|s| self.archive.is_some() && watch::is_archived(&s.device, s.metric))
            .cloned()
            .collect();
        self.store.apply(collector, samples);
        let Some(archive) = &mut self.archive else {
            return;
        };
        for sample in archived {
            let key = Key {
                device: sample.device.0.to_string(),
                metric: sample.metric.0.to_owned(),
                name: watch::archive_name(&self.store, &sample.device),
            };
            archive.add(key, &sample);
        }
    }

    fn poll_archive(&mut self) {
        let Some(archive) = &self.archive else {
            return;
        };
        let replies: Vec<_> = archive.try_replies().collect();
        for reply in replies {
            match reply {
                Reply::Size(size) => self.archive_size = size,
                Reply::Alerts(records) => {
                    let saved = records.iter();
                    let saved = saved.filter_map(|r| serde_json::from_str(&r.json).ok());
                    self.alerts.restore(saved);
                }
                Reply::Failed(error) => {
                    self.archive_error = Some(error);
                    self.archive = None;
                }
            }
        }
    }

    fn alert_changed(&mut self, occurrence: &Occurrence) {
        if let Some(archive) = &self.archive {
            save_alert(archive, occurrence);
        }
        let wanted = self.settings.notifications && occurrence.rule.notify;
        if occurrence.is_active() && wanted && !self.is_silenced() {
            let value = format::number(occurrence.worst, occurrence.unit);
            let limit = format::number(occurrence.rule.limit, occurrence.unit);
            let direction = occurrence.rule.direction.label().to_lowercase();
            self.toasts.push(Toast {
                title: format!("{}: {value}", occurrence.title),
                text: format!(
                    "{}. O limite é {direction} {limit}.",
                    occurrence.rule.severity.label()
                ),
                urgent: occurrence.rule.severity >= Severity::High,
            });
        }
    }

    /// Calcula a assinatura quando tudo já foi lido e, se faltou algo, tenta de
    /// novo de tempos em tempos.
    fn poll_fingerprint(&mut self) {
        let is_done = |f: &Fingerprint| f.is_complete();
        if self.fingerprints.current.as_ref().is_some_and(is_done)
            || self
                .fingerprint_at
                .is_some_and(|at| at.elapsed() < FINGERPRINT_RETRY)
            || self.devices.inventory.is_none()
            || !self.collected()
        {
            return;
        }
        self.refresh_fingerprint();
    }

    pub fn refresh_fingerprint(&mut self) {
        self.fingerprint_at = Some(Instant::now());
        let inventory = self.devices.inventory.as_ref();
        let inventory = inventory.and_then(|inventory| inventory.as_ref().ok());
        let fingerprint = fingerprints::build(&self.store, inventory);
        match self.fingerprints.update(fingerprint) {
            Ok(false) => {}
            Ok(true) => self.toasts.push(Toast {
                title: "A configuração do computador mudou".into(),
                text: "Veja o que mudou na página Assinatura.".into(),
                urgent: false,
            }),
            Err(error) => {
                tracing::warn!(%error, "assinatura não guardada");
                self.notice = Some(format!("Assinatura não guardada: {error}"));
            }
        }
    }

    fn export(&mut self, ready: Ready) {
        let current = self.fingerprints.current.as_ref();
        match ready {
            Ready::Report(options, path, history) => {
                let inventory = self.devices.inventory.as_ref();
                let contents = Contents {
                    store: &self.store,
                    inventory: inventory.and_then(|inventory| inventory.as_ref().ok()),
                    fingerprint: current,
                    history: history.as_ref(),
                };
                let report = Report::new(&contents, &options.parts, options.sanitized);
                let text = report.write(options.format);
                let result = text.and_then(|t| fs::write(&path, t).map_err(|e| e.to_string()));
                self.exports.finish(&path, result);
            }
            Ready::SaveFingerprint(path) => {
                let result = current
                    .ok_or_else(|| "a assinatura ainda não foi calculada".to_owned())
                    .and_then(|f| fingerprints::write(&path, f).map_err(|e| e.to_string()));
                self.exports.finish(&path, result);
            }
            Ready::OpenFingerprint(path) => {
                if let Err(error) = self.fingerprints.import(&path) {
                    self.exports.finish(&path, Err(error));
                }
            }
        }
    }

    /// Leitura atual de uma condição. Dados antigos não contam.
    fn reading(&self, rule: &Condition) -> Option<Reading> {
        let metric = sensors::named(&rule.metric)?;
        let device = DeviceId(rule.device.clone().into());
        let sample = self.store.latest(&device, metric)?;
        let current = self.status(sample) == SampleStatus::Available;
        let sensors = || sensors::all(&self.store).into_iter();
        Some(Reading {
            value: sample.number().filter(|_| current)?,
            unit: sample.unit,
            at: sample.timestamp,
            title: sensors()
                .find(|s| s.device == device && s.metric == metric)
                .map_or_else(
                    || watch::device_name(&self.store, &device),
                    |s| s.title(&self.store),
                ),
        })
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

    /// Situação do modo seguro, se ele está ligado.
    pub fn safe_mode(&self) -> Option<trial::Summary> {
        trial::summary()
    }

    /// Testa as leituras que faltam, ou outra vez as que travaram.
    pub fn start_trial(&mut self, first: bool) {
        if first {
            trial::consent();
        } else {
            trial::retry();
        }
        self.restart_probes();
    }

    pub fn restart_probes(&mut self) {
        self.probes = ProbeRun::start(platform::probes(), self.notify.clone());
    }

    /// Aplica e grava novas preferências.
    /// Libera um novo pedido de autorização para os sensores internos.
    pub fn retry_sensors(&mut self) {
        self.sensor_attempts += 1;
        self.sensors
            .set(sensor_request(&self.settings, self.sensor_attempts));
    }

    /// A janela apareceu. Um pedido do Windows não surpreende mais a pessoa.
    pub fn window_shown(&mut self) {
        if self.sensor_attempts == 0 {
            self.retry_sensors();
        }
    }

    pub fn update_settings(&mut self, settings: Settings) {
        if settings == self.settings {
            return;
        }
        let archive_days = std::mem::replace(&mut self.settings, settings).archive_days;
        match (archive_days, self.settings.archive_days, &self.archive) {
            (before, now, _) if before == now => {}
            (_, days @ 1.., Some(archive)) => archive.keep(TimeDelta::days(days.into())),
            _ => self.open_archive(),
        }
        self.store.set_retention(retention(&self.settings));
        self.sensors
            .set(sensor_request(&self.settings, self.sensor_attempts));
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

fn save_alert(archive: &Archive, occurrence: &Occurrence) {
    match serde_json::to_string(occurrence) {
        Ok(json) => archive.save_alert(AlertRecord {
            started: occurrence.started,
            rule: occurrence.rule.id,
            json,
        }),
        Err(error) => tracing::warn!(%error, "alerta não gravado"),
    }
}

/// Comando gravado para abrir este programa com o Windows.
fn startup_command() -> Option<String> {
    let program = std::env::current_exe().ok()?;
    Some(format!("\"{}\" {MINIMIZED_FLAG}", program.display()))
}

fn sensor_request(settings: &Settings, attempt: u32) -> SensorRequest {
    SensorRequest {
        source: settings.external.source,
        port: settings.external.port,
        attempt,
    }
}

fn retention(settings: &Settings) -> TimeDelta {
    TimeDelta::minutes(i64::from(settings.history_minutes))
}
