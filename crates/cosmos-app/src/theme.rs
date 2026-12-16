//! The Cosmos look: a light grey canvas, white rounded cards, bold headings, dark pills for
//! the selected tab, and the logo's red as the one accent colour. Text uses Segoe UI (Bold for
//! headings), glyphs Segoe Fluent Icons; fonts are loaded from C:\Windows\Fonts at run time
//! (nothing is bundled) with egui's own fonts as the fallback.

use std::sync::{Arc, OnceLock};

use eframe::egui::{self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, Shadow, Stroke, TextStyle};

/// Fluent dark-theme colours.
#[derive(Clone, Copy, Debug)]
pub struct Palette {
    /// Window background (light grey canvas).
    pub bg: Color32,
    /// Card / layer background.
    pub card: Color32,
    /// Subtle card border.
    pub stroke: Color32,
    /// Control fill (buttons, combo boxes, text boxes).
    pub control: Color32,
    pub control_hover: Color32,
    pub control_pressed: Color32,
    pub text: Color32,
    pub text2: Color32,
    pub text3: Color32,
    pub accent: Color32,
    pub success: Color32,
    pub caution: Color32,
    pub critical: Color32,
    /// Near-black fill of selected pills and callouts, and the text on it.
    pub ink: Color32,
    pub on_ink: Color32,
}

static PALETTE: OnceLock<Palette> = OnceLock::new();

/// The active palette (set once by [`apply`]).
pub fn p() -> Palette {
    *PALETTE.get_or_init(|| palette(None))
}

/// The red of the Cosmos cat logo.
pub const LOGO_RED: Color32 = Color32::from_rgb(0xE8, 0x26, 0x3C);

fn palette(accent: Option<Color32>) -> Palette {
    let accent = accent.unwrap_or(LOGO_RED);
    Palette {
        bg: Color32::from_rgb(0xF2, 0xF2, 0xF2),
        card: Color32::WHITE,
        stroke: Color32::from_rgb(0xE2, 0xE2, 0xE2),
        control: Color32::from_rgb(0xE8, 0xE8, 0xE8),
        control_hover: Color32::from_rgb(0xDE, 0xDE, 0xDE),
        control_pressed: Color32::from_rgb(0xD4, 0xD4, 0xD4),
        text: Color32::from_rgb(0x1A, 0x1A, 0x1A),
        text2: Color32::from_rgb(0x55, 0x55, 0x55),
        text3: Color32::from_rgb(0x8A, 0x8A, 0x8A),
        accent,
        success: Color32::from_rgb(0x22, 0xB0, 0x4B),
        caution: Color32::from_rgb(0xC2, 0x7A, 0x00),
        critical: Color32::from_rgb(0xC4, 0x2B, 0x1C),
        ink: Color32::from_rgb(0x1E, 0x1E, 0x1E),
        on_ink: Color32::WHITE,
    }
}

/// Font families beyond egui's defaults.
pub fn semibold() -> FontFamily {
    FontFamily::Name("semibold".into())
}
/// Thin text for large headings (Segoe UI Light).
pub fn light() -> FontFamily {
    FontFamily::Name("light".into())
}
/// Bold text for page and card headings (Segoe UI Bold).
pub fn bold() -> FontFamily {
    FontFamily::Name("bold".into())
}
pub fn icons() -> FontFamily {
    FontFamily::Name("icons".into())
}

/// True when the Segoe Fluent / MDL2 icon font was found (otherwise text fallbacks are used).
static HAS_ICONS: OnceLock<bool> = OnceLock::new();
pub fn has_icons() -> bool {
    *HAS_ICONS.get().unwrap_or(&false)
}

/// Segoe Fluent Icons code points (same in Segoe MDL2 Assets on Windows 10).
#[allow(dead_code)]
pub mod icon {
    pub const HOME: &str = "\u{E80F}";
    pub const HEADPHONE: &str = "\u{E7F6}";
    pub const SPEAKERS: &str = "\u{E7F5}";
    pub const GAME: &str = "\u{E7FC}";
    pub const EQUALIZER: &str = "\u{E9E9}";
    pub const SETTINGS: &str = "\u{E713}";
    pub const TEST: &str = "\u{E9D9}";
    pub const POWER: &str = "\u{E7E8}";
    pub const REFRESH: &str = "\u{E72C}";
    pub const SEARCH: &str = "\u{E721}";
    pub const INFO: &str = "\u{E946}";
    pub const WARNING: &str = "\u{E7BA}";
    pub const CHECK: &str = "\u{E73E}";
    pub const COMPLETED: &str = "\u{E930}";
    pub const ERROR: &str = "\u{EA39}";
    pub const CHEVRON_RIGHT: &str = "\u{E76C}";
    pub const CHEVRON_DOWN: &str = "\u{E70D}";
    pub const ADD: &str = "\u{E710}";
    pub const DELETE: &str = "\u{E74D}";
    pub const SAVE: &str = "\u{E74E}";
    pub const FOLDER: &str = "\u{E8B7}";
    pub const VOLUME: &str = "\u{E767}";
    pub const TARGET: &str = "\u{E7C1}";
    pub const MOVIE: &str = "\u{E8B2}";
    pub const SLIDERS: &str = "\u{E9E9}";
    pub const LEAF: &str = "\u{E8BE}";
    pub const ROCKET: &str = "\u{E7C8}";
    pub const SYNC: &str = "\u{E895}";
    pub const STARTUP: &str = "\u{E7B5}";
    pub const TRAY: &str = "\u{E8A7}";
    pub const SPEED: &str = "\u{EC4A}";
    pub const BACKUP: &str = "\u{EDE1}";
    pub const CHIP: &str = "\u{EEA1}";
    pub const PROFILE: &str = "\u{E77B}";
    pub const DOCUMENT: &str = "\u{E8A5}";
    pub const COMPARE: &str = "\u{E7E7}";
    pub const SHIELD: &str = "\u{EA18}";
    pub const CABLE: &str = "\u{E839}";
    pub const FOOTSTEP: &str = "\u{E805}";
    pub const SOUND: &str = "\u{E995}";
}

fn load(defs: &mut FontDefinitions, name: &str, files: &[&str]) -> bool {
    let dir = std::env::var("WINDIR").map(|w| std::path::PathBuf::from(w).join("Fonts")).unwrap_or_else(|_| r"C:\Windows\Fonts".into());
    for f in files {
        if let Ok(bytes) = std::fs::read(dir.join(f)) {
            defs.font_data.insert(name.to_owned(), Arc::new(FontData::from_owned(bytes)));
            return true;
        }
    }
    false
}

fn fonts() -> FontDefinitions {
    let mut defs = FontDefinitions::default();
    let fallback_prop = defs.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let has_text = load(&mut defs, "segoe", &["SegUIVar.ttf", "segoeui.ttf"]);
    let has_semi = load(&mut defs, "segoe-semibold", &["seguisb.ttf"]);
    let has_icons = load(&mut defs, "fluent-icons", &["SegoeIcons.ttf", "segmdl2.ttf"]);
    let has_light = load(&mut defs, "segoe-light", &["segoeuil.ttf", "segoeuisl.ttf"]);
    let has_bold = load(&mut defs, "segoe-bold", &["segoeuib.ttf", "seguisb.ttf"]);
    let _ = HAS_ICONS.set(has_icons);
    if has_text {
        defs.families.entry(FontFamily::Proportional).or_default().insert(0, "segoe".into());
    }
    let mut semi = Vec::new();
    if has_semi {
        semi.push("segoe-semibold".to_string());
    } else if has_text {
        semi.push("segoe".to_string());
    }
    semi.extend(fallback_prop.iter().cloned());
    defs.families.insert(semibold(), semi);
    let mut lt = Vec::new();
    if has_light {
        lt.push("segoe-light".to_string());
    } else if has_text {
        lt.push("segoe".to_string());
    }
    lt.extend(fallback_prop.iter().cloned());
    defs.families.insert(light(), lt);
    let mut bd = Vec::new();
    if has_bold {
        bd.push("segoe-bold".to_string());
    } else if has_text {
        bd.push("segoe".to_string());
    }
    bd.extend(fallback_prop.iter().cloned());
    defs.families.insert(bold(), bd);
    let mut ic = Vec::new();
    if has_icons {
        ic.push("fluent-icons".to_string());
    }
    ic.extend(fallback_prop);
    defs.families.insert(icons(), ic);
    defs
}

/// Install fonts, palette and control styling.
pub fn apply(ctx: &egui::Context, accent: Option<Color32>) {
    let _ = PALETTE.set(palette(accent));
    let c = p();
    ctx.set_fonts(fonts());

    let mut style = (*ctx.global_style()).clone();
    style.text_styles = [
        (TextStyle::Small, FontId::new(12.0, FontFamily::Proportional)),
        (TextStyle::Body, FontId::new(14.5, FontFamily::Proportional)),
        (TextStyle::Button, FontId::new(14.5, FontFamily::Proportional)),
        (TextStyle::Heading, FontId::new(22.0, bold())),
        (TextStyle::Monospace, FontId::new(12.5, FontFamily::Monospace)),
    ]
    .into();

    let mut v = egui::Visuals::light();
    v.panel_fill = c.bg;
    v.window_fill = Color32::WHITE;
    v.window_stroke = Stroke::new(1.0, c.stroke);
    v.window_corner_radius = CornerRadius::same(12);
    v.menu_corner_radius = CornerRadius::same(10);
    v.window_shadow = Shadow { offset: [0, 8], blur: 28, spread: 0, color: Color32::from_black_alpha(40) };
    v.popup_shadow = Shadow { offset: [0, 6], blur: 18, spread: 0, color: Color32::from_black_alpha(36) };
    v.extreme_bg_color = Color32::from_rgb(0xEC, 0xEC, 0xEC);
    v.text_edit_bg_color = Some(Color32::WHITE);
    v.faint_bg_color = Color32::from_rgb(0xF5, 0xF5, 0xF5);
    v.hyperlink_color = c.accent;
    v.selection.bg_fill = c.accent.gamma_multiply(0.35);
    v.selection.stroke = Stroke::new(1.0, c.ink);
    v.warn_fg_color = c.caution;
    v.error_fg_color = c.critical;
    v.slider_trailing_fill = true;
    v.handle_shape = egui::style::HandleShape::Circle;
    v.indent_has_left_vline = false;
    v.collapsing_header_frame = false;

    let r = CornerRadius::same(8);
    let w = &mut v.widgets;
    w.noninteractive.bg_fill = c.card;
    w.noninteractive.weak_bg_fill = c.card;
    w.noninteractive.bg_stroke = Stroke::new(1.0, c.stroke);
    w.noninteractive.fg_stroke = Stroke::new(1.0, c.text2);
    w.noninteractive.corner_radius = r;
    for (wv, fill) in [(&mut w.inactive, c.control), (&mut w.hovered, c.control_hover), (&mut w.active, c.control_pressed), (&mut w.open, c.control_pressed)] {
        wv.bg_fill = fill;
        wv.weak_bg_fill = fill;
        wv.corner_radius = r;
        wv.expansion = 0.0;
        wv.bg_stroke = Stroke::NONE;
        wv.fg_stroke = Stroke::new(1.5, c.text);
    }
    // slider rail and checkbox frames read `inactive.bg_fill`
    w.inactive.bg_fill = Color32::from_rgb(0xE0, 0xE0, 0xE0);
    w.active.fg_stroke = Stroke::new(1.5, c.ink);
    w.hovered.bg_stroke = Stroke::new(1.0, Color32::from_rgb(0xC8, 0xC8, 0xC8));
    style.visuals = v;

    let s = &mut style.spacing;
    s.item_spacing = egui::vec2(8.0, 8.0);
    s.button_padding = egui::vec2(12.0, 5.0);
    s.interact_size = egui::vec2(32.0, 30.0);
    s.slider_width = 220.0;
    s.slider_rail_height = 4.0;
    s.combo_width = 220.0;
    s.menu_margin = Margin::same(6);
    s.window_margin = Margin::same(12);
    s.icon_width = 18.0;
    s.icon_width_inner = 10.0;
    s.icon_spacing = 8.0;
    // Cosmos is always light: pin the theme and give both of egui's theme slots this style,
    // otherwise Windows' dark app mode switches egui to its dark defaults.
    ctx.set_theme(egui::ThemePreference::Light);
    let style = std::sync::Arc::new(style);
    ctx.set_style_of(egui::Theme::Dark, style.clone());
    ctx.set_style_of(egui::Theme::Light, style);
}
