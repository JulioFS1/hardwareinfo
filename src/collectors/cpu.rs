//! Identificação e utilização do processador.
//!
//! O clock não é publicado aqui: no Windows, a frequência da `sysinfo` não
//! distingue clock nominal de clock efetivo. Ele entra na Fase 3, via PDH.

use std::time::Duration;

use sysinfo::System;

use super::{Collector, CollectorInfo, SampleResult, batch::Batch, os_error};
use crate::{
    core::{
        error::CollectorError,
        hardware::{self, provided},
        metrics::{DeviceId, MetricSample, Origin, Source, Unit, metric},
        smbios::{RawSmbios, kind},
    },
    platform::{self, CpuTimes, cpu_times},
};

/// Espera antes da primeira utilização, que exige duas leituras.
const WARM_UP: Duration = Duration::from_millis(250);

#[derive(Default)]
pub struct CpuCollector {
    previous: Vec<CpuTimes>,
}

/// Percentual ocupado entre duas leituras, ou `None` se o tempo não avançou.
fn busy(before: CpuTimes, now: CpuTimes) -> Option<f64> {
    let total = now.total.checked_sub(before.total).filter(|t| *t > 0)?;
    // O ocioso pode oscilar um pouco entre leituras; não vira valor negativo.
    let idle = now.idle.saturating_sub(before.idle).min(total);
    Some((total - idle) as f64 / total as f64 * 100.0)
}

fn sum(times: &[CpuTimes]) -> CpuTimes {
    times.iter().fold(CpuTimes::default(), |acc, t| CpuTimes {
        idle: acc.idle + t.idle,
        total: acc.total + t.total,
    })
}

impl Collector for CpuCollector {
    fn info(&self) -> CollectorInfo {
        CollectorInfo {
            id: "cpu",
            name: "Processador",
            min_interval: Duration::from_secs(1),
            default_interval: Some(Duration::from_secs(1)),
        }
    }

    fn detect(&mut self) -> Result<(), CollectorError> {
        self.previous = cpu_times()?;
        if self.previous.is_empty() {
            return Err(CollectorError::Query(
                "o sistema não listou nenhum processador".into(),
            ));
        }
        std::thread::sleep(WARM_UP);
        Ok(())
    }

    fn inventory(&mut self) -> SampleResult {
        let threads = self.previous.len();
        let count = |name, value: Result<usize, CollectorError>| {
            MetricSample::from_result(
                DeviceId::CPU,
                name,
                Unit::Count,
                Source::OperatingSystem,
                Origin::Detected,
                value.map(|n| n as f64),
            )
        };
        let mut samples = cpuid_inventory();
        samples.push(count(
            metric::CPU_CORES,
            System::physical_core_count().map_err(os_error),
        ));
        samples.push(count(metric::CPU_THREADS, Ok(threads)));
        samples.extend(platform_inventory());
        Ok(samples)
    }

    fn sample(&mut self) -> SampleResult {
        let now = cpu_times()?;
        let before = std::mem::replace(&mut self.previous, now);
        let now = &self.previous;
        if before.len() != now.len() {
            return Err(CollectorError::Temporary(
                "a quantidade de processadores mudou".into(),
            ));
        }
        let usage = |device, before, now| {
            MetricSample::from_result(
                device,
                metric::CPU_USAGE,
                Unit::Percent,
                Source::OperatingSystem,
                Origin::Calculated,
                busy(before, now)
                    .ok_or_else(|| CollectorError::Temporary("sem tempo decorrido".into())),
            )
        };
        let mut samples = vec![usage(DeviceId::CPU, sum(&before), sum(now))];
        for (index, (before, now)) in before.iter().zip(now).enumerate() {
            samples.push(usage(DeviceId::cpu_thread(index), *before, *now));
        }
        Ok(samples)
    }
}

/// Dados que vêm do sistema operacional e do firmware.
fn platform_inventory() -> Vec<MetricSample> {
    let mut out = Batch::new(DeviceId::CPU, Source::Smbios);
    out.text(metric::CPU_SOCKET, socket())
        .from(Source::Registry, Origin::Detected)
        .text(
            metric::CPU_MICROCODE,
            platform::cpu_microcode().map(|r| format!("0x{r:X}")),
        );

    let topology = platform::cpu_topology();
    let topology = topology.as_ref().map_err(Clone::clone);
    let cache = |bytes: u64| provided((bytes > 0).then_some(bytes));
    out.from(Source::OperatingSystem, Origin::Detected);
    // Em processadores com núcleos iguais, estas linhas não se aplicam.
    if let Ok(Some((performance, efficiency))) = topology.clone().map(|t| t.hybrid) {
        out.number(metric::CPU_P_CORES, Unit::Count, Ok(performance as f64))
            .number(metric::CPU_E_CORES, Unit::Count, Ok(efficiency as f64));
    }
    out.bytes(
        metric::CPU_L1D,
        topology.clone().and_then(|t| cache(t.l1_data)),
    )
    .bytes(
        metric::CPU_L1I,
        topology.clone().and_then(|t| cache(t.l1_instruction)),
    )
    .bytes(metric::CPU_L2, topology.clone().and_then(|t| cache(t.l2)))
    .bytes(metric::CPU_L3, topology.and_then(|t| cache(t.l3)));

    let (base, max, bus) = advertised_clocks();
    match base {
        Some(mhz) => out.from(Source::Cpuid, Origin::Advertised).number(
            metric::CPU_BASE_CLOCK,
            Unit::Megahertz,
            Ok(mhz),
        ),
        None => out.from(Source::Registry, Origin::Detected).number(
            metric::CPU_BASE_CLOCK,
            Unit::Megahertz,
            platform::cpu_nominal_mhz(),
        ),
    };
    out.from(Source::Cpuid, Origin::Advertised)
        .number(metric::CPU_MAX_CLOCK, Unit::Megahertz, provided(max))
        .number(metric::CPU_BUS_CLOCK, Unit::Megahertz, provided(bus));
    out.finish()
}

fn socket() -> hardware::Field<String> {
    let raw = platform::smbios()?;
    let table = RawSmbios::parse(&raw).ok_or_else(super::smbios_error)?;
    let cpu = provided(table.first(kind::PROCESSOR))?;
    let known = cpu.byte(0x19).and_then(hardware::cpu_socket);
    provided(known.map(str::to_owned).or_else(|| cpu.text(0x04)))
}

/// Clocks base, máximo e de barramento anunciados pelo processador, em MHz.
/// Só a Intel preenche esta folha do CPUID.
#[cfg(any(target_arch = "x86_64", target_arch = "x86"))]
fn advertised_clocks() -> (Option<u16>, Option<u16>, Option<u16>) {
    let info = raw_cpuid::CpuId::new().get_processor_frequency_info();
    let field = |get: fn(&raw_cpuid::ProcessorFrequencyInfo) -> u16| {
        info.as_ref().map(get).filter(|mhz| *mhz > 0)
    };
    (
        field(|i| i.processor_base_frequency()),
        field(|i| i.processor_max_frequency()),
        field(|i| i.bus_frequency()),
    )
}

#[cfg(not(any(target_arch = "x86_64", target_arch = "x86")))]
fn advertised_clocks() -> (Option<u16>, Option<u16>, Option<u16>) {
    (None, None, None)
}

#[cfg(any(target_arch = "x86_64", target_arch = "x86"))]
fn cpuid_inventory() -> Vec<MetricSample> {
    use crate::core::metrics::{Metric, Value};

    fn field(name: Metric, unit: Unit, value: Option<Value>) -> MetricSample {
        MetricSample::from_result(
            DeviceId::CPU,
            name,
            unit,
            Source::Cpuid,
            Origin::Detected,
            value.ok_or_else(|| CollectorError::Unsupported("folha CPUID ausente".into())),
        )
    }

    let cpuid = raw_cpuid::CpuId::new();
    let brand = cpuid.get_processor_brand_string();
    let vendor = cpuid.get_vendor_info();
    let info = cpuid.get_feature_info();
    let number = |n: u8| Value::Number(f64::from(n));
    let codename = vendor
        .as_ref()
        .zip(info.as_ref())
        .and_then(|(v, i)| hardware::cpu_codename(v.as_str(), i.family_id(), i.model_id()));
    let mut codename_sample = Batch::new(DeviceId::CPU, Source::BuiltIn);
    codename_sample.optional(metric::CPU_CODENAME, codename);
    let mut samples = codename_sample.finish();
    samples.extend([
        field(
            metric::CPU_BRAND,
            Unit::None,
            brand.map(|b| b.as_str().trim().into()),
        ),
        field(
            metric::CPU_VENDOR,
            Unit::None,
            vendor.map(|v| v.as_str().into()),
        ),
        field(
            metric::CPU_FAMILY,
            Unit::Count,
            info.as_ref().map(|i| number(i.family_id())),
        ),
        field(
            metric::CPU_MODEL,
            Unit::Count,
            info.as_ref().map(|i| number(i.model_id())),
        ),
        field(
            metric::CPU_STEPPING,
            Unit::Count,
            info.as_ref().map(|i| number(i.stepping_id())),
        ),
        field(
            metric::CPU_FEATURES,
            Unit::None,
            info.as_ref().map(|i| instruction_sets(&cpuid, i).into()),
        ),
        field(
            metric::CPU_VIRTUALIZATION,
            Unit::None,
            info.as_ref().map(|i| virtualization(&cpuid, i).into()),
        ),
    ]);
    samples
}

#[cfg(any(target_arch = "x86_64", target_arch = "x86"))]
fn instruction_sets<R: raw_cpuid::CpuIdReader>(
    cpuid: &raw_cpuid::CpuId<R>,
    info: &raw_cpuid::FeatureInfo,
) -> String {
    let extended = cpuid.get_extended_feature_info();
    let ext = |test: fn(&raw_cpuid::ExtendedFeatures) -> bool| extended.as_ref().is_some_and(test);
    [
        ("SSE2", info.has_sse2()),
        ("SSE3", info.has_sse3()),
        ("SSSE3", info.has_ssse3()),
        ("SSE4.1", info.has_sse41()),
        ("SSE4.2", info.has_sse42()),
        ("AES", info.has_aesni()),
        ("AVX", info.has_avx()),
        ("AVX2", ext(|e| e.has_avx2())),
        ("FMA3", info.has_fma()),
        ("BMI1", ext(|e| e.has_bmi1())),
        ("BMI2", ext(|e| e.has_bmi2())),
        ("SHA", ext(|e| e.has_sha())),
        ("AVX-512F", ext(|e| e.has_avx512f())),
    ]
    .iter()
    .filter(|(_, present)| *present)
    .map(|(name, _)| *name)
    .collect::<Vec<_>>()
    .join(", ")
}

/// O CPUID diz o que o processador oferece, não se está ligado na BIOS.
#[cfg(any(target_arch = "x86_64", target_arch = "x86"))]
fn virtualization<R: raw_cpuid::CpuIdReader>(
    cpuid: &raw_cpuid::CpuId<R>,
    info: &raw_cpuid::FeatureInfo,
) -> &'static str {
    let svm = cpuid
        .get_extended_processor_and_feature_identifiers()
        .is_some_and(|f| f.has_svm());
    if info.has_vmx() {
        "Intel VT-x"
    } else if svm {
        "AMD-V"
    } else if info.has_hypervisor() {
        "Não exposta (sistema sob hipervisor)"
    } else {
        "Não anunciada pelo processador"
    }
}

#[cfg(not(any(target_arch = "x86_64", target_arch = "x86")))]
fn cpuid_inventory() -> Vec<MetricSample> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn times(idle: u64, total: u64) -> CpuTimes {
        CpuTimes { idle, total }
    }

    #[test]
    fn usage_comes_from_the_difference_between_readings() {
        assert_eq!(busy(times(100, 200), times(175, 300)), Some(25.0));
        assert_eq!(busy(times(100, 200), times(200, 300)), Some(0.0));
        assert_eq!(busy(times(100, 200), times(90, 300)), Some(100.0));
    }

    #[test]
    fn no_elapsed_time_is_not_reported_as_zero() {
        assert_eq!(busy(times(100, 200), times(100, 200)), None);
        assert_eq!(busy(times(100, 200), times(0, 10)), None);
    }
}
