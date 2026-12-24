//! Regras de alerta, criação de novas regras e ocorrências.

use chrono::Local;
use eframe::egui::{ComboBox, DragValue, Id, RichText, Ui};

use super::{
    theme::{self, palette},
    widgets::{Level, choices, panel, status_row, toggle},
};
use crate::{
    app::{
        alerts::{Direction, Occurrence, Rule, Severity, margin},
        format,
        sensors::{self, Sensor},
        state::AppState,
    },
    core::metrics::Unit,
};

const HOLD_CHOICES: [u32; 4] = [0, 5, 15, 60];

impl From<Severity> for Level {
    fn from(severity: Severity) -> Self {
        match severity {
            Severity::Info => Self::Neutral,
            Severity::Attention | Severity::High => Self::Warning,
            Severity::Critical => Self::Critical,
        }
    }
}

/// Regra em preenchimento. Vale até o aplicativo fechar.
#[derive(Debug, Clone, Default)]
struct Draft {
    sensor: Option<Sensor>,
    direction: Direction,
    limit: f64,
    severity: Severity,
    hold: u32,
}

pub fn show(ui: &mut Ui, state: &mut AppState) {
    // Só dá para escolher um limite para o que já teve ao menos uma leitura.
    let mut available = sensors::all(&state.store);
    available.retain(|s| state.store.stats(&s.device, s.metric).is_some());
    let mut rules = state.settings.alerts.clone();
    panel(ui, "Novo alerta", |ui| {
        create(ui, state, &available, &mut rules);
    });
    panel(ui, "Regras", |ui| list(ui, state, &available, &mut rules));
    panel(ui, "Ocorrências nesta sessão", |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        if state.alerts.log().len() == 0 {
            hint(ui, "Nenhum alerta disparou desde que o aplicativo abriu.");
        }
        for occurrence in state.alerts.log().take(50) {
            occurrence_row(ui, occurrence);
        }
        if state.alerts.log().any(|o| o.ended.is_some()) {
            ui.add_space(8.0);
            if ui.button("Limpar encerradas").clicked() {
                state.alerts.clear_ended();
            }
        }
    });
    if rules != state.settings.alerts {
        let mut settings = state.settings.clone();
        settings.alerts = rules;
        state.update_settings(settings);
    }
}

fn hint(ui: &mut Ui, text: &str) {
    let color = palette(ui).muted;
    ui.label(RichText::new(text).font(theme::sans(12.5)).color(color));
}

fn next_id(rules: &[Rule]) -> u32 {
    rules
        .iter()
        .map(|rule| rule.id)
        .max()
        .map_or(1, |id| id + 1)
}

fn create(ui: &mut Ui, state: &AppState, available: &[Sensor], rules: &mut Vec<Rule>) {
    let id = Id::unique("novo-alerta");
    let mut draft: Draft = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    let title = |sensor: &Sensor| sensor.title(&state.store);
    ui.horizontal_wrapped(|ui| {
        let current = draft
            .sensor
            .as_ref()
            .map_or("Escolha a leitura".into(), title);
        ComboBox::from_id_salt("leitura-do-alerta")
            .width(330.0)
            .height(320.0)
            .selected_text(current)
            .show_ui(ui, |ui| {
                for sensor in available {
                    let selected = draft.sensor.as_ref() == Some(sensor);
                    if ui.selectable_label(selected, title(sensor)).clicked() {
                        draft = suggested(state, sensor);
                    }
                }
            });
        let directions = [Direction::Above, Direction::Below];
        let directions = directions.map(|d| (d, d.label().to_owned()));
        choices(ui, "direcao", &mut draft.direction, directions);
        let unit = draft.sensor.as_ref().and_then(|s| unit(state, s));
        let suffix = unit.map_or(String::new(), suffix);
        ui.add(
            DragValue::new(&mut draft.limit)
                .max_decimals(1)
                .suffix(suffix),
        );
    });
    ui.horizontal_wrapped(|ui| {
        let severities = Severity::ALL.map(|s| (s, s.label().to_owned()));
        choices(ui, "nivel", &mut draft.severity, severities);
        hint(ui, "Por pelo menos");
        let holds = HOLD_CHOICES.map(|s| (s, format!("{s} s")));
        choices(ui, "tempo", &mut draft.hold, holds);
        ui.add_enabled_ui(draft.sensor.is_some() && draft.limit.is_finite(), |ui| {
            if ui.button("Criar alerta").clicked()
                && let Some(sensor) = &draft.sensor
            {
                rules.push(rule(next_id(rules), sensor, &draft));
            }
        });
    });
    if let Some(sensor) = &draft.sensor {
        let limit = sensors::manufacturer_limit(&state.store, sensor);
        match (limit, unit(state, sensor)) {
            (Some(limit), Some(unit)) => hint(
                ui,
                &format!("Limite do fabricante: {}", format::number(limit, unit)),
            ),
            _ => hint(
                ui,
                "O equipamento não informa um limite para esta leitura. O valor sugerido parte do que foi observado aqui.",
            ),
        }
    }
    ui.data_mut(|d| d.insert_temp(id, draft));

    let missing: Vec<_> = available
        .iter()
        .filter_map(|s| Some((s, sensors::manufacturer_limit(&state.store, s)?)))
        .filter(|(s, _)| !rules.iter().any(|r| follows(r, s)))
        .collect();
    if missing.is_empty() {
        return;
    }
    let label = format!("Criar com os limites do fabricante ({})", missing.len());
    if ui.button(label).clicked() {
        for (sensor, _) in missing {
            rules.push(rule(next_id(rules), sensor, &suggested(state, sensor)));
        }
    }
}

fn follows(rule: &Rule, sensor: &Sensor) -> bool {
    rule.device == sensor.device.0 && rule.metric == sensor.metric.0
}

fn rule(id: u32, sensor: &Sensor, draft: &Draft) -> Rule {
    Rule {
        id,
        device: sensor.device.0.to_string(),
        metric: sensor.metric.0.to_owned(),
        direction: draft.direction,
        limit: draft.limit,
        severity: draft.severity,
        hold_seconds: draft.hold,
        enabled: true,
    }
}

/// Parte do limite do fabricante ou, sem ele, do maior valor observado.
fn suggested(state: &AppState, sensor: &Sensor) -> Draft {
    let official = sensors::manufacturer_limit(&state.store, sensor);
    let observed = state.store.stats(&sensor.device, sensor.metric);
    let observed = observed.map(|stats| stats.max.ceil());
    Draft {
        sensor: Some(sensor.clone()),
        direction: Direction::Above,
        limit: official.or(observed).unwrap_or_default(),
        severity: Severity::High,
        hold: HOLD_CHOICES[1],
    }
}

fn unit(state: &AppState, sensor: &Sensor) -> Option<Unit> {
    let sample = state.store.latest(&sensor.device, sensor.metric);
    sample.map(|sample| sample.unit)
}

fn suffix(unit: Unit) -> String {
    let text = match unit {
        Unit::Celsius => " °C",
        Unit::Percent => " %",
        Unit::Volt => " V",
        Unit::Watt => " W",
        Unit::Rpm => " RPM",
        _ => "",
    };
    text.into()
}

fn list(ui: &mut Ui, state: &AppState, available: &[Sensor], rules: &mut Vec<Rule>) {
    if rules.is_empty() {
        hint(
            ui,
            "Nenhuma regra. O aplicativo não traz limites prontos, porque eles mudam de um equipamento para outro.",
        );
        return;
    }
    let mut removed = None;
    for rule in rules.iter_mut() {
        let sensor = available.iter().find(|s| follows(rule, s));
        let title = sensor.map_or_else(
            || format!("{} ({})", rule.metric, rule.device),
            |sensor| sensor.title(&state.store),
        );
        let unit = sensor.and_then(|s| unit(state, s)).unwrap_or(Unit::None);
        let (level, label) = if !rule.enabled {
            (Level::Neutral, "Desligado")
        } else if state.alerts.is_active(rule.id) {
            (rule.severity.into(), "Ativo")
        } else if sensor.is_none() {
            (Level::Neutral, "Sem leitura")
        } else {
            (Level::Ok, "Normal")
        };
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            if ui.button("Remover").clicked() {
                removed = Some(rule.id);
            }
            let action = if rule.enabled { "Ligado" } else { "Desligado" };
            if toggle(ui, action, rule.enabled).clicked() {
                rule.enabled = !rule.enabled;
            }
            let detail = format!(
                "{} {} por {} s, {}. Termina ao recuar {}",
                rule.direction.label(),
                format::number(rule.limit, unit),
                rule.hold_seconds,
                rule.severity.label().to_lowercase(),
                format::number(margin(rule.limit, unit), unit),
            );
            status_row(ui, level, &title, label, &detail);
        });
    }
    rules.retain(|rule| Some(rule.id) != removed);
}

fn occurrence_row(ui: &mut Ui, occurrence: &Occurrence) {
    let time = |at: chrono::DateTime<chrono::Utc>| at.with_timezone(&Local).format("%H:%M:%S");
    let period = match occurrence.ended {
        Some(ended) => format!("{} a {}", time(occurrence.started), time(ended)),
        None => format!("desde {}", time(occurrence.started)),
    };
    let detail = format!(
        "{period}. {} {}, chegou a {}",
        occurrence.rule.direction.label(),
        format::number(occurrence.rule.limit, occurrence.unit),
        format::number(occurrence.worst, occurrence.unit),
    );
    let level = if occurrence.ended.is_some() {
        Level::Neutral
    } else {
        occurrence.rule.severity.into()
    };
    let label = occurrence.rule.severity.label();
    status_row(ui, level, &occurrence.title, label, &detail);
}
