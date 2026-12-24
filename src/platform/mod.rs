//! Acesso específico de cada sistema operacional.
//!
//! Todo código `unsafe` do projeto fica restrito a este módulo. As funções
//! abaixo são a única porta de entrada para as outras camadas.

mod common;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(not(windows))]
mod unsupported;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "linux")]
use linux as native;
#[cfg(not(windows))]
use unsupported as inventory;
#[cfg(not(any(windows, target_os = "linux")))]
use unsupported as native;
#[cfg(windows)]
use windows::{self as native, self as inventory};

use std::path::{Path, PathBuf};

use crate::core::{
    compat::Probe,
    disk_usage::Entry,
    hardware::{CpuTopology, DriveInfo, Field, GpuInfo},
    telemetry::{NetworkAdapter, PowerState},
};

/// Sensores que mantêm consultas abertas entre as leituras.
pub use inventory::{CpuSensors, DriveSensors, GpuSensors, ProcessSensors, ThermalSensors};

/// Tempo acumulado de um processador lógico desde a inicialização. A unidade
/// depende da plataforma, mas é a mesma nos dois campos.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CpuTimes {
    pub idle: u64,
    pub total: u64,
}

/// Situação do firmware que não consta no SMBIOS.
pub struct FirmwareState {
    pub mode: Field<&'static str>,
    pub secure_boot: Field<bool>,
    pub tpm: Field<&'static str>,
    pub chipset: Field<String>,
}

/// Memória comprometida e seu limite, em bytes.
pub struct Commit {
    pub used: u64,
    pub limit: u64,
}

/// Verificações de compatibilidade aplicáveis a esta plataforma.
pub fn probes() -> Vec<Probe> {
    let mut probes = common::probes();
    #[cfg(windows)]
    probes.extend(windows::probes());
    #[cfg(target_os = "linux")]
    probes.extend(linux::probes());
    probes
}

/// Tempos de cada processador lógico, na ordem do sistema.
pub fn cpu_times() -> Field<Vec<CpuTimes>> {
    native::cpu_times()
}

pub fn cpu_topology() -> Field<CpuTopology> {
    inventory::cpu_topology()
}

pub fn cpu_microcode() -> Field<u32> {
    inventory::cpu_microcode()
}

/// Clock nominal, em MHz, segundo o sistema operacional.
pub fn cpu_nominal_mhz() -> Field<u32> {
    inventory::cpu_nominal_mhz()
}

pub fn memory_commit() -> Field<Commit> {
    inventory::memory_commit()
}

/// Tabela SMBIOS com o cabeçalho esperado por `RawSmbios::parse`.
pub fn smbios() -> Field<Vec<u8>> {
    inventory::smbios()
}

pub fn firmware_state() -> FirmwareState {
    inventory::firmware_state()
}

pub fn gpus() -> Field<Vec<GpuInfo>> {
    inventory::gpus()
}

pub fn drives() -> Field<Vec<DriveInfo>> {
    inventory::drives()
}

pub fn network() -> Field<Vec<NetworkAdapter>> {
    inventory::network()
}

pub fn power_state() -> Field<PowerState> {
    inventory::power_state()
}

/// Conteúdo de uma pasta, sem abrir os arquivos.
pub fn list_dir(path: &Path) -> Field<Vec<Entry>> {
    native::list_dir(path)
}

/// Pede uma pasta ao usuário na janela do sistema. Bloqueia até a resposta;
/// `None` quando ele desiste.
pub fn pick_folder() -> Field<Option<PathBuf>> {
    inventory::pick_folder()
}
