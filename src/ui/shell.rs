//! Moldura da janela: barra lateral, cabeçalho e área de conteúdo.

use eframe::egui::{
    Align, Align2, Button, CentralPanel, Frame, Layout, Margin, Panel, RichText, ScrollArea, Sense,
    Stroke, Ui, pos2, vec2,
};

use super::{
    icons::{self, Icon},
    theme::{self, palette},
    widgets::Level,
};
use crate::app::{
    navigation::{Page, SECTIONS},
    state::AppState,
};

const EXPANDED: f32 = 208.0;
const COLLAPSED: f32 = 52.0;

pub fn sidebar(ui: &mut Ui, state: &mut AppState) {
    let collapsed = state.settings.sidebar_collapsed;
    let width = if collapsed { COLLAPSED } else { EXPANDED };
    Panel::left("navegacao")
        .resizable(false)
        .show_separator_line(false)
        .exact_size(width)
        .frame(Frame::new().fill(theme::NAVY))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            brand(ui, collapsed);
            Panel::bottom("recolher")
                .resizable(false)
                .show_separator_line(false)
                .frame(Frame::new().inner_margin(Margin::symmetric(0, 6)))
                .show(ui, |ui| {
                    let (icon, label) = if collapsed {
                        (&icons::EXPAND, "Expandir menu")
                    } else {
                        (&icons::COLLAPSE, "Recolher menu")
                    };
                    if item(ui, icon, label, false, collapsed) {
                        let mut settings = state.settings.clone();
                        settings.sidebar_collapsed = !collapsed;
                        state.update_settings(settings);
                    }
                });
            ScrollArea::vertical().show(ui, |ui| {
                for (group, pages) in SECTIONS {
                    if let Some(group) = group {
                        group_label(ui, group, collapsed);
                    }
                    for page in *pages {
                        let active = state.page == *page;
                        if item(ui, icons::for_page(*page), page.title(), active, collapsed) {
                            state.page = *page;
                            state.notice = None;
                        }
                    }
                }
            });
        });
}

fn brand(ui: &mut Ui, collapsed: bool) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 56.0), Sense::hover());
    let painter = ui.painter();
    let center = pos2(rect.left() + COLLAPSED / 2.0, rect.center().y);
    icons::CPU.paint(painter, center, 24.0, theme::CYAN);
    if !collapsed {
        painter.text(
            pos2(rect.left() + COLLAPSED, rect.center().y),
            Align2::LEFT_CENTER,
            "Hardware Monitor",
            theme::semibold(14.5),
            eframe::egui::Color32::WHITE,
        );
    }
}

fn group_label(ui: &mut Ui, text: &str, collapsed: bool) {
    let height = if collapsed { 13.0 } else { 27.0 };
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    if collapsed {
        let range = rect.shrink2(vec2(14.0, 0.0)).x_range();
        let stroke = Stroke::new(1.0, theme::NAVY_ACTIVE);
        ui.painter().hline(range, rect.center().y, stroke);
    } else {
        ui.painter().text(
            pos2(rect.left() + 17.0, rect.bottom() - 5.0),
            Align2::LEFT_BOTTOM,
            text,
            theme::medium(10.5),
            theme::NAV_GROUP,
        );
    }
}

fn item(ui: &mut Ui, icon: &Icon, label: &str, active: bool, collapsed: bool) -> bool {
    let size = vec2(ui.available_width(), 31.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| {
        eframe::egui::WidgetInfo::selected(eframe::egui::Role::Button, true, active, label)
    });
    let highlighted = active || response.hovered() || response.has_focus();
    let painter = ui.painter();
    if highlighted {
        painter.rect_filled(rect, 0.0, theme::NAVY_ACTIVE);
    }
    if active {
        let mut mark = rect;
        mark.set_width(3.0);
        painter.rect_filled(mark, 0.0, theme::CYAN);
    }
    let color = if highlighted {
        eframe::egui::Color32::WHITE
    } else {
        theme::NAV_TEXT
    };
    let center = pos2(rect.left() + COLLAPSED / 2.0, rect.center().y);
    let icon_color = if active { theme::CYAN } else { color };
    icon.paint(painter, center, 19.0, icon_color);
    if !collapsed {
        painter.text(
            pos2(rect.left() + COLLAPSED, rect.center().y),
            Align2::LEFT_CENTER,
            label,
            theme::sans(13.0),
            color,
        );
    }
    let clicked = response.clicked();
    if collapsed {
        response.on_hover_text(label);
    }
    clicked
}

pub fn header(ui: &mut Ui, state: &mut AppState) {
    let p = palette(ui);
    Panel::top("cabecalho")
        .resizable(false)
        .show_separator_line(false)
        .exact_size(56.0)
        .frame(
            Frame::new()
                .fill(p.surface)
                .inner_margin(Margin::symmetric(18, 0)),
        )
        .show(ui, |ui| {
            let bottom = ui.max_rect().bottom() - 0.5;
            let range = ui.max_rect().expand(18.0).x_range();
            ui.painter()
                .with_clip_rect(ui.max_rect().expand(18.0))
                .hline(range, bottom, Stroke::new(1.0, p.border));
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.label(
                    RichText::new(state.page.title())
                        .font(theme::semibold(18.0))
                        .color(p.text),
                );
                ui.add_space(4.0);
                ui.label(RichText::new(state.page.subtitle()).color(p.muted));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let paused = state.paused();
                    let action = if paused { "Retomar" } else { "Pausar" };
                    if ui.add(Button::new(action)).clicked() {
                        state.set_paused(!paused);
                    }
                    ui.add_space(4.0);
                    let label = if paused {
                        "Monitoramento pausado"
                    } else {
                        "Monitorando"
                    };
                    ui.label(RichText::new(label).color(p.muted));
                    alert_badge(ui, state);
                    if let Some(notice) = &state.notice {
                        ui.add_space(8.0);
                        ui.label(RichText::new(notice).color(p.text));
                    }
                });
            });
        });
}

/// Alertas ativos, visíveis em qualquer página. Um clique abre a lista.
fn alert_badge(ui: &mut Ui, state: &mut AppState) {
    let active = state.alerts.active();
    let (count, worst) = active.fold((0, None), |(count, worst), occurrence| {
        (count + 1, worst.max(Some(occurrence.rule.severity)))
    });
    let Some(worst) = worst else {
        return;
    };
    let p = palette(ui);
    let level = Level::from(worst);
    ui.add_space(8.0);
    let label = if count == 1 {
        format!("1 alerta: {}", worst.label())
    } else {
        format!("{count} alertas: {}", worst.label())
    };
    let button = Button::new(label).stroke(Stroke::new(1.5, level.color(p)));
    if ui.add(button).clicked() {
        state.page = Page::Sensors;
        state.showing_alerts = true;
    }
    let (rect, _) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
    level.paint(ui.painter(), rect.center(), p);
}

/// Área rolável. Cada página guarda a própria posição de rolagem.
pub fn content(ui: &mut Ui, page: Page, add: impl FnOnce(&mut Ui)) {
    let frame = Frame::new()
        .fill(palette(ui).background)
        .inner_margin(Margin {
            right: 8,
            ..Margin::same(16)
        });
    CentralPanel::default().frame(frame).show(ui, |ui| {
        ScrollArea::vertical()
            .id_salt(page.title())
            .auto_shrink(false)
            .show(ui, |ui| {
                // Reserva espaço para a barra de rolagem.
                ui.set_max_width(ui.available_width() - 8.0);
                add(ui);
            });
    });
}
