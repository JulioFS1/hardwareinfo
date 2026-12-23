//! Consumo do próprio aplicativo.

use std::time::Duration;

use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};

use super::{Collector, CollectorInfo, SampleResult, not_started, os_error};
use crate::core::{
    error::CollectorError,
    metrics::{DeviceId, MetricSample, Origin, Source, Unit, metric},
};

#[derive(Default)]
pub struct AppUsageCollector {
    state: Option<(System, Pid)>,
}

fn refresh(system: &mut System, pid: Pid) {
    system.refresh_processes_specifics(
        ProcessesToUpdate::Some(&[pid]),
        true,
        ProcessRefreshKind::nothing().with_cpu().with_memory(),
    );
}

impl Collector for AppUsageCollector {
    fn info(&self) -> CollectorInfo {
        CollectorInfo {
            id: "app",
            name: "Consumo do aplicativo",
            min_interval: Duration::from_secs(1),
            default_interval: Some(Duration::from_secs(2)),
        }
    }

    fn detect(&mut self) -> Result<(), CollectorError> {
        let pid = sysinfo::get_current_pid().map_err(os_error)?;
        let mut system = System::new().map_err(os_error)?;
        refresh(&mut system, pid);
        self.state = Some((system, pid));
        std::thread::sleep(sysinfo::MINIMUM_CPU_UPDATE_INTERVAL);
        Ok(())
    }

    fn sample(&mut self) -> SampleResult {
        let (system, pid) = self.state.as_mut().ok_or_else(not_started)?;
        refresh(system, *pid);
        let process = system
            .process(*pid)
            .ok_or_else(|| CollectorError::Temporary("processo não encontrado".into()))?;
        // A sysinfo mede em relação a um núcleo; aqui, em relação à máquina toda.
        let threads = std::thread::available_parallelism()
            .map_err(os_error)?
            .get();
        let cpu = f64::from(process.cpu_usage()) / threads as f64;
        let sample = |name, unit, origin, value| {
            MetricSample::new(
                DeviceId::APP,
                name,
                unit,
                Source::OperatingSystem,
                origin,
                value,
            )
        };
        Ok(vec![
            sample(metric::APP_CPU, Unit::Percent, Origin::Calculated, cpu),
            MetricSample::from_result(
                DeviceId::APP,
                metric::APP_MEMORY,
                Unit::Bytes,
                Source::OperatingSystem,
                Origin::Measured,
                // Um processo vivo nunca ocupa zero: é falha de leitura.
                Some(process.memory() as f64)
                    .filter(|bytes| *bytes > 0.0)
                    .ok_or_else(|| CollectorError::Temporary("memória não informada".into())),
            ),
        ])
    }
}
