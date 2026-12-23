//! Visão geral: indicadores principais e identificação do computador.

use eframe::egui::{Align2, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use super::{
    charts,
    icons::{self, Icon},
    theme::{self, palette},
    widgets::{self, GAP, headline, health, panel, properties, status_row},
};
use crate::{
    app::{navigation::Page, state::AppState},
    core::metrics::{DeviceId, Metric, metric},
};

struct Tile {
    label: &'static str,
    icon: &'static Icon,
    /// Coletor, componente e métrica; `None` enquanto não há coletor.
    source: Option<(&'static str, DeviceId, Metric)>,
}

fn tiles() -> [Tile; 8] {
    let tile = |label, icon, source| Tile {
        label,
        icon,
        source,
    };
    let gpu = icons::for_page(Page::Gpu);
    let memory = icons::for_page(Page::Memory);
    [
        tile(
            "Uso da CPU",
            &icons::CPU,
            Some(("cpu", DeviceId::CPU, metric::CPU_USAGE)),
        ),
        tile("Uso da GPU", gpu, None),
        tile(
            "Uso da memória",
            memory,
            Some(("memory", DeviceId::MEMORY, metric::MEM_USAGE)),
        ),
        tile("Consumo", &icons::POWER, None),
        tile("Temperatura da CPU", &icons::SENSORS, None),
        tile("Temperatura da GPU", &icons::SENSORS, None),
        tile("Clock da CPU", &icons::CPU, None),
        tile("Clock da GPU", gpu, None),
    ]
}

pub fn show(ui: &mut Ui, state: &mut AppState) {
    ui.spacing_mut().item_spacing = vec2(GAP, GAP);
    let columns = if ui.available_width() >= 760.0 { 4 } else { 2 };
    for row in tiles().chunks(columns) {
        ui.columns(columns, |cells| {
            for (cell, tile) in cells.iter_mut().zip(row) {
                paint_tile(cell, state, tile);
            }
        });
    }
    ui.columns_const(|[left, right]| {
        panel(left, "Computador", |ui| {
            properties(
                ui,
                state,
                &DeviceId::SYSTEM,
                &[
                    ("Nome", metric::HOST_NAME),
                    ("Sistema", metric::OS_NAME),
                    ("Arquitetura", metric::ARCH),
                    ("Tempo de atividade", metric::UPTIME),
                ],
                false,
            );
            let cpu = [("Processador", metric::CPU_BRAND)];
            properties(ui, state, &DeviceId::CPU, &cpu, false);
            let board = [("Placa-mãe", metric::BOARD_MODEL)];
            properties(ui, state, &DeviceId::BOARD, &board, false);
            let memory = [("Memória total", metric::MEM_TOTAL)];
            properties(ui, state, &DeviceId::MEMORY, &memory, false);
            for gpu in state.store.devices("gpu") {
                let name = [("Placa de vídeo", metric::GPU_NAME)];
                properties(ui, state, &gpu, &name, false);
            }
            for drive in state.store.devices("storage") {
                let model = [("Disco", metric::DRIVE_MODEL)];
                properties(ui, state, &drive, &model, false);
            }
        });
        panel(right, "Coletores", |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for (info, current) in state.collectors() {
                let (level, label, detail) = health(current);
                status_row(ui, level, info.name, label, &detail);
            }
        });
    });
}

fn paint_tile(ui: &mut Ui, state: &AppState, tile: &Tile) {
    let p = palette(ui);
    let size = vec2(ui.available_width(), 104.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter_at(rect);
    let border = Stroke::new(1.0, p.border);
    painter.rect(rect, theme::RADIUS, p.surface, border, StrokeKind::Inside);
    let inner = rect.shrink2(vec2(13.0, 11.0));
    tile.icon
        .paint(&painter, inner.right_top() + vec2(-8.0, 8.0), 17.0, p.muted);
    painter.text(
        inner.left_top(),
        Align2::LEFT_TOP,
        tile.label,
        theme::medium(12.5),
        p.muted,
    );
    let baseline = pos2(inner.left(), inner.top() + 23.0);
    let Some((collector, device, name)) = &tile.source else {
        painter.text(
            baseline,
            Align2::LEFT_TOP,
            "—",
            theme::mono_medium(22.0),
            p.muted,
        );
        painter.text(
            inner.left_bottom(),
            Align2::LEFT_BOTTOM,
            "Coletor previsto para a Fase 3",
            theme::sans(12.0),
            p.muted,
        );
        return;
    };
    let (value, warning) = headline(state, collector, device, *name);
    let color = if warning.is_some() { p.muted } else { p.text };
    painter.text(
        baseline,
        Align2::LEFT_TOP,
        value.as_deref().unwrap_or("—"),
        theme::mono_medium(22.0),
        color,
    );
    if let Some(warning) = warning {
        painter.text(
            inner.left_bottom(),
            Align2::LEFT_BOTTOM,
            warning,
            theme::sans(12.0),
            p.muted,
        );
        return;
    }
    let plot = Rect::from_min_max(pos2(inner.left(), inner.bottom() - 24.0), inner.max);
    if let Some(points) = state.store.points(device, *name) {
        charts::sparkline(&painter, plot, points);
    }
    if let Some(stats) = state.store.stats(device, *name) {
        response.on_hover_text(widgets::stats_text(stats));
    }
}
