//! Análise do espaço ocupado, pedida pelo usuário e feita em segundo plano.

use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, Condvar, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
        mpsc::{self, Receiver, TryRecvError},
    },
    thread,
    time::{Duration, Instant},
};

use super::scheduler::Notify;
use crate::{
    core::{
        disk_usage::{EntryKind, Links, NodeId, NodeKind, SMALL_FILE, Tree},
        error::CollectorError,
        program_history::{History, Programs, is_program},
    },
    platform,
};

/// Listar pastas é limitado pelo disco; mais threads não ajudam e deixariam o
/// computador lento.
const WORKERS: usize = 4;

/// Andamento da análise.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Progress {
    pub files: u64,
    pub bytes: u64,
}

#[derive(Debug)]
pub struct ScanResult {
    pub tree: Tree,
    pub programs: Programs,
    /// Registros de que `programs` foi feito, para ligá-los a outra árvore.
    pub history: History,
    pub elapsed: Duration,
}

impl ScanResult {
    /// Troca uma pasta pela análise mais nova dela.
    pub fn replace(self, folder: NodeId, newer: Self) -> Self {
        let tree = self.tree.replace(folder, newer.tree);
        Self {
            programs: Programs::new(&tree, newer.history.clone()),
            history: newer.history,
            tree,
            elapsed: newer.elapsed,
        }
    }
}

/// Análise em andamento. Descartá-la interrompe as threads.
pub struct DiskScan {
    shared: Arc<Shared>,
    result: Receiver<Result<ScanResult, CollectorError>>,
}

struct Job {
    node: NodeId,
    path: PathBuf,
    /// Posição do alvo, que separa os identificadores de arquivo por volume.
    volume: usize,
}

#[derive(Default)]
struct Work {
    tree: Tree,
    links: Links,
    queue: Vec<Job>,
    /// Pastas retiradas da fila e ainda em leitura.
    busy: usize,
}

#[derive(Default)]
struct Shared {
    work: Mutex<Work>,
    changed: Condvar,
    cancelled: AtomicBool,
    files: AtomicU64,
    bytes: AtomicU64,
}

impl DiskScan {
    /// Analisa um ou mais discos ou pastas.
    pub fn start(targets: Vec<PathBuf>, notify: Notify) -> Self {
        let shared = Arc::new(Shared::default());
        let (sender, result) = mpsc::channel();
        let scan = shared.clone();
        let spawned = thread::Builder::new()
            .name("analise-de-espaco".into())
            .spawn(move || {
                let result = scan.run(&targets);
                let _ = sender.send(result);
                notify();
            });
        // Sem a thread, o canal fecha e `poll` devolve a falha.
        if let Err(error) = spawned {
            tracing::error!(%error, "não foi possível iniciar a análise de espaço");
        }
        Self { shared, result }
    }

    pub fn progress(&self) -> Progress {
        Progress {
            files: self.shared.files.load(Relaxed),
            bytes: self.shared.bytes.load(Relaxed),
        }
    }

    /// O resultado, quando a análise termina.
    pub fn poll(&self) -> Option<Result<ScanResult, CollectorError>> {
        match self.result.try_recv() {
            Ok(result) => Some(result),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err(CollectorError::Query(
                "a análise foi interrompida por uma falha interna".into(),
            ))),
        }
    }
}

impl Drop for DiskScan {
    fn drop(&mut self) {
        self.shared.cancelled.store(true, Relaxed);
        self.shared.changed.notify_all();
    }
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Work> {
        self.work.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn run(&self, targets: &[PathBuf]) -> Result<ScanResult, CollectorError> {
        let started = Instant::now();
        // Uma pasta inacessível no meio do caminho é só anotada; o alvo não.
        if let [target] = targets {
            platform::list_dir(target)?;
        }
        {
            let mut work = self.lock();
            let parent = (targets.len() > 1).then(|| {
                work.tree
                    .add(None, "Todos os discos", NodeKind::Computer, 0, 0)
            });
            for (volume, path) in targets.iter().enumerate() {
                let name = path.to_string_lossy();
                let node = work.tree.add(parent, &name, NodeKind::Folder, 0, 0);
                let path = path.clone();
                work.queue.push(Job { node, path, volume });
            }
        }
        thread::scope(|scope| {
            for _ in 0..WORKERS {
                scope.spawn(|| {
                    while let Some(job) = self.next() {
                        // Vale também se `scan_folder` entrar em pânico: sem
                        // isto, as outras threads esperariam para sempre.
                        let _done = Done(self);
                        self.scan_folder(&job);
                    }
                });
            }
        });
        let mut tree = std::mem::take(&mut self.lock().tree);
        tree.finish();
        let history = platform::program_history();
        let programs = Programs::new(&tree, history.clone());
        let elapsed = started.elapsed();
        tracing::info!(?elapsed, "análise de espaço encerrada");
        Ok(ScanResult {
            tree,
            programs,
            history,
            elapsed,
        })
    }

    /// Próxima pasta, ou `None` quando não há mais nada a fazer.
    fn next(&self) -> Option<Job> {
        let mut work = self.lock();
        loop {
            if self.cancelled.load(Relaxed) {
                return None;
            }
            if let Some(job) = work.queue.pop() {
                work.busy += 1;
                return Some(job);
            }
            if work.busy == 0 {
                return None;
            }
            let waited = self.changed.wait(work);
            work = waited.unwrap_or_else(PoisonError::into_inner);
        }
    }

    fn scan_folder(&self, job: &Job) {
        let entries = match platform::list_dir(&job.path) {
            Ok(entries) => entries,
            Err(error) => {
                // Pastas temporárias somem durante a análise; só a falta de
                // permissão esconde dados que existem.
                if matches!(error, CollectorError::PermissionDenied(_)) {
                    self.lock().tree.set_denied(job.node);
                }
                return;
            }
        };
        let (mut small_bytes, mut small_files) = (0, 0);
        let (mut bytes, mut files) = (0, 0);
        let mut work = self.lock();
        let work = &mut *work;
        for entry in entries {
            match entry.kind {
                EntryKind::Skipped => {}
                EntryKind::Folder => {
                    let name = entry.name.to_string_lossy();
                    let node = work.tree.add(Some(job.node), &name, NodeKind::Folder, 0, 0);
                    work.tree.set_dates(node, entry.created, entry.modified);
                    work.queue.push(Job {
                        node,
                        path: Path::join(&job.path, &entry.name),
                        volume: job.volume,
                    });
                }
                EntryKind::File => {
                    if !work.links.is_new(job.volume, entry.id) {
                        continue;
                    }
                    files += 1;
                    bytes += entry.allocated;
                    let name = entry.name.to_string_lossy();
                    let is_shown_program = entry.allocated > 0 && is_program(&name);
                    if entry.allocated < SMALL_FILE && !is_shown_program {
                        small_bytes += entry.allocated;
                        small_files += 1;
                    } else {
                        let (kind, size) = (NodeKind::File, entry.allocated);
                        let node = work.tree.add(Some(job.node), &name, kind, size, 1);
                        work.tree.set_dates(node, entry.created, entry.modified);
                    }
                }
            }
        }
        if small_files > 0 {
            let (kind, parent) = (NodeKind::SmallFiles, Some(job.node));
            work.tree.add(parent, "", kind, small_bytes, small_files);
        }
        self.files.fetch_add(files, Relaxed);
        self.bytes.fetch_add(bytes, Relaxed);
    }
}

/// Marca o fim de uma pasta e acorda quem espera por trabalho.
struct Done<'a>(&'a Shared);

impl Drop for Done<'_> {
    fn drop(&mut self) {
        self.0.lock().busy -= 1;
        self.0.changed.notify_all();
    }
}
