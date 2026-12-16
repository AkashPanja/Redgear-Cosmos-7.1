//! Building blocks of the Cosmos look: white rounded cards, settings rows, toggle switches,
//! notices, pill tabs, value pills, choice tiles with a check badge, buttons, window controls
//! for the custom title bar, and the headset illustration with its callout hotspots.

use eframe::egui::{self, Align, Align2, Color32, CornerRadius, FontId, Layout, Pos2, Rect, Response, RichText, Sense, Shape, Stroke, StrokeKind, Ui, Vec2};

use crate::theme::{self, bold, icon, p, semibold};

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
    RichText::new(text).family(bold()).size(26.0).color(p().text)
}
pub fn strong(text: &str) -> RichText {
    RichText::new(text).family(semibold()).size(14.0).color(p().text)
}
pub fn caption(text: &str) -> RichText {
    RichText::new(text).size(12.0).color(p().text2)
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

/// Section heading above a group of tiles.
pub fn group_title(ui: &mut Ui, text: &str) {
    ui.add_space(18.0);
    ui.label(RichText::new(text).family(bold()).size(18.0).color(p().text));
    ui.add_space(4.0);
}

/// A white rounded card.
pub fn card_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(p().card)
        .corner_radius(CornerRadius::same(16))
        .inner_margin(egui::Margin::same(24))
        .shadow(egui::Shadow { offset: [0, 1], blur: 4, spread: 0, color: Color32::from_black_alpha(10) })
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
    egui::Frame::new()
        .fill(p().card)
        .corner_radius(CornerRadius::same(12))
        .inner_margin(egui::Margin::symmetric(20, 14))
        .shadow(egui::Shadow { offset: [0, 1], blur: 3, spread: 0, color: Color32::from_black_alpha(8) })
        .show(ui, |ui| {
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
    ui.add_space(6.0);
}

/// Toggle switch. Returns the response (`changed()` when flipped).
pub fn toggle(ui: &mut Ui, on: &mut bool) -> Response {
    let size = Vec2::new(42.0, 22.0);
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
        let fill = if resp.hovered() { c.accent.linear_multiply(0.9) } else { c.accent };
        painter.rect_filled(rect, radius, fill);
    } else {
        let fill = if resp.hovered() { Color32::from_rgb(0xC6, 0xC6, 0xC6) } else { Color32::from_rgb(0xD4, 0xD4, 0xD4) };
        painter.rect_filled(rect, radius, fill);
    }
    let knob_r = if resp.is_pointer_button_down_on() { 8.0 } else { 7.5 };
    let x = egui::lerp((rect.left() + radius)..=(rect.right() - radius), t);
    let knob = Pos2::new(x, rect.center().y);
    painter.circle_filled(knob + Vec2::new(0.0, 0.5), knob_r, Color32::from_black_alpha(30));
    painter.circle_filled(knob, knob_r, Color32::WHITE);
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
        Severity::Info => (Color32::from_rgb(0xF6, 0xF6, 0xF6), c.accent, icon::INFO),
        Severity::Success => (Color32::from_rgb(0xDF, 0xF6, 0xDD), c.success, icon::COMPLETED),
        Severity::Caution => (Color32::from_rgb(0xFF, 0xF4, 0xCE), c.caution, icon::WARNING),
        Severity::Critical => (Color32::from_rgb(0xFD, 0xE7, 0xE9), c.critical, icon::ERROR),
    };
    egui::Frame::new().fill(bg).corner_radius(12).inner_margin(egui::Margin::symmetric(14, 10)).show(ui, |ui| {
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

/// Pill-shaped tab: dark when selected, light grey otherwise. True when clicked.
pub fn pill_tab(ui: &mut Ui, label: &str, selected: bool) -> bool {
    let c = p();
    let font = FontId::proportional(17.0);
    let w = ui.painter().layout_no_wrap(label.to_owned(), font.clone(), c.text).size().x + 52.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 46.0), Sense::click());
    let fill = if selected {
        c.ink
    } else if resp.hovered() {
        c.control_hover
    } else {
        c.control
    };
    ui.painter().rect_filled(rect, 23.0, fill);
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, label, font, if selected { c.on_ink } else { c.text });
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

/// Grey rounded value box shown beside a slider ("50%").
pub fn value_pill(ui: &mut Ui, text: &str) {
    let c = p();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(64.0, 36.0), Sense::hover());
    ui.painter().rect_filled(rect, 8.0, c.control);
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, text, FontId::new(15.0, semibold()), c.text);
}

/// Window-control kinds for the custom title bar.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum WindowButton {
    Minimize,
    Maximize,
    Restore,
    Close,
}

/// One title-bar window control (46 px wide, full bar height). True when clicked.
pub fn window_button(ui: &mut Ui, kind: WindowButton, height: f32) -> bool {
    let c = p();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(46.0, height), Sense::click());
    let painter = ui.painter();
    let close_hot = kind == WindowButton::Close && resp.hovered();
    if resp.hovered() {
        let fill = if close_hot { Color32::from_rgb(0xC4, 0x2B, 0x1C) } else { Color32::from_black_alpha(14) };
        painter.rect_filled(rect, 0.0, fill);
    }
    let col = if close_hot { Color32::WHITE } else { c.text };
    let ctr = rect.center();
    if theme::has_icons() {
        let g = match kind {
            WindowButton::Minimize => "\u{E921}",
            WindowButton::Maximize => "\u{E922}",
            WindowButton::Restore => "\u{E923}",
            WindowButton::Close => "\u{E8BB}",
        };
        painter.text(ctr, Align2::CENTER_CENTER, g, FontId::new(10.0, theme::icons()), col);
    } else {
        let st = Stroke::new(1.0, col);
        match kind {
            WindowButton::Minimize => {
                painter.line_segment([ctr + Vec2::new(-5.0, 0.0), ctr + Vec2::new(5.0, 0.0)], st);
            }
            WindowButton::Maximize | WindowButton::Restore => {
                painter.rect_stroke(Rect::from_center_size(ctr, Vec2::splat(10.0)), 0.0, st, StrokeKind::Inside);
            }
            WindowButton::Close => {
                painter.line_segment([ctr + Vec2::new(-5.0, -5.0), ctr + Vec2::new(5.0, 5.0)], st);
                painter.line_segment([ctr + Vec2::new(-5.0, 5.0), ctr + Vec2::new(5.0, -5.0)], st);
            }
        }
    }
    let tip = match kind {
        WindowButton::Minimize => "Minimise",
        WindowButton::Maximize => "Maximise",
        WindowButton::Restore => "Restore down",
        WindowButton::Close => "Close (Cosmos keeps running in the tray)",
    };
    resp.on_hover_text(tip).clicked()
}

/// Where the callouts attach on [`headset`] drawn into `rect`.
pub struct HeadsetPoints {
    pub band: Pos2,
    pub left_cup: Pos2,
    pub right_cup: Pos2,
    pub mic: Pos2,
}

pub fn headset_points(rect: Rect) -> HeadsetPoints {
    let s = rect.width().min(rect.height() * 1.05) / 260.0;
    let cx = rect.center().x;
    let cy = rect.center().y + 10.0 * s;
    HeadsetPoints {
        band: Pos2::new(cx + 40.0 * s, cy - 10.0 * s - 89.0 * s),
        left_cup: Pos2::new(cx - 128.0 * s, cy + 22.0 * s),
        right_cup: Pos2::new(cx + 128.0 * s, cy + 22.0 * s),
        mic: Pos2::new(cx - 54.0 * s, cy + 120.0 * s),
        // (cups: hotspots on the outer shell so the label clears the cup)
    }
}

/// A product callout: a hotspot ring on the device and a label card beside it. The hovered
/// or `active` one is drawn dark with the title in the accent colour. True when clicked.
pub fn callout(ui: &mut Ui, id: &str, at: Pos2, label_left: bool, kicker: &str, title: &str, sub: &str, active: bool) -> bool {
    let c = p();
    let tf = FontId::new(19.0, semibold());
    let sf = FontId::proportional(12.5);
    let kf = FontId::proportional(12.5);
    let painter = ui.painter();
    let tw = painter.layout_no_wrap(title.to_owned(), tf.clone(), c.text).size().x;
    let sw = painter.layout_no_wrap(sub.to_owned(), sf.clone(), c.text).size().x;
    let kw = painter.layout_no_wrap(kicker.to_owned(), kf.clone(), c.text).size().x;
    let w = tw.max(sw).max(kw) + 52.0;
    let h = if kicker.is_empty() { 60.0 } else { 78.0 };
    let gap = 26.0;
    let card = if label_left {
        Rect::from_min_size(Pos2::new(at.x - gap - w, at.y - h / 2.0), Vec2::new(w, h))
    } else {
        Rect::from_min_size(Pos2::new(at.x + gap, at.y - h / 2.0), Vec2::new(w, h))
    };
    let resp = ui.interact(card.union(Rect::from_center_size(at, Vec2::splat(36.0))), ui.scope_id().with(id), Sense::click());
    let hot = active || resp.hovered();
    let painter = ui.painter();
    // card
    painter.rect_filled(card.translate(Vec2::new(0.0, 2.0)), 10.0, Color32::from_black_alpha(14));
    painter.rect_filled(card, 10.0, if hot { c.ink } else { c.card });
    let x = card.left() + 18.0;
    let mut y = card.top() + 12.0;
    if !kicker.is_empty() {
        painter.text(Pos2::new(x, y), Align2::LEFT_TOP, kicker, kf, if hot { Color32::from_gray(0xC8) } else { c.text });
        y += 18.0;
    }
    painter.text(Pos2::new(x, y), Align2::LEFT_TOP, title, tf, if hot { c.accent } else { c.text });
    painter.text(Pos2::new(x, y + 26.0), Align2::LEFT_TOP, sub, sf, if hot { c.on_ink } else { c.text });
    painter.text(Pos2::new(card.right() - 16.0, card.center().y), Align2::CENTER_CENTER, "›", FontId::proportional(18.0), if hot { c.on_ink } else { c.text3 });
    // hotspot
    painter.circle_filled(at, 18.0, Color32::from_black_alpha(30));
    painter.circle_filled(at, 16.5, if hot { c.accent } else { c.ink });
    painter.circle_filled(at, 13.5, Color32::WHITE);
    painter.circle_filled(at, 9.0, if hot { c.accent } else { Color32::WHITE });
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

/// Horizontal level bar for the live view (dBFS from `min_db` to 0).
pub fn level_bar(ui: &mut Ui, label: &str, db: f32, min_db: f32, width: f32) {
    let c = p();
    ui.horizontal(|ui| {
        ui.add_sized([34.0, 16.0], egui::Label::new(RichText::new(label).size(12.0).color(c.text2)));
        let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 6.0), Sense::hover());
        let painter = ui.painter();
        painter.rect_filled(rect, 3.0, Color32::from_black_alpha(16));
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
