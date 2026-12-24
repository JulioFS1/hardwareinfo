//! Memória física: utilização, slots e módulos.

use eframe::egui::{Align2, Pos2, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use super::{
    theme::{self, palette},
    widgets::{GAP, copy_on_click, panel, properties, trend_panel},
};
use crate::{
    app::state::AppState,
    core::metrics::{DeviceId, Metric, metric},
};

const MODULE: &[(&str, Metric)] = &[
    ("Banco", metric::MODULE_BANK),
    ("Capacidade", metric::MODULE_SIZE),
    ("Tecnologia", metric::MODULE_GENERATION),
    ("Formato", metric::MODULE_FORM),
    ("Fabricante", metric::MODULE_VENDOR),
    ("Código do módulo", metric::MODULE_PART),
    ("Número de série", metric::MODULE_SERIAL),
    ("Velocidade nominal", metric::MODULE_SPEED),
    ("Velocidade configurada", metric::MODULE_CONFIGURED),
    ("Banda teórica", metric::MODULE_BANDWIDTH),
    ("Tensão configurada", metric::MODULE_VOLTAGE),
    ("Ranks", metric::MODULE_RANKS),
    ("Tipo de buffer", metric::MODULE_BUFFER),
];

pub fn show(ui: &mut Ui, state: &mut AppState) {
    ui.spacing_mut().item_spacing.y = GAP;
    let device = DeviceId::MEMORY;
    let usage = metric::MEM_USAGE;
    trend_panel(ui, state, "Utilização", &device, usage, 190.0);
    let slots = state.store.devices("memory/slot");
    if !slots.is_empty() {
        panel(ui, "Slots", |ui| {
            ui.spacing_mut().item_spacing.x = GAP;
            // Placas de servidor passam de oito slots: quebra em linhas.
            for row in slots.chunks(8) {
                ui.columns(row.len().max(4), |cells| {
                    for (cell, slot) in cells.iter_mut().zip(row) {
                        paint_slot(cell, state, slot);
                    }
                });
            }
        });
    }
    panel(ui, "Memória física", |ui| {
        let rows = [
            ("Instalada", metric::MEM_INSTALLED),
            ("Visível ao sistema", metric::MEM_TOTAL),
            ("Reservada ao hardware", metric::MEM_RESERVED),
            ("Em utilização", metric::MEM_USED),
            ("Disponível", metric::MEM_AVAILABLE),
            ("Confirmada", metric::MEM_COMMITTED),
            ("Limite de confirmação", metric::MEM_COMMIT_LIMIT),
            ("Slots", metric::MEM_SLOTS),
            ("Slots ocupados", metric::MEM_SLOTS_USED),
            ("Correção de erros (ECC)", metric::MEM_ECC),
            ("Latências e XMP/EXPO", metric::MEM_TIMINGS),
        ];
        properties(ui, state, &DeviceId::MEMORY, &rows, true);
    });
    for slot in slots.iter().filter(|slot| occupied(state, slot)) {
        let title = format!("Módulo em {}", locator(state, slot));
        panel(ui, &title, |ui| properties(ui, state, slot, MODULE, true));
    }
}

fn occupied(state: &AppState, slot: &DeviceId) -> bool {
    state.store.latest(slot, metric::MODULE_SIZE).is_some()
}

fn locator(state: &AppState, slot: &DeviceId) -> String {
    let text = state.text(slot, metric::MODULE_LOCATOR);
    text.unwrap_or_else(|| "slot sem nome".into())
}

/// Desenho de um slot: preenchido quando há módulo, só o contorno quando vazio.
fn paint_slot(ui: &mut Ui, state: &AppState, slot: &DeviceId) {
    let p = palette(ui);
    let size = vec2(ui.available_width(), 72.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let painter = ui.painter_at(rect);
    let border = Stroke::new(1.0, p.border);
    let line = |row: f32| -> Pos2 { pos2(rect.left() + 12.0, rect.top() + 15.0 + row * 20.0) };
    let write = |row, text: String, font, color| {
        painter.text(line(row), Align2::LEFT_CENTER, text, font, color);
    };
    let name = locator(state, slot);
    if !occupied(state, slot) {
        painter.rect_stroke(rect, theme::RADIUS, border, StrokeKind::Inside);
        write(0.0, name, theme::medium(12.5), p.muted);
        write(1.0, "Vazio".into(), theme::sans(12.5), p.muted);
        return;
    }
    painter.rect(
        rect,
        theme::RADIUS,
        p.background,
        border,
        StrokeKind::Inside,
    );
    let mut mark = rect;
    mark.set_width(3.0);
    painter.rect_filled(mark, 0.0, theme::CYAN);
    let join = |metrics: [Metric; 2]| {
        let values: Vec<_> = metrics
            .iter()
            .filter_map(|m| state.text(slot, *m))
            .collect();
        values.join(" · ")
    };
    let size = join([metric::MODULE_SIZE, metric::MODULE_GENERATION]);
    let detail = join([metric::MODULE_CONFIGURED, metric::MODULE_VENDOR]);
    copy_on_click(ui, response, &format!("{name}: {size}, {detail}"));
    write(0.0, name, theme::medium(12.5), p.muted);
    write(1.0, size, theme::mono_medium(14.0), p.text);
    write(2.0, detail, theme::sans(12.0), p.muted);
}
