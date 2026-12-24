//! Todos os sensores encontrados, por categoria, e os alertas.

use eframe::egui::{Align2, Id, RichText, Sense, Ui, pos2, vec2};

use super::{
    alerts, charts,
    theme::{self, palette},
    widgets::{GAP, choices, copy_menu, divider, headline, panel, status_row},
};
use crate::{
    app::{
        format,
        sensors::{self, Category, Sensor},
        state::AppState,
    },
    core::metrics::{MetricSample, Outcome},
    ui::widgets::Level,
};

/// Início de cada coluna, em fração da largura.
const COLUMNS: [(f32, &str); 6] = [
    (0.0, "Sensor"),
    (0.40, "Atual"),
    (0.52, "Mínimo"),
    (0.63, "Máximo"),
    (0.74, "Média"),
    (0.85, "Origem"),
];

pub fn show(ui: &mut Ui, state: &mut AppState) {
    ui.spacing_mut().item_spacing.y = GAP;
    let active = state.alerts.active().count();
    let label = match active {
        0 => "Alertas".to_owned(),
        count => format!("Alertas ({count})"),
    };
    let options = [(false, "Sensores".to_owned()), (true, label)];
    choices(ui, "abas-sensores", &mut state.showing_alerts, options);
    if state.showing_alerts {
        alerts::show(ui, state);
    } else {
        table(ui, state);
    }
}

fn table(ui: &mut Ui, state: &AppState) {
    let found = sensors::all(&state.store);
    let (available, missing): (Vec<_>, Vec<_>) = found
        .into_iter()
        .filter(|sensor| sensor.category != Category::Usage)
        .partition(|sensor| sensors::is_available(&state.store, sensor));
    for category in Category::SENSORS {
        let rows: Vec<_> = available
            .iter()
            .filter(|sensor| sensor.category == category)
            .collect();
        if rows.is_empty() {
            continue;
        }
        panel(ui, category.label(), |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            header(ui);
            for sensor in rows {
                row(ui, state, sensor);
            }
        });
    }
    if missing.is_empty() {
        return;
    }
    panel(ui, "Sem leitura nesta máquina", |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for sensor in missing {
            let sample = state.store.latest(&sensor.device, sensor.metric);
            if let Some(Outcome::Missing { status, detail }) = sample.map(MetricSample::outcome) {
                let title = sensor.title(&state.store);
                status_row(ui, Level::Neutral, &title, status.label(), detail);
            }
        }
    });
}

fn header(ui: &mut Ui) {
    let p = palette(ui);
    let size = vec2(ui.available_width(), 20.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    for (start, label) in COLUMNS {
        ui.painter().text(
            pos2(rect.left() + rect.width() * start, rect.center().y),
            Align2::LEFT_CENTER,
            label,
            theme::sans(12.0),
            p.muted,
        );
    }
}

/// Linha de um sensor. Um clique mostra ou esconde o histórico.
fn row(ui: &mut Ui, state: &AppState, sensor: &Sensor) {
    let p = palette(ui);
    let Some(sample) = state.store.latest(&sensor.device, sensor.metric) else {
        return;
    };
    let id = Id::unique(("sensor-aberto", &sensor.device, sensor.metric));
    let mut open = ui.data(|d| d.get_temp(id).unwrap_or(false));
    let size = vec2(ui.available_width(), 28.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let painter = ui.painter_at(rect);
    if response.hovered() {
        painter.rect_filled(rect, 0.0, p.background);
    }
    let (value, warning) = headline(state, &sensor.device, sensor.metric);
    let stats = state.store.stats(&sensor.device, sensor.metric);
    // Um texto não tem estatísticas e ocupa as colunas delas.
    let is_text = sample.has_value() && sample.number().is_none();
    let number = |value: Option<f64>| match value {
        Some(value) => format::number(value, sample.unit),
        None if is_text => String::new(),
        None => "—".into(),
    };
    let current = value.or(warning.map(str::to_owned)).unwrap_or_default();
    copy_menu(
        &response,
        &format!("{}: {current}", sensor.title(&state.store)),
    );
    let texts = [
        sensor.title(&state.store),
        current,
        number(stats.map(|s| s.min)),
        number(stats.map(|s| s.max)),
        number(stats.map(|s| s.average)),
        sample.source.label().to_owned(),
    ];
    for (index, ((start, _), text)) in COLUMNS.iter().zip(texts).enumerate() {
        let next = if index == 1 && is_text { 5 } else { index + 1 };
        let next = COLUMNS.get(next).map_or(1.0, |(next, _)| *next);
        let font = match index {
            0 => theme::sans(13.0),
            5 => theme::sans(12.0),
            _ => theme::mono(12.5),
        };
        let width = rect.width() * (next - start) - 8.0;
        let color = if index == 5 || (index == 1 && warning.is_some()) {
            p.muted
        } else {
            p.text
        };
        painter.text(
            pos2(rect.left() + rect.width() * start, rect.center().y),
            Align2::LEFT_CENTER,
            super::treemap::elide(ui, &text, font.clone(), width),
            font,
            color,
        );
    }
    divider(&painter, rect, p);
    if response.clicked() {
        open = !open;
        ui.data_mut(|d| d.insert_temp(id, open));
    }
    response.on_hover_text_at_pointer(format!(
        "{}\n{} · {}\nClique para {} o histórico",
        sensor.title(&state.store),
        sample.origin.label(),
        sample
            .timestamp
            .with_timezone(&chrono::Local)
            .format("%H:%M:%S"),
        if open { "esconder" } else { "ver" },
    ));
    if !open {
        return;
    }
    match state.store.points(&sensor.device, sensor.metric) {
        Some(points) if !points.is_empty() => {
            let retention = state.store.retention();
            let window = charts::Window::until_last(retention);
            charts::history(ui, points, window, 110.0, sample.unit);
        }
        _ => {
            let text = "Esta leitura não é numérica e não tem histórico.";
            ui.label(RichText::new(text).font(theme::sans(12.5)).color(p.muted));
        }
    }
}
