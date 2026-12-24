//! Discos, volumes e indicadores de saúde.

use std::time::Duration;

use super::{Collector, CollectorInfo, SampleResult, batch::Batch};
use crate::{
    core::{
        drive_health::Health,
        hardware::{DriveInfo, Field, VolumeInfo, provided},
        metrics::{DeviceId, MetricSample, Origin, Source, Unit, metric},
    },
    platform,
};

pub struct StorageCollector;

impl Collector for StorageCollector {
    fn info(&self) -> CollectorInfo {
        CollectorInfo {
            id: "storage",
            name: "Armazenamento",
            // Consultar a saúde mais que isso pode impedir o disco de dormir.
            min_interval: Duration::from_secs(10),
            default_interval: Some(Duration::from_secs(30)),
        }
    }

    /// Tudo é relido a cada ciclo, porque discos USB entram e saem.
    fn sample(&mut self) -> SampleResult {
        Ok(platform::drives()?.into_iter().flat_map(samples).collect())
    }
}

fn samples(drive: DriveInfo) -> Vec<MetricSample> {
    let device = DeviceId::numbered("storage", drive.index);
    let mut out = Batch::new(device.clone(), Source::StorageDriver);
    let kind = drive.rotational.map(|hdd| match (hdd, drive.bus) {
        (true, _) => "HDD",
        (false, _) if drive.removable => "Memória flash",
        (false, _) => "SSD",
    });
    out.text(metric::DRIVE_MODEL, drive.model)
        .text(metric::DRIVE_VENDOR, drive.vendor)
        .text(metric::DRIVE_FIRMWARE, drive.firmware)
        .text(metric::DRIVE_SERIAL, drive.serial)
        .text(metric::DRIVE_BUS, Ok(drive.bus))
        .text(metric::DRIVE_KIND, kind)
        .bytes(metric::DRIVE_SIZE, drive.bytes);
    health(&mut out, drive.health);
    let limits = drive.temperature_limits;
    let (warning, critical) = match limits {
        Ok((warning, critical)) => (provided(warning), provided(critical)),
        Err(error) => (Err(error.clone()), Err(error)),
    };
    out.from(Source::StorageDriver, Origin::Advertised)
        .number(metric::DRIVE_WARNING, Unit::Celsius, warning)
        .number(metric::DRIVE_CRITICAL, Unit::Celsius, critical);
    for volume in drive.volumes {
        self::volume(&mut out, device.child(volume.letter), volume);
    }
    out.finish()
}

fn health(out: &mut Batch, health: Field<Health>) {
    let field = |get: fn(&Health) -> Option<f64>| {
        let health = health.as_ref().map_err(Clone::clone)?;
        provided(get(health))
    };
    out.from(Source::StorageDriver, Origin::Calculated)
        .text(
            metric::DRIVE_HEALTH,
            health
                .as_ref()
                .map(|h| h.verdict().label())
                .map_err(Clone::clone),
        )
        .from(Source::StorageDriver, Origin::Measured)
        .number(
            metric::DRIVE_TEMPERATURE,
            Unit::Celsius,
            field(|h| h.celsius.map(f64::from)),
        )
        .number(
            metric::DRIVE_USED,
            Unit::Percent,
            field(|h| h.percentage_used.map(f64::from)),
        )
        .number(
            metric::DRIVE_SPARE,
            Unit::Percent,
            field(|h| h.available_spare.map(f64::from)),
        )
        .number(
            metric::DRIVE_READ,
            Unit::Bytes,
            field(|h| h.bytes_read.map(|v| v as f64)),
        )
        .number(
            metric::DRIVE_WRITTEN,
            Unit::Bytes,
            field(|h| h.bytes_written.map(|v| v as f64)),
        )
        .number(
            metric::DRIVE_HOURS,
            Unit::Hours,
            field(|h| h.power_on_hours.map(|v| v as f64)),
        )
        .number(
            metric::DRIVE_CYCLES,
            Unit::Count,
            field(|h| h.power_cycles.map(|v| v as f64)),
        )
        .number(
            metric::DRIVE_UNSAFE,
            Unit::Count,
            field(|h| h.unsafe_shutdowns.map(|v| v as f64)),
        )
        .number(
            metric::DRIVE_ERRORS,
            Unit::Count,
            field(|h| h.media_errors.map(|v| v as f64)),
        );
}

fn volume(out: &mut Batch, device: DeviceId, volume: VolumeInfo) {
    let name = match volume.label.as_str() {
        "" => format!("{}:", volume.letter),
        label => format!("{}: {label}", volume.letter),
    };
    let used = volume.total.saturating_sub(volume.free);
    let usage = (volume.total > 0).then_some(used as f64 / volume.total as f64 * 100.0);
    out.device(device)
        .from(Source::OperatingSystem, Origin::Detected)
        .text(metric::VOLUME_NAME, Ok(name))
        .text(metric::VOLUME_FS, Ok(volume.file_system))
        .bytes(metric::VOLUME_TOTAL, Ok(volume.total))
        .from(Source::OperatingSystem, Origin::Measured)
        .bytes(metric::VOLUME_FREE, Ok(volume.free))
        .from(Source::OperatingSystem, Origin::Calculated)
        .number(metric::VOLUME_USAGE, Unit::Percent, provided(usage));
}
