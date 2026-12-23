//! Discos físicos: identificação, volumes e saúde.

use eframe::egui::{Align2, Rect, Sense, Ui, pos2, vec2};

use super::{
    theme::{self, palette},
    widgets::{GAP, Level, bar, empty, panel, properties, status_row},
};
use crate::{
    app::state::AppState,
    core::{
        drive_health::Verdict,
        metrics::{DeviceId, Metric, MetricSample, Outcome, metric},
    },
};

const IDENTITY: &[(&str, Metric)] = &[
    ("Tipo", metric::DRIVE_KIND),
    ("Barramento", metric::DRIVE_BUS),
    ("Capacidade", metric::DRIVE_SIZE),
    ("Fabricante", metric::DRIVE_VENDOR),
    ("Firmware", metric::DRIVE_FIRMWARE),
    ("Número de série", metric::DRIVE_SERIAL),
];

const HEALTH: &[(&str, Metric)] = &[
    ("Temperatura", metric::DRIVE_TEMPERATURE),
    ("Vida útil consumida", metric::DRIVE_USED),
    ("Reserva disponível", metric::DRIVE_SPARE),
    ("Total lido", metric::DRIVE_READ),
    ("Total gravado", metric::DRIVE_WRITTEN),
    ("Horas ligado", metric::DRIVE_HOURS),
    ("Ciclos de energia", metric::DRIVE_CYCLES),
    ("Desligamentos abruptos", metric::DRIVE_UNSAFE),
    ("Erros de mídia", metric::DRIVE_ERRORS),
];

pub fn show(ui: &mut Ui, state: &mut AppState) {
    ui.spacing_mut().item_spacing.y = GAP;
    let drives = state.store.devices("storage");
    if drives.is_empty() {
        return empty(ui, state, "storage", "Nenhum disco foi detectado.");
    }
    for drive in drives {
        let model = state.text(&drive, metric::DRIVE_MODEL);
        let title = model.unwrap_or_else(|| "Disco sem modelo informado".into());
        panel(ui, &title, |ui| {
            verdict(ui, state, &drive);
            volumes(ui, state, &drive);
            ui.add_space(4.0);
            ui.spacing_mut().item_spacing.x = 28.0;
            ui.columns_const(|[left, right]| {
                properties(left, state, &drive, IDENTITY, false);
                properties(right, state, &drive, HEALTH, false);
            });
        });
    }
}

fn verdict(ui: &mut Ui, state: &AppState, drive: &DeviceId) {
    let Some(sample) = state.store.latest(drive, metric::DRIVE_HEALTH) else {
        return;
    };
    let (level, label, detail) = match sample.outcome() {
        Outcome::Missing { status, detail } => (Level::Neutral, status.label(), detail.as_str()),
        Outcome::Value(_) => match state.text(drive, metric::DRIVE_HEALTH).as_deref() {
            Some(text) if text == Verdict::Critical.label() => (
                Level::Critical,
                "Crítico",
                "O próprio disco relata falha. Faça backup já.",
            ),
            Some(text) if text == Verdict::Attention.label() => (
                Level::Warning,
                "Atenção",
                "Há desgaste ou erros registrados. Mantenha o backup em dia.",
            ),
            _ => (
                Level::Ok,
                "Sem alertas",
                "Vale só para os indicadores que o disco informa.",
            ),
        },
    };
    status_row(ui, level, "Saúde", label, detail);
}

/// Uma barra de ocupação por volume.
fn volumes(ui: &mut Ui, state: &AppState, drive: &DeviceId) {
    let p = palette(ui);
    for volume in state.store.devices(&drive.child("").0) {
        let text = |name| state.text(&volume, name).unwrap_or_else(|| "—".into());
        let usage = state.store.latest(&volume, metric::VOLUME_USAGE);
        let usage = usage.and_then(MetricSample::number);
        let size = vec2(ui.available_width(), 38.0);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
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
