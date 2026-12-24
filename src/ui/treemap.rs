//! Mapa de áreas: cada item ocupa um retângulo proporcional ao seu tamanho.

use eframe::egui::{Align2, Color32, FontId, Painter, Pos2, Rect, Response, Sense, Ui, pos2, vec2};

use super::theme::{self, palette};
use crate::{
    app::format,
    core::disk_usage::{Node, NodeId, NodeKind, Tree},
};

/// Retângulos menores que isto, em pontos quadrados, não dão para apontar.
const MIN_AREA: f32 = 90.0;
/// Acima disto o mapa deixa de ser legível, mesmo com área sobrando.
const MAX_ITEMS: usize = 200;
const HEADER: f32 = 19.0;
/// Uma pasta só mostra o conteúdo se sobrar espaço para ele.
const MIN_NESTED: [f32; 2] = [70.0, 52.0];

#[derive(Debug, Clone, Copy, PartialEq)]
enum Content {
    Item(NodeId),
    /// Itens pequenos demais para aparecer: quantos são e quanto somam.
    Rest(usize, u64),
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Cell {
    rect: Rect,
    content: Content,
    /// Pasta que contém o item.
    parent: NodeId,
    /// Se o conteúdo da pasta foi desenhado dentro dela.
    open: bool,
}

/// Desenha o mapa de uma pasta. Devolve a pasta em que o usuário clicou.
pub fn show(ui: &mut Ui, tree: &Tree, folder: NodeId, height: f32) -> Option<NodeId> {
    let size = vec2(ui.available_width(), height);
    let (area, response) = ui.allocate_exact_size(size, Sense::click());
    let painter = ui.painter_at(area);
    painter.rect_filled(area, 0.0, palette(ui).track);
    let mut cells = Vec::new();
    arrange(tree, folder, area, 0, &mut cells);
    // O conteúdo vem depois da pasta que o contém, então o último é o de cima.
    let hovered = response
        .hover_pos()
        .and_then(|at| cells.iter().rposition(|cell| cell.rect.contains(at)));
    for (index, cell) in cells.iter().enumerate() {
        paint(&painter, tree, cell, hovered == Some(index), ui);
    }
    let cell = cells.get(hovered?)?;
    let clicked = response.clicked().then(|| destination(tree, cell));
    describe(response, tree, folder, cell);
    clicked.flatten()
}

/// Pasta que um clique abre: a própria ou, em um arquivo, a que o contém.
fn destination(tree: &Tree, cell: &Cell) -> Option<NodeId> {
    match cell.content {
        Content::Item(id) if tree.get(id)?.is_container() => Some(id),
        _ => Some(cell.parent),
    }
}

fn arrange(tree: &Tree, folder: NodeId, area: Rect, depth: usize, cells: &mut Vec<Cell>) {
    let items: Vec<(NodeId, &Node)> = tree.children(folder).filter(|(_, n)| n.bytes > 0).collect();
    let total: u64 = items.iter().map(|(_, node)| node.bytes).sum();
    if total == 0 {
        return;
    }
    let scale = f64::from(area.area()) / total as f64;
    let visible = items
        .iter()
        .take(MAX_ITEMS)
        .take_while(|(_, node)| node.bytes as f64 * scale >= f64::from(MIN_AREA))
        .count();
    let (shown, hidden) = items.split_at(visible);
    let rest: u64 = hidden.iter().map(|(_, node)| node.bytes).sum();
    let mut contents: Vec<(Content, u64)> = shown
        .iter()
        .map(|(id, node)| (Content::Item(*id), node.bytes))
        .collect();
    if rest > 0 {
        contents.push((Content::Rest(hidden.len(), rest), rest));
        // O algoritmo espera a ordem do maior para o menor.
        contents.sort_by_key(|(_, bytes)| std::cmp::Reverse(*bytes));
    }
    let sizes: Vec<f64> = contents.iter().map(|(_, bytes)| *bytes as f64).collect();
    for ((content, _), rect) in contents.into_iter().zip(squarify(&sizes, area)) {
        let rect = rect.shrink(0.5);
        let nested = match content {
            Content::Item(id) if tree.get(id).is_some_and(Node::is_container) => Some(id),
            _ => None,
        };
        let fits = rect.width() >= MIN_NESTED[0] && rect.height() >= MIN_NESTED[1];
        let open = nested.filter(|_| depth == 0 && fits);
        cells.push(Cell {
            rect,
            content,
            parent: folder,
            open: open.is_some(),
        });
        if let Some(id) = open {
            let mut inner = rect.shrink(2.0);
            inner.min.y = rect.top() + HEADER;
            arrange(tree, id, inner, depth + 1, cells);
        }
    }
}

/// Divide a área em retângulos proporcionais, o mais próximos possível de
/// quadrados (Bruls, Huizing e van Wijk). `sizes` vem do maior para o menor.
fn squarify(sizes: &[f64], area: Rect) -> Vec<Rect> {
    let total: f64 = sizes.iter().sum();
    let scale = f64::from(area.area()) / total;
    let areas: Vec<f64> = sizes.iter().map(|size| size * scale).collect();
    let mut rects = Vec::with_capacity(areas.len());
    let mut free = area;
    let mut rest = areas.as_slice();
    while !rest.is_empty() {
        let side = f64::from(free.width().min(free.height()));
        // Aumenta a faixa enquanto isso deixa os retângulos menos alongados.
        let mut count = 1;
        while count < rest.len()
            && worst_ratio(&rest[..=count], side) <= worst_ratio(&rest[..count], side)
        {
            count += 1;
        }
        let (row, remaining) = rest.split_at(count);
        free = place(row, free, &mut rects);
        rest = remaining;
    }
    rects
}

fn worst_ratio(row: &[f64], side: f64) -> f64 {
    let sum: f64 = row.iter().sum();
    let thickness = sum / side;
    let ratio = |area: &f64| {
        let length = area / thickness;
        (length / thickness).max(thickness / length)
    };
    row.iter().map(ratio).fold(0.0, f64::max)
}

/// Põe uma faixa no lado menor da área livre e devolve o que sobrou.
fn place(row: &[f64], free: Rect, rects: &mut Vec<Rect>) -> Rect {
    let sum: f64 = row.iter().sum();
    let vertical = free.width() >= free.height();
    let side = if vertical {
        free.height()
    } else {
        free.width()
    };
    let thickness = (sum / f64::from(side)) as f32;
    let mut at = free.min;
    for area in row {
        let length = (area / sum) as f32 * side;
        let size = if vertical {
            vec2(thickness, length)
        } else {
            vec2(length, thickness)
        };
        // Arredondamentos não podem passar da área livre.
        rects.push(Rect::from_min_size(at, size).intersect(free));
        if vertical {
            at.y += length;
        } else {
            at.x += length;
        }
    }
    let start = if vertical {
        pos2((free.left() + thickness).min(free.right()), free.top())
    } else {
        pos2(free.left(), (free.top() + thickness).min(free.bottom()))
    };
    Rect::from_min_max(start, free.max)
}

/// Tipo de item, que define a cor. Os nomes aparecem na legenda.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Paint {
    Folder,
    File,
    Group,
}

impl Paint {
    pub const ALL: [(Self, &str); 3] = [
        (Self::Folder, "Pasta"),
        (Self::File, "Arquivo"),
        (Self::Group, "Itens pequenos somados"),
    ];

    pub fn color(self) -> Color32 {
        match self {
            Self::Folder => Color32::from_rgb(0x34, 0x50, 0x9C),
            Self::File => Color32::from_rgb(0x00, 0x8C, 0xA3),
            Self::Group => Color32::from_rgb(0xC4, 0xCB, 0xD6),
        }
    }

    fn text_color(self) -> Color32 {
        match self {
            Self::Folder | Self::File => Color32::WHITE,
            Self::Group => theme::NAVY,
        }
    }

    pub fn of(node: &Node) -> Self {
        match node.kind {
            NodeKind::Computer | NodeKind::Folder => Self::Folder,
            NodeKind::File => Self::File,
            NodeKind::SmallFiles => Self::Group,
        }
    }
}

pub fn name(node: &Node) -> String {
    match node.kind {
        NodeKind::SmallFiles => format!("Arquivos menores que 1 MiB ({})", node.files),
        _ => node.name.to_string(),
    }
}

fn title(tree: &Tree, content: Content) -> (String, u64) {
    match content {
        Content::Item(id) => tree
            .get(id)
            .map_or_else(Default::default, |node| (name(node), node.bytes)),
        Content::Rest(count, bytes) => (format!("Outros {count} itens"), bytes),
    }
}

fn paint(painter: &Painter, tree: &Tree, cell: &Cell, hovered: bool, ui: &Ui) {
    let kind = match cell.content {
        Content::Item(id) => tree.get(id).map_or(Paint::Group, Paint::of),
        Content::Rest(..) => Paint::Group,
    };
    let color = if cell.open { theme::NAVY } else { kind.color() };
    let color = if hovered {
        color.lerp_to_gamma(Color32::WHITE, 0.16)
    } else {
        color
    };
    painter.rect_filled(cell.rect, 0.0, color);
    let (title, bytes) = title(tree, cell.content);
    let size = format::bytes(bytes as f64);
    let inner = cell.rect.shrink2(vec2(6.0, 3.0));
    let ink = if cell.open {
        Color32::WHITE
    } else {
        kind.text_color()
    };
    let clipped = painter.with_clip_rect(inner.expand(2.0));
    let write = |at: Pos2, text: String, font: FontId| {
        clipped.text(at, Align2::LEFT_TOP, text, font, ink);
    };
    let bold = theme::medium(11.5);
    if cell.open {
        let text = elide(ui, &format!("{title}  {size}"), bold.clone(), inner.width());
        write(inner.left_top(), text, bold);
        return;
    }
    if inner.width() < 34.0 || inner.height() < 13.0 {
        return;
    }
    let text = elide(ui, &title, bold.clone(), inner.width());
    write(inner.left_top(), text, bold);
    // Um número cortado poderia ser lido errado: ou cabe inteiro, ou não aparece.
    let small = theme::mono(10.5);
    if inner.height() >= 30.0 && text_width(ui, &size, small.clone()) <= inner.width() {
        write(inner.left_top() + vec2(0.0, 15.0), size, small);
    }
}

fn text_width(ui: &Ui, text: &str, font: FontId) -> f32 {
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font, Color32::WHITE);
    galley.size().x
}

/// Encurta o texto até caber na largura.
pub fn elide(ui: &Ui, text: &str, font: FontId, width: f32) -> String {
    let measure = |text: &str| text_width(ui, text, font.clone());
    if measure(text) <= width {
        return text.to_owned();
    }
    let letters: Vec<char> = text.chars().collect();
    let cut = |count: usize| {
        let mut short: String = letters[..count].iter().collect();
        short.push('…');
        short
    };
    let (mut low, mut high) = (0, letters.len());
    while low < high {
        let middle = (low + high).div_ceil(2);
        if measure(&cut(middle)) <= width {
            low = middle;
        } else {
            high = middle - 1;
        }
    }
    cut(low)
}

fn describe(response: Response, tree: &Tree, folder: NodeId, cell: &Cell) {
    let (title, bytes) = title(tree, cell.content);
    let total = tree.get(folder).map_or(0, |node| node.bytes);
    let share = bytes as f64 / total.max(1) as f64 * 100.0;
    let mut text = format!(
        "{title}\n{} · {} % desta pasta",
        format::bytes(bytes as f64),
        format::decimal(share, 1),
    );
    if let Content::Item(id) = cell.content
        && let Some(node) = tree.get(id)
    {
        if node.is_container() {
            text += &format!(" · {} arquivos", format::count(node.files));
        }
        if node.kind != NodeKind::SmallFiles {
            text += &format!("\n{}", tree.path(id).display());
        }
    }
    response.on_hover_text_at_pointer(text);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn areas_are_proportional_and_fill_the_space() {
        let area = Rect::from_min_size(pos2(10.0, 20.0), vec2(600.0, 400.0));
        let sizes = [6.0, 6.0, 4.0, 3.0, 2.0, 2.0, 1.0];
        let rects = squarify(&sizes, area);
        assert_eq!(rects.len(), sizes.len());
        for (rect, size) in rects.iter().zip(sizes) {
            let expected = size as f32 / 24.0 * area.area();
            assert!((rect.area() - expected).abs() < 1.0);
            assert!(area.expand(0.01).contains_rect(*rect));
            let ratio = rect.width() / rect.height();
            assert!((0.25..=4.0).contains(&ratio), "{ratio}");
        }
    }

    #[test]
    fn tiny_items_are_grouped_without_losing_bytes() {
        let mut tree = Tree::default();
        let root = tree.add(None, "raiz", NodeKind::Folder, 0, 0);
        tree.add(Some(root), "grande", NodeKind::File, 1_000_000, 1);
        for _ in 0..500 {
            tree.add(Some(root), "minúsculo", NodeKind::File, 1, 1);
        }
        tree.finish();
        let area = Rect::from_min_size(Pos2::ZERO, vec2(300.0, 200.0));
        let mut cells = Vec::new();
        arrange(&tree, root, area, 0, &mut cells);
        assert_eq!(cells.len(), 2);
        assert_eq!(cells[1].content, Content::Rest(500, 500));
    }
}
