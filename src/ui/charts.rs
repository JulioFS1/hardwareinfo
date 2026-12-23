//! Gráficos de linha do histórico. Lacunas interrompem a linha.

use std::collections::VecDeque;

use chrono::{DateTime, Local, TimeDelta, Utc};
use eframe::egui::{Align2, Painter, Pos2, Rect, Sense, Stroke, Ui, pos2, vec2};

use super::theme::{self, palette};
use crate::{app::format, core::metrics::Unit, monitoring::history::Point};

struct Scale {
    rect: Rect,
    end: DateTime<Utc>,
    window: TimeDelta,
    max: f64,
}

impl Scale {
    fn x(&self, at: DateTime<Utc>) -> f32 {
        let age = (self.end - at).as_seconds_f32() / self.window.as_seconds_f32();
        self.rect.right() - age * self.rect.width()
    }

    fn y(&self, value: f64) -> f32 {
        let ratio = (value / self.max).clamp(0.0, 1.0) as f32;
        self.rect.bottom() - ratio * self.rect.height()
    }

    fn paint(&self, painter: &Painter, points: &VecDeque<Point>, width: f32) {
        let stroke = Stroke::new(width, theme::CYAN);
        let painter = painter.with_clip_rect(self.rect.expand(1.0));
        let mut segment: Vec<Pos2> = Vec::new();
        let flush = |segment: &mut Vec<Pos2>| match segment.as_slice() {
            [] => {}
            // Uma leitura isolada entre lacunas ainda precisa aparecer.
            [only] => {
                painter.circle_filled(*only, width, theme::CYAN);
                segment.clear();
            }
            _ => {
                painter.line(std::mem::take(segment), stroke);
            }
        };
        let mut previous: Option<DateTime<Utc>> = None;
        let max_gap = largest_regular_gap(points);
        for point in points {
            // Uma pausa no monitoramento também é uma lacuna.
            if previous.is_some_and(|at| point.at - at > max_gap) {
                flush(&mut segment);
            }
            previous = Some(point.at);
            match point.value {
                Some(value) => segment.push(pos2(self.x(point.at), self.y(value))),
                None => flush(&mut segment),
            }
        }
        flush(&mut segment);
    }
}

/// Distância acima da qual dois pontos não são ligados: três vezes a mediana
/// do espaçamento, com piso de três segundos.
fn largest_regular_gap(points: &VecDeque<Point>) -> TimeDelta {
    let mut gaps: Vec<TimeDelta> = points
        .iter()
        .zip(points.iter().skip(1))
        .map(|(a, b)| b.at - a.at)
        .collect();
    gaps.sort_unstable();
    let median = gaps.get(gaps.len() / 2).copied().unwrap_or_default();
    (median * 3).max(TimeDelta::seconds(3))
}

/// Miniatura sem eixos, para os indicadores do dashboard. Mostra os últimos
/// 60 segundos em escala de 0 a 100 %.
pub fn sparkline(painter: &Painter, rect: Rect, points: &VecDeque<Point>) {
    let scale = Scale {
        rect,
        end: points.back().map_or_else(Utc::now, |p| p.at),
        window: TimeDelta::seconds(60),
        max: 100.0,
    };
    scale.paint(painter, points, 1.5);
}

/// Gráfico de percentual com eixos e leitura sob o cursor.
pub fn percent_history(ui: &mut Ui, points: &VecDeque<Point>, window: TimeDelta, height: f32) {
    const LEFT: f32 = 44.0;
    const BOTTOM: f32 = 20.0;
    let p = palette(ui);
    let size = vec2(ui.available_width(), height);
    let (area, response) = ui.allocate_exact_size(size, Sense::hover());
    let rect = Rect::from_min_max(area.min + vec2(LEFT, 6.0), area.max - vec2(1.0, BOTTOM));
    let painter = ui.painter_at(area);
    let scale = Scale {
        rect,
        end: points.back().map_or_else(Utc::now, |p| p.at),
        window,
        max: 100.0,
    };
    for value in [0.0, 25.0, 50.0, 75.0, 100.0] {
        let y = scale.y(value);
        painter.hline(rect.x_range(), y, Stroke::new(1.0, p.border));
        painter.text(
            pos2(rect.left() - 7.0, y),
            Align2::RIGHT_CENTER,
            format!("{value:.0}%"),
            theme::mono(11.0),
            p.muted,
        );
    }
    let minutes = window.num_minutes();
    let labels = [
        (rect.left(), Align2::LEFT_BOTTOM, format!("-{minutes} min")),
        (rect.right(), Align2::RIGHT_BOTTOM, "agora".to_owned()),
    ];
    for (x, align, text) in labels {
        let position = pos2(x, area.bottom());
        painter.text(position, align, text, theme::mono(11.0), p.muted);
    }
    scale.paint(&painter, points, 2.0);

    let Some(cursor) = response.hover_pos().filter(|c| rect.contains(*c)) else {
        return;
    };
    let distance = |point: &&Point| ((scale.x(point.at) - cursor.x).abs() * 100.0) as i64;
    let visible = points.iter().filter(|p| scale.x(p.at) >= rect.left());
    let Some(point) = visible.min_by_key(distance) else {
        return;
    };
    let x = scale.x(point.at);
    // Longe de qualquer leitura não há o que mostrar.
    if (x - cursor.x).abs() > 24.0 {
        return;
    }
    painter.vline(x, rect.y_range(), Stroke::new(1.0, p.muted));
    let value = match point.value {
        Some(value) => {
            let center = pos2(x, scale.y(value));
            painter.circle(center, 4.0, theme::CYAN, Stroke::new(2.0, p.surface));
            format::number(value, Unit::Percent)
        }
        None => "Sem leitura".into(),
    };
    let time = point.at.with_timezone(&Local).format("%H:%M:%S");
    response.on_hover_text_at_pointer(format!("{value}\n{time}"));
}
