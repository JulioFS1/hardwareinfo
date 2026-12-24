//! Identificação e sensores das placas de vídeo.

use std::time::Duration;

use super::{Collector, CollectorInfo, SampleResult, WARM_UP, batch::Batch, not_started};
use crate::{
    core::{
        error::CollectorError,
        hardware::{Field, GpuInfo, pci_vendor, provided},
        metrics::{DeviceId, MetricSample, Origin, Source, Unit, metric},
        telemetry::{EngineUsage, GpuReadings},
    },
    platform::{self, GpuSensors},
};

#[derive(Default)]
pub struct GpuCollector {
    sensors: Option<GpuSensors>,
}

impl Collector for GpuCollector {
    fn info(&self) -> CollectorInfo {
        CollectorInfo::every("gpu", "Placas de vídeo", Duration::from_secs(1))
    }

    fn detect(&mut self) -> Result<(), CollectorError> {
        self.sensors = Some(GpuSensors::open());
        std::thread::sleep(WARM_UP);
        Ok(())
    }

    fn inventory(&mut self) -> SampleResult {
        let gpus = platform::gpus()?;
        tracing::info!(quantidade = gpus.len(), "placas de vídeo detectadas");
        Ok(gpus
            .into_iter()
            .enumerate()
            .flat_map(|(i, g)| samples(i, g))
            .collect())
    }

    fn sample(&mut self) -> SampleResult {
        let gpus = self.sensors.as_ref().ok_or_else(not_started)?.read()?;
        let gpus = gpus.into_iter().enumerate();
        Ok(gpus.flat_map(|(i, g)| readings(i, g)).collect())
    }
}

fn readings(index: usize, gpu: GpuReadings) -> Vec<MetricSample> {
    let device = DeviceId::numbered("gpu", index);
    let engine = |get: fn(&EngineUsage) -> f64| gpu.engines.as_ref().map(get).map_err(Clone::clone);
    let vram_usage = gpu.vram_used.clone().and_then(|used| {
        let total = gpu.vram_total.clone()?;
        provided((total > 0).then_some(used as f64 / total as f64 * 100.0))
    });
    let mut out = Batch::new(device.clone(), Source::GpuDriver);
    out.from(Source::GpuDriver, Origin::Measured)
        .number(metric::GPU_USAGE, Unit::Percent, gpu.usage)
        .number(metric::GPU_CLOCK, Unit::Megahertz, gpu.core_mhz)
        .number(metric::GPU_MEMORY_CLOCK, Unit::Megahertz, gpu.memory_mhz)
        .number(metric::GPU_TEMPERATURE, Unit::Celsius, gpu.celsius)
        .number(
            metric::GPU_MEMORY_TEMPERATURE,
            Unit::Celsius,
            gpu.memory_celsius,
        )
        .number(metric::GPU_HOTSPOT, Unit::Celsius, undocumented())
        .number(metric::GPU_VOLTAGE, Unit::Volt, undocumented())
        .number(metric::GPU_POWER, Unit::Watt, gpu.watts)
        .bytes(metric::GPU_VRAM_USED, gpu.vram_used)
        .from(Source::GpuDriver, Origin::Detected)
        .number(metric::GPU_SLOWDOWN, Unit::Celsius, gpu.slowdown_celsius)
        .number(metric::GPU_SHUTDOWN, Unit::Celsius, gpu.shutdown_celsius)
        .number(metric::GPU_POWER_LIMIT, Unit::Watt, gpu.limit_watts)
        .text(metric::GPU_STATE, gpu.performance_state)
        .text(metric::GPU_LIMITED_BY, gpu.limited_by)
        .from(Source::GpuDriver, Origin::Calculated)
        .number(metric::GPU_POWER_LOAD, Unit::Percent, gpu.power_load)
        .number(metric::GPU_VRAM_USAGE, Unit::Percent, vram_usage)
        .from(Source::PerformanceCounters, Origin::Measured)
        .number(metric::GPU_USAGE_3D, Unit::Percent, engine(|e| e.graphics))
        .number(
            metric::GPU_USAGE_COMPUTE,
            Unit::Percent,
            engine(|e| e.compute),
        )
        .number(
            metric::GPU_USAGE_ENCODE,
            Unit::Percent,
            engine(|e| e.encode),
        )
        .number(
            metric::GPU_USAGE_DECODE,
            Unit::Percent,
            engine(|e| e.decode),
        )
        .bytes(metric::GPU_SHARED_USED, gpu.shared_used)
        .from(Source::GpuDriver, Origin::Measured);
    for (index, fan) in gpu.fans.into_iter().flatten().enumerate() {
        out.device(device.child(format_args!("fan{index}")))
            .number(metric::FAN_PERCENT, Unit::Percent, fan.percent)
            .number(metric::FAN_RPM, Unit::Rpm, fan.rpm);
    }
    out.finish()
}

/// Outros programas leem estes sensores por funções que o fabricante não
/// documenta e que podem mudar a cada driver.
fn undocumented() -> Field<f64> {
    let detail = "o driver não oferece este sensor por uma interface pública";
    Err(CollectorError::Unsupported(detail.into()))
}

fn samples(index: usize, gpu: GpuInfo) -> Vec<MetricSample> {
    let vendor_name = |id| pci_vendor(id).map_or_else(|| format!("PCI {id:04X}"), str::to_owned);
    let mut out = Batch::new(DeviceId::numbered("gpu", index), Source::DeviceManager);
    out.text(metric::GPU_NAME, gpu.name)
        .text(metric::GPU_VENDOR, Ok(vendor_name(gpu.vendor_id)))
        .optional(
            metric::GPU_BOARD_VENDOR,
            gpu.subsystem.map(|(vendor, _)| vendor_name(vendor)),
        )
        .text(
            metric::GPU_PCI_ID,
            Ok(format!("{:04X}:{:04X}", gpu.vendor_id, gpu.device_id)),
        )
        .optional(
            metric::GPU_SUBSYSTEM,
            gpu.subsystem
                .map(|(vendor, model)| format!("{vendor:04X}:{model:04X}")),
        )
        .optional(
            metric::GPU_REVISION,
            gpu.revision.map(|r| format!("{r:02X}")),
        )
        .text(metric::GPU_LOCATION, gpu.location)
        .text(metric::GPU_DRIVER, gpu.driver_version)
        .text(metric::GPU_DRIVER_DATE, gpu.driver_date)
        .text(metric::GPU_LINK, gpu.link_current)
        .text(metric::GPU_LINK_MAX, gpu.link_max)
        .from(Source::Dxgi, Origin::Detected)
        .bytes(metric::GPU_DEDICATED, gpu.dedicated_bytes)
        .bytes(metric::GPU_SHARED, gpu.shared_bytes);

    // Sem o driver do fabricante, cada campo dele fica com o mesmo motivo.
    let v = gpu.vendor;
    macro_rules! field {
        ($name:ident) => {
            v.as_ref()
                .map_err(Clone::clone)
                .and_then(|v| v.$name.clone())
        };
    }
    out.from(Source::Nvml, Origin::Detected)
        .text(metric::GPU_ARCHITECTURE, field!(architecture))
        .text(metric::GPU_VBIOS, field!(vbios))
        .number(metric::GPU_CORES, Unit::Count, field!(cores))
        .number(metric::GPU_BUS_WIDTH, Unit::Bits, field!(memory_bus_bits))
        .from(Source::Nvml, Origin::Calculated)
        .yes_no(metric::GPU_REBAR, field!(resizable_bar))
        .from(Source::Nvml, Origin::Advertised)
        .number(metric::GPU_MAX_CORE, Unit::Megahertz, field!(max_core_mhz))
        .number(
            metric::GPU_MAX_MEMORY,
            Unit::Megahertz,
            field!(max_memory_mhz),
        );
    out.finish()
}
