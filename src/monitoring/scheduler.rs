//! Agendador: uma thread por coletor, com intervalo próprio.
//!
//! O isolamento por thread garante que uma fonte lenta, com erro ou em pânico
//! não atrase nem derrube as outras.

use std::{
    collections::HashMap,
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{
        Arc,
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use crate::{
    collectors::{Collector, CollectorInfo, SampleResult},
    core::{error::CollectorError, liveness, metrics::MetricSample, trial},
};

/// Chamado quando há novidade, para a interface se redesenhar.
pub type Notify = Arc<dyn Fn() + Send + Sync>;

/// Espera máxima entre tentativas de um coletor com falha.
const MAX_BACKOFF: Duration = Duration::from_secs(30);
const SHUTDOWN_LIMIT: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Health {
    Starting,
    Running,
    /// Falhou, mas continua tentando.
    Failing(CollectorError),
    /// Encerrado: recurso inexistente ou falha interna.
    Stopped(String),
}

impl std::fmt::Display for Health {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Starting => f.write_str("iniciando"),
            Self::Running => f.write_str("em funcionamento"),
            Self::Failing(error) => write!(f, "falhando: {error}"),
            Self::Stopped(reason) => write!(f, "encerrado: {reason}"),
        }
    }
}

#[derive(Debug)]
pub enum Event {
    Health(&'static str, Health),
    Inventory(Vec<MetricSample>),
    /// Conjunto completo das leituras dinâmicas do coletor.
    Samples(&'static str, Vec<MetricSample>),
}

#[derive(Debug, Clone, Copy)]
enum Command {
    SetInterval(Duration),
    SetPaused(bool),
    Stop,
}

struct Worker {
    info: CollectorInfo,
    commands: Sender<Command>,
    handle: JoinHandle<()>,
}

pub struct Monitor {
    workers: Vec<Worker>,
    events: Receiver<Event>,
}

impl Monitor {
    pub fn start(
        collectors: Vec<Box<dyn Collector>>,
        intervals: &HashMap<String, Duration>,
        notify: Notify,
    ) -> Self {
        let (events_tx, events) = mpsc::channel();
        let mut workers = Vec::new();
        for collector in collectors {
            let info = collector.info();
            let interval = intervals.get(info.id).copied();
            // Coletores sem intervalo padrão terminam depois do inventário.
            let interval = interval.or(info.default_interval).unwrap_or(MAX_BACKOFF);
            let (commands, inbox) = mpsc::channel();
            let runner = Runner {
                collector,
                info,
                interval: interval.max(info.min_interval),
                inbox,
                events: events_tx.clone(),
                notify: notify.clone(),
            };
            match thread::Builder::new()
                .name(format!("coletor-{}", info.id))
                .spawn(move || runner.run())
            {
                Ok(handle) => workers.push(Worker {
                    info,
                    commands,
                    handle,
                }),
                Err(error) => {
                    tracing::error!(coletor = info.id, %error, "não foi possível criar a thread");
                    let health = Health::Stopped(error.to_string());
                    let _ = events_tx.send(Event::Health(info.id, health));
                }
            }
        }
        Self { workers, events }
    }

    pub fn try_events(&self) -> impl Iterator<Item = Event> + '_ {
        self.events.try_iter()
    }

    pub fn set_paused(&self, paused: bool) {
        tracing::info!(paused, "monitoramento alterado");
        for worker in &self.workers {
            // Só falha se a thread já terminou, e aí não há o que pausar.
            let _ = worker.commands.send(Command::SetPaused(paused));
        }
    }

    pub fn set_interval(&self, id: &str, interval: Duration) {
        for worker in self.workers.iter().filter(|w| w.info.id == id) {
            let _ = worker.commands.send(Command::SetInterval(interval));
        }
    }
}

impl Drop for Monitor {
    fn drop(&mut self) {
        for worker in &self.workers {
            let _ = worker.commands.send(Command::Stop);
        }
        let deadline = Instant::now() + SHUTDOWN_LIMIT;
        for worker in self.workers.drain(..) {
            while !worker.handle.is_finished() && Instant::now() < deadline {
                thread::sleep(Duration::from_millis(5));
            }
            if worker.handle.is_finished() {
                let _ = worker.handle.join();
            } else {
                tracing::warn!(coletor = worker.info.id, "coletor não encerrou no prazo");
            }
        }
    }
}

struct Runner {
    collector: Box<dyn Collector>,
    info: CollectorInfo,
    interval: Duration,
    inbox: Receiver<Command>,
    events: Sender<Event>,
    notify: Notify,
}

/// Motivo para encerrar a thread do coletor.
struct Finished;

impl Runner {
    fn run(mut self) {
        if let Err(Finished) = self.run_inner() {
            tracing::info!(coletor = self.info.id, "coletor encerrado");
        }
    }

    fn run_inner(&mut self) -> Result<(), Finished> {
        let mut pass = Some(self.admission()?);
        self.health(Health::Starting)?;
        let mut failures = 0;
        while let Err(error) = self.guard(|c| c.detect())? {
            tracing::warn!(coletor = self.info.id, %error, "falha na inicialização");
            // Recurso inexistente não aparece com novas tentativas.
            if matches!(error, CollectorError::Unsupported(_)) {
                return self.health(Health::Stopped(error.to_string()));
            }
            self.health(Health::Failing(error))?;
            failures += 1;
            self.wait(backoff(self.interval, failures))?;
        }
        let inventory = self.guard(|c| c.inventory())?;
        if self.info.default_interval.is_none() {
            return self.finish_fixed(inventory);
        }
        match inventory {
            Ok(samples) if samples.is_empty() => {}
            Ok(samples) => self.send(Event::Inventory(samples))?,
            Err(error) => {
                tracing::warn!(coletor = self.info.id, %error, "inventário indisponível");
            }
        }
        tracing::info!(coletor = self.info.id, "coletor inicializado");

        let mut previous: Option<CollectorError> = None;
        let mut failures = 0;
        let mut first = true;
        loop {
            let result: SampleResult = self.guard(|c| c.sample())?;
            match result {
                Ok(samples) => {
                    if first || previous.take().is_some() {
                        self.health(Health::Running)?;
                    }
                    failures = 0;
                    self.send(Event::Samples(self.info.id, samples))?;
                }
                Err(error) => {
                    failures += 1;
                    // Registra só a mudança, para o log não crescer a cada ciclo.
                    if previous.as_ref() != Some(&error) {
                        tracing::warn!(coletor = self.info.id, %error, "falha na coleta");
                        self.health(Health::Failing(error.clone()))?;
                        previous = Some(error);
                    }
                }
            }
            first = false;
            // A primeira leitura completa encerra o teste do modo seguro.
            pass.take();
            self.wait(backoff(self.interval, failures))?;
        }
    }

    /// Espera o modo seguro liberar este coletor.
    fn admission(&mut self) -> Result<trial::Pass, Finished> {
        const RETRY: Duration = Duration::from_secs(1);
        let mut told = None;
        loop {
            match trial::enter(self.info.name) {
                Ok(pass) => return Ok(pass),
                Err(refusal) => {
                    if told.replace(refusal) != Some(refusal) {
                        self.health(Health::Failing(refusal.into()))?;
                    }
                    self.wait(RETRY)?;
                }
            }
        }
    }

    /// Encerra um coletor que só tem inventário, deixando o resultado visível.
    fn finish_fixed(&self, inventory: SampleResult) -> Result<(), Finished> {
        match inventory {
            Ok(samples) => {
                tracing::info!(coletor = self.info.id, "inventário concluído");
                self.send(Event::Inventory(samples))?;
                self.health(Health::Running)
            }
            Err(error) => {
                tracing::warn!(coletor = self.info.id, %error, "inventário indisponível");
                self.health(Health::Stopped(error.to_string()))
            }
        }
    }

    /// Executa o coletor contendo pânicos. Depois de um pânico, o estado
    /// interno dele não é confiável, então a thread termina.
    fn guard<T>(&mut self, call: impl FnOnce(&mut dyn Collector) -> T) -> Result<T, Finished> {
        let _busy = liveness::busy(self.info.id);
        let collector = self.collector.as_mut();
        catch_unwind(AssertUnwindSafe(|| call(collector))).map_err(|_| {
            tracing::error!(coletor = self.info.id, "falha interna no coletor");
            let _ = self.health(Health::Stopped("falha interna no coletor".into()));
            Finished
        })
    }

    /// Aguarda a próxima coleta, atendendo aos comandos que chegarem.
    fn wait(&mut self, mut delay: Duration) -> Result<(), Finished> {
        let start = Instant::now();
        let mut paused = false;
        loop {
            let command = if paused {
                self.inbox.recv().map_err(|_| Finished)?
            } else {
                match self
                    .inbox
                    .recv_timeout(delay.saturating_sub(start.elapsed()))
                {
                    Ok(command) => command,
                    Err(RecvTimeoutError::Timeout) => return Ok(()),
                    Err(RecvTimeoutError::Disconnected) => return Err(Finished),
                }
            };
            match command {
                Command::Stop => return Err(Finished),
                Command::SetPaused(value) => paused = value,
                Command::SetInterval(interval) => {
                    self.interval = interval.max(self.info.min_interval);
                    delay = self.interval;
                }
            }
        }
    }

    fn health(&self, health: Health) -> Result<(), Finished> {
        self.send(Event::Health(self.info.id, health))
    }

    fn send(&self, event: Event) -> Result<(), Finished> {
        self.events.send(event).map_err(|_| Finished)?;
        (self.notify)();
        Ok(())
    }
}

/// Dobra a espera a cada falha seguida, até o limite.
fn backoff(interval: Duration, failures: u32) -> Duration {
    if failures == 0 {
        return interval;
    }
    let factor = 2u32.saturating_pow(failures.min(8));
    interval
        .saturating_mul(factor)
        .min(MAX_BACKOFF.max(interval))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_grows_and_is_capped() {
        let second = Duration::from_secs(1);
        assert_eq!(backoff(second, 0), second);
        assert_eq!(backoff(second, 1), second * 2);
        assert_eq!(backoff(second, 100), MAX_BACKOFF);
        assert_eq!(backoff(second * 60, 3), second * 60);
    }
}
