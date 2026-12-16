//! Home: the headset, the one switch most people need, sound modes and quick adjustments.

use std::sync::atomic::Ordering;

use eframe::egui::{self, Align, Layout, RichText, Vec2};

use cosmos_engine::gaming::GamingPreset;

use crate::app::{CosmosApp, SourceKind};
use crate::kit::{self, Severity};
use crate::theme::{icon, p, semibold};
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

    // ── hero ──────────────────────────────────────────────────────────
    kit::card_frame().inner_margin(egui::Margin::same(0)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        let h = 300.0;
        ui.horizontal(|ui| {
            ui.set_height(h);
            let art_w = (ui.available_width() * 0.46).clamp(280.0, 460.0);
            let (art, _) = ui.allocate_exact_size(Vec2::new(art_w, h), egui::Sense::hover());
            let painter = ui.painter_at(art);
            // subtle radial backdrop
            for k in 0..10 {
                let rr = 150.0 - k as f32 * 12.0;
                let col = if running { c.accent.gamma_multiply(0.012 * k as f32) } else { egui::Color32::from_white_alpha((k * 2) as u8) };
                painter.circle_filled(art.center(), rr, col);
            }
            let glow = ui.ctx().animate_bool_with_time(ui.scope_id().with("hero_glow"), running && !app.profile.bypass, 0.4);
            let t = app.started.elapsed().as_secs_f32();
            kit::headset(&painter, art.shrink(28.0), glow, t);
            if glow > 0.0 && app.visible {
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(50));
            }

            ui.vertical(|ui| {
                ui.add_space(34.0);
                ui.label(RichText::new("HEADSET").size(11.0).color(c.text3).family(semibold()));
                ui.label(RichText::new(&app.settings.headset_label).family(semibold()).size(26.0).color(c.text));
                let out = app.device_name(&app.settings.output_id);
                ui.label(RichText::new(format!("{out} · 7.1 virtual surround")).color(c.text2));
                ui.add_space(10.0);
                let (txt, col) = if running {
                    if app.profile.bypass {
                        ("Bypassed: plain stereo (A/B)", c.caution)
                    } else if app.is_building() {
                        ("Preparing 3D filters…", c.caution)
                    } else {
                        ("Active", c.success)
                    }
                } else if waiting && !app.cable.is_ready() {
                    ("Waiting for the virtual cable", c.caution)
                } else if waiting {
                    ("Starting…", c.caution)
                } else {
                    ("Off", c.text3)
                };
                kit::pill(ui, txt, col);
                ui.add_space(18.0);

                // the main switch
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Spatial sound").family(semibold()).size(18.0).color(c.text));
                    ui.add_space(12.0);
                    let mut on = running;
                    let r = kit::toggle(ui, &mut on);
                    if r.changed() {
                        app.set_sound(on);
                    }
                    ui.label(RichText::new(if running { "On" } else { "Off" }).color(c.text2));
                });
                ui.label(kit::caption("Turns game audio from the virtual 7.1 cable into 3D sound for your headset."));
                ui.add_space(14.0);
                if let Some(tl) = app.telemetry() {
                    let lat = tl.latency_frames.load(Ordering::Relaxed) as f32 / tl.sample_rate.load(Ordering::Relaxed).max(1) as f32 * 1000.0;
                    let drops = tl.underruns.load(Ordering::Relaxed) + tl.overruns.load(Ordering::Relaxed);
                    ui.horizontal(|ui| {
                        stat(ui, "Latency", &format!("{lat:.0} ms"));
                        stat(ui, "DSP load", &format!("{:.0} %", tl.cpu_load.load() * 100.0));
                        stat(ui, "Dropouts", &drops.to_string());
                        let ch = tl.input_channels.load(Ordering::Relaxed);
                        stat(ui, "Game audio", &if ch == 0 { "silent".to_string() } else { format!("{ch} ch") });
                        if let Some(v) = app.windows_volume {
                            let txt = if v.muted { "Muted".to_string() } else if v.db <= -95.0 { "0".to_string() } else { format!("{:.0} dB", v.db) };
                            stat(ui, "Windows volume", &txt);
                        }
                    });
                } else {
                    ui.label(kit::weak("Live stats appear when spatial sound is on."));
                }
            });
        });
    });
    ui.add_space(8.0);

    // ── what needs attention ──────────────────────────────────────────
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

    // ── sound mode ────────────────────────────────────────────────────
    kit::group_title(ui, "Sound mode");
    let avail = ui.available_width();
    let cols = if avail > 900.0 { 4 } else { 2 };
    let gap = 8.0;
    let tile_w = (avail - gap * (cols as f32 - 1.0)) / cols as f32;
    let mut picked = None;
    for row in MODES.chunks(cols) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for (preset, g, name, desc) in row {
                if kit::choice_tile(ui, Vec2::new(tile_w, 132.0), g, name, desc, app.profile.gaming.preset == *preset) {
                    picked = Some(*preset);
                }
            }
        });
        ui.add_space(gap - 8.0);
    }
    if let Some(pr) = picked {
        app.apply_preset(pr);
    }

    // ── quick adjustments ─────────────────────────────────────────────
    kit::group_title(ui, "Quick adjustments");
    let g = &mut app.profile.gaming;
    let enabled = g.enabled;
    kit::setting_row(ui, icon::FOOTSTEP, "Footstep clarity", "Lifts quiet, sudden sounds and pushes back steady noise such as rain, wind and engines.", |ui| {
        ui.add_enabled(enabled, egui::Slider::new(&mut g.footstep_amount, 0.0..=1.0).show_value(false));
    });
    kit::setting_row(ui, icon::SHIELD, "Loud-event control", "Tames explosions and gunfire so they mask less. Raise your volume a little to compensate.", |ui| {
        ui.add_enabled(enabled, egui::Slider::new(&mut g.dynamics_amount, 0.0..=1.0).show_value(false));
    });
    let sp = &mut app.profile.spatial;
    kit::setting_row(ui, icon::COMPARE, "Front / back separation", "Exaggerates the ear cues that tell front from back. 1.2–1.5 works for most people.", |ui| {
        ui.add(egui::Slider::new(&mut sp.spectral_enhance, 0.6..=1.8).fixed_decimals(2));
    });
    kit::setting_row(ui, icon::SOUND, "Room", "A little room puts sound outside your head; less room is sharper.", |ui| {
        ui.add(egui::Slider::new(&mut sp.room_amount, 0.0..=1.0).show_value(false));
    });
    let mut bypass = app.profile.bypass;
    kit::setting_row(ui, icon::COMPARE, "A/B compare", "Plain stereo with no processing, to hear the difference.", |ui| {
        if kit::toggle_labeled(ui, &mut bypass).changed() {
            app.profile.bypass = bypass;
        }
    });

    // ── live ──────────────────────────────────────────────────────────
    if let Some(t) = app.telemetry() {
        kit::group_title(ui, "Live");
        kit::card(ui, |ui| {
            let w = ui.available_width();
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(w * 0.5 - 8.0);
                    ui.label(kit::caption(&format!("Game audio in ({} ch)", t.input_channels.load(Ordering::Relaxed))));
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

fn stat(ui: &mut egui::Ui, label: &str, value: &str) {
    let c = p();
    egui::Frame::new().fill(egui::Color32::from_white_alpha(8)).corner_radius(6).inner_margin(egui::Margin::symmetric(10, 6)).show(ui, |ui| {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.label(RichText::new(label).size(11.0).color(c.text3));
            ui.label(RichText::new(value).family(semibold()).size(15.0).color(c.text));
        });
    });
}
