//! Testes de desempenho: andamento, resultados guardados e textos.

use std::{
    fs,
    path::{Path, PathBuf},
};

use super::{data_dir, format, state::AppState};
use crate::{
    core::{
        benchmark::{Measure, Run, Suite, Test},
        metrics::{DeviceId, MetricSample, metric},
    },
    monitoring::{
        benchmark::{Benchmark, Plan},
        scheduler::Notify,
    },
};

/// Execuções guardadas de cada grupo e componente.
const KEEP: usize = 20;
/// Espaço livre exigido, com folga sobre o arquivo de 1 GiB.
const FREE: f64 = 3.0 * 1024.0 * 1024.0 * 1024.0;

pub struct Benchmarks {
    /// Da mais antiga à mais nova.
    pub runs: Vec<Run>,
    pub running: Option<Benchmark>,
    pub error: Option<String>,
    /// Disco escolhido.
    pub drive: Option<DeviceId>,
    file: Option<PathBuf>,
    notify: Notify,
}

/// Volume em que o teste de disco pode gravar.
pub struct Volume {
    pub drive: DeviceId,
    pub model: String,
    pub folder: PathBuf,
    pub enough_space: bool,
}

impl Benchmarks {
    pub fn new(notify: Notify) -> Self {
        Self {
            runs: Vec::new(),
            running: None,
            error: None,
            drive: None,
            file: None,
            notify,
        }
    }

    pub fn open(&mut self, file: Option<PathBuf>) {
        self.runs = file.as_deref().and_then(read).unwrap_or_default();
        self.file = file;
    }

    pub fn start(&mut self, plan: Plan) {
        if self.running.is_none() {
            self.error = None;
            self.running = Some(Benchmark::start(plan, self.notify.clone()));
        }
    }

    pub fn cancel(&mut self) {
        self.running = None;
    }

    pub fn poll(&mut self) {
        let Some(result) = self.running.as_ref().and_then(Benchmark::poll) else {
            return;
        };
        self.running = None;
        match result {
            Ok(run) => self.add(run),
            Err(error) => self.error = Some(error.to_string()),
        }
    }

    fn add(&mut self, run: Run) {
        let same = |other: &Run| other.suite == run.suite && other.target == run.target;
        let mut extra = (self.runs.iter().filter(|r| same(r)).count() + 1).saturating_sub(KEEP);
        self.runs.retain(|other| {
            let drop = extra > 0 && same(other);
            extra -= usize::from(drop);
            !drop
        });
        self.runs.push(run);
        self.save();
    }

    pub fn clear(&mut self) {
        self.runs.clear();
        self.save();
    }

    fn save(&mut self) {
        let Some(file) = &self.file else {
            return;
        };
        let text = serde_json::to_string_pretty(&self.runs).map_err(|e| e.to_string());
        if let Err(error) = text.and_then(|t| fs::write(file, t).map_err(|e| e.to_string())) {
            tracing::warn!(error, "resultados não gravados");
            self.error = Some(format!("Os resultados não foram gravados: {error}"));
        }
    }

    /// Última execução e a anterior que serve de comparação.
    pub fn latest(&self, suite: Suite, target: Option<&str>) -> Option<(&Run, Option<&Run>)> {
        let matches = |run: &&Run| run.suite == suite && run.target.as_deref() == target;
        let mut runs = self.runs.iter().rev().filter(matches);
        let last = runs.next()?;
        Some((last, runs.find(|run| last.is_comparable(run))))
    }
}

fn read(file: &Path) -> Option<Vec<Run>> {
    let text = fs::read_to_string(file).ok()?;
    let runs = serde_json::from_str(&text);
    runs.inspect_err(|error| tracing::warn!(%error, "resultados ilegíveis"))
        .ok()
}

pub fn cpu_name(state: &AppState) -> Option<String> {
    state.text(&DeviceId::CPU, metric::CPU_BRAND)
}

/// Um volume por disco: o primeiro em que o aplicativo consegue gravar sem ser
/// administrador.
pub fn volumes(state: &AppState) -> Vec<Volume> {
    let home = data_dir();
    let volume = |drive: DeviceId| {
        let model = state.text(&drive, metric::DRIVE_MODEL)?;
        let volumes = state.store.devices(&drive.child("").0);
        let (folder, volume) = volumes.into_iter().find_map(|volume| {
            let letter = state.text(&volume, metric::VOLUME_NAME)?;
            let letter = letter.get(..2).filter(|l| l.ends_with(':'))?;
            let root = PathBuf::from(format!("{letter}\\"));
            // A raiz do disco do Windows só aceita arquivos de administradores.
            let home = home.as_ref().filter(|home| home.starts_with(&root));
            Some((home.cloned().unwrap_or(root), volume))
        })?;
        let free = state.store.latest(&volume, metric::VOLUME_FREE);
        let free = free.and_then(MetricSample::number);
        Some(Volume {
            drive,
            model,
            folder,
            enough_space: free.is_some_and(|free| free >= FREE),
        })
    };
    let drives = state.store.devices("storage");
    drives.into_iter().filter_map(volume).collect()
}

pub fn label(test: Test) -> &'static str {
    match test {
        Test::Sha256Single => "SHA-256, um núcleo",
        Test::Sha256All => "SHA-256, todas as threads",
        Test::MatrixSingle => "Matrizes, um núcleo",
        Test::MatrixAll => "Matrizes, todas as threads",
        Test::SortSingle => "Ordenação, um núcleo",
        Test::SortAll => "Ordenação, todas as threads",
        Test::MemoryRead => "Leitura",
        Test::MemoryWrite => "Gravação",
        Test::MemoryCopy => "Cópia",
        Test::MemoryLatency => "Latência",
        Test::DiskWrite => "Gravação sequencial",
        Test::DiskRead => "Leitura sequencial",
        Test::DiskRandomRead => "Leitura aleatória de 4 KiB",
    }
}

pub fn value(test: Test, value: f64) -> String {
    let scaled = |value: f64, unit: &str| format!("{} {unit}", format::decimal(value, 1));
    match test.measure() {
        Measure::BytesPerSecond => scaled(value / 1e9, "GB/s"),
        Measure::FlopsPerSecond => scaled(value / 1e9, "GFLOPS"),
        Measure::ItemsPerSecond => scaled(value / 1e6, "milhões/s"),
        Measure::ReadsPerSecond => format!("{} por segundo", format::count(value.round() as u64)),
        Measure::Nanoseconds => scaled(value, "ns"),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use chrono::Utc;

    use super::*;
    use crate::core::benchmark::{METHOD, Score};

    #[test]
    fn old_results_of_the_same_component_give_way() {
        let run = |target: &str, value| Run {
            at: Utc::now(),
            method: METHOD,
            suite: Suite::Disk,
            target: Some(target.into()),
            threads: 4,
            scores: vec![Score {
                test: Test::DiskRead,
                value,
            }],
        };
        let mut benchmarks = Benchmarks::new(Arc::new(|| {}));
        benchmarks.add(run("B", 1.0));
        for value in 0..25 {
            benchmarks.add(run("A", f64::from(value)));
        }
        assert_eq!(benchmarks.runs.len(), KEEP + 1);
        let (last, before) = benchmarks.latest(Suite::Disk, Some("A")).unwrap();
        assert_eq!(last.value(Test::DiskRead), Some(24.0));
        assert_eq!(before.unwrap().value(Test::DiskRead), Some(23.0));
        assert!(
            benchmarks
                .latest(Suite::Disk, Some("B"))
                .unwrap()
                .1
                .is_none()
        );
    }
}
