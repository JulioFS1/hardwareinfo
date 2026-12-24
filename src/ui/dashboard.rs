//! Visão geral: indicadores principais e identificação do computador.

use eframe::egui::{Align2, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use super::{
    app_ranking, charts,
    icons::{self, Icon},
    theme::{self, palette},
    widgets::{self, GAP, Level, headline, health, panel, properties, status_row, volumes},
};
use crate::{
    app::{navigation::Page, state::AppState},
    core::metrics::{DeviceId, Metric, MetricSample, Outcome, metric},
    monitoring::scheduler::Health,
};

struct Tile {
    label: &'static str,
    icon: &'static Icon,
    device: DeviceId,
    metric: Metric,
}

fn tiles() -> [Tile; 8] {
    let tile = |label, icon, device: &DeviceId, metric| Tile {
        label,
        icon,
        device: device.clone(),
        metric,
    };
    let (cpu, ram) = (&DeviceId::CPU, &DeviceId::MEMORY);
    // A primeira placa; a página de vídeo mostra todas.
    let gpu = &DeviceId::numbered("gpu", 0);
    let gpu_icon = icons::for_page(Page::Gpu);
    let ram_icon = icons::for_page(Page::Memory);
    [
        tile("Uso da CPU", &icons::CPU, cpu, metric::CPU_USAGE),
        tile("Clock médio da CPU", &icons::CPU, cpu, metric::CPU_CLOCK),
        tile(
            "Temperatura da CPU",
            &icons::SENSORS,
            cpu,
            metric::CPU_TEMPERATURE,
        ),
        tile("Uso da memória", ram_icon, ram, metric::MEM_USAGE),
        tile("Uso da GPU", gpu_icon, gpu, metric::GPU_USAGE),
        tile("Clock da GPU", gpu_icon, gpu, metric::GPU_CLOCK),
        tile(
            "Temperatura da GPU",
            &icons::SENSORS,
            gpu,
            metric::GPU_TEMPERATURE,
        ),
        tile("Consumo da GPU", &icons::POWER, gpu, metric::GPU_POWER),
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
    app_ranking::show(ui, state);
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
        right.spacing_mut().item_spacing.y = GAP;
        panel(right, "Espaço em disco", |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for drive in state.store.devices("storage") {
                volumes(ui, state, &drive);
            }
        });
        panel(right, "Coletores", |ui| collectors(ui, state));
    });
}

/// Resumo dos coletores: lista só os que têm algum problema.
fn collectors(ui: &mut Ui, state: &AppState) {
    ui.spacing_mut().item_spacing.y = 0.0;
    let (working, others): (Vec<_>, Vec<_>) = state
        .collectors()
        .partition(|(_, health)| **health == Health::Running);
    let summary = format!("{} em funcionamento", working.len());
    let level = if others.is_empty() {
        Level::Ok
    } else {
        Level::Neutral
    };
    status_row(ui, level, &summary, "", "");
    for (info, current) in others {
        let (level, label, detail) = health(current);
        status_row(ui, level, info.name, label, &detail);
    }
}

fn paint_tile(ui: &mut Ui, state: &AppState, tile: &Tile) {
    let p = palette(ui);
    let size = vec2(ui.available_width(), 104.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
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
    let (value, warning) = headline(state, &tile.device, tile.metric);
    let color = if warning.is_some() { p.muted } else { p.text };
    let text = value.clone().unwrap_or_else(|| "—".into());
    let galley = painter.layout_no_wrap(text, theme::mono_medium(22.0), color);
    widgets::selectable(ui, &response, baseline, galley, color);
    if let Some(value) = value.filter(|_| response.clicked()) {
        widgets::copy(ui, format!("{}: {value}", tile.label));
    }
    let sample = state.store.latest(&tile.device, tile.metric);
    if let Some(warning) = warning {
        painter.text(
            inner.left_bottom(),
            Align2::LEFT_BOTTOM,
            warning,
            theme::sans(12.0),
            p.muted,
        );
        if let Some(Outcome::Missing { detail, .. }) = sample.map(MetricSample::outcome) {
            response.on_hover_text_at_pointer(detail);
        }
        return;
    }
    let Some(unit) = sample.map(|s| s.unit) else {
        return;
    };
    let plot = Rect::from_min_max(pos2(inner.left(), inner.bottom() - 24.0), inner.max);
    if let Some(points) = state.store.points(&tile.device, tile.metric) {
        charts::sparkline(&painter, plot, points, unit);
    }
    if let Some(stats) = state.store.stats(&tile.device, tile.metric) {
        let stats = widgets::stats_text(stats, unit);
        response.on_hover_text_at_pointer(format!("{stats}\nClique para copiar"));
    }
}
