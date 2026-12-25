//! Indicadores escolhidos pelo usuário, um gráfico para cada.
//!
//! Os gráficos têm a mesma escala de tempo e compartilham o cursor, para
//! comparar componentes sem sobrepor unidades diferentes.

use eframe::egui::{RichText, Ui};

use super::{
    charts::{self, Window},
    theme::{self, palette},
    widgets::{GAP, choices, panel, stats_text, toggle, trend_panel},
};
use crate::app::{
    past::Range,
    state::AppState,
    watch::{self, Group, Watch},
};

pub fn show(ui: &mut Ui, state: &mut AppState) {
    ui.spacing_mut().item_spacing.y = GAP;
    let groups = watch::available(&state.store);
    let mut settings = state.settings.clone();
    period(ui, state);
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
    if state.past.range != Range::Now {
        past(ui, state, &settings.watched);
        state.update_settings(settings);
        return;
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

fn period(ui: &mut Ui, state: &mut AppState) {
    ui.horizontal(|ui| {
        let ranges = Range::ALL.map(|range| (range, range.label().to_owned()));
        choices(ui, "periodo", &mut state.past.range, ranges);
        if state.past.range != Range::Now {
            let hint = "Média de cada minuto ou mais, do histórico guardado em disco.";
            muted(ui, hint);
        }
    });
}

fn muted(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).color(palette(ui).muted));
}

/// Gráficos do histórico em disco, dos mesmos indicadores.
fn past(ui: &mut Ui, state: &AppState, watched: &[Watch]) {
    if state.archive.is_none() {
        muted(
            ui,
            &match &state.archive_error {
                Some(error) => format!("O histórico em disco não está disponível: {error}"),
                None => "O histórico em disco está desligado nas Configurações.".into(),
            },
        );
        return;
    }
    let history = match &state.past.data {
        None => return muted(ui, "Lendo o histórico"),
        Some(Err(error)) => return muted(ui, error),
        Some(Ok(history)) => history,
    };
    let mut chosen: Vec<_> = history
        .series
        .iter()
        .filter(|series| {
            let same = |w: &Watch| w.device == series.key.device && w.metric == series.key.metric;
            watched.iter().any(same)
        })
        .collect();
    chosen.sort_by_key(|series| (watch::position(&series.key.metric), &series.key.name));
    if chosen.is_empty() {
        muted(
            ui,
            "Ainda não há histórico destes indicadores neste período. O primeiro ponto aparece depois de um ou dois minutos de monitoramento.",
        );
    }
    let columns = if ui.available_width() >= 760.0 { 2 } else { 1 };
    ui.spacing_mut().item_spacing.x = GAP;
    for row in chosen.chunks(columns) {
        ui.columns(columns, |cells| {
            for (ui, series) in cells.iter_mut().zip(row) {
                let label = watch::label(&series.key.metric).unwrap_or(&series.key.metric);
                panel(ui, &format!("{}: {label}", series.key.name), |ui| {
                    let text = RichText::new(stats_text(series.stats, series.unit));
                    let color = palette(ui).muted;
                    ui.label(text.font(theme::mono(11.5)).color(color));
                    let window = Window {
                        span: history.to - history.from,
                        end: Some(history.to),
                    };
                    charts::history(ui, &series.points, window, 130.0, series.unit);
                });
            }
        });
    }
}

/// Botões para escolher os indicadores de um componente.
pub fn choose(ui: &mut Ui, group: &Group, watched: &mut Vec<Watch>) {
    let p = palette(ui);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        let name = RichText::new(&group.name).font(theme::medium(12.5));
        ui.label(name.color(p.muted));
        for indicator in &group.indicators {
            let watch = Watch::new(&indicator.device, indicator.metric);
            let selected = watched.contains(&watch);
            if toggle(ui, &indicator.label, selected).clicked() {
                if selected {
                    watched.retain(|w| *w != watch);
                } else {
                    watched.push(watch);
                }
            }
        }
    });
}
