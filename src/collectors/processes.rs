//! Uso de CPU, memória e GPU de cada aplicativo aberto.

use std::{
    collections::{BTreeMap, HashMap},
    time::{Duration, Instant},
};

use super::{Collector, CollectorInfo, SampleResult, WARM_UP, batch::Batch, not_started};
use crate::{
    core::{
        error::CollectorError,
        hardware::Field,
        metrics::{DeviceId, Origin, Source, Unit, metric},
        telemetry::{ProcessReadings, instance_luid, instance_pid},
    },
    platform::ProcessSensors,
};

/// Prefixo dos componentes deste coletor.
pub const PREFIX: &str = "process/";

/// Tempo de CPU de cada processo na leitura anterior, por número e criação.
type CpuTimes = HashMap<(u32, i64), u64>;

#[derive(Default)]
pub struct ProcessCollector {
    sensors: Option<ProcessSensors>,
    previous: Option<(Instant, CpuTimes)>,
}

impl Collector for ProcessCollector {
    fn info(&self) -> CollectorInfo {
        CollectorInfo::every("processes", "Uso por aplicativo", Duration::from_secs(2))
    }

    fn detect(&mut self) -> Result<(), CollectorError> {
        let mut sensors = ProcessSensors::open();
        let readings = sensors.read()?;
        self.previous = Some((Instant::now(), cpu_times(&readings)));
        self.sensors = Some(sensors);
        std::thread::sleep(WARM_UP);
        Ok(())
    }

    fn sample(&mut self) -> SampleResult {
        let readings = self.sensors.as_mut().ok_or_else(not_started)?.read()?;
        let now = Instant::now();
        let times = cpu_times(&readings);
        let previous = self.previous.replace((now, times));
        let (before, times) = previous.ok_or_else(not_started)?;
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
        let capacity = (now - before).as_secs_f64() * 1e7 * threads as f64;
        Ok(samples(&group(&readings, &times, capacity), &readings))
    }
}

fn cpu_times(readings: &ProcessReadings) -> CpuTimes {
    let processes = readings.processes.iter();
    processes.map(|p| ((p.id, p.created), p.cpu_time)).collect()
}

/// Processos do mesmo aplicativo, como as abas de um navegador.
#[derive(Debug, Default)]
struct App {
    name: String,
    processes: u32,
    is_system: bool,
    cpu: f64,
    memory: u64,
    /// Só existe para quem usa a placa de vídeo.
    gpu: Option<f64>,
    vram: Option<f64>,
}

/// Soma os processos por executável e nome do aplicativo. O nome separa
/// programas diferentes com executáveis de mesmo nome.
fn group(
    readings: &ProcessReadings,
    previous: &CpuTimes,
    capacity: f64,
) -> BTreeMap<(String, String), App> {
    let mut apps: BTreeMap<_, App> = BTreeMap::new();
    let mut owners = HashMap::new();
    for process in &readings.processes {
        let name = process.description.as_ref().unwrap_or(&process.executable);
        let key = (process.executable.to_lowercase(), name.clone());
        let app = apps.entry(key.clone()).or_default();
        app.name.clone_from(name);
        app.processes += 1;
        app.is_system = process.is_system;
        app.memory += process.memory;
        // Um processo que acabou de abrir ainda não tem com o que comparar.
        if let Some(before) = previous.get(&(process.id, process.created)) {
            let used = process.cpu_time.saturating_sub(*before);
            app.cpu += used as f64 / capacity * 100.0;
        }
        owners.insert(process.id, key);
    }
    let engine = |name: &str| {
        let (_, engine) = name.split_once("_eng_")?;
        Some(engine.split_once('_')?.0.to_owned())
    };
    for (key, usage) in busiest(&readings.gpu_engines, &owners, engine) {
        if let Some(app) = apps.get_mut(key) {
            app.gpu = Some(usage.min(100.0));
        }
    }
    let whole = |_: &str| Some(String::new());
    for (key, bytes) in busiest(&readings.gpu_memory, &owners, whole) {
        if let Some(app) = apps.get_mut(key) {
            app.vram = Some(bytes);
        }
    }
    apps
}

/// Soma os processos do aplicativo em cada parte da placa e fica com a maior.
/// É o critério do Gerenciador de Tarefas para os motores e evita contar duas
/// vezes a mesma placa, que o Windows às vezes lista repetida.
fn busiest<'a, K: Ord>(
    instances: &Field<Vec<(String, f64)>>,
    owners: &'a HashMap<u32, K>,
    part: impl Fn(&str) -> Option<String>,
) -> BTreeMap<&'a K, f64> {
    let mut totals: BTreeMap<(&K, u64, String), f64> = BTreeMap::new();
    for (name, value) in instances.iter().flatten() {
        let owner = instance_pid(name).and_then(|id| owners.get(&id));
        let Some(((owner, luid), part)) = owner.zip(instance_luid(name)).zip(part(name)) else {
            continue;
        };
        *totals.entry((owner, luid, part)).or_default() += value;
    }
    let mut largest = BTreeMap::new();
    for ((owner, ..), total) in totals {
        let value = largest.entry(owner).or_insert(total);
        *value = total.max(*value);
    }
    largest
}

fn samples(
    apps: &BTreeMap<(String, String), App>,
    readings: &ProcessReadings,
) -> Vec<crate::core::metrics::MetricSample> {
    let mut out = Batch::new(DeviceId::SYSTEM, Source::OperatingSystem);
    for (index, app) in apps.values().enumerate() {
        out.device(DeviceId::numbered(PREFIX, index))
            .from(Source::OperatingSystem, Origin::Detected)
            .text(metric::PROCESS_NAME, Ok(&app.name))
            .number(metric::PROCESS_COUNT, Unit::Count, Ok(app.processes))
            .yes_no(metric::PROCESS_SYSTEM, Ok(app.is_system))
            .from(Source::OperatingSystem, Origin::Measured)
            .bytes(metric::PROCESS_MEMORY, Ok(app.memory))
            .from(Source::OperatingSystem, Origin::Calculated)
            .number(metric::PROCESS_CPU, Unit::Percent, Ok(app.cpu))
            .from(Source::PerformanceCounters, Origin::Measured);
        // Sem leitura de GPU, o motivo vai em cada aplicativo. Com ela, a falta
        // de valor significa que o aplicativo não usa a placa.
        let gpu = readings.gpu_engines.as_ref().map_err(Clone::clone);
        if let Some(usage) = gpu.map(|_| app.gpu).transpose() {
            out.number(metric::PROCESS_GPU, Unit::Percent, usage);
        }
        let vram = readings.gpu_memory.as_ref().map_err(Clone::clone);
        if let Some(bytes) = vram.map(|_| app.vram).transpose() {
            out.number(metric::PROCESS_VRAM, Unit::Bytes, bytes);
        }
    }
    out.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::telemetry::Process;

    fn process(id: u32, name: &str, cpu_time: u64, memory: u64) -> Process {
        Process {
            id,
            created: 1,
            executable: format!("{name}.exe"),
            description: Some(name.to_uppercase()),
            is_system: false,
            cpu_time,
            memory,
        }
    }

    #[test]
    fn processes_of_the_same_app_add_up() {
        let engine = |id, engine| {
            format!("pid_{id}_luid_0x00000000_0x0000C2F1_phys_0_eng_{engine}_engtype_3D")
        };
        let memory = |id, luid| format!("pid_{id}_luid_0x00000000_0x{luid:08X}_phys_0");
        let readings = ProcessReadings {
            processes: vec![
                process(1, "navegador", 300, 10),
                process(2, "navegador", 100, 20),
                process(3, "jogo", 50, 5),
                // Reutiliza um número: não há leitura anterior dele.
                process(4, "novo", 900, 1),
            ],
            gpu_engines: Ok(vec![
                (engine(1, 0), 10.0),
                (engine(2, 0), 15.0),
                (engine(2, 3), 20.0),
            ]),
            // A mesma placa listada duas vezes.
            gpu_memory: Ok(vec![
                (memory(1, 0xA), 64.0),
                (memory(1, 0xB), 64.0),
                (memory(2, 0xA), 8.0),
            ]),
        };
        let previous = HashMap::from([((1, 1), 200), ((2, 1), 0), ((3, 1), 50), ((4, 0), 0)]);
        let apps = group(&readings, &previous, 1000.0);
        let app = |name: &str| {
            let key = (format!("{name}.exe"), name.to_uppercase());
            &apps[&key]
        };
        let browser = app("navegador");
        assert_eq!((browser.processes, browser.memory), (2, 30));
        assert_eq!(browser.cpu, 20.0);
        assert_eq!((browser.gpu, browser.vram), (Some(25.0), Some(72.0)));
        assert_eq!((app("jogo").cpu, app("jogo").gpu), (0.0, None));
        assert_eq!(app("novo").cpu, 0.0);
    }
}
