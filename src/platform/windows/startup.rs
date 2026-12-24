//! Início com o Windows, só para este usuário, e instância única.

use windows::{
    Win32::{
        Foundation::{
            ERROR_ALREADY_EXISTS, GetLastError, HANDLE, LPARAM, WAIT_ABANDONED, WAIT_OBJECT_0,
            WPARAM,
        },
        System::Threading::{CreateMutexW, WaitForSingleObject},
        UI::WindowsAndMessaging::{
            AllowSetForegroundWindow, FindWindowW, GetWindowThreadProcessId, SMTO_ABORTIFHUNG,
            SendMessageTimeoutW,
        },
    },
    core::{Owned, w},
};
use windows_registry::CURRENT_USER;

use super::tray::{CLASS, QUITTING, WM_SECOND_INSTANCE, version};
use crate::{
    core::{error::CollectorError, hardware::Field},
    platform::Autostart,
};

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
/// Onde o Gerenciador de Tarefas guarda o que o usuário desligou por lá.
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
const NAME: &str = "HardwareMonitor";

fn failed(error: &impl std::fmt::Display) -> CollectorError {
    CollectorError::Query(error.to_string())
}

pub fn autostart() -> Autostart {
    let command = CURRENT_USER.open(RUN).and_then(|key| key.get_string(NAME));
    let Ok(command) = command else {
        return Autostart::Off;
    };
    let approved = CURRENT_USER
        .open(APPROVED)
        .and_then(|key| key.get_value(NAME));
    // O primeiro byte é ímpar quando a entrada está desligada.
    if approved.is_ok_and(|value| value.first().is_some_and(|flag| flag % 2 == 1)) {
        return Autostart::BlockedByUser;
    }
    Autostart::On { command }
}

pub fn set_autostart(command: Option<&str>) -> Field<()> {
    let key = CURRENT_USER.create(RUN).map_err(|e| failed(&e))?;
    match command {
        Some(command) => key.set_string(NAME, command).map_err(|e| failed(&e)),
        None if key.get_string(NAME).is_err() => Ok(()),
        None => key.remove_value(NAME).map_err(|e| failed(&e)),
    }
}

/// Garante uma só cópia aberta. Liberada quando sai de escopo.
pub struct Instance(#[allow(dead_code, reason = "vale enquanto existir")] Owned<HANDLE>);

/// `None` quando outra cópia já está aberta e foi trazida para a frente. Uma
/// cópia de outra versão é encerrada, para a mais nova poder abrir.
pub fn single_instance() -> Option<Instance> {
    const PATIENCE: u32 = 10_000;
    // SAFETY: o mutex criado passa a pertencer a `Owned`, que o fecha. A janela
    // encontrada pode deixar de existir, e a mensagem então só falha.
    unsafe {
        let mutex = CreateMutexW(None, true, w!(r"Local\HardwareMonitor"));
        let exists = GetLastError() == ERROR_ALREADY_EXISTS;
        let instance = Instance(Owned::new(mutex.ok()?));
        if !exists {
            return Some(instance);
        }
        let mut answer = 0;
        if let Ok(window) = FindWindowW(CLASS, None) {
            let mut process = 0;
            GetWindowThreadProcessId(window, Some(&mut process));
            let _ = AllowSetForegroundWindow(process);
            SendMessageTimeoutW(
                window,
                WM_SECOND_INSTANCE,
                WPARAM(version()),
                LPARAM(0),
                SMTO_ABORTIFHUNG,
                5_000,
                Some(&mut answer),
            );
        }
        if answer != QUITTING {
            return None;
        }
        let waited = WaitForSingleObject(*instance.0, PATIENCE);
        (waited == WAIT_OBJECT_0 || waited == WAIT_ABANDONED).then_some(instance)
    }
}
