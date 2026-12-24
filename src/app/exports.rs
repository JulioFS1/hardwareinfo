//! Arquivos que o usuário grava ou abre: relatórios e assinaturas.

use std::path::{Path, PathBuf};

use chrono::Local;

use super::{
    past::Range,
    report::{Format, PRESETS, Part},
};
use crate::{
    core::hardware::Field,
    monitoring::{
        archive::{Archive, History, Query},
        scheduler::Notify,
        task::Task,
    },
    platform,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Options {
    pub parts: Vec<Part>,
    pub format: Format,
    pub sanitized: bool,
    /// Período do histórico incluído.
    pub range: Range,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            parts: PRESETS[0].1.to_vec(),
            format: Format::Html,
            sanitized: true,
            range: Range::Day,
        }
    }
}

/// O que fazer com o arquivo escolhido.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Purpose {
    Report(Options),
    SaveFingerprint,
    OpenFingerprint,
}

/// Passo que o [`super::state::AppState`] conclui, por ter os dados.
pub enum Ready {
    Report(Options, PathBuf, Option<History>),
    SaveFingerprint(PathBuf),
    OpenFingerprint(PathBuf),
}

enum Step {
    Choosing(Purpose, Task<Option<PathBuf>>),
    /// O histórico vem do disco, em outra thread.
    Reading(Options, PathBuf, Query),
}

pub struct Exports {
    pub options: Options,
    /// Resultado da última ação: texto e se deu certo.
    pub message: Option<(String, bool)>,
    step: Option<Step>,
    notify: Notify,
}

impl Exports {
    pub fn new(notify: Notify) -> Self {
        Self {
            options: Options::default(),
            message: None,
            step: None,
            notify,
        }
    }

    pub fn is_busy(&self) -> bool {
        self.step.is_some()
    }

    /// Abre a janela do sistema em outra thread.
    pub fn choose(&mut self, purpose: Purpose) {
        if self.is_busy() {
            return;
        }
        self.message = None;
        let at = Local::now().format("%Y-%m-%d-%H%M");
        let dialog: Box<dyn FnOnce() -> Field<Option<PathBuf>> + Send> = match &purpose {
            Purpose::Report(options) => {
                let extension = options.format.extension();
                Box::new(move || platform::save_file(&format!("relatorio-{at}"), extension))
            }
            Purpose::SaveFingerprint => {
                Box::new(move || platform::save_file(&format!("assinatura-{at}"), "json"))
            }
            Purpose::OpenFingerprint => Box::new(|| platform::open_file("json")),
        };
        let task = Task::start("escolha-de-arquivo", self.notify.clone(), dialog);
        self.step = Some(Step::Choosing(purpose, task));
    }

    pub fn poll(&mut self, archive: Option<&Archive>) -> Option<Ready> {
        match self.step.take()? {
            Step::Choosing(purpose, task) => match task.poll() {
                None => self.step = Some(Step::Choosing(purpose, task)),
                Some(Err(error)) => self.message = Some((error.to_string(), false)),
                Some(Ok(None)) => {}
                Some(Ok(Some(path))) => return self.chosen(purpose, path, archive),
            },
            Step::Reading(options, path, query) => match query.poll() {
                None => self.step = Some(Step::Reading(options, path, query)),
                Some(Err(error)) => self.message = Some((error, false)),
                Some(Ok(history)) => return Some(Ready::Report(options, path, Some(history))),
            },
        }
        None
    }

    fn chosen(
        &mut self,
        purpose: Purpose,
        path: PathBuf,
        archive: Option<&Archive>,
    ) -> Option<Ready> {
        /// Um dia tem um ponto por minuto.
        const POINTS: u32 = 1_440;
        match purpose {
            Purpose::SaveFingerprint => Some(Ready::SaveFingerprint(path)),
            Purpose::OpenFingerprint => Some(Ready::OpenFingerprint(path)),
            Purpose::Report(options) => {
                let wanted = options.parts.contains(&Part::History);
                let archive = archive.filter(|_| wanted);
                match archive.and_then(|a| options.range.query(a, POINTS)) {
                    Some(query) => {
                        self.step = Some(Step::Reading(options, path, query));
                        None
                    }
                    None => Some(Ready::Report(options, path, None)),
                }
            }
        }
    }

    pub fn finish(&mut self, path: &Path, result: Result<(), String>) {
        self.message = Some(match result {
            Ok(()) => (format!("Salvo em {}", path.display()), true),
            Err(error) => (format!("Não foi possível concluir: {error}"), false),
        });
    }
}
