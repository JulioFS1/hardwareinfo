//! Diagnóstico de compatibilidade: quais APIs respondem nesta máquina.
//!
//! O objetivo é separar "esta máquina não oferece isso" de "algo falhou".

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ProbeId {
    Sysinfo,
    Cpuid,
    Smbios,
    Acpi,
    Wmi,
    ThermalZones,
    Pdh,
    EnergyMeter,
    GpuCounters,
    Processes,
    Dxgi,
    Nvml,
    Adlx,
    IntelGpu,
    Devices,
    Storage,
    StorageTemperature,
    Power,
    Privileges,
    BoardSensors,
    Hwmon,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ProbeStatus {
    Ok,
    /// Responde, mas com limitações conhecidas.
    Partial,
    /// Não existe nesta máquina ou plataforma. Não é defeito.
    Unsupported,
    PermissionDenied,
    Error,
    /// Não respondeu dentro do prazo.
    TimedOut,
    /// O modo seguro não deixou consultar.
    Skipped,
}

impl ProbeStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::Ok => "OK",
            Self::Partial => "Parcial",
            Self::Unsupported => "Não suportado",
            Self::PermissionDenied => "Sem permissão",
            Self::Error => "Erro",
            Self::TimedOut => "Sem resposta",
            Self::Skipped => "Não testado",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProbeResult {
    pub status: ProbeStatus,
    pub detail: String,
}

impl ProbeResult {
    pub fn new(status: ProbeStatus, detail: impl Into<String>) -> Self {
        Self {
            status,
            detail: detail.into(),
        }
    }
    pub fn ok(detail: impl Into<String>) -> Self {
        Self::new(ProbeStatus::Ok, detail)
    }
    pub fn partial(detail: impl Into<String>) -> Self {
        Self::new(ProbeStatus::Partial, detail)
    }
    pub fn unsupported(detail: impl Into<String>) -> Self {
        Self::new(ProbeStatus::Unsupported, detail)
    }
    pub fn error(detail: impl Into<String>) -> Self {
        Self::new(ProbeStatus::Error, detail)
    }
}

/// Uma verificação. `run` é executada em thread própria e não altera nada.
#[derive(Clone, Copy)]
pub struct Probe {
    pub id: ProbeId,
    pub name: &'static str,
    /// O que esta fonte alimenta no aplicativo.
    pub purpose: &'static str,
    pub run: fn() -> ProbeResult,
}

/// Relatório exportável. Não contém nome do computador nem números de série.
#[derive(Debug, Clone, Serialize)]
pub struct CompatReport {
    pub app_version: &'static str,
    pub generated_at: DateTime<Utc>,
    pub os: String,
    pub cpu: String,
    pub probes: Vec<ProbeEntry>,
    /// Situação de cada coletor.
    pub collectors: BTreeMap<&'static str, String>,
    /// Leituras por componente, já formatadas.
    pub inventory: BTreeMap<String, BTreeMap<&'static str, String>>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ProbeEntry {
    pub id: ProbeId,
    pub name: &'static str,
    pub status: ProbeStatus,
    pub detail: String,
    pub elapsed_ms: u64,
}
