//! Custom widgets: level meters and the top-down speaker ring.

use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};

pub const ACCENT: Color32 = Color32::from_rgb(230, 60, 60);
pub const SPEAKER_NAMES: [&str; 8] = ["FL", "FR", "FC", "LFE", "BL", "BR", "SL", "SR"];

fn level_color(db: f32) -> Color32 {
    if db > -3.0 {
        Color32::from_rgb(230, 70, 60)
    } else if db > -12.0 {
        Color32::from_rgb(230, 190, 60)
    } else {
        Color32::from_rgb(70, 190, 110)
    }
}

/// Horizontal level meter (dBFS), range `min_db`…0.
pub fn meter(ui: &mut egui::Ui, label: &str, db: f32, min_db: f32) {
    ui.horizontal(|ui| {
        ui.add_sized([34.0, 16.0], egui::Label::new(label));
        let (rect, _) = ui.allocate_exact_size(Vec2::new(180.0, 12.0), Sense::hover());
        let p = ui.painter();
        p.rect_filled(rect, 2.0, ui.visuals().extreme_bg_color);
        let t = ((db - min_db) / -min_db).clamp(0.0, 1.0);
        let mut r = rect;
        r.set_width(rect.width() * t);
        p.rect_filled(r, 2.0, level_color(db));
        ui.label(if db <= min_db { "  –∞".to_string() } else { format!("{db:6.1}") });
    });
}

/// Bipolar gain meter (dB, ±range), for compressor/ducking gain.
pub fn gain_meter(ui: &mut egui::Ui, label: &str, db: f32, range: f32) {
    ui.horizontal(|ui| {
        ui.add_sized([90.0, 16.0], egui::Label::new(label));
        let (rect, _) = ui.allocate_exact_size(Vec2::new(140.0, 12.0), Sense::hover());
        let p = ui.painter();
        p.rect_filled(rect, 2.0, ui.visuals().extreme_bg_color);
        let mid = rect.center().x;
        let x = mid + (db / range).clamp(-1.0, 1.0) * rect.width() * 0.5;
        let bar = Rect::from_min_max(Pos2::new(mid.min(x), rect.top()), Pos2::new(mid.max(x), rect.bottom()));
        p.rect_filled(bar, 1.0, if db >= 0.0 { Color32::from_rgb(90, 170, 230) } else { Color32::from_rgb(230, 150, 60) });
        p.line_segment([Pos2::new(mid, rect.top()), Pos2::new(mid, rect.bottom())], Stroke::new(1.0, Color32::GRAY));
        ui.label(format!("{db:+5.1} dB"));
    });
}

fn az_to_pos(c: Pos2, r: f32, az_deg: f32) -> Pos2 {
    let a = az_to_rad(az_deg);
    Pos2::new(c.x + r * a.sin(), c.y - r * a.cos())
}

fn az_to_rad(az: f32) -> f32 {
    az.to_radians()
}

fn pos_to_az(c: Pos2, p: Pos2) -> f32 {
    let d = p - c;
    d.x.atan2(-d.y).to_degrees()
}

fn draw_head(p: &egui::Painter, c: Pos2, s: f32, col: Color32) {
    p.circle_stroke(c, s, Stroke::new(2.0, col));
    // nose (front = up)
    p.line_segment([Pos2::new(c.x - s * 0.25, c.y - s * 0.95), Pos2::new(c.x, c.y - s * 1.3)], Stroke::new(2.0, col));
    p.line_segment([Pos2::new(c.x + s * 0.25, c.y - s * 0.95), Pos2::new(c.x, c.y - s * 1.3)], Stroke::new(2.0, col));
    // ears
    p.circle_filled(Pos2::new(c.x - s, c.y), s * 0.22, col);
    p.circle_filled(Pos2::new(c.x + s, c.y), s * 0.22, col);
}

/// Top-down view of the virtual speakers (compass azimuths, + = right). Speakers can be dragged.
/// `levels` (dBFS per canonical channel) colours the speakers. Returns true if `az` changed.
pub fn speaker_ring(ui: &mut egui::Ui, size: f32, az: &mut [f32; 8], rotation: f32, levels: Option<&[f32; 8]>, dragging: &mut Option<usize>) -> bool {
    let (resp, p) = ui.allocate_painter(Vec2::splat(size), Sense::click_and_drag());
    let rect = resp.rect;
    let c = rect.center();
    let r = size * 0.38;
    let vis = ui.visuals();
    p.rect_filled(rect, 8.0, vis.extreme_bg_color);
    p.circle_stroke(c, r, Stroke::new(1.0, vis.weak_text_color()));
    for k in 0..12 {
        let a = k as f32 * 30.0;
        let q = az_to_pos(c, r, a);
        let q2 = az_to_pos(c, r * 0.95, a);
        p.line_segment([q, q2], Stroke::new(1.0, vis.weak_text_color()));
    }
    p.text(az_to_pos(c, r + 18.0, 0.0), Align2::CENTER_CENTER, "front", FontId::proportional(11.0), vis.weak_text_color());
    p.text(az_to_pos(c, r + 18.0, 180.0), Align2::CENTER_CENTER, "back", FontId::proportional(11.0), vis.weak_text_color());
    draw_head(&p, c, size * 0.07, vis.text_color());

    let mut changed = false;
    let pointer = resp.interact_pointer_pos();
    if resp.drag_started() {
        if let Some(pp) = pointer {
            *dragging = (0..8).filter(|&i| i != 3).find(|&i| az_to_pos(c, r, az[i] + rotation).distance(pp) < 16.0);
        }
    }
    if resp.dragged() {
        if let (Some(i), Some(pp)) = (*dragging, pointer) {
            let new = (pos_to_az(c, pp) - rotation).round();
            let new = (new + 540.0).rem_euclid(360.0) - 180.0;
            if new != az[i] {
                az[i] = new;
                changed = true;
            }
        }
    }
    if resp.drag_stopped() {
        *dragging = None;
    }
    for i in (0..8).filter(|&i| i != 3) {
        let q = az_to_pos(c, r, az[i] + rotation);
        let lvl = levels.map(|l| l[i]).unwrap_or(-120.0);
        let fill = if lvl > -60.0 { level_color(lvl).gamma_multiply(((lvl + 60.0) / 60.0).clamp(0.3, 1.0)) } else { vis.widgets.inactive.bg_fill };
        let sel = *dragging == Some(i);
        p.circle_filled(q, 14.0, fill);
        p.circle_stroke(q, 14.0, Stroke::new(if sel { 2.5 } else { 1.0 }, if sel { ACCENT } else { vis.text_color() }));
        p.text(q, Align2::CENTER_CENTER, SPEAKER_NAMES[i], FontId::proportional(11.0), vis.strong_text_color());
        p.text(az_to_pos(c, r - 28.0, az[i] + rotation), Align2::CENTER_CENTER, format!("{:.0}°", az[i]), FontId::proportional(10.0), vis.weak_text_color());
    }
    let lfe = Pos2::new(rect.left() + 30.0, rect.bottom() - 22.0);
    let lvl = levels.map(|l| l[3]).unwrap_or(-120.0);
    p.circle_filled(lfe, 12.0, if lvl > -60.0 { level_color(lvl) } else { vis.widgets.inactive.bg_fill });
    p.text(lfe, Align2::CENTER_CENTER, "LFE", FontId::proportional(10.0), vis.strong_text_color());
    p.rect_stroke(rect, 8.0, Stroke::new(1.0, vis.widgets.noninteractive.bg_stroke.color), StrokeKind::Inside);
    changed
}

/// Clickable direction circle for listening tests. Shows `marks` (az, colour) and returns the
/// clicked azimuth.
pub fn direction_picker(ui: &mut egui::Ui, size: f32, enabled: bool, marks: &[(f32, Color32)]) -> Option<f32> {
    let (resp, p) = ui.allocate_painter(Vec2::splat(size), if enabled { Sense::click() } else { Sense::hover() });
    let rect = resp.rect;
    let c = rect.center();
    let r = size * 0.4;
    let vis = ui.visuals();
    p.rect_filled(rect, 8.0, vis.extreme_bg_color);
    p.circle_stroke(c, r, Stroke::new(2.0, if enabled { ACCENT } else { vis.weak_text_color() }));
    for k in 0..12 {
        let a = k as f32 * 30.0;
        p.line_segment([az_to_pos(c, r * 0.92, a), az_to_pos(c, r * 1.08, a)], Stroke::new(1.0, vis.weak_text_color()));
        let lbl = if a > 180.0 { a - 360.0 } else { a };
        p.text(az_to_pos(c, r + 22.0, a), Align2::CENTER_CENTER, format!("{lbl:.0}°"), FontId::proportional(10.0), vis.weak_text_color());
    }
    draw_head(&p, c, size * 0.08, vis.text_color());
    for (a, col) in marks {
        p.circle_filled(az_to_pos(c, r, *a), 8.0, *col);
    }
    if let Some(h) = resp.hover_pos() {
        if enabled {
            p.circle_stroke(az_to_pos(c, r, pos_to_az(c, h)), 9.0, Stroke::new(2.0, vis.strong_text_color()));
        }
    }
    if enabled && resp.clicked() {
        resp.interact_pointer_pos().map(|pp| pos_to_az(c, pp).round())
    } else {
        None
    }
}
