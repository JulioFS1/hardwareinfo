//! Sinais de vida da interface e dos coletores, para explicar um travamento.
//!
//! O que chama o sistema anota o que está fazendo. O vigia, em outra thread, só
//! lê essas anotações e escreve no log.

use std::{
    sync::{
        Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

static BEATS: AtomicU64 = AtomicU64::new(0);
static FROZEN: AtomicBool = AtomicBool::new(false);
static STAGE: Mutex<&str> = Mutex::new("início");
static BUSY: Mutex<Vec<(&str, Instant)>> = Mutex::new(Vec::new());

fn lock<T>(mutex: &'static Mutex<T>) -> MutexGuard<'static, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Anota o que a interface começa a fazer.
pub fn stage(name: &'static str) {
    tracing::info!(etapa = name, "abertura");
    *lock(&STAGE) = name;
    beat();
}

/// A interface está respondendo.
pub fn beat() {
    BEATS.fetch_add(1, Ordering::Relaxed);
}

/// Se a interface parou de responder.
pub fn is_frozen() -> bool {
    FROZEN.load(Ordering::Relaxed)
}

/// Consulta em andamento. Termina quando sai de escopo.
pub struct Busy(&'static str);

pub fn busy(name: &'static str) -> Busy {
    lock(&BUSY).push((name, Instant::now()));
    Busy(name)
}

impl Drop for Busy {
    fn drop(&mut self) {
        lock(&BUSY).retain(|(name, _)| *name != self.0);
    }
}

/// Consultas que passaram do tempo dado.
fn slow(limit: Duration) -> Vec<&'static str> {
    let busy = lock(&BUSY);
    let slow = busy.iter().filter(|(_, since)| since.elapsed() >= limit);
    slow.map(|(name, _)| *name).collect()
}

/// O que mudou desde a verificação anterior.
#[derive(Debug, Default)]
pub struct Watchdog {
    beats: u64,
    quiet: u32,
    reported: Vec<&'static str>,
}

/// Intervalo entre as verificações. Contar verificações, e não o relógio, evita
/// um alarme falso quando o computador volta da suspensão.
pub const TICK: Duration = Duration::from_secs(2);
const PATIENCE: u32 = 5;
const SLOW: Duration = Duration::from_secs(10);

impl Watchdog {
    pub fn check(&mut self) {
        let beats = BEATS.load(Ordering::Relaxed);
        self.quiet = if beats == self.beats {
            self.quiet + 1
        } else {
            0
        };
        self.beats = beats;
        let slow = slow(SLOW);
        for name in slow.iter().filter(|name| !self.reported.contains(name)) {
            tracing::warn!(coletor = *name, "consulta demorada, ainda sem resposta");
        }
        self.reported = slow;
        let frozen = self.quiet >= PATIENCE;
        if FROZEN.swap(frozen, Ordering::Relaxed) == frozen {
            return;
        }
        if frozen {
            let (stage, running) = (*lock(&STAGE), slow_names());
            tracing::error!(etapa = stage, coletores = running, "a interface parou");
        } else {
            tracing::warn!("a interface voltou a responder");
        }
    }
}

/// Todas as consultas em andamento, mesmo as que acabaram de começar.
fn slow_names() -> String {
    slow(Duration::ZERO).join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Um teste só, porque as anotações são do processo inteiro.
    #[test]
    fn silence_is_noticed_and_forgiven() {
        let mut watchdog = Watchdog::default();
        beat();
        for _ in 0..PATIENCE {
            watchdog.check();
            assert!(!is_frozen());
        }
        watchdog.check();
        assert!(is_frozen());
        beat();
        watchdog.check();
        assert!(!is_frozen());

        let first = busy("teste-a");
        let second = busy("teste-b");
        assert!(slow_names().contains("teste-a, teste-b"));
        drop(first);
        assert!(!slow_names().contains("teste-a"));
        drop(second);
    }
}
