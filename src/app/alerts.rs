//! Alertas com limites definidos pelo usuário.
//!
//! Um alerta só começa depois de o valor ficar além do limite pelo tempo
//! mínimo, e só termina depois de recuar uma margem pelo mesmo tempo. Assim uma
//! leitura que oscila em torno do limite não gera avisos repetidos.

use std::collections::{HashMap, VecDeque};

use chrono::{DateTime, TimeDelta, Utc};
use serde::{Deserialize, Serialize};

use crate::core::metrics::Unit;

/// Ocorrências guardadas em memória.
const LOG_SIZE: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Info,
    #[default]
    Attention,
    High,
    Critical,
}

impl Severity {
    pub const ALL: [Self; 4] = [Self::Info, Self::Attention, Self::High, Self::Critical];

    pub fn label(self) -> &'static str {
        match self {
            Self::Info => "Informativo",
            Self::Attention => "Atenção",
            Self::High => "Elevado",
            Self::Critical => "Crítico",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    #[default]
    Above,
    Below,
}

impl Direction {
    pub fn label(self) -> &'static str {
        match self {
            Self::Above => "Acima de",
            Self::Below => "Abaixo de",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Rule {
    pub id: u32,
    pub device: String,
    pub metric: String,
    pub direction: Direction,
    pub limit: f64,
    pub severity: Severity,
    /// Tempo mínimo além do limite, em segundos.
    pub hold_seconds: u32,
    pub enabled: bool,
}

impl Rule {
    fn is_beyond(&self, value: f64) -> bool {
        match self.direction {
            Direction::Above => value >= self.limit,
            Direction::Below => value <= self.limit,
        }
    }

    /// Se o valor já recuou o bastante para o alerta terminar.
    fn is_back(&self, value: f64, unit: Unit) -> bool {
        let margin = margin(self.limit, unit);
        match self.direction {
            Direction::Above => value < self.limit - margin,
            Direction::Below => value > self.limit + margin,
        }
    }

    fn worse(&self, a: f64, b: f64) -> f64 {
        match self.direction {
            Direction::Above => a.max(b),
            Direction::Below => a.min(b),
        }
    }
}

/// Quanto o valor precisa recuar para o alerta terminar.
pub fn margin(limit: f64, unit: Unit) -> f64 {
    match unit {
        Unit::Celsius => 3.0,
        Unit::Percent => 2.0,
        _ => limit.abs() * 0.03,
    }
}

/// Leitura que uma regra acompanha.
pub struct Reading {
    /// Componente e leitura, para o registro.
    pub title: String,
    pub value: f64,
    pub unit: Unit,
    pub at: DateTime<Utc>,
}

/// Ocorrência de um alerta.
#[derive(Debug, Clone, PartialEq)]
pub struct Occurrence {
    pub rule: Rule,
    pub title: String,
    pub unit: Unit,
    pub started: DateTime<Utc>,
    /// `None` enquanto o alerta está ativo.
    pub ended: Option<DateTime<Utc>>,
    /// Pior valor durante a ocorrência.
    pub worst: f64,
}

#[derive(Debug, Clone, Copy, Default)]
struct Tracker {
    active: bool,
    /// Desde quando o valor pede uma mudança de estado.
    since: Option<DateTime<Utc>>,
    last: Option<DateTime<Utc>>,
}

#[derive(Debug, Default)]
pub struct Alerts {
    trackers: HashMap<u32, Tracker>,
    /// Da mais recente para a mais antiga.
    log: VecDeque<Occurrence>,
}

impl Alerts {
    /// Aplica as leituras atuais. Uma regra sem leitura mantém o estado: a falta
    /// de dado não prova que o problema acabou.
    pub fn update(&mut self, rules: &[Rule], read: impl Fn(&Rule) -> Option<Reading>) {
        let enabled = |id: u32| rules.iter().any(|rule| rule.id == id && rule.enabled);
        self.trackers.retain(|id, _| enabled(*id));
        for occurrence in self.log.iter_mut().filter(|o| o.ended.is_none()) {
            if !enabled(occurrence.rule.id) {
                occurrence.ended = Some(Utc::now());
            }
        }
        for rule in rules.iter().filter(|rule| rule.enabled) {
            if let Some(reading) = read(rule) {
                self.step(rule, reading);
            }
        }
    }

    fn step(&mut self, rule: &Rule, reading: Reading) {
        let tracker = self.trackers.entry(rule.id).or_default();
        if tracker.last.replace(reading.at) == Some(reading.at) {
            return;
        }
        let open = self.log.iter_mut();
        let open = open
            .into_iter()
            .find(|o| o.rule.id == rule.id && o.ended.is_none());
        if let Some(occurrence) = open {
            occurrence.worst = rule.worse(occurrence.worst, reading.value);
        }
        let wants_change = if tracker.active {
            rule.is_back(reading.value, reading.unit)
        } else {
            rule.is_beyond(reading.value)
        };
        if !wants_change {
            tracker.since = None;
            return;
        }
        let since = *tracker.since.get_or_insert(reading.at);
        if reading.at - since < TimeDelta::seconds(rule.hold_seconds.into()) {
            return;
        }
        tracker.since = None;
        tracker.active = !tracker.active;
        if tracker.active {
            self.log.push_front(Occurrence {
                rule: rule.clone(),
                title: reading.title,
                unit: reading.unit,
                started: since,
                ended: None,
                worst: reading.value,
            });
            self.log.truncate(LOG_SIZE);
        } else if let Some(occurrence) = self
            .log
            .iter_mut()
            .find(|o| o.rule.id == rule.id && o.ended.is_none())
        {
            occurrence.ended = Some(since);
        }
    }

    pub fn log(&self) -> impl ExactSizeIterator<Item = &Occurrence> {
        self.log.iter()
    }

    pub fn active(&self) -> impl Iterator<Item = &Occurrence> {
        self.log.iter().filter(|o| o.ended.is_none())
    }

    pub fn is_active(&self, id: u32) -> bool {
        self.trackers.get(&id).is_some_and(|t| t.active)
    }

    /// Apaga as ocorrências encerradas.
    pub fn clear_ended(&mut self) {
        self.log.retain(|o| o.ended.is_none());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(direction: Direction, limit: f64) -> Rule {
        Rule {
            id: 1,
            device: "gpu0".into(),
            metric: "gpu.temperature".into(),
            direction,
            limit,
            severity: Severity::High,
            hold_seconds: 3,
            enabled: true,
        }
    }

    /// Aplica uma leitura por segundo e devolve se o alerta estava ativo em
    /// cada uma.
    fn run(alerts: &mut Alerts, rule: &Rule, start: i64, values: &[f64]) -> Vec<bool> {
        let read = |second: i64, value: f64| Reading {
            title: "GPU".into(),
            value,
            unit: Unit::Celsius,
            at: DateTime::UNIX_EPOCH + TimeDelta::seconds(second),
        };
        let seconds = start..;
        let states = seconds.zip(values).map(|(second, value)| {
            alerts.update(std::slice::from_ref(rule), |_| Some(read(second, *value)));
            alerts.is_active(1)
        });
        states.collect()
    }

    #[test]
    fn short_spikes_and_small_oscillations_do_not_repeat_the_alert() {
        let rule = rule(Direction::Above, 80.0);
        let mut alerts = Alerts::default();
        assert_eq!(run(&mut alerts, &rule, 0, &[85.0, 85.0, 70.0]), [false; 3]);
        let states = run(&mut alerts, &rule, 10, &[80.0, 81.0, 82.0, 83.0]);
        assert_eq!(states, [false, false, false, true]);
        // Dentro da margem de 3 °C o alerta continua o mesmo.
        let wobble = [79.0, 81.0, 78.0, 79.0, 78.0, 79.0, 77.5];
        assert!(run(&mut alerts, &rule, 20, &wobble).iter().all(|on| *on));
        let states = run(&mut alerts, &rule, 30, &[70.0, 70.0, 70.0, 70.0]);
        assert_eq!(states, [true, true, true, false]);
        assert_eq!(alerts.log().len(), 1);
        let occurrence = alerts.log().next().unwrap();
        assert_eq!(occurrence.worst, 83.0);
        assert!(occurrence.ended.is_some());
    }

    #[test]
    fn missing_readings_keep_the_alert_and_removing_the_rule_ends_it() {
        let rule = rule(Direction::Below, 500.0);
        let mut alerts = Alerts::default();
        run(&mut alerts, &rule, 0, &[100.0; 4]);
        alerts.update(std::slice::from_ref(&rule), |_| None);
        assert_eq!(alerts.active().count(), 1);
        alerts.update(&[], |_| None);
        assert_eq!(alerts.active().count(), 0);
        assert_eq!(alerts.log().len(), 1);
    }
}
