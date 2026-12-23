//! Abstração dos coletores e registro dos coletores disponíveis.
//!
//! Um coletor não conhece os outros nem a interface: recebe o pedido do
//! agendador e devolve leituras normalizadas.

mod app_usage;
mod cpu;
mod memory;
mod system;

use std::time::Duration;

use crate::core::{error::CollectorError, metrics::MetricSample};

pub type SampleResult = Result<Vec<MetricSample>, CollectorError>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CollectorInfo {
    /// Identificador estável, usado em logs e nas configurações.
    pub id: &'static str,
    pub name: &'static str,
    /// Menor intervalo que a fonte suporta sem perder precisão.
    pub min_interval: Duration,
    pub default_interval: Duration,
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

    /// Dados dinâmicos. Consultado a cada intervalo.
    fn sample(&mut self) -> SampleResult;
}

pub fn all() -> Vec<Box<dyn Collector>> {
    vec![
        Box::new(system::SystemCollector),
        Box::new(cpu::CpuCollector::default()),
        Box::new(memory::MemoryCollector::default()),
        Box::new(app_usage::AppUsageCollector::default()),
    ]
}

/// Converte o erro da `sysinfo` para o modelo comum.
fn os_error(error: impl std::fmt::Display) -> CollectorError {
    CollectorError::Query(error.to_string())
}

fn not_started() -> CollectorError {
    CollectorError::Temporary("coletor ainda não inicializado".into())
}
