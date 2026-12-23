//! Memória física: utilização e totais.

use eframe::egui::Ui;

use super::widgets::{GAP, panel, properties, usage_panel};
use crate::{
    app::state::AppState,
    core::metrics::{DeviceId, metric},
};

pub fn show(ui: &mut Ui, state: &mut AppState) {
    ui.spacing_mut().item_spacing.y = GAP;
    usage_panel(
        ui,
        state,
        "Utilização",
        "memory",
        &DeviceId::MEMORY,
        metric::MEM_USAGE,
    );
    panel(ui, "Memória física", |ui| {
        properties(
            ui,
            state,
            &DeviceId::MEMORY,
            &[
                ("Total visível", metric::MEM_TOTAL),
                ("Em utilização", metric::MEM_USED),
                ("Disponível", metric::MEM_AVAILABLE),
            ],
            true,
        );
    });
}
