//! Home: the headset, the one switch most people need, sound modes and quick adjustments.

use std::sync::atomic::Ordering;

use eframe::egui::{self, Align, Layout, RichText, Vec2};

use cosmos_engine::gaming::GamingPreset;
use cosmos_engine::profile::MAX_BOOST_DB;

use crate::app::{CosmosApp, SourceKind, Tab};
use crate::kit::{self, Severity};
use crate::theme::{bold, icon, p, semibold};
use crate::widgets::SPEAKER_NAMES;

const MODES: [(GamingPreset, &str, &str, &str); 4] = [
    (GamingPreset::CompetitiveFps, icon::TARGET, "Competitive FPS", "Clearest footsteps. Quiet details lifted, explosions tamed, dry room."),
    (GamingPreset::NaturalGaming, icon::LEAF, "Natural", "Balanced clarity with a natural sense of space."),
    (GamingPreset::Cinematic, icon::MOVIE, "Cinematic", "Full dynamics and a bigger room. For films and story games."),
    (GamingPreset::Custom, icon::SLIDERS, "Custom", "Your own settings from the Gaming and Spatial pages."),
];

pub fn ui(app: &mut CosmosApp, ui: &mut egui::Ui) {
    let c = p();
    let running = app.is_running();
    let waiting = !running && app.settings.autostart;

    // ── what needs attention ──────────────────────────────────────────
    if running && content_kind(app).stereo_only {
        kit::info_bar(ui, Severity::Caution, "The game is sending stereo, not 7.1.", "Only front-left and front-right carry sound, so nothing can be placed behind you. In the game's audio settings choose 7.1 / surround speakers (not stereo or headphones), turn its own HRTF or 3D headphone mode off, and restart the game.", |_| {});
    }
    if !app.cable.is_ready() {
        kit::info_bar(ui, Severity::Caution, "Virtual 7.1 cable not ready.", &app.cable.explain(), |ui| {
            if ui.button("Check again").clicked() {
                app.refresh_devices();
            }
        });
    }
    if app.settings.output_id.is_empty() || app.device_name(&app.settings.output_id) == "(not connected)" {
        kit::info_bar(ui, Severity::Caution, "Headset not connected.", "Plug in the headset. Cosmos picks it up automatically.", |_| {});
    }

    // ── settings card (left) and the headset with callouts (right) ───
    let total = ui.available_width();
    let card_w = 420.0f32.min(total * 0.42);
    let gap = 24.0;
    let mut go_to = None;
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        let card = ui
            .allocate_ui_with_layout(Vec2::new(card_w, 10.0), Layout::top_down(Align::Min), |ui| {
                kit::card_frame().show(ui, |ui| {
                    ui.set_width(card_w - 48.0);
                    sound_card(app, ui, running, waiting);
                });
            })
            .response
            .rect;
        let h = card.height().clamp(520.0, 600.0);
        let limiting = app.telemetry().is_some_and(|t| t.limiter_gr_db.load() < -1.0);
        kit::boost_bar(ui, Vec2::new(88.0, h), &mut app.profile.output.boost_db, MAX_BOOST_DB, limiting);
        let hero_w = (ui.available_width()).max(240.0);
        let (hero, _) = ui.allocate_exact_size(Vec2::new(hero_w, h), egui::Sense::hover());
        if let Some(t) = hero_callouts(app, ui, hero, running) {
            go_to = Some(t);
        }
    });
    if let Some(t) = go_to {
        app.tab = t;
    }

    // ── live numbers ──────────────────────────────────────────────────
    let content = content_kind(app);
    if let Some(tl) = app.telemetry() {
        let lat = (tl.latency_frames.load(Ordering::Relaxed) + tl.cushion_frames.load(Ordering::Relaxed)) as f32 / tl.sample_rate.load(Ordering::Relaxed).max(1) as f32 * 1000.0;
        let drops = tl.underruns.load(Ordering::Relaxed) + tl.overruns.load(Ordering::Relaxed);
        let stats = [
            ("LATENCY", format!("{lat:.0} ms")),
            ("DSP LOAD", format!("{:.0} %", tl.cpu_load.load() * 100.0)),
            ("DROPOUTS", drops.to_string()),
            ("GAME AUDIO", content.short.to_string()),
            ("FOOTSTEPS", tl.footsteps.load(Ordering::Relaxed).to_string()),
        ];
        ui.add_space(18.0);
        let avail = ui.available_width();
        let n = stats.len() as f32;
        let sw = (avail - 12.0 * (n - 1.0)) / n;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            for (l, v) in &stats {
                stat(ui, l, v, sw);
            }
        });
    }

    // ── live ──────────────────────────────────────────────────────────
    if let Some(t) = app.telemetry() {
        kit::group_title(ui, "Live");
        kit::card(ui, |ui| {
            let w = ui.available_width();
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(w * 0.5 - 8.0);
                    ui.label(kit::caption(&format!("Game audio in ({} ch stream · {})", t.input_channels.load(Ordering::Relaxed), content.long)));
                    for ch in 0..8 {
                        kit::level_bar(ui, SPEAKER_NAMES[ch], t.in_peak_db[ch].load(), -60.0, w * 0.5 - 70.0);
                    }
                });
                ui.vertical(|ui| {
                    ui.label(kit::caption("Headset out"));
                    kit::level_bar(ui, "L", t.out_peak_db[0].load(), -60.0, w * 0.5 - 70.0);
                    kit::level_bar(ui, "R", t.out_peak_db[1].load(), -60.0, w * 0.5 - 70.0);
                    ui.add_space(8.0);
                    ui.label(kit::caption("Processing"));
                    for (n, v) in [("Ambience", t.ambience_db.load()), ("Explosion duck", t.duck_db.load()), ("Limiter", t.limiter_gr_db.load())] {
                        ui.horizontal(|ui| {
                            ui.add_sized([110.0, 16.0], egui::Label::new(RichText::new(n).size(12.0).color(c.text2)));
                            ui.label(RichText::new(format!("{v:+.1} dB")).size(12.0).color(c.text));
                        });
                    }
                    if !t.filters_ready.load(Ordering::Relaxed) {
                        ui.label(RichText::new("Building 3D filters: plain stereo until ready.").size(12.0).color(c.caution));
                    }
                });
            });
        });
    }

    // ── routing ───────────────────────────────────────────────────────
    kit::group_title(ui, "Audio routing");
    let kind = app.settings.source_kind;
    let current = app.device_name(&app.settings.source_id);
    let mut changed = false;
    kit::setting_row(ui, icon::CABLE, "Game audio (7.1 source)", "Set 'CABLE Input' as the Windows default playback device; Cosmos listens to the cable.", |ui| {
        egui::ComboBox::from_id_salt("src").width(300.0).selected_text(current).show_ui(ui, |ui| {
            for d in &app.devices {
                let ok = match kind {
                    SourceKind::Capture => d.max_input_channels() > 0,
                    SourceKind::Loopback => d.max_output_channels() > 0,
                };
                if ok {
                    let ch = if kind == SourceKind::Capture { d.max_input_channels() } else { d.max_output_channels() };
                    let tag = if d.looks_like_virtual_cable() { " · virtual cable" } else { "" };
                    changed |= ui.selectable_value(&mut app.settings.source_id, d.id.clone(), format!("{} ({ch} ch){tag}", d.name)).changed();
                }
            }
        });
    });
    let current = app.device_name(&app.settings.output_id);
    kit::setting_row(ui, icon::HEADPHONE, "Headset output", "Where Cosmos plays the 3D sound.", |ui| {
        egui::ComboBox::from_id_salt("out").width(300.0).selected_text(current).show_ui(ui, |ui| {
            for d in app.devices.iter().filter(|d| d.max_output_channels() > 0) {
                let tag = if d.looks_like_headset() { " · headset" } else { "" };
                changed |= ui.selectable_value(&mut app.settings.output_id, d.id.clone(), format!("{} ({} ch){tag}", d.name, d.max_output_channels())).changed();
            }
        });
    });
    ui.add_space(4.0);
    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
        if kit::icon_button(ui, icon::SEARCH, "Auto-detect").on_hover_text("Pick the virtual 7.1 cable and the headset automatically").clicked() {
            app.auto_detect();
            changed = true;
        }
        if kit::icon_button(ui, icon::REFRESH, "Refresh devices").clicked() {
            app.refresh_devices();
        }
    });
    if changed {
        app.save_settings();
        if app.is_running() {
            app.start();
        }
    }
    egui::CollapsingHeader::new(RichText::new("How to route game audio").color(c.text2)).show(ui, |ui| {
        ui.label(kit::caption("1. Sound settings (Win+R → mmsys.cpl) → Playback → 'CABLE Input' → Configure → 7.1 Surround; Properties → Advanced → 48000 Hz. Set the headset to 48000 Hz too.\n2. Make 'CABLE Input' the default playback device (or pick it in the game).\n3. In games, choose 7.1 / speaker output and turn the game's own HRTF or headphone mode off.\n4. Turn off RedGear's own Xear surround, so sound is not processed twice.\nCosmos never installs drivers and never changes the RedGear driver."));
    });
}

struct Content {
    short: &'static str,
    long: &'static str,
    stereo_only: bool,
}

/// What the game is actually sending, from which channels carried sound in the last 4 s.
fn content_kind(app: &mut CosmosApp) -> Content {
    let now = std::time::Instant::now();
    if let Some(t) = app.telemetry() {
        let peaks: Vec<f32> = (0..8).map(|c| t.in_peak_db[c].load()).collect();
        for (c, db) in peaks.into_iter().enumerate() {
            if db > -70.0 {
                app.chan_seen[c] = Some(now);
            }
        }
    }
    let live = |c: usize| app.chan_seen[c].is_some_and(|t| now.duration_since(t).as_secs_f32() < 4.0);
    let front = live(0) || live(1);
    // FC 2, LFE 3, BL 4, BR 5, SL 6, SR 7
    let surround = (4..8).any(live);
    let centre = live(2) || live(3);
    if !front || surround || centre {
        app.stereo_since = None;
    }
    if surround {
        Content { short: "7.1 surround", long: "surround content", stereo_only: false }
    } else if front && centre {
        Content { short: "3.1 / front", long: "front channels only", stereo_only: false }
    } else if front {
        // one quiet moment in a 7.1 game is not enough: wait until sound has played a while
        let since = app.stereo_since.get_or_insert(now).elapsed().as_secs_f32();
        Content { short: "Stereo only", long: "stereo content", stereo_only: since > 8.0 }
    } else {
        Content { short: "silent", long: "silent", stereo_only: false }
    }
}

/// The left card: the main switch, the sound mode and the everyday adjustments.
fn sound_card(app: &mut CosmosApp, ui: &mut egui::Ui, running: bool, waiting: bool) {
    let c = p();
    ui.horizontal(|ui| {
        ui.label(RichText::new("Spatial sound").family(bold()).size(22.0).color(c.text));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let mut on = running;
            if kit::toggle(ui, &mut on).changed() {
                app.set_sound(on);
            }
        });
    });
    let hint = if running {
        if app.is_building() { "Preparing 3D filters…" } else { "Game audio from the 7.1 cable is rendered in 3D." }
    } else if waiting && !app.cable.is_ready() {
        "Waiting for the virtual 7.1 cable."
    } else if waiting {
        "Starting…"
    } else {
        "Off: the headset plays nothing from the cable."
    };
    ui.label(RichText::new(hint).size(13.0).color(c.text2));
    divider(ui);

    ui.label(RichText::new("Sound mode").family(semibold()).size(16.0).color(c.text));
    ui.add_space(4.0);
    let mut picked = None;
    for (i, (preset, g, name, desc)) in MODES.iter().enumerate() {
        if mode_row(ui, i + 1, g, name, desc, app.profile.gaming.preset == *preset) {
            picked = Some(*preset);
        }
    }
    if let Some(pr) = picked {
        app.apply_preset(pr);
    }
    divider(ui);

    let g = &mut app.profile.gaming;
    let enabled = g.enabled;
    slider_row(ui, "Footstep clarity", &mut g.footstep_amount, 0.0..=1.0, enabled, |v| format!("{:.0}%", v * 100.0));
    slider_row(ui, "Loud-event control", &mut g.dynamics_amount, 0.0..=1.0, enabled, |v| format!("{:.0}%", v * 100.0));
    let sp = &mut app.profile.spatial;
    slider_row(ui, "Front / back separation", &mut sp.spectral_enhance, 0.6..=1.8, true, |v| format!("{v:.2}"));
    slider_row(ui, "Room", &mut sp.room_amount, 0.0..=1.0, true, |v| format!("{:.0}%", v * 100.0));
    divider(ui);
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.label(RichText::new("A/B compare").family(semibold()).size(16.0).color(c.text));
            ui.label(RichText::new("Plain stereo, to hear the difference").size(12.5).color(c.text2));
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let mut bypass = app.profile.bypass;
            if kit::toggle(ui, &mut bypass).changed() {
                app.profile.bypass = bypass;
            }
        });
    });
}

fn divider(ui: &mut egui::Ui) {
    ui.add_space(10.0);
    let w = ui.available_width();
    let (r, _) = ui.allocate_exact_size(Vec2::new(w, 1.0), egui::Sense::hover());
    ui.painter().rect_filled(r, 0.0, p().stroke);
    ui.add_space(10.0);
}

/// Label above a slider with its value in a grey pill.
fn slider_row(ui: &mut egui::Ui, label: &str, v: &mut f32, range: std::ops::RangeInclusive<f32>, enabled: bool, fmt: impl Fn(f32) -> String) {
    let c = p();
    ui.label(RichText::new(label).family(semibold()).size(15.0).color(if enabled { c.text } else { c.text3 }));
    ui.horizontal(|ui| {
        ui.spacing_mut().slider_width = (ui.available_width() - 84.0).max(120.0);
        ui.add_enabled(enabled, egui::Slider::new(v, range).show_value(false));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| kit::value_pill(ui, &fmt(*v)));
    });
    ui.add_space(4.0);
}

/// Numbered sound-mode row: a square badge (dark when selected), name and description.
fn mode_row(ui: &mut egui::Ui, n: usize, g: &str, name: &str, desc: &str, selected: bool) -> bool {
    let c = p();
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 58.0), egui::Sense::click());
    let painter = ui.painter();
    if resp.hovered() && !selected {
        painter.rect_filled(rect.expand2(Vec2::new(8.0, 0.0)), 10.0, c.bg);
    }
    let badge = egui::Rect::from_center_size(egui::pos2(rect.left() + 18.0, rect.center().y), Vec2::splat(36.0));
    if selected {
        painter.rect_filled(badge, 7.0, c.ink);
    } else {
        painter.rect_stroke(badge, 7.0, egui::Stroke::new(1.5, c.text), egui::StrokeKind::Inside);
    }
    let fg = if selected { c.on_ink } else { c.text };
    if crate::theme::has_icons() {
        painter.text(badge.center(), egui::Align2::CENTER_CENTER, g, egui::FontId::new(17.0, crate::theme::icons()), fg);
    } else {
        painter.text(badge.center(), egui::Align2::CENTER_CENTER, n.to_string(), egui::FontId::new(16.0, semibold()), fg);
    }
    let x = badge.right() + 14.0;
    painter.text(egui::pos2(x, rect.center().y - 2.0), egui::Align2::LEFT_BOTTOM, name, egui::FontId::new(15.5, semibold()), c.text);
    let mut job = egui::text::LayoutJob::simple(desc.to_owned(), egui::FontId::proportional(12.0), c.text2, rect.right() - x);
    job.wrap.max_rows = 1;
    job.wrap.overflow_character = Some('…');
    let galley = painter.layout_job(job);
    painter.galley(egui::pos2(x, rect.center().y + 2.0), galley, c.text2);
    resp.on_hover_text(desc).on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

/// The headset with clickable callouts to the other pages. Returns the page to open.
fn hero_callouts(app: &CosmosApp, ui: &mut egui::Ui, hero: egui::Rect, running: bool) -> Option<Tab> {
    let c = p();
    let size = (hero.height() * 0.72).min(hero.width() * 0.37);
    let art = egui::Rect::from_center_size(hero.center() + Vec2::new(0.0, 10.0), Vec2::new(size * 1.05, size));
    let painter = ui.painter_at(hero);
    let glow = ui.ctx().animate_bool_with_time(ui.scope_id().with("hero_glow"), running && !app.profile.bypass, 0.4);
    if glow > 0.0 {
        for k in 0..12 {
            painter.circle_filled(art.center(), size * 0.55 - k as f32 * size * 0.04, c.accent.gamma_multiply(0.005 * k as f32 * glow));
        }
        if app.visible {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(50));
        }
    }
    kit::headset(&painter, art, glow, app.started.elapsed().as_secs_f32());
    let pts = kit::headset_points(art);
    let g = &app.profile.gaming;
    let spatial_sub = if !running { "OFF".to_string() } else if app.profile.bypass { "BYPASSED (A/B)".to_string() } else { "ON · 7.1 VIRTUAL SURROUND".to_string() };
    let foot_sub = if g.footstep_detection && g.enabled { format!("ON · {:.0}%", g.footstep_sensitivity * 100.0) } else { "OFF".to_string() };
    let eq = &app.profile.eq;
    let eq_sub = if !eq.enabled {
        "OFF".to_string()
    } else if eq.bands.iter().all(|b| b.gain_db.abs() < 0.05) && eq.preamp_db.abs() < 0.05 {
        "FLAT".to_string()
    } else {
        format!("{} BANDS ACTIVE", eq.bands.iter().filter(|b| b.gain_db.abs() >= 0.05).count())
    };
    // narrow window: the labels would cover the boost bar (the tabs lead to the same pages)
    if hero.width() < 580.0 {
        return None;
    }
    let mut go = None;
    if kit::callout(ui, "co-spatial", pts.band, false, "", "Spatial sound", &spatial_sub, running && !app.profile.bypass) {
        go = Some(Tab::Spatial);
    }
    if kit::callout(ui, "co-eq", pts.right_cup, false, "Right ear", "Equalizer", &eq_sub, false) {
        go = Some(Tab::Eq);
    }
    if kit::callout(ui, "co-foot", pts.left_cup, true, "Footsteps", "Detection", &foot_sub, false) {
        go = Some(Tab::Gaming);
    }
    if kit::callout(ui, "co-test", pts.mic, true, "Listening tests", "Test lab", "CHECK WHAT YOU HEAR", false) {
        go = Some(Tab::TestLab);
    }
    go
}

fn stat(ui: &mut egui::Ui, label: &str, value: &str, width: f32) {
    let c = p();
    egui::Frame::new().fill(c.card).corner_radius(12).inner_margin(egui::Margin::symmetric(16, 10)).show(ui, |ui| {
        ui.set_width(width - 32.0);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.label(RichText::new(label).size(11.0).color(c.text3));
            ui.label(RichText::new(value).family(semibold()).size(15.0).color(c.text));
        });
    });
}
