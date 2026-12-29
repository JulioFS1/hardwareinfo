//! Coleta e verificações de compatibilidade do Windows.
//!
//! A coleta é somente leitura e funciona sem elevação; quando a elevação
//! faria diferença, o resultado diz isso. Só `devices`, `closing`, `shell` e
//! `startup` alteram algo, e apenas a pedido do usuário.

mod battery;
mod closing;
mod cpu;
mod device_io;
mod devices;
mod devnode;
mod files;
mod firmware;
mod gpu;
mod gpu_sensors;
mod network;
mod overlay;
mod pawnio;
mod perf;
mod processes;
mod program_history;
mod registry;
mod shell;
mod startup;
mod storage;
mod system;
mod tray;
mod wmi_probe;

pub use battery::{is_portable, power_state};
pub use closing::{close_windows, is_running, running_processes, terminate};
pub use cpu::{cpu_microcode, cpu_nominal_mhz, cpu_times, cpu_topology};
pub use devices::{DeviceWatch, devices, disable_device, eject_device, enable_device};
pub use files::{list_dir, open_file, pick_folder, save_file};
pub use firmware::{firmware_state, smbios};
pub use gpu::gpus;
pub use gpu_sensors::GpuSensors;
pub use network::network;
pub use overlay::Overlay;
pub use pawnio::{CoreSensors, pawnio_version};
pub use perf::{CpuSensors, DriveSensors, ThermalSensors};
pub use processes::ProcessSensors;
pub use program_history::program_history;
pub use shell::{run_elevated, show_device_manager, show_device_properties, start_elevated};
pub use startup::{
    Instance, Opening, Waiting, ask_retry, autostart, set_autostart, single_instance,
};
pub use storage::drives;
pub use system::{is_elevated, memory_commit};
pub use tray::Tray;

use crate::core::{
    compat::{Probe, ProbeId, ProbeResult},
    error::CollectorError,
};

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
            firmware::smbios_probe,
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
            perf::thermal_zones,
        ),
        probe(
            ProbeId::Pdh,
            "Contadores de desempenho",
            "Clock efetivo da CPU",
            perf::cpu_counters,
        ),
        probe(
            ProbeId::EnergyMeter,
            "Medidor de energia",
            "Consumo do processador",
            perf::energy_meter,
        ),
        probe(
            ProbeId::GpuCounters,
            "Contadores de GPU",
            "Uso de GPU por motor (3D, Compute, vídeo)",
            perf::gpu_counters,
        ),
        probe(
            ProbeId::Processes,
            "Uso por aplicativo",
            "CPU, memória, GPU e VRAM de cada aplicativo",
            processes::probe,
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
            devices::probe,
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
fn describe(error: &windows::core::Error) -> String {
    let code = error.code().0.cast_unsigned();
    let message = error.message();
    format!("{message} (0x{code:08X})").trim_start().to_owned()
}

fn failure(error: &windows::core::Error) -> ProbeResult {
    ProbeResult::error(describe(error))
}

fn collector_error(error: &windows::core::Error) -> CollectorError {
    let detail = describe(error);
    match error.code().0.cast_unsigned() {
        // ERROR_ACCESS_DENIED
        0x8007_0005 => CollectorError::PermissionDenied(detail),
        // FILE_NOT_FOUND, INVALID_FUNCTION, NOT_SUPPORTED e INVALID_PARAMETER,
        // usados por drivers e chaves que não oferecem o dado.
        0x8007_0002 | 0x8007_0001 | 0x8007_0032 | 0x8007_0057 => {
            CollectorError::Unsupported(detail)
        }
        _ => CollectorError::Query(detail),
    }
}

/// Lê uma estrutura do início do buffer, se ele a contiver inteira.
///
/// SAFETY: `T` deve aceitar qualquer padrão de bits vindo do Windows.
unsafe fn read<T: Copy>(buffer: &[u8]) -> Option<T> {
    // SAFETY: o tamanho foi conferido e a leitura não exige alinhamento.
    (buffer.len() >= size_of::<T>())
        .then(|| unsafe { buffer.as_ptr().cast::<T>().read_unaligned() })
}

/// Texto UTF-16 terminado em zero.
fn wide_to_string(text: &[u16]) -> String {
    let end = text.iter().position(|&c| c == 0).unwrap_or(text.len());
    String::from_utf16_lossy(&text[..end]).trim().to_owned()
}
