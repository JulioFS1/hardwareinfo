//! Período exibido na página de monitoramento, quando vem do disco.

use std::time::{Duration, Instant};

use chrono::{TimeDelta, Utc};

use crate::monitoring::archive::{Archive, History, Query};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Range {
    /// Só o que está em memória, com todas as leituras.
    #[default]
    Now,
    Hour,
    Day,
    Week,
    Month,
}

impl Range {
    pub const ALL: [Self; 5] = [Self::Now, Self::Hour, Self::Day, Self::Week, Self::Month];

    pub fn label(self) -> &'static str {
        match self {
            Self::Now => "Agora",
            Self::Hour => "1 hora",
            Self::Day => "24 horas",
            Self::Week => "7 dias",
            Self::Month => "30 dias",
        }
    }

    /// Duração, ou `None` para o que está em memória.
    pub fn span(self) -> Option<TimeDelta> {
        match self {
            Self::Now => None,
            Self::Hour => Some(TimeDelta::hours(1)),
            Self::Day => Some(TimeDelta::days(1)),
            Self::Week => Some(TimeDelta::days(7)),
            Self::Month => Some(TimeDelta::days(30)),
        }
    }

    /// Pede o período ao arquivo.
    pub fn query(self, archive: &Archive, points: u32) -> Option<Query> {
        let now = Utc::now();
        Some(archive.query(now - self.span()?, now, points))
    }
}

/// Mais pontos do que isto não caberiam na largura de um gráfico.
const POINTS: u32 = 700;

/// Os dados mudam uma vez por minuto.
const REFRESH: Duration = Duration::from_secs(60);

#[derive(Default)]
pub struct Past {
    pub range: Range,
    pub data: Option<Result<History, String>>,
    shown: Range,
    query: Option<Query>,
    asked: Option<Instant>,
}

impl Past {
    pub fn poll(&mut self, archive: Option<&Archive>) {
        if self.range != self.shown {
            *self = Self {
                range: self.range,
                shown: self.range,
                ..Self::default()
            };
        }
        if let Some(result) = self.query.as_ref().and_then(Query::poll) {
            self.query = None;
            self.data = Some(result);
        }
        let old = self.asked.is_none_or(|at| at.elapsed() >= REFRESH);
        if self.query.is_none() && old && self.range != Range::Now {
            self.asked = Some(Instant::now());
            self.query = archive.and_then(|archive| self.range.query(archive, POINTS));
        }
    }

    /// Descarta o que foi lido, para reler em seguida.
    pub fn forget(&mut self) {
        self.asked = None;
        self.query = None;
        self.data = None;
    }
}
