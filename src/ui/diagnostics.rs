//! Situação dos coletores e das APIs desta máquina.

use eframe::egui::{RichText, Ui};

use super::{
    theme::palette,
    widgets::{GAP, Level, copy, health, panel, properties, status_row},
};
use crate::{
    app::{logging, state::AppState},
    core::metrics::{DeviceId, metric},
};

pub fn show(ui: &mut Ui, state: &mut AppState) {
    ui.spacing_mut().item_spacing.y = GAP;
    actions(ui, state);
    panel(ui, "APIs e fontes de dados", |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for (probe, entry) in state.probes.items() {
            let row = match entry {
                Some(e) => status_row(ui, e.status.into(), probe.name, e.status.label(), &e.detail),
                None => status_row(ui, Level::Neutral, probe.name, "Verificando", ""),
            };
            row.on_hover_text(probe.purpose);
        }
    });
    panel(ui, "Coletores", |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for (info, current) in state.collectors() {
            let (level, label, detail) = health(current);
            let detail = if detail.is_empty() {
                let interval = state.interval(info);
                interval.map_or("uma vez, ao abrir".into(), |i| {
                    format!("a cada {} s", i.as_secs())
                })
            } else {
                detail
            };
            status_row(ui, level, info.name, label, &detail);
        }
    });
    panel(ui, "Consumo do aplicativo", |ui| {
        let rows = [("CPU", metric::APP_CPU), ("Memória", metric::APP_MEMORY)];
        properties(ui, state, &DeviceId::APP, &rows, true);
    });
    if let Some(dir) = logging::directory() {
        let text = format!("Logs em {}", dir.display());
        ui.label(RichText::new(text).small().color(palette(ui).muted));
    }
}

fn actions(ui: &mut Ui, state: &mut AppState) {
    let done = state.probes.is_done();
    ui.horizontal(|ui| {
        ui.add_enabled_ui(done, |ui| {
            if ui.button("Copiar diagnóstico").clicked() {
                match serde_json::to_string_pretty(&state.compat_report()) {
                    Ok(json) => copy(ui, json),
                    Err(error) => state.notice = Some(format!("Não foi possível copiar: {error}")),
                }
            }
            if ui.button("Salvar em arquivo").clicked() {
                state.notice = Some(match state.save_compat_report() {
                    Ok(path) => format!("Salvo em {}", path.display()),
                    Err(error) => format!("Não foi possível salvar: {error}"),
                });
            }
            if ui.button("Verificar de novo").clicked() {
                state.restart_probes();
            }
        });
        let note = "Inclui os componentes detectados, sem nome do computador nem números de série.";
        ui.label(RichText::new(note).small().color(palette(ui).muted));
    });
}
