//! Leitura normalizada, devolvida por todos os coletores.
//!
//! O valor vive dentro de [`Outcome`]: uma leitura sem valor não tem número
//! algum, então "indisponível" não pode ser exibido como zero por engano.

use std::borrow::Cow;

use chrono::{DateTime, Utc};
use serde::Serialize;

use super::error::CollectorError;

/// Nome estável de uma métrica, por exemplo `cpu.usage`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
pub struct Metric(pub &'static str);

/// Métricas conhecidas nesta fase.
pub mod metric {
    use super::Metric;

    pub const HOST_NAME: Metric = Metric("system.host_name");
    pub const OS_NAME: Metric = Metric("system.os");
    pub const OS_KERNEL: Metric = Metric("system.kernel");
    pub const ARCH: Metric = Metric("system.arch");
    pub const UPTIME: Metric = Metric("system.uptime");

    pub const CPU_BRAND: Metric = Metric("cpu.brand");
    pub const CPU_VENDOR: Metric = Metric("cpu.vendor");
    pub const CPU_FAMILY: Metric = Metric("cpu.family");
    pub const CPU_MODEL: Metric = Metric("cpu.model");
    pub const CPU_STEPPING: Metric = Metric("cpu.stepping");
    pub const CPU_FEATURES: Metric = Metric("cpu.features");
    pub const CPU_VIRTUALIZATION: Metric = Metric("cpu.virtualization");
    pub const CPU_CORES: Metric = Metric("cpu.cores");
    pub const CPU_THREADS: Metric = Metric("cpu.threads");
    pub const CPU_USAGE: Metric = Metric("cpu.usage");

    pub const MEM_TOTAL: Metric = Metric("memory.total");
    pub const MEM_USED: Metric = Metric("memory.used");
    pub const MEM_AVAILABLE: Metric = Metric("memory.available");
    pub const MEM_USAGE: Metric = Metric("memory.usage");

    pub const APP_CPU: Metric = Metric("app.cpu");
    pub const APP_MEMORY: Metric = Metric("app.memory");
}

/// Componente ao qual a leitura pertence, por exemplo `cpu0/thread3`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
pub struct DeviceId(pub Cow<'static, str>);

impl DeviceId {
    pub const SYSTEM: Self = Self(Cow::Borrowed("system"));
    pub const CPU: Self = Self(Cow::Borrowed("cpu0"));
    pub const MEMORY: Self = Self(Cow::Borrowed("memory"));
    pub const APP: Self = Self(Cow::Borrowed("app"));

    pub fn cpu_thread(index: usize) -> Self {
        Self(Cow::Owned(format!("cpu0/thread{index}")))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Unit {
    None,
    Count,
    Percent,
    Bytes,
    Seconds,
    Megahertz,
    Celsius,
    Volt,
    Watt,
    Rpm,
}

/// De onde o valor veio.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    /// APIs do sistema operacional, diretas ou pela biblioteca `sysinfo`.
    OperatingSystem,
    Cpuid,
}

impl Source {
    pub fn label(self) -> &'static str {
        match self {
            Self::OperatingSystem => "Sistema operacional",
            Self::Cpuid => "CPUID",
        }
    }
}

/// Natureza do dado, para nunca misturar medição com anúncio ou estimativa.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    Detected,
    Measured,
    Calculated,
    Advertised,
    Estimated,
}

impl Origin {
    pub fn label(self) -> &'static str {
        match self {
            Self::Detected => "Detectado",
            Self::Measured => "Medido",
            Self::Calculated => "Calculado",
            Self::Advertised => "Anunciado pelo fabricante",
            Self::Estimated => "Estimado",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SampleStatus {
    Available,
    Unsupported,
    SensorNotPresent,
    PermissionDenied,
    DriverUnavailable,
    TemporarilyUnavailable,
    Stale,
    Error,
}

impl SampleStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::Available => "Disponível",
            Self::Unsupported => "Não suportado",
            Self::SensorNotPresent => "Sensor ausente",
            Self::PermissionDenied => "Sem permissão",
            Self::DriverUnavailable => "Driver ausente",
            Self::TemporarilyUnavailable => "Indisponível agora",
            Self::Stale => "Dado antigo",
            Self::Error => "Erro",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(untagged)]
pub enum Value {
    Number(f64),
    Text(String),
}

impl From<f64> for Value {
    fn from(value: f64) -> Self {
        Self::Number(value)
    }
}

impl From<String> for Value {
    fn from(value: String) -> Self {
        Self::Text(value)
    }
}

impl From<&str> for Value {
    fn from(value: &str) -> Self {
        Self::Text(value.to_owned())
    }
}

/// Resultado de uma leitura: ou há valor, ou há o motivo da ausência.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Value(Value),
    Missing {
        status: SampleStatus,
        detail: String,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MetricSample {
    pub device: DeviceId,
    pub metric: Metric,
    pub unit: Unit,
    pub timestamp: DateTime<Utc>,
    pub source: Source,
    pub origin: Origin,
    outcome: Outcome,
}

impl MetricSample {
    /// Leitura com valor. Números não finitos viram erro em vez de valor, e
    /// texto vazio é tratado como informação não fornecida.
    pub fn new(
        device: DeviceId,
        metric: Metric,
        unit: Unit,
        source: Source,
        origin: Origin,
        value: impl Into<Value>,
    ) -> Self {
        let outcome = match value.into() {
            Value::Number(n) if !n.is_finite() => Outcome::Missing {
                status: SampleStatus::Error,
                detail: "a fonte devolveu um número inválido".into(),
            },
            Value::Text(t) if t.trim().is_empty() => Outcome::Missing {
                status: SampleStatus::Unsupported,
                detail: "a fonte não informou este campo".into(),
            },
            value => Outcome::Value(value),
        };
        Self {
            device,
            metric,
            unit,
            timestamp: Utc::now(),
            source,
            origin,
            outcome,
        }
    }

    /// Leitura cuja consulta pode ter falhado individualmente.
    pub fn from_result<V: Into<Value>>(
        device: DeviceId,
        metric: Metric,
        unit: Unit,
        source: Source,
        origin: Origin,
        result: Result<V, CollectorError>,
    ) -> Self {
        match result {
            Ok(value) => Self::new(device, metric, unit, source, origin, value),
            Err(error) => Self {
                device,
                metric,
                unit,
                timestamp: Utc::now(),
                source,
                origin,
                outcome: Outcome::Missing {
                    status: error.status(),
                    detail: error.to_string(),
                },
            },
        }
    }

    pub fn outcome(&self) -> &Outcome {
        &self.outcome
    }

    pub fn number(&self) -> Option<f64> {
        match &self.outcome {
            Outcome::Value(Value::Number(n)) => Some(*n),
            _ => None,
        }
    }

    pub fn status(&self) -> SampleStatus {
        match &self.outcome {
            Outcome::Value(_) => SampleStatus::Available,
            Outcome::Missing { status, .. } => *status,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(value: impl Into<Value>) -> MetricSample {
        MetricSample::new(
            DeviceId::CPU,
            metric::CPU_USAGE,
            Unit::Percent,
            Source::OperatingSystem,
            Origin::Measured,
            value,
        )
    }

    #[test]
    fn missing_reading_never_exposes_a_number() {
        let missing = MetricSample::from_result::<f64>(
            DeviceId::CPU,
            metric::CPU_USAGE,
            Unit::Percent,
            Source::OperatingSystem,
            Origin::Measured,
            Err(CollectorError::PermissionDenied("teste".into())),
        );
        assert_eq!(missing.number(), None);
        assert_eq!(missing.status(), SampleStatus::PermissionDenied);
    }

    #[test]
    fn a_real_zero_is_kept_as_a_value() {
        assert_eq!(sample(0.0).number(), Some(0.0));
        assert_eq!(sample(0.0).status(), SampleStatus::Available);
    }

    #[test]
    fn invalid_numbers_and_blank_text_are_not_values() {
        assert_eq!(sample(f64::NAN).status(), SampleStatus::Error);
        assert_eq!(sample(f64::INFINITY).number(), None);
        assert_eq!(sample("  ").status(), SampleStatus::Unsupported);
    }
}
