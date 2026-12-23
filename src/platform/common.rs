//! Verificações que valem para qualquer plataforma.

use crate::core::compat::{Probe, ProbeId, ProbeResult};

pub fn probes() -> Vec<Probe> {
    vec![
        Probe {
            id: ProbeId::Sysinfo,
            name: "Sistema operacional (sysinfo)",
            purpose: "Uso de memória, tempo de atividade, consumo do aplicativo",
            run: sysinfo_probe,
        },
        Probe {
            id: ProbeId::Cpuid,
            name: "CPUID",
            purpose: "Identificação do processador",
            run: cpuid,
        },
    ]
}

fn sysinfo_probe() -> ProbeResult {
    match sysinfo::System::new() {
        Ok(mut system) => {
            system.refresh_memory();
            if system.total_memory() == 0 {
                return ProbeResult::partial("o total de memória não foi informado");
            }
            ProbeResult::ok("memória e processos acessíveis")
        }
        Err(error) => ProbeResult::error(error.to_string()),
    }
}

#[cfg(any(target_arch = "x86_64", target_arch = "x86"))]
fn cpuid() -> ProbeResult {
    let cpuid = raw_cpuid::CpuId::new();
    let Some(brand) = cpuid.get_processor_brand_string() else {
        return ProbeResult::partial("processador sem nome comercial no CPUID");
    };
    let brand = brand.as_str().trim().to_owned();
    // No Windows com VBS/Hyper-V este bit também aparece no sistema principal.
    let hypervisor = cpuid.get_feature_info().is_some_and(|f| f.has_hypervisor());
    if hypervisor {
        ProbeResult::ok(format!("{brand} (hipervisor ativo)"))
    } else {
        ProbeResult::ok(brand)
    }
}

#[cfg(not(any(target_arch = "x86_64", target_arch = "x86")))]
fn cpuid() -> ProbeResult {
    ProbeResult::unsupported("processador não é x86/x64")
}
