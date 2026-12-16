//! Windows 11 (Fluent, dark) look: colours, Segoe UI Variable text, Segoe Fluent Icons
//! glyphs and egui control styling. Fonts are loaded from C:\Windows\Fonts at run time
//! (nothing is bundled); egui's own fonts are the fallback.

use std::sync::{Arc, OnceLock};

use eframe::egui::{self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, Shadow, Stroke, TextStyle};

/// Fluent dark-theme colours.
#[derive(Clone, Copy, Debug)]
pub struct Palette {
    /// Window background (Mica base, dark).
    pub bg: Color32,
    /// Card / layer background.
    pub card: Color32,
    pub card_hover: Color32,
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
    /// Text on an accent fill.
    pub on_accent: Color32,
    pub success: Color32,
    pub caution: Color32,
    pub critical: Color32,
}

static PALETTE: OnceLock<Palette> = OnceLock::new();

/// The active palette (set once by [`apply`]).
pub fn p() -> Palette {
    *PALETTE.get_or_init(|| palette(None))
}

fn palette(accent: Option<Color32>) -> Palette {
    // Windows 11 default accent on dark backgrounds is #4CC2FF.
    let accent = accent.filter(|c| luminance(*c) > 0.25).unwrap_or(Color32::from_rgb(0x4C, 0xC2, 0xFF));
    Palette {
        bg: Color32::from_rgb(0x20, 0x20, 0x20),
        card: Color32::from_rgb(0x2B, 0x2B, 0x2B),
        card_hover: Color32::from_rgb(0x32, 0x32, 0x32),
        stroke: Color32::from_rgb(0x1C, 0x1C, 0x1C),
        control: Color32::from_rgb(0x37, 0x37, 0x37),
        control_hover: Color32::from_rgb(0x3D, 0x3D, 0x3D),
        control_pressed: Color32::from_rgb(0x32, 0x32, 0x32),
        text: Color32::from_rgb(0xFF, 0xFF, 0xFF),
        text2: Color32::from_rgb(0xC5, 0xC5, 0xC5),
        text3: Color32::from_rgb(0x9D, 0x9D, 0x9D),
        accent,
        on_accent: if luminance(accent) > 0.45 { Color32::BLACK } else { Color32::WHITE },
        success: Color32::from_rgb(0x6C, 0xCB, 0x5F),
        caution: Color32::from_rgb(0xFC, 0xE1, 0x00),
        critical: Color32::from_rgb(0xFF, 0x99, 0xA4),
    }
}

fn luminance(c: Color32) -> f32 {
    (0.2126 * c.r() as f32 + 0.7152 * c.g() as f32 + 0.0722 * c.b() as f32) / 255.0
}

/// Font families beyond egui's defaults.
pub fn semibold() -> FontFamily {
    FontFamily::Name("semibold".into())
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
        (TextStyle::Body, FontId::new(14.0, FontFamily::Proportional)),
        (TextStyle::Button, FontId::new(14.0, FontFamily::Proportional)),
        (TextStyle::Heading, FontId::new(20.0, semibold())),
        (TextStyle::Monospace, FontId::new(12.5, FontFamily::Monospace)),
    ]
    .into();

    let mut v = egui::Visuals::dark();
    v.panel_fill = c.bg;
    v.window_fill = Color32::from_rgb(0x2C, 0x2C, 0x2C);
    v.window_stroke = Stroke::new(1.0, Color32::from_rgb(0x3A, 0x3A, 0x3A));
    v.window_corner_radius = CornerRadius::same(8);
    v.menu_corner_radius = CornerRadius::same(8);
    v.window_shadow = Shadow { offset: [0, 8], blur: 24, spread: 0, color: Color32::from_black_alpha(110) };
    v.popup_shadow = Shadow { offset: [0, 6], blur: 16, spread: 0, color: Color32::from_black_alpha(100) };
    v.extreme_bg_color = Color32::from_rgb(0x1C, 0x1C, 0x1C);
    v.text_edit_bg_color = Some(Color32::from_rgb(0x2D, 0x2D, 0x2D));
    v.faint_bg_color = Color32::from_rgb(0x2F, 0x2F, 0x2F);
    v.hyperlink_color = c.accent;
    v.selection.bg_fill = c.accent.gamma_multiply(0.55);
    v.selection.stroke = Stroke::new(1.0, c.on_accent);
    v.warn_fg_color = c.caution;
    v.error_fg_color = c.critical;
    v.slider_trailing_fill = true;
    v.handle_shape = egui::style::HandleShape::Circle;
    v.indent_has_left_vline = false;
    v.collapsing_header_frame = false;

    let r = CornerRadius::same(4);
    let w = &mut v.widgets;
    w.noninteractive.bg_fill = c.card;
    w.noninteractive.weak_bg_fill = c.card;
    w.noninteractive.bg_stroke = Stroke::new(1.0, Color32::from_rgb(0x3A, 0x3A, 0x3A));
    w.noninteractive.fg_stroke = Stroke::new(1.0, c.text2);
    w.noninteractive.corner_radius = r;
    for (wv, fill) in [(&mut w.inactive, c.control), (&mut w.hovered, c.control_hover), (&mut w.active, c.control_pressed), (&mut w.open, c.control_pressed)] {
        wv.bg_fill = fill;
        wv.weak_bg_fill = fill;
        wv.corner_radius = r;
        wv.expansion = 0.0;
        wv.bg_stroke = Stroke::new(1.0, Color32::from_rgb(0x43, 0x43, 0x43));
        wv.fg_stroke = Stroke::new(1.5, c.text);
    }
    // slider rail and checkbox frames read `inactive.bg_fill`
    w.inactive.bg_fill = Color32::from_rgb(0x45, 0x45, 0x45);
    w.active.fg_stroke = Stroke::new(1.5, c.text2);
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, Color32::from_rgb(0x4A, 0x4A, 0x4A));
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
    // Cosmos is always dark: pin the theme and give both of egui's theme slots this style,
    // otherwise Windows' light app mode switches egui to its light defaults.
    ctx.set_theme(egui::ThemePreference::Dark);
    let style = std::sync::Arc::new(style);
    ctx.set_style_of(egui::Theme::Dark, style.clone());
    ctx.set_style_of(egui::Theme::Light, style);
}
