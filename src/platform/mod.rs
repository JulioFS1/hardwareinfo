//! Acesso específico de cada sistema operacional.
//!
//! Todo código `unsafe` do projeto fica restrito a este módulo. As funções
//! abaixo são a única porta de entrada para as outras camadas.

mod common;
mod direct_file;
#[cfg(target_os = "linux")]
mod linux;
pub mod local_http;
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
    devices::Device,
    disk_usage::Entry,
    hardware::{CpuTopology, DriveInfo, Field, GpuInfo},
    program_history::History,
    telemetry::{NetworkAdapter, PowerState, Process},
};

pub use direct_file::DirectFile;
/// Sensores que mantêm consultas abertas entre as leituras.
pub use inventory::{
    CoreSensors, CpuSensors, DeviceWatch, DriveSensors, GpuSensors, Instance, Opening, Overlay,
    ProcessSensors, ThermalSensors, Tray, Waiting, ask_retry, single_instance,
};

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

/// Resultado de uma mudança que o sistema aceitou.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Applied {
    Done,
    /// Só termina quando o computador reiniciar.
    NeedsRestart,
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

/// Se o computador funciona com bateria, sem chegar ao driver dela.
pub fn is_portable() -> bool {
    inventory::is_portable()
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

/// Se o aplicativo abre junto com o Windows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Autostart {
    On {
        command: String,
    },
    Off,
    /// Ligado aqui, mas desligado pelo usuário no Gerenciador de Tarefas.
    BlockedByUser,
    Unsupported,
}

/// O que o menu da bandeja precisa saber.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TrayMenu {
    pub paused: bool,
    pub overlay: bool,
}

/// Escolha feita no ícone da bandeja.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayEvent {
    Open,
    TogglePause,
    ToggleOverlay,
    Quit,
}

pub fn autostart() -> Autostart {
    inventory::autostart()
}

/// Liga com o comando dado ou desliga com `None`.
pub fn set_autostart(command: Option<&str>) -> Field<()> {
    inventory::set_autostart(command)
}

/// Conteúdo de uma pasta, sem abrir os arquivos.
pub fn list_dir(path: &Path) -> Field<Vec<Entry>> {
    native::list_dir(path)
}

/// Instalações e execuções de programas que o sistema registrou.
pub fn program_history() -> History {
    inventory::program_history()
}

/// Pede uma pasta ao usuário na janela do sistema. Bloqueia até a resposta;
/// `None` quando ele desiste.
pub fn pick_folder() -> Field<Option<PathBuf>> {
    inventory::pick_folder()
}

/// Como [`pick_folder`], para abrir um arquivo com a extensão dada.
pub fn open_file(extension: &str) -> Field<Option<PathBuf>> {
    inventory::open_file(extension)
}

/// Como [`pick_folder`], para escolher onde gravar. O sistema confirma antes de
/// substituir um arquivo.
pub fn save_file(name: &str, extension: &str) -> Field<Option<PathBuf>> {
    inventory::save_file(name, extension)
}

/// Dispositivos presentes e os que já estiveram neste computador.
pub fn devices() -> Field<Vec<Device>> {
    inventory::devices()
}

/// Exige administrador. Sem `persist`, vale até o computador reiniciar.
pub fn disable_device(id: &str, persist: bool) -> Field<Applied> {
    inventory::disable_device(id, persist)
}

/// Exige administrador.
pub fn enable_device(id: &str) -> Field<Applied> {
    inventory::enable_device(id)
}

/// Remoção segura.
pub fn eject_device(id: &str) -> Field<Applied> {
    inventory::eject_device(id)
}

/// Propriedades de um dispositivo, na janela do próprio sistema.
pub fn show_device_properties(id: &str) -> Field<()> {
    inventory::show_device_properties(id)
}

pub fn show_device_manager() -> Field<()> {
    inventory::show_device_manager()
}

pub fn is_elevated() -> bool {
    inventory::is_elevated()
}

/// Executa este programa como administrador, com a autorização do usuário, e
/// devolve o código de saída.
pub fn run_elevated(arguments: &[&str]) -> Field<u32> {
    inventory::run_elevated(arguments)
}

/// Como [`run_elevated`], mas não espera o programa terminar.
pub fn start_elevated(arguments: &[&str]) -> Field<()> {
    inventory::start_elevated(arguments)
}

/// Versão do driver PawnIO instalado, se houver.
pub fn pawnio_version() -> Option<String> {
    inventory::pawnio_version()
}

pub fn running_processes() -> Field<Vec<Process>> {
    inventory::running_processes()
}

pub fn is_running(process: &Process) -> bool {
    inventory::is_running(process)
}

/// Pede às janelas dos processos que se fechem. Devolve quantas receberam o
/// pedido.
pub fn close_windows(processes: &[Process]) -> Field<usize> {
    inventory::close_windows(processes)
}

/// Encerra o processo sem que ele possa salvar nada.
pub fn terminate(process: &Process) -> Field<()> {
    inventory::terminate(process)
}
