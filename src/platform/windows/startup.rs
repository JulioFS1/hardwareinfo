//! Início com o Windows, só para este usuário, e instância única.

use std::time::Duration;

use windows::{
    Win32::{
        Foundation::{
            ERROR_ALREADY_EXISTS, GetLastError, HANDLE, LPARAM, WAIT_ABANDONED, WAIT_OBJECT_0,
            WPARAM,
        },
        System::Threading::{CreateMutexW, WaitForSingleObject},
        UI::WindowsAndMessaging::{
            AllowSetForegroundWindow, FindWindowW, GetWindowThreadProcessId, IDRETRY,
            MB_ICONWARNING, MB_RETRYCANCEL, MB_SETFOREGROUND, MessageBoxW, SMTO_ABORTIFHUNG,
            SendMessageTimeoutW,
        },
    },
    core::{HSTRING, Owned, w},
};
use windows_registry::CURRENT_USER;

use super::tray::{CLASS, QUITTING, SHOWN, WM_SECOND_INSTANCE, version};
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

/// Situação de outra cópia do aplicativo.
pub enum Opening {
    /// Esta é a única.
    Alone(Instance),
    /// A outra foi trazida para a frente.
    AlreadyOpen,
    /// A outra existe e não responde.
    Stuck(Waiting),
}

/// Lugar na fila para quando a outra cópia terminar.
pub struct Waiting(Owned<HANDLE>);

impl Waiting {
    /// Falha se a outra cópia não terminou no prazo.
    pub fn wait(self) -> Result<Instance, Self> {
        const PATIENCE: u32 = 10_000;
        // SAFETY: o mutex pertence a `self`.
        let waited = unsafe { WaitForSingleObject(*self.0, PATIENCE) };
        if waited == WAIT_OBJECT_0 || waited == WAIT_ABANDONED {
            Ok(Instance(self.0))
        } else {
            Err(self)
        }
    }
}

/// Uma cópia de outra versão é encerrada, para a mais nova poder abrir.
pub fn single_instance() -> Field<Opening> {
    // SAFETY: o mutex criado passa a pertencer a `Owned`, que o fecha.
    let (mutex, exists) = unsafe {
        let mutex = CreateMutexW(None, true, w!(r"Local\HardwareMonitor"));
        let exists = GetLastError() == ERROR_ALREADY_EXISTS;
        (Owned::new(mutex.map_err(|e| failed(&e))?), exists)
    };
    if !exists {
        return Ok(Opening::Alone(Instance(mutex)));
    }
    let waiting = Waiting(mutex);
    Ok(match greet() {
        SHOWN => Opening::AlreadyOpen,
        QUITTING => waiting.wait().map_or_else(Opening::Stuck, Opening::Alone),
        _ => Opening::Stuck(waiting),
    })
}

/// Avisa a outra cópia e devolve a resposta dela, ou zero.
fn greet() -> usize {
    /// A outra pode ter acabado de abrir e ainda não ter a janela da bandeja.
    const ATTEMPTS: u32 = 40;
    const PAUSE: Duration = Duration::from_millis(250);
    for _ in 0..ATTEMPTS {
        // SAFETY: a janela encontrada pode deixar de existir, e a mensagem então
        // só falha.
        unsafe {
            if let Ok(window) = FindWindowW(CLASS, None) {
                let (mut answer, mut process) = (0, 0);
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
                return answer;
            }
        }
        std::thread::sleep(PAUSE);
    }
    0
}

/// Oferece tentar de novo, em uma janela do próprio Windows, que não depende da
/// interface.
pub fn ask_retry(text: &str) -> bool {
    let text = HSTRING::from(text);
    let style = MB_RETRYCANCEL | MB_ICONWARNING | MB_SETFOREGROUND;
    // SAFETY: os textos vivem durante a chamada.
    unsafe { MessageBoxW(None, &text, w!("Hardware Monitor"), style) == IDRETRY }
}
