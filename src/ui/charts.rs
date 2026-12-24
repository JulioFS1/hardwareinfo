//! Gráficos de linha do histórico. Lacunas interrompem a linha.

use std::collections::VecDeque;

use chrono::{DateTime, Local, TimeDelta, Utc};
use eframe::egui::{Align2, Id, Painter, Pos2, Rect, Sense, Stroke, Ui, pos2, vec2};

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

    fn at(&self, x: f32) -> DateTime<Utc> {
        let age = (self.rect.right() - x) / self.rect.width();
        let seconds = f64::from(age) * self.window.as_seconds_f64();
        self.end - TimeDelta::milliseconds((seconds * 1e3) as i64)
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

/// Topo da escala: 100 para percentuais e, nas demais unidades, um número
/// redondo acima do maior valor.
fn ceiling(points: &VecDeque<Point>, unit: Unit) -> f64 {
    if unit == Unit::Percent {
        return 100.0;
    }
    let values = points.iter().filter_map(|p| p.value);
    let max = values.fold(0.0, f64::max);
    // Memória usa múltiplos de 1024, para que os rótulos fiquem redondos.
    let base = if unit == Unit::Bytes {
        1024f64.powi(max.max(1.0).log(1024.0) as i32)
    } else {
        1.0
    };
    round_up(max / base) * base
}

/// Próximo valor da sequência 1, 2, 4, 5, 8, 10 vezes uma potência de dez.
/// Todos se dividem em quatro marcas de leitura fácil.
fn round_up(value: f64) -> f64 {
    if value <= 1.0 {
        return 1.0;
    }
    let power = 10f64.powi(value.log10().floor() as i32);
    let steps = [1.0, 2.0, 4.0, 5.0, 8.0, 10.0];
    let step = steps.into_iter().find(|s| s * power >= value);
    step.unwrap_or(10.0) * power
}

/// Miniatura sem eixos, para os indicadores do dashboard, com os últimos 60
/// segundos.
pub fn sparkline(painter: &Painter, rect: Rect, points: &VecDeque<Point>, unit: Unit) {
    let scale = Scale {
        rect,
        end: points.back().map_or_else(Utc::now, |p| p.at),
        window: TimeDelta::seconds(60),
        max: ceiling(points, unit),
    };
    scale.paint(painter, points, 1.5);
}

/// Instante sob o cursor, compartilhado entre os gráficos da página.
fn shared_cursor() -> Id {
    Id::unique("cursor dos gráficos")
}

/// Período de um gráfico, até a última leitura ou até um instante dado.
#[derive(Clone, Copy)]
pub struct Window {
    pub span: TimeDelta,
    pub end: Option<DateTime<Utc>>,
}

impl Window {
    pub fn until_last(span: TimeDelta) -> Self {
        Self { span, end: None }
    }

    fn start_label(self) -> String {
        match (
            self.span.num_minutes(),
            self.span.num_hours(),
            self.span.num_days(),
        ) {
            (.., days @ 2..) => format!("-{days} dias"),
            (_, hours @ 1.., _) if self.end.is_some() => format!("-{hours} h"),
            (minutes, ..) => format!("-{minutes} min"),
        }
    }

    fn time_format(self) -> &'static str {
        match self.end {
            // O disco guarda um valor por minuto.
            Some(_) => "%d/%m %H:%M",
            None => "%H:%M:%S",
        }
    }
}

/// Gráfico com eixos e leitura sob o cursor.
pub fn history(ui: &mut Ui, points: &VecDeque<Point>, window: Window, height: f32, unit: Unit) {
    const BOTTOM: f32 = 20.0;
    let p = palette(ui);
    let size = vec2(ui.available_width(), height);
    let (area, response) = ui.allocate_exact_size(size, Sense::hover());
    let left = if unit == Unit::Percent { 44.0 } else { 78.0 };
    let rect = Rect::from_min_max(area.min + vec2(left, 6.0), area.max - vec2(1.0, BOTTOM));
    let painter = ui.painter_at(area);
    let scale = Scale {
        rect,
        end: window
            .end
            .or(points.back().map(|p| p.at))
            .unwrap_or_else(Utc::now),
        window: window.span,
        max: ceiling(points, unit),
    };
    // Um gráfico baixo não comporta cinco rótulos.
    let marks = if height < 150.0 { 2 } else { 4 };
    for mark in 0..=marks {
        let value = scale.max * f64::from(mark) / f64::from(marks);
        let label = match unit {
            Unit::Percent => format!("{value:.0}%"),
            unit => format::number(value, unit),
        };
        let y = scale.y(value);
        painter.hline(rect.x_range(), y, Stroke::new(1.0, p.border));
        let position = pos2(rect.left() - 7.0, y);
        painter.text(
            position,
            Align2::RIGHT_CENTER,
            label,
            theme::mono(11.0),
            p.muted,
        );
    }
    let labels = [
        (rect.left(), Align2::LEFT_BOTTOM, window.start_label()),
        (rect.right(), Align2::RIGHT_BOTTOM, "agora".to_owned()),
    ];
    for (x, align, text) in labels {
        let position = pos2(x, area.bottom());
        painter.text(position, align, text, theme::mono(11.0), p.muted);
    }
    scale.paint(&painter, points, 2.0);

    // Vale o quadro atual ou o anterior: os gráficos acima do cursor já foram
    // desenhados quando ele é lido.
    let frame = ui.ctx().cumulative_frame_nr();
    let hovered = response.hover_pos().filter(|c| rect.contains(*c));
    if let Some(cursor) = hovered {
        let at = scale.at(cursor.x);
        ui.data_mut(|d| d.insert_temp(shared_cursor(), (frame, at)));
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(100));
    }
    let shared: Option<(u64, DateTime<Utc>)> = ui.data(|d| d.get_temp(shared_cursor()));
    let Some((_, at)) = shared.filter(|(seen, _)| frame - seen <= 1) else {
        return;
    };
    let visible = points.iter().filter(|p| scale.x(p.at) >= rect.left());
    let Some(point) = visible.min_by_key(|point| (point.at - at).abs()) else {
        return;
    };
    let x = scale.x(point.at);
    // Longe de qualquer leitura não há o que mostrar.
    if (x - scale.x(at)).abs() > 24.0 {
        return;
    }
    painter.vline(x, rect.y_range(), Stroke::new(1.0, p.muted));
    let value = match point.value {
        Some(value) => {
            let center = pos2(x, scale.y(value));
            painter.circle(center, 4.0, theme::CYAN, Stroke::new(2.0, p.surface));
            format::number(value, unit)
        }
        None => "Sem leitura".into(),
    };
    if hovered.is_some() {
        let time = point.at.with_timezone(&Local).format(window.time_format());
        response.on_hover_text_at_pointer(format!("{value}\n{time}"));
        return;
    }
    // Nos outros gráficos, o valor acompanha a linha, do lado que couber.
    let (align, offset) = if x > rect.center().x {
        (Align2::RIGHT_TOP, -8.0)
    } else {
        (Align2::LEFT_TOP, 8.0)
    };
    let galley = painter.layout_no_wrap(value, theme::mono(12.0), p.text);
    let label = align.anchor_size(pos2(x + offset, rect.top()), galley.size());
    painter.rect_filled(label.expand(3.0), 0.0, p.surface);
    painter.galley(label.min, galley, p.text);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scales_end_on_round_numbers_above_the_data() {
        let points = |value| {
            VecDeque::from([Point {
                at: Utc::now(),
                value,
            }])
        };
        assert_eq!(ceiling(&points(Some(3.0)), Unit::Percent), 100.0);
        assert_eq!(ceiling(&points(Some(5_100.0)), Unit::Megahertz), 8_000.0);
        assert_eq!(ceiling(&points(Some(41.0)), Unit::Celsius), 50.0);
        assert_eq!(ceiling(&points(None), Unit::Watt), 1.0);
        let gib = 1024f64.powi(3);
        assert_eq!(ceiling(&points(Some(14.1 * gib)), Unit::Bytes), 20.0 * gib);
    }
}
