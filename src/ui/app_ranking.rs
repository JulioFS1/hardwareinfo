//! Aplicativos que mais usam CPU, RAM, GPU e VRAM, lado a lado.

use eframe::egui::{Align2, Rect, RichText, Sense, TextEdit, Ui, pos2, vec2};

use super::{
    theme::{self, palette},
    treemap::elide,
    widgets::{GAP, bar, choices, copy_menu, headline, panel, toggle},
};
use crate::{
    app::{
        format,
        ranking::{self, App, ROW_CHOICES, Resource},
        state::AppState,
    },
    collectors::PROCESS_PREFIX,
    core::metrics::{Metric, MetricSample, Outcome, metric},
};

pub fn show(ui: &mut Ui, state: &mut AppState) {
    let clicked = panel(ui, "Uso por aplicativo", |ui| {
        controls(ui, state);
        ui.add_space(4.0);
        let view = &state.settings.apps;
        let apps = ranking::filtered(&state.store, &state.app_filter, view.hide_system);
        let shown = Resource::ALL.into_iter();
        let shown: Vec<_> = shown.filter(|r| view.resources.contains(r)).collect();
        if shown.is_empty() {
            let hint = "Escolha ao menos um recurso acima.";
            ui.label(RichText::new(hint).color(palette(ui).muted));
            return None;
        }
        ui.spacing_mut().item_spacing.x = 2.0 * GAP;
        ui.columns(shown.len(), |columns| {
            let mut clicked = None;
            for (ui, resource) in columns.iter_mut().zip(shown) {
                clicked = column(ui, state, &apps, resource).or(clicked);
            }
            clicked
        })
    });
    if let Some(name) = clicked {
        state.closing.open(name);
    }
}

fn controls(ui: &mut Ui, state: &mut AppState) {
    let mut settings = state.settings.clone();
    let view = &mut settings.apps;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let hint = "Filtrar: chrome, -discord";
        let field = TextEdit::singleline(&mut state.app_filter)
            .hint_text(hint)
            .desired_width(210.0);
        ui.add(field).on_hover_text(
            "Separe os nomes por vírgula. Com um hífen antes, o aplicativo fica escondido.",
        );
        for resource in Resource::ALL {
            let selected = view.resources.contains(&resource);
            if toggle(ui, resource.label(), selected).clicked() {
                if selected {
                    view.resources.retain(|r| *r != resource);
                } else {
                    view.resources.push(resource);
                }
            }
        }
        ui.add_space(6.0);
        if toggle(ui, "Ocultar processos do Windows", view.hide_system).clicked() {
            view.hide_system = !view.hide_system;
        }
        ui.add_space(6.0);
        let options = ROW_CHOICES.map(|rows| (rows, format!("{rows}")));
        choices(ui, "linhas", &mut view.rows, options);
    });
    let hint = "Clique em um aplicativo para ver os processos ou fechá-lo.";
    let text = RichText::new(hint).font(theme::sans(12.5));
    ui.label(text.color(palette(ui).muted));
    state.update_settings(settings);
}

/// Devolve o aplicativo em que o usuário clicou.
fn column(ui: &mut Ui, state: &AppState, apps: &[App], resource: Resource) -> Option<String> {
    let p = palette(ui);
    ui.spacing_mut().item_spacing.y = 0.0;
    let (device, name) = resource.total();
    let (value, warning) = headline(state, &device, name);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::hover());
    let painter = ui.painter_at(rect);
    let y = rect.top() + 14.0;
    let (left, right) = (pos2(rect.left(), y), pos2(rect.right(), y));
    let font = theme::semibold(13.0);
    painter.text(left, Align2::LEFT_CENTER, resource.label(), font, p.text);
    let total = warning.map(str::to_owned).or(value);
    let total = total.unwrap_or_else(|| "—".into());
    let font = theme::mono_medium(14.0);
    painter.text(right, Align2::RIGHT_CENTER, total, font, p.text);
    let track = Rect::from_min_max(
        pos2(rect.left(), rect.top() + 27.0),
        pos2(rect.right(), rect.top() + 31.0),
    );
    let usage = state.store.latest(&device, name);
    bar(&painter, track, usage.and_then(MetricSample::number), p);

    let rows = ranking::ranked(&state.store, apps, resource);
    if rows.is_empty() {
        let text = nothing(state, resource.per_app());
        ui.label(RichText::new(text).font(theme::sans(12.5)).color(p.muted));
    }
    let capacity = resource.capacity(&state.store);
    let mut clicked = None;
    for (app, sample) in rows.iter().take(state.settings.apps.rows) {
        if row(ui, state, app, sample, capacity) {
            clicked = Some(app.name.clone());
        }
    }
    let hidden = rows.len().saturating_sub(state.settings.apps.rows);
    if hidden > 0 {
        let text = format!("e mais {hidden}");
        ui.label(RichText::new(text).font(theme::sans(12.0)).color(p.muted));
    }
    clicked
}

/// Por que a lista está vazia.
fn nothing(state: &AppState, name: Metric) -> String {
    let apps = state.store.devices(PROCESS_PREFIX);
    if apps.is_empty() {
        let collectors = &mut state.collectors();
        return match collectors.find(|(info, _)| info.id == "processes") {
            Some((_, health)) => format!("Sem leitura: {health}"),
            None => "Aguardando leitura".into(),
        };
    }
    let first = apps.iter().find_map(|app| state.store.latest(app, name));
    match first.map(MetricSample::outcome) {
        Some(Outcome::Missing { status, .. }) => status.label().into(),
        _ if state.app_filter.trim().is_empty() => "Nenhum aplicativo em uso".into(),
        _ => "Nenhum resultado para o filtro".into(),
    }
}

fn row(
    ui: &mut Ui,
    state: &AppState,
    app: &App,
    sample: &MetricSample,
    capacity: Option<f64>,
) -> bool {
    let p = palette(ui);
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::click());
    let painter = ui.painter_at(rect);
    if response.hovered() {
        painter.rect_filled(rect, 0.0, p.background);
    }
    let y = rect.top() + 11.0;
    let value = format::sample(sample).unwrap_or_default();
    let right = pos2(rect.right(), y);
    let value = painter.text(
        right,
        Align2::RIGHT_CENTER,
        value,
        theme::mono(12.0),
        p.text,
    );
    let font = theme::sans(12.5);
    let short = elide(
        ui,
        &app.name,
        font.clone(),
        value.left() - rect.left() - 8.0,
    );
    let left = pos2(rect.left(), y);
    painter.text(left, Align2::LEFT_CENTER, short, font, p.text);
    let track = Rect::from_min_max(
        pos2(rect.left(), rect.top() + 21.0),
        pos2(rect.right(), rect.top() + 23.0),
    );
    let share = sample.number().zip(capacity);
    let share = share.map(|(value, capacity)| value / capacity * 100.0);
    bar(&painter, track, share, p);
    let clicked = response.clicked();
    copy_menu(&response, &details(state, app));
    if response.hovered() {
        let hint = "Clique para ver os processos ou fechar";
        response.on_hover_text_at_pointer(format!("{}\n{hint}", details(state, app)));
    }
    clicked
}

/// Uso dos quatro recursos pelo mesmo aplicativo.
fn details(state: &AppState, app: &App) -> String {
    let processes = state.text(&app.device, metric::PROCESS_COUNT);
    let mut text = app.name.clone();
    if let Some(count) = processes {
        text += &format!("\nProcessos: {count}");
    }
    for resource in Resource::ALL {
        let value = state.text(&app.device, resource.per_app());
        let value = value.unwrap_or_else(|| "sem uso".into());
        text += &format!("\n{}: {value}", resource.label());
    }
    text
}
