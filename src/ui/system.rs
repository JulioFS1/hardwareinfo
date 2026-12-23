//! Sistema operacional e computador.

use eframe::egui::Ui;

use super::widgets::{panel, properties};
use crate::{
    app::state::AppState,
    core::metrics::{DeviceId, metric},
};

pub fn show(ui: &mut Ui, state: &mut AppState) {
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
