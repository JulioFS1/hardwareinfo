//! Análise de espaço em disco: alvo, andamento e posição no mapa.

use std::{
    path::PathBuf,
    sync::mpsc::{self, Receiver, TryRecvError},
    thread,
};

use crate::{
    core::{
        disk_usage::{NodeId, Tree},
        error::CollectorError,
        hardware::Field,
    },
    monitoring::{
        disk_scan::{DiskScan, Progress, ScanResult},
        scheduler::Notify,
    },
    platform,
};

/// O que analisar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// Todos os discos, reunidos em um só mapa.
    Computer(Vec<PathBuf>),
    Volume(PathBuf),
    Folder(PathBuf),
}

impl Target {
    fn paths(&self) -> Vec<PathBuf> {
        match self {
            Self::Computer(paths) => paths.clone(),
            Self::Volume(path) | Self::Folder(path) => vec![path.clone()],
        }
    }
}

pub struct DiskUsage {
    /// Alvo da análise em andamento ou da última concluída.
    pub target: Option<Target>,
    pub result: Option<ScanResult>,
    /// Pasta aberta no mapa.
    pub current: NodeId,
    pub error: Option<String>,
    scan: Option<DiskScan>,
    picker: Option<Receiver<Field<Option<PathBuf>>>>,
    notify: Notify,
}

impl DiskUsage {
    pub fn new(notify: Notify) -> Self {
        Self {
            target: None,
            result: None,
            current: Tree::ROOT,
            error: None,
            scan: None,
            picker: None,
            notify,
        }
    }

    pub fn start(&mut self, target: Target) {
        self.error = None;
        self.result = None;
        self.current = Tree::ROOT;
        self.scan = Some(DiskScan::start(target.paths(), self.notify.clone()));
        self.target = Some(target);
    }

    pub fn cancel(&mut self) {
        self.scan = None;
        self.target = None;
    }

    /// Andamento, enquanto houver uma análise.
    pub fn progress(&self) -> Option<Progress> {
        self.scan.as_ref().map(DiskScan::progress)
    }

    /// Abre a janela do sistema em outra thread, para a interface continuar
    /// respondendo. Escolher uma pasta já inicia a análise.
    pub fn choose_folder(&mut self) {
        let (sender, picker) = mpsc::channel();
        let notify = self.notify.clone();
        let spawned = thread::Builder::new()
            .name("escolha-de-pasta".into())
            .spawn(move || {
                let _ = sender.send(platform::pick_folder());
                notify();
            });
        match spawned {
            Ok(_) => self.picker = Some(picker),
            Err(error) => self.error = Some(error.to_string()),
        }
    }

    pub fn is_choosing(&self) -> bool {
        self.picker.is_some()
    }

    pub fn poll(&mut self) {
        if let Some(chosen) = self.picker.as_ref().and_then(received) {
            self.picker = None;
            match chosen {
                Ok(Some(path)) => self.start(Target::Folder(path)),
                Ok(None) => {}
                Err(error) => self.error = Some(error.to_string()),
            }
        }
        if let Some(result) = self.scan.as_ref().and_then(DiskScan::poll) {
            self.scan = None;
            match result {
                Ok(result) => self.result = Some(result),
                Err(error) => self.error = Some(error.to_string()),
            }
        }
    }
}

fn received<T>(channel: &Receiver<Field<T>>) -> Option<Field<T>> {
    match channel.try_recv() {
        Ok(value) => Some(value),
        Err(TryRecvError::Empty) => None,
        Err(TryRecvError::Disconnected) => Some(Err(CollectorError::Query(
            "a janela foi encerrada por uma falha interna".into(),
        ))),
    }
}
