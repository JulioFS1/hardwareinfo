//! Placas de vídeo: DXGI e bibliotecas dos fabricantes.

use std::ffi::c_char;

use libloading::os::windows::{LOAD_LIBRARY_SEARCH_SYSTEM32, Library};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE, IDXGIFactory1,
};

use super::{failure, wide_to_string};
use crate::core::compat::ProbeResult;

/// Identificador PCI usado pelos adaptadores virtuais da Microsoft.
const MICROSOFT: u32 = 0x1414;

pub fn dxgi() -> ProbeResult {
    // SAFETY: chamadas COM comuns; as interfaces são liberadas ao sair.
    let adapters = unsafe {
        let factory: IDXGIFactory1 = match CreateDXGIFactory1() {
            Ok(factory) => factory,
            Err(error) => return failure(&error),
        };
        let mut found = Vec::new();
        for index in 0.. {
            let Ok(adapter) = factory.EnumAdapters1(index) else {
                break;
            };
            let Ok(desc) = adapter.GetDesc1() else {
                continue;
            };
            // Ignora o renderizador por software da Microsoft, que nem sempre traz
            // a marca de software.
            if desc.VendorId == MICROSOFT
                || desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0.cast_unsigned() != 0
            {
                continue;
            }
            let name = wide_to_string(&desc.Description);
            let gib = desc.DedicatedVideoMemory as f64 / f64::from(1 << 30);
            found.push(format!("{name} ({gib:.1} GiB dedicados)").replace('.', ","));
        }
        found
    };
    if adapters.is_empty() {
        ProbeResult::unsupported("nenhuma placa de vídeo física encontrada")
    } else {
        ProbeResult::ok(adapters.join("; "))
    }
}

/// Carrega só de `System32`, para que uma DLL plantada ao lado do executável
/// não seja executada. É onde os drivers atuais instalam estas bibliotecas.
fn load(name: &str) -> Option<Library> {
    // SAFETY: bibliotecas assinadas, instaladas pelo driver do fabricante.
    unsafe { Library::load_with_flags(name, LOAD_LIBRARY_SEARCH_SYSTEM32) }.ok()
}

pub fn nvml() -> ProbeResult {
    let Some(library) = load("nvml.dll") else {
        return ProbeResult::unsupported("driver NVIDIA não instalado");
    };
    match nvml_summary(&library) {
        Ok(summary) => summary,
        Err(error) => ProbeResult::error(error.to_string()),
    }
}

fn nvml_summary(library: &Library) -> Result<ProbeResult, libloading::Error> {
    type Simple = unsafe extern "C" fn() -> i32;
    type Count = unsafe extern "C" fn(*mut u32) -> i32;
    type Text = unsafe extern "C" fn(*mut c_char, u32) -> i32;

    // SAFETY: assinaturas conforme `nvml.h`; os ponteiros são válidos e o
    // tamanho do buffer é informado.
    unsafe {
        let init = library.get::<Simple>(c"nvmlInit_v2")?;
        let shutdown = library.get::<Simple>(c"nvmlShutdown")?;
        let count = library.get::<Count>(c"nvmlDeviceGetCount_v2")?;
        let version = library.get::<Text>(c"nvmlSystemGetDriverVersion")?;

        let code = init();
        if code != 0 {
            return Ok(ProbeResult::error(format!(
                "NVML não iniciou (código {code})"
            )));
        }
        let mut gpus = 0;
        let counted = count(&mut gpus) == 0;
        let mut buffer = [0u8; 80];
        let versioned = version(buffer.as_mut_ptr().cast(), buffer.len() as u32) == 0;
        shutdown();

        if !counted {
            return Ok(ProbeResult::partial("NVML ativa, mas não listou as GPUs"));
        }
        let driver = std::ffi::CStr::from_bytes_until_nul(&buffer)
            .ok()
            .filter(|_| versioned)
            .map_or("versão desconhecida".into(), |v| v.to_string_lossy());
        Ok(ProbeResult::ok(format!("{gpus} GPU(s), driver {driver}")))
    }
}

/// Confirma que a biblioteca existe e tem o ponto de entrada esperado, sem
/// inicializá-la. A leitura de sensores é da Fase 3.
fn entry_point(dll: &str, symbol: &std::ffi::CStr, missing: &str) -> ProbeResult {
    let Some(library) = load(dll) else {
        return ProbeResult::unsupported(missing);
    };
    // SAFETY: o símbolo é apenas localizado, nunca chamado.
    match unsafe { library.get::<unsafe extern "C" fn()>(symbol) } {
        Ok(_) => ProbeResult::partial("biblioteca presente; sensores ainda não consultados"),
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
