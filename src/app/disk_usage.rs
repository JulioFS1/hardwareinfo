//! Análise de espaço em disco: alvo, andamento e posição no mapa.

use std::path::PathBuf;

use chrono::{DateTime, Local};

use super::file_list::FileList;
use crate::{
    core::{
        disk_usage::{NodeId, Tree},
        error::CollectorError,
    },
    monitoring::{
        disk_scan::{DiskScan, Progress, ScanResult},
        scheduler::Notify,
        task::Task,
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
    /// Mostra a lista por data no lugar do mapa.
    pub show_list: bool,
    pub files: FileList,
    pub error: Option<String>,
    /// Quando a análise exibida terminou.
    pub updated_at: Option<DateTime<Local>>,
    /// Pasta medida na última atualização; `None` se foi o alvo inteiro.
    pub updated_folder: Option<String>,
    scan: Option<DiskScan>,
    /// Pasta que a análise em andamento está atualizando.
    refreshing: Option<NodeId>,
    picker: Option<Task<Option<PathBuf>>>,
    notify: Notify,
}

impl DiskUsage {
    pub fn new(notify: Notify) -> Self {
        Self {
            target: None,
            result: None,
            current: Tree::ROOT,
            show_list: false,
            files: FileList::default(),
            error: None,
            updated_at: None,
            updated_folder: None,
            scan: None,
            refreshing: None,
            picker: None,
            notify,
        }
    }

    pub fn start(&mut self, target: Target) {
        self.error = None;
        self.refreshing = None;
        self.result = None;
        self.current = Tree::ROOT;
        self.scan = Some(DiskScan::start(target.paths(), self.notify.clone()));
        self.target = Some(target);
    }

    /// Mede de novo só a pasta aberta. O mapa atual continua na tela até o fim.
    pub fn refresh(&mut self) {
        if self.scan.is_none() {
            self.error = None;
            self.refresh_folder(self.current);
        }
    }

    fn refresh_folder(&mut self, folder: NodeId) {
        let (Some(target), Some(result)) = (&self.target, &self.result) else {
            return;
        };
        // A raiz pode reunir vários discos, então ela refaz o alvo inteiro.
        let paths = if folder == Tree::ROOT {
            target.paths()
        } else {
            vec![result.tree.path(folder)]
        };
        self.refreshing = Some(folder);
        self.scan = Some(DiskScan::start(paths, self.notify.clone()));
    }

    pub fn cancel(&mut self) {
        self.scan = None;
        self.refreshing = None;
        // Ao cancelar uma atualização, o mapa anterior ainda vale.
        if self.result.is_none() {
            self.target = None;
        }
    }

    /// Andamento, enquanto houver uma análise.
    pub fn progress(&self) -> Option<Progress> {
        self.scan.as_ref().map(DiskScan::progress)
    }

    /// Abre a janela do sistema em outra thread, para a interface continuar
    /// respondendo. Escolher uma pasta já inicia a análise.
    pub fn choose_folder(&mut self) {
        let task = Task::start(
            "escolha-de-pasta",
            self.notify.clone(),
            platform::pick_folder,
        );
        self.picker = Some(task);
    }

    pub fn is_choosing(&self) -> bool {
        self.picker.is_some()
    }

    pub fn poll(&mut self) {
        if let Some(chosen) = self.picker.as_ref().and_then(Task::poll) {
            self.picker = None;
            match chosen {
                Ok(Some(path)) => self.start(Target::Folder(path)),
                Ok(None) => {}
                Err(error) => self.error = Some(error.to_string()),
            }
        }
        if let Some(result) = self.scan.as_ref().and_then(DiskScan::poll) {
            self.scan = None;
            self.finish(result);
        }
    }

    fn finish(&mut self, result: Result<ScanResult, CollectorError>) {
        let refreshed = self.refreshing.take();
        let newer = match result {
            Ok(newer) => newer,
            Err(error) => {
                let is_denied = matches!(error, CollectorError::PermissionDenied(_));
                let tree = self.result.as_ref().map(|result| &result.tree);
                let folder = refreshed.and_then(|folder| tree?.get(folder)?.parent());
                match folder {
                    // A pasta pode ter sido apagada: atualiza a que a continha.
                    Some(folder) if !is_denied => self.refresh_folder(folder),
                    _ => self.error = Some(error.to_string()),
                }
                return;
            }
        };
        let previous = self.result.take();
        let names = previous.as_ref().map(|r| r.tree.names(self.current));
        self.updated_folder = None;
        let result = match (previous, refreshed) {
            (Some(previous), Some(folder)) if folder != Tree::ROOT => {
                self.updated_folder = previous.tree.get(folder).map(|n| n.name.to_string());
                previous.replace(folder, newer)
            }
            _ => newer,
        };
        self.current = names.map_or(Tree::ROOT, |names| result.tree.find(&names));
        self.result = Some(result);
        self.updated_at = Some(Local::now());
    }
}
