//! Zonas térmicas do firmware (ACPI).

use std::time::Duration;

use super::{Collector, CollectorInfo, SampleResult, batch::Batch, not_started};
use crate::{
    core::{
        error::CollectorError,
        metrics::{DeviceId, Origin, Source, Unit, metric},
    },
    platform::ThermalSensors,
};

#[derive(Default)]
pub struct ThermalCollector {
    sensors: Option<ThermalSensors>,
}

impl Collector for ThermalCollector {
    fn info(&self) -> CollectorInfo {
        CollectorInfo::every("thermal", "Zonas térmicas", Duration::from_secs(5))
    }

    fn detect(&mut self) -> Result<(), CollectorError> {
        self.sensors = Some(ThermalSensors::open());
        Ok(())
    }

    fn sample(&mut self) -> SampleResult {
        let zones = match self.sensors.as_ref().ok_or_else(not_started)?.read() {
            // Nem todo equipamento declara zonas térmicas, e isso não é defeito.
            Err(CollectorError::Unsupported(_)) => Vec::new(),
            zones => zones?,
        };
        let mut out = Batch::new(DeviceId::SYSTEM, Source::PerformanceCounters);
        for (index, zone) in zones.into_iter().enumerate() {
            out.device(DeviceId::numbered("thermal", index))
                .from(Source::PerformanceCounters, Origin::Detected)
                .text(metric::ZONE_NAME, Ok(zone.name))
                .from(Source::PerformanceCounters, Origin::Measured)
                .number(metric::ZONE_TEMPERATURE, Unit::Celsius, zone.celsius);
        }
        Ok(out.finish())
    }
}
