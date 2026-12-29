//! Leitura normalizada, devolvida por todos os coletores.
//!
//! O valor vive dentro de [`Outcome`]: uma leitura sem valor não tem número
//! algum, então "indisponível" não pode ser exibido como zero por engano.

use std::borrow::Cow;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use super::error::CollectorError;

/// Nome estável de uma métrica, por exemplo `cpu.usage`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
pub struct Metric(pub &'static str);

impl Metric {
    /// Identificadores que ficam fora das exportações.
    pub fn is_sensitive(self) -> bool {
        const PERSONAL: &[Metric] = &[
            metric::HOST_NAME,
            metric::NET_NAME,
            metric::NET_IPV4,
            metric::NET_IPV6,
            metric::NET_GATEWAY,
            metric::NET_DNS,
            // O nome do volume e o da conexão são escolhidos pelo usuário.
            metric::VOLUME_NAME,
        ];
        self.is_hidden() || self.is_per_app() || PERSONAL.contains(&self)
    }

    /// Leituras de cada aplicativo aberto. Revelam o que a pessoa usa e são
    /// centenas, então ficam fora das exportações e sem histórico.
    pub fn is_per_app(self) -> bool {
        self.0.starts_with("process.")
    }

    /// Identificadores únicos do equipamento, exibidos só quando o usuário pede.
    pub fn is_hidden(self) -> bool {
        self.0.ends_with(".serial") || self == metric::NET_MAC
    }
}

/// Métricas conhecidas.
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

    pub const PROCESS_NAME: Metric = Metric("process.name");
    pub const PROCESS_COUNT: Metric = Metric("process.count");
    pub const PROCESS_SYSTEM: Metric = Metric("process.is_system");
    pub const PROCESS_CPU: Metric = Metric("process.cpu");
    pub const PROCESS_MEMORY: Metric = Metric("process.memory");
    pub const PROCESS_GPU: Metric = Metric("process.gpu");
    pub const PROCESS_VRAM: Metric = Metric("process.vram");

    pub const SYSTEM_VENDOR: Metric = Metric("system.vendor");
    pub const SYSTEM_MODEL: Metric = Metric("system.model");

    pub const CPU_CODENAME: Metric = Metric("cpu.codename");
    pub const CPU_SOCKET: Metric = Metric("cpu.socket");
    pub const CPU_MICROCODE: Metric = Metric("cpu.microcode");
    pub const CPU_P_CORES: Metric = Metric("cpu.p_cores");
    pub const CPU_E_CORES: Metric = Metric("cpu.e_cores");
    pub const CPU_BASE_CLOCK: Metric = Metric("cpu.clock.base");
    pub const CPU_MAX_CLOCK: Metric = Metric("cpu.clock.max");
    pub const CPU_BUS_CLOCK: Metric = Metric("cpu.clock.bus");
    /// Clock médio: do processador inteiro ou de uma thread.
    pub const CPU_CLOCK: Metric = Metric("cpu.clock.current");
    pub const CPU_CLOCK_HIGHEST: Metric = Metric("cpu.clock.highest");
    pub const CPU_TEMPERATURE: Metric = Metric("cpu.temperature");
    /// Temperatura em que o processador reduz o clock.
    pub const CPU_TEMPERATURE_LIMIT: Metric = Metric("cpu.temperature.limit");
    pub const CPU_POWER: Metric = Metric("cpu.power");
    pub const CPU_CORES_POWER: Metric = Metric("cpu.power.cores");
    pub const CPU_DRAM_POWER: Metric = Metric("cpu.power.dram");
    pub const CPU_VOLTAGE: Metric = Metric("cpu.voltage");
    /// Desempenho que o Windows e o firmware permitem agora. Abaixo de 100 %,
    /// há um limite de energia ou de temperatura em ação.
    pub const CPU_PERFORMANCE_LIMIT: Metric = Metric("cpu.performance_limit");
    pub const CPU_L1D: Metric = Metric("cpu.cache.l1d");
    pub const CPU_L1I: Metric = Metric("cpu.cache.l1i");
    pub const CPU_L2: Metric = Metric("cpu.cache.l2");
    pub const CPU_L3: Metric = Metric("cpu.cache.l3");

    pub const MEM_COMMITTED: Metric = Metric("memory.committed");
    pub const MEM_COMMIT_LIMIT: Metric = Metric("memory.commit_limit");
    pub const MEM_INSTALLED: Metric = Metric("memory.installed");
    pub const MEM_RESERVED: Metric = Metric("memory.reserved");
    pub const MEM_SLOTS: Metric = Metric("memory.slots");
    pub const MEM_SLOTS_USED: Metric = Metric("memory.slots_used");
    pub const MEM_ECC: Metric = Metric("memory.ecc");
    pub const MEM_TIMINGS: Metric = Metric("memory.timings");

    pub const MODULE_LOCATOR: Metric = Metric("memory.module.locator");
    pub const MODULE_BANK: Metric = Metric("memory.module.bank");
    pub const MODULE_SIZE: Metric = Metric("memory.module.size");
    pub const MODULE_GENERATION: Metric = Metric("memory.module.generation");
    pub const MODULE_FORM: Metric = Metric("memory.module.form_factor");
    pub const MODULE_VENDOR: Metric = Metric("memory.module.vendor");
    pub const MODULE_PART: Metric = Metric("memory.module.part_number");
    pub const MODULE_SERIAL: Metric = Metric("memory.module.serial");
    pub const MODULE_SPEED: Metric = Metric("memory.module.speed.rated");
    pub const MODULE_CONFIGURED: Metric = Metric("memory.module.speed.configured");
    pub const MODULE_BANDWIDTH: Metric = Metric("memory.module.bandwidth");
    pub const MODULE_VOLTAGE: Metric = Metric("memory.module.voltage");
    pub const MODULE_RANKS: Metric = Metric("memory.module.ranks");
    pub const MODULE_BUFFER: Metric = Metric("memory.module.buffer");

    pub const GPU_NAME: Metric = Metric("gpu.name");
    pub const GPU_VENDOR: Metric = Metric("gpu.vendor");
    pub const GPU_BOARD_VENDOR: Metric = Metric("gpu.board_vendor");
    pub const GPU_PCI_ID: Metric = Metric("gpu.pci_id");
    pub const GPU_SUBSYSTEM: Metric = Metric("gpu.subsystem_id");
    pub const GPU_REVISION: Metric = Metric("gpu.revision");
    pub const GPU_LOCATION: Metric = Metric("gpu.location");
    pub const GPU_DRIVER: Metric = Metric("gpu.driver.version");
    pub const GPU_DRIVER_DATE: Metric = Metric("gpu.driver.date");
    pub const GPU_LINK: Metric = Metric("gpu.link.current");
    pub const GPU_LINK_MAX: Metric = Metric("gpu.link.max");
    pub const GPU_DEDICATED: Metric = Metric("gpu.memory.dedicated");
    pub const GPU_SHARED: Metric = Metric("gpu.memory.shared");
    pub const GPU_ARCHITECTURE: Metric = Metric("gpu.architecture");
    pub const GPU_VBIOS: Metric = Metric("gpu.vbios");
    pub const GPU_CORES: Metric = Metric("gpu.cores");
    pub const GPU_BUS_WIDTH: Metric = Metric("gpu.memory.bus_width");
    pub const GPU_MAX_CORE: Metric = Metric("gpu.clock.core.max");
    pub const GPU_MAX_MEMORY: Metric = Metric("gpu.clock.memory.max");
    pub const GPU_USAGE: Metric = Metric("gpu.usage");
    pub const GPU_USAGE_3D: Metric = Metric("gpu.usage.3d");
    pub const GPU_USAGE_COMPUTE: Metric = Metric("gpu.usage.compute");
    pub const GPU_USAGE_ENCODE: Metric = Metric("gpu.usage.encode");
    pub const GPU_USAGE_DECODE: Metric = Metric("gpu.usage.decode");
    pub const GPU_VRAM_USED: Metric = Metric("gpu.memory.used");
    pub const GPU_VRAM_USAGE: Metric = Metric("gpu.memory.usage");
    pub const GPU_SHARED_USED: Metric = Metric("gpu.memory.shared_used");
    pub const GPU_CLOCK: Metric = Metric("gpu.clock.core");
    pub const GPU_MEMORY_CLOCK: Metric = Metric("gpu.clock.memory");
    pub const GPU_TEMPERATURE: Metric = Metric("gpu.temperature");
    pub const GPU_HOTSPOT: Metric = Metric("gpu.temperature.hotspot");
    pub const GPU_MEMORY_TEMPERATURE: Metric = Metric("gpu.temperature.memory");
    /// Temperaturas em que a placa reduz o clock e desliga, segundo o driver.
    pub const GPU_SLOWDOWN: Metric = Metric("gpu.temperature.slowdown");
    pub const GPU_SHUTDOWN: Metric = Metric("gpu.temperature.shutdown");
    pub const GPU_VOLTAGE: Metric = Metric("gpu.voltage");
    pub const GPU_POWER: Metric = Metric("gpu.power");
    pub const GPU_POWER_LIMIT: Metric = Metric("gpu.power.limit");
    pub const GPU_POWER_LOAD: Metric = Metric("gpu.power.load");
    pub const GPU_STATE: Metric = Metric("gpu.performance_state");
    pub const GPU_LIMITED_BY: Metric = Metric("gpu.limited_by");
    pub const FAN_PERCENT: Metric = Metric("fan.percent");
    pub const FAN_RPM: Metric = Metric("fan.rpm");
    pub const GPU_REBAR: Metric = Metric("gpu.resizable_bar");

    pub const BOARD_VENDOR: Metric = Metric("board.vendor");
    pub const BOARD_MODEL: Metric = Metric("board.model");
    pub const BOARD_REVISION: Metric = Metric("board.revision");
    pub const BOARD_SERIAL: Metric = Metric("board.serial");
    pub const BOARD_CHIPSET: Metric = Metric("board.chipset");
    pub const BOARD_SLOTS: Metric = Metric("board.slots");
    pub const BOARD_TEMPERATURES: Metric = Metric("board.temperatures");
    pub const BOARD_VOLTAGES: Metric = Metric("board.voltages");
    pub const BOARD_FANS: Metric = Metric("board.fans");
    /// Sensores lidos por outro programa: componente, nome e valor.
    pub const EXTERNAL_PART: Metric = Metric("external.part");
    pub const EXTERNAL_NAME: Metric = Metric("external.name");
    pub const EXTERNAL_TEMPERATURE: Metric = Metric("external.temperature");
    pub const EXTERNAL_VOLTAGE: Metric = Metric("external.voltage");
    pub const ZONE_NAME: Metric = Metric("thermal_zone.name");
    pub const ZONE_TEMPERATURE: Metric = Metric("thermal_zone.temperature");
    pub const BIOS_VENDOR: Metric = Metric("bios.vendor");
    pub const BIOS_VERSION: Metric = Metric("bios.version");
    pub const BIOS_DATE: Metric = Metric("bios.date");
    pub const BIOS_SMBIOS: Metric = Metric("bios.smbios_version");
    pub const BIOS_MODE: Metric = Metric("bios.mode");
    pub const BIOS_SECURE_BOOT: Metric = Metric("bios.secure_boot");
    pub const BIOS_TPM: Metric = Metric("bios.tpm");

    pub const DRIVE_MODEL: Metric = Metric("storage.model");
    pub const DRIVE_VENDOR: Metric = Metric("storage.vendor");
    pub const DRIVE_FIRMWARE: Metric = Metric("storage.firmware");
    pub const DRIVE_SERIAL: Metric = Metric("storage.serial");
    pub const DRIVE_BUS: Metric = Metric("storage.bus");
    pub const DRIVE_KIND: Metric = Metric("storage.kind");
    pub const DRIVE_SIZE: Metric = Metric("storage.size");
    pub const DRIVE_HEALTH: Metric = Metric("storage.health");
    pub const DRIVE_TEMPERATURE: Metric = Metric("storage.temperature");
    /// Limites de temperatura definidos pelo fabricante do disco.
    pub const DRIVE_WARNING: Metric = Metric("storage.temperature.warning");
    pub const DRIVE_CRITICAL: Metric = Metric("storage.temperature.critical");
    pub const DRIVE_USED: Metric = Metric("storage.percentage_used");
    pub const DRIVE_SPARE: Metric = Metric("storage.available_spare");
    pub const DRIVE_READ: Metric = Metric("storage.total_read");
    pub const DRIVE_WRITTEN: Metric = Metric("storage.total_written");
    pub const DRIVE_HOURS: Metric = Metric("storage.power_on_hours");
    pub const DRIVE_CYCLES: Metric = Metric("storage.power_cycles");
    pub const DRIVE_UNSAFE: Metric = Metric("storage.unsafe_shutdowns");
    pub const DRIVE_ERRORS: Metric = Metric("storage.media_errors");

    pub const DRIVE_READ_RATE: Metric = Metric("storage.rate.read");
    pub const DRIVE_WRITE_RATE: Metric = Metric("storage.rate.write");
    pub const DRIVE_ACTIVE: Metric = Metric("storage.active_time");

    pub const NET_NAME: Metric = Metric("network.name");
    pub const NET_DESCRIPTION: Metric = Metric("network.description");
    pub const NET_KIND: Metric = Metric("network.kind");
    pub const NET_STATE: Metric = Metric("network.state");
    pub const NET_MAC: Metric = Metric("network.mac");
    pub const NET_IPV4: Metric = Metric("network.ipv4");
    pub const NET_IPV6: Metric = Metric("network.ipv6");
    pub const NET_GATEWAY: Metric = Metric("network.gateway");
    pub const NET_DNS: Metric = Metric("network.dns");
    pub const NET_DOWN_SPEED: Metric = Metric("network.link.receive");
    pub const NET_UP_SPEED: Metric = Metric("network.link.transmit");
    pub const NET_RECEIVED: Metric = Metric("network.total.received");
    pub const NET_SENT: Metric = Metric("network.total.sent");
    pub const NET_DOWN: Metric = Metric("network.rate.download");
    pub const NET_UP: Metric = Metric("network.rate.upload");
    pub const NET_USAGE: Metric = Metric("network.usage");

    pub const POWER_SOURCE: Metric = Metric("power.source");
    pub const BATTERY_COUNT: Metric = Metric("power.batteries");
    pub const BATTERY_STATE: Metric = Metric("battery.state");
    pub const BATTERY_CHARGE: Metric = Metric("battery.charge");
    pub const BATTERY_REMAINING: Metric = Metric("battery.remaining");
    pub const BATTERY_FULL: Metric = Metric("battery.full");
    pub const BATTERY_DESIGN: Metric = Metric("battery.design");
    pub const BATTERY_WEAR: Metric = Metric("battery.wear");
    pub const BATTERY_CYCLES: Metric = Metric("battery.cycles");
    pub const BATTERY_RATE: Metric = Metric("battery.rate");
    pub const BATTERY_VOLTAGE: Metric = Metric("battery.voltage");
    pub const BATTERY_TEMPERATURE: Metric = Metric("battery.temperature");
    pub const BATTERY_TIME: Metric = Metric("battery.time_left");

    pub const VOLUME_NAME: Metric = Metric("storage.volume.name");
    pub const VOLUME_FS: Metric = Metric("storage.volume.file_system");
    pub const VOLUME_TOTAL: Metric = Metric("storage.volume.total");
    pub const VOLUME_FREE: Metric = Metric("storage.volume.free");
    pub const VOLUME_USAGE: Metric = Metric("storage.volume.usage");
}

/// Componente ao qual a leitura pertence, por exemplo `cpu0/thread3`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
pub struct DeviceId(pub Cow<'static, str>);

impl DeviceId {
    pub const SYSTEM: Self = Self(Cow::Borrowed("system"));
    pub const CPU: Self = Self(Cow::Borrowed("cpu0"));
    pub const MEMORY: Self = Self(Cow::Borrowed("memory"));
    pub const APP: Self = Self(Cow::Borrowed("app"));

    pub const POWER: Self = Self(Cow::Borrowed("power"));
    pub const BOARD: Self = Self(Cow::Borrowed("board"));

    /// Componente numerado, como `gpu0`.
    pub fn numbered(prefix: &str, index: impl std::fmt::Display) -> Self {
        Self(Cow::Owned(format!("{prefix}{index}")))
    }

    /// Parte de um componente, como `storage0/C`.
    pub fn child(&self, name: impl std::fmt::Display) -> Self {
        Self(Cow::Owned(format!("{}/{name}", self.0)))
    }

    pub fn cpu_thread(index: usize) -> Self {
        Self(Cow::Owned(format!("cpu0/thread{index}")))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Unit {
    #[default]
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
    /// Milhões de transferências por segundo.
    MegatransfersPerSecond,
    BytesPerSecond,
    BitsPerSecond,
    WattHour,
    Hours,
    Bits,
}

impl Unit {
    /// Nome estável, usado nos arquivos gravados.
    pub fn name(self) -> String {
        let name = serde_json::to_value(self).ok();
        let name = name.as_ref().and_then(|name| name.as_str());
        name.unwrap_or("none").to_owned()
    }

    /// Unidade com esse nome. Um nome desconhecido não tem unidade.
    pub fn named(name: &str) -> Self {
        serde_json::from_value(name.into()).unwrap_or_default()
    }
}

/// De onde o valor veio.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    /// APIs do sistema operacional, diretas ou pela biblioteca `sysinfo`.
    OperatingSystem,
    Cpuid,
    Smbios,
    Registry,
    /// Propriedades de dispositivos do Windows.
    DeviceManager,
    Dxgi,
    Nvml,
    /// Sensores repassados pelo driver, direto ou por meio do Windows.
    GpuDriver,
    PerformanceCounters,
    /// Consultas diretas ao driver do disco.
    StorageDriver,
    /// Programa à parte, consultado só se a pessoa ligar.
    LibreHardwareMonitor,
    /// Driver à parte, consultado só se a pessoa ligar.
    PawnIo,
    /// Tabelas de nomes embutidas no aplicativo.
    BuiltIn,
}

impl Source {
    pub fn label(self) -> &'static str {
        match self {
            Self::OperatingSystem => "Sistema operacional",
            Self::Cpuid => "CPUID",
            Self::Smbios => "SMBIOS",
            Self::Registry => "Registro do Windows",
            Self::DeviceManager => "Driver do dispositivo",
            Self::Dxgi => "DXGI",
            Self::GpuDriver => "Driver de vídeo",
            Self::Nvml => "NVIDIA NVML",
            Self::PerformanceCounters => "Contadores do Windows",
            Self::StorageDriver => "Driver do disco",
            Self::LibreHardwareMonitor => "LibreHardwareMonitor",
            Self::PawnIo => "PawnIO",
            Self::BuiltIn => "Tabela interna",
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
    NotReported,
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
            Self::NotReported => "Não informado",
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
                status: SampleStatus::NotReported,
                detail: CollectorError::NotReported.to_string(),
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

    pub fn has_value(&self) -> bool {
        matches!(self.outcome, Outcome::Value(_))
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
        assert_eq!(sample("  ").status(), SampleStatus::NotReported);
    }
}
