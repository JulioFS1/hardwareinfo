//! Painel flutuante: preferências e leituras exibidas.

use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::{
    format,
    state::AppState,
    watch::{self, Watch},
};
use crate::{
    core::{
        metrics::{DeviceId, MetricSample, SampleStatus, Unit, metric},
        overlay::{Cell, Corner, Line, Scene, Tone},
    },
    platform::Overlay,
};

pub const OPACITY_CHOICES: [u8; 4] = [55, 70, 85, 100];
pub const TEXT_CHOICES: [(u8, &str); 3] = [(13, "Pequena"), (16, "Média"), (20, "Grande")];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OverlayView {
    pub on: bool,
    pub items: Vec<Watch>,
    pub corner: Corner,
    pub opacity: u8,
    pub text_size: u8,
}

impl Default for OverlayView {
    fn default() -> Self {
        let gpu = DeviceId::numbered("gpu", 0);
        Self {
            on: false,
            items: vec![
                Watch::new(&DeviceId::CPU, metric::CPU_USAGE),
                Watch::new(&DeviceId::CPU, metric::CPU_CLOCK),
                Watch::new(&DeviceId::CPU, metric::CPU_POWER),
                Watch::new(&gpu, metric::GPU_USAGE),
                Watch::new(&gpu, metric::GPU_TEMPERATURE),
                Watch::new(&gpu, metric::GPU_POWER),
                Watch::new(&DeviceId::MEMORY, metric::MEM_USAGE),
            ],
            corner: Corner::default(),
            opacity: 85,
            text_size: 16,
        }
    }
}

impl OverlayView {
    /// Traz valores editados à mão de volta aos limites aceitos.
    pub fn sanitize(&mut self) {
        self.opacity = self.opacity.clamp(30, 100);
        self.text_size = self.text_size.clamp(10, 32);
    }
}

/// O texto muda no máximo neste ritmo, para dar tempo de ler.
const REFRESH: Duration = Duration::from_millis(900);

#[derive(Default)]
pub struct FloatingPanel {
    window: Option<Overlay>,
    shown: Option<Scene>,
    drawn_at: Option<Instant>,
    /// Por que o painel não abriu.
    pub error: Option<String>,
}

impl FloatingPanel {
    /// Abre, atualiza ou fecha o painel, conforme as preferências.
    pub fn update(&mut self, state: &AppState) {
        if !state.settings.overlay.on {
            *self = Self::default();
            return;
        }
        if self.error.is_some() {
            return;
        }
        let window = match &self.window {
            Some(window) => window,
            None => match Overlay::start() {
                Ok(window) => self.window.insert(window),
                Err(error) => {
                    self.error = Some(error.to_string());
                    return;
                }
            },
        };
        let scene = scene(state);
        let same_layout = self
            .shown
            .as_ref()
            .is_some_and(|shown| layout(shown) == layout(&scene));
        let early = self.drawn_at.is_some_and(|at| at.elapsed() < REFRESH);
        if self.shown.as_ref() == Some(&scene) || (early && same_layout) {
            return;
        }
        window.show(scene.clone());
        self.shown = Some(scene);
        self.drawn_at = Some(Instant::now());
    }
}

/// Tudo menos os valores. Uma mudança aqui aparece na hora.
fn layout(scene: &Scene) -> impl PartialEq + use<> {
    let lines: Vec<_> = scene.lines.iter().map(|l| l.cells.len()).collect();
    (lines, scene.corner, scene.opacity, scene.text_size)
}

/// Uma linha por componente, na ordem da lista de indicadores.
pub fn scene(state: &AppState) -> Scene {
    let view = &state.settings.overlay;
    let mut lines: Vec<(&str, Line)> = Vec::new();
    let mut items: Vec<_> = view.items.iter().collect();
    items.sort_by_key(|item| watch::position(&item.metric));
    for item in items {
        let cell = cell(state, item);
        match lines.iter_mut().find(|(device, _)| *device == item.device) {
            Some((_, line)) => line.cells.push(cell),
            None => {
                let line = Line {
                    name: short_name(state, &item.device),
                    cells: vec![cell],
                };
                lines.push((&item.device, line));
            }
        }
    }
    let mut lines: Vec<_> = lines.into_iter().map(|(_, line)| line).collect();
    if lines.is_empty() {
        lines.push(Line {
            name: "Nenhum indicador escolhido".into(),
            cells: Vec::new(),
        });
    }
    Scene {
        lines,
        corner: view.corner,
        opacity: view.opacity,
        text_size: view.text_size,
    }
}

fn cell(state: &AppState, item: &Watch) -> Cell {
    let device = DeviceId(item.device.clone().into());
    let metric = watch::named(&item.metric);
    let sample = metric.and_then(|metric| state.store.latest(&device, metric));
    let current = sample.filter(|s| state.status(s) == SampleStatus::Available);
    let value = current.and_then(|s| Some((s, s.number()?)));
    let alert = state
        .alerts
        .active()
        .any(|occurrence| occurrence.rule.is_about(&item.device, &item.metric));
    match value {
        Some((sample, value)) => Cell {
            text: short_value(sample, value),
            tone: if alert { Tone::Alert } else { Tone::Normal },
        },
        None => Cell {
            text: "—".into(),
            tone: Tone::Muted,
        },
    }
}

/// Sem casas decimais onde elas só fariam o número tremer.
fn short_value(sample: &MetricSample, value: f64) -> String {
    match sample.unit {
        Unit::Percent => format!("{} %", format::decimal(value, 0)),
        Unit::Watt => format!("{} W", format::decimal(value, 0)),
        unit => format::number(value, unit),
    }
}

fn short_name(state: &AppState, device: &str) -> String {
    let id = DeviceId(device.to_owned().into());
    if id == DeviceId::CPU {
        return "CPU".into();
    }
    if id == DeviceId::MEMORY {
        return "RAM".into();
    }
    let numbered = |prefix: &str, name: &str| {
        let number: u32 = device.strip_prefix(prefix)?.parse().ok()?;
        let alone = state.store.devices(prefix).len() <= 1;
        Some(if alone {
            name.to_owned()
        } else {
            format!("{name} {}", number + 1)
        })
    };
    if let Some(name) = numbered("gpu", "GPU").or_else(|| numbered("battery", "Bateria")) {
        return name;
    }
    if let Some((_, fan)) = device.split_once("/fan") {
        let number = fan.parse::<u32>().map_or(0, |n| n + 1);
        return format!("Ventoinha {number}");
    }
    let external = watch::external_name(&state.store, &id);
    let name = match external {
        Some((_, name)) => name,
        None => watch::device_name(&state.store, &id),
    };
    match name.char_indices().nth(16) {
        Some((end, _)) => format!("{}…", name[..end].trim_end()),
        None => name,
    }
}
