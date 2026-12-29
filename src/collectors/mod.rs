//! Abstração dos coletores e registro dos coletores disponíveis.
//!
//! Um coletor não conhece os outros nem a interface: recebe o pedido do
//! agendador e devolve leituras normalizadas.

mod app_usage;
mod batch;
mod cpu;
mod drive_activity;
mod external;
mod gpu;
mod memory;
mod motherboard;
mod network;
mod power;
mod processes;
mod storage;
mod system;
mod thermal;

use std::time::Duration;

pub use external::{
    BOARD_PART, PREFIX as EXTERNAL_PREFIX, SensorLink, SensorRequest, SensorSource,
};
pub use processes::PREFIX as PROCESS_PREFIX;

use crate::core::{error::CollectorError, metrics::MetricSample};

pub type SampleResult = Result<Vec<MetricSample>, CollectorError>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CollectorInfo {
    /// Identificador estável, usado em logs e nas configurações.
    pub id: &'static str,
    pub name: &'static str,
    /// Menor intervalo que a fonte suporta sem perder precisão.
    pub min_interval: Duration,
    /// `None` para coletores que só têm inventário.
    pub default_interval: Option<Duration>,
}

/// Espera antes da primeira leitura de uma taxa, que exige duas coletas.
const WARM_UP: Duration = Duration::from_millis(250);

impl CollectorInfo {
    /// Coletor periódico. `interval` é o padrão e o mínimo.
    const fn every(id: &'static str, name: &'static str, interval: Duration) -> Self {
        Self {
            id,
            name,
            min_interval: interval,
            default_interval: Some(interval),
        }
    }

    /// Coletor de dados que não mudam durante a execução.
    const fn fixed(id: &'static str, name: &'static str) -> Self {
        Self {
            id,
            name,
            min_interval: Duration::from_secs(1),
            default_interval: None,
        }
    }
}

/// Fonte de leituras de um componente.
///
/// Uma falha total é um `Err`; a falha de uma única métrica volta como uma
/// leitura sem valor, para não esconder as demais.
pub trait Collector: Send {
    fn info(&self) -> CollectorInfo;

    /// Verifica se o recurso existe e prepara o que será reutilizado.
    fn detect(&mut self) -> Result<(), CollectorError> {
        Ok(())
    }

    /// Dados que não mudam durante a execução. Consultado uma única vez.
    fn inventory(&mut self) -> SampleResult {
        Ok(Vec::new())
    }

    /// Dados dinâmicos. Consultado a cada intervalo, se houver um. Deve devolver
    /// sempre o conjunto completo: o que não vier deixa de ser exibido.
    fn sample(&mut self) -> SampleResult {
        Ok(Vec::new())
    }
}

pub fn all(sensors: SensorLink) -> Vec<Box<dyn Collector>> {
    vec![
        Box::new(system::SystemCollector),
        Box::new(cpu::CpuCollector::default()),
        Box::new(memory::MemoryCollector::default()),
        Box::new(gpu::GpuCollector::default()),
        Box::new(motherboard::MotherboardCollector),
        Box::new(storage::StorageCollector),
        Box::new(drive_activity::DriveActivityCollector::default()),
        Box::new(network::NetworkCollector::default()),
        Box::new(power::PowerCollector),
        Box::new(thermal::ThermalCollector::default()),
        Box::new(external::ExternalCollector::new(sensors)),
        Box::new(processes::ProcessCollector::default()),
        Box::new(app_usage::AppUsageCollector::default()),
    ]
}

/// Converte o erro da `sysinfo` para o modelo comum.
fn os_error(error: impl std::fmt::Display) -> CollectorError {
    CollectorError::Query(error.to_string())
}

fn smbios_error() -> CollectorError {
    CollectorError::Query("tabela SMBIOS malformada".into())
}

fn not_started() -> CollectorError {
    CollectorError::Temporary("coletor ainda não inicializado".into())
}
