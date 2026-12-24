//! Energia usada por período, a partir do histórico em disco.

use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};

use chrono::{DateTime, Local, NaiveDate, TimeDelta, Utc};

use crate::monitoring::archive::{Archive, Energy, Query};

/// Dias exibidos, contando o de hoje.
pub const DAYS: u32 = 30;

const REFRESH: Duration = Duration::from_secs(60);

/// Soma de um período, em watts-hora, e o tempo em que houve leitura.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Total {
    pub watt_hours: f64,
    pub minutes: u32,
}

impl Total {
    fn add(&mut self, slot: &Energy) {
        self.watt_hours += slot.watt_hours;
        self.minutes += slot.minutes;
    }

    fn merge(&mut self, other: &Self) {
        self.watt_hours += other.watt_hours;
        // Os componentes são lidos ao mesmo tempo, e não um depois do outro.
        self.minutes = self.minutes.max(other.minutes);
    }
}

/// Hoje, os últimos 7 dias e os últimos 30.
pub type Periods = [Total; 3];
pub const PERIODS: [(&str, u32); 3] = [("Hoje", 1), ("7 dias", 7), ("30 dias", DAYS)];

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Summary {
    pub components: Vec<(String, Periods)>,
    pub all: Periods,
    /// Do mais antigo ao de hoje, inclusive os dias sem leitura.
    pub days: Vec<(NaiveDate, f64)>,
}

impl Summary {
    fn new(slots: &[Energy], today: NaiveDate, local: impl Fn(DateTime<Utc>) -> NaiveDate) -> Self {
        let mut components: BTreeMap<&str, Periods> = BTreeMap::new();
        let first = today - TimeDelta::days(i64::from(DAYS) - 1);
        let mut days: Vec<_> = first
            .iter_days()
            .take(DAYS as usize)
            .map(|d| (d, 0.0))
            .collect();
        for slot in slots {
            let age = (today - local(slot.start)).num_days();
            let Ok(age) = usize::try_from(age) else {
                continue;
            };
            let Some(day) = days.iter_mut().rev().nth(age) else {
                continue;
            };
            day.1 += slot.watt_hours;
            let periods = components.entry(&slot.name).or_default();
            for (total, (_, length)) in periods.iter_mut().zip(PERIODS) {
                if age < length as usize {
                    total.add(slot);
                }
            }
        }
        let mut all = Periods::default();
        for periods in components.values() {
            for (total, part) in all.iter_mut().zip(periods) {
                total.merge(part);
            }
        }
        Self {
            components: components
                .into_iter()
                .map(|(name, periods)| (name.to_owned(), periods))
                .collect(),
            all,
            days,
        }
    }
}

#[derive(Default)]
pub struct EnergyUse {
    pub summary: Option<Result<Summary, String>>,
    query: Option<Query<Vec<Energy>>>,
    asked: Option<Instant>,
}

impl EnergyUse {
    /// Relê uma vez por minuto enquanto a página está aberta.
    pub fn poll(&mut self, archive: Option<&Archive>, visible: bool) {
        if let Some(result) = self.query.as_ref().and_then(Query::poll) {
            self.query = None;
            let local = |at: DateTime<Utc>| at.with_timezone(&Local).date_naive();
            let summary = |slots: Vec<_>| Summary::new(&slots, Local::now().date_naive(), local);
            self.summary = Some(result.map(summary));
        }
        let old = self.asked.is_none_or(|at| at.elapsed() >= REFRESH);
        if visible
            && old
            && self.query.is_none()
            && let Some(archive) = archive
        {
            self.asked = Some(Instant::now());
            // Um dia a mais cobre a diferença de fuso.
            let from = Utc::now() - TimeDelta::days(i64::from(DAYS) + 1);
            self.query = Some(archive.energy(from));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_period_includes_today_and_ignores_older_days() {
        let today = NaiveDate::from_ymd_opt(2026, 3, 10).unwrap();
        let slot = |days_ago: i64, name: &str, watt_hours| Energy {
            start: (today - TimeDelta::days(days_ago))
                .and_hms_opt(12, 0, 0)
                .unwrap()
                .and_utc(),
            name: name.into(),
            watt_hours,
            minutes: 15,
        };
        let slots = [
            slot(40, "CPU", 1000.0),
            slot(29, "CPU", 8.0),
            slot(7, "CPU", 4.0),
            slot(6, "CPU", 2.0),
            slot(0, "CPU", 1.0),
            slot(0, "GPU", 10.0),
        ];
        let summary = Summary::new(&slots, today, |at| at.date_naive());
        assert_eq!(summary.all.map(|t| t.watt_hours), [11.0, 13.0, 25.0]);
        // Dois componentes ao mesmo tempo não dobram o tempo medido.
        assert_eq!(summary.all[0].minutes, 15);
        assert_eq!(summary.components.len(), 2);
        assert_eq!(summary.days.len(), 30);
        assert_eq!(summary.days[29], (today, 11.0));
        assert_eq!(summary.days[0].1, 8.0);
    }
}
