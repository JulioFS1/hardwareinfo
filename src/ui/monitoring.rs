//! Indicadores escolhidos pelo usuário, um gráfico para cada.
//!
//! Os gráficos têm a mesma escala de tempo e compartilham o cursor, para
//! comparar componentes sem sobrepor unidades diferentes.

use eframe::egui::{RichText, Ui};

use super::{
    theme::{self, palette},
    widgets::{GAP, panel, toggle, trend_panel},
};
use crate::app::{
    state::AppState,
    watch::{self, Group, Watch},
};

pub fn show(ui: &mut Ui, state: &mut AppState) {
    ui.spacing_mut().item_spacing.y = GAP;
    let groups = watch::available(&state.store);
    let mut settings = state.settings.clone();
    panel(ui, "Indicadores", |ui| {
        ui.spacing_mut().item_spacing.y = 5.0;
        for group in &groups {
            choose(ui, group, &mut settings.watched);
        }
    });
    let chosen: Vec<_> = groups
        .iter()
        .flat_map(|group| group.indicators.iter().map(move |i| (group, i)))
        .filter(|(_, i)| settings.watched.contains(&Watch::new(&i.device, i.metric)))
        .collect();
    if chosen.is_empty() {
        let hint = "Escolha ao menos um indicador para ver os gráficos.";
        ui.label(RichText::new(hint).color(palette(ui).muted));
    }
    let columns = if ui.available_width() >= 760.0 { 2 } else { 1 };
    ui.spacing_mut().item_spacing.x = GAP;
    for row in chosen.chunks(columns) {
        ui.columns(columns, |cells| {
            for (ui, (group, indicator)) in cells.iter_mut().zip(row) {
                let title = format!("{}: {}", group.name, indicator.label);
                trend_panel(
                    ui,
                    state,
                    &title,
                    &indicator.device,
                    indicator.metric,
                    120.0,
                );
            }
        });
    }
    state.update_settings(settings);
}

fn choose(ui: &mut Ui, group: &Group, watched: &mut Vec<Watch>) {
    let p = palette(ui);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        let name = RichText::new(&group.name).font(theme::medium(12.5));
        ui.label(name.color(p.muted));
        for indicator in &group.indicators {
            let watch = Watch::new(&indicator.device, indicator.metric);
            let selected = watched.contains(&watch);
            if toggle(ui, indicator.label, selected).clicked() {
                if selected {
                    watched.retain(|w| *w != watch);
                } else {
                    watched.push(watch);
                }
            }
        }
    });
}
