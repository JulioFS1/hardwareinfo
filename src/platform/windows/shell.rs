//! Janelas do Windows abertas a pedido do usuário e pedido de elevação.

use windows::{
    Win32::{
        Foundation::{ERROR_CANCELLED, HANDLE},
        System::Threading::{GetExitCodeProcess, INFINITE, WaitForSingleObject},
        UI::{
            Shell::{
                SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW,
            },
            WindowsAndMessaging::{SW_HIDE, SW_SHOWNORMAL},
        },
    },
    core::{HRESULT, HSTRING, Owned, PCWSTR, w},
};

use super::{collector_error, files::Com, gpu::system_file};
use crate::core::{
    error::CollectorError,
    hardware::{Field, provided},
};

/// Executa um arquivo e devolve o processo, quando um é criado.
fn execute(file: &str, parameters: &str, verb: PCWSTR, visible: bool) -> Field<Owned<HANDLE>> {
    let (file, parameters) = (HSTRING::from(file), HSTRING::from(parameters));
    let show = if visible { SW_SHOWNORMAL } else { SW_HIDE };
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
        lpVerb: verb,
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(parameters.as_ptr()),
        nShow: show.0,
        ..Default::default()
    };
    // Extensões do Explorer podem precisar do COM. Sem ele, ainda vale tentar.
    let _com = Com::start().ok();
    // SAFETY: os textos vivem durante a chamada, e o processo devolvido passa
    // a pertencer a `Owned`, que o fecha.
    unsafe {
        ShellExecuteExW(&mut info).map_err(|error| {
            if error.code() == HRESULT::from_win32(ERROR_CANCELLED.0) {
                let detail = "a autorização de administrador não foi concedida";
                return CollectorError::PermissionDenied(detail.into());
            }
            collector_error(&error)
        })?;
        Ok(Owned::new(info.hProcess))
    }
}

fn elevated(arguments: &[&str]) -> Field<Owned<HANDLE>> {
    let program = std::env::current_exe().map_err(|e| CollectorError::Query(e.to_string()))?;
    let parameters: Option<Vec<_>> = arguments.iter().map(|text| quoted(text)).collect();
    let parameters = provided(parameters)?.join(" ");
    execute(&program.to_string_lossy(), &parameters, w!("runas"), false)
}

/// Executa este mesmo programa como administrador e espera ele terminar. O
/// Windows pede a autorização do usuário.
pub fn run_elevated(arguments: &[&str]) -> Field<u32> {
    let process = elevated(arguments)?;
    let mut code = 0;
    // SAFETY: o processo foi aberto por nós e continua válido.
    unsafe {
        WaitForSingleObject(*process, INFINITE);
        GetExitCodeProcess(*process, &mut code).map_err(|e| collector_error(&e))?;
    }
    Ok(code)
}

/// Como [`run_elevated`], mas não espera o programa terminar.
pub fn start_elevated(arguments: &[&str]) -> Field<()> {
    elevated(arguments).map(drop)
}

/// Argumento entre aspas. Recusa os que poderiam virar mais de um.
fn quoted(text: &str) -> Option<String> {
    let safe = !text.contains('"') && !text.ends_with('\\');
    safe.then(|| format!("\"{text}\""))
}

/// Propriedades de um dispositivo, na janela do próprio Windows.
pub fn show_device_properties(id: &str) -> Field<()> {
    let id = provided(quoted(id))?;
    let parameters = format!("devmgr.dll,DeviceProperties_RunDLL /DeviceID {id}");
    let program = provided(system_file("rundll32.exe"))?;
    execute(&program.to_string_lossy(), &parameters, w!("open"), true).map(drop)
}

pub fn show_device_manager() -> Field<()> {
    let program = provided(system_file("devmgmt.msc"))?;
    execute(&program.to_string_lossy(), "", w!("open"), true).map(drop)
}
