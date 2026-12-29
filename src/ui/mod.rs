//! Interface em egui. Lê o [`AppState`] e nunca consulta o hardware.

mod alerts;
mod app_ranking;
mod benchmarks;
mod charts;
mod closing;
mod cpu;
mod dashboard;
mod devices;
mod diagnostics;
mod disk_map;
mod energy;
mod file_list;
mod fingerprint;
mod gpu;
mod icons;
mod memory;
mod monitoring;
mod motherboard;
mod network;
mod overlay;
mod power;
mod reports;
mod safe_mode;
mod sensors;
mod settings;
mod shell;
mod storage;
mod system;
mod theme;
mod treemap;
mod widgets;

use std::{
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use eframe::egui::{self, ViewportCommand};

use crate::{
    app::{
        self,
        navigation::Page,
        opening::{Graphics, Opening},
        overlay::FloatingPanel,
        settings::Settings,
        state::AppState,
    },
    core::liveness::{self, TICK, Watchdog},
    platform::{Tray, TrayEvent, TrayMenu},
};

/// Atualiza a idade das leituras mesmo sem eventos novos.
const IDLE_REPAINT: Duration = Duration::from_secs(1);
/// Tempo de uso normal que prova que o modo gráfico funciona.
const OPENING_TRIAL: Duration = Duration::from_secs(20);
/// Tempo para o Windows aceitar o ícone antes de a janela escondida voltar.
const TRAY_PATIENCE: Duration = Duration::from_secs(60);

/// Abre a janela. Com `minimized`, só o ícone na bandeja aparece.
pub fn run(minimized: bool) -> eframe::Result {
    let opening = Opening::begin(app::data_dir().as_deref());
    let graphics = opening.graphics;
    liveness::stage("criar a janela e iniciar a placa de vídeo");
    let viewport = egui::ViewportBuilder::default()
        .with_title("Hardware Monitor")
        .with_app_id("hardware-monitor")
        .with_icon(icons::window_icon())
        .with_inner_size([1280.0, 720.0])
        .with_min_inner_size([960.0, 600.0])
        // Ela é escondida logo depois do primeiro quadro, sem tomar o foco.
        .with_active(!minimized);
    let mut options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    set_graphics(&mut options, graphics);
    eframe::run_native(
        "Hardware Monitor",
        options,
        Box::new(move |cc| {
            log_graphics(cc);
            let app = HardwareMonitor::new(&cc.egui_ctx, minimized, opening);
            Ok(Box::new(app))
        }),
    )
}

#[cfg(windows)]
fn set_graphics(options: &mut eframe::NativeOptions, graphics: Graphics) {
    use eframe::egui_wgpu::WgpuSetup;

    options.renderer = match graphics {
        Graphics::OpenGl => eframe::Renderer::Glow,
        Graphics::DirectX => eframe::Renderer::Wgpu,
    };
    // Em um notebook com duas placas, a janela não precisa da mais potente.
    if let WgpuSetup::CreateNew(setup) = &mut options.wgpu_options.wgpu_setup {
        setup.power_preference = wgpu::PowerPreference::LowPower;
    }
}

#[cfg(not(windows))]
fn set_graphics(_: &mut eframe::NativeOptions, _: Graphics) {}

/// Registra a placa que desenha a janela.
fn log_graphics(cc: &eframe::CreationContext<'_>) {
    #[cfg(windows)]
    if let Some(state) = &cc.wgpu_render_state {
        let info = state.adapter.get_info();
        tracing::info!(placa = info.name, driver = info.driver_info, "DirectX");
    }
    if let Some(gl) = &cc.gl {
        use eframe::glow::{self, HasContext};
        // SAFETY: o contexto está ativo durante a criação do aplicativo.
        let text = |name| unsafe { gl.get_parameter_string(name) };
        let (card, version) = (text(glow::RENDERER), text(glow::VERSION));
        tracing::info!(placa = card, driver = version, "OpenGL");
    }
}

/// Anota no log quando a interface ou uma consulta para de responder.
pub fn watch() {
    let run = || {
        let mut watchdog = Watchdog::default();
        loop {
            thread::sleep(TICK);
            watchdog.check();
        }
    };
    let started = thread::Builder::new().name("vigia".into()).spawn(run);
    if let Err(error) = started {
        tracing::warn!(%error, "sem o vigia da interface");
    }
}

struct HardwareMonitor {
    /// Existe até a abertura ser considerada boa.
    opening: Option<Opening>,
    opened: Instant,
    state: AppState,
    /// Preferências já aplicadas ao egui.
    applied: Option<Settings>,
    /// `None` se o sistema não oferece uma.
    tray: Option<Tray>,
    /// O que a bandeja mostra agora.
    tip: String,
    /// O que o menu da bandeja mostra agora.
    menu: TrayMenu,
    floating: FloatingPanel,
    /// Falta esconder a janela, que sempre abre visível.
    hide: bool,
    /// Quando a janela foi escondida, enquanto o ícone não aparece.
    unreachable_since: Option<Instant>,
    /// O usuário pediu para encerrar, e não só fechar a janela.
    quitting: bool,
}

impl HardwareMonitor {
    /// Só grava uma vez.
    fn opening_succeeded(&mut self) {
        if let Some(opening) = self.opening.take() {
            opening.succeeded();
        }
    }

    fn new(ctx: &egui::Context, minimized: bool, opening: Opening) -> Self {
        liveness::stage("carregar o tema");
        theme::install(ctx);
        liveness::stage("iniciar os coletores");
        let repaint = ctx.clone();
        let mut state = AppState::new(Arc::new(move || repaint.request_repaint()));
        liveness::stage("abrir os arquivos");
        state.open_files();
        liveness::stage("criar o ícone na bandeja");
        let repaint = ctx.clone();
        let tray = Tray::start(move || repaint.request_repaint());
        let tray = tray.inspect_err(|error| tracing::info!(%error, "sem ícone na bandeja"));
        let tray = tray.ok();
        let hide = minimized && tray.is_some();
        if !hide {
            state.window_shown();
        }
        liveness::stage("desenhar a primeira tela");
        Self {
            opening: Some(opening),
            opened: Instant::now(),
            state,
            applied: None,
            hide,
            tray,
            tip: String::new(),
            unreachable_since: None,
            menu: TrayMenu::default(),
            floating: FloatingPanel::default(),
            quitting: false,
        }
    }

    /// Bandeja, avisos e fechamento. Roda mesmo com a janela escondida.
    fn background(&mut self, ctx: &egui::Context) {
        let Some(tray) = &self.tray else {
            return;
        };
        if std::mem::take(&mut self.hide) {
            ctx.send_viewport_cmd(ViewportCommand::Visible(false));
            self.unreachable_since = Some(Instant::now());
        }
        // Sem o ícone, uma janela escondida não teria como voltar.
        if tray.is_visible() {
            self.unreachable_since = None;
        } else if self
            .unreachable_since
            .is_some_and(|at| at.elapsed() > TRAY_PATIENCE)
        {
            self.unreachable_since = None;
            ctx.send_viewport_cmd(ViewportCommand::Visible(true));
            self.state.window_shown();
        }
        for event in tray.try_events() {
            match event {
                TrayEvent::Open => {
                    for command in [
                        ViewportCommand::Visible(true),
                        ViewportCommand::Minimized(false),
                        ViewportCommand::Focus,
                    ] {
                        ctx.send_viewport_cmd(command);
                    }
                    self.state.window_shown();
                }
                TrayEvent::TogglePause => self.state.set_paused(!self.state.paused()),
                TrayEvent::ToggleOverlay => {
                    let mut settings = self.state.settings.clone();
                    settings.overlay.on = !settings.overlay.on;
                    self.state.update_settings(settings);
                }
                TrayEvent::Quit => {
                    self.quitting = true;
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
            }
        }
        for toast in self.state.take_toasts() {
            tray.notify(toast.title, toast.text, toast.urgent);
        }
        let menu = TrayMenu {
            paused: self.state.paused(),
            overlay: self.state.settings.overlay.on,
        };
        if menu != self.menu {
            tray.set_menu(menu);
            self.menu = menu;
        }
        let tip = self.state.tray_tip();
        if tip != self.tip {
            tray.set_tip(tip.clone());
            self.tip = tip;
        }
        let closing = ctx.input(|input| input.viewport().close_requested());
        if closing && tray.is_visible() && self.state.settings.keep_in_tray && !self.quitting {
            tracing::info!("janela fechada, o monitoramento continua na bandeja");
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(ViewportCommand::Visible(false));
        }
    }
}

impl eframe::App for HardwareMonitor {
    /// Fechar normalmente também mostra que a janela respondia.
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.opening_succeeded();
    }

    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Só o segundo quadro prova que o primeiro chegou à tela.
        if ctx.cumulative_frame_nr() == 1 {
            liveness::stage("em uso");
        }
        liveness::beat();
        // Um clique também prova que a janela funciona.
        let clicked = ctx.input(|input| input.pointer.any_click());
        if clicked || self.opened.elapsed() >= OPENING_TRIAL {
            self.opening_succeeded();
        }
        self.state.poll();
        self.background(ctx);
        self.floating.update(&self.state);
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
        shell::content(ui, state.page, |ui| {
            safe_mode::show(ui, state);
            match state.page {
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
                Page::Overlay => overlay::show(ui, state, self.floating.error.as_deref()),
                Page::Benchmarks => benchmarks::show(ui, state),
                Page::Diagnostics => diagnostics::show(ui, state),
                Page::Settings => settings::show(ui, state),
                Page::Fingerprint => fingerprint::show(ui, state),
                Page::Reports => reports::show(ui, state),
            }
        });
        closing::show(ui, state);
        devices::confirmation(ui, state);
        widgets::copied_notice(ui);
    }
}
