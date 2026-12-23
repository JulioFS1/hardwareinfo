//! Memória física: utilização e módulos instalados.

use std::time::Duration;

use sysinfo::System;

use super::{
    Collector, CollectorInfo, SampleResult, batch::Batch, not_started, os_error, smbios_error,
};
use crate::{
    core::{
        error::CollectorError,
        hardware::{Field, provided},
        metrics::{DeviceId, MetricSample, Origin, Source, Unit, metric},
        smbios::{MemoryModule, MemorySlot, RawSmbios},
    },
    platform,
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
            default_interval: Some(Duration::from_secs(1)),
        }
    }

    fn detect(&mut self) -> Result<(), CollectorError> {
        self.system = Some(System::new().map_err(os_error)?);
        Ok(())
    }

    fn inventory(&mut self) -> SampleResult {
        let system = self.system.as_mut().ok_or_else(not_started)?;
        system.refresh_memory();
        let visible = system.total_memory();
        let raw = platform::smbios();
        let table = raw
            .as_ref()
            .map_err(Clone::clone)
            .and_then(|raw| RawSmbios::parse(raw).ok_or_else(smbios_error));
        let slots = table.as_ref().map_err(Clone::clone).and_then(|table| {
            let slots = table.memory_slots();
            provided((!slots.is_empty()).then_some(slots))
        });
        let ecc = table.and_then(|t| provided(t.memory_ecc()));
        Ok(modules(slots, ecc, visible))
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
        let commit = platform::memory_commit();
        let mut out = Batch::new(DeviceId::MEMORY, Source::OperatingSystem);
        out.bytes(metric::MEM_TOTAL, Ok(total))
            .from(Source::OperatingSystem, Origin::Measured)
            .bytes(metric::MEM_AVAILABLE, Ok(available))
            .bytes(
                metric::MEM_COMMITTED,
                commit.as_ref().map(|c| c.used).map_err(Clone::clone),
            )
            .bytes(metric::MEM_COMMIT_LIMIT, commit.map(|c| c.limit))
            .from(Source::OperatingSystem, Origin::Calculated)
            .bytes(metric::MEM_USED, Ok(used))
            .number(
                metric::MEM_USAGE,
                Unit::Percent,
                Ok(used as f64 / total as f64 * 100.0),
            );
        Ok(out.finish())
    }
}

fn modules(slots: Field<Vec<MemorySlot>>, ecc: Field<bool>, visible: u64) -> Vec<MetricSample> {
    let list = slots.as_ref().map_err(Clone::clone);
    let installed = list.clone().map(|slots| {
        let modules = slots.iter().filter_map(|s| s.module.as_ref());
        modules.map(|m| m.bytes).sum::<u64>()
    });
    let used = list
        .clone()
        .map(|slots| slots.iter().filter(|s| s.module.is_some()).count() as f64);
    let mut out = Batch::new(DeviceId::MEMORY, Source::Smbios);
    out.number(metric::MEM_SLOTS, Unit::Count, list.map(|s| s.len() as f64))
        .number(metric::MEM_SLOTS_USED, Unit::Count, used)
        .yes_no(metric::MEM_ECC, ecc)
        .bytes(metric::MEM_INSTALLED, installed.clone())
        .text::<String>(
            metric::MEM_TIMINGS,
            Err(CollectorError::Unsupported(
                "latências, XMP e EXPO ficam no SPD, que o Windows só libera a drivers de kernel"
                    .into(),
            )),
        )
        .from(Source::Smbios, Origin::Calculated)
        .bytes(
            metric::MEM_RESERVED,
            // Uma máquina virtual pode ver mais memória do que o SMBIOS declara.
            installed
                .and_then(|total| provided(total.checked_sub(visible).filter(|_| visible > 0))),
        );
    for (index, slot) in slots.unwrap_or_default().into_iter().enumerate() {
        out.device(DeviceId::MEMORY.child(format_args!("slot{index}")))
            .from(Source::Smbios, Origin::Detected)
            .optional(metric::MODULE_LOCATOR, slot.locator)
            .optional(metric::MODULE_BANK, slot.bank);
        if let Some(module) = slot.module {
            self::module(&mut out, module);
        }
    }
    out.finish()
}

fn module(out: &mut Batch, module: MemoryModule) {
    /// Cada módulo transfere 64 bits de dados por vez, fora o ECC.
    const BYTES_PER_TRANSFER: f64 = 8.0;
    let bandwidth = module
        .configured_speed
        .map(|mts| f64::from(mts) * 1e6 * BYTES_PER_TRANSFER);
    out.bytes(metric::MODULE_SIZE, Ok(module.bytes))
        .optional(metric::MODULE_GENERATION, module.generation)
        .optional(metric::MODULE_FORM, module.form_factor)
        .optional(metric::MODULE_VENDOR, module.manufacturer)
        .optional(metric::MODULE_PART, module.part_number)
        .optional(metric::MODULE_SERIAL, module.serial)
        .number(
            metric::MODULE_CONFIGURED,
            Unit::MegatransfersPerSecond,
            provided(module.configured_speed),
        )
        .number(
            metric::MODULE_VOLTAGE,
            Unit::Volt,
            provided(
                module
                    .configured_millivolts
                    .map(|mv| f64::from(mv) / 1000.0),
            ),
        )
        .number(metric::MODULE_RANKS, Unit::Count, provided(module.ranks))
        .optional(
            metric::MODULE_BUFFER,
            module
                .registered
                .map(|r| if r { "Registered" } else { "Unbuffered" }),
        )
        .from(Source::Smbios, Origin::Advertised)
        .number(
            metric::MODULE_SPEED,
            Unit::MegatransfersPerSecond,
            provided(module.rated_speed),
        )
        .from(Source::Smbios, Origin::Calculated)
        .number(
            metric::MODULE_BANDWIDTH,
            Unit::BytesPerSecond,
            provided(bandwidth),
        );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_table_explains_every_field_instead_of_showing_zero() {
        let error = CollectorError::Unsupported("sem tabela".into());
        let samples = modules(Err(error.clone()), Err(error), 8 << 30);
        assert!(samples.iter().all(|s| s.number().is_none()));
        assert_eq!(samples.len(), 6);
    }

    #[test]
    fn empty_slots_only_report_their_position() {
        let slot = MemorySlot {
            locator: Some("DIMM_A1".into()),
            bank: None,
            module: None,
        };
        let samples = modules(Ok(vec![slot]), Ok(false), 8 << 30);
        let in_slot = samples.iter().filter(|s| s.device.0 == "memory/slot0");
        assert_eq!(in_slot.count(), 2);
        let installed = samples.iter().find(|s| s.metric == metric::MEM_SLOTS_USED);
        assert_eq!(installed.unwrap().number(), Some(0.0));
    }
}
