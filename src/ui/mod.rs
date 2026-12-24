//! Interface em egui. Lê o [`AppState`] e nunca consulta o hardware.

mod alerts;
mod app_ranking;
mod charts;
mod closing;
mod cpu;
mod dashboard;
mod devices;
mod diagnostics;
mod disk_map;
mod file_list;
mod gpu;
mod icons;
mod memory;
mod monitoring;
mod motherboard;
mod network;
mod planned;
mod power;
mod sensors;
mod settings;
mod shell;
mod storage;
mod system;
mod theme;
mod treemap;
mod widgets;

use std::{sync::Arc, time::Duration};

use eframe::egui;

use crate::app::{navigation::Page, settings::Settings, state::AppState};

/// Atualiza a idade das leituras mesmo sem eventos novos.
const IDLE_REPAINT: Duration = Duration::from_secs(1);

pub fn run() -> eframe::Result {
    let viewport = egui::ViewportBuilder::default()
        .with_title("Hardware Monitor")
        .with_app_id("hardware-monitor")
        .with_icon(icons::window_icon())
        .with_inner_size([1280.0, 720.0])
        .with_min_inner_size([960.0, 600.0]);
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    eframe::run_native(
        "Hardware Monitor",
        options,
        Box::new(|cc| Ok(Box::new(HardwareMonitor::new(&cc.egui_ctx)))),
    )
}

struct HardwareMonitor {
    state: AppState,
    /// Preferências já aplicadas ao egui.
    applied: Option<Settings>,
}

impl HardwareMonitor {
    fn new(ctx: &egui::Context) -> Self {
        theme::install(ctx);
        let repaint = ctx.clone();
        Self {
            state: AppState::new(Arc::new(move || repaint.request_repaint())),
            applied: None,
        }
    }
}

impl eframe::App for HardwareMonitor {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.state.poll();
        if self.applied.as_ref() != Some(&self.state.settings) {
            theme::apply(ctx, &self.state.settings);
            self.applied = Some(self.state.settings.clone());
        }
        ctx.request_repaint_after(IDLE_REPAINT);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let state = &mut self.state;
        shell::sidebar(ui, state);
        shell::header(ui, state);
        shell::content(ui, state.page, |ui| match state.page {
            Page::Dashboard => dashboard::show(ui, state),
            Page::System => system::show(ui, state),
            Page::Cpu => cpu::show(ui, state),
            Page::Memory => memory::show(ui, state),
            Page::Gpu => gpu::show(ui, state),
            Page::Motherboard => motherboard::show(ui, state),
            Page::Storage => storage::show(ui, state),
            Page::Sensors => sensors::show(ui, state),
            Page::Devices => devices::show(ui, state),
            Page::Network => network::show(ui, state),
            Page::Power => power::show(ui, state),
            Page::Monitoring => monitoring::show(ui, state),
            Page::Diagnostics => diagnostics::show(ui, state),
            Page::Settings => settings::show(ui, state),
            page => planned::show(ui, state, page),
        });
        closing::show(ui, state);
        devices::confirmation(ui, state);
        widgets::copied_notice(ui);
    }
}
