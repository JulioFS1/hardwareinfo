//! Preferências. Cada mudança é aplicada e gravada na hora.

use chrono::{DateTime, Local};
use eframe::egui::{DragValue, RichText, Ui};

use super::{
    theme::palette,
    widgets::{GAP, Level, choices, dialog, dialog_buttons, panel, setting_row, status_row},
};
use crate::{
    app::{
        format,
        settings::{
            ARCHIVE_CHOICES, ExternalSensors, HISTORY_CHOICES, INTERVAL_CHOICES, SCALE_CHOICES,
            Settings, ThemeChoice,
        },
        state::AppState,
    },
    collectors::SensorSource,
    core::metrics::{Outcome, Source},
    platform::Autostart,
};

pub fn show(ui: &mut Ui, state: &mut AppState) {
    ui.spacing_mut().item_spacing.y = GAP;
    let mut settings = state.settings.clone();
    panel(ui, "Interface", |ui| {
        setting_row(ui, "Tema", |ui| {
            let options = [
                (ThemeChoice::Light, "Claro".into()),
                (ThemeChoice::Dark, "Escuro".into()),
            ];
            choices(ui, "tema", &mut settings.theme, options);
        });
        setting_row(ui, "Escala", |ui| {
            let options = SCALE_CHOICES.map(|s| (s, format!("{:.0}%", s * 100.0)));
            choices(ui, "escala", &mut settings.scale, options);
        });
    });
    panel(ui, "Monitoramento", |ui| {
        setting_row(ui, "Histórico em memória", |ui| {
            let options = HISTORY_CHOICES.map(|m| (m, format!("{m} min")));
            choices(ui, "historico", &mut settings.history_minutes, options);
        });
        setting_row(ui, "Histórico em disco", |ui| {
            let label = |days| match days {
                0 => "Desligado".into(),
                365 => "1 ano".into(),
                days => format!("{days} dias"),
            };
            let options = ARCHIVE_CHOICES.map(|days| (days, label(days)));
            choices(ui, "disco", &mut settings.archive_days, options);
            archive(ui, state);
        });
        let collectors: Vec<_> = state.collectors().map(|(info, _)| info).collect();
        for info in collectors {
            let Some(before) = state.interval(info).map(|i| i.as_secs()) else {
                continue;
            };
            setting_row(ui, &format!("Intervalo: {}", info.name), |ui| {
                let mut seconds = before;
                let minimum = info.min_interval.as_secs();
                let options = INTERVAL_CHOICES
                    .into_iter()
                    .filter(|s| *s >= minimum)
                    .map(|s| (s, format!("{s} s")));
                choices(ui, info.id, &mut seconds, options);
                if seconds != before {
                    settings.intervals.insert(info.id.into(), seconds);
                }
            });
        }
    });
    panel(ui, "Sensores internos", |ui| {
        external(ui, state, &mut settings.external);
    });
    if state.autostart != Autostart::Unsupported {
        panel(ui, "Windows", |ui| windows(ui, state, &mut settings));
    }
    let version = concat!("Hardware Monitor ", env!("CARGO_PKG_VERSION"));
    ui.label(RichText::new(version).small().color(palette(ui).muted));
    state.update_settings(settings);
}

fn archive(ui: &mut Ui, state: &mut AppState) {
    if let Some(error) = &state.archive_error {
        ui.label(RichText::new(error).color(palette(ui).muted));
        return;
    }
    if state.archive.is_none() {
        return;
    }
    let size = format::bytes(state.archive_size.bytes as f64);
    let oldest = state.archive_size.oldest;
    let oldest = oldest.and_then(|at| DateTime::from_timestamp(at, 0));
    let since = oldest.map_or(String::new(), |at| {
        format!(", desde {}", at.with_timezone(&Local).format("%d/%m/%Y"))
    });
    ui.label(RichText::new(format!("{size}{since}")).color(palette(ui).muted));
    let button = ui.button("Apagar histórico");
    let button = button.on_hover_text("Apaga os gráficos e as ocorrências guardados");
    let asking = button.id.with("confirmar");
    let mut is_asking = ui.data(|data| data.get_temp(asking)).unwrap_or(false);
    if button.clicked() {
        is_asking = true;
    }
    if is_asking {
        let closed = dialog(ui, "Apagar o histórico guardado?", 420.0, |ui| {
            ui.label("Os gráficos de períodos anteriores e as ocorrências de alertas não poderão ser recuperados. As regras de alerta continuam.");
            dialog_buttons(ui, |ui| {
                if ui.button("Apagar").clicked() {
                    state.clear_archive();
                    is_asking = false;
                }
                if ui.button("Cancelar").clicked() {
                    is_asking = false;
                }
            });
        });
        is_asking &= !closed;
    }
    ui.data_mut(|data| data.insert_temp(asking, is_asking));
}

/// O Windows só mostra estes sensores a um driver de kernel.
fn external(ui: &mut Ui, state: &mut AppState, external: &mut ExternalSensors) {
    let muted = palette(ui).muted;
    let before = external.source;
    setting_row(ui, "Temperatura da CPU", |ui| {
        let options = [
            (SensorSource::Off, "Não ler"),
            (SensorSource::PawnIo, "PawnIO"),
            (SensorSource::LibreHardwareMonitor, "LibreHardwareMonitor"),
        ];
        let options = options.map(|(source, label)| (source, label.to_owned()));
        choices(ui, "externo", &mut external.source, options);
    });
    if external.source == SensorSource::LibreHardwareMonitor {
        setting_row(ui, "Porta", |ui| {
            let port = DragValue::new(&mut external.port).range(1..=u16::MAX);
            ui.add(port.update_while_editing(false));
            let hint = "A do programa é 8085, se ninguém mudou.";
            ui.label(RichText::new(hint).color(muted));
        });
    }
    let wanted = match external.source {
        SensorSource::Off => None,
        SensorSource::PawnIo => Some(Source::PawnIo),
        SensorSource::LibreHardwareMonitor => Some(Source::LibreHardwareMonitor),
    };
    if let Some(source) = wanted.filter(|_| external.source == before) {
        let (level, title, detail) = external_status(state, source);
        status_row(ui, level, title, "", &detail);
        let can_retry = source == Source::PawnIo && level == Level::Warning;
        if can_retry && ui.button("Tentar de novo").clicked() {
            state.retry_sensors();
        }
    }
    let steps = match external.source {
        SensorSource::Off => {
            "O Windows não mostra a temperatura da CPU a um programa comum. O PawnIO é um driver assinado, que você instala uma vez. O LibreHardwareMonitor é um programa que precisa ficar aberto e lê também a placa-mãe."
        }
        SensorSource::PawnIo => {
            "Instale o PawnIO 2.2.0 ou mais novo, de pawnio.eu. O Windows pede a sua autorização cada vez que o Hardware Monitor abre, para um auxiliar que só lê os sensores. Alguns anticheats bloqueiam versões antigas do PawnIO."
        }
        SensorSource::LibreHardwareMonitor => {
            "Abra o LibreHardwareMonitor como administrador e ligue Options > Remote Web Server > Run. Ele é um programa à parte, gratuito, e instala o PawnIO. O Hardware Monitor só consulta o endereço 127.0.0.1, neste computador."
        }
    };
    ui.label(RichText::new(steps).color(muted));
}

fn external_status(state: &AppState, source: Source) -> (Level, &'static str, String) {
    let samples = state.store.snapshot().into_iter();
    let samples: Vec<_> = samples.filter(|sample| sample.source == source).collect();
    let count = samples.iter().filter(|s| s.number().is_some()).count();
    if count > 0 {
        return (Level::Ok, "Lendo", format!("{count} leituras"));
    }
    match samples.first().map(|sample| sample.outcome()) {
        Some(Outcome::Missing { detail, .. }) => (Level::Warning, "Sem leitura", detail.clone()),
        _ if source == Source::PawnIo => {
            let detail = "Aguardando a sua autorização no Windows";
            (Level::Neutral, "Iniciando", detail.into())
        }
        _ => (Level::Neutral, "Consultando", String::new()),
    }
}

fn windows(ui: &mut Ui, state: &mut AppState, settings: &mut Settings) {
    let answers = || [(false, "Não".to_owned()), (true, "Sim".to_owned())];
    setting_row(ui, "Abrir com o Windows", |ui| {
        let before = matches!(state.autostart, Autostart::On { .. });
        let mut on = before;
        choices(ui, "inicio", &mut on, answers());
        if on != before {
            state.set_autostart(on);
        }
        let note = if state.autostart == Autostart::BlockedByUser {
            "Desligado no Gerenciador de Tarefas, em Aplicativos de inicialização."
        } else {
            "Começa só com o ícone na bandeja."
        };
        ui.label(RichText::new(note).color(palette(ui).muted));
    });
    setting_row(ui, "Ao fechar a janela", |ui| {
        let options = [
            (false, "Encerrar".to_owned()),
            (true, "Continuar na bandeja".to_owned()),
        ];
        choices(ui, "fechar", &mut settings.keep_in_tray, options);
    });
}
