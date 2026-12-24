//! Dispositivos: lista por categoria, árvore, detalhes e operações.

use eframe::egui::{
    Align, Align2, Button, Color32, Layout, RichText, ScrollArea, Sense, Stroke, TextEdit, Ui,
    pos2, vec2,
};

use super::{
    theme::{self, palette},
    treemap::elide,
    widgets::{GAP, Level, choices, dialog, dialog_buttons, divider, panel, toggle, value_row},
};
use crate::{
    app::{
        devices::{self, Devices, Item, Row, View},
        state::AppState,
    },
    core::devices::{Change, Device, Inventory, Operation, State},
};

const ROW: f32 = 27.0;

impl From<State> for Level {
    fn from(state: State) -> Self {
        match state {
            State::Working => Self::Ok,
            State::Problem | State::DriverError => Self::Critical,
            State::DriverMissing | State::Unknown => Self::Warning,
            State::Disabled | State::Disconnected | State::Absent => Self::Neutral,
        }
    }
}

pub fn show(ui: &mut Ui, state: &mut AppState) {
    ui.spacing_mut().item_spacing.y = GAP;
    let page = &mut state.devices;
    // O que sobra da janela depois dos controles, para a lista rolar sozinha.
    let height = (ui.clip_rect().height() - 175.0).clamp(330.0, 900.0);
    panel(ui, "Dispositivos deste computador", |ui| controls(ui, page));
    let inventory = match &page.inventory {
        Some(Ok(inventory)) => inventory,
        other => {
            let text = match other {
                Some(Err(error)) => error.to_string(),
                _ => "Lendo os dispositivos…".into(),
            };
            panel(ui, "Sem dados", |ui| {
                ui.label(RichText::new(text).color(palette(ui).muted))
            });
            return;
        }
    };
    let rows = page.listing.rows(inventory);
    let busy = page.is_busy();
    let mut opened = None;
    let mut action = None;
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = GAP;
        let width = ui.available_width();
        let left = (width * 0.46).round();
        let column = Layout::top_down(Align::Min);
        ui.allocate_ui_with_layout(vec2(left, height), column, |ui| {
            let title = match page.listing.view {
                View::Categories => "Por categoria",
                View::Tree => "Árvore de conexão",
            };
            panel(ui, title, |ui| {
                opened = list(ui, inventory, &rows, &mut page.selected, height - 46.0);
            });
        });
        ui.allocate_ui_with_layout(vec2(width - left - GAP, height), column, |ui| {
            let selected = page.selected.as_deref().and_then(|id| inventory.get(id));
            panel(ui, "Detalhes", |ui| {
                ScrollArea::vertical()
                    .id_salt("detalhes")
                    .auto_shrink(false)
                    .max_height(height - 46.0)
                    .show(ui, |ui| {
                        ui.set_max_width(ui.available_width() - 12.0);
                        action = details(ui, inventory, selected, busy);
                    });
            });
        });
    });
    if let Some(row) = opened {
        page.listing.toggle(&row, inventory);
    }
    match action {
        Some(Action::Ask(id, operation)) => page.ask(&id, operation),
        Some(Action::OpenInWindows(id)) => page.open_in_windows(Some(&id)),
        Some(Action::Select(id)) => page.selected = Some(id),
        None => {}
    }
    events(ui, page);
}

fn controls(ui: &mut Ui, page: &mut Devices) {
    let p = palette(ui);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let views = [(View::Categories, "Categorias"), (View::Tree, "Árvore")];
        let views = views.map(|(view, label)| (view, label.to_owned()));
        choices(ui, "visao", &mut page.listing.view, views);
        ui.add_space(4.0);
        let field = TextEdit::singleline(&mut page.listing.query)
            .hint_text("Buscar nome, fabricante ou ID")
            .desired_width(240.0);
        ui.add(field);
        let absent = &mut page.listing.show_absent;
        if toggle(ui, "Mostrar desconectados", *absent)
            .on_hover_text("Inclui o que já esteve neste computador e não está presente")
            .clicked()
        {
            *absent = !*absent;
        }
        let attention = &mut page.listing.only_attention;
        if toggle(ui, "Só com problema", *attention).clicked() {
            *attention = !*attention;
        }
        if ui.button("Atualizar").clicked() {
            page.refresh();
        }
        if ui.button("Gerenciador do Windows").clicked() {
            page.open_in_windows(None);
        }
    });
    let mut text = match &page.inventory {
        Some(Ok(inventory)) => {
            let (connected, absent, attention) = devices::totals(inventory);
            format!("Conectados: {connected}   Desconectados: {absent}   Com problema: {attention}")
        }
        _ => return,
    };
    if page.is_busy() {
        text = "Aplicando a mudança. O Windows pode pedir a sua autorização.".into();
    } else if let Some(message) = &page.message {
        text = message.clone();
    }
    ui.label(RichText::new(text).font(theme::sans(12.5)).color(p.muted));
}

/// Devolve a linha que o usuário abriu ou fechou.
fn list(
    ui: &mut Ui,
    inventory: &Inventory,
    rows: &[Row],
    selected: &mut Option<String>,
    height: f32,
) -> Option<Row> {
    let p = palette(ui);
    ui.spacing_mut().item_spacing.y = 0.0;
    if rows.is_empty() {
        ui.label(RichText::new("Nenhum dispositivo para este filtro.").color(p.muted));
        ui.allocate_space(vec2(0.0, height - ROW));
        return None;
    }
    let mut opened = None;
    ScrollArea::vertical()
        .id_salt("lista")
        .auto_shrink(false)
        .max_height(height)
        .show_rows(ui, ROW, rows.len(), |ui, range| {
            ui.set_max_width(ui.available_width() - 12.0);
            for row in rows.get(range).unwrap_or_default() {
                if row_ui(ui, inventory, row, selected) {
                    opened = Some(*row);
                }
            }
        });
    opened
}

/// Desenha uma linha. Devolve `true` quando ela deve abrir ou fechar.
fn row_ui(ui: &mut Ui, inventory: &Inventory, row: &Row, selected: &mut Option<String>) -> bool {
    let p = palette(ui);
    let size = vec2(ui.available_width(), ROW);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let painter = ui.painter_at(rect);
    let device = match row.item {
        Item::Category(_) => None,
        Item::Device(at) => inventory.devices().get(at),
    };
    let is_selected = device.is_some_and(|d| selected.as_ref() == Some(&d.id));
    if is_selected || response.hovered() {
        painter.rect_filled(rect, 0.0, p.background);
    }
    if is_selected {
        let mark = rect.with_max_x(rect.left() + 3.0);
        painter.rect_filled(mark, 0.0, theme::CYAN);
    }
    let y = rect.center().y;
    // Árvores profundas não podem empurrar o nome para fora.
    let x = rect.left() + 14.0 + 13.0 * row.depth.min(12) as f32;
    if let Some(open) = row.open {
        arrow(&painter, pos2(x, y), open, p.muted);
    }
    let (name, font, color, note) = match (row.item, device) {
        (Item::Category(category), _) => {
            let note = match row.attention {
                0 => row.count.to_string(),
                attention => format!("{attention} com problema   {}", row.count),
            };
            (category.label(), theme::medium(13.0), p.text, note)
        }
        (_, Some(device)) => {
            let state = device.state();
            Level::from(state).paint(&painter, pos2(x + 16.0, y), p);
            let note = match state {
                State::Working => String::new(),
                state => state.label().to_owned(),
            };
            let color = if state.is_connected() {
                p.text
            } else {
                p.muted
            };
            (device.title(), theme::sans(13.0), color, note)
        }
        (_, None) => return false,
    };
    let right = pos2(rect.right() - 6.0, y);
    let small = theme::sans(12.0);
    let note = painter.text(right, Align2::RIGHT_CENTER, note, small, p.muted);
    let left = if device.is_some() { x + 28.0 } else { x + 14.0 };
    let short = elide(ui, name, font.clone(), note.left() - left - 8.0);
    let shortened = short != name;
    painter.text(pos2(left, y), Align2::LEFT_CENTER, short, font, color);
    divider(&painter, rect, p);

    let clicked = response.clicked();
    let on_arrow = response
        .interact_pointer_pos()
        .is_some_and(|at| at.x < x + 9.0);
    let double = response.double_clicked();
    if shortened {
        response.on_hover_text_at_pointer(name);
    }
    let Some(device) = device else {
        return clicked;
    };
    if clicked && !on_arrow {
        *selected = Some(device.id.clone());
    }
    row.open.is_some() && (clicked && on_arrow || double)
}

fn arrow(painter: &eframe::egui::Painter, center: eframe::egui::Pos2, open: bool, color: Color32) {
    let points = if open {
        [(-4.0, -2.0), (0.0, 2.5), (4.0, -2.0)]
    } else {
        [(-2.0, -4.0), (2.5, 0.0), (-2.0, 4.0)]
    };
    let points = points.map(|(x, y)| center + vec2(x, y));
    let stroke = Stroke::new(1.5, color);
    painter.line_segment([points[0], points[1]], stroke);
    painter.line_segment([points[1], points[2]], stroke);
}

/// O que o usuário pediu na área de detalhes.
enum Action {
    Ask(String, Operation),
    OpenInWindows(String),
    Select(String),
}

fn details(
    ui: &mut Ui,
    inventory: &Inventory,
    device: Option<&Device>,
    busy: bool,
) -> Option<Action> {
    let p = palette(ui);
    let Some(device) = device else {
        let hint = "Escolha um dispositivo para ver identificação, driver e operações.";
        ui.label(RichText::new(hint).color(p.muted));
        return None;
    };
    let state = device.state();
    ui.label(
        RichText::new(device.title())
            .font(theme::semibold(15.0))
            .color(p.text),
    );
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(10.0, 14.0), Sense::hover());
        Level::from(state).paint(ui.painter(), rect.center(), p);
        ui.label(RichText::new(state.label()).color(p.text));
    });
    if let Some(problem) = device.problem() {
        ui.label(RichText::new(format!("{problem}.")).color(p.muted));
    }
    ui.add_space(4.0);
    let mut action = operations(ui, inventory, device, busy);
    ui.add_space(6.0);
    ui.spacing_mut().item_spacing.y = 0.0;

    let (vendor, product) = device.vendor_and_product();
    let state_of_connection = if state.is_connected() {
        "Conectado"
    } else {
        "Não conectado"
    };
    section(ui, "Identificação");
    fact(ui, "Fabricante", device.manufacturer.as_deref());
    fact(ui, "Modelo", device.model.as_deref());
    fact(ui, "Categoria", Some(device.category().label()));
    fact(ui, "Classe", device.class.as_deref());
    fact(ui, "Conexão", Some(state_of_connection));
    fact(ui, "Barramento", Some(device.bus()));
    fact(ui, "Localização", device.location.as_deref());
    fact(ui, "Caminho físico", device.location_path.as_deref());
    if device.present {
        fact(ui, "Energia", device.power());
    }

    section(ui, "Driver");
    fact(ui, "Fornecedor", device.driver.provider.as_deref());
    fact(ui, "Versão", device.driver.version.as_deref());
    fact(ui, "Data", device.driver.date.as_deref());
    fact(ui, "Serviço", device.driver.service.as_deref());
    fact(ui, "Arquivo INF", device.driver.inf.as_deref());

    section(ui, "Identificadores");
    fact(ui, "Vendor ID", vendor.as_deref());
    fact(ui, "Product ID", product.as_deref());
    let hardware = device.hardware_ids.join("\n");
    let hardware = (!hardware.is_empty()).then_some(hardware);
    let private = device.are_hardware_ids_private();
    private_fact(ui, device, "Hardware ID", hardware.as_deref(), private);
    let private = device.is_id_private();
    private_fact(ui, device, "Device Instance ID", Some(&device.id), private);

    section(ui, "Histórico");
    fact(ui, "Instalado em", device.installed.as_deref());
    fact(ui, "Última conexão", device.last_arrival.as_deref());
    if !device.present {
        fact(ui, "Última remoção", device.last_removal.as_deref());
    }

    section(ui, "Hierarquia");
    let position = inventory.position(&device.id);
    let children = position.map_or(&[][..], |at| inventory.children(at));
    let children = children
        .iter()
        .filter_map(|at| inventory.devices().get(*at));
    let parent = inventory.parent(device).map(|parent| ("Ligado a", parent));
    let links = parent.into_iter().chain(children.map(|c| ("Contém", c)));
    let mut any = false;
    for (label, other) in links {
        any = true;
        let title = other.title().to_owned();
        let row = value_row(ui, label, title, p.text, true, None);
        if row.on_hover_text_at_pointer("Clique para abrir").clicked() {
            action = Some(Action::Select(other.id.clone()));
        }
    }
    if !any {
        fact(ui, "Ligado a", None);
    }
    action
}

fn section(ui: &mut Ui, title: &str) {
    ui.add_space(10.0);
    let text = RichText::new(title).font(theme::semibold(12.5));
    ui.label(text.color(palette(ui).text));
    ui.add_space(2.0);
}

fn fact(ui: &mut Ui, label: &str, value: Option<&str>) {
    let p = palette(ui);
    let (text, color) = match value {
        Some(value) => (value, p.text),
        None => ("Não informado", p.muted),
    };
    let row = value_row(ui, label, text.to_owned(), color, value.is_some(), None);
    if let Some(value) = value
        && row.on_hover_text_at_pointer("Clique para copiar").clicked()
    {
        ui.ctx().copy_text(value.to_owned());
    }
}

/// Como [`fact`], mas um identificador que revela esta unidade só aparece
/// depois de um clique.
fn private_fact(ui: &mut Ui, device: &Device, label: &str, value: Option<&str>, private: bool) {
    let id = eframe::egui::Id::unique(("revelado", &device.id, label));
    let revealed = ui.data(|data| data.get_temp(id).unwrap_or(false));
    if value.is_none() || !private || revealed {
        return fact(ui, label, value);
    }
    let text = "Oculto, clique para mostrar".to_owned();
    if value_row(ui, label, text, palette(ui).muted, true, None).clicked() {
        ui.data_mut(|data| data.insert_temp(id, true));
    }
}

fn operations(ui: &mut Ui, inventory: &Inventory, device: &Device, busy: bool) -> Option<Action> {
    let mut action = None;
    let disabled = device.state() == State::Disabled;
    let main = if disabled {
        Operation::Enable
    } else {
        Operation::DisableUntilRestart
    };
    let allowed = inventory.check(device, main);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        if device.present {
            let label = if disabled {
                "Reativar…"
            } else {
                "Desativar…"
            };
            let button = ui.add_enabled(allowed.is_ok() && !busy, Button::new(label));
            if button.clicked() {
                action = Some(Action::Ask(device.id.clone(), main));
            }
        }
        if let Some(unit) = inventory.ejectable(device) {
            let allowed = inventory.check(unit, Operation::Eject);
            let button = ui.add_enabled(allowed.is_ok() && !busy, Button::new("Ejetar…"));
            if button.clicked() {
                action = Some(Action::Ask(unit.id.clone(), Operation::Eject));
            }
        }
        if ui.button("Abrir no Windows").clicked() {
            action = Some(Action::OpenInWindows(device.id.clone()));
        }
    });
    if let Err(reason) = allowed.as_ref()
        && device.present
    {
        let text = RichText::new(reason).font(theme::sans(12.5));
        ui.label(text.color(palette(ui).muted));
    }
    action
}

fn events(ui: &mut Ui, page: &mut Devices) {
    let p = palette(ui);
    let mut selected = None;
    panel(ui, "Mudanças desde que o aplicativo abriu", |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        if page.events.is_empty() {
            let text = "Nada foi conectado ou desconectado.";
            ui.label(RichText::new(text).color(p.muted));
        }
        for event in &page.events {
            let change = match event.change {
                Change::Connected => "Conectado",
                Change::Disconnected => "Desconectado",
                Change::State(state) => state.label(),
            };
            let label = event.at.format("%H:%M:%S").to_string();
            let text = format!("{change}: {}", event.name);
            if value_row(ui, &label, text, p.text, true, None).clicked() {
                selected = Some(event.id.clone());
            }
        }
    });
    if selected.is_some() {
        page.selected = selected;
    }
}

/// Janela de confirmação, com o impacto de cada operação.
pub fn confirmation(ui: &Ui, state: &mut AppState) {
    let page = &mut state.devices;
    let Some(request) = &mut page.request else {
        return;
    };
    let (title, button) = match request.operation {
        Operation::Disable | Operation::DisableUntilRestart => ("Desativar", "Desativar"),
        Operation::Enable => ("Reativar", "Reativar"),
        Operation::Eject => ("Ejetar", "Ejetar"),
    };
    let title = format!("{title} {}", request.name);
    let (mut confirmed, mut cancelled) = (false, false);
    let closed = dialog(ui, &title, 480.0, |ui| {
        let p = palette(ui);
        let text = |text: &str| RichText::new(text).color(p.text);
        ui.label(text(request.impact));
        if !request.dependents.is_empty() {
            const SHOWN: usize = 6;
            let names = request.dependents.iter().take(SHOWN).cloned();
            let mut names = names.collect::<Vec<_>>().join(", ");
            let rest = request.dependents.len().saturating_sub(SHOWN);
            if rest > 0 {
                names += &format!(" e mais {rest}");
            }
            ui.add_space(4.0);
            ui.label(text(&format!("Param junto com ele: {names}.")));
        }
        ui.add_space(6.0);
        let disabling = matches!(
            request.operation,
            Operation::Disable | Operation::DisableUntilRestart
        );
        if disabling {
            let options = [
                (Operation::DisableUntilRestart, "Até reiniciar o computador"),
                (Operation::Disable, "Até eu reativar"),
            ];
            let options = options.map(|(operation, label)| (operation, label.to_owned()));
            choices(ui, "duracao", &mut request.operation, options);
        }
        if request.operation != Operation::Eject {
            let note = "O Windows vai pedir a sua autorização de administrador.";
            ui.label(RichText::new(note).font(theme::sans(12.5)).color(p.muted));
        }
        dialog_buttons(ui, |ui| {
            let size = vec2(0.0, 28.0);
            let color = if disabling { p.critical } else { theme::CYAN };
            let main = Button::new(button).min_size(size);
            confirmed = ui.add(main.stroke(Stroke::new(1.5, color))).clicked();
            cancelled = ui.add(Button::new("Cancelar").min_size(size)).clicked();
        });
    });
    if confirmed {
        page.confirm();
    } else if closed || cancelled {
        page.request = None;
    }
}
