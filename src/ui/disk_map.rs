//! Mapa do espaço ocupado: escolha do alvo, navegação e lista de itens.

use std::path::PathBuf;

use eframe::egui::{Align, Align2, Button, Layout, Rect, RichText, Sense, Ui, pos2, vec2};

use super::{
    file_list,
    theme::{self, palette},
    treemap::{self, Paint},
    widgets::{GAP, bar, copy_menu, panel, toggle},
};
use crate::{
    app::{disk_usage::Target, file_list::FileList, format, state::AppState},
    core::{
        disk_usage::{NodeId, Tree},
        metrics::{DeviceId, metric},
    },
    monitoring::disk_scan::ScanResult,
};

const MAP_HEIGHT: f32 = 370.0;
/// Deixa espaço para os controles e os títulos da lista em telas de 768 linhas.
const LIST_HEIGHT: f32 = 312.0;
const LIST_WIDTH: f32 = 290.0;

pub fn show(ui: &mut Ui, state: &mut AppState) {
    let volumes = volumes(state);
    panel(ui, "O que analisar", |ui| targets(ui, state, &volumes));
    // Fora do estado enquanto é desenhada, porque a lista usa o resultado.
    let mut files = std::mem::take(&mut state.disk.files);
    result_panel(ui, state, &mut files);
    state.disk.files = files;
}

fn result_panel(ui: &mut Ui, state: &mut AppState, files: &mut FileList) {
    let Some(result) = &state.disk.result else {
        return;
    };
    let mut current = state.disk.current;
    let mut show_list = state.disk.show_list;
    let title = format!(
        "{} em {} arquivos",
        format::bytes(total(result).0),
        format::count(total(result).1)
    );
    panel(ui, &title, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for (label, value) in [("Mapa", false), ("Lista por data", true)] {
                if toggle(ui, label, show_list == value).clicked() {
                    show_list = value;
                }
            }
            ui.separator();
            breadcrumb(ui, &result.tree, &mut current);
        });
        if show_list {
            let at = state.disk.updated_at;
            let opened = file_list::show(ui, files, result, current, at, LIST_HEIGHT);
            current = opened.unwrap_or(current);
            return;
        }
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = GAP;
            let width = ui.available_width() - LIST_WIDTH - GAP;
            let layout = Layout::top_down(Align::Min);
            let open = ui.allocate_ui(vec2(width, MAP_HEIGHT), |ui| {
                treemap::show(ui, &result.tree, current, MAP_HEIGHT)
            });
            let chosen = ui.allocate_ui_with_layout(vec2(LIST_WIDTH, MAP_HEIGHT), layout, |ui| {
                list(ui, &result.tree, current)
            });
            if let Some(id) = open.inner.or(chosen.inner) {
                current = id;
            }
        });
        ui.add_space(6.0);
        legend(ui);
        notes(ui, state, result);
    });
    state.disk.current = current;
    state.disk.show_list = show_list;
}

fn total(result: &ScanResult) -> (f64, u64) {
    let root = result.tree.get(Tree::ROOT);
    root.map_or((0.0, 0), |node| (node.bytes as f64, node.files))
}

/// Raiz e espaço ocupado de cada volume que o Windows identificou.
fn volumes(state: &AppState) -> Vec<(PathBuf, Option<f64>)> {
    let drives = state.store.devices("storage").into_iter();
    let mut found: Vec<_> = drives
        .flat_map(|drive| state.store.devices(&drive.child("").0))
        .filter_map(|volume| {
            let letter = volume.0.rsplit('/').next()?;
            Some((PathBuf::from(format!("{letter}:\\")), used(state, &volume)))
        })
        .collect();
    found.sort_by(|a, b| a.0.cmp(&b.0));
    found
}

fn used(state: &AppState, volume: &DeviceId) -> Option<f64> {
    let read = |name| state.store.latest(volume, name)?.number();
    Some(read(metric::VOLUME_TOTAL)? - read(metric::VOLUME_FREE)?)
}

fn targets(ui: &mut Ui, state: &mut AppState, volumes: &[(PathBuf, Option<f64>)]) {
    let p = palette(ui);
    let paths: Vec<PathBuf> = volumes.iter().map(|(path, _)| path.clone()).collect();
    let mut chosen = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let current = state.disk.target.clone();
        if paths.len() > 1 {
            let target = Target::Computer(paths.clone());
            let selected = current.as_ref() == Some(&target);
            if toggle(ui, "Todos os discos", selected).clicked() {
                chosen = Some(target);
            }
        }
        for path in paths {
            let label = path.display().to_string();
            let target = Target::Volume(path);
            if toggle(ui, &label, current.as_ref() == Some(&target)).clicked() {
                chosen = Some(target);
            }
        }
        let is_folder = matches!(current, Some(Target::Folder(_)));
        ui.add_enabled_ui(!state.disk.is_choosing(), |ui| {
            if toggle(ui, "Escolher pasta", is_folder).clicked() {
                state.disk.choose_folder();
            }
        });
        let progress = state.disk.progress();
        if state.disk.result.is_some() {
            ui.separator();
            let button = ui.add_enabled(progress.is_none(), Button::new("Atualizar"));
            let hint = "Mede de novo só a pasta aberta";
            if button.on_hover_text(hint).clicked() {
                state.disk.refresh();
            }
        }
        if let Some(progress) = progress {
            ui.separator();
            let text = format!(
                "Analisando: {} arquivos, {}",
                format::count(progress.files),
                format::bytes(progress.bytes as f64)
            );
            ui.label(RichText::new(text).font(theme::mono(12.0)).color(p.text));
            if ui.button("Cancelar").clicked() {
                state.disk.cancel();
            }
        }
    });
    if let Some(target) = chosen {
        state.disk.start(target);
    }
    let hint = match (&state.disk.error, &state.disk.target) {
        (Some(error), _) => error.as_str(),
        (None, None) => "A análise só lê nomes e tamanhos. Nenhum arquivo é aberto ou alterado.",
        _ => return,
    };
    ui.label(RichText::new(hint).font(theme::sans(12.5)).color(p.muted));
}

/// Caminho até a pasta aberta. Cada parte volta para ela.
fn breadcrumb(ui: &mut Ui, tree: &Tree, current: &mut NodeId) {
    let p = palette(ui);
    let parts = tree.ancestors(*current);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for (index, (id, node)) in parts.iter().enumerate() {
            if index > 0 {
                ui.label(RichText::new("›").color(p.muted));
            }
            if toggle(ui, &node.name, id == current).clicked() {
                *current = *id;
            }
        }
    });
}

/// Os maiores itens da pasta em texto, para ler sem depender do mapa.
fn list(ui: &mut Ui, tree: &Tree, folder: NodeId) -> Option<NodeId> {
    const ROW: f32 = 33.0;
    let p = palette(ui);
    ui.spacing_mut().item_spacing.y = 0.0;
    let total = tree.get(folder).map_or(0, |node| node.bytes).max(1);
    let items = tree.children(folder);
    if items.len() == 0 {
        ui.label(RichText::new("Pasta vazia ou sem permissão de leitura.").color(p.muted));
    }
    let mut chosen = None;
    for (id, node) in items.take((MAP_HEIGHT / ROW) as usize) {
        let sense = if node.is_container() {
            Sense::click()
        } else {
            Sense::hover()
        };
        let size = vec2(ui.available_width(), ROW);
        let (rect, response) = ui.allocate_exact_size(size, sense);
        let painter = ui.painter_at(rect);
        if response.hovered() && node.is_container() {
            painter.rect_filled(rect, 0.0, p.background);
        }
        let y = rect.top() + 12.0;
        let mark = Rect::from_center_size(pos2(rect.left() + 5.0, y), vec2(8.0, 8.0));
        painter.rect_filled(mark, 0.0, Paint::of(node).color());
        let bytes = format::bytes(node.bytes as f64);
        let right = pos2(rect.right(), y);
        let font = theme::mono(12.0);
        let size = painter.text(right, Align2::RIGHT_CENTER, bytes, font, p.text);
        let font = theme::sans(12.5);
        let left = rect.left() + 16.0;
        let name = treemap::name(node);
        let short = treemap::elide(ui, &name, font.clone(), size.left() - left - 8.0);
        painter.text(pos2(left, y), Align2::LEFT_CENTER, short, font, p.text);
        let track = Rect::from_min_max(
            pos2(left, rect.top() + 24.0),
            pos2(rect.right(), rect.top() + 27.0),
        );
        bar(
            &painter,
            track,
            Some(node.bytes as f64 / total as f64 * 100.0),
            p,
        );
        if response.clicked() {
            chosen = Some(id);
        }
        copy_menu(&response, &name);
        response.on_hover_text_at_pointer(name);
    }
    chosen
}

fn legend(ui: &mut Ui) {
    let p = palette(ui);
    ui.horizontal(|ui| {
        for (kind, label) in Paint::ALL {
            let (rect, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
            ui.painter().rect_filled(rect, 0.0, kind.color());
            let text = RichText::new(label).font(theme::sans(12.0));
            ui.label(text.color(p.muted));
            ui.add_space(8.0);
        }
        let hint = "Clique em uma pasta para abrir";
        ui.label(RichText::new(hint).font(theme::sans(12.0)).color(p.muted));
    });
}

/// O que ficou fora do mapa, para o total não parecer errado.
fn notes(ui: &mut Ui, state: &AppState, result: &ScanResult) {
    let volumes = volumes(state);
    let known = match &state.disk.target {
        Some(Target::Computer(_)) => volumes.iter().map(|(_, used)| *used).sum::<Option<f64>>(),
        Some(Target::Volume(path)) => {
            let volume = volumes.iter().find(|(other, _)| other == path);
            volume.and_then(|(_, used)| *used)
        }
        _ => None,
    };
    let mut notes = Vec::new();
    let missing = known.map_or(0.0, |known| known - total(result).0);
    // Diferenças menores vêm de arquivos que mudaram durante a análise.
    if missing > 256.0 * 1024.0 * 1024.0 {
        notes.push(format!(
            "Fora do mapa: {}, em pastas protegidas e áreas reservadas do Windows",
            format::bytes(missing)
        ));
    }
    let denied = result.tree.denied_count();
    if denied > 0 {
        notes.push(format!(
            "Pastas sem permissão de leitura: {}",
            format::count(denied as u64)
        ));
    }
    let seconds = format::decimal(result.elapsed.as_secs_f64(), 1);
    let at = state.disk.updated_at;
    let at = at.map_or(String::new(), |at| format!(" às {}", at.format("%H:%M:%S")));
    notes.push(match &state.disk.updated_folder {
        Some(folder) => format!("Pasta {folder} atualizada{at}, em {seconds} s"),
        None => format!("Análise concluída{at}, em {seconds} s"),
    });
    let text = RichText::new(notes.join(". ") + ".").font(theme::sans(12.0));
    ui.label(text.color(palette(ui).muted));
}
