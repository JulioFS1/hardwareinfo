//! Sistema operacional e computador.

use eframe::egui::Ui;

use super::widgets::{GAP, panel, properties};
use crate::{
    app::state::AppState,
    core::metrics::{DeviceId, metric},
};

pub fn show(ui: &mut Ui, state: &mut AppState) {
    ui.spacing_mut().item_spacing.y = GAP;
    panel(ui, "Computador", |ui| {
        let rows = [
            ("Fabricante", metric::SYSTEM_VENDOR),
            ("Modelo", metric::SYSTEM_MODEL),
        ];
        properties(ui, state, &DeviceId::SYSTEM, &rows, true);
    });
    panel(ui, "Sistema operacional", |ui| {
        properties(
            ui,
            state,
            &DeviceId::SYSTEM,
            &[
                ("Nome do computador", metric::HOST_NAME),
                ("Sistema", metric::OS_NAME),
                ("Versão do kernel", metric::OS_KERNEL),
                ("Arquitetura", metric::ARCH),
                ("Tempo de atividade", metric::UPTIME),
            ],
            true,
        );
    });
}
