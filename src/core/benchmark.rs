//! Testes de desempenho: o que cada um mede e como comparar duas execuções.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// Muda sempre que um teste passa a trabalhar de outro jeito, porque os números
/// de antes deixam de servir de comparação.
pub const METHOD: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Suite {
    Cpu,
    Memory,
    Disk,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Test {
    Sha256Single,
    Sha256All,
    MatrixSingle,
    MatrixAll,
    SortSingle,
    SortAll,
    MemoryRead,
    MemoryWrite,
    MemoryCopy,
    MemoryLatency,
    DiskWrite,
    DiskRead,
    DiskRandomRead,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Measure {
    BytesPerSecond,
    FlopsPerSecond,
    ItemsPerSecond,
    ReadsPerSecond,
    Nanoseconds,
}

impl Suite {
    pub const ALL: [Self; 3] = [Self::Cpu, Self::Memory, Self::Disk];

    pub fn tests(self) -> &'static [Test] {
        match self {
            Self::Cpu => &[
                Test::Sha256Single,
                Test::Sha256All,
                Test::MatrixSingle,
                Test::MatrixAll,
                Test::SortSingle,
                Test::SortAll,
            ],
            Self::Memory => &[
                Test::MemoryRead,
                Test::MemoryWrite,
                Test::MemoryCopy,
                Test::MemoryLatency,
            ],
            Self::Disk => &[Test::DiskWrite, Test::DiskRead, Test::DiskRandomRead],
        }
    }
}

impl Test {
    pub fn measure(self) -> Measure {
        match self {
            Self::Sha256Single
            | Self::Sha256All
            | Self::MemoryRead
            | Self::MemoryWrite
            | Self::MemoryCopy
            | Self::DiskWrite
            | Self::DiskRead => Measure::BytesPerSecond,
            Self::MatrixSingle | Self::MatrixAll => Measure::FlopsPerSecond,
            Self::SortSingle | Self::SortAll => Measure::ItemsPerSecond,
            Self::DiskRandomRead => Measure::ReadsPerSecond,
            Self::MemoryLatency => Measure::Nanoseconds,
        }
    }

    fn lower_is_better(self) -> bool {
        self.measure() == Measure::Nanoseconds
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Score {
    pub test: Test,
    pub value: f64,
}

/// Uma execução completa de um grupo de testes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Run {
    pub at: DateTime<Utc>,
    pub method: u32,
    pub suite: Suite,
    /// Modelo do processador ou do disco, ou nada para a memória.
    pub target: Option<String>,
    pub threads: usize,
    pub scores: Vec<Score>,
}

impl Run {
    /// Se as duas execuções mediram a mesma coisa.
    pub fn is_comparable(&self, other: &Self) -> bool {
        let what = |run: &Self| (run.method, run.suite, run.target.clone(), run.threads);
        what(self) == what(other)
    }

    pub fn value(&self, test: Test) -> Option<f64> {
        self.scores.iter().find(|s| s.test == test).map(|s| s.value)
    }

    /// Quanto o resultado melhorou desde `before`, em porcentagem.
    pub fn gain(&self, before: &Self, test: Test) -> Option<f64> {
        let (now, then) = (self.value(test)?, before.value(test)?);
        if now <= 0.0 || then <= 0.0 {
            return None;
        }
        let ratio = if test.lower_is_better() {
            then / now
        } else {
            now / then
        };
        Some((ratio - 1.0) * 100.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(value: f64, latency: f64) -> Run {
        let score = |test, value| Score { test, value };
        Run {
            at: Utc::now(),
            method: METHOD,
            suite: Suite::Memory,
            target: None,
            threads: 8,
            scores: vec![
                score(Test::MemoryRead, value),
                score(Test::MemoryLatency, latency),
            ],
        }
    }

    #[test]
    fn a_shorter_latency_is_a_gain() {
        let (before, after) = (run(100.0, 80.0), run(110.0, 100.0));
        let gain = |test| after.gain(&before, test).unwrap().round();
        assert_eq!(gain(Test::MemoryRead), 10.0);
        assert_eq!(gain(Test::MemoryLatency), -20.0);
        assert_eq!(after.gain(&before, Test::DiskRead), None);
    }

    #[test]
    fn different_methods_are_not_compared() {
        let (before, mut after) = (run(1.0, 1.0), run(1.0, 1.0));
        assert!(after.is_comparable(&before));
        after.method += 1;
        assert!(!after.is_comparable(&before));
    }
}
