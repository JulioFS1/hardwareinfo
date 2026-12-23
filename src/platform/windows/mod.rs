//! Verificações de compatibilidade do Windows.
//!
//! Tudo aqui é somente leitura e funciona sem elevação; quando a elevação
//! faria diferença, o resultado diz isso.

mod cpu;
mod firmware;
mod gpu;
mod perf;
mod storage;
mod system;
mod wmi_probe;

pub use cpu::cpu_times;

use crate::core::compat::{Probe, ProbeId, ProbeResult};

pub fn probes() -> Vec<Probe> {
    let probe = |id, name, purpose, run| Probe {
        id,
        name,
        purpose,
        run,
    };
    vec![
        probe(
            ProbeId::Privileges,
            "Privilégios do processo",
            "Define quais consultas exigem elevação",
            system::privileges,
        ),
        probe(
            ProbeId::Smbios,
            "SMBIOS",
            "Placa-mãe, BIOS e módulos de memória",
            firmware::smbios,
        ),
        probe(
            ProbeId::Acpi,
            "ACPI",
            "Informações de firmware e energia",
            firmware::acpi,
        ),
        probe(
            ProbeId::Wmi,
            "WMI",
            "Inventário complementar",
            wmi_probe::cimv2,
        ),
        probe(
            ProbeId::ThermalZones,
            "Zonas térmicas ACPI",
            "Temperatura aproximada do equipamento",
            wmi_probe::thermal_zones,
        ),
        probe(
            ProbeId::Pdh,
            "Contadores de desempenho",
            "Clock efetivo da CPU",
            perf::cpu_counters,
        ),
        probe(
            ProbeId::GpuCounters,
            "Contadores de GPU",
            "Uso de GPU por motor (3D, Compute, vídeo)",
            perf::gpu_counters,
        ),
        probe(
            ProbeId::Dxgi,
            "DXGI",
            "Identificação das placas de vídeo e VRAM",
            gpu::dxgi,
        ),
        probe(
            ProbeId::Nvml,
            "NVIDIA NVML",
            "Sensores de GPUs NVIDIA",
            gpu::nvml,
        ),
        probe(ProbeId::Adlx, "AMD ADLX", "Sensores de GPUs AMD", gpu::adlx),
        probe(
            ProbeId::IntelGpu,
            "Intel Graphics Control Library",
            "Sensores de GPUs Intel",
            gpu::intel,
        ),
        probe(
            ProbeId::Devices,
            "Configuration Manager",
            "Inventário e árvore de dispositivos",
            system::devices,
        ),
        probe(
            ProbeId::Storage,
            "Identificação de discos",
            "Modelo e barramento dos discos",
            storage::identity,
        ),
        probe(
            ProbeId::StorageTemperature,
            "Temperatura de discos",
            "Temperatura de SSDs e HDDs",
            storage::temperature,
        ),
        probe(
            ProbeId::Power,
            "Energia e bateria",
            "Fonte de energia e carga da bateria",
            system::power,
        ),
        probe(
            ProbeId::BoardSensors,
            "Sensores da CPU e da placa-mãe",
            "Temperatura do pacote, Vcore e ventoinhas",
            board_sensors,
        ),
    ]
}

/// Não há o que consultar: o Windows não oferece API de modo usuário para
/// MSRs nem para o Super I/O, e a especificação veta driver de kernel próprio.
fn board_sensors() -> ProbeResult {
    ProbeResult::unsupported(
        "o Windows só dá acesso a estes sensores por driver de kernel, que este aplicativo não usa",
    )
}

/// Mensagem do Windows com o código, que às vezes é tudo o que existe.
fn failure(error: &windows::core::Error) -> ProbeResult {
    let code = error.code().0.cast_unsigned();
    let message = error.message();
    ProbeResult::error(format!("{message} (0x{code:08X})").trim_start().to_owned())
}

/// Texto UTF-16 terminado em zero.
fn wide_to_string(text: &[u16]) -> String {
    let end = text.iter().position(|&c| c == 0).unwrap_or(text.len());
    String::from_utf16_lossy(&text[..end]).trim().to_owned()
}
