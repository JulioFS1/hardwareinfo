//! Ícones lineares próprios, desenhados em uma grade de 24 x 24.
//!
//! São dados vetoriais, com um só traço, para que todos sigam o mesmo padrão
//! e fiquem nítidos em qualquer escala.

use std::f32::consts::{PI, TAU};

use eframe::egui::{Color32, IconData, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, pos2, vec2};

use crate::app::navigation::Page;

enum Mark {
    Line(&'static [(f32, f32)]),
    Box(f32, f32, f32, f32),
    Circle(f32, f32, f32),
    /// Centro e raios horizontal e vertical.
    Ellipse(f32, f32, f32, f32),
    /// Semicírculo superior: centro e raio.
    Arch(f32, f32, f32),
    /// Engrenagem de oito dentes: centro, raio externo e raio interno.
    Gear(f32, f32, f32, f32),
}
use Mark::{Arch as Ar, Box as Bx, Circle as Ci, Ellipse as El, Gear as Ge, Line as Ln};

pub struct Icon(&'static [Mark]);

const DASHBOARD: Icon = Icon(&[
    Bx(4.0, 4.0, 11.0, 13.0),
    Bx(4.0, 16.0, 11.0, 20.0),
    Bx(14.0, 4.0, 20.0, 8.0),
    Bx(14.0, 11.0, 20.0, 20.0),
]);
const SYSTEM: Icon = Icon(&[
    Bx(3.0, 4.0, 21.0, 17.0),
    Ln(&[(3.0, 14.0), (21.0, 14.0)]),
    Ln(&[(10.0, 17.0), (9.0, 21.0)]),
    Ln(&[(14.0, 17.0), (15.0, 21.0)]),
    Ln(&[(7.0, 21.0), (17.0, 21.0)]),
]);
pub const CPU: Icon = Icon(&[
    Bx(6.0, 6.0, 18.0, 18.0),
    Bx(10.0, 10.0, 14.0, 14.0),
    Ln(&[(9.0, 3.0), (9.0, 6.0)]),
    Ln(&[(15.0, 3.0), (15.0, 6.0)]),
    Ln(&[(9.0, 18.0), (9.0, 21.0)]),
    Ln(&[(15.0, 18.0), (15.0, 21.0)]),
    Ln(&[(3.0, 9.0), (6.0, 9.0)]),
    Ln(&[(3.0, 15.0), (6.0, 15.0)]),
    Ln(&[(18.0, 9.0), (21.0, 9.0)]),
    Ln(&[(18.0, 15.0), (21.0, 15.0)]),
]);
const MEMORY: Icon = Icon(&[
    Ln(&[
        (2.0, 7.0),
        (22.0, 7.0),
        (22.0, 17.0),
        (13.0, 17.0),
        (13.0, 15.0),
        (11.0, 15.0),
        (11.0, 17.0),
        (2.0, 17.0),
        (2.0, 7.0),
    ]),
    Bx(5.0, 10.0, 8.0, 13.0),
    Bx(10.5, 10.0, 13.5, 13.0),
    Bx(16.0, 10.0, 19.0, 13.0),
]);
const GPU: Icon = Icon(&[
    Ln(&[(3.0, 4.0), (3.0, 20.0)]),
    Bx(3.0, 6.0, 22.0, 16.0),
    Ci(9.0, 11.0, 2.8),
    Ci(16.5, 11.0, 2.8),
    Ln(&[(7.0, 16.0), (7.0, 19.0), (15.0, 19.0), (15.0, 16.0)]),
]);
const MOTHERBOARD: Icon = Icon(&[
    Bx(3.0, 3.0, 21.0, 21.0),
    Bx(6.0, 6.0, 12.0, 12.0),
    Ln(&[(15.0, 6.0), (15.0, 12.0)]),
    Ln(&[(18.0, 6.0), (18.0, 12.0)]),
    Ln(&[(6.0, 15.5), (18.0, 15.5)]),
    Ln(&[(6.0, 18.0), (14.0, 18.0)]),
]);
const STORAGE: Icon = Icon(&[
    Bx(3.0, 4.0, 21.0, 11.0),
    Bx(3.0, 13.0, 21.0, 20.0),
    Ci(6.8, 7.5, 0.9),
    Ci(6.8, 16.5, 0.9),
    Ln(&[(11.0, 7.5), (18.0, 7.5)]),
    Ln(&[(11.0, 16.5), (18.0, 16.5)]),
]);
pub const SENSORS: Icon = Icon(&[
    Ln(&[(6.5, 13.9), (6.5, 3.0), (11.5, 3.0), (11.5, 13.9)]),
    Ci(9.0, 17.0, 3.9),
    Ln(&[(9.0, 8.0), (9.0, 17.0)]),
    Ln(&[(14.0, 5.0), (18.0, 5.0)]),
    Ci(19.6, 5.0, 1.5),
    Ln(&[(14.0, 10.0), (16.0, 10.0)]),
    Ci(17.6, 10.0, 1.5),
]);
const DEVICES: Icon = Icon(&[
    Bx(8.0, 3.0, 16.0, 9.0),
    Ln(&[(12.0, 9.0), (12.0, 16.5)]),
    Ln(&[(5.0, 16.5), (5.0, 12.5), (19.0, 12.5), (19.0, 16.5)]),
    Ci(5.0, 18.7, 2.1),
    Ci(12.0, 18.7, 2.1),
    Ci(19.0, 18.7, 2.1),
]);
const NETWORK: Icon = Icon(&[
    Ci(12.0, 12.0, 9.0),
    El(12.0, 12.0, 4.2, 9.0),
    Ln(&[(3.0, 12.0), (21.0, 12.0)]),
]);
pub const POWER: Icon = Icon(&[
    Bx(2.0, 7.0, 19.0, 17.0),
    Ln(&[(22.0, 10.0), (22.0, 14.0)]),
    Ln(&[(11.5, 9.0), (8.5, 12.0), (12.5, 12.0), (9.5, 15.0)]),
]);
const MONITORING: Icon = Icon(&[
    Ln(&[(3.0, 3.0), (3.0, 21.0), (21.0, 21.0)]),
    Ln(&[(6.0, 15.0), (10.0, 10.0), (14.0, 13.0), (20.0, 5.0)]),
]);
const OVERLAY: Icon = Icon(&[
    Bx(3.0, 4.0, 21.0, 17.0),
    Ln(&[(8.0, 21.0), (16.0, 21.0)]),
    Bx(6.0, 7.0, 13.0, 12.5),
    Ln(&[(8.0, 9.75), (11.0, 9.75)]),
]);
const BENCHMARKS: Icon = Icon(&[
    Ar(12.0, 15.0, 9.0),
    Ln(&[(3.0, 15.0), (3.0, 19.0), (21.0, 19.0), (21.0, 15.0)]),
    Ln(&[(12.0, 15.0), (16.5, 10.5)]),
    Ln(&[(6.5, 15.0), (8.0, 15.0)]),
    Ln(&[(12.0, 9.5), (12.0, 11.0)]),
]);
const FINGERPRINT: Icon = Icon(&[
    Ln(&[(3.0, 7.0), (3.0, 3.0), (7.0, 3.0)]),
    Ln(&[(17.0, 3.0), (21.0, 3.0), (21.0, 7.0)]),
    Ln(&[(21.0, 17.0), (21.0, 21.0), (17.0, 21.0)]),
    Ln(&[(7.0, 21.0), (3.0, 21.0), (3.0, 17.0)]),
    Ar(12.0, 12.0, 5.6),
    Ln(&[(6.4, 12.0), (6.4, 15.0)]),
    Ln(&[(17.6, 12.0), (17.6, 15.0)]),
    Ar(12.0, 12.0, 2.8),
    Ln(&[(9.2, 12.0), (9.2, 17.0)]),
    Ln(&[(14.8, 12.0), (14.8, 17.0)]),
    Ln(&[(12.0, 12.0), (12.0, 17.5)]),
]);
const REPORTS: Icon = Icon(&[
    Ln(&[
        (15.0, 3.0),
        (5.0, 3.0),
        (5.0, 21.0),
        (19.0, 21.0),
        (19.0, 7.0),
        (15.0, 3.0),
        (15.0, 7.0),
        (19.0, 7.0),
    ]),
    Ln(&[(8.0, 11.0), (16.0, 11.0)]),
    Ln(&[(8.0, 14.0), (16.0, 14.0)]),
    Ln(&[(8.0, 17.0), (13.0, 17.0)]),
]);
const DIAGNOSTICS: Icon = Icon(&[
    Ci(10.5, 10.5, 7.0),
    Ln(&[(15.5, 15.5), (21.0, 21.0)]),
    Ln(&[(7.3, 10.7), (9.7, 13.0), (13.8, 8.3)]),
]);
const SETTINGS: Icon = Icon(&[Ge(12.0, 12.0, 9.6, 7.0), Ci(12.0, 12.0, 3.0)]);
pub const COLLAPSE: Icon = Icon(&[
    Bx(3.0, 4.0, 21.0, 20.0),
    Ln(&[(9.0, 4.0), (9.0, 20.0)]),
    Ln(&[(17.0, 9.0), (14.0, 12.0), (17.0, 15.0)]),
]);
pub const EXPAND: Icon = Icon(&[
    Bx(3.0, 4.0, 21.0, 20.0),
    Ln(&[(9.0, 4.0), (9.0, 20.0)]),
    Ln(&[(14.0, 9.0), (17.0, 12.0), (14.0, 15.0)]),
]);

pub fn for_page(page: Page) -> &'static Icon {
    match page {
        Page::Dashboard => &DASHBOARD,
        Page::System => &SYSTEM,
        Page::Cpu => &CPU,
        Page::Memory => &MEMORY,
        Page::Gpu => &GPU,
        Page::Motherboard => &MOTHERBOARD,
        Page::Storage => &STORAGE,
        Page::Sensors => &SENSORS,
        Page::Devices => &DEVICES,
        Page::Network => &NETWORK,
        Page::Power => &POWER,
        Page::Monitoring => &MONITORING,
        Page::Overlay => &OVERLAY,
        Page::Benchmarks => &BENCHMARKS,
        Page::Fingerprint => &FINGERPRINT,
        Page::Reports => &REPORTS,
        Page::Diagnostics => &DIAGNOSTICS,
        Page::Settings => &SETTINGS,
    }
}

impl Icon {
    pub fn paint(&self, painter: &Painter, center: Pos2, size: f32, color: Color32) {
        let scale = size / 24.0;
        let stroke = Stroke::new(1.3, color);
        let origin = center - vec2(size, size) / 2.0;
        let at = |x: f32, y: f32| origin + vec2(x, y) * scale;
        for mark in self.0 {
            match *mark {
                Ln(points) => {
                    let points = points.iter().map(|&(x, y)| at(x, y)).collect();
                    painter.line(points, stroke);
                }
                Bx(x0, y0, x1, y1) => {
                    let rect = Rect::from_min_max(at(x0, y0), at(x1, y1));
                    painter.rect_stroke(rect, 0.0, stroke, StrokeKind::Middle);
                }
                Ci(x, y, r) => {
                    painter.circle_stroke(at(x, y), r * scale, stroke);
                }
                El(x, y, rx, ry) => {
                    let radius = vec2(rx, ry) * scale;
                    painter.add(Shape::ellipse_stroke(at(x, y), radius, stroke));
                }
                Ar(x, y, r) => {
                    let points = (0..=16).map(|step| {
                        let (sin, cos) = (PI + PI * step as f32 / 16.0).sin_cos();
                        at(x + r * cos, y + r * sin)
                    });
                    painter.line(points.collect(), stroke);
                }
                Ge(x, y, outer, inner) => {
                    let points = gear(outer, inner).map(|(dx, dy)| at(x + dx, y + dy));
                    painter.add(Shape::closed_line(points.collect(), stroke));
                }
            }
        }
    }
}

fn gear(outer: f32, inner: f32) -> impl Iterator<Item = (f32, f32)> {
    const TEETH: u8 = 8;
    // Frações do passo de cada dente: base, topo, topo, base.
    const PROFILE: [f32; 4] = [-0.27, -0.17, 0.17, 0.27];
    (0..TEETH).flat_map(move |tooth| {
        PROFILE
            .into_iter()
            .enumerate()
            .map(move |(corner, offset)| {
                let angle = TAU * (f32::from(tooth) + offset) / f32::from(TEETH);
                let radius = if matches!(corner, 1 | 2) {
                    outer
                } else {
                    inner
                };
                (radius * angle.cos(), radius * angle.sin())
            })
    })
}

/// Ícone da janela: o mesmo processador, em pixels.
pub fn window_icon() -> IconData {
    const SIZE: usize = 48;
    let mut rgba = Vec::with_capacity(SIZE * SIZE * 4);
    let on_mark = |p: Pos2| {
        CPU.0.iter().any(|mark| match *mark {
            Bx(x0, y0, x1, y1) => {
                let rect = Rect::from_min_max(pos2(x0, y0), pos2(x1, y1));
                rect.expand(0.75).contains(p) && !rect.shrink(0.75).contains(p)
            }
            Ln(points) => {
                let ends = points.iter().map(|&(x, y)| pos2(x, y));
                Rect::from_points(&ends.collect::<Vec<_>>())
                    .expand(0.75)
                    .contains(p)
            }
            _ => false,
        })
    };
    for y in 0..SIZE {
        for x in 0..SIZE {
            let p = pos2(x as f32 + 0.5, y as f32 + 0.5) * (24.0 / SIZE as f32);
            let color = if on_mark(p) {
                Color32::WHITE
            } else {
                super::theme::NAVY
            };
            rgba.extend(color.to_array());
        }
    }
    IconData {
        rgba,
        width: SIZE as u32,
        height: SIZE as u32,
    }
}
