//! Indicadores que podem ser acompanhados na página de monitoramento.

use std::borrow::Cow;

use serde::{Deserialize, Serialize};

use crate::{
    app::format,
    collectors::EXTERNAL_PREFIX,
    core::metrics::{DeviceId, Metric, metric},
    monitoring::history::MetricStore,
};

/// Métricas com gráfico, na ordem em que são oferecidas.
const CATALOG: &[(Metric, &str)] = &[
    (metric::CPU_USAGE, "Uso"),
    (metric::CPU_CLOCK, "Clock médio"),
    (metric::CPU_CLOCK_HIGHEST, "Clock mais alto"),
    (metric::CPU_TEMPERATURE, "Temperatura"),
    (metric::CPU_POWER, "Consumo"),
    (metric::CPU_CORES_POWER, "Consumo dos núcleos"),
    (metric::CPU_PERFORMANCE_LIMIT, "Desempenho permitido"),
    (metric::MEM_USAGE, "Uso"),
    (metric::MEM_USED, "Em utilização"),
    (metric::MEM_COMMITTED, "Confirmada"),
    (metric::GPU_USAGE, "Uso"),
    (metric::GPU_CLOCK, "Clock"),
    (metric::GPU_MEMORY_CLOCK, "Clock da memória"),
    (metric::GPU_TEMPERATURE, "Temperatura"),
    (metric::GPU_POWER, "Consumo"),
    (metric::GPU_VRAM_USED, "VRAM em uso"),
    (metric::FAN_PERCENT, "Velocidade"),
    (metric::FAN_RPM, "Rotação"),
    (metric::DRIVE_READ_RATE, "Leitura"),
    (metric::DRIVE_WRITE_RATE, "Gravação"),
    (metric::DRIVE_ACTIVE, "Tempo ativo"),
    (metric::DRIVE_TEMPERATURE, "Temperatura"),
    (metric::NET_DOWN, "Download"),
    (metric::NET_UP, "Upload"),
    (metric::EXTERNAL_TEMPERATURE, "Temperatura"),
    (metric::BATTERY_CHARGE, "Carga"),
    (metric::BATTERY_RATE, "Potência"),
];

/// Indicador guardado no histórico em disco. O de cada thread fica de fora, para
/// o arquivo não crescer demais.
pub fn is_archived(device: &DeviceId, metric: Metric) -> bool {
    !device.0.contains("/thread") && CATALOG.iter().any(|(known, _)| *known == metric)
}

/// Nome de um componente para gravar. Não usa os que a pessoa escolheu.
pub fn archive_name(store: &MetricStore, device: &DeviceId) -> String {
    let description = store.latest(device, metric::NET_DESCRIPTION);
    let description = description.and_then(format::sample);
    description.unwrap_or_else(|| device_name(store, device))
}

/// Métrica com esse nome, se ela tem gráfico.
pub fn named(name: &str) -> Option<Metric> {
    Some(CATALOG[position(name)?].0)
}

/// Lugar do indicador na lista, que segue a ordem dos componentes.
pub fn position(metric: &str) -> Option<usize> {
    CATALOG.iter().position(|(known, _)| known.0 == metric)
}

/// Nome do indicador na lista.
pub fn label(metric: &str) -> Option<&'static str> {
    Some(CATALOG[position(metric)?].1)
}

/// Indicador escolhido, na forma em que é gravado nas configurações.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Watch {
    pub device: String,
    pub metric: String,
}

impl Watch {
    pub fn new(device: &DeviceId, metric: Metric) -> Self {
        Self {
            device: device.0.to_string(),
            metric: metric.0.to_owned(),
        }
    }

    /// Escolha inicial.
    pub fn defaults() -> Vec<Self> {
        let gpu = DeviceId::numbered("gpu", 0);
        vec![
            Self::new(&DeviceId::CPU, metric::CPU_USAGE),
            Self::new(&DeviceId::CPU, metric::CPU_CLOCK),
            Self::new(&gpu, metric::GPU_USAGE),
            Self::new(&gpu, metric::GPU_TEMPERATURE),
            Self::new(&DeviceId::MEMORY, metric::MEM_USAGE),
            Self::new(&gpu, metric::GPU_POWER),
        ]
    }
}

pub struct Indicator {
    pub device: DeviceId,
    pub metric: Metric,
    pub label: Cow<'static, str>,
}

/// Indicadores de um componente.
pub struct Group {
    pub name: String,
    pub indicators: Vec<Indicator>,
}

/// O que esta máquina oferece agora, agrupado por componente. Indicadores sem
/// nenhuma leitura válida no histórico ficam de fora.
pub fn available(store: &MetricStore) -> Vec<Group> {
    let mut devices = vec![DeviceId::CPU, DeviceId::MEMORY];
    for gpu in store.devices("gpu") {
        let fans = store.devices(&gpu.child("fan").0);
        devices.push(gpu);
        devices.extend(fans);
    }
    for prefix in ["storage", "net", "battery"] {
        devices.extend(store.devices(prefix));
    }
    let group = |device: DeviceId| {
        let measured = |metric| store.stats(&device, metric).is_some();
        let indicators: Vec<_> = CATALOG
            .iter()
            .filter(|(metric, _)| measured(*metric))
            .map(|(metric, label)| Indicator {
                device: device.clone(),
                metric: *metric,
                label: Cow::Borrowed(label),
            })
            .collect();
        (!indicators.is_empty()).then(|| Group {
            name: device_name(store, &device),
            indicators,
        })
    };
    let mut groups: Vec<_> = devices.into_iter().filter_map(group).collect();
    add_external(store, &mut groups);
    groups
}

/// Sensores lidos por outro programa, juntos por componente.
fn add_external(store: &MetricStore, groups: &mut Vec<Group>) {
    for device in store.devices(EXTERNAL_PREFIX) {
        let Some((part, name)) = external_name(store, &device) else {
            continue;
        };
        let metrics = [metric::EXTERNAL_TEMPERATURE, metric::FAN_RPM];
        let measured = |metric: &Metric| store.stats(&device, *metric).is_some();
        let Some(metric) = metrics.into_iter().find(measured) else {
            continue;
        };
        let indicator = Indicator {
            metric,
            label: name.into(),
            device,
        };
        match groups.iter_mut().find(|group| group.name == part) {
            Some(group) => group.indicators.push(indicator),
            None => groups.push(Group {
                name: part,
                indicators: vec![indicator],
            }),
        }
    }
}

/// Componente e nome de um sensor lido por outro programa.
pub fn external_name(store: &MetricStore, device: &DeviceId) -> Option<(String, String)> {
    let text = |metric| store.latest(device, metric).and_then(format::sample);
    Some((text(metric::EXTERNAL_PART)?, text(metric::EXTERNAL_NAME)?))
}

/// Nome curto de um componente para listas e títulos.
pub fn device_name(store: &MetricStore, device: &DeviceId) -> String {
    let text = |device: &DeviceId, metric| store.latest(device, metric).and_then(format::sample);
    if *device == DeviceId::CPU {
        return "Processador".into();
    }
    if *device == DeviceId::MEMORY {
        return "Memória".into();
    }
    if *device == DeviceId::BOARD {
        return "Placa-mãe".into();
    }
    if let Some((part, name)) = external_name(store, device) {
        return format!("{part}, {name}");
    }
    if let Some(name) = text(device, metric::ZONE_NAME) {
        return format!("Zona térmica {name}");
    }
    if let Some((gpu, fan)) = device.0.split_once("/fan") {
        let gpu = device_name(store, &DeviceId::numbered(gpu, ""));
        let number = fan
            .parse::<u32>()
            .map_or(fan.to_owned(), |n| (n + 1).to_string());
        return format!("Ventoinha {number}, {gpu}");
    }
    [
        metric::GPU_NAME,
        metric::DRIVE_MODEL,
        metric::VOLUME_NAME,
        metric::NET_NAME,
    ]
    .into_iter()
    .find_map(|name| text(device, name))
    .unwrap_or_else(|| match device.0.strip_prefix("battery") {
        Some(_) => "Bateria".into(),
        None => device.0.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use chrono::TimeDelta;

    use super::*;
    use crate::core::{
        error::CollectorError,
        metrics::{MetricSample, Origin, Source, Unit, Value},
    };

    #[test]
    fn only_indicators_with_readings_are_offered() {
        let gpu = DeviceId::numbered("gpu", 0);
        let sample = |device: &DeviceId, metric, value| {
            let (source, origin) = (Source::GpuDriver, Origin::Measured);
            MetricSample::from_result(device.clone(), metric, Unit::None, source, origin, value)
        };
        let missing = Err(CollectorError::Unsupported("sem sensor".into()));
        let mut store = MetricStore::new(TimeDelta::minutes(1));
        let fan = gpu.child("fan0");
        store.apply(
            "gpu",
            vec![
                sample(&gpu, metric::GPU_USAGE, Ok(0.0)),
                sample(&gpu, metric::GPU_TEMPERATURE, missing),
                sample(&fan, metric::FAN_PERCENT, Ok(30.0)),
            ],
        );
        let groups = available(&store);
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].indicators.len(), 1);
        assert_eq!(groups[1].name, "Ventoinha 1, gpu0");
    }

    #[test]
    fn external_sensors_join_the_component_they_measure() {
        let (source, origin) = (Source::LibreHardwareMonitor, Origin::Measured);
        let sample = |device: &DeviceId, metric, value: Value| {
            MetricSample::new(device.clone(), metric, Unit::None, source, origin, value)
        };
        let core = DeviceId::numbered(EXTERNAL_PREFIX, "a");
        let fan = DeviceId::numbered(EXTERNAL_PREFIX, "b");
        let mut store = MetricStore::new(TimeDelta::minutes(1));
        store.apply(
            "external",
            vec![
                sample(&DeviceId::CPU, metric::CPU_TEMPERATURE, 60.0.into()),
                sample(&core, metric::EXTERNAL_PART, "Processador".into()),
                sample(&core, metric::EXTERNAL_NAME, "P-Core #1".into()),
                sample(&core, metric::EXTERNAL_TEMPERATURE, 55.0.into()),
                sample(&fan, metric::EXTERNAL_PART, "Placa-mãe".into()),
                sample(&fan, metric::EXTERNAL_NAME, "Fan #1".into()),
                sample(&fan, metric::FAN_RPM, 900.0.into()),
            ],
        );
        let groups = available(&store);
        let labels = |group: &Group| -> Vec<_> {
            group
                .indicators
                .iter()
                .map(|i| i.label.to_string())
                .collect()
        };
        assert_eq!(groups.len(), 2);
        assert_eq!(labels(&groups[0]), ["Temperatura", "P-Core #1"]);
        assert_eq!(labels(&groups[1]), ["Fan #1"]);
        assert_eq!(device_name(&store, &fan), "Placa-mãe, Fan #1");
    }
}
