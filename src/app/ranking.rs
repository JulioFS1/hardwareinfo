//! Aplicativos que mais usam cada recurso, com o filtro do usuário.

use serde::{Deserialize, Serialize};

use crate::{
    collectors::PROCESS_PREFIX,
    core::metrics::{DeviceId, Metric, MetricSample, metric},
    monitoring::history::MetricStore,
};

pub const ROW_CHOICES: [usize; 3] = [5, 10, 20];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Resource {
    Cpu,
    Memory,
    Gpu,
    Vram,
}

impl Resource {
    pub const ALL: [Self; 4] = [Self::Cpu, Self::Memory, Self::Gpu, Self::Vram];

    pub fn label(self) -> &'static str {
        match self {
            Self::Cpu => "CPU",
            Self::Memory => "RAM",
            Self::Gpu => "GPU",
            Self::Vram => "VRAM",
        }
    }

    /// Uso do recurso por um aplicativo.
    pub fn per_app(self) -> Metric {
        match self {
            Self::Cpu => metric::PROCESS_CPU,
            Self::Memory => metric::PROCESS_MEMORY,
            Self::Gpu => metric::PROCESS_GPU,
            Self::Vram => metric::PROCESS_VRAM,
        }
    }

    /// Uso do computador inteiro, em percentual. Na GPU, o da primeira placa.
    pub fn total(self) -> (DeviceId, Metric) {
        let gpu = DeviceId::numbered("gpu", 0);
        match self {
            Self::Cpu => (DeviceId::CPU, metric::CPU_USAGE),
            Self::Memory => (DeviceId::MEMORY, metric::MEM_USAGE),
            Self::Gpu => (gpu, metric::GPU_USAGE),
            Self::Vram => (gpu, metric::GPU_VRAM_USAGE),
        }
    }

    /// Quanto do uso de um aplicativo corresponde a 100 %.
    pub fn capacity(self, store: &MetricStore) -> Option<f64> {
        let bytes = |device, name| store.latest(&device, name)?.number();
        match self {
            Self::Cpu | Self::Gpu => Some(100.0),
            Self::Memory => bytes(DeviceId::MEMORY, metric::MEM_TOTAL),
            Self::Vram => bytes(DeviceId::numbered("gpu", 0), metric::GPU_DEDICATED),
        }
    }
}

/// Preferências da lista de aplicativos.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppsView {
    pub resources: Vec<Resource>,
    pub rows: usize,
    pub hide_system: bool,
}

impl Default for AppsView {
    fn default() -> Self {
        Self {
            resources: Resource::ALL.to_vec(),
            rows: ROW_CHOICES[0],
            hide_system: false,
        }
    }
}

/// Texto de filtro, com termos separados por vírgula. Um termo mostra os
/// aplicativos que o contêm; com um hífen antes, esconde.
#[derive(Debug, Default, PartialEq)]
struct Filter {
    show: Vec<String>,
    hide: Vec<String>,
}

impl Filter {
    fn parse(text: &str) -> Self {
        let mut filter = Self::default();
        for term in text.split(',').map(|t| t.trim().to_lowercase()) {
            let (list, term) = match term.strip_prefix('-') {
                Some(rest) => (&mut filter.hide, rest.trim().to_owned()),
                None => (&mut filter.show, term),
            };
            if !term.is_empty() {
                list.push(term);
            }
        }
        filter
    }

    fn accepts(&self, name: &str) -> bool {
        let name = name.to_lowercase();
        let has = |list: &[String]| list.iter().any(|term| name.contains(term));
        (self.show.is_empty() || has(&self.show)) && !has(&self.hide)
    }
}

/// Aplicativo aberto que passou pelo filtro.
#[derive(Debug, Clone, PartialEq)]
pub struct App {
    pub device: DeviceId,
    pub name: String,
}

pub fn filtered(store: &MetricStore, text: &str, hide_system: bool) -> Vec<App> {
    let filter = Filter::parse(text);
    let read = |device: &DeviceId, name| {
        let sample = store.latest(device, name)?;
        super::format::sample(sample)
    };
    let apps = store.devices(PROCESS_PREFIX).into_iter();
    apps.filter_map(|device| {
        let name = read(&device, metric::PROCESS_NAME)?;
        let is_system = read(&device, metric::PROCESS_SYSTEM).as_deref() == Some("Sim");
        let keep = filter.accepts(&name) && !(hide_system && is_system);
        keep.then_some(App { device, name })
    })
    .collect()
}

/// Do que mais usa para o que menos usa. Quem não usa o recurso fica de fora.
pub fn ranked<'a>(
    store: &'a MetricStore,
    apps: &'a [App],
    resource: Resource,
) -> Vec<(&'a App, &'a MetricSample)> {
    let mut rows: Vec<_> = apps
        .iter()
        .filter_map(|app| {
            let sample = store.latest(&app.device, resource.per_app())?;
            let value = sample.number().filter(|value| *value > 0.0)?;
            Some((app, sample, value))
        })
        .collect();
    rows.sort_by(|a, b| b.2.total_cmp(&a.2).then_with(|| a.0.name.cmp(&b.0.name)));
    rows.into_iter()
        .map(|(app, sample, _)| (app, sample))
        .collect()
}

#[cfg(test)]
mod tests {
    use chrono::TimeDelta;

    use super::*;
    use crate::core::metrics::{Origin, Source, Unit, Value};

    #[test]
    fn filter_shows_and_hides_by_name() {
        let filter = Filter::parse("google chrome, Discord, -helper,, - ");
        assert!(filter.accepts("Google Chrome"));
        assert!(filter.accepts("discord"));
        assert!(!filter.accepts("Discord Helper"));
        assert!(!filter.accepts("Firefox"));
        assert!(Filter::parse("-chrome").accepts("Firefox"));
        assert!(Filter::parse("  ").accepts("Firefox"));
    }

    #[test]
    fn ranking_follows_usage_and_respects_the_filter() {
        let mut samples = Vec::new();
        let mut add = |index: usize, name: &str, system: &str, cpu: f64| {
            let values: [(Metric, Value); 3] = [
                (metric::PROCESS_NAME, name.into()),
                (metric::PROCESS_SYSTEM, system.into()),
                (metric::PROCESS_CPU, cpu.into()),
            ];
            samples.extend(values.map(|(name, value)| {
                let device = DeviceId::numbered(PROCESS_PREFIX, index);
                let source = Source::OperatingSystem;
                MetricSample::new(device, name, Unit::None, source, Origin::Measured, value)
            }));
        };
        add(0, "Editor", "Não", 3.0);
        add(1, "Serviço", "Sim", 9.0);
        add(2, "Jogo", "Não", 40.0);
        add(3, "Parado", "Não", 0.0);
        let mut store = MetricStore::new(TimeDelta::minutes(1));
        store.apply("processes", samples);

        let names = |text: &str, hide_system| {
            let apps = filtered(&store, text, hide_system);
            let rows = ranked(&store, &apps, Resource::Cpu);
            let names = rows.iter().map(|(app, _)| app.name.clone());
            names.collect::<Vec<_>>()
        };
        assert_eq!(names("", false), ["Jogo", "Serviço", "Editor"]);
        assert_eq!(names("-jogo", true), ["Editor"]);
    }
}
