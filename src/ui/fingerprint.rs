//! Assinatura do hardware e comparação com outra guardada.

use chrono::{DateTime, Local, Utc};
use eframe::egui::{RichText, Ui};

use super::{
    theme::{self, palette},
    widgets::{GAP, Level, choices, copy, panel, status_row, value_row},
};
use crate::{
    app::{exports::Purpose, fingerprints::Saved, format, labels, state::AppState},
    core::{
        fingerprint::{Component, Difference, Fingerprint, compare},
        metrics::metric,
    },
};

/// Assinaturas listadas para comparar.
const LISTED: usize = 12;

pub fn show(ui: &mut Ui, state: &mut AppState) {
    ui.spacing_mut().item_spacing.y = GAP;
    let Some(current) = state.fingerprints.current.clone() else {
        panel(ui, "Assinatura atual", |ui| {
            muted(ui, "Aguardando a leitura de todos os componentes.");
        });
        return;
    };
    panel(ui, "Assinatura atual", |ui| {
        summary(ui, state, &current);
    });
    panel(ui, "Comparar com", |ui| compared(ui, state, &current));
    panel(ui, "Componentes", |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for component in &current.components {
            let label = component.kind.label();
            let color = palette(ui).text;
            let note = component.title.clone().or_else(|| {
                // O nome da BIOS é só o do fabricante.
                component.details.get(metric::BIOS_VERSION.0).cloned()
            });
            value_row(ui, label, component.name.clone(), color, false, note)
                .on_hover_text(details(component));
        }
    });
}

fn muted(ui: &mut Ui, text: &str) {
    let text = RichText::new(text).font(theme::sans(12.5));
    ui.label(text.color(palette(ui).muted));
}

fn when(at: DateTime<Utc>) -> String {
    let at = at.with_timezone(&Local);
    at.format("%d/%m/%Y %H:%M").to_string()
}

fn summary(ui: &mut Ui, state: &mut AppState, current: &Fingerprint) {
    let p = palette(ui);
    let hash = value_row(ui, "SHA-256", current.sha256.clone(), p.text, true, None);
    if hash.on_hover_text("Clique para copiar").clicked() {
        copy(ui, current.sha256.clone());
    }
    ui.add_space(6.0);
    if !current.is_complete() {
        let unread: Vec<_> = current.unread.iter().map(|kind| kind.label()).collect();
        muted(
            ui,
            &format!(
                "Incompleta: não foi possível ler {}. Ela não é guardada, e esses itens ficam fora da comparação.",
                unread.join(", ")
            ),
        );
    }
    muted(
        ui,
        "Calculada neste computador e não enviada a lugar nenhum. Não usa números de série, endereços MAC nem unidades USB. Ela descreve a configuração, e computadores iguais têm a mesma assinatura.",
    );
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        if ui.button("Calcular de novo").clicked() {
            state.refresh_fingerprint();
        }
        ui.add_enabled_ui(!state.exports.is_busy(), |ui| {
            if ui.button("Salvar em arquivo").clicked() {
                state.exports.choose(Purpose::SaveFingerprint);
            }
            if ui.button("Abrir de um arquivo").clicked() {
                state.exports.choose(Purpose::OpenFingerprint);
            }
        });
        if let Some((message, _)) = &state.exports.message {
            muted(ui, message);
        }
    });
}

fn name(saved: &Saved) -> String {
    let at = when(saved.fingerprint.created_at);
    if !saved.imported {
        return at;
    }
    let file = saved.path.file_stem().unwrap_or_default();
    format!("{} ({at})", file.to_string_lossy())
}

fn compared(ui: &mut Ui, state: &mut AppState, current: &Fingerprint) {
    let list = &state.fingerprints.saved;
    if list.is_empty() {
        muted(ui, "Nenhuma assinatura guardada ainda.");
        return;
    }
    muted(
        ui,
        "Uma assinatura é guardada na primeira vez e sempre que a configuração muda.",
    );
    // As abertas de um arquivo ficam no fim e sempre aparecem.
    let options: Vec<_> = list
        .iter()
        .enumerate()
        .filter(|(index, saved)| *index < LISTED || saved.imported)
        .map(|(index, saved)| (index, name(saved)))
        .collect();
    let mut chosen = state.fingerprints.compared;
    ui.horizontal_wrapped(|ui| choices(ui, "assinaturas", &mut chosen, options));
    state.fingerprints.compared = chosen;
    let Some(saved) = state.fingerprints.saved.get(chosen) else {
        return;
    };
    let other = &saved.fingerprint;
    ui.add_space(4.0);
    if !other.is_intact() {
        warning(
            ui,
            "O conteúdo deste arquivo não corresponde ao hash dele. Ele foi alterado depois de gravado.",
        );
    }
    if other.format != current.format {
        warning(
            ui,
            "Esta assinatura foi feita por outra versão do aplicativo, então os hashes diferem mesmo sem mudança.",
        );
    }
    let differences = compare(other, current);
    ui.spacing_mut().item_spacing.y = 0.0;
    if differences.is_empty() {
        status_row(
            ui,
            Level::Ok,
            "Sem diferenças",
            "",
            "Os componentes são os mesmos.",
        );
    }
    for difference in &differences {
        let (level, text) = describe(difference);
        status_row(
            ui,
            level,
            difference.kind().label(),
            difference.label(),
            &text,
        );
    }
    ui.add_space(8.0);
    if ui.button("Remover da lista").clicked()
        && let Err(error) = state.fingerprints.remove(chosen)
    {
        state.notice = Some(format!("Não foi possível remover: {error}"));
    }
}

fn warning(ui: &mut Ui, text: &str) {
    status_row(ui, Level::Warning, "Atenção", "", text);
}

fn describe(difference: &Difference) -> (Level, String) {
    let text = |c: &Component| match &c.title {
        Some(title) => format!("{title}, {}", c.name),
        None => c.name.clone(),
    };
    match difference {
        Difference::Added(c) => (Level::Ok, text(c)),
        Difference::Removed(c) => (Level::Critical, text(c)),
        Difference::Replaced(a, b) => (
            Level::Warning,
            format!("Antes: {}. Agora: {}", text(a), text(b)),
        ),
        Difference::Altered(a, b) => (Level::Warning, format!("{}. {}", text(b), altered(a, b))),
    }
}

/// Dados que diferem entre duas leituras da mesma peça.
fn altered(before: &Component, after: &Component) -> String {
    let mut keys: Vec<_> = before.details.keys().chain(after.details.keys()).collect();
    keys.sort();
    keys.dedup();
    let changes = keys.into_iter().filter_map(|key| {
        let (old, new) = (before.details.get(key), after.details.get(key));
        let text = |value: Option<&String>| value.map_or("sem dado".into(), |v| detail(key, v));
        (old != new).then(|| format!("{}: {} para {}", labels::of(key), text(old), text(new)))
    });
    changes.collect::<Vec<_>>().join("; ")
}

/// Tamanhos são guardados em bytes, para o hash não depender do arredondamento.
fn detail(key: &str, value: &str) -> String {
    match value.parse() {
        Ok(bytes) if key.ends_with(".size") => format::bytes(bytes),
        _ => value.to_owned(),
    }
}

fn details(component: &Component) -> String {
    let lines = component.details.iter();
    let lines = lines.map(|(key, value)| format!("{}: {}", labels::of(key), detail(key, value)));
    let lines: Vec<_> = lines.collect();
    if lines.is_empty() {
        component.title().to_owned()
    } else {
        lines.join("\n")
    }
}
