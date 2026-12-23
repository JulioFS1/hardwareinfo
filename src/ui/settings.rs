//! Preferências. Cada mudança é aplicada e gravada na hora.

use eframe::egui::{Align, Layout, RichText, Ui, vec2};

use super::{
    theme::palette,
    widgets::{GAP, choices, panel},
};
use crate::app::{
    settings::{HISTORY_CHOICES, INTERVAL_CHOICES, SCALE_CHOICES, ThemeChoice},
    state::AppState,
};

pub fn show(ui: &mut Ui, state: &mut AppState) {
    ui.spacing_mut().item_spacing.y = GAP;
    let mut settings = state.settings.clone();
    panel(ui, "Interface", |ui| {
        row(ui, "Tema", |ui| {
            let options = [
                (ThemeChoice::Light, "Claro".into()),
                (ThemeChoice::Dark, "Escuro".into()),
            ];
            choices(ui, "tema", &mut settings.theme, options);
        });
        row(ui, "Escala", |ui| {
            let options = SCALE_CHOICES.map(|s| (s, format!("{:.0}%", s * 100.0)));
            choices(ui, "escala", &mut settings.scale, options);
        });
    });
    panel(ui, "Monitoramento", |ui| {
        row(ui, "Histórico em memória", |ui| {
            let options = HISTORY_CHOICES.map(|m| (m, format!("{m} min")));
            choices(ui, "historico", &mut settings.history_minutes, options);
        });
        for (info, _) in state.collectors() {
            let Some(before) = state.interval(info).map(|i| i.as_secs()) else {
                continue;
            };
            row(ui, &format!("Intervalo: {}", info.name), |ui| {
                let mut seconds = before;
                let minimum = info.min_interval.as_secs();
                let options = INTERVAL_CHOICES
                    .into_iter()
                    .filter(|s| *s >= minimum)
                    .map(|s| (s, format!("{s} s")));
                choices(ui, info.id, &mut seconds, options);
                if seconds != before {
                    settings.intervals.insert(info.id.into(), seconds);
                }
            });
        }
    });
    let version = concat!("Hardware Monitor ", env!("CARGO_PKG_VERSION"));
    ui.label(RichText::new(version).small().color(palette(ui).muted));
    state.update_settings(settings);
}

fn row(ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        let layout = Layout::left_to_right(Align::Center);
        ui.allocate_ui_with_layout(vec2(230.0, 28.0), layout, |ui| {
            ui.set_min_width(230.0);
            ui.label(RichText::new(label).color(palette(ui).text));
        });
        add(ui);
    });
}
