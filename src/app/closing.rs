//! Fechamento de aplicativos a pedido do usuário.

use std::{
    collections::HashSet,
    thread,
    time::{Duration, Instant},
};

use crate::{
    core::{error::CollectorError, hardware::Field, telemetry::Process},
    monitoring::{scheduler::Notify, task::Task},
    platform,
};

/// Tempo para um aplicativo se fechar depois de receber o pedido.
const PATIENCE: Duration = Duration::from_secs(8);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    /// O mesmo que o botão X da janela: o aplicativo pode pedir para salvar.
    Ask,
    /// Encerra na hora, e o que não foi salvo se perde.
    Force,
}

/// O que se sabe do aplicativo escolhido.
pub enum Stage {
    /// Procurando os processos.
    Loading(Task<Vec<Process>>),
    Choosing,
    Closing(Task<Outcome>),
}

/// Resultado de um pedido de fechamento.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    /// Processos que continuam abertos.
    pub remaining: usize,
    /// Nenhum deles tinha janela para receber o pedido.
    pub no_window: bool,
    pub error: Option<String>,
}

/// Aplicativo que o usuário pediu para fechar.
pub struct Target {
    pub name: String,
    pub processes: Vec<Process>,
    /// Números dos processos marcados.
    pub chosen: HashSet<u32>,
    pub stage: Stage,
    /// Resultado da última tentativa, ou por que a lista não foi lida.
    pub message: Option<String>,
    /// O usuário já pediu para forçar e falta confirmar.
    pub confirming_force: bool,
}

pub struct Closing {
    pub target: Option<Target>,
    notify: Notify,
}

/// Por que um processo não pode ser fechado por aqui.
pub fn protection(process: &Process) -> Option<&'static str> {
    if process.id == std::process::id() {
        Some("é este aplicativo")
    } else if process.is_system {
        Some("faz parte do Windows")
    } else {
        None
    }
}

impl Closing {
    pub fn new(notify: Notify) -> Self {
        Self {
            target: None,
            notify,
        }
    }

    /// Abre a escolha dos processos de um aplicativo. Nada é fechado ainda.
    pub fn open(&mut self, name: String) {
        self.target = Some(Target {
            stage: self.load(&name),
            name,
            processes: Vec::new(),
            chosen: HashSet::new(),
            message: None,
            confirming_force: false,
        });
    }

    fn load(&self, name: &str) -> Stage {
        let name = name.to_owned();
        Stage::Loading(Task::start("processos", self.notify.clone(), move || {
            let mut processes = platform::running_processes()?;
            processes.retain(|process| process.app_name() == name);
            processes.sort_by_key(|process| std::cmp::Reverse(process.memory));
            Ok(processes)
        }))
    }

    /// Fecha os processos marcados.
    pub fn close(&mut self, method: Method) {
        let notify = self.notify.clone();
        let Some(target) = &mut self.target else {
            return;
        };
        let chosen = target.processes.iter();
        let chosen: Vec<Process> = chosen
            .filter(|p| target.chosen.contains(&p.id) && protection(p).is_none())
            .cloned()
            .collect();
        target.message = None;
        target.confirming_force = false;
        target.stage = Stage::Closing(Task::start("fechamento", notify, move || {
            close(&chosen, method)
        }));
    }

    pub fn poll(&mut self) {
        let Some(target) = &mut self.target else {
            return;
        };
        match &target.stage {
            Stage::Choosing => {}
            Stage::Loading(task) => {
                let Some(result) = task.poll() else {
                    return;
                };
                target.stage = Stage::Choosing;
                match result {
                    Ok(processes) => target.fill(processes),
                    Err(error) => target.message = Some(error.to_string()),
                }
            }
            Stage::Closing(task) => {
                let Some(result) = task.poll() else {
                    return;
                };
                target.message = Some(match result {
                    Ok(outcome) => outcome.describe(),
                    Err(error) => error.to_string(),
                });
                let name = target.name.clone();
                let stage = self.load(&name);
                if let Some(target) = &mut self.target {
                    target.stage = stage;
                }
            }
        }
    }
}

impl Target {
    fn fill(&mut self, processes: Vec<Process>) {
        let first = self.processes.is_empty();
        let closable = processes.iter().filter(|p| protection(p).is_none());
        // Depois de uma tentativa, vale o que o usuário já tinha escolhido.
        let chosen = closable.filter(|p| first || self.chosen.contains(&p.id));
        self.chosen = chosen.map(|p| p.id).collect();
        self.processes = processes;
        if self.processes.is_empty() && self.message.is_none() {
            self.message = Some("O aplicativo já não está aberto.".into());
        }
    }
}

impl Outcome {
    fn describe(&self) -> String {
        let mut text = match self.remaining {
            0 => return "Fechado.".into(),
            _ if self.no_window => {
                "Nenhum dos processos tem janela para receber o pedido. Só é possível forçar."
                    .to_owned()
            }
            1 => "1 processo continua aberto.".to_owned(),
            count => format!("{count} processos continuam abertos."),
        };
        match &self.error {
            Some(error) => text += &format!(" Motivo: {error}."),
            None if !self.no_window => text += " O aplicativo pode estar pedindo para salvar.",
            None => {}
        }
        text
    }
}

fn close(processes: &[Process], method: Method) -> Field<Outcome> {
    let (mut no_window, mut error) = (false, None);
    match method {
        Method::Ask => match platform::close_windows(processes) {
            Ok(windows) => no_window = windows == 0,
            Err(failure) => error = Some(explain(&failure)),
        },
        Method::Force => {
            for process in processes {
                if let Err(failure) = platform::terminate(process) {
                    error = Some(explain(&failure));
                }
            }
        }
    }
    tracing::info!(processos = processes.len(), ?method, "fechamento pedido");
    let deadline = Instant::now() + PATIENCE;
    let running = || processes.iter().filter(|p| platform::is_running(p)).count();
    let mut remaining = running();
    while remaining > 0 && !no_window && error.is_none() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(100));
        remaining = running();
    }
    Ok(Outcome {
        remaining,
        no_window,
        error,
    })
}

fn explain(error: &CollectorError) -> String {
    match error {
        CollectorError::PermissionDenied(_) => {
            "ele foi aberto como administrador ou tem proteção própria".into()
        }
        CollectorError::Unsupported(detail) => detail.clone(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn process(id: u32, is_system: bool) -> Process {
        Process {
            id,
            created: 1,
            executable: "app.exe".into(),
            description: None,
            is_system,
            cpu_time: 0,
            memory: 0,
        }
    }

    #[test]
    fn windows_and_this_program_are_never_preselected() {
        let mut target = Target {
            name: "app.exe".into(),
            processes: Vec::new(),
            chosen: HashSet::new(),
            stage: Stage::Choosing,
            message: None,
            confirming_force: false,
        };
        let me = std::process::id();
        let other = me.wrapping_add(1);
        target.fill(vec![
            process(me, false),
            process(other, false),
            process(other.wrapping_add(1), true),
        ]);
        assert_eq!(target.chosen, HashSet::from([other]));
        // O que o usuário desmarcou continua desmarcado.
        target.chosen.clear();
        target.fill(vec![process(other, false)]);
        assert!(target.chosen.is_empty());
    }

    #[test]
    fn the_result_says_what_is_left() {
        let outcome = |remaining, no_window, error: Option<&str>| {
            let error = error.map(str::to_owned);
            let outcome = Outcome {
                remaining,
                no_window,
                error,
            };
            outcome.describe()
        };
        assert_eq!(outcome(0, false, None), "Fechado.");
        assert!(outcome(2, false, None).contains("pedindo para salvar"));
        assert!(outcome(2, true, None).contains("forçar"));
        assert!(outcome(1, false, Some("sem permissão")).ends_with("Motivo: sem permissão."));
    }
}
