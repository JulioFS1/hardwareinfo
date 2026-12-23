//! Placas de vídeo: identificação de cada placa física.

use eframe::egui::Ui;

use super::widgets::{GAP, empty, panel, properties};
use crate::{
    app::state::AppState,
    core::metrics::{Metric, metric},
};

const IDENTITY: &[(&str, Metric)] = &[
    ("Fabricante do chip", metric::GPU_VENDOR),
    ("Fabricante da placa", metric::GPU_BOARD_VENDOR),
    ("Arquitetura", metric::GPU_ARCHITECTURE),
    ("Unidades de shader", metric::GPU_CORES),
    ("Identificador PCI", metric::GPU_PCI_ID),
    ("Subsistema", metric::GPU_SUBSYSTEM),
    ("Revisão", metric::GPU_REVISION),
    ("Posição", metric::GPU_LOCATION),
    ("Driver", metric::GPU_DRIVER),
    ("Data do driver", metric::GPU_DRIVER_DATE),
    ("VBIOS", metric::GPU_VBIOS),
];

const MEMORY_AND_LINK: &[(&str, Metric)] = &[
    ("VRAM dedicada", metric::GPU_DEDICATED),
    ("Memória compartilhada", metric::GPU_SHARED),
    ("Barramento da memória", metric::GPU_BUS_WIDTH),
    ("Link PCIe atual", metric::GPU_LINK),
    ("Link PCIe máximo", metric::GPU_LINK_MAX),
    ("Resizable BAR", metric::GPU_REBAR),
    ("Clock máximo do núcleo", metric::GPU_MAX_CORE),
    ("Clock máximo da memória", metric::GPU_MAX_MEMORY),
];

pub fn show(ui: &mut Ui, state: &mut AppState) {
    ui.spacing_mut().item_spacing.y = GAP;
    let gpus = state.store.devices("gpu");
    if gpus.is_empty() {
        return empty(
            ui,
            state,
            "gpu",
            "Nenhuma placa de vídeo PCI foi detectada.",
        );
    }
    for gpu in gpus {
        let name = state.text(&gpu, metric::GPU_NAME);
        let name = name.unwrap_or_else(|| "Placa de vídeo sem nome".into());
        panel(ui, &name, |ui| properties(ui, state, &gpu, IDENTITY, true));
        let title = format!("Memória e link: {name}");
        panel(ui, &title, |ui| {
            properties(ui, state, &gpu, MEMORY_AND_LINK, true);
        });
    }
}
