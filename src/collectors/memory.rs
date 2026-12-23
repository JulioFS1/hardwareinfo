//! Utilização da memória física.

use std::time::Duration;

use sysinfo::System;

use super::{Collector, CollectorInfo, SampleResult, not_started, os_error};
use crate::core::{
    error::CollectorError,
    metrics::{DeviceId, MetricSample, Origin, Source, Unit, metric},
};

#[derive(Default)]
pub struct MemoryCollector {
    system: Option<System>,
}

impl Collector for MemoryCollector {
    fn info(&self) -> CollectorInfo {
        CollectorInfo {
            id: "memory",
            name: "Memória",
            min_interval: Duration::from_secs(1),
            default_interval: Duration::from_secs(1),
        }
    }

    fn detect(&mut self) -> Result<(), CollectorError> {
        self.system = Some(System::new().map_err(os_error)?);
        Ok(())
    }

    fn sample(&mut self) -> SampleResult {
        let system = self.system.as_mut().ok_or_else(not_started)?;
        system.refresh_memory();
        let total = system.total_memory();
        if total == 0 {
            return Err(CollectorError::Query(
                "o sistema não informou o total de memória".into(),
            ));
        }
        let available = system.available_memory();
        let used = total.saturating_sub(available);
        let sample = |name, unit, origin, value| {
            MetricSample::new(
                DeviceId::MEMORY,
                name,
                unit,
                Source::OperatingSystem,
                origin,
                value,
            )
        };
        Ok(vec![
            sample(
                metric::MEM_TOTAL,
                Unit::Bytes,
                Origin::Detected,
                total as f64,
            ),
            sample(
                metric::MEM_AVAILABLE,
                Unit::Bytes,
                Origin::Measured,
                available as f64,
            ),
            sample(
                metric::MEM_USED,
                Unit::Bytes,
                Origin::Calculated,
                used as f64,
            ),
            sample(
                metric::MEM_USAGE,
                Unit::Percent,
                Origin::Calculated,
                used as f64 / total as f64 * 100.0,
            ),
        ])
    }
}
