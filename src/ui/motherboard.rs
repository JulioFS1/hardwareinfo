//! Placa-mãe e BIOS/UEFI.

use eframe::egui::Ui;

use super::widgets::{GAP, panel, properties, property};
use crate::{
    app::{
        sensors::{self, Category},
        state::AppState,
        watch,
    },
    collectors,
    core::metrics::{DeviceId, metric},
};

pub fn show(ui: &mut Ui, state: &mut AppState) {
    ui.spacing_mut().item_spacing.y = GAP;
    let sections: [(&str, &[_]); 2] = [
        (
            "Placa-mãe",
            &[
                ("Fabricante", metric::BOARD_VENDOR),
                ("Modelo", metric::BOARD_MODEL),
                ("Revisão", metric::BOARD_REVISION),
                ("Chipset", metric::BOARD_CHIPSET),
                ("Número de série", metric::BOARD_SERIAL),
                ("Slots de expansão", metric::BOARD_SLOTS),
            ],
        ),
        (
            "BIOS/UEFI",
            &[
                ("Fabricante", metric::BIOS_VENDOR),
                ("Versão", metric::BIOS_VERSION),
                ("Data", metric::BIOS_DATE),
                ("Versão SMBIOS", metric::BIOS_SMBIOS),
                ("Modo de inicialização", metric::BIOS_MODE),
                ("Secure Boot", metric::BIOS_SECURE_BOOT),
                ("TPM", metric::BIOS_TPM),
            ],
        ),
    ];
    for (title, rows) in sections {
        panel(ui, title, |ui| {
            properties(ui, state, &DeviceId::BOARD, rows, true);
        });
    }
    panel(ui, "Sensores", |ui| sensors(ui, state));
}

/// Leituras da própria placa ou, na falta delas, o motivo.
fn sensors(ui: &mut Ui, state: &AppState) {
    ui.spacing_mut().item_spacing.y = 0.0;
    for sensor in sensors::all(&state.store) {
        let external = watch::external_name(&state.store, &sensor.device);
        let label = match (&external, sensor.category) {
            (Some((part, name)), _) if part == collectors::BOARD_PART => name.as_str(),
            (None, Category::Temperature | Category::Voltage | Category::Fan)
                if sensor.device == DeviceId::BOARD =>
            {
                sensor.label
            }
            _ => continue,
        };
        let sample = state.store.latest(&sensor.device, sensor.metric);
        property(ui, label, sample, true);
    }
}
