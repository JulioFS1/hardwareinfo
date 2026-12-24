//! Placa-mãe, BIOS e fabricante do computador.

use super::{Collector, CollectorInfo, SampleResult, batch::Batch, needs_driver, smbios_error};
use crate::{
    core::{
        hardware::provided,
        metrics::{DeviceId, Origin, Source, metric},
        smbios::{RawSmbios, kind},
    },
    platform,
};

pub struct MotherboardCollector;

impl Collector for MotherboardCollector {
    fn info(&self) -> CollectorInfo {
        CollectorInfo::fixed("motherboard", "Placa-mãe e BIOS")
    }

    fn inventory(&mut self) -> SampleResult {
        let mut out = Batch::new(DeviceId::SYSTEM, Source::Smbios);
        let raw = platform::smbios();
        let table = raw
            .as_ref()
            .map_err(Clone::clone)
            .and_then(|raw| RawSmbios::parse(raw).ok_or_else(smbios_error));
        // Uma tabela ausente deixa cada campo com o motivo, e não vazio.
        let text = |kind, offset| {
            let structure = table.as_ref().map_err(Clone::clone)?.first(kind);
            provided(structure.and_then(|s| s.text(offset)))
        };
        out.text(metric::SYSTEM_VENDOR, text(kind::SYSTEM, 0x04))
            .text(metric::SYSTEM_MODEL, text(kind::SYSTEM, 0x05))
            .device(DeviceId::BOARD)
            .text(metric::BOARD_VENDOR, text(kind::BOARD, 0x04))
            .text(metric::BOARD_MODEL, text(kind::BOARD, 0x05))
            .text(metric::BOARD_REVISION, text(kind::BOARD, 0x06))
            .text(metric::BOARD_SERIAL, text(kind::BOARD, 0x07))
            .text(metric::BIOS_VENDOR, text(kind::BIOS, 0x04))
            .text(metric::BIOS_VERSION, text(kind::BIOS, 0x05))
            .text(
                metric::BIOS_DATE,
                text(kind::BIOS, 0x08).map(|d| brazilian_date(&d)),
            )
            .text(
                metric::BIOS_SMBIOS,
                table
                    .as_ref()
                    .map_err(Clone::clone)
                    .map(|t| format!("{}.{}", t.major, t.minor)),
            )
            .text(
                metric::BOARD_SLOTS,
                table.as_ref().map_err(Clone::clone).and_then(|table| {
                    let slots = table.expansion_slots();
                    let lines = slots.iter().map(|slot| match slot.in_use {
                        Some(true) => format!("{}: em uso", slot.name),
                        Some(false) => format!("{}: livre", slot.name),
                        None => slot.name.clone(),
                    });
                    let lines: Vec<String> = lines.collect();
                    provided((!lines.is_empty()).then(|| lines.join("\n")))
                }),
            );
        let state = platform::firmware_state();
        out.from(Source::DeviceManager, Origin::Detected)
            .text(metric::BOARD_CHIPSET, state.chipset)
            .from(Source::OperatingSystem, Origin::Detected)
            .text(metric::BIOS_MODE, state.mode)
            .text(metric::BIOS_TPM, state.tpm)
            .from(Source::Registry, Origin::Detected)
            .text(
                metric::BIOS_SECURE_BOOT,
                state
                    .secure_boot
                    .map(|on| if on { "Ativado" } else { "Desativado" }),
            );
        out.from(Source::OperatingSystem, Origin::Measured);
        for sensors in [
            metric::BOARD_TEMPERATURES,
            metric::BOARD_VOLTAGES,
            metric::BOARD_FANS,
        ] {
            out.text::<&str>(sensors, Err(needs_driver()));
        }
        Ok(out.finish())
    }
}

/// O SMBIOS usa mês/dia/ano. Outro formato é mantido como veio.
fn brazilian_date(date: &str) -> String {
    match date.split('/').collect::<Vec<_>>()[..] {
        [month, day, year] if year.len() == 4 => format!("{day}/{month}/{year}"),
        _ => date.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::brazilian_date;

    #[test]
    fn dates_are_reordered_only_when_recognized() {
        assert_eq!(brazilian_date("08/21/2024"), "21/08/2024");
        assert_eq!(brazilian_date("08/21/24"), "08/21/24");
        assert_eq!(brazilian_date("2024-08-21"), "2024-08-21");
    }
}
