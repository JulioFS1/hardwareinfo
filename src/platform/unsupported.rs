//! Respostas das plataformas ainda sem coleta própria (Fase 7).

use super::{Applied, Commit, FirmwareState};
use crate::core::{
    devices::Device,
    error::CollectorError,
    hardware::{CpuTopology, DriveInfo, Field, GpuInfo},
    telemetry::{
        CpuReadings, DriveActivity, GpuReadings, NetworkAdapter, PowerState, Process,
        ProcessReadings, ThermalZone,
    },
};

fn missing<T>() -> Field<T> {
    let detail = "coleta ainda não implementada nesta plataforma";
    Err(CollectorError::Unsupported(detail.into()))
}

#[cfg(not(target_os = "linux"))]
pub fn cpu_times() -> Field<Vec<super::CpuTimes>> {
    missing()
}
#[cfg(not(target_os = "linux"))]
pub fn list_dir(_: &std::path::Path) -> Field<Vec<crate::core::disk_usage::Entry>> {
    missing()
}
pub fn program_history() -> crate::core::program_history::History {
    Default::default()
}
pub fn pick_folder() -> Field<Option<std::path::PathBuf>> {
    missing()
}
pub fn open_file(_: &str) -> Field<Option<std::path::PathBuf>> {
    missing()
}
pub fn save_file(_: &str, _: &str) -> Field<Option<std::path::PathBuf>> {
    missing()
}
pub fn autostart() -> super::Autostart {
    super::Autostart::Unsupported
}
pub fn set_autostart(_: Option<&str>) -> Field<()> {
    missing()
}

pub fn is_portable() -> bool {
    false
}

pub struct Instance;

pub struct Waiting;

impl Waiting {
    pub fn wait(self) -> Result<Instance, Self> {
        Ok(Instance)
    }
}

pub enum Opening {
    Alone(Instance),
    AlreadyOpen,
    Stuck(Waiting),
}

pub fn single_instance() -> Field<Opening> {
    Ok(Opening::Alone(Instance))
}

pub fn ask_retry(_: &str) -> bool {
    false
}

pub struct Overlay;

impl Overlay {
    pub fn start() -> Field<Self> {
        missing()
    }
    pub fn show(&self, _: crate::core::overlay::Scene) {}
}

pub struct Tray;

impl Tray {
    pub fn start(_: impl Fn() + Send + 'static) -> Field<Self> {
        missing()
    }
    pub fn try_events(&self) -> impl Iterator<Item = super::TrayEvent> {
        std::iter::empty()
    }
    pub fn is_visible(&self) -> bool {
        false
    }
    pub fn set_tip(&self, _: String) {}
    pub fn set_menu(&self, _: super::TrayMenu) {}
    pub fn notify(&self, _: String, _: String, _: bool) {}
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
            cores_watts: missing(),
            dram_watts: missing(),
            performance_limit: missing(),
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

pub struct ProcessSensors;

impl ProcessSensors {
    pub fn open() -> Self {
        Self
    }
    pub fn read(&mut self) -> Field<ProcessReadings> {
        missing()
    }
}

pub struct ThermalSensors;

impl ThermalSensors {
    pub fn open() -> Self {
        Self
    }
    pub fn read(&self) -> Field<Vec<ThermalZone>> {
        missing()
    }
}

pub fn devices() -> Field<Vec<Device>> {
    missing()
}
pub fn disable_device(_: &str, _: bool) -> Field<Applied> {
    missing()
}
pub fn enable_device(_: &str) -> Field<Applied> {
    missing()
}
pub fn eject_device(_: &str) -> Field<Applied> {
    missing()
}
pub fn show_device_properties(_: &str) -> Field<()> {
    missing()
}
pub fn show_device_manager() -> Field<()> {
    missing()
}
pub fn is_elevated() -> bool {
    false
}
pub fn run_elevated(_: &[&str]) -> Field<u32> {
    missing()
}
pub fn start_elevated(_: &[&str]) -> Field<()> {
    missing()
}
pub fn pawnio_version() -> Option<String> {
    None
}

pub struct CoreSensors;

impl CoreSensors {
    pub fn open() -> Field<Self> {
        missing()
    }
    pub fn read(&self) -> Field<crate::core::cpu_sensor::CpuSample> {
        missing()
    }
}

pub fn running_processes() -> Field<Vec<Process>> {
    missing()
}
pub fn is_running(_: &Process) -> bool {
    false
}
pub fn close_windows(_: &[Process]) -> Field<usize> {
    missing()
}
pub fn terminate(_: &Process) -> Field<()> {
    missing()
}

pub struct DeviceWatch;

impl DeviceWatch {
    pub fn open(_: Box<dyn Fn() + Send + Sync>) -> Field<Self> {
        missing()
    }
}
