//! Configuração do painel flutuante, com uma prévia do que ele mostra.

use eframe::egui::{self, Align, Color32, Frame, Layout, Margin, RichText, Stroke, Ui, vec2};

use super::{
    monitoring::choose,
    theme::{self, palette},
    widgets::{GAP, Level, choices, panel, setting_row, status_row},
};
use crate::{
    app::{
        overlay::{OPACITY_CHOICES, TEXT_CHOICES, scene},
        state::AppState,
        watch,
    },
    core::overlay::{Corner, Scene, Tone},
};

const BACKGROUND: Color32 = Color32::from_rgb(0x10, 0x17, 0x26);
const ALERT: Color32 = Color32::from_rgb(0xFF, 0xB4, 0x3C);

/// `error` é o motivo de o painel não ter aberto.
pub fn show(ui: &mut Ui, state: &mut AppState, error: Option<&str>) {
    ui.spacing_mut().item_spacing.y = GAP;
    let mut settings = state.settings.clone();
    let view = &mut settings.overlay;
    panel(ui, "Painel", |ui| {
        setting_row(ui, "Mostrar", |ui| {
            let answers = [(false, "Não".to_owned()), (true, "Sim".to_owned())];
            choices(ui, "painel", &mut view.on, answers);
            let note = "Também pelo menu do ícone na bandeja.";
            ui.label(RichText::new(note).color(palette(ui).muted));
        });
        setting_row(ui, "Canto da tela", |ui| {
            let label = |corner| match corner {
                Corner::TopLeft => "Superior esquerdo",
                Corner::TopRight => "Superior direito",
                Corner::BottomLeft => "Inferior esquerdo",
                Corner::BottomRight => "Inferior direito",
            };
            let options = Corner::ALL.map(|corner| (corner, label(corner).to_owned()));
            choices(ui, "canto", &mut view.corner, options);
        });
        setting_row(ui, "Letra", |ui| {
            let options = TEXT_CHOICES.map(|(size, label)| (size, label.to_owned()));
            choices(ui, "letra", &mut view.text_size, options);
        });
        setting_row(ui, "Opacidade", |ui| {
            let options = OPACITY_CHOICES.map(|value| (value, format!("{value}%")));
            choices(ui, "opacidade", &mut view.opacity, options);
        });
        if let Some(error) = error.filter(|_| view.on) {
            status_row(ui, Level::Warning, "O painel não abriu", "", error);
        }
        let hint = "O painel fica acima das outras janelas e deixa os cliques passarem. Ele não interfere em outros programas, por isso não aparece sobre jogos em tela cheia exclusiva. Nesses jogos, use o modo janela sem bordas.";
        ui.label(RichText::new(hint).color(palette(ui).muted));
    });
    panel(ui, "Prévia", |ui| preview(ui, &scene(state)));
    let groups = watch::available(&state.store);
    panel(ui, "Indicadores", |ui| {
        ui.spacing_mut().item_spacing.y = 5.0;
        for group in &groups {
            choose(ui, group, &mut view.items);
        }
    });
    state.update_settings(settings);
}

fn preview(ui: &mut Ui, scene: &Scene) {
    let size = f32::from(scene.text_size);
    let frame = Frame::new()
        .fill(BACKGROUND)
        .stroke(Stroke::new(1.0, palette(ui).border))
        .inner_margin(Margin::same(9));
    frame.show(ui, |ui| {
        egui::Grid::new("previa-do-painel")
            .spacing(vec2(size, size * 0.25))
            .show(ui, |ui| {
                for line in &scene.lines {
                    let name = RichText::new(&line.name).font(theme::medium(size));
                    ui.label(name.color(theme::NAV_TEXT));
                    for cell in &line.cells {
                        let color = match cell.tone {
                            Tone::Normal => Color32::WHITE,
                            Tone::Muted => theme::NAV_GROUP,
                            Tone::Alert => ALERT,
                        };
                        let text = RichText::new(&cell.text).font(theme::mono_medium(size));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(text.color(color))
                        });
                    }
                    ui.end_row();
                }
            });
    });
}
