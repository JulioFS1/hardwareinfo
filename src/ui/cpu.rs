//! Processador: utilização, carga por thread e identificação.

use eframe::egui::{Align2, Rect, Sense, Ui, pos2, vec2};

use super::{
    theme::{self, palette},
    widgets::{GAP, bar, panel, properties, usage_panel},
};
use crate::{
    app::{format, state::AppState},
    core::metrics::{DeviceId, Metric, SampleStatus, Unit, metric},
};

pub fn show(ui: &mut Ui, state: &mut AppState) {
    ui.spacing_mut().item_spacing.y = GAP;
    usage_panel(
        ui,
        state,
        "Utilização",
        "cpu",
        &DeviceId::CPU,
        metric::CPU_USAGE,
    );
    panel(ui, "Carga por thread", |ui| threads(ui, state));
    for (title, rows) in SECTIONS {
        panel(ui, title, |ui| {
            properties(ui, state, &DeviceId::CPU, rows, true);
            if *title == CORES {
                hybrid(ui, state);
            }
        });
    }
}

const CORES: &str = "Núcleos e clocks";

const SECTIONS: &[(&str, &[(&str, Metric)])] = &[
    (
        "Identificação",
        &[
            ("Modelo", metric::CPU_BRAND),
            ("Fabricante", metric::CPU_VENDOR),
            ("Codinome", metric::CPU_CODENAME),
            ("Soquete", metric::CPU_SOCKET),
            ("Família", metric::CPU_FAMILY),
            ("Modelo (CPUID)", metric::CPU_MODEL),
            ("Stepping", metric::CPU_STEPPING),
            ("Microcódigo", metric::CPU_MICROCODE),
            ("Virtualização", metric::CPU_VIRTUALIZATION),
            ("Instruções", metric::CPU_FEATURES),
        ],
    ),
    (
        CORES,
        &[
            ("Clock base", metric::CPU_BASE_CLOCK),
            ("Clock máximo", metric::CPU_MAX_CLOCK),
            ("Clock do barramento", metric::CPU_BUS_CLOCK),
            ("Núcleos físicos", metric::CPU_CORES),
            ("Threads", metric::CPU_THREADS),
        ],
    ),
    (
        "Cache, somando todos os núcleos",
        &[
            ("L1 de dados", metric::CPU_L1D),
            ("L1 de instruções", metric::CPU_L1I),
            ("L2", metric::CPU_L2),
            ("L3", metric::CPU_L3),
        ],
    ),
];

/// Só existe em processadores com dois tipos de núcleo.
fn hybrid(ui: &mut Ui, state: &AppState) {
    let cpu = DeviceId::CPU;
    if state.store.latest(&cpu, metric::CPU_P_CORES).is_some() {
        let rows = [
            ("Núcleos de desempenho", metric::CPU_P_CORES),
            ("Núcleos de eficiência", metric::CPU_E_CORES),
        ];
        properties(ui, state, &cpu, &rows, true);
    }
}

fn threads(ui: &mut Ui, state: &AppState) {
    let p = palette(ui);
    let samples: Vec<_> = (0..)
        .map_while(|i| {
            let device = DeviceId::cpu_thread(i);
            state.store.latest(&device, metric::CPU_USAGE)
        })
        .collect();
    let columns = ((ui.available_width() / 210.0) as usize)
        .clamp(1, 8)
        .min(samples.len().max(1));
    ui.spacing_mut().item_spacing = vec2(18.0, 2.0);
    // Preenche por coluna, para que a numeração desça na vertical.
    let rows = samples.len().div_ceil(columns);
    ui.columns(columns, |cells| {
        for (index, sample) in samples.iter().enumerate() {
            let ui = &mut cells[index / rows];
            let size = vec2(ui.available_width(), 22.0);
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            let current = state.status("cpu", sample) == SampleStatus::Available;
            let value = sample.number().filter(|_| current);
            let text = value.map_or("—".into(), |v| format::number(v, Unit::Percent));
            let painter = ui.painter();
            let y = rect.center().y;
            let font = theme::mono(12.0);
            painter.text(
                pos2(rect.left(), y),
                Align2::LEFT_CENTER,
                format!("{index:>2}"),
                font.clone(),
                p.muted,
            );
            painter.text(
                pos2(rect.right(), y),
                Align2::RIGHT_CENTER,
                text,
                font,
                p.text,
            );
            let track = Rect::from_min_max(
                pos2(rect.left() + 26.0, y - 3.0),
                pos2(rect.right() - 62.0, y + 3.0),
            );
            bar(painter, track, value, p);
        }
    });
}
