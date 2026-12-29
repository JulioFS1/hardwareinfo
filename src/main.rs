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
    app::{
        logging,
        state::{AppState, MINIMIZED_FLAG},
    },
    core::liveness,
    monitoring::{cpu_helper, device_control},
    platform::{self, Instance, Opening},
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
        Some(flag) if flag == device_control::FLAG => {
            let mut text = || {
                args.next()
                    .and_then(|a| a.into_string().ok())
                    .unwrap_or_default()
            };
            return ExitCode::from(device_control::run_command(&text(), &text()));
        }
        Some(flag) if flag == cpu_helper::FLAG => {
            let mut text = || args.next().and_then(|a| a.into_string().ok());
            let (port, token) = (text().unwrap_or_default(), text().unwrap_or_default());
            cpu_helper::run_command(&port, &token).map_err(|error| error.to_string())
        }
        flag => {
            let Some(_instance) = take_turn() else {
                return ExitCode::SUCCESS;
            };
            open_window(flag.is_some_and(|flag| flag == MINIMIZED_FLAG))
        }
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

/// `None` quando outra cópia já está aberta.
fn take_turn() -> Option<Option<Instance>> {
    const STUCK: &str = "Outra cópia do Hardware Monitor está aberta e não responde.\n\n\
        Abra o Gerenciador de Tarefas, finalize \"Hardware Monitor\" e escolha Repetir.";
    let mut waiting = match platform::single_instance() {
        Ok(Opening::Alone(instance)) => return Some(Some(instance)),
        Ok(Opening::AlreadyOpen) => {
            tracing::info!("outra cópia já está aberta");
            return None;
        }
        Ok(Opening::Stuck(waiting)) => waiting,
        Err(error) => {
            // Melhor abrir sem a garantia do que não abrir.
            tracing::warn!(%error, "sem controle de cópias");
            return Some(None);
        }
    };
    tracing::warn!("outra cópia está aberta e não responde");
    while platform::ask_retry(STUCK) {
        match waiting.wait() {
            Ok(instance) => return Some(Some(instance)),
            Err(still) => waiting = still,
        }
    }
    None
}

/// Uma falha no início dos gráficos muda o modo da tentativa seguinte.
fn open_window(minimized: bool) -> Result<(), String> {
    ui::watch();
    loop {
        let Err(error) = ui::run(minimized) else {
            return Ok(());
        };
        let error = error.to_string();
        tracing::error!(error, "a janela não abriu");
        let text = format!(
            "A janela não pôde ser aberta: {error}\n\n\
             Escolha Repetir para tentar com outro modo gráfico."
        );
        liveness::stage("mostrar o erro ao usuário");
        if !platform::ask_retry(&text) {
            return Err(error);
        }
    }
}

/// `--diagnostico [arquivo]`: grava o relatório de compatibilidade sem abrir
/// a janela, útil quando a interface não inicia.
fn export_diagnostics(path: &Path) -> Result<(), String> {
    let mut state = AppState::new(Arc::new(|| {}));
    // Um coletor travado não impede o relatório de sair.
    let deadline = Instant::now() + Duration::from_secs(15);
    let ready = |state: &AppState| state.collected() || Instant::now() >= deadline;
    while !state.probes.is_done() || !ready(&state) {
        thread::sleep(Duration::from_millis(50));
        state.poll();
    }
    let json = serde_json::to_string_pretty(&state.compat_report()).map_err(|e| e.to_string())?;
    std::fs::write(path, json).map_err(|e| e.to_string())
}
