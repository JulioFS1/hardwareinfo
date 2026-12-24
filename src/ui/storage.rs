//! Discos físicos: identificação, volumes e saúde.

use eframe::egui::{Id, Ui};

use super::{
    disk_map,
    widgets::{GAP, Level, choices, empty, panel, properties, status_row, volumes},
};
use crate::{
    app::state::AppState,
    core::{
        drive_health::Verdict,
        metrics::{DeviceId, Metric, Outcome, metric},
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

const ACTIVITY: &[(&str, Metric)] = &[
    ("Leitura", metric::DRIVE_READ_RATE),
    ("Gravação", metric::DRIVE_WRITE_RATE),
    ("Tempo ativo", metric::DRIVE_ACTIVE),
];

const HEALTH: &[(&str, Metric)] = &[
    ("Temperatura", metric::DRIVE_TEMPERATURE),
    ("Limite do fabricante", metric::DRIVE_WARNING),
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
    let tab = Id::unique("aba-armazenamento");
    let mut map = ui.data(|d| d.get_temp(tab).unwrap_or(false));
    let options = [(false, "Discos".into()), (true, "Espaço ocupado".into())];
    choices(ui, "abas", &mut map, options);
    ui.data_mut(|d| d.insert_temp(tab, map));
    if map {
        disk_map::show(ui, state);
    } else {
        drives(ui, state);
    }
}

fn drives(ui: &mut Ui, state: &AppState) {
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
                properties(left, state, &drive, ACTIVITY, false);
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
