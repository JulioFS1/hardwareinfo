//! Respostas das plataformas ainda sem coleta própria (Fase 7).

use super::{Commit, FirmwareState};
use crate::core::{
    error::CollectorError,
    hardware::{CpuTopology, DriveInfo, Field, GpuInfo},
    telemetry::{CpuReadings, DriveActivity, GpuReadings, NetworkAdapter, PowerState},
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
pub fn network() -> Field<Vec<NetworkAdapter>> {
    missing()
}
pub fn power_state() -> Field<PowerState> {
    missing()
}

pub struct CpuSensors;

impl CpuSensors {
    pub fn open() -> Self {
        Self
    }
    pub fn read(&self) -> CpuReadings {
        CpuReadings {
            clocks: missing(),
            package_watts: missing(),
        }
    }
}

pub struct GpuSensors;

impl GpuSensors {
    pub fn open() -> Self {
        Self
    }
    pub fn read(&self) -> Field<Vec<GpuReadings>> {
        missing()
    }
}

pub struct DriveSensors;

impl DriveSensors {
    pub fn open() -> Self {
        Self
    }
    pub fn read(&self) -> Field<Vec<DriveActivity>> {
        missing()
    }
}
