//! Respostas das plataformas ainda sem coleta própria (Fase 7).

use super::{Commit, FirmwareState};
use crate::core::{
    error::CollectorError,
    hardware::{CpuTopology, DriveInfo, Field, GpuInfo},
};

fn missing<T>() -> Field<T> {
    let detail = "coleta ainda não implementada nesta plataforma";
    Err(CollectorError::Unsupported(detail.into()))
}

#[cfg(not(target_os = "linux"))]
pub fn cpu_times() -> Field<Vec<super::CpuTimes>> {
    missing()
}
pub fn cpu_topology() -> Field<CpuTopology> {
    missing()
}
pub fn cpu_microcode() -> Field<u32> {
    missing()
}
pub fn cpu_nominal_mhz() -> Field<u32> {
    missing()
}
pub fn memory_commit() -> Field<Commit> {
    missing()
}
pub fn smbios() -> Field<Vec<u8>> {
    missing()
}
pub fn gpus() -> Field<Vec<GpuInfo>> {
    missing()
}
pub fn drives() -> Field<Vec<DriveInfo>> {
    missing()
}
pub fn firmware_state() -> FirmwareState {
    FirmwareState {
        mode: missing(),
        secure_boot: missing(),
        tpm: missing(),
        chipset: missing(),
    }
}
