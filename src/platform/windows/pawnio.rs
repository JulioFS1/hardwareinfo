//! Sensores do processador pelo PawnIO, um driver assinado que a pessoa instala
//! à parte. Só abre em um processo com direitos de administrador.

use std::{
    ffi::{CStr, c_void},
    path::PathBuf,
    ptr,
};

use libloading::os::windows::{
    LOAD_LIBRARY_SEARCH_DEFAULT_DIRS, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, Library, Symbol,
};
use windows::{
    Win32::{
        Foundation::E_ACCESSDENIED,
        System::{
            SystemInformation::GROUP_AFFINITY,
            Threading::{GetCurrentThread, SetThreadGroupAffinity},
        },
    },
    core::HRESULT,
};

use super::{collector_error, cpu, registry};
use crate::core::{
    cpu_sensor::{self, Core, CpuSample, register},
    error::CollectorError,
    hardware::Field,
};

const UNINSTALL: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\PawnIO";

/// Módulo oficial, conferido pelo driver. Só lê registradores de uma lista.
const MODULE: &[u8] = include_bytes!("../../../assets/pawnio/IntelMSR.bin");

type Open = unsafe extern "system" fn(*mut *mut c_void) -> HRESULT;
type Load = unsafe extern "system" fn(*mut c_void, *const u8, usize) -> HRESULT;
type Execute = unsafe extern "system" fn(
    *mut c_void,
    *const i8,
    *const u64,
    usize,
    *mut u64,
    usize,
    *mut usize,
) -> HRESULT;
type Close = unsafe extern "system" fn(*mut c_void) -> HRESULT;

/// Versão do PawnIO instalado, ou `None` se ele não está no computador.
pub fn pawnio_version() -> Option<String> {
    registry::text(UNINSTALL, "DisplayVersion").ok()
}

fn library_path() -> PathBuf {
    let installed = registry::text(UNINSTALL, "InstallLocation").ok();
    let installed = installed
        .map(PathBuf::from)
        .filter(|path| path.is_absolute());
    let folder = installed.unwrap_or_else(|| r"C:\Program Files\PawnIO".into());
    folder.join("PawnIOLib.dll")
}

/// Um núcleo físico e o processador lógico em que ele é lido.
struct Place {
    performance: Option<bool>,
    affinity: GROUP_AFFINITY,
}

pub struct CoreSensors {
    handle: *mut c_void,
    execute: Symbol<Execute>,
    close: Symbol<Close>,
    places: Vec<Place>,
    /// Mantém as funções acima carregadas.
    _library: Library,
}

impl CoreSensors {
    pub fn open() -> Field<Self> {
        let path = library_path();
        let places = places()?;
        let missing =
            |error: libloading::Error| CollectorError::DriverUnavailable(error.to_string());
        let flags = LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_DEFAULT_DIRS;
        // SAFETY: a pasta de instalação só pode ser alterada por administradores,
        // e as assinaturas são as de `PawnIOLib.h`.
        let (library, open, load, execute, close) = unsafe {
            let library = Library::load_with_flags(path, flags).map_err(missing)?;
            let open = library.get::<Open>(b"pawnio_open\0").map_err(missing)?;
            let load = library.get::<Load>(b"pawnio_load\0").map_err(missing)?;
            let execute = library
                .get::<Execute>(b"pawnio_execute\0")
                .map_err(missing)?;
            let close = library.get::<Close>(b"pawnio_close\0").map_err(missing)?;
            (library, open, load, execute, close)
        };
        let mut handle = ptr::null_mut();
        // SAFETY: `handle` recebe o identificador aberto.
        unsafe { open(&mut handle) }.ok().map_err(|error| {
            if error.code() == E_ACCESSDENIED {
                let detail = "o PawnIO só atende a administradores";
                return CollectorError::PermissionDenied(detail.into());
            }
            CollectorError::DriverUnavailable(format!("o PawnIO não abriu: {error}"))
        })?;
        // Daqui em diante, `Drop` fecha o identificador.
        let sensors = Self {
            handle,
            execute,
            close,
            places,
            _library: library,
        };
        // SAFETY: o ponteiro e o tamanho são os do módulo embutido.
        unsafe { load(handle, MODULE.as_ptr(), MODULE.len()) }
            .ok()
            .map_err(|error| {
                CollectorError::Unsupported(format!("o PawnIO recusou o módulo Intel: {error}"))
            })?;
        Ok(sensors)
    }

    fn register(&self, number: u32) -> Field<u64> {
        const READ: &CStr = c"ioctl_read_msr";
        let input = u64::from(number);
        let (mut value, mut returned) = (0, 0);
        // SAFETY: os tamanhos contam os valores de 64 bits de cada lado, um só.
        unsafe {
            (self.execute)(
                self.handle,
                READ.as_ptr().cast(),
                &input,
                1,
                &mut value,
                1,
                &mut returned,
            )
        }
        .ok()
        .map_err(|error| collector_error(&error))?;
        if returned == 1 {
            Ok(value)
        } else {
            Err(CollectorError::NotReported)
        }
    }

    /// Muda a thread atual de núcleo durante a leitura.
    pub fn read(&self) -> Field<CpuSample> {
        let limit = cpu_sensor::limit(self.register(register::LIMIT)?);
        let limit = limit.ok_or(CollectorError::NotReported)?;
        let package = self.register(register::PACKAGE).ok();
        let volts = self.register(register::PERFORMANCE).ok();
        let cores = self.places.iter().map(|place| Core {
            performance: place.performance,
            celsius: self.core(place, limit),
        });
        Ok(CpuSample {
            limit: Some(limit),
            package: package.map(|value| cpu_sensor::package(value, limit)),
            volts: volts.and_then(cpu_sensor::volts),
            cores: cores.collect(),
        })
    }

    /// O registrador é o do núcleo em que a thread está.
    fn core(&self, place: &Place, limit: f64) -> Option<f64> {
        let mut previous = GROUP_AFFINITY::default();
        // SAFETY: as estruturas são válidas, e o identificador é o da própria
        // thread.
        let moved = unsafe {
            SetThreadGroupAffinity(GetCurrentThread(), &place.affinity, Some(&mut previous))
        };
        moved.ok().ok()?;
        let value = self.register(register::CORE).ok();
        // SAFETY: como acima.
        let _ = unsafe { SetThreadGroupAffinity(GetCurrentThread(), &previous, None) };
        value.and_then(|value| cpu_sensor::core(value, limit))
    }
}

impl Drop for CoreSensors {
    fn drop(&mut self) {
        // SAFETY: o identificador foi aberto em `open` e não é usado depois.
        let _ = unsafe { (self.close)(self.handle) };
    }
}

fn places() -> Field<Vec<Place>> {
    let cores = cpu::physical_cores()?;
    let top = cores.iter().map(|core| core.EfficiencyClass).max();
    let is_hybrid = cores.iter().any(|core| Some(core.EfficiencyClass) != top);
    Ok(cores
        .iter()
        .map(|core| {
            let mut affinity = core.GroupMask[0];
            // Basta um dos processadores lógicos do núcleo.
            affinity.Mask &= affinity.Mask.wrapping_neg();
            Place {
                performance: is_hybrid.then(|| Some(core.EfficiencyClass) == top),
                affinity,
            }
        })
        .collect())
}
