//! Encerramento de processos a pedido do usuário.

use windows::{
    Win32::{
        Foundation::{FILETIME, HANDLE, HWND, LPARAM, WAIT_OBJECT_0, WPARAM},
        System::Threading::{
            GetProcessTimes, IsProcessCritical, OpenProcess, PROCESS_ACCESS_RIGHTS,
            PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
            TerminateProcess, WaitForSingleObject,
        },
        UI::WindowsAndMessaging::{
            EnumWindows, GetWindowThreadProcessId, IsWindowVisible, PostMessageW, WM_CLOSE,
        },
    },
    core::{BOOL, Owned},
};

use super::{collector_error, processes::ProcessList};
use crate::core::{error::CollectorError, hardware::Field, telemetry::Process};

pub fn running_processes() -> Field<Vec<Process>> {
    ProcessList::new().read()
}

/// Abre o processo só se ele ainda for o mesmo: o Windows reaproveita números.
/// `None` quando ele já terminou.
fn open(process: &Process, access: PROCESS_ACCESS_RIGHTS) -> Field<Option<Owned<HANDLE>>> {
    const INVALID_PARAMETER: u32 = 0x8007_0057;
    let access = access | PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE;
    // SAFETY: o processo aberto passa a pertencer a `Owned`, que o fecha.
    let handle = match unsafe { OpenProcess(access, false, process.id) } {
        Ok(handle) => unsafe { Owned::new(handle) },
        Err(error) if error.code().0.cast_unsigned() == INVALID_PARAMETER => return Ok(None),
        Err(error) => return Err(collector_error(&error)),
    };
    let mut times = [FILETIME::default(); 4];
    let [created, exited, kernel, user] = &mut times;
    // SAFETY: ponteiros válidos durante a chamada.
    unsafe { GetProcessTimes(*handle, created, exited, kernel, user) }
        .map_err(|e| collector_error(&e))?;
    let created = i64::from(created.dwHighDateTime) << 32 | i64::from(created.dwLowDateTime);
    Ok((created == process.created && !has_exited(&handle)).then_some(handle))
}

fn has_exited(handle: &Owned<HANDLE>) -> bool {
    // SAFETY: o processo está aberto com permissão de espera.
    unsafe { WaitForSingleObject(**handle, 0) == WAIT_OBJECT_0 }
}

pub fn is_running(process: &Process) -> bool {
    // Sem permissão para abrir, ele existe.
    !matches!(open(process, PROCESS_ACCESS_RIGHTS(0)), Ok(None))
}

/// Pede às janelas dos processos que se fechem, como o botão X faria. Devolve
/// quantas receberam o pedido.
pub fn close_windows(processes: &[Process]) -> Field<usize> {
    struct Search {
        ids: Vec<u32>,
        windows: Vec<HWND>,
    }
    unsafe extern "system" fn visit(window: HWND, search: LPARAM) -> BOOL {
        // SAFETY: `search` aponta para a variável de `close_windows`, viva
        // durante toda a enumeração.
        unsafe {
            let search = &mut *(search.0 as *mut Search);
            let mut id = 0;
            GetWindowThreadProcessId(window, Some(&mut id));
            if search.ids.contains(&id) && IsWindowVisible(window).as_bool() {
                search.windows.push(window);
            }
        }
        true.into()
    }
    let mut search = Search {
        ids: processes
            .iter()
            .filter(|p| is_running(p))
            .map(|p| p.id)
            .collect(),
        windows: Vec::new(),
    };
    // SAFETY: a função termina antes de `search` sair de escopo.
    unsafe { EnumWindows(Some(visit), LPARAM(&raw mut search as isize)) }
        .map_err(|e| collector_error(&e))?;
    let mut sent = 0;
    let mut refused = None;
    for window in search.windows {
        // SAFETY: a mensagem não leva ponteiros. Uma janela já fechada só
        // devolve erro.
        match unsafe { PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0)) } {
            Ok(()) => sent += 1,
            Err(error) => refused = Some(collector_error(&error)),
        }
    }
    match refused {
        Some(error) if sent == 0 => Err(error),
        _ => Ok(sent),
    }
}

/// Encerra o processo sem que ele possa salvar nada.
pub fn terminate(process: &Process) -> Field<()> {
    let Some(handle) = open(process, PROCESS_TERMINATE)? else {
        return Ok(());
    };
    let mut critical = BOOL::default();
    // SAFETY: o processo está aberto com as permissões pedidas acima.
    unsafe {
        IsProcessCritical(*handle, &mut critical).map_err(|e| collector_error(&e))?;
        if critical.as_bool() {
            let detail = "o Windows para de funcionar sem este processo";
            return Err(CollectorError::Unsupported(detail.into()));
        }
        TerminateProcess(*handle, 1).map_err(|e| collector_error(&e))
    }
}
