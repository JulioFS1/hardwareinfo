//! Privilégios, dispositivos e energia.

use windows::{
    Win32::{
        Devices::DeviceAndDriverInstallation::{
            CM_GETIDLIST_FILTER_PRESENT, CM_Get_Device_ID_List_SizeW, CM_Get_Device_ID_ListW,
            CR_SUCCESS,
        },
        Foundation::{CloseHandle, HANDLE},
        Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation},
        System::{
            Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS},
            Threading::{GetCurrentProcess, OpenProcessToken},
        },
    },
    core::PCWSTR,
};

use super::failure;
use crate::core::compat::ProbeResult;

fn is_elevated() -> windows::core::Result<bool> {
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

pub fn privileges() -> ProbeResult {
    match is_elevated() {
        Ok(true) => ProbeResult::ok("executando como administrador"),
        Ok(false) => ProbeResult::ok("usuário comum, como esperado"),
        Err(error) => failure(&error),
    }
}

/// Conta os identificadores de dispositivos aceitos pelo filtro.
fn count_devices(flags: u32) -> Result<usize, u32> {
    // SAFETY: o buffer tem o tamanho pedido pela própria API.
    unsafe {
        let mut length = 0;
        let code = CM_Get_Device_ID_List_SizeW(&mut length, PCWSTR::null(), flags);
        if code != CR_SUCCESS {
            return Err(code.0);
        }
        let mut buffer = vec![0u16; length as usize];
        let code = CM_Get_Device_ID_ListW(PCWSTR::null(), &mut buffer, flags);
        if code != CR_SUCCESS {
            return Err(code.0);
        }
        // Lista de textos terminados em zero, encerrada por um texto vazio.
        Ok(buffer
            .split(|&c| c == 0)
            .filter(|id| !id.is_empty())
            .count())
    }
}

pub fn devices() -> ProbeResult {
    match (count_devices(CM_GETIDLIST_FILTER_PRESENT), count_devices(0)) {
        (Ok(0), _) => ProbeResult::error("o Windows não listou nenhum dispositivo"),
        (Ok(present), Ok(all)) => ProbeResult::ok(format!(
            "{present} dispositivos presentes, {} registrados e ausentes",
            all.saturating_sub(present)
        )),
        (Ok(present), Err(_)) => {
            ProbeResult::partial(format!("{present} presentes; ausentes não listados"))
        }
        (Err(code), _) => ProbeResult::error(format!("código CONFIGRET {code}")),
    }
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
