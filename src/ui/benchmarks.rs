//! Testes de desempenho, com o resultado anterior ao lado.

use chrono::Local;
use eframe::egui::{Align2, RichText, Sense, Ui, pos2, vec2};

use super::{
    theme::{self, palette},
    widgets::{GAP, Level, copy_on_click, divider, panel, status_row, toggle},
};
use crate::{
    app::{
        benchmarks::{self, Volume},
        format,
        state::AppState,
    },
    core::benchmark::{Run, Suite},
    monitoring::benchmark::Plan,
};

/// Diferenças menores do que isto são normais entre duas execuções.
const NOISE: f64 = 3.0;

pub fn show(ui: &mut Ui, state: &mut AppState) {
    ui.spacing_mut().item_spacing.y = GAP;
    panel(ui, "Antes de testar", |ui| {
        let text = "Feche os outros programas e, em um notebook, ligue o carregador. Os testes usam o componente ao máximo por alguns segundos. Os números servem para comparar este computador com ele mesmo, por exemplo, antes e depois de uma mudança.";
        ui.label(RichText::new(text).color(palette(ui).muted));
    });
    if let Some(error) = &state.benchmarks.error {
        status_row(ui, Level::Warning, "O teste não terminou", "", error);
    }
    let cpu = benchmarks::cpu_name(state);
    suite(ui, state, Suite::Cpu, cpu, None);
    suite(ui, state, Suite::Memory, None, None);
    disk(ui, state);
}

fn disk(ui: &mut Ui, state: &mut AppState) {
    let volumes = benchmarks::volumes(state);
    let chosen = state.benchmarks.drive.clone();
    let chosen = volumes
        .iter()
        .position(|v| Some(&v.drive) == chosen.as_ref());
    let Some(volume) = volumes.get(chosen.unwrap_or(0)) else {
        return;
    };
    suite(
        ui,
        state,
        Suite::Disk,
        Some(volume.model.clone()),
        Some((&volumes, volume)),
    );
}

fn suite(
    ui: &mut Ui,
    state: &mut AppState,
    suite: Suite,
    target: Option<String>,
    disk: Option<(&[Volume], &Volume)>,
) {
    let (title, about) = match suite {
        Suite::Cpu => (
            "Processador",
            "SHA-256 mede contas com inteiros, matrizes medem ponto flutuante e ordenação mede decisões. Leva cerca de 20 segundos.",
        ),
        Suite::Memory => (
            "Memória",
            "Vazão com até 8 threads e tempo de espera por um dado fora dos caches. Usa 512 MiB por cerca de 15 segundos.",
        ),
        Suite::Disk => (
            "Armazenamento",
            "Grava um arquivo temporário de 1 GiB, lê e apaga. Leva de 10 a 25 segundos.",
        ),
    };
    let title = match &target {
        Some(target) => format!("{title}: {target}"),
        None => title.to_owned(),
    };
    panel(ui, &title, |ui| {
        ui.label(RichText::new(about).color(palette(ui).muted));
        if let Some((volumes, volume)) = disk.filter(|(volumes, _)| volumes.len() > 1) {
            ui.horizontal_wrapped(|ui| {
                for option in volumes {
                    let selected = option.drive == volume.drive;
                    if toggle(ui, &option.model, selected).clicked() {
                        state.benchmarks.drive = Some(option.drive.clone());
                    }
                }
            });
        }
        ui.horizontal(|ui| controls(ui, state, suite, &target, disk.map(|(_, v)| v)));
        if let Some((run, before)) = state.benchmarks.latest(suite, target.as_deref()) {
            results(ui, run, before);
        }
    });
}

fn controls(
    ui: &mut Ui,
    state: &mut AppState,
    suite: Suite,
    target: &Option<String>,
    volume: Option<&Volume>,
) {
    let muted = palette(ui).muted;
    let running = state.benchmarks.running.as_ref();
    let current = running.map(|running| (running.suite, running.current()));
    if let Some((running, current)) = current
        && running == suite
    {
        if ui.button("Cancelar").clicked() {
            state.benchmarks.cancel();
        }
        ui.spinner();
        let current = current.map_or("Terminando", benchmarks::label);
        ui.label(RichText::new(current).color(muted));
        return;
    }
    let enough_space = volume.is_none_or(|volume| volume.enough_space);
    let enabled = current.is_none() && enough_space;
    let button = ui.add_enabled(enabled, eframe::egui::Button::new("Testar"));
    if button.clicked() {
        state.benchmarks.start(Plan {
            suite,
            target: target.clone(),
            folder: volume.map(|volume| volume.folder.clone()),
        });
    }
    if !enough_space {
        let text = "Exige 3 GiB livres neste disco.";
        ui.label(RichText::new(text).color(muted));
    }
}

fn results(ui: &mut Ui, run: &Run, before: Option<&Run>) {
    let p = palette(ui);
    let date = |run: &Run| run.at.with_timezone(&Local).format("%d/%m/%Y %H:%M");
    let note = match before {
        Some(before) => format!("{}, comparado com {}", date(run), date(before)),
        None => date(run).to_string(),
    };
    ui.label(RichText::new(note).color(p.muted));
    ui.spacing_mut().item_spacing.y = 0.0;
    for score in &run.scores {
        let size = vec2(ui.available_width(), 28.0);
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        let painter = ui.painter_at(rect);
        let text = |x: f32, align, text: &str, font, color| {
            painter.text(pos2(x, rect.center().y), align, text, font, color)
        };
        let label = benchmarks::label(score.test);
        text(
            rect.left(),
            Align2::LEFT_CENTER,
            label,
            theme::sans(13.0),
            p.text,
        );
        let value = benchmarks::value(score.test, score.value);
        let x = rect.left() + rect.width() * 0.3;
        text(
            x,
            Align2::LEFT_CENTER,
            &value,
            theme::mono_medium(13.0),
            p.text,
        );
        if let Some(gain) = before.and_then(|before| run.gain(before, score.test)) {
            let (level, change) = if gain.abs() < NOISE {
                (Level::Neutral, "Igual".to_owned())
            } else {
                let amount = format::decimal(gain.abs(), 0);
                let (level, word) = if gain > 0.0 {
                    (Level::Ok, "melhor")
                } else {
                    (Level::Warning, "pior")
                };
                (level, format!("{amount} % {word}"))
            };
            let x = rect.left() + rect.width() * 0.6;
            level.paint(&painter, pos2(x, rect.center().y), p);
            text(
                x + 14.0,
                Align2::LEFT_CENTER,
                &change,
                theme::sans(13.0),
                p.muted,
            );
        }
        divider(&painter, rect, p);
        copy_on_click(ui, response, &format!("{label}: {value}"));
    }
}
