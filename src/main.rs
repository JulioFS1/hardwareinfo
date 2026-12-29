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
        self, logging,
        state::{AppState, MINIMIZED_FLAG},
    },
    core::{liveness, trial},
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
            start_safe_mode(false);
            let result = export_diagnostics(Path::new(&path));
            trial::finish();
            result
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
            start_safe_mode(flag.as_deref().is_some_and(|flag| flag == SAFE_FLAG));
            let result = open_window(flag.is_some_and(|flag| flag == MINIMIZED_FLAG));
            trial::finish();
            result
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

/// Abre em modo seguro mesmo em um computador sem bateria.
const SAFE_FLAG: &str = "--modo-seguro";

/// Só os notebooks precisam: neles as placas de vídeo dormem e acordam, e o
/// firmware responde por mais sensores.
fn start_safe_mode(forced: bool) {
    if forced || platform::is_portable() {
        trial::start(app::data_dir().map(|folder| folder.join("leituras.json")));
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
    const LIMIT: Duration = Duration::from_secs(15);
    let mut state = AppState::new(Arc::new(|| {}));
    // Um coletor travado não impede o relatório de sair.
    let mut deadline = Instant::now() + LIMIT;

    while !state.probes.is_done() || !(state.collected() || Instant::now() >= deadline) {
        // No modo seguro, elas são consultadas uma por vez.
        if trial::is_busy() {
            deadline = Instant::now() + LIMIT;
        }
        thread::sleep(Duration::from_millis(50));
        state.poll();
    }
    let json = serde_json::to_string_pretty(&state.compat_report()).map_err(|e| e.to_string())?;
    std::fs::write(path, json).map_err(|e| e.to_string())
}
