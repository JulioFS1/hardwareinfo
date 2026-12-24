//! Regras de alerta, criação de novas regras e ocorrências.

use chrono::{DateTime, Local, TimeDelta, Utc};
use eframe::egui::{ComboBox, DragValue, Id, RichText, Ui};

use super::{
    theme::{self, palette},
    widgets::{Level, choices, panel, status_row, toggle},
};
use crate::{
    app::{
        alerts::{Condition, Direction, Occurrence, Rule, Severity, margin},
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
    also: Option<Extra>,
}

/// Segunda condição em preenchimento.
#[derive(Debug, Clone)]
struct Extra {
    sensor: Sensor,
    direction: Direction,
    limit: f64,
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
    panel(ui, "Avisos do Windows", |ui| toasts(ui, state));
    panel(ui, "Ocorrências", |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        if state.alerts.log().len() == 0 {
            hint(ui, "Nenhum alerta disparou.");
        }
        for occurrence in state.alerts.log().take(50) {
            occurrence_row(ui, occurrence);
        }
        if state.alerts.log().any(|o| !o.is_active()) {
            ui.add_space(8.0);
            if ui.button("Limpar encerradas").clicked() {
                state.clear_alerts();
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
    second_condition(ui, state, available, &mut draft);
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

fn toasts(ui: &mut Ui, state: &mut AppState) {
    let mut settings = state.settings.clone();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let label = if settings.notifications {
            "Ligados"
        } else {
            "Desligados"
        };
        if toggle(ui, label, settings.notifications).clicked() {
            settings.notifications = !settings.notifications;
        }
        if !settings.notifications {
            return;
        }
        if let Some(until) = state.silenced_until.filter(|_| state.is_silenced()) {
            if ui.button("Voltar a avisar").clicked() {
                state.silenced_until = None;
            }
            let until = until.with_timezone(&Local).format("%H:%M");
            hint(
                ui,
                &format!("Em silêncio até {until}. Os alertas continuam sendo registrados."),
            );
        } else {
            if ui.button("Silenciar por 1 hora").clicked() {
                state.silenced_until = Some(Utc::now() + TimeDelta::hours(1));
            }
            hint(
                ui,
                "Aparecem quando um alerta começa, mesmo com a janela fechada na bandeja.",
            );
        }
    });
    state.update_settings(settings);
}

fn second_condition(ui: &mut Ui, state: &AppState, available: &[Sensor], draft: &mut Draft) {
    ui.horizontal_wrapped(|ui| {
        let Some(extra) = &mut draft.also else {
            let first = draft.sensor.as_ref().and(available.first());
            ui.add_enabled_ui(first.is_some(), |ui| {
                if ui.button("Adicionar segunda condição").clicked() {
                    draft.also = first.map(|sensor| extra(state, sensor));
                }
            });
            return;
        };
        hint(ui, "E também");
        ComboBox::from_id_salt("segunda-leitura")
            .width(330.0)
            .height(320.0)
            .selected_text(extra.sensor.title(&state.store))
            .show_ui(ui, |ui| {
                for sensor in available {
                    let title = sensor.title(&state.store);
                    if ui
                        .selectable_label(extra.sensor == *sensor, title)
                        .clicked()
                    {
                        *extra = self::extra(state, sensor);
                    }
                }
            });
        let directions = [Direction::Above, Direction::Below];
        let directions = directions.map(|d| (d, d.label().to_owned()));
        choices(ui, "segunda-direcao", &mut extra.direction, directions);
        let suffix = unit(state, &extra.sensor).map_or(String::new(), suffix);
        ui.add(
            DragValue::new(&mut extra.limit)
                .max_decimals(1)
                .suffix(suffix),
        );
        if ui.button("Tirar").clicked() {
            draft.also = None;
        }
    });
}

fn extra(state: &AppState, sensor: &Sensor) -> Extra {
    let draft = suggested(state, sensor);
    Extra {
        sensor: sensor.clone(),
        direction: draft.direction,
        limit: draft.limit,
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
        also: draft.also.as_ref().map(|extra| Condition {
            device: extra.sensor.device.0.to_string(),
            metric: extra.sensor.metric.0.to_owned(),
            direction: extra.direction,
            limit: extra.limit,
        }),
        notify: true,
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
        also: None,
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
            if toggle(ui, "Avisar", rule.notify)
                .on_hover_text("Mostra também um aviso do Windows")
                .clicked()
            {
                rule.notify = !rule.notify;
            }
            let also = rule.also.as_ref().map(|c| second_text(state, available, c));
            let detail = format!(
                "{} {}{} por {} s, {}. Termina ao recuar {}",
                rule.direction.label(),
                format::number(rule.limit, unit),
                also.unwrap_or_default(),
                rule.hold_seconds,
                rule.severity.label().to_lowercase(),
                format::number(margin(rule.limit, unit), unit),
            );
            status_row(ui, level, &title, label, &detail);
        });
    }
    rules.retain(|rule| Some(rule.id) != removed);
}

fn second_text(state: &AppState, available: &[Sensor], condition: &Condition) -> String {
    let same = |s: &&Sensor| s.device.0 == condition.device && s.metric.0 == condition.metric;
    let sensor = available.iter().find(same);
    let title = sensor.map_or_else(|| condition.metric.clone(), |s| s.title(&state.store));
    let unit = sensor.and_then(|s| unit(state, s)).unwrap_or(Unit::None);
    let direction = condition.direction.label().to_lowercase();
    let limit = format::number(condition.limit, unit);
    format!(", com {title} {direction} {limit},")
}

fn occurrence_row(ui: &mut Ui, occurrence: &Occurrence) {
    let time = |at: DateTime<Utc>| {
        let at = at.with_timezone(&Local);
        let today = at.date_naive() == Local::now().date_naive();
        at.format(if today {
            "%H:%M:%S"
        } else {
            "%d/%m/%Y %H:%M:%S"
        })
    };
    let started = time(occurrence.started);
    let period = match occurrence.ended {
        Some(ended) => format!("{started} a {}", time(ended)),
        None if occurrence.interrupted => format!("{started}, até o aplicativo fechar"),
        None => format!("Desde {started}"),
    };
    let detail = format!(
        "{period}. {} {}, chegou a {}",
        occurrence.rule.direction.label(),
        format::number(occurrence.rule.limit, occurrence.unit),
        format::number(occurrence.worst, occurrence.unit),
    );
    let level = if occurrence.is_active() {
        occurrence.rule.severity.into()
    } else {
        Level::Neutral
    };
    let label = occurrence.rule.severity.label();
    status_row(ui, level, &occurrence.title, label, &detail);
}
