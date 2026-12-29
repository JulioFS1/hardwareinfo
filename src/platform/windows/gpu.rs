//! Placas de vídeo: dispositivos PCI, DXGI e bibliotecas dos fabricantes.
//!
//! A lista vem dos dispositivos PCI, um por placa física. O DXGI pode listar a
//! mesma placa mais de uma vez e só serve para complementar os dados.

use std::path::PathBuf;

use libloading::os::windows::{LOAD_LIBRARY_SEARCH_SYSTEM32, Library};
use nvml_wrapper::{Nvml, enum_wrappers::device::Clock, error::NvmlError};
use windows::Win32::{
    Devices::{
        DeviceAndDriverInstallation::CM_GETIDLIST_FILTER_CLASS,
        Properties::{
            DEVPKEY_Device_Address, DEVPKEY_Device_BusNumber, DEVPKEY_Device_DeviceDesc,
            DEVPKEY_Device_DriverDate, DEVPKEY_Device_DriverVersion, DEVPKEY_Device_FriendlyName,
        },
    },
    Foundation::DEVPROPKEY,
    Graphics::Dxgi::{
        CreateDXGIFactory1, DXGI_ADAPTER_DESC1, DXGI_ADAPTER_FLAG_SOFTWARE, IDXGIFactory1,
    },
    NetworkManagement::WiFi::{
        DEVPKEY_PciDevice_CurrentLinkSpeed, DEVPKEY_PciDevice_CurrentLinkWidth,
        DEVPKEY_PciDevice_MaxLinkSpeed, DEVPKEY_PciDevice_MaxLinkWidth,
    },
    System::SystemInformation::GetSystemDirectoryW,
};

use super::{
    collector_error,
    devnode::{self, DevNode},
    failure, wide_to_string,
};
use crate::core::{
    compat::ProbeResult,
    error::CollectorError,
    hardware::{Field, GpuInfo, GpuVendorInfo, PciId, PcieLink, provided},
    trial,
};

/// Identificador PCI usado pelos adaptadores virtuais da Microsoft.
const MICROSOFT: u32 = 0x1414;
pub const NVIDIA: u16 = 0x10DE;
/// Classe de dispositivos "Adaptadores de vídeo".
const DISPLAY_CLASS: &str = "{4d36e968-e325-11ce-bfc1-08002be10318}";

/// Placas físicas. Adaptadores virtuais não ficam no barramento PCI.
pub fn physical() -> Field<Vec<(PciId, DevNode)>> {
    let devices = devnode::present(DISPLAY_CLASS, CM_GETIDLIST_FILTER_CLASS)?;
    let physical = |(instance, node): (String, _)| Some((PciId::parse(&instance)?, node));
    Ok(devices.into_iter().filter_map(physical).collect())
}

pub fn gpus() -> Field<Vec<GpuInfo>> {
    let devices = physical()?;
    let adapters = adapters().map_err(|e| collector_error(&e));
    let mut nvml = None;
    Ok(devices
        .iter()
        .map(|(id, node)| {
            let adapter = adapters.as_ref().map_err(Clone::clone).and_then(|list| {
                let same = |d: &&DXGI_ADAPTER_DESC1| {
                    d.VendorId == u32::from(id.vendor) && d.DeviceId == u32::from(id.device)
                };
                provided(list.iter().find(same))
            });
            let address = pci_address(node);
            GpuInfo {
                name: provided(
                    node.text(&DEVPKEY_Device_FriendlyName)
                        .or_else(|| node.text(&DEVPKEY_Device_DeviceDesc)),
                ),
                vendor_id: id.vendor,
                device_id: id.device,
                subsystem: id.subsystem,
                revision: id.revision,
                driver_version: provided(node.text(&DEVPKEY_Device_DriverVersion)),
                driver_date: provided(node.date(&DEVPKEY_Device_DriverDate)),
                location: provided(address.clone()),
                link_current: link(
                    node,
                    &DEVPKEY_PciDevice_CurrentLinkSpeed,
                    &DEVPKEY_PciDevice_CurrentLinkWidth,
                ),
                link_max: link(
                    node,
                    &DEVPKEY_PciDevice_MaxLinkSpeed,
                    &DEVPKEY_PciDevice_MaxLinkWidth,
                ),
                dedicated_bytes: adapter.clone().map(|d| d.DedicatedVideoMemory as u64),
                shared_bytes: adapter.map(|d| d.SharedSystemMemory as u64),
                vendor: if id.vendor == NVIDIA {
                    let nvml = nvml.get_or_insert_with(open_nvml);
                    nvml.as_ref()
                        .map_err(Clone::clone)
                        .and_then(|nvml| nvidia_info(nvml, address.as_deref()))
                } else {
                    let detail = "leitura por este fabricante ainda não implementada";
                    Err(CollectorError::Unsupported(detail.into()))
                },
            }
        })
        .collect())
}

/// Endereço no formato que a NVML espera: domínio:barramento:dispositivo.função.
pub fn pci_address(node: &DevNode) -> Option<String> {
    let bus = node.number(&DEVPKEY_Device_BusNumber)?;
    let address = node.number(&DEVPKEY_Device_Address)?;
    let (device, function) = (address >> 16, address & 0xFFFF);
    Some(format!("0000:{bus:02X}:{device:02X}.{function}"))
}

fn link(node: &DevNode, speed: &DEVPROPKEY, width: &DEVPROPKEY) -> Field<PcieLink> {
    let link = node.number(speed).zip(node.number(width));
    let link = link.filter(|(generation, lanes)| *generation > 0 && *lanes > 0);
    provided(link.map(|(generation, lanes)| PcieLink { generation, lanes }))
}

pub fn adapters() -> windows::core::Result<Vec<DXGI_ADAPTER_DESC1>> {
    // SAFETY: chamadas COM comuns; as interfaces são liberadas ao sair.
    unsafe {
        let factory: IDXGIFactory1 = CreateDXGIFactory1()?;
        let mut found = Vec::new();
        for index in 0.. {
            let Ok(adapter) = factory.EnumAdapters1(index) else {
                break;
            };
            let Ok(desc) = adapter.GetDesc1() else {
                continue;
            };
            // Ignora o renderizador por software da Microsoft, que nem sempre
            // traz a marca de software.
            let software = desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0.cast_unsigned() != 0;
            if desc.VendorId != MICROSOFT && !software {
                found.push(desc);
            }
        }
        Ok(found)
    }
}

pub fn dxgi() -> ProbeResult {
    let adapters = match adapters() {
        Ok(adapters) => adapters,
        Err(error) => return failure(&error),
    };
    let mut names: Vec<String> = adapters
        .iter()
        .map(|desc| {
            let name = wide_to_string(&desc.Description);
            let gib = desc.DedicatedVideoMemory as f64 / f64::from(1 << 30);
            format!("{name} ({gib:.1} GiB dedicados)").replace('.', ",")
        })
        .collect();
    // A mesma placa pode ser listada mais de uma vez.
    names.sort_unstable();
    names.dedup();
    if names.is_empty() {
        ProbeResult::unsupported("nenhuma placa de vídeo física encontrada")
    } else {
        ProbeResult::ok(names.join("; "))
    }
}

/// Arquivo da pasta `System32`.
pub fn system_file(name: &str) -> Option<PathBuf> {
    let mut buffer = [0u16; 260];
    // SAFETY: o buffer é válido e seu tamanho acompanha a fatia.
    let length = unsafe { GetSystemDirectoryW(Some(&mut buffer)) } as usize;
    (length > 0 && length < buffer.len()).then(|| PathBuf::from(wide_to_string(&buffer)).join(name))
}

/// Abre a NVML pelo caminho completo em `System32`, para que uma DLL plantada
/// ao lado do executável não seja carregada.
pub fn open_nvml() -> Field<Nvml> {
    // Em um notebook, abrir a NVML acorda a placa de vídeo dedicada.
    let _pass = trial::enter("NVIDIA NVML")?;
    let path = system_file("nvml.dll").ok_or_else(|| nvml_error(&NvmlError::LibraryNotFound))?;
    let nvml = Nvml::builder().lib_path(path.as_os_str()).init();
    nvml.map_err(|e| nvml_error(&e))
}

pub fn nvml_error(error: &NvmlError) -> CollectorError {
    let detail = error.to_string();
    match error {
        NvmlError::NotSupported => {
            CollectorError::Unsupported("a placa não oferece este dado".into())
        }
        NvmlError::NoPermission => CollectorError::PermissionDenied(detail),
        NvmlError::LibloadingError(_) | NvmlError::LibraryNotFound | NvmlError::DriverNotLoaded => {
            CollectorError::DriverUnavailable("driver NVIDIA não instalado".into())
        }
        _ => CollectorError::Query(detail),
    }
}

fn nvidia_info(nvml: &Nvml, address: Option<&str>) -> Field<GpuVendorInfo> {
    let address = provided(address)?;
    let gpu = nvml
        .device_by_pci_bus_id(address)
        .map_err(|e| nvml_error(&e))?;
    fn field<T>(result: Result<T, NvmlError>) -> Field<T> {
        result.map_err(|e| nvml_error(&e))
    }
    let vram = field(gpu.memory_info().map(|m| m.total));
    let window = field(gpu.bar1_memory_info().map(|m| m.total));
    Ok(GpuVendorInfo {
        architecture: field(gpu.architecture().map(|a| format!("{a:?}"))),
        vbios: field(gpu.vbios_version()),
        cores: field(gpu.num_cores()),
        memory_bus_bits: field(gpu.memory_bus_width()),
        max_core_mhz: field(gpu.max_clock_info(Clock::Graphics)),
        max_memory_mhz: field(gpu.max_clock_info(Clock::Memory)),
        // Sem Resizable BAR, a janela PCI fica em 256 MiB; com ele, cobre a
        // memória da placa.
        resizable_bar: window.and_then(|window| vram.map(|vram| window >= vram / 2)),
    })
}

pub fn nvml() -> ProbeResult {
    let nvml = match open_nvml() {
        Ok(nvml) => nvml,
        Err(error) => {
            return match error {
                CollectorError::DriverUnavailable(detail) => ProbeResult::unsupported(detail),
                other => ProbeResult::error(other.to_string()),
            };
        }
    };
    let driver = nvml.sys_driver_version();
    let driver = driver.unwrap_or_else(|_| "de versão desconhecida".into());
    match nvml.device_count() {
        Ok(count) => ProbeResult::ok(format!("{count} GPU(s), driver {driver}")),
        Err(_) => ProbeResult::partial("NVML ativa, mas não listou as GPUs"),
    }
}

/// Confirma que a biblioteca existe e tem o ponto de entrada esperado, sem
/// inicializá-la.
fn entry_point(dll: &str, symbol: &std::ffi::CStr, missing: &str) -> ProbeResult {
    // SAFETY: biblioteca assinada, instalada pelo driver em `System32`.
    let library = unsafe { Library::load_with_flags(dll, LOAD_LIBRARY_SEARCH_SYSTEM32) };
    let Ok(library) = library else {
        return ProbeResult::unsupported(missing);
    };
    // SAFETY: o símbolo é apenas localizado, nunca chamado.
    match unsafe { library.get::<unsafe extern "C" fn()>(symbol) } {
        Ok(_) => ProbeResult::partial(
            "biblioteca presente; o aplicativo usa os dados que o driver repassa ao Windows",
        ),
        Err(_) => ProbeResult::error("biblioteca presente, mas incompatível"),
    }
}

pub fn adlx() -> ProbeResult {
    entry_point(
        "amdadlx64.dll",
        c"ADLXQueryFullVersion",
        "driver AMD Adrenalin não instalado",
    )
}

pub fn intel() -> ProbeResult {
    entry_point(
        "ControlLib.dll",
        c"ctlInit",
        "driver Intel com esta interface não instalado",
    )
}
