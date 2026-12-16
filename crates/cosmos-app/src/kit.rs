//! Fluent (Windows 11) building blocks: cards, settings rows, toggle switches, InfoBars,
//! navigation items, choice tiles, and the headset illustration.

use eframe::egui::{self, Align, Align2, Color32, CornerRadius, FontId, Layout, Pos2, Rect, Response, RichText, Sense, Shape, Stroke, StrokeKind, Ui, Vec2};

use crate::theme::{self, icon, p, semibold};

/// A Fluent icon glyph as text (empty text if the icon font is missing).
pub fn glyph(g: &str, size: f32) -> RichText {
    if theme::has_icons() {
        RichText::new(g).family(theme::icons()).size(size)
    } else {
        RichText::new("").size(size)
    }
}

pub fn icon_label(ui: &mut Ui, g: &str, size: f32, color: Color32) -> Response {
    ui.add(egui::Label::new(glyph(g, size).color(color)).selectable(false))
}

pub fn title(text: &str) -> RichText {
    RichText::new(text).family(semibold()).size(28.0).color(p().text)
}
pub fn strong(text: &str) -> RichText {
    RichText::new(text).family(semibold()).size(14.0).color(p().text)
}
pub fn caption(text: &str) -> RichText {
    RichText::new(text).size(12.0).color(p().text2)
}
pub fn weak(text: &str) -> RichText {
    RichText::new(text).size(12.0).color(p().text3)
}

/// Page title with an optional one-line description.
pub fn page_header(ui: &mut Ui, t: &str, desc: &str) {
    ui.add_space(4.0);
    ui.label(title(t));
    if !desc.is_empty() {
        ui.label(RichText::new(desc).color(p().text2));
    }
    ui.add_space(12.0);
}

/// Section heading above a group of cards (Windows Settings style).
pub fn group_title(ui: &mut Ui, text: &str) {
    ui.add_space(14.0);
    ui.label(strong(text));
    ui.add_space(2.0);
}

pub fn card_frame() -> egui::Frame {
    egui::Frame::new().fill(p().card).stroke(Stroke::new(1.0, p().stroke)).corner_radius(CornerRadius::same(8)).inner_margin(egui::Margin::same(16))
}

/// A full-width card.
pub fn card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    card_frame()
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

/// A card with a heading, for groups of related controls.
pub fn section<R>(ui: &mut Ui, heading: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    let r = card(ui, |ui| {
        ui.label(strong(heading));
        ui.add_space(6.0);
        add(ui)
    });
    ui.add_space(4.0);
    r
}

/// Windows Settings row: icon, title, description, and a control on the right.
pub fn setting_row(ui: &mut Ui, g: &str, t: &str, desc: &str, control: impl FnOnce(&mut Ui)) {
    egui::Frame::new().fill(p().card).stroke(Stroke::new(1.0, p().stroke)).corner_radius(CornerRadius::same(6)).inner_margin(egui::Margin::symmetric(16, 12)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.set_min_height(44.0);
        ui.horizontal(|ui| {
            if !g.is_empty() {
                ui.add_sized([28.0, 28.0], egui::Label::new(glyph(g, 18.0).color(p().text)).selectable(false));
                ui.add_space(8.0);
            }
            let right_w = (ui.available_width() * 0.45).clamp(140.0, 360.0);
            ui.allocate_ui_with_layout(Vec2::new((ui.available_width() - right_w).max(120.0), 40.0), Layout::top_down(Align::Min), |ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.add(egui::Label::new(RichText::new(t).color(p().text)).wrap());
                if !desc.is_empty() {
                    ui.add(egui::Label::new(caption(desc)).wrap());
                }
            });
            ui.with_layout(Layout::right_to_left(Align::Center), control);
        });
    });
    ui.add_space(2.0);
}

/// Windows 11 toggle switch. Returns the response (`changed()` when flipped).
pub fn toggle(ui: &mut Ui, on: &mut bool) -> Response {
    let size = Vec2::new(40.0, 20.0);
    let (rect, mut resp) = ui.allocate_exact_size(size, Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let t = ui.ctx().animate_bool_with_time(resp.id, *on, 0.12);
    let c = p();
    let painter = ui.painter();
    let radius = rect.height() / 2.0;
    if *on {
        let fill = if resp.hovered() { c.accent.gamma_multiply(0.9) } else { c.accent };
        painter.rect_filled(rect, radius, fill);
    } else {
        let fill = if resp.hovered() { Color32::from_white_alpha(14) } else { Color32::from_black_alpha(40) };
        painter.rect_filled(rect, radius, fill);
        painter.rect_stroke(rect, radius, Stroke::new(1.0, c.text2), StrokeKind::Inside);
    }
    let knob_r = if resp.is_pointer_button_down_on() { 7.0 } else if resp.hovered() { 6.0 } else { 5.0 };
    let x = egui::lerp((rect.left() + radius)..=(rect.right() - radius), t);
    painter.circle_filled(Pos2::new(x, rect.center().y), knob_r, if *on { c.on_accent } else { c.text2 });
    resp
}

/// Toggle with the "On"/"Off" label Windows shows beside it (place in a right-to-left layout).
pub fn toggle_labeled(ui: &mut Ui, on: &mut bool) -> Response {
    let r = toggle(ui, on);
    ui.label(RichText::new(if *on { "On" } else { "Off" }).color(p().text));
    r
}

/// Standard button with a leading icon.
pub fn icon_button(ui: &mut Ui, g: &str, text: &str) -> Response {
    let mut job = egui::text::LayoutJob::default();
    if theme::has_icons() {
        job.append(g, 0.0, egui::TextFormat { font_id: FontId::new(14.0, theme::icons()), color: p().text, valign: Align::Center, ..Default::default() });
        job.append("  ", 0.0, egui::TextFormat::default());
    }
    job.append(text, 0.0, egui::TextFormat { font_id: FontId::proportional(14.0), color: p().text, valign: Align::Center, ..Default::default() });
    ui.add(egui::Button::new(job).min_size(Vec2::new(0.0, 32.0)))
}

#[derive(Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub enum Severity {
    Info,
    Success,
    Caution,
    Critical,
}

/// Windows 11 InfoBar. `action` adds buttons on the right.
pub fn info_bar(ui: &mut Ui, sev: Severity, t: &str, msg: &str, action: impl FnOnce(&mut Ui)) {
    let c = p();
    let (bg, ic, g) = match sev {
        Severity::Info => (Color32::from_rgb(0x2B, 0x2B, 0x2B), c.accent, icon::INFO),
        Severity::Success => (Color32::from_rgb(0x39, 0x3D, 0x1B), c.success, icon::COMPLETED),
        Severity::Caution => (Color32::from_rgb(0x43, 0x35, 0x19), c.caution, icon::WARNING),
        Severity::Critical => (Color32::from_rgb(0x44, 0x27, 0x26), c.critical, icon::ERROR),
    };
    egui::Frame::new().fill(bg).stroke(Stroke::new(1.0, Color32::from_black_alpha(60))).corner_radius(6).inner_margin(egui::Margin::symmetric(14, 10)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            icon_label(ui, g, 16.0, ic);
            ui.add_space(4.0);
            let w = (ui.available_width() - 180.0).max(160.0);
            ui.allocate_ui_with_layout(Vec2::new(w, 20.0), Layout::left_to_right(Align::Center).with_main_wrap(true), |ui| {
                ui.label(strong(t));
                ui.add(egui::Label::new(RichText::new(msg).color(c.text)).wrap());
            });
            ui.with_layout(Layout::right_to_left(Align::Center), action);
        });
    });
    ui.add_space(6.0);
}

/// Small rounded status label.
pub fn pill(ui: &mut Ui, text: &str, color: Color32) {
    egui::Frame::new().fill(color.gamma_multiply(0.18)).corner_radius(CornerRadius::same(10)).inner_margin(egui::Margin::symmetric(10, 3)).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let (r, _) = ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
            ui.painter().circle_filled(r.center(), 4.0, color);
            ui.label(RichText::new(text).size(12.0).color(p().text));
        });
    });
}

/// Navigation pane item (Windows 11 NavigationView). Returns true when clicked.
pub fn nav_item(ui: &mut Ui, g: &str, label: &str, selected: bool) -> bool {
    let c = p();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 36.0), Sense::click());
    let painter = ui.painter();
    if selected || resp.hovered() {
        let a = if resp.is_pointer_button_down_on() { 8 } else if selected { 15 } else { 10 };
        painter.rect_filled(rect, 4.0, Color32::from_white_alpha(a));
    }
    if selected {
        let bar = Rect::from_center_size(Pos2::new(rect.left() + 1.5, rect.center().y), Vec2::new(3.0, 16.0));
        painter.rect_filled(bar, 1.5, c.accent);
    }
    if theme::has_icons() {
        painter.text(Pos2::new(rect.left() + 26.0, rect.center().y), Align2::CENTER_CENTER, g, FontId::new(16.0, theme::icons()), c.text);
    }
    painter.text(Pos2::new(rect.left() + 48.0, rect.center().y), Align2::LEFT_CENTER, label, FontId::proportional(14.0), c.text);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

/// Selectable tile (Logi Options+ style feature card). Returns true when clicked.
pub fn choice_tile(ui: &mut Ui, size: Vec2, g: &str, t: &str, desc: &str, selected: bool) -> bool {
    let c = p();
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let painter = ui.painter();
    let fill = if resp.hovered() { c.card_hover } else { c.card };
    painter.rect_filled(rect, 8.0, fill);
    if selected {
        painter.rect_stroke(rect.shrink(1.0), 7.0, Stroke::new(2.0, c.accent), StrokeKind::Inside);
        let badge = Pos2::new(rect.right() - 18.0, rect.top() + 18.0);
        painter.circle_filled(badge, 9.0, c.accent);
        if theme::has_icons() {
            painter.text(badge, Align2::CENTER_CENTER, icon::CHECK, FontId::new(10.0, theme::icons()), c.on_accent);
        }
    } else {
        painter.rect_stroke(rect, 8.0, Stroke::new(1.0, p().stroke), StrokeKind::Inside);
    }
    let left = rect.left() + 16.0;
    let ic_bg = Rect::from_min_size(Pos2::new(left, rect.top() + 16.0), Vec2::splat(36.0));
    painter.rect_filled(ic_bg, 8.0, if selected { c.accent.gamma_multiply(0.22) } else { Color32::from_white_alpha(10) });
    if theme::has_icons() {
        painter.text(ic_bg.center(), Align2::CENTER_CENTER, g, FontId::new(18.0, theme::icons()), if selected { c.accent } else { c.text });
    }
    painter.text(Pos2::new(left, ic_bg.bottom() + 14.0), Align2::LEFT_TOP, t, FontId::new(15.0, semibold()), c.text);
    let galley = painter.layout(desc.to_owned(), FontId::proportional(12.0), c.text2, rect.width() - 32.0);
    painter.galley(Pos2::new(left, ic_bg.bottom() + 36.0), galley, c.text2);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

/// Horizontal level bar for the live view (dBFS from `min_db` to 0).
pub fn level_bar(ui: &mut Ui, label: &str, db: f32, min_db: f32, width: f32) {
    let c = p();
    ui.horizontal(|ui| {
        ui.add_sized([34.0, 16.0], egui::Label::new(RichText::new(label).size(12.0).color(c.text2)));
        let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 6.0), Sense::hover());
        let painter = ui.painter();
        painter.rect_filled(rect, 3.0, Color32::from_white_alpha(18));
        let t = ((db - min_db) / -min_db).clamp(0.0, 1.0);
        if t > 0.0 {
            let mut r = rect;
            r.set_width((rect.width() * t).max(6.0));
            let col = if db > -3.0 { c.critical } else if db > -12.0 { c.caution } else { c.accent };
            painter.rect_filled(r, 3.0, col);
        }
    });
}

/// Vector illustration of a 7.1 gaming headset. `glow` (0..1) lights the ear-cup rings
/// in the accent colour when processing is on.
pub fn headset(painter: &egui::Painter, rect: Rect, glow: f32, t_anim: f32) {
    let c = p();
    let s = rect.width().min(rect.height() * 1.05) / 260.0;
    let cx = rect.center().x;
    let cy = rect.center().y + 10.0 * s;
    let shell = Color32::from_rgb(0x3A, 0x3A, 0x3E);
    let shell_hi = Color32::from_rgb(0x52, 0x52, 0x58);
    let dark = Color32::from_rgb(0x1A, 0x1A, 0x1C);

    // soft floor shadow
    for i in 0..6 {
        let k = i as f32;
        painter.add(egui::Shape::ellipse_filled(Pos2::new(cx, cy + 112.0 * s), Vec2::new((120.0 - k * 12.0) * s, (12.0 - k * 1.5) * s), Color32::from_black_alpha(18)));
    }

    // headband: outer and inner arc
    let arc = |r: f32, from: f32, to: f32| -> Vec<Pos2> {
        (0..=48).map(|i| {
            let a = from + (to - from) * i as f32 / 48.0;
            Pos2::new(cx + r * s * a.cos(), cy - 10.0 * s + r * s * 0.92 * a.sin())
        }).collect()
    };
    let pi = std::f32::consts::PI;
    painter.add(Shape::line(arc(104.0, pi * 1.06, pi * 1.94), Stroke::new(18.0 * s, shell)));
    painter.add(Shape::line(arc(104.0, pi * 1.10, pi * 1.90), Stroke::new(4.0 * s, shell_hi)));
    // padded inner band
    painter.add(Shape::line(arc(90.0, pi * 1.15, pi * 1.85), Stroke::new(9.0 * s, dark)));

    // ear cups
    for side in [-1.0f32, 1.0] {
        let x = cx + side * 98.0 * s;
        // yoke
        painter.line_segment([Pos2::new(x - side * 4.0 * s, cy - 40.0 * s), Pos2::new(x, cy - 18.0 * s)], Stroke::new(8.0 * s, shell_hi));
        let cup = Rect::from_center_size(Pos2::new(x, cy + 30.0 * s), Vec2::new(64.0 * s, 104.0 * s));
        painter.rect_filled(cup.translate(Vec2::new(-side * 10.0 * s, 0.0)).shrink2(Vec2::new(4.0 * s, 0.0)), 30.0 * s, dark); // cushion
        painter.rect_filled(cup, 30.0 * s, shell);
        painter.rect_stroke(cup, 30.0 * s, Stroke::new(1.5 * s, shell_hi), StrokeKind::Inside);
        // RGB ring
        let ring = Rect::from_center_size(cup.center(), Vec2::new(40.0 * s, 72.0 * s));
        if glow > 0.01 {
            let pulse = 0.85 + 0.15 * (t_anim * 2.2).sin();
            for k in 0..5 {
                let e = (5 - k) as f32 * 3.0 * s;
                painter.rect_stroke(ring.expand(e), 22.0 * s + e, Stroke::new(3.0 * s, c.accent.gamma_multiply(0.07 * glow * pulse)), StrokeKind::Middle);
            }
            painter.rect_stroke(ring, 22.0 * s, Stroke::new(3.0 * s, c.accent.gamma_multiply(glow * pulse)), StrokeKind::Middle);
        } else {
            painter.rect_stroke(ring, 22.0 * s, Stroke::new(2.0 * s, Color32::from_rgb(0x4A, 0x4A, 0x50)), StrokeKind::Middle);
        }
        // logo plate
        painter.circle_filled(cup.center(), 9.0 * s, Color32::from_rgb(0x2A, 0x2A, 0x2E));
        painter.text(cup.center(), Align2::CENTER_CENTER, "7.1", FontId::new(8.0 * s, semibold()), if glow > 0.01 { c.accent } else { c.text3 });
    }
    // microphone boom (left cup)
    let mic_from = Pos2::new(cx - 108.0 * s, cy + 62.0 * s);
    let pts = vec![mic_from, Pos2::new(cx - 112.0 * s, cy + 96.0 * s), Pos2::new(cx - 88.0 * s, cy + 116.0 * s), Pos2::new(cx - 58.0 * s, cy + 120.0 * s)];
    painter.add(Shape::line(pts, Stroke::new(5.0 * s, shell_hi)));
    painter.circle_filled(Pos2::new(cx - 54.0 * s, cy + 120.0 * s), 6.0 * s, dark);
}
