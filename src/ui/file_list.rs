//! Lista de arquivos de uma análise, ordenada pela coluna escolhida.

use chrono::{DateTime, Local};
use eframe::egui::{Align2, Painter, Rect, RichText, ScrollArea, Sense, Ui, pos2, vec2};

use super::{
    theme::{self, palette},
    treemap::{self, Paint, elide},
    widgets::{copy_menu, copy_on_click, divider, toggle},
};
use crate::{
    app::{
        file_list::{Column, FileList, Installed, Options, installed},
        format,
    },
    core::{
        disk_usage::{Node, NodeId, NodeKind},
        program_history::{Timestamp, is_program},
    },
    monitoring::disk_scan::ScanResult,
};

const ROW: f32 = 26.0;
const GUTTER: f32 = 16.0;

/// Devolve a pasta que o usuário escolheu abrir.
pub fn show(
    ui: &mut Ui,
    files: &mut FileList,
    result: &ScanResult,
    folder: NodeId,
    updated_at: Option<DateTime<Local>>,
    height: f32,
) -> Option<NodeId> {
    let p = palette(ui);
    controls(ui, &mut files.options);
    ui.spacing_mut().item_spacing.y = 0.0;
    header(ui, &mut files.options);
    let options = files.options;
    let rows = files.rows(result, folder, updated_at);
    if rows.is_empty() {
        ui.add_space(8.0);
        ui.label(RichText::new("Nenhum arquivo para listar aqui.").color(p.muted));
        return None;
    }
    let mut chosen = None;
    ScrollArea::vertical()
        .id_salt("lista-de-arquivos")
        .max_height(height)
        .auto_shrink([false, true])
        .show_rows(ui, ROW, rows.len(), |ui, range| {
            for id in &rows[range] {
                chosen = row(ui, result, *id, folder, options).or(chosen);
            }
        });
    ui.add_space(6.0);
    let shown = format::count(rows.len() as u64);
    let text = format!(
        "{shown} itens. Arquivos menores que 1 MiB ficam de fora, exceto programas (.exe). \
         Instalação em cinza é a data de criação no disco. A última execução só existe \
         para programas que o Windows registrou."
    );
    ui.label(RichText::new(text).font(theme::sans(12.0)).color(p.muted));
    chosen
}

fn controls(ui: &mut Ui, options: &mut Options) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        if toggle(ui, "Incluir subpastas", options.subfolders).clicked() {
            options.subfolders = !options.subfolders;
        }
        if toggle(ui, "Só programas", options.only_programs).clicked() {
            options.only_programs = !options.only_programs;
        }
    });
    ui.add_space(4.0);
}

/// Área de cada coluna em uma linha. O nome fica com o que sobra.
fn cells(rect: Rect) -> [(Column, Rect); 5] {
    let mut right = rect.right() - 10.0;
    let mut take = |width: f32| {
        let cell = Rect::from_x_y_ranges(right - width..=right, rect.y_range());
        right -= width + GUTTER;
        cell
    };
    let last_run = take(120.0);
    let modified = take(120.0);
    let installed = take(84.0);
    let size = take(78.0);
    let name = Rect::from_x_y_ranges(rect.left()..=right, rect.y_range());
    let areas = [name, size, installed, modified, last_run];
    std::array::from_fn(|index| (Column::ALL[index], areas[index]))
}

fn header(ui: &mut Ui, options: &mut Options) {
    let p = palette(ui);
    let size = vec2(ui.available_width(), ROW);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    for (column, area) in cells(rect) {
        let id = ui.scope_id().with(column.label());
        let response = ui.interact(area, id, Sense::click());
        let is_current = options.column == column;
        let mark = match (is_current, options.descending) {
            (false, _) => "",
            (true, true) => " ↓",
            (true, false) => " ↑",
        };
        let color = if is_current || response.hovered() {
            p.text
        } else {
            p.muted
        };
        let text = format!("{}{mark}", column.label());
        let (at, align) = if column == Column::Name {
            (area.left_center(), Align2::LEFT_CENTER)
        } else {
            (area.right_center(), Align2::RIGHT_CENTER)
        };
        ui.painter()
            .text(at, align, text, theme::medium(12.5), color);
        if response.clicked() {
            options.sort_by(column);
        }
        response.on_hover_text("Clique para ordenar; clique de novo para inverter");
    }
    divider(ui.painter(), rect, p);
}

fn row(
    ui: &mut Ui,
    result: &ScanResult,
    id: NodeId,
    folder: NodeId,
    options: Options,
) -> Option<NodeId> {
    let p = palette(ui);
    let node = result.tree.get(id)?;
    let size = vec2(ui.available_width(), ROW);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let painter = ui.painter_at(rect);
    if response.hovered() {
        painter.rect_filled(rect, 0.0, p.background);
    }
    let when = installed(result, id);
    let run = result.programs.last_run(id);
    for (column, area) in cells(rect) {
        let (text, color) = match column {
            Column::Name => {
                let inside = options.subfolders.then(|| location(result, id, folder));
                name_cell(ui, &painter, area, node, inside.as_deref());
                continue;
            }
            Column::Size => (Some(format::bytes(node.bytes as f64)), p.text),
            Column::Installed => match when {
                Some(Installed::Program(install)) => {
                    (Some(install.date.format("%d/%m/%Y").to_string()), p.text)
                }
                Some(Installed::Created(time)) => (date(time, "%d/%m/%Y"), p.muted),
                None => (None, p.muted),
            },
            Column::Modified => (node.modified.and_then(|t| date(t, FULL)), p.text),
            Column::LastRun if node.kind == NodeKind::File && is_program(&node.name) => {
                let text = run.and_then(|time| date(time, FULL));
                (Some(text.unwrap_or("Não informado".into())), p.text)
            }
            Column::LastRun => (None, p.text),
        };
        let color = if column == Column::LastRun && run.is_none() {
            p.muted
        } else {
            color
        };
        let text = text.unwrap_or("—".into());
        let font = theme::mono(12.0);
        painter.text(area.right_center(), Align2::RIGHT_CENTER, text, font, color);
    }
    divider(&painter, rect, p);
    if node.kind == NodeKind::SmallFiles {
        return None;
    }
    let path = result.tree.path(id).display().to_string();
    let mut about = path.clone();
    match when {
        Some(Installed::Program(install)) => {
            let date = install.date.format("%d/%m/%Y");
            about += &format!("\nInstalação de {}: {date}", install.program);
        }
        Some(Installed::Created(time)) => {
            if let Some(date) = date(time, FULL) {
                about += &format!("\nCriado neste disco: {date}. Sem registro de instalação.");
            }
        }
        None => {}
    }
    copy_menu(&response, &path);
    let response = response.on_hover_text_at_pointer(about);
    if node.is_container() {
        return response.clicked().then_some(id);
    }
    copy_on_click(ui, response, &path);
    None
}

const FULL: &str = "%d/%m/%Y %H:%M";

fn date(time: Timestamp, form: &str) -> Option<String> {
    let time = DateTime::from_timestamp(time, 0)?.with_timezone(&Local);
    Some(time.format(form).to_string())
}

/// Pasta do item, a partir da que está aberta.
fn location(result: &ScanResult, id: NodeId, folder: NodeId) -> String {
    let parts = result.tree.ancestors(id);
    let below = parts.iter().skip_while(|(id, _)| *id != folder).skip(1);
    let mut names: Vec<&str> = below.map(|(_, node)| &*node.name).collect();
    names.pop();
    names.join("\\")
}

fn name_cell(ui: &Ui, painter: &Painter, area: Rect, node: &Node, inside: Option<&str>) {
    let p = palette(ui);
    let mark = pos2(area.left() + 5.0, area.center().y);
    let mark = Rect::from_center_size(mark, vec2(8.0, 8.0));
    painter.rect_filled(mark, 0.0, Paint::of(node).color());
    let left = area.left() + 16.0;
    let font = theme::sans(12.5);
    let name = elide(ui, &treemap::name(node), font.clone(), area.right() - left);
    let at = pos2(left, area.center().y);
    let name = painter.text(at, Align2::LEFT_CENTER, name, font, p.text);
    let Some(inside) = inside.filter(|inside| !inside.is_empty()) else {
        return;
    };
    let left = name.right() + 10.0;
    let width = area.right() - left;
    if width > 40.0 {
        let font = theme::sans(12.0);
        let inside = elide(ui, inside, font.clone(), width);
        let at = pos2(left, area.center().y);
        painter.text(at, Align2::LEFT_CENTER, inside, font, p.muted);
    }
}
