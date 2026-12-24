//! Privilégios, memória comprometida e energia.

use windows::Win32::{
    Foundation::{CloseHandle, HANDLE},
    Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation},
    System::{
        Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS},
        ProcessStatus::{GetPerformanceInfo, PERFORMANCE_INFORMATION},
        Threading::{GetCurrentProcess, OpenProcessToken},
    },
};

use super::{collector_error, failure};
use crate::{
    core::{compat::ProbeResult, hardware::Field},
    platform::Commit,
};

fn read_elevation() -> windows::core::Result<bool> {
    // SAFETY: `elevation` tem o tamanho informado e o token é fechado sempre.
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token)?;
        let mut elevation = TOKEN_ELEVATION::default();
        let mut returned = 0;
        let result = GetTokenInformation(
            token,
            TokenElevation,
            Some((&raw mut elevation).cast()),
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut returned,
        );
        let _ = CloseHandle(token);
        result.map(|()| elevation.TokenIsElevated != 0)
    }
}

/// Se este processo já tem direitos de administrador.
pub fn is_elevated() -> bool {
    read_elevation().unwrap_or(false)
}

pub fn privileges() -> ProbeResult {
    match read_elevation() {
        Ok(true) => ProbeResult::ok("executando como administrador"),
        Ok(false) => ProbeResult::ok("usuário comum, como esperado"),
        Err(error) => failure(&error),
    }
}

/// Memória comprometida e limite atual, incluindo o arquivo de paginação.
pub fn memory_commit() -> Field<Commit> {
    let mut info = PERFORMANCE_INFORMATION::default();
    let size = size_of::<PERFORMANCE_INFORMATION>() as u32;
    // SAFETY: estrutura de saída válida, com o tamanho correto.
    unsafe { GetPerformanceInfo(&mut info, size) }.map_err(|e| collector_error(&e))?;
    let bytes = |pages: usize| (pages as u64).saturating_mul(info.PageSize as u64);
    Ok(Commit {
        used: bytes(info.CommitTotal),
        limit: bytes(info.CommitLimit),
    })
}

pub fn power() -> ProbeResult {
    const NO_BATTERY: u8 = 128;
    const UNKNOWN: u8 = 255;
    let mut status = SYSTEM_POWER_STATUS::default();
    // SAFETY: ponteiro válido para a estrutura de saída.
    if let Err(error) = unsafe { GetSystemPowerStatus(&mut status) } {
        return failure(&error);
    }
    match (status.BatteryFlag, status.BatteryLifePercent) {
        (UNKNOWN, _) => ProbeResult::partial("estado da bateria desconhecido"),
        (flag, _) if flag & NO_BATTERY != 0 => ProbeResult::ok("sem bateria (desktop)"),
        (_, UNKNOWN) => ProbeResult::partial("bateria presente, carga desconhecida"),
        (_, percent) => ProbeResult::ok(format!("bateria presente, {percent}% de carga")),
    }
}
