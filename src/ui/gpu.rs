//! Placas de vídeo: sensores e identificação de cada placa física.

use eframe::egui::Ui;

use super::widgets::{GAP, empty, panel, properties, trend_panel};
use crate::{
    app::state::AppState,
    core::metrics::{DeviceId, Metric, metric},
};

const SENSORS: &[(&str, Metric)] = &[
    ("Clock do núcleo", metric::GPU_CLOCK),
    ("Clock da memória", metric::GPU_MEMORY_CLOCK),
    ("Consumo", metric::GPU_POWER),
    ("Limite de consumo", metric::GPU_POWER_LIMIT),
    ("Consumo sobre o limite", metric::GPU_POWER_LOAD),
    ("Temperatura da memória", metric::GPU_MEMORY_TEMPERATURE),
    ("Reduz o clock a", metric::GPU_SLOWDOWN),
    ("Desliga a", metric::GPU_SHUTDOWN),
    ("Clock limitado por", metric::GPU_LIMITED_BY),
    ("Estado de desempenho", metric::GPU_STATE),
];

const USAGE: &[(&str, Metric)] = &[
    ("3D", metric::GPU_USAGE_3D),
    ("Compute", metric::GPU_USAGE_COMPUTE),
    ("Codificação de vídeo", metric::GPU_USAGE_ENCODE),
    ("Decodificação de vídeo", metric::GPU_USAGE_DECODE),
    ("VRAM em uso", metric::GPU_VRAM_USED),
    ("Ocupação da VRAM", metric::GPU_VRAM_USAGE),
    ("Compartilhada em uso", metric::GPU_SHARED_USED),
];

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
        ui.spacing_mut().item_spacing.x = GAP;
        ui.columns_const(|[left, right]| {
            let title = format!("{name}: uso");
            trend_panel(left, state, &title, &gpu, metric::GPU_USAGE, 130.0);
            let title = format!("{name}: temperatura");
            trend_panel(right, state, &title, &gpu, metric::GPU_TEMPERATURE, 130.0);
        });
        panel(ui, &format!("Sensores: {name}"), |ui| {
            ui.spacing_mut().item_spacing.x = 28.0;
            ui.columns_const(|[left, right]| {
                properties(left, state, &gpu, SENSORS, false);
                fans(left, state, &gpu);
                properties(right, state, &gpu, USAGE, false);
            });
        });
        panel(ui, &format!("Identificação: {name}"), |ui| {
            properties(ui, state, &gpu, IDENTITY, true);
        });
        let title = format!("Memória e link: {name}");
        panel(ui, &title, |ui| {
            properties(ui, state, &gpu, MEMORY_AND_LINK, true);
        });
    }
}

fn fans(ui: &mut Ui, state: &AppState, gpu: &DeviceId) {
    let fans = state.store.devices(&gpu.child("fan").0);
    for (index, fan) in fans.iter().enumerate() {
        let number = index + 1;
        let (percent, rpm) = (
            format!("Ventoinha {number}"),
            format!("Rotação da ventoinha {number}"),
        );
        let rows = [
            (percent.as_str(), metric::FAN_PERCENT),
            (rpm.as_str(), metric::FAN_RPM),
        ];
        properties(ui, state, fan, &rows, false);
    }
}
