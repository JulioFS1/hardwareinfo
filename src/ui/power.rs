//! Fonte de energia, consumo medido e baterias.

use eframe::egui::{RichText, Ui};

use super::{
    theme::palette,
    widgets::{GAP, panel, properties, trend_panel},
};
use crate::{
    app::state::AppState,
    core::metrics::{DeviceId, Metric, metric},
};

const BATTERY: &[(&str, Metric)] = &[
    ("Estado", metric::BATTERY_STATE),
    ("Carga restante", metric::BATTERY_REMAINING),
    ("Capacidade atual", metric::BATTERY_FULL),
    ("Capacidade de projeto", metric::BATTERY_DESIGN),
    ("Desgaste", metric::BATTERY_WEAR),
    ("Ciclos", metric::BATTERY_CYCLES),
    ("Potência", metric::BATTERY_RATE),
    ("Tensão", metric::BATTERY_VOLTAGE),
    ("Temperatura", metric::BATTERY_TEMPERATURE),
    ("Tempo estimado", metric::BATTERY_TIME),
];

pub fn show(ui: &mut Ui, state: &mut AppState) {
    ui.spacing_mut().item_spacing.y = GAP;
    let batteries = state.store.devices("battery");
    panel(ui, "Alimentação", |ui| {
        let rows = [("Fonte atual", metric::POWER_SOURCE)];
        properties(ui, state, &DeviceId::POWER, &rows, true);
        let rows = [("Processador", metric::CPU_POWER)];
        properties(ui, state, &DeviceId::CPU, &rows, true);
        for gpu in state.store.devices("gpu") {
            let rows = [
                ("Placa de vídeo", metric::GPU_POWER),
                ("Limite da placa de vídeo", metric::GPU_POWER_LIMIT),
            ];
            properties(ui, state, &gpu, &rows, true);
        }
        if batteries.is_empty() {
            ui.add_space(8.0);
            let text = "Nenhuma bateria detectada.";
            ui.label(RichText::new(text).color(palette(ui).muted));
        }
    });
    for (index, battery) in batteries.iter().enumerate() {
        let name = match batteries.len() {
            1 => "Bateria".to_owned(),
            _ => format!("Bateria {}", index + 1),
        };
        let title = format!("{name}: carga");
        trend_panel(ui, state, &title, battery, metric::BATTERY_CHARGE, 130.0);
        panel(ui, &name, |ui| {
            properties(ui, state, battery, BATTERY, true)
        });
    }
}
