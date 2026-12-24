//! Última leitura e histórico limitado de cada métrica.

use std::collections::{HashMap, HashSet, VecDeque};

use chrono::{DateTime, TimeDelta, Utc};
use serde::Serialize;

use crate::core::metrics::{DeviceId, Metric, MetricSample, Outcome, SampleStatus, Value};

/// Ponto do histórico. `None` marca uma lacuna, e não um zero.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Point {
    pub at: DateTime<Utc>,
    pub value: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Stats {
    pub min: f64,
    pub max: f64,
    pub average: f64,
}

#[derive(Debug)]
struct Series {
    latest: MetricSample,
    /// Coletor que atualiza a leitura; `None` para inventário.
    owner: Option<&'static str>,
    points: VecDeque<Point>,
}

#[derive(Debug)]
pub struct MetricStore {
    series: HashMap<(DeviceId, Metric), Series>,
    retention: TimeDelta,
}

impl MetricStore {
    pub fn new(retention: TimeDelta) -> Self {
        Self {
            series: HashMap::new(),
            retention,
        }
    }

    /// Muda quanto tempo de histórico fica em memória.
    pub fn set_retention(&mut self, retention: TimeDelta) {
        self.retention = retention;
        for series in self.series.values_mut() {
            trim(&mut series.points, retention);
        }
    }

    pub fn retention(&self) -> TimeDelta {
        self.retention
    }

    /// Guarda dados estáticos, sem histórico.
    pub fn insert_inventory(&mut self, sample: MetricSample) {
        let key = (sample.device.clone(), sample.metric);
        let series = Series {
            latest: sample,
            owner: None,
            points: VecDeque::new(),
        };
        self.series.insert(key, series);
    }

    /// Aplica o conjunto completo de leituras de um coletor. O que ele deixou
    /// de informar, como um disco removido, sai da exibição.
    pub fn apply(&mut self, owner: &'static str, samples: Vec<MetricSample>) {
        let current: HashSet<_> = samples
            .iter()
            .map(|s| (s.device.clone(), s.metric))
            .collect();
        self.series
            .retain(|key, series| series.owner != Some(owner) || current.contains(key));
        for sample in samples {
            self.push(owner, sample);
        }
    }

    fn push(&mut self, owner: &'static str, sample: MetricSample) {
        let point = Point {
            at: sample.timestamp,
            value: sample.number(),
        };
        let key = (sample.device.clone(), sample.metric);
        let series = self.series.entry(key).or_insert_with(|| Series {
            latest: sample.clone(),
            owner: Some(owner),
            points: VecDeque::new(),
        });
        // Textos não têm histórico; uma falha de leitura entra como lacuna.
        let is_text = matches!(sample.outcome(), Outcome::Value(Value::Text(_)));
        let skip = is_text || sample.metric.is_per_app();
        series.latest = sample;
        if skip {
            return;
        }
        series.points.push_back(point);
        trim(&mut series.points, self.retention);
    }

    /// Componentes com o prefixo dado, em ordem. Partes, como os volumes de um
    /// disco, só entram se o prefixo incluir a barra.
    pub fn devices(&self, prefix: &str) -> Vec<DeviceId> {
        let matches = |id: &DeviceId| {
            let rest = id.0.strip_prefix(prefix);
            rest.is_some_and(|rest| !rest.is_empty() && !rest.contains('/'))
        };
        let found: HashSet<&DeviceId> = self
            .series
            .keys()
            .map(|(id, _)| id)
            .filter(|id| matches(id))
            .collect();
        let mut found: Vec<DeviceId> = found.into_iter().cloned().collect();
        // Com o tamanho primeiro, `gpu10` vem depois de `gpu9`.
        found.sort_by(|a, b| a.0.len().cmp(&b.0.len()).then_with(|| a.cmp(b)));
        found
    }

    /// Última leitura de todas as métricas, em ordem estável.
    pub fn snapshot(&self) -> Vec<&MetricSample> {
        let mut all: Vec<_> = self.series.values().map(|s| &s.latest).collect();
        all.sort_by(|a, b| (&a.device, a.metric).cmp(&(&b.device, b.metric)));
        all
    }

    /// Coletor que atualiza a leitura; `None` para inventário.
    pub fn owner(&self, device: &DeviceId, metric: Metric) -> Option<&'static str> {
        self.series.get(&(device.clone(), metric))?.owner
    }

    pub fn latest(&self, device: &DeviceId, metric: Metric) -> Option<&MetricSample> {
        Some(&self.series.get(&(device.clone(), metric))?.latest)
    }

    pub fn points(&self, device: &DeviceId, metric: Metric) -> Option<&VecDeque<Point>> {
        Some(&self.series.get(&(device.clone(), metric))?.points)
    }

    /// Mínimo, máximo e média das leituras válidas ainda no histórico.
    pub fn stats(&self, device: &DeviceId, metric: Metric) -> Option<Stats> {
        let points = self.points(device, metric)?;
        let mut values = points.iter().filter_map(|p| p.value);
        let first = values.next()?;
        let (min, max, sum, count) = values.fold((first, first, first, 1.0), |acc, v| {
            (acc.0.min(v), acc.1.max(v), acc.2 + v, acc.3 + 1.0)
        });
        Some(Stats {
            min,
            max,
            average: sum / count,
        })
    }
}

/// Descarta pontos mais antigos que `retention`, contados do mais recente. O
/// intervalo mínimo dos coletores limita a quantidade de pontos.
fn trim(points: &mut VecDeque<Point>, retention: TimeDelta) {
    let Some(newest) = points.back().map(|p| p.at) else {
        return;
    };
    while points.front().is_some_and(|p| newest - p.at > retention) {
        points.pop_front();
    }
}

/// Estado da leitura considerando sua idade. Uma leitura dinâmica envelhece
/// quando três intervalos passam sem atualização.
pub fn effective_status(
    sample: &MetricSample,
    interval: std::time::Duration,
    now: DateTime<Utc>,
) -> SampleStatus {
    let limit = TimeDelta::from_std(interval * 3).unwrap_or(TimeDelta::MAX);
    match sample.status() {
        SampleStatus::Available if now - sample.timestamp > limit => SampleStatus::Stale,
        status => status,
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::core::{
        error::CollectorError,
        metrics::{Origin, Source, Unit, metric},
    };

    fn sample(value: Result<f64, CollectorError>) -> MetricSample {
        MetricSample::from_result(
            DeviceId::CPU,
            metric::CPU_USAGE,
            Unit::Percent,
            Source::OperatingSystem,
            Origin::Measured,
            value,
        )
    }

    #[test]
    fn history_is_bounded_by_time_and_can_shrink() {
        let mut store = MetricStore::new(TimeDelta::seconds(2));
        let start = Utc::now();
        for n in 0..5 {
            let mut reading = sample(Ok(f64::from(n)));
            reading.timestamp = start + TimeDelta::seconds(n.into());
            store.push("teste", reading);
        }
        let values = |store: &MetricStore| -> Vec<_> {
            let points = store.points(&DeviceId::CPU, metric::CPU_USAGE).unwrap();
            points.iter().filter_map(|p| p.value).collect()
        };
        assert_eq!(values(&store), [2.0, 3.0, 4.0]);
        store.set_retention(TimeDelta::seconds(1));
        assert_eq!(values(&store), [3.0, 4.0]);
    }

    #[test]
    fn removed_devices_disappear_but_inventory_and_other_owners_stay() {
        let on = |device: DeviceId| {
            let mut reading = sample(Ok(1.0));
            reading.device = device;
            reading
        };
        let drive = |n| DeviceId::numbered("storage", n);
        let mut store = MetricStore::new(TimeDelta::minutes(1));
        store.insert_inventory(on(DeviceId::BOARD));
        store.apply("cpu", vec![on(DeviceId::CPU)]);
        let volume = drive(2).child('C');
        store.apply(
            "storage",
            vec![on(drive(10)), on(drive(2)), on(volume.clone())],
        );
        assert_eq!(store.devices("storage"), [drive(2), drive(10)]);
        assert_eq!(store.devices("storage2/"), [volume]);
        store.apply("storage", vec![on(drive(2))]);
        assert_eq!(store.devices("storage"), [drive(2)]);
        assert!(store.latest(&DeviceId::BOARD, metric::CPU_USAGE).is_some());
        assert!(store.latest(&DeviceId::CPU, metric::CPU_USAGE).is_some());
    }

    #[test]
    fn gaps_do_not_count_as_zero_in_stats() {
        let mut store = MetricStore::new(TimeDelta::minutes(1));
        store.push("teste", sample(Ok(40.0)));
        store.push("teste", sample(Err(CollectorError::Temporary("x".into()))));
        store.push("teste", sample(Ok(60.0)));
        let stats = store.stats(&DeviceId::CPU, metric::CPU_USAGE).unwrap();
        assert_eq!((stats.min, stats.max, stats.average), (40.0, 60.0, 50.0));
    }

    #[test]
    fn readings_age_but_missing_ones_keep_their_reason() {
        let second = Duration::from_secs(1);
        let ok = sample(Ok(1.0));
        let later = ok.timestamp + TimeDelta::seconds(4);
        assert_eq!(
            effective_status(&ok, second, ok.timestamp),
            SampleStatus::Available
        );
        assert_eq!(effective_status(&ok, second, later), SampleStatus::Stale);
        let denied = sample(Err(CollectorError::PermissionDenied("x".into())));
        assert_eq!(
            effective_status(&denied, second, later),
            SampleStatus::PermissionDenied
        );
    }
}
