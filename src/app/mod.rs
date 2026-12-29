//! Estado do aplicativo, independente da biblioteca gráfica.

pub mod alerts;
pub mod benchmarks;
pub mod closing;
pub mod devices;
pub mod disk_usage;
pub mod energy;
pub mod exports;
pub mod file_list;
pub mod fingerprints;
pub mod format;
pub mod labels;
pub mod logging;
pub mod navigation;
pub mod opening;
pub mod overlay;
pub mod past;
pub mod ranking;
pub mod report;
pub mod sensors;
pub mod settings;
pub mod state;
pub mod watch;

use std::path::PathBuf;

/// Pastas do aplicativo no perfil do usuário, ou `None` sem perfil acessível.
pub fn data_dir() -> Option<PathBuf> {
    let dirs = directories::ProjectDirs::from("", "", "HardwareMonitor")?;
    Some(dirs.data_local_dir().to_owned())
}
