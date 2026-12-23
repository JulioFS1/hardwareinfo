//! Paleta, fontes e estilo, conforme a seção 4 da especificação.

use std::sync::Arc;

use eframe::egui::{
    self, Color32, Context, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Shadow,
    Stroke, TextStyle, Theme, Ui, Visuals,
};

use crate::app::settings::{Settings, ThemeChoice};

pub const NAVY: Color32 = Color32::from_rgb(0x1D, 0x2B, 0x49);
pub const NAVY_ACTIVE: Color32 = Color32::from_rgb(0x26, 0x38, 0x58);
pub const CYAN: Color32 = Color32::from_rgb(0x13, 0xAF, 0xC8);
/// Texto secundário sobre a barra lateral.
pub const NAV_TEXT: Color32 = Color32::from_rgb(0xB4, 0xC0, 0xD4);
pub const NAV_GROUP: Color32 = Color32::from_rgb(0x8A, 0x99, 0xB3);

pub const RADIUS: CornerRadius = CornerRadius::same(2);

#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub background: Color32,
    pub surface: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub border: Color32,
    /// Trilho das barras de utilização.
    pub track: Color32,
    pub ok: Color32,
    pub warning: Color32,
    pub critical: Color32,
}

const LIGHT: Palette = Palette {
    background: Color32::from_rgb(0xF4, 0xF6, 0xF8),
    surface: Color32::WHITE,
    text: Color32::from_rgb(0x17, 0x1C, 0x25),
    muted: Color32::from_rgb(0x66, 0x70, 0x85),
    border: Color32::from_rgb(0xD8, 0xDE, 0xE7),
    track: Color32::from_rgb(0xE9, 0xED, 0xF2),
    ok: Color32::from_rgb(0x31, 0x96, 0x6C),
    warning: Color32::from_rgb(0xD4, 0x9A, 0x35),
    critical: Color32::from_rgb(0xD6, 0x4B, 0x4B),
};

/// Derivada do azul-marinho principal, mantendo os mesmos destaques.
const DARK: Palette = Palette {
    background: Color32::from_rgb(0x10, 0x17, 0x26),
    surface: Color32::from_rgb(0x18, 0x22, 0x37),
    text: Color32::from_rgb(0xE8, 0xEC, 0xF3),
    muted: Color32::from_rgb(0x9A, 0xA6, 0xBA),
    border: Color32::from_rgb(0x2C, 0x39, 0x53),
    track: Color32::from_rgb(0x26, 0x32, 0x4A),
    ok: Color32::from_rgb(0x3F, 0xB0, 0x82),
    warning: Color32::from_rgb(0xDD, 0xA8, 0x4A),
    critical: Color32::from_rgb(0xE5, 0x68, 0x68),
};

pub fn palette(ui: &Ui) -> &'static Palette {
    if ui.visuals().dark_mode {
        &DARK
    } else {
        &LIGHT
    }
}

const MEDIUM: &str = "medium";
const SEMIBOLD: &str = "semibold";
const MONO_MEDIUM: &str = "mono-medium";

pub fn sans(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}
pub fn medium(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(MEDIUM.into()))
}
pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(SEMIBOLD.into()))
}
/// JetBrains Mono: todos os algarismos têm a mesma largura.
pub fn mono(size: f32) -> FontId {
    FontId::new(size, FontFamily::Monospace)
}
pub fn mono_medium(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(MONO_MEDIUM.into()))
}

/// Configuração única, na abertura da janela.
pub fn install(ctx: &Context) {
    let mut fonts = FontDefinitions::default();
    let mut add = |file: &str, bytes: &'static [u8], family: FontFamily| {
        fonts
            .font_data
            .insert(file.to_owned(), Arc::new(FontData::from_static(bytes)));
        // As fontes padrão do egui ficam como reserva para símbolos.
        let fallback = fonts.families.get(&FontFamily::Proportional).cloned();
        let list = fonts
            .families
            .entry(family)
            .or_insert_with(|| fallback.unwrap_or_default());
        list.insert(0, file.to_owned());
    };
    add(
        "plex-medium",
        include_bytes!("../../assets/fonts/IBMPlexSans-Medium.ttf"),
        FontFamily::Name(MEDIUM.into()),
    );
    add(
        "plex-semibold",
        include_bytes!("../../assets/fonts/IBMPlexSans-SemiBold.ttf"),
        FontFamily::Name(SEMIBOLD.into()),
    );
    add(
        "jetbrains-medium",
        include_bytes!("../../assets/fonts/JetBrainsMono-Medium.ttf"),
        FontFamily::Name(MONO_MEDIUM.into()),
    );
    add(
        "plex",
        include_bytes!("../../assets/fonts/IBMPlexSans-Regular.ttf"),
        FontFamily::Proportional,
    );
    add(
        "jetbrains",
        include_bytes!("../../assets/fonts/JetBrainsMono-Regular.ttf"),
        FontFamily::Monospace,
    );
    ctx.set_fonts(fonts);
    ctx.set_visuals_of(Theme::Light, visuals(Visuals::light(), &LIGHT));
    ctx.set_visuals_of(Theme::Dark, visuals(Visuals::dark(), &DARK));
    ctx.all_styles_mut(|style| {
        style.text_styles = [
            (TextStyle::Small, sans(12.0)),
            (TextStyle::Body, sans(13.5)),
            (TextStyle::Button, medium(13.0)),
            (TextStyle::Heading, semibold(19.0)),
            (TextStyle::Monospace, mono(12.5)),
        ]
        .into();
        style.spacing.item_spacing = egui::vec2(8.0, 6.0);
        style.spacing.button_padding = egui::vec2(12.0, 5.0);
        style.spacing.interact_size.y = 28.0;
        // Sem animações: a ferramenta mostra estados, não transições.
        style.animation_time = 0.0;
    });
    // A escala é escolhida nas configurações, para ficar gravada.
    ctx.options_mut(|options| options.zoom_with_keyboard = false);
}

/// Aplica as preferências que afetam a aparência.
pub fn apply(ctx: &Context, settings: &Settings) {
    ctx.set_theme(match settings.theme {
        ThemeChoice::Light => Theme::Light,
        ThemeChoice::Dark => Theme::Dark,
    });
    ctx.set_zoom_factor(settings.scale);
}

fn visuals(mut v: Visuals, p: &Palette) -> Visuals {
    v.panel_fill = p.background;
    v.window_fill = p.surface;
    v.window_stroke = Stroke::new(1.0, p.border);
    v.window_corner_radius = RADIUS;
    v.menu_corner_radius = RADIUS;
    v.window_shadow = Shadow::NONE;
    v.popup_shadow = Shadow::NONE;
    v.extreme_bg_color = p.track;
    v.faint_bg_color = p.background;
    v.hyperlink_color = CYAN;
    v.selection.bg_fill = CYAN.gamma_multiply(0.28);
    v.selection.stroke = Stroke::new(1.0, p.text);
    v.weak_text_color = Some(p.muted);
    for (state, fill, border) in [
        (&mut v.widgets.noninteractive, p.surface, p.border),
        (&mut v.widgets.inactive, p.surface, p.border),
        (&mut v.widgets.hovered, p.track, p.muted),
        (&mut v.widgets.active, p.track, CYAN),
        (&mut v.widgets.open, p.track, p.muted),
    ] {
        state.bg_fill = fill;
        state.weak_bg_fill = fill;
        state.bg_stroke = Stroke::new(1.0, border);
        state.fg_stroke = Stroke::new(1.0, p.text);
        state.corner_radius = RADIUS;
        state.expansion = 0.0;
    }
    v
}
