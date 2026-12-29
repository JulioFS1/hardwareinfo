//! Catálogo de sensores: o que cada leitura mede e como ela se chama.

use super::watch::device_name;
use crate::{
    core::metrics::{DeviceId, Metric, MetricSample, metric},
    monitoring::history::MetricStore,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Category {
    Temperature,
    Voltage,
    Fan,
    Power,
    /// Reduções de desempenho por energia ou temperatura.
    Throttling,
    /// Não é um sensor, mas aceita alertas.
    Usage,
}

impl Category {
    pub const SENSORS: [Self; 5] = [
        Self::Temperature,
        Self::Voltage,
        Self::Fan,
        Self::Power,
        Self::Throttling,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Temperature => "Temperaturas",
            Self::Voltage => "Tensões",
            Self::Fan => "Ventoinhas",
            Self::Power => "Consumo de energia",
            Self::Throttling => "Limitação de desempenho",
            Self::Usage => "Utilização",
        }
    }
}

const CATALOG: &[(Metric, &str, Category)] = &[
    (
        metric::CPU_TEMPERATURE,
        "Temperatura do pacote",
        Category::Temperature,
    ),
    (
        metric::GPU_TEMPERATURE,
        "Temperatura do núcleo",
        Category::Temperature,
    ),
    (
        metric::GPU_HOTSPOT,
        "Temperatura hotspot",
        Category::Temperature,
    ),
    (
        metric::GPU_MEMORY_TEMPERATURE,
        "Temperatura da memória",
        Category::Temperature,
    ),
    (
        metric::DRIVE_TEMPERATURE,
        "Temperatura",
        Category::Temperature,
    ),
    (
        metric::BATTERY_TEMPERATURE,
        "Temperatura",
        Category::Temperature,
    ),
    (
        metric::ZONE_TEMPERATURE,
        "Temperatura informada",
        Category::Temperature,
    ),
    (
        metric::BOARD_TEMPERATURES,
        "Temperaturas da placa e do chipset",
        Category::Temperature,
    ),
    (
        metric::EXTERNAL_TEMPERATURE,
        "Temperatura",
        Category::Temperature,
    ),
    (metric::CPU_VOLTAGE, "Tensão (Vcore)", Category::Voltage),
    (metric::GPU_VOLTAGE, "Tensão do núcleo", Category::Voltage),
    (metric::BATTERY_VOLTAGE, "Tensão", Category::Voltage),
    (
        metric::BOARD_VOLTAGES,
        "Tensões de alimentação",
        Category::Voltage,
    ),
    (metric::EXTERNAL_VOLTAGE, "Tensão", Category::Voltage),
    (metric::FAN_RPM, "Rotação", Category::Fan),
    (metric::FAN_PERCENT, "Velocidade", Category::Fan),
    (metric::BOARD_FANS, "Ventoinhas", Category::Fan),
    (metric::CPU_POWER, "Consumo do pacote", Category::Power),
    (
        metric::CPU_CORES_POWER,
        "Consumo dos núcleos",
        Category::Power,
    ),
    (
        metric::CPU_DRAM_POWER,
        "Consumo da memória RAM",
        Category::Power,
    ),
    (metric::GPU_POWER, "Consumo", Category::Power),
    (
        metric::GPU_POWER_LOAD,
        "Consumo sobre o limite",
        Category::Power,
    ),
    (metric::BATTERY_RATE, "Potência", Category::Power),
    (
        metric::CPU_PERFORMANCE_LIMIT,
        "Desempenho permitido",
        Category::Throttling,
    ),
    (
        metric::GPU_LIMITED_BY,
        "Clock limitado por",
        Category::Throttling,
    ),
    (metric::CPU_USAGE, "Uso", Category::Usage),
    (metric::MEM_USAGE, "Uso", Category::Usage),
    (metric::GPU_USAGE, "Uso", Category::Usage),
    (metric::GPU_VRAM_USAGE, "Uso da VRAM", Category::Usage),
    (metric::VOLUME_USAGE, "Espaço ocupado", Category::Usage),
    (metric::DRIVE_ACTIVE, "Tempo ativo", Category::Usage),
    (metric::BATTERY_CHARGE, "Carga", Category::Usage),
];

#[derive(Debug, Clone, PartialEq)]
pub struct Sensor {
    pub device: DeviceId,
    pub metric: Metric,
    pub label: &'static str,
    pub category: Category,
}

impl Sensor {
    /// Nome completo: componente e leitura.
    pub fn title(&self, store: &MetricStore) -> String {
        format!("{}: {}", device_name(store, &self.device), self.label)
    }
}

/// Todas as leituras do catálogo que os coletores informaram, com ou sem
/// valor, por categoria e componente.
pub fn all(store: &MetricStore) -> Vec<Sensor> {
    let position = |metric| CATALOG.iter().position(|(other, ..)| *other == metric);
    let mut found: Vec<(usize, Sensor)> = store
        .snapshot()
        .into_iter()
        // A carga de cada thread não é um indicador de alerta.
        .filter(|s| s.metric != metric::CPU_USAGE || s.device == DeviceId::CPU)
        .filter_map(|sample| {
            let index = position(sample.metric)?;
            let (metric, label, category) = CATALOG[index];
            let device = sample.device.clone();
            Some((
                index,
                Sensor {
                    device,
                    metric,
                    label,
                    category,
                },
            ))
        })
        .collect();
    found.sort_by(|(a, x), (b, y)| {
        let key = |index: usize, sensor: &Sensor| (sensor.category, index, sensor.device.0.len());
        key(*a, x)
            .cmp(&key(*b, y))
            .then_with(|| x.device.cmp(&y.device))
    });
    found.into_iter().map(|(_, sensor)| sensor).collect()
}

/// Recupera a métrica a partir do nome gravado nas configurações.
pub fn named(name: &str) -> Option<Metric> {
    let found = CATALOG.iter().find(|(metric, ..)| metric.0 == name);
    found.map(|(metric, ..)| *metric)
}

/// Limite que o próprio fabricante define para a leitura, se houver.
pub fn manufacturer_limit(store: &MetricStore, sensor: &Sensor) -> Option<f64> {
    let source = match sensor.metric {
        metric::CPU_TEMPERATURE => metric::CPU_TEMPERATURE_LIMIT,
        metric::GPU_TEMPERATURE => metric::GPU_SLOWDOWN,
        metric::DRIVE_TEMPERATURE => metric::DRIVE_WARNING,
        _ => return None,
    };
    store.latest(&sensor.device, source)?.number()
}

/// Se a leitura tem ou já teve um número neste histórico.
pub fn is_available(store: &MetricStore, sensor: &Sensor) -> bool {
    let latest = store.latest(&sensor.device, sensor.metric);
    latest.is_some_and(MetricSample::has_value)
        || store.stats(&sensor.device, sensor.metric).is_some()
}
