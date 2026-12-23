//! Última leitura e histórico limitado de cada métrica.

use std::collections::{HashMap, VecDeque};

use chrono::{DateTime, TimeDelta, Utc};

use crate::core::metrics::{DeviceId, Metric, MetricSample, SampleStatus};

/// Ponto do histórico. `None` marca uma lacuna, e não um zero.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    pub at: DateTime<Utc>,
    pub value: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stats {
    pub min: f64,
    pub max: f64,
    pub average: f64,
}

#[derive(Debug)]
struct Series {
    latest: MetricSample,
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
        let points = VecDeque::new();
        self.series.insert(
            key,
            Series {
                latest: sample,
                points,
            },
        );
    }

    pub fn push(&mut self, sample: MetricSample) {
        let point = Point {
            at: sample.timestamp,
            value: sample.number(),
        };
        let key = (sample.device.clone(), sample.metric);
        let series = self.series.entry(key).or_insert_with(|| Series {
            latest: sample.clone(),
            points: VecDeque::new(),
        });
        series.latest = sample;
        series.points.push_back(point);
        trim(&mut series.points, self.retention);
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
            store.push(reading);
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
    fn gaps_do_not_count_as_zero_in_stats() {
        let mut store = MetricStore::new(TimeDelta::minutes(1));
        store.push(sample(Ok(40.0)));
        store.push(sample(Err(CollectorError::Temporary("x".into()))));
        store.push(sample(Ok(60.0)));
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
