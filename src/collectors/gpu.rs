//! Identificação das placas de vídeo. Sensores entram na Fase 3.

use super::{Collector, CollectorInfo, SampleResult, batch::Batch};
use crate::{
    core::{
        hardware::{GpuInfo, pci_vendor},
        metrics::{DeviceId, MetricSample, Origin, Source, Unit, metric},
    },
    platform,
};

pub struct GpuCollector;

impl Collector for GpuCollector {
    fn info(&self) -> CollectorInfo {
        CollectorInfo::fixed("gpu", "Placas de vídeo")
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
