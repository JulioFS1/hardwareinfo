// Sem janela de console na versão distribuída para Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::{
    path::Path,
    process::ExitCode,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use hardware_monitor::{
    app::{logging, state::AppState},
    core::metrics::{DeviceId, metric},
    ui,
};

fn main() -> ExitCode {
    let _log = logging::init();
    tracing::info!(versao = env!("CARGO_PKG_VERSION"), "iniciando");

    let mut args = std::env::args_os().skip(1);
    let result = match args.next() {
        Some(flag) if flag == "--diagnostico" => {
            let path = args.next().unwrap_or_else(|| "diagnostico.json".into());
            export_diagnostics(Path::new(&path))
        }
        _ => ui::run().map_err(|error| error.to_string()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            tracing::error!(error, "encerrado com erro");
            eprintln!("Erro: {error}");
            ExitCode::FAILURE
        }
    }
}

/// `--diagnostico [arquivo]`: grava o relatório de compatibilidade sem abrir
/// a janela, útil quando a interface não inicia.
fn export_diagnostics(path: &Path) -> Result<(), String> {
    let mut state = AppState::new(Arc::new(|| {}));
    // O nome do processador vem de um coletor; se ele falhar, o relatório sai
    // mesmo assim.
    let deadline = Instant::now() + Duration::from_secs(3);
    let identified = |state: &AppState| {
        let brand = state.text(&DeviceId::CPU, metric::CPU_BRAND);
        brand.is_some() || Instant::now() >= deadline
    };
    while !state.probes.is_done() || !identified(&state) {
        thread::sleep(Duration::from_millis(50));
        state.poll();
    }
    let json = serde_json::to_string_pretty(&state.compat_report()).map_err(|e| e.to_string())?;
    std::fs::write(path, json).map_err(|e| e.to_string())
}
