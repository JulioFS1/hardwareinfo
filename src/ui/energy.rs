//! Energia usada por período, na página de energia.

use eframe::egui::{Align2, DragValue, Rect, RichText, Sense, Ui, pos2, vec2};

use super::{
    theme::{self, palette},
    widgets::{copy_on_click, divider, panel, setting_row},
};
use crate::app::{
    energy::{PERIODS, Periods, Summary, Total},
    format,
    state::AppState,
};

pub fn show(ui: &mut Ui, state: &mut AppState) {
    panel(ui, "Energia usada", |ui| {
        let note = "Soma o consumo medido do processador e da placa de vídeo enquanto o aplicativo esteve aberto. Monitor, placa-mãe, discos e perdas da fonte ficam de fora, então a tomada fornece mais do que isto.";
        ui.label(RichText::new(note).color(palette(ui).muted));
        let muted = |ui: &mut Ui, text: &str| {
            ui.label(RichText::new(text).color(palette(ui).muted));
        };
        if state.archive.is_none() {
            let text = "Depende do histórico em disco, que está desligado ou indisponível.";
            return muted(ui, text);
        }
        let summary = match &state.energy.summary {
            None => return muted(ui, "Lendo o histórico"),
            Some(Err(error)) => return muted(ui, error),
            Some(Ok(summary)) if summary.components.is_empty() => {
                let text = "Nenhum consumo registrado. Nem todo computador informa essa medida.";
                return muted(ui, text);
            }
            Some(Ok(summary)) => summary.clone(),
        };
        let mut settings = state.settings.clone();
        setting_row(ui, "Preço do kWh", |ui| {
            let price = DragValue::new(&mut settings.energy_price)
                .range(0.0..=100.0)
                .speed(0.01)
                .prefix("R$ ")
                .fixed_decimals(2)
                .custom_parser(|text| {
                    text.trim_start_matches("R$")
                        .trim()
                        .replace(',', ".")
                        .parse()
                        .ok()
                })
                .custom_formatter(|value, _| format::decimal(value, 2));
            ui.add(price);
            muted(
                ui,
                "Está na conta de luz. Com ele, a tabela mostra o custo.",
            );
        });
        table(ui, &summary, settings.energy_price);
        chart(ui, &summary);
        state.update_settings(settings);
    });
}

fn table(ui: &mut Ui, summary: &Summary, price: f64) {
    let p = palette(ui);
    ui.spacing_mut().item_spacing.y = 0.0;
    let mut row = |label: &str, cells: [String; 3], strong: bool| {
        let size = vec2(ui.available_width(), 28.0);
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        let painter = ui.painter_at(rect);
        let y = rect.center().y;
        let (font, color) = if strong {
            (theme::medium(13.0), p.text)
        } else {
            (theme::sans(13.0), p.muted)
        };
        painter.text(
            pos2(rect.left(), y),
            Align2::LEFT_CENTER,
            label,
            font,
            color,
        );
        for (index, cell) in cells.iter().enumerate() {
            let x = rect.left() + rect.width() * (0.52 + 0.24 * index as f32);
            let font = theme::mono(12.5);
            painter.text(pos2(x, y), Align2::RIGHT_CENTER, cell, font, p.text);
        }
        divider(&painter, rect, p);
        copy_on_click(ui, response, &format!("{label}: {}", cells.join(", ")));
    };
    row("", PERIODS.map(|(name, _)| name.to_owned()), false);
    let energy = |periods: &Periods| periods.map(|total| kilowatt_hours(total.watt_hours));
    for (name, periods) in &summary.components {
        row(name, energy(periods), false);
    }
    row("Total", energy(&summary.all), true);
    if price > 0.0 {
        let cost =
            |total: Total| format!("R$ {}", format::decimal(total.watt_hours / 1e3 * price, 2));
        row("Custo", summary.all.map(cost), true);
    }
    let measured = |total: Total| format::duration(f64::from(total.minutes) * 60.0);
    row("Tempo com leitura", summary.all.map(measured), false);
}

fn kilowatt_hours(watt_hours: f64) -> String {
    if watt_hours < 1e3 {
        return format!("{} Wh", format::decimal(watt_hours, 0));
    }
    format!("{} kWh", format::decimal(watt_hours / 1e3, 2))
}

/// Uma coluna por dia.
fn chart(ui: &mut Ui, summary: &Summary) {
    let p = palette(ui);
    ui.add_space(12.0);
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), 116.0), Sense::hover());
    let painter = ui.painter_at(rect);
    let max = summary
        .days
        .iter()
        .map(|(_, value)| *value)
        .fold(1.0, f64::max);
    let area = Rect::from_min_max(rect.min + vec2(0.0, 16.0), rect.max - vec2(0.0, 18.0));
    let step = area.width() / summary.days.len().max(1) as f32;
    let hovered = response
        .hover_pos()
        .map(|at| ((at.x - area.left()) / step) as usize);
    let caption = |x, align, y, text: &str| {
        painter.text(pos2(x, y), align, text, theme::mono(11.0), p.muted);
    };
    for (index, (_, value)) in summary.days.iter().enumerate() {
        let left = area.left() + step * index as f32;
        let height = area.height() * (value / max) as f32;
        let bar = Rect::from_min_max(
            pos2(left + 2.0, area.bottom() - height),
            pos2(left + step - 2.0, area.bottom()),
        );
        let color = if hovered == Some(index) {
            p.text
        } else {
            theme::CYAN
        };
        painter.rect_filled(bar, 0.0, color);
    }
    painter.hline(area.x_range(), area.bottom(), (1.0, p.border));
    let day = |index: usize| summary.days.get(index);
    let date = |index| day(index).map_or(String::new(), |(day, _)| day.format("%d/%m").to_string());
    let bottom = rect.bottom();
    caption(area.left(), Align2::LEFT_BOTTOM, bottom, &date(0));
    caption(area.right(), Align2::RIGHT_BOTTOM, bottom, "hoje");
    let text = match hovered.and_then(|index| Some((index, day(index)?))) {
        Some((index, (_, value))) => format!("{}: {}", date(index), kilowatt_hours(*value)),
        None => format!("Por dia, até {}", kilowatt_hours(max)),
    };
    caption(area.left(), Align2::LEFT_TOP, rect.top(), &text);
}
