//! Aviso do modo seguro, acima da página aberta.

use eframe::egui::{Frame, Margin, RichText, Stroke, Ui};

use super::{
    theme::{self, palette},
    widgets::{dialog, dialog_buttons},
};
use crate::{app::state::AppState, core::trial::Summary};

pub fn show(ui: &mut Ui, state: &mut AppState) {
    let Some(summary) = state.safe_mode() else {
        return;
    };
    let text = if let Some(name) = &summary.trying {
        format!(
            "Modo seguro: testando {name}. {} prontas.",
            summary.approved
        )
    } else if !summary.consent {
        "Modo seguro: só as leituras básicas estão ligadas.".into()
    } else if !summary.blocked.is_empty() {
        let names = summary.blocked.join(", ");
        format!("Desligado porque o computador travou durante a leitura: {names}.")
    } else {
        return;
    };
    let p = palette(ui);
    let frame = Frame::new()
        .fill(p.surface)
        .stroke(Stroke::new(1.0, p.border))
        .inner_margin(Margin::symmetric(12, 8));
    frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(text).color(p.text));
            if summary.trying.is_none() && ui.button(action(&summary)).clicked() {
                state.confirming_trial = true;
            }
        });
    });
    if state.confirming_trial {
        confirm(ui, state, &summary);
    }
}

fn action(summary: &Summary) -> &'static str {
    if summary.consent {
        "Tentar de novo"
    } else {
        "Testar as outras leituras"
    }
}

fn confirm(ui: &Ui, state: &mut AppState, summary: &Summary) {
    let mut start = false;
    let mut cancel = false;
    let closed = dialog(ui, "Testar as leituras", 440.0, |ui| {
        let text = "Cada peça é consultada separadamente, o que leva cerca de um minuto. \
            Se um driver tiver defeito, o computador pode travar. Salve o que estiver \
            aberto antes de começar.\n\n\
            Se travar, desligue o computador pelo botão e abra o programa de novo. A leitura \
            que travou ficará desligada.";
        let text = RichText::new(text).font(theme::sans(13.0));
        ui.label(text.color(palette(ui).muted));
        dialog_buttons(ui, |ui| {
            start = ui.button("Começar").clicked();
            cancel = ui.button("Cancelar").clicked();
        });
    });
    if start {
        state.start_trial(!summary.consent);
    }
    if start || cancel || closed {
        state.confirming_trial = false;
    }
}
