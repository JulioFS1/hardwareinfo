//! Log técnico em arquivo, com rotação diária.
//!
//! Os coletores registram estados e erros, nunca leituras nem identificadores.

use std::path::PathBuf;

use tracing_appender::{
    non_blocking::WorkerGuard,
    rolling::{RollingFileAppender, Rotation},
};
use tracing_subscriber::EnvFilter;

const FILES_KEPT: usize = 7;

pub fn directory() -> Option<PathBuf> {
    super::data_dir().map(|dir| dir.join("logs"))
}

/// O retorno precisa viver até o fim do programa, para gravar o que resta. Sem
/// pasta gravável, o aplicativo segue sem log.
pub fn init() -> Option<WorkerGuard> {
    let directory = directory()?;
    std::fs::create_dir_all(&directory).ok()?;
    let appender = RollingFileAppender::builder()
        .rotation(Rotation::DAILY)
        .filename_prefix("hardware-monitor")
        .filename_suffix("log")
        .max_log_files(FILES_KEPT)
        .build(directory)
        .ok()?;
    let (writer, guard) = tracing_appender::non_blocking(appender);
    let filter = EnvFilter::try_from_env("HARDWARE_MONITOR_LOG")
        .unwrap_or_else(|_| EnvFilter::new("warn,hardware_monitor=info"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_ansi(false)
        .with_writer(writer)
        .try_init()
        .ok()?;
    Some(guard)
}
