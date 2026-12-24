//! Escolha do conteúdo e do formato de um relatório.

use eframe::egui::{RichText, Ui};

use super::{
    theme::{self, palette},
    widgets::{GAP, Level, choices, panel, status_row, toggle},
};
use crate::app::{
    exports::Purpose,
    past::Range,
    report::{Format, PRESETS, Part},
    state::AppState,
};

pub fn show(ui: &mut Ui, state: &mut AppState) {
    ui.spacing_mut().item_spacing.y = GAP;
    let options = &mut state.exports.options;
    panel(ui, "Tipo", |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for (label, parts) in PRESETS {
                let selected = options.parts.len() == parts.len()
                    && parts.iter().all(|part| options.parts.contains(part));
                if toggle(ui, label, selected).clicked() {
                    options.parts = parts.to_vec();
                }
            }
        });
    });
    panel(ui, "O que incluir", |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for part in Part::ALL {
                let selected = options.parts.contains(&part);
                if toggle(ui, part.label(), selected).clicked() {
                    if selected {
                        options.parts.retain(|other| *other != part);
                    } else {
                        options.parts.push(part);
                    }
                }
            }
        });
        if options.parts.contains(&Part::History) {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                hint(ui, "Período do histórico");
                let ranges = Range::ALL
                    .into_iter()
                    .filter(|range| range.span().is_some());
                let ranges = ranges.map(|range| (range, range.label().to_owned()));
                choices(ui, "periodo-do-relatorio", &mut options.range, ranges);
            });
            if state.archive.is_none() {
                hint(
                    ui,
                    "O histórico em disco está desligado, então esta parte sairá vazia.",
                );
            }
        }
    });
    panel(ui, "Privacidade", |ui| {
        let answers = [
            (true, "Ocultar identificadores".to_owned()),
            (false, "Incluir tudo".to_owned()),
        ];
        choices(ui, "privacidade", &mut options.sanitized, answers);
        ui.add_space(4.0);
        let text = if options.sanitized {
            "Ficam de fora números de série, endereços MAC e IP, o nome do computador e os nomes escolhidos por você. Use esta opção para compartilhar."
        } else {
            "O relatório terá números de série, endereços MAC e IP e nomes escolhidos por você. Compartilhe só com quem confia."
        };
        hint(ui, text);
        hint(ui, "Os aplicativos abertos nunca entram em um relatório.");
    });
    panel(ui, "Formato", |ui| {
        let formats = Format::ALL.map(|format| (format, format.label().to_owned()));
        choices(ui, "formato", &mut options.format, formats);
        ui.add_space(4.0);
        hint(
            ui,
            match options.format {
                Format::Html => "Para ler no navegador ou imprimir.",
                Format::Csv => "Para abrir no Excel, com vírgula decimal e colunas separadas.",
                Format::Json => "Para usar em outros programas.",
            },
        );
    });
    let ready = !options.parts.is_empty() && !state.exports.is_busy() && state.collected();
    ui.add_enabled_ui(ready, |ui| {
        if ui.button("Salvar relatório").clicked() {
            let options = state.exports.options.clone();
            state.exports.choose(Purpose::Report(options));
        }
    });
    if let Some((message, is_done)) = &state.exports.message {
        let (level, name) = if *is_done {
            (Level::Ok, "Pronto")
        } else {
            (Level::Critical, "Não concluído")
        };
        status_row(ui, level, name, "", message);
    }
}

fn hint(ui: &mut Ui, text: &str) {
    let text = RichText::new(text).font(theme::sans(12.5));
    ui.label(text.color(palette(ui).muted));
}
