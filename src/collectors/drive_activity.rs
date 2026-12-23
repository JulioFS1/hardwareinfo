//! Taxas de leitura e gravação dos discos.
//!
//! Fica separado da identificação porque o intervalo é outro: a atividade muda
//! a cada segundo, e consultar a saúde do disco nesse ritmo o manteria acordado.

use std::time::Duration;

use super::{Collector, CollectorInfo, SampleResult, WARM_UP, batch::Batch, not_started};
use crate::{
    core::{
        error::CollectorError,
        metrics::{DeviceId, Origin, Source, Unit, metric},
    },
    platform::DriveSensors,
};

#[derive(Default)]
pub struct DriveActivityCollector {
    sensors: Option<DriveSensors>,
}

impl Collector for DriveActivityCollector {
    fn info(&self) -> CollectorInfo {
        let second = Duration::from_secs(1);
        CollectorInfo::every("drive_activity", "Atividade dos discos", second)
    }

    fn detect(&mut self) -> Result<(), CollectorError> {
        self.sensors = Some(DriveSensors::open());
        std::thread::sleep(WARM_UP);
        Ok(())
    }

    fn sample(&mut self) -> SampleResult {
        let drives = self.sensors.as_ref().ok_or_else(not_started)?.read()?;
        let mut out = Batch::new(DeviceId::SYSTEM, Source::PerformanceCounters);
        out.from(Source::PerformanceCounters, Origin::Measured);
        for drive in drives {
            out.device(DeviceId::numbered("storage", drive.index))
                .number(metric::DRIVE_READ_RATE, Unit::BytesPerSecond, drive.read)
                .number(metric::DRIVE_WRITE_RATE, Unit::BytesPerSecond, drive.write)
                .number(metric::DRIVE_ACTIVE, Unit::Percent, drive.active);
        }
        Ok(out.finish())
    }
}
