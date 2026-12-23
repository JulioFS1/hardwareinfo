//! Acesso específico de cada sistema operacional.
//!
//! Todo código `unsafe` do projeto fica restrito a este módulo.

mod common;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(windows)]
mod windows;

use crate::core::{compat::Probe, error::CollectorError};

/// Tempo acumulado de um processador lógico desde a inicialização. A unidade
/// depende da plataforma, mas é a mesma nos dois campos.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CpuTimes {
    pub idle: u64,
    pub total: u64,
}

/// Tempos de cada processador lógico, na ordem do sistema.
pub fn cpu_times() -> Result<Vec<CpuTimes>, CollectorError> {
    #[cfg(windows)]
    return windows::cpu_times();
    #[cfg(target_os = "linux")]
    return linux::cpu_times();
    #[cfg(not(any(windows, target_os = "linux")))]
    Err(CollectorError::Unsupported(
        "plataforma sem coleta de CPU".into(),
    ))
}

/// Verificações de compatibilidade aplicáveis a esta plataforma.
pub fn probes() -> Vec<Probe> {
    let mut probes = common::probes();
    #[cfg(windows)]
    probes.extend(windows::probes());
    #[cfg(target_os = "linux")]
    probes.extend(linux::probes());
    probes
}
