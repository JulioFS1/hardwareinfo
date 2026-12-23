//! Placa-mãe e BIOS/UEFI.

use eframe::egui::Ui;

use super::widgets::{GAP, panel, properties};
use crate::{
    app::state::AppState,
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
}
