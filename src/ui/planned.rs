//! Página de um módulo ainda não implementado: o que virá, em qual fase, e se
//! esta máquina oferece as fontes necessárias.

use eframe::egui::{RichText, Ui};

use super::{
    theme::palette,
    widgets::{GAP, Level, panel, status_row},
};
use crate::app::{navigation::Page, state::AppState};

pub fn show(ui: &mut Ui, state: &mut AppState, page: Page) {
    let Some(plan) = page.plan() else {
        return;
    };
    ui.spacing_mut().item_spacing.y = GAP;
    panel(
        ui,
        &format!("Módulo previsto para a Fase {}", plan.phase),
        |ui| {
            for item in plan.items {
                ui.label(RichText::new(*item).color(palette(ui).text));
            }
        },
    );
    let sources: Vec<_> = state
        .probes
        .items()
        .filter(|(probe, _)| plan.sources.contains(&probe.id))
        .collect();
    if sources.is_empty() {
        return;
    }
    panel(ui, "Fontes disponíveis nesta máquina", |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for (probe, entry) in sources {
            match entry {
                Some(e) => status_row(ui, e.status.into(), probe.name, e.status.label(), &e.detail),
                None => status_row(ui, Level::Neutral, probe.name, "Verificando", ""),
            };
        }
    });
}
