//! Erros de coleta e sua tradução para o estado exibido ao usuário.

use super::metrics::SampleStatus;

/// Falha ao consultar uma fonte de dados.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CollectorError {
    /// A fonte respondeu, mas deixou o campo em branco.
    #[error("a fonte não informou este campo")]
    NotReported,
    #[error("recurso não suportado: {0}")]
    Unsupported(String),
    /// A entrada existe, mas não há sensor ligado a ela.
    #[error("sensor ausente: {0}")]
    Absent(String),
    #[error("permissão insuficiente: {0}")]
    PermissionDenied(String),
    #[error("driver ou biblioteca ausente: {0}")]
    DriverUnavailable(String),
    #[error("indisponível no momento: {0}")]
    Temporary(String),
    #[error("falha na consulta: {0}")]
    Query(String),
}

impl CollectorError {
    pub fn status(&self) -> SampleStatus {
        match self {
            Self::NotReported => SampleStatus::NotReported,
            Self::Unsupported(_) => SampleStatus::Unsupported,
            Self::Absent(_) => SampleStatus::SensorNotPresent,
            Self::PermissionDenied(_) => SampleStatus::PermissionDenied,
            Self::DriverUnavailable(_) => SampleStatus::DriverUnavailable,
            Self::Temporary(_) => SampleStatus::TemporarilyUnavailable,
            Self::Query(_) => SampleStatus::Error,
        }
    }
}
