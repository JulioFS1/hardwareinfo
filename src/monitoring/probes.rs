//! Executa as verificações de compatibilidade em paralelo e com prazo.

use std::{
    panic::catch_unwind,
    sync::mpsc::{self, Receiver},
    thread,
    time::{Duration, Instant},
};

use super::scheduler::Notify;
use crate::core::{
    compat::{Probe, ProbeEntry, ProbeResult, ProbeStatus},
    trial,
};

/// O WMI pode levar alguns segundos na primeira consulta depois da
/// inicialização do Windows.
pub const TIMEOUT: Duration = Duration::from_secs(20);

pub struct ProbeRun {
    probes: Vec<Probe>,
    results: Vec<Option<ProbeEntry>>,
    inbox: Receiver<(usize, ProbeEntry)>,
    started: Instant,
}

impl ProbeRun {
    pub fn start(probes: Vec<Probe>, notify: Notify) -> Self {
        let (tx, inbox) = mpsc::channel();
        for (index, probe) in probes.iter().copied().enumerate() {
            let (sender, notify) = (tx.clone(), notify.clone());
            let spawned = thread::Builder::new()
                .name("verificacao".into())
                .spawn(move || {
                    let begin = Instant::now();
                    let entry = entry(&probe, run(&probe), begin.elapsed());
                    // O destinatário some se o diagnóstico for refeito.
                    let _ = sender.send((index, entry));
                    notify();
                });
            if let Err(error) = spawned {
                let result = ProbeResult::error(error.to_string());
                let _ = tx.send((index, entry(&probe, result, Duration::ZERO)));
            }
        }
        Self {
            results: vec![None; probes.len()],
            probes,
            inbox,
            started: Instant::now(),
        }
    }

    /// Recebe os resultados prontos e encerra os que passaram do prazo.
    pub fn poll(&mut self) {
        self.poll_with_timeout(TIMEOUT);
    }

    fn poll_with_timeout(&mut self, timeout: Duration) {
        for (index, entry) in self.inbox.try_iter() {
            tracing::info!(
                fonte = entry.name,
                estado = entry.status.label(),
                detalhe = entry.detail,
                ms = entry.elapsed_ms,
                "verificação concluída"
            );
            self.results[index] = Some(entry);
        }
        // As que esperam a vez no modo seguro ainda não começaram.
        if trial::is_busy() {
            self.started = Instant::now();
        }
        if self.started.elapsed() < timeout {
            return;
        }
        for (probe, slot) in self.probes.iter().zip(&mut self.results) {
            slot.get_or_insert_with(|| {
                let detail = format!("não respondeu em {} s", timeout.as_secs());
                entry(
                    probe,
                    ProbeResult::new(ProbeStatus::TimedOut, detail),
                    timeout,
                )
            });
        }
    }

    pub fn is_done(&self) -> bool {
        self.results.iter().all(Option::is_some)
    }

    pub fn items(&self) -> impl Iterator<Item = (&Probe, Option<&ProbeEntry>)> {
        self.probes
            .iter()
            .zip(self.results.iter().map(Option::as_ref))
    }

    /// Resultados já disponíveis.
    pub fn entries(&self) -> Vec<ProbeEntry> {
        self.results.iter().flatten().cloned().collect()
    }
}

fn run(probe: &Probe) -> ProbeResult {
    let _pass = match trial::enter(probe.name) {
        Ok(pass) => pass,
        Err(refusal) => return ProbeResult::new(ProbeStatus::Skipped, refusal.text()),
    };
    catch_unwind(probe.run).unwrap_or_else(|_| ProbeResult::error("falha interna na verificação"))
}

fn entry(probe: &Probe, result: ProbeResult, elapsed: Duration) -> ProbeEntry {
    ProbeEntry {
        id: probe.id,
        name: probe.name,
        status: result.status,
        detail: result.detail,
        elapsed_ms: elapsed.as_millis().try_into().unwrap_or(u64::MAX),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::core::compat::ProbeId;

    fn probe(run: fn() -> ProbeResult) -> Probe {
        Probe {
            id: ProbeId::Sysinfo,
            name: "teste",
            purpose: "",
            run,
        }
    }

    #[test]
    fn a_hung_or_panicking_probe_does_not_hide_the_others() {
        let probes = vec![
            probe(|| ProbeResult::ok("respondeu")),
            probe(|| panic!("defeito proposital")),
            probe(|| {
                thread::sleep(Duration::from_secs(5));
                ProbeResult::ok("tarde demais")
            }),
        ];
        let mut run = ProbeRun::start(probes, Arc::new(|| {}));
        thread::sleep(Duration::from_millis(300));
        run.poll();
        assert!(!run.is_done());
        run.poll_with_timeout(Duration::ZERO);
        assert!(run.is_done());
        let status: Vec<_> = run.items().map(|(_, e)| e.unwrap().status).collect();
        assert_eq!(
            status,
            [ProbeStatus::Ok, ProbeStatus::Error, ProbeStatus::TimedOut]
        );
    }
}
