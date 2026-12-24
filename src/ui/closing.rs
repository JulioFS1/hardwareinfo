//! Janela que fecha um aplicativo escolhido na lista de uso.

use eframe::egui::{Align2, Button, RichText, ScrollArea, Sense, Stroke, Ui, pos2, vec2};

use super::{
    theme::{self, palette},
    treemap::elide,
    widgets::{Level, copy_menu, dialog, dialog_buttons, divider, toggle},
};
use crate::app::{
    closing::{Method, Stage, Target, protection},
    format,
    state::AppState,
};

const WIDTH: f32 = 560.0;

/// O que o usuário decidiu neste quadro.
enum Action {
    Dismiss,
    Close(Method),
}

pub fn show(ui: &Ui, state: &mut AppState) {
    let Some(target) = &mut state.closing.target else {
        return;
    };
    let title = format!("Fechar {}", target.name);
    let mut action = None;
    if dialog(ui, &title, WIDTH, |ui| action = content(ui, target)) {
        action = Some(Action::Dismiss);
    }
    match action {
        Some(Action::Dismiss) => state.closing.target = None,
        Some(Action::Close(method)) => state.closing.close(method),
        None => {}
    }
}

fn content(ui: &mut Ui, target: &mut Target) -> Option<Action> {
    let p = palette(ui);
    let note = |ui: &mut Ui, text: &str| {
        ui.label(RichText::new(text).font(theme::sans(12.5)).color(p.muted));
    };
    let busy = !matches!(target.stage, Stage::Choosing);
    if target.processes.is_empty() {
        if busy {
            note(ui, "Procurando os processos…");
        }
    } else {
        processes(ui, target, !busy);
        ui.add_space(6.0);
        if target.processes.iter().all(|p| protection(p).is_some()) {
            note(
                ui,
                "Este aplicativo é protegido: fechá-lo poderia travar o Windows ou este programa.",
            );
        } else if target.confirming_force {
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
                Level::Warning.paint(ui.painter(), rect.center(), p);
                ui.label(
                    RichText::new("O que não foi salvo será perdido. Forçar mesmo assim?")
                        .font(theme::medium(13.0))
                        .color(p.text),
                );
            });
        } else {
            note(
                ui,
                "Fechar pede ao aplicativo que se encerre, e ele pode perguntar se você quer salvar.",
            );
        }
    }
    if let Some(message) = &target.message {
        ui.label(RichText::new(message).color(p.text));
    }
    let ready = !busy && !target.chosen.is_empty();
    let mut action = None;
    dialog_buttons(ui, |ui| {
        let size = vec2(0.0, 28.0);
        if target.processes.is_empty() && !busy {
            if ui.add(Button::new("OK").min_size(size)).clicked() {
                action = Some(Action::Dismiss);
            }
            return;
        }
        let main = Button::new("Fechar aplicativo")
            .min_size(size)
            .stroke(Stroke::new(1.5, theme::CYAN));
        if target.confirming_force {
            let force = Button::new("Sim, forçar")
                .min_size(size)
                .stroke(Stroke::new(1.5, p.critical));
            if ui.add_enabled(ready, force).clicked() {
                action = Some(Action::Close(Method::Force));
            }
            if ui.add(Button::new("Voltar").min_size(size)).clicked() {
                target.confirming_force = false;
            }
            return;
        }
        if ui.add_enabled(ready, main).clicked() {
            action = Some(Action::Close(Method::Ask));
        }
        let force = Button::new("Forçar encerramento").min_size(size);
        if ui.add_enabled(ready, force).clicked() {
            target.confirming_force = true;
        }
        if ui.add(Button::new("Cancelar").min_size(size)).clicked() {
            action = Some(Action::Dismiss);
        }
        if matches!(target.stage, Stage::Closing(_)) {
            ui.label(RichText::new("Fechando…").color(p.muted));
        }
    });
    action
}

/// Processos do aplicativo. Um clique marca ou desmarca.
fn processes(ui: &mut Ui, target: &mut Target, enabled: bool) {
    let p = palette(ui);
    let closable: Vec<u32> = target
        .processes
        .iter()
        .filter(|process| protection(process).is_none())
        .map(|process| process.id)
        .collect();
    ui.horizontal(|ui| {
        let text = format!(
            "{} de {} processos marcados",
            target.chosen.len(),
            target.processes.len()
        );
        ui.label(RichText::new(text).color(p.muted));
        if closable.len() > 1 && enabled {
            let all = target.chosen.len() == closable.len();
            if toggle(ui, "Marcar todos", all).clicked() {
                target.chosen = if all {
                    Default::default()
                } else {
                    closable.iter().copied().collect()
                };
            }
        }
    });
    ScrollArea::vertical().max_height(230.0).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for process in &target.processes {
            let reason = protection(process);
            let size = vec2(ui.available_width() - 10.0, 27.0);
            let sense = if reason.is_none() && enabled {
                Sense::click()
            } else {
                Sense::hover()
            };
            let (rect, response) = ui.allocate_exact_size(size, sense);
            let painter = ui.painter_at(rect);
            if response.hovered() && response.sense.senses_click() {
                painter.rect_filled(rect, 0.0, p.background);
            }
            let y = rect.center().y;
            let chosen = target.chosen.contains(&process.id);
            let level = if chosen { Level::Ok } else { Level::Neutral };
            level.paint(&painter, pos2(rect.left() + 8.0, y), p);
            let memory = format::bytes(process.memory as f64);
            let detail = match reason {
                Some(reason) => format!("{reason}   {memory}"),
                None => memory,
            };
            let right = pos2(rect.right(), y);
            let font = theme::mono(12.0);
            let detail = painter.text(right, Align2::RIGHT_CENTER, detail, font, p.muted);
            let name = format!("{}  ({})", process.executable, process.id);
            let font = theme::sans(13.0);
            let left = rect.left() + 22.0;
            let name = elide(ui, &name, font.clone(), detail.left() - left - 8.0);
            painter.text(pos2(left, y), Align2::LEFT_CENTER, name, font, p.text);
            divider(&painter, rect, p);
            copy_menu(
                &response,
                &format!("{} ({})", process.executable, process.id),
            );
            if response.clicked() && !target.chosen.remove(&process.id) {
                target.chosen.insert(process.id);
            }
        }
    });
}
