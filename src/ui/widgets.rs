//! Componentes compartilhados pelas páginas.

use std::{hash::Hash, sync::Arc, time::Duration};

use eframe::egui::{
    self, Align, Align2, Color32, Frame, Galley, Layout, Margin, Painter, Pos2, Rect, Response,
    RichText, Sense, Stroke, StrokeKind, Ui, pos2, text_selection::LabelSelectionState, vec2,
};

use super::{
    charts,
    theme::{self, Palette, palette},
};
use crate::{
    app::{format, state::AppState},
    core::{
        compat::ProbeStatus,
        metrics::{DeviceId, Metric, MetricSample, Outcome, SampleStatus, Unit, metric},
    },
    monitoring::{history::Stats, scheduler::Health},
};

pub const GAP: f32 = 12.0;

/// Painel retangular com título, ocupando a largura disponível.
pub fn panel<R>(ui: &mut Ui, title: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    let p = palette(ui);
    Frame::new()
        .fill(p.surface)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(theme::RADIUS)
        .inner_margin(Margin::symmetric(14, 11))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new(title)
                    .font(theme::semibold(13.0))
                    .color(p.text),
            );
            ui.add_space(3.0);
            add(ui)
        })
        .inner
}

/// Nível visual de um estado. A forma acompanha a cor, para que a informação
/// não dependa só dela.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Ok,
    Warning,
    Critical,
    Neutral,
}

impl Level {
    pub fn color(self, p: &Palette) -> Color32 {
        match self {
            Self::Ok => p.ok,
            Self::Warning => p.warning,
            Self::Critical => p.critical,
            Self::Neutral => p.muted,
        }
    }

    pub fn paint(self, painter: &Painter, center: Pos2, p: &Palette) {
        let color = self.color(p);
        let square = Rect::from_center_size(center, vec2(8.0, 8.0));
        let stroke = Stroke::new(1.5, color);
        match self {
            Self::Ok => {
                painter.rect_filled(square, 0.0, color);
            }
            Self::Warning => {
                let points = vec![
                    square.center_top(),
                    square.right_bottom(),
                    square.left_bottom(),
                ];
                painter.add(egui::Shape::convex_polygon(points, color, Stroke::NONE));
            }
            Self::Critical => {
                painter.line_segment([square.left_top(), square.right_bottom()], stroke);
                painter.line_segment([square.right_top(), square.left_bottom()], stroke);
            }
            Self::Neutral => {
                painter.rect_stroke(square, 0.0, stroke, StrokeKind::Inside);
            }
        }
    }
}

impl From<ProbeStatus> for Level {
    fn from(status: ProbeStatus) -> Self {
        match status {
            ProbeStatus::Ok => Self::Ok,
            ProbeStatus::Partial | ProbeStatus::PermissionDenied | ProbeStatus::TimedOut => {
                Self::Warning
            }
            ProbeStatus::Error => Self::Critical,
            ProbeStatus::Unsupported | ProbeStatus::Skipped => Self::Neutral,
        }
    }
}

/// Nível, rótulo e detalhe do estado de um coletor.
pub fn health(health: &Health) -> (Level, &'static str, String) {
    match health {
        Health::Starting => (Level::Neutral, "Iniciando", String::new()),
        Health::Running => (Level::Ok, "OK", String::new()),
        Health::Failing(error) => (Level::Warning, error.status().label(), error.to_string()),
        Health::Stopped(reason) => (Level::Critical, "Encerrado", reason.clone()),
    }
}

/// Linha de estado: símbolo, nome, rótulo e detalhe em colunas.
pub fn status_row(ui: &mut Ui, level: Level, name: &str, label: &str, detail: &str) -> Response {
    let p = palette(ui);
    let width = ui.available_width();
    let name_width = (width * 0.32).clamp(150.0, 260.0);
    let label_width = 118.0;
    let detail_x = 18.0 + name_width + label_width;
    let wrap = (width - detail_x).max(80.0);
    let painter = ui.painter();
    let name = painter.layout(name.into(), theme::sans(13.0), p.text, name_width - 10.0);
    let detail = painter.layout(detail.into(), theme::sans(12.5), p.muted, wrap);
    let height = name.size().y.max(detail.size().y) + 11.0;
    let sense = Sense::click_and_drag();
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), sense);
    let painter = ui.painter_at(rect);
    let y = rect.center().y;
    level.paint(&painter, pos2(rect.left() + 5.0, y), p);
    let left = |x: f32, h: f32| pos2(rect.left() + x, y - h / 2.0);
    painter.galley(left(18.0, name.size().y), name.clone(), p.text);
    painter.text(
        pos2(rect.left() + 18.0 + name_width, y),
        Align2::LEFT_CENTER,
        label,
        theme::medium(12.5),
        p.text,
    );
    divider(&painter, rect, p);
    let text = if detail.is_empty() { &name } else { &detail };
    let text = text.text().to_owned();
    let origin = left(detail_x, detail.size().y);
    selectable(ui, &response, origin, detail, p.muted);
    copy_on_click(ui, response, &text)
}

/// Texto desenhado em uma área própria, que pode ser selecionado com o mouse e
/// copiado com Ctrl+C. A área precisa aceitar cliques e arrasto.
pub fn selectable(ui: &Ui, response: &Response, origin: Pos2, galley: Arc<Galley>, color: Color32) {
    LabelSelectionState::label_text_selection(ui, response, origin, galley, color, Stroke::NONE);
}

fn copied_at() -> egui::Id {
    egui::Id::unique("copiado-em")
}

/// Copia e avisa, porque o clique sozinho não mostra que deu certo.
pub fn copy(ui: &Ui, text: impl Into<String>) {
    ui.ctx().copy_text(text.into());
    let now = ui.input(|input| input.time);
    ui.data_mut(|data| data.insert_temp(copied_at(), now));
}

pub fn copy_on_click(ui: &Ui, response: Response, text: &str) -> Response {
    if response.clicked() {
        copy(ui, text);
    }
    response.on_hover_text_at_pointer("Clique para copiar")
}

/// Menu do botão direito, para linhas em que o clique tem outra função.
pub fn copy_menu(response: &Response, text: &str) {
    response.context_menu(|ui| {
        if ui.button("Copiar").clicked() {
            copy(ui, text);
            ui.close();
        }
    });
}

/// Aviso de cópia, sobre qualquer página ou janela.
pub fn copied_notice(ui: &Ui) {
    const VISIBLE: f64 = 1.5;
    let Some(at) = ui.data(|data| data.get_temp::<f64>(copied_at())) else {
        return;
    };
    let left = VISIBLE - (ui.input(|input| input.time) - at);
    if left <= 0.0 {
        return;
    }
    let frame = Frame::new()
        .fill(theme::NAVY_ACTIVE)
        .stroke(Stroke::new(1.0, theme::CYAN))
        .inner_margin(Margin::symmetric(14, 8));
    egui::Area::new(egui::Id::unique("aviso-de-copia"))
        .order(egui::Order::Tooltip)
        .interactable(false)
        .anchor(Align2::CENTER_BOTTOM, vec2(0.0, -24.0))
        .show(ui.ctx(), |ui| {
            let text = RichText::new("Copiado").font(theme::medium(13.0));
            frame.show(ui, |ui| ui.label(text.color(Color32::WHITE)));
        });
    ui.ctx()
        .request_repaint_after(Duration::from_secs_f64(left));
}

pub fn divider(painter: &Painter, rect: Rect, p: &Palette) {
    let stroke = Stroke::new(1.0, p.border);
    painter.hline(rect.x_range(), rect.bottom() - 0.5, stroke);
}

/// Tabela de propriedades. Clicar em uma linha copia o valor; em um número de
/// série oculto, o primeiro clique só o revela.
pub fn properties(
    ui: &mut Ui,
    state: &AppState,
    device: &DeviceId,
    rows: &[(&str, Metric)],
    show_source: bool,
) {
    ui.spacing_mut().item_spacing.y = 0.0;
    for (label, metric) in rows {
        let sample = state.store.latest(device, *metric);
        property(ui, label, sample, show_source);
    }
}

/// Página sem componentes: ainda lendo, com falha, ou de fato vazia.
pub fn empty(ui: &mut Ui, state: &AppState, collector: &str, none: &str) {
    let current = state.collectors().find(|(info, _)| info.id == collector);
    let text = match current {
        Some((_, Health::Starting)) => "Aguardando leitura".to_owned(),
        Some((_, Health::Failing(error))) => error.to_string(),
        Some((_, Health::Stopped(reason))) => reason.clone(),
        _ => none.to_owned(),
    };
    panel(ui, "Sem dados", |ui| {
        ui.label(RichText::new(text).color(palette(ui).muted))
    });
}

/// Linha de uma leitura, com cópia ao clicar ou o motivo da ausência.
pub fn property(ui: &mut Ui, label: &str, sample: Option<&MetricSample>, show_source: bool) {
    let p = palette(ui);
    let value = sample.and_then(format::sample);
    // Vale até o aplicativo fechar.
    let reveal = sample
        .filter(|s| s.metric.is_hidden())
        .map(|s| egui::Id::unique(("revelado", &s.device, s.metric)));
    let hidden =
        value.is_some() && reveal.is_some_and(|id| !ui.data(|d| d.get_temp(id).unwrap_or(false)));
    let (text, color) = match (sample, &value) {
        (_, Some(_)) if hidden => ("Oculto, clique para mostrar".to_owned(), p.muted),
        (_, Some(value)) => (value.clone(), p.text),
        (Some(sample), None) => (sample.status().label().to_owned(), p.muted),
        (None, None) => ("Aguardando leitura".to_owned(), p.muted),
    };
    let note = sample.filter(|_| show_source);
    let note = note.map(|s| format!("{} · {}", s.origin.label(), s.source.label()));
    let response = value_row(ui, label, text, color, value.is_some(), note);
    if let Some(id) = reveal.filter(|_| hidden) {
        if response.clicked() {
            ui.data_mut(|d| d.insert_temp(id, true));
        }
    } else if let Some(value) = value {
        copy_on_click(ui, response, &value);
    } else if let Some(Outcome::Missing { detail, .. }) = sample.map(MetricSample::outcome) {
        response.on_hover_text_at_pointer(detail);
    }
}

/// Linha de uma tabela de propriedades: nome, valor e uma nota à direita.
/// `active` indica que um clique faz algo.
pub fn value_row(
    ui: &mut Ui,
    label: &str,
    text: String,
    color: Color32,
    active: bool,
    note: Option<String>,
) -> Response {
    let p = palette(ui);
    let width = ui.available_width();
    let label_width = (width * 0.3).clamp(120.0, 210.0);
    let note_width = if note.is_some() { 270.0 } else { 0.0 };
    let wrap = (width - label_width - note_width).max(100.0);
    let galley = ui
        .painter()
        .layout(text, theme::mono(12.5), color, wrap - 12.0);
    let height = galley.size().y + 11.0;
    let sense = Sense::click_and_drag();
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), sense);
    let painter = ui.painter_at(rect);
    if response.hovered() && active {
        painter.rect_filled(rect, 0.0, p.background);
    }
    let y = rect.center().y;
    painter.text(
        pos2(rect.left(), y),
        Align2::LEFT_CENTER,
        label,
        theme::sans(13.0),
        p.muted,
    );
    let origin = pos2(rect.left() + label_width, y - galley.size().y / 2.0);
    selectable(ui, &response, origin, galley, color);
    if let Some(note) = note {
        painter.text(
            pos2(rect.right(), y),
            Align2::RIGHT_CENTER,
            note,
            theme::sans(12.0),
            p.muted,
        );
    }
    divider(&painter, rect, p);
    response
}

/// Janela sobre a página, que pede uma decisão. Devolve `true` quando o
/// usuário desiste com Esc ou com um clique fora.
pub fn dialog(ui: &Ui, title: &str, width: f32, add: impl FnOnce(&mut Ui)) -> bool {
    let p = palette(ui);
    let frame = Frame::new()
        .fill(p.surface)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(theme::RADIUS)
        .inner_margin(Margin::symmetric(18, 15));
    let modal = egui::Modal::new(egui::Id::unique(("janela", title))).frame(frame);
    let response = modal.show(ui.ctx(), |ui| {
        ui.set_width(width);
        ui.label(
            RichText::new(title)
                .font(theme::semibold(16.0))
                .color(p.text),
        );
        ui.add_space(6.0);
        add(ui);
    });
    // O tamanho de um quadro limita o seguinte: sem outro logo em seguida, o
    // conteúdo que acabou de crescer ficaria cortado.
    let size = response.response.rect.size();
    let id = response.response.id.with("tamanho");
    if ui.data(|data| data.get_temp(id)) != Some(size) {
        ui.data_mut(|data| data.insert_temp(id, size));
        ui.ctx().request_repaint();
    }
    response.should_close()
}

/// Botões no fim de uma [`dialog`], da direita para a esquerda.
pub fn dialog_buttons(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    ui.add_space(8.0);
    // Altura fixa: alinhados à direita, eles ocupariam toda a que sobrasse.
    let size = vec2(ui.available_width(), 30.0);
    ui.allocate_ui_with_layout(size, Layout::right_to_left(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        add(ui);
    });
}

/// Barra fina de utilização, de 0 a 100. `None` deixa só o trilho.
pub fn bar(painter: &Painter, rect: Rect, percent: Option<f64>, p: &Palette) {
    painter.rect_filled(rect, 0.0, p.track);
    if let Some(percent) = percent {
        let mut fill = rect;
        let ratio = (percent / 100.0).clamp(0.0, 1.0) as f32;
        fill.set_width(rect.width() * ratio);
        painter.rect_filled(fill, 0.0, theme::CYAN);
    }
}

/// Valor em destaque de uma leitura e o aviso, se ela não for atual.
pub fn headline(
    state: &AppState,
    device: &DeviceId,
    metric: Metric,
) -> (Option<String>, Option<&'static str>) {
    let Some(sample) = state.store.latest(device, metric) else {
        return (None, Some("Aguardando leitura"));
    };
    let status = state.status(sample);
    let warning = (status != SampleStatus::Available).then(|| status.label());
    (format::sample(sample), warning)
}

/// Seletor de opções lado a lado, com cantos retos.
pub fn choices<T: PartialEq + Copy>(
    ui: &mut Ui,
    id: impl Hash + std::fmt::Debug,
    current: &mut T,
    options: impl IntoIterator<Item = (T, String)>,
) {
    ui.push_id(id, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            for (value, label) in options {
                let selected = *current == value;
                let mut button = egui::Button::new(label).min_size(vec2(48.0, 28.0));
                if selected {
                    button = button.stroke(Stroke::new(1.5, theme::CYAN));
                }
                if ui.add(button).clicked() {
                    *current = value;
                }
            }
        });
    });
}

/// Linha de uma preferência: nome e controles.
pub fn setting_row(ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        let layout = Layout::left_to_right(Align::Center);
        ui.allocate_ui_with_layout(vec2(230.0, 28.0), layout, |ui| {
            ui.set_min_width(230.0);
            ui.label(RichText::new(label).color(palette(ui).text));
        });
        add(ui);
    });
}

pub fn stats_text(stats: Stats, unit: Unit) -> String {
    let text = |value| format::number(value, unit);
    format!(
        "Mín. {}   Máx. {}   Média {}",
        text(stats.min),
        text(stats.max),
        text(stats.average)
    )
}

/// Painel com valor atual, estatísticas e gráfico de uma leitura.
pub fn trend_panel(
    ui: &mut Ui,
    state: &AppState,
    title: &str,
    device: &DeviceId,
    metric: Metric,
    height: f32,
) {
    let p = palette(ui);
    let unit = state.store.latest(device, metric).map(|s| s.unit);
    panel(ui, title, |ui| {
        let (value, warning) = headline(state, device, metric);
        ui.horizontal(|ui| {
            let text = value.as_deref().unwrap_or("—");
            let color = if warning.is_some() { p.muted } else { p.text };
            ui.label(
                RichText::new(text)
                    .font(theme::mono_medium(22.0))
                    .color(color),
            );
            if let Some(warning) = warning {
                ui.label(RichText::new(warning).color(p.muted));
            }
            let layout = Layout::right_to_left(Align::Center);
            ui.with_layout(layout, |ui| {
                if let Some((stats, unit)) = state.store.stats(device, metric).zip(unit) {
                    ui.label(
                        RichText::new(stats_text(stats, unit))
                            .font(theme::mono(11.5))
                            .color(p.muted),
                    );
                }
            });
        });
        if let Some((points, unit)) = state.store.points(device, metric).zip(unit) {
            let window = charts::Window::until_last(state.store.retention());
            charts::history(ui, points, window, height, unit);
        }
    });
}

/// Botão que fica marcado enquanto a opção está ativa.
pub fn toggle(ui: &mut Ui, label: &str, selected: bool) -> Response {
    let mut button = egui::Button::new(label).min_size(vec2(0.0, 24.0));
    if selected {
        button = button.stroke(Stroke::new(1.5, theme::CYAN));
    }
    ui.add(button)
}

/// Ocupação de cada volume de um disco.
pub fn volumes(ui: &mut Ui, state: &AppState, drive: &DeviceId) {
    let p = palette(ui);
    for volume in state.store.devices(&drive.child("").0) {
        let text = |name| state.text(&volume, name).unwrap_or_else(|| "—".into());
        let usage = state.store.latest(&volume, metric::VOLUME_USAGE);
        let usage = usage.and_then(MetricSample::number);
        let size = vec2(ui.available_width(), 38.0);
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        let summary = format!(
            "{} ({}): {} livres de {}",
            text(metric::VOLUME_NAME),
            text(metric::VOLUME_FS),
            text(metric::VOLUME_FREE),
            text(metric::VOLUME_TOTAL)
        );
        copy_on_click(ui, response, &summary);
        let painter = ui.painter_at(rect);
        painter.text(
            pos2(rect.left(), rect.top() + 12.0),
            Align2::LEFT_CENTER,
            format!(
                "{}  ·  {}",
                text(metric::VOLUME_NAME),
                text(metric::VOLUME_FS)
            ),
            theme::medium(13.0),
            p.text,
        );
        let free = text(metric::VOLUME_FREE);
        painter.text(
            pos2(rect.right(), rect.top() + 12.0),
            Align2::RIGHT_CENTER,
            format!("{free} livres de {}", text(metric::VOLUME_TOTAL)),
            theme::mono(12.0),
            p.muted,
        );
        let track = Rect::from_min_max(
            pos2(rect.left(), rect.top() + 25.0),
            pos2(rect.right(), rect.top() + 31.0),
        );
        bar(&painter, track, usage, p);
    }
}
