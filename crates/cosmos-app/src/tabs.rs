//! Dashboard, Spatial, Gaming, EQ and Advanced tabs.

use std::sync::atomic::Ordering;

use eframe::egui::{self, Color32, RichText};
use egui_plot::{GridMark, Line, Plot, PlotPoints, Points};

use cosmos_engine::dsp::biquad::FilterKind;
use cosmos_engine::dsp::peq::{EqBand, EqParams, MAX_BANDS};
use cosmos_engine::gaming::{GamingParams, GamingPreset};
use cosmos_engine::profile::{list_profiles, profiles_dir, slug};
use cosmos_engine::spatial::layout::{HrtfChoice, InputLayout, StereoMode};
use cosmos_engine::spatial::SpatialParams;
use cosmos_engine::Profile;

use crate::app::{CosmosApp, SourceKind};
use crate::widgets::{gain_meter, meter, speaker_ring, ACCENT, SPEAKER_NAMES};

fn section(ui: &mut egui::Ui, title: &str, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::group(ui.style()).inner_margin(10.0).show(ui, |ui| {
        ui.label(RichText::new(title).strong().size(15.0));
        ui.add_space(4.0);
        add(ui);
    });
}

fn hint(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).small().color(ui.visuals().weak_text_color()));
}

const PRESET_INFO: [(GamingPreset, &str); 4] = [
    (GamingPreset::CompetitiveFps, "Strongest footstep clarity: ambience suppression 6 dB, upward compression of quiet detail, explosion ducking, enhanced front/back cues, nearly dry room."),
    (GamingPreset::NaturalGaming, "Balanced: moderate clarity and dynamics control, natural room."),
    (GamingPreset::Cinematic, "Full dynamics and a larger room; no footstep processing."),
    (GamingPreset::Custom, "Your own settings, with optional per-band control in Gaming Mode."),
];

// ───────────────────────────── Dashboard ─────────────────────────────

pub fn dashboard(app: &mut CosmosApp, ui: &mut egui::Ui) {
    ui.columns(2, |cols| {
        let ui = &mut cols[0];
        section(ui, "Audio routing", |ui| {
            egui::Grid::new("routing").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
                ui.label("7.1 source");
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut app.settings.source_kind, SourceKind::Capture, "Virtual cable (capture)");
                    ui.selectable_value(&mut app.settings.source_kind, SourceKind::Loopback, "Loopback of a device");
                });
                ui.end_row();
                ui.label("");
                let kind = app.settings.source_kind;
                let current = app.device_name(&app.settings.source_id);
                egui::ComboBox::from_id_salt("src").width(320.0).selected_text(current).show_ui(ui, |ui| {
                    for d in &app.devices {
                        let ok = match kind {
                            SourceKind::Capture => d.max_input_channels() > 0,
                            SourceKind::Loopback => d.max_output_channels() > 0,
                        };
                        if ok {
                            let ch = if kind == SourceKind::Capture { d.max_input_channels() } else { d.max_output_channels() };
                            let tag = if d.looks_like_virtual_cable() { "  [virtual]" } else { "" };
                            ui.selectable_value(&mut app.settings.source_id, d.id.clone(), format!("{} ({ch} ch){tag}", d.name));
                        }
                    }
                });
                ui.end_row();
                ui.label("Headset output");
                let current = app.device_name(&app.settings.output_id);
                egui::ComboBox::from_id_salt("out").width(320.0).selected_text(current).show_ui(ui, |ui| {
                    for d in app.devices.iter().filter(|d| d.max_output_channels() > 0) {
                        let tag = if d.looks_like_headset() { "  [headset]" } else { "" };
                        ui.selectable_value(&mut app.settings.output_id, d.id.clone(), format!("{} ({} ch){tag}", d.name, d.max_output_channels()));
                    }
                });
                ui.end_row();
            });
            ui.horizontal(|ui| {
                if ui.button("⟳ Refresh devices").clicked() {
                    app.refresh_devices();
                }
                if ui.button("Auto-detect").on_hover_text("Pick the virtual 7.1 cable and the headset automatically").clicked() {
                    app.auto_detect();
                }
                let running = app.pipeline.is_some();
                if ui.button(if running { "Restart processing" } else { "▶ Start processing" }).clicked() {
                    app.start();
                }
                if running && ui.button("■ Stop").clicked() {
                    app.stop();
                }
            });
            let (icon, col) = if app.cable.is_ready() { ("✔", egui::Color32::from_rgb(90, 200, 120)) } else { ("⚠", egui::Color32::from_rgb(230, 170, 60)) };
            ui.label(RichText::new(format!("{icon} {}", app.cable.explain())).color(col));
            egui::CollapsingHeader::new("How to route game audio").show(ui, |ui| {
                hint(ui, "1. Install VB-Audio Virtual Cable (free; signed by its publisher, so Secure Boot, Memory Integrity and anti-cheat such as Vanguard, Ricochet and BattlEye stay happy).\n2. Sound settings (Win+R → mmsys.cpl) → Playback → 'CABLE Input' → Configure → 7.1 Surround; Properties → Advanced → 48000 Hz. Set your headset to 48000 Hz as well.\n3. Make 'CABLE Input' the default playback device (or select it in the game).\n4. Click Auto-detect, then Start. Games now render 7.1; Cosmos turns it into binaural stereo for your headset.\n5. In games, use speaker / home-theatre / 7.1 output and turn the game's own HRTF or headphone mode off.\nCosmos never installs drivers and never modifies the original RedGear driver.");
            });
        });
        ui.add_space(8.0);
        section(ui, "Mode", |ui| {
            ui.horizontal_wrapped(|ui| {
                for (p, _) in PRESET_INFO {
                    let sel = app.profile.gaming.preset == p;
                    if ui.add(egui::Button::selectable(sel, RichText::new(p.label()).size(15.0)).min_size(egui::vec2(120.0, 34.0))).clicked() {
                        app.apply_preset(p);
                    }
                }
            });
            if let Some((_, d)) = PRESET_INFO.iter().find(|(p, _)| *p == app.profile.gaming.preset) {
                hint(ui, d);
            }
        });

        let ui = &mut cols[1];
        section(ui, "Levels", |ui| {
            if let Some(t) = app.telemetry() {
                let input_ch = t.input_channels.load(Ordering::Relaxed);
                ui.label(format!("Input ({input_ch} ch, shown in 7.1 order)"));
                for c in 0..8 {
                    meter(ui, SPEAKER_NAMES[c], t.in_peak_db[c].load(), -60.0);
                }
                ui.add_space(4.0);
                ui.label("Headset output");
                meter(ui, "L", t.out_peak_db[0].load(), -60.0);
                meter(ui, "R", t.out_peak_db[1].load(), -60.0);
                ui.add_space(4.0);
                gain_meter(ui, "Limiter", t.limiter_gr_db.load(), 12.0);
                gain_meter(ui, "Explosion duck", t.duck_db.load(), 12.0);
                gain_meter(ui, "Ambience", t.ambience_db.load(), 12.0);
                for (b, n) in ["Low band", "Mid band", "High band"].iter().enumerate() {
                    gain_meter(ui, n, t.band_gain_db[b].load(), 12.0);
                }
                ui.add_space(4.0);
                ui.label(format!(
                    "DSP load {:.1}% (peak {:.1}%) · latency {:.1} ms · dropouts {}/{}",
                    t.cpu_load.load() * 100.0,
                    t.cpu_load_peak.load() * 100.0,
                    t.latency_frames.load(Ordering::Relaxed) as f32 / t.sample_rate.load(Ordering::Relaxed).max(1) as f32 * 1000.0,
                    t.underruns.load(Ordering::Relaxed),
                    t.overruns.load(Ordering::Relaxed)
                ));
                if !t.filters_ready.load(Ordering::Relaxed) {
                    ui.colored_label(Color32::from_rgb(230, 170, 60), "HRTF filters not ready yet: output is a plain downmix until they are built.");
                }
            } else {
                hint(ui, "Processing is stopped. Choose devices and press Start.");
            }
        });
    });
}

// ───────────────────────────── Spatial ─────────────────────────────

pub fn spatial(app: &mut CosmosApp, ui: &mut egui::Ui) {
    let levels: Option<[f32; 8]> = app.telemetry().map(|t| std::array::from_fn(|c| t.in_peak_db[c].load()));
    ui.columns(2, |cols| {
        let ui = &mut cols[0];
        section(ui, "Virtual speakers (drag to move)", |ui| {
            let sp = &mut app.profile.spatial;
            speaker_ring(ui, 380.0, &mut sp.speaker_az, sp.rotation_deg, levels.as_ref(), &mut app.dragging_speaker);
            ui.horizontal(|ui| {
                if ui.button("Reset positions (ITU-R BS.775)").clicked() {
                    let d = SpatialParams::default();
                    sp.speaker_az = d.speaker_az;
                    sp.speaker_el = d.speaker_el;
                    sp.rotation_deg = 0.0;
                }
            });
            egui::CollapsingHeader::new("Per-speaker level and elevation").show(ui, |ui| {
                egui::Grid::new("spk").num_columns(4).show(ui, |ui| {
                    ui.label("");
                    ui.label("azimuth");
                    ui.label("elevation");
                    ui.label("level");
                    ui.end_row();
                    for i in 0..8 {
                        ui.label(SPEAKER_NAMES[i]);
                        if i == 3 {
                            ui.label("—");
                            ui.label("—");
                        } else {
                            ui.add(egui::DragValue::new(&mut sp.speaker_az[i]).range(-180.0..=180.0).suffix("°"));
                            ui.add(egui::DragValue::new(&mut sp.speaker_el[i]).range(-40.0..=60.0).suffix("°"));
                        }
                        ui.add(egui::Slider::new(&mut sp.speaker_gain_db[i], -13.0..=4.0).suffix(" dB"));
                        ui.end_row();
                    }
                });
            });
        });

        let ui = &mut cols[1];
        let sp = &mut app.profile.spatial;
        section(ui, "Spatial rendering", |ui| {
            ui.checkbox(&mut sp.enabled, "Binaural 7.1 virtualisation");
            ui.add(egui::Slider::new(&mut sp.spectral_enhance, 0.6..=1.8).text("Front/back cue enhancement"));
            hint(ui, "1.0 = measured HRTF. Higher values exaggerate the pinna cues that distinguish front from back (1.2–1.5 recommended).");
            ui.add(egui::Slider::new(&mut sp.width, 0.8..=1.3).text("Spatial width (ITD scale)"));
            ui.add(egui::Slider::new(&mut sp.room_amount, 0.0..=1.0).text("Room reflections"));
            hint(ui, "A little room helps externalisation ('outside the head'); less room = sharper localisation.");
            ui.add(egui::Slider::new(&mut sp.distance_m, 0.8..=4.0).suffix(" m").text("Speaker distance"));
            ui.add(egui::Slider::new(&mut sp.rotation_deg, -180.0..=180.0).suffix("°").text("Rotate all speakers"));
            ui.add(egui::Slider::new(&mut sp.elevation_deg, -20.0..=30.0).suffix("°").text("Elevation offset"));
            ui.add(egui::Slider::new(&mut sp.bass_xover_hz, 40.0..=200.0).suffix(" Hz").logarithmic(true).text("Bass crossover"));
            ui.add(egui::Slider::new(&mut sp.lfe_gain_db, -12.0..=6.0).suffix(" dB").text("LFE level"));
            ui.add(egui::Slider::new(&mut sp.output_gain_db, -12.0..=6.0).suffix(" dB").text("Binaural output gain"));
            ui.horizontal(|ui| {
                ui.label("HRIR length");
                for n in [256usize, 512, 1024] {
                    ui.selectable_value(&mut sp.ir_len, n, n.to_string());
                }
            });
            ui.checkbox(&mut sp.diffuse_eq, "Diffuse-field equalisation (neutral timbre)");
        });
        ui.add_space(8.0);
        section(ui, "HRTF (head-related transfer functions)", |ui| {
            let builtin = matches!(sp.hrtf, HrtfChoice::BuiltinKemar);
            if ui.radio(builtin, "Built-in: MIT KEMAR (normal pinna)").clicked() {
                sp.hrtf = HrtfChoice::BuiltinKemar;
            }
            ui.horizontal(|ui| {
                if ui.radio(!builtin, "SOFA file:").clicked() && !app.sofa_field.is_empty() {
                    sp.hrtf = HrtfChoice::SofaFile(app.sofa_field.clone());
                }
                ui.add(egui::TextEdit::singleline(&mut app.sofa_field).hint_text(r"C:\HRTF\my_ears.sofa").desired_width(240.0));
                if ui.button("Load").clicked() {
                    match cosmos_engine::spatial::HrirDataset::from_file(std::path::Path::new(app.sofa_field.trim())) {
                        Ok(ds) => {
                            sp.hrtf = HrtfChoice::SofaFile(app.sofa_field.trim().to_string());
                            app.error = None;
                            app.status = format!("Loaded {} ({} directions, {} Hz)", ds.name, ds.count(), ds.sample_rate);
                        }
                        Err(e) => app.error = Some(format!("SOFA: {e}")),
                    }
                }
            });
            hint(ui, "Any SimpleFreeFieldHRIR .sofa file works (SADIE II, ARI, CIPIC, HUTUBS, LISTEN…). A personal or better-matching HRTF is the biggest single improvement to front/back accuracy. Use the Test Lab to compare.");
        });
        ui.add_space(8.0);
        section(ui, "Input", |ui| {
            egui::ComboBox::from_label("Input channel layout").selected_text(format!("{:?}", sp.input_layout)).show_ui(ui, |ui| {
                for l in [InputLayout::Auto, InputLayout::Stereo, InputLayout::Quad, InputLayout::Surround51Side, InputLayout::Surround51Back, InputLayout::Surround71] {
                    ui.selectable_value(&mut sp.input_layout, l, format!("{l:?}"));
                }
            });
            ui.horizontal(|ui| {
                ui.label("Stereo sources:");
                ui.selectable_value(&mut sp.stereo_mode, StereoMode::Virtualize, "Virtual front speakers");
                ui.selectable_value(&mut sp.stereo_mode, StereoMode::Passthrough, "Pass through");
            });
        });
    });
}

// ───────────────────────────── Gaming ─────────────────────────────

pub fn gaming(app: &mut CosmosApp, ui: &mut egui::Ui) {
    section(ui, "Gaming Mode", |ui| {
        ui.horizontal(|ui| {
            for (p, _) in PRESET_INFO {
                let sel = app.profile.gaming.preset == p;
                if ui.add(egui::Button::selectable(sel, RichText::new(p.label()).size(16.0)).min_size(egui::vec2(150.0, 40.0))).clicked() {
                    app.apply_preset(p);
                }
            }
        });
        if let Some((_, d)) = PRESET_INFO.iter().find(|(p, _)| *p == app.profile.gaming.preset) {
            hint(ui, d);
        }
    });
    ui.add_space(8.0);
    let tel: Option<([f32; 3], f32, f32)> = app.telemetry().map(|t| ([t.band_gain_db[0].load(), t.band_gain_db[1].load(), t.band_gain_db[2].load()], t.duck_db.load(), t.ambience_db.load()));
    let g = &mut app.profile.gaming;
    ui.columns(2, |cols| {
        let ui = &mut cols[0];
        section(ui, "Footstep clarity & dynamics", |ui| {
            ui.checkbox(&mut g.enabled, "Enable gaming processing");
            ui.add_enabled_ui(g.enabled, |ui| {
                ui.add(egui::Slider::new(&mut g.footstep_amount, 0.0..=1.0).text("Footstep clarity"));
                hint(ui, "Suppresses steady background (rain, wind, engines) by up to 6 dB, lifts quiet transient detail (up to +9 dB in the 2.2 kHz+ band) and emphasises onsets. Quiet, sudden sounds become easier to hear relative to steady and loud sound.");
                ui.add(egui::Slider::new(&mut g.dynamics_amount, 0.0..=1.0).text("Loud-event control"));
                hint(ui, "Compresses loud events and ducks low-frequency rumble (explosions) so it masks less of the mid/high range. Reduces overall loudness: raise your volume to compensate.");
                ui.add(egui::Slider::new(&mut g.link, 0.0..=1.0).text("Channel link"));
                hint(ui, "1.0 = all channels share one gain per band, so the game's panning is preserved exactly. Below 0.6 directional level differences may shrink.");
                let (f, d) = g.preset.macros();
                if (g.footstep_amount - f).abs() > 1e-3 || (g.dynamics_amount - d).abs() > 1e-3 {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("modified from preset").italics());
                        if ui.small_button("reset").clicked() {
                            g.footstep_amount = f;
                            g.dynamics_amount = d;
                        }
                    });
                }
            });
            hint(ui, "Honest note: no filter can identify footsteps in a mixed game stream. Any quiet transient in the same bands (reloads, shell casings, rain drops) is treated the same way. See docs/RESEARCH.md.");
        });
        ui.add_space(8.0);
        section(ui, "Per-channel depth", |ui| {
            egui::Grid::new("chw").num_columns(2).show(ui, |ui| {
                for c in 0..8 {
                    ui.label(SPEAKER_NAMES[c]);
                    ui.add(egui::Slider::new(&mut g.channel_weight[c], 0.0..=1.5));
                    ui.end_row();
                }
            });
            hint(ui, "Lower the centre (dialogue) or LFE depth here. Rear and side channels are where unseen enemies usually are.");
        });

        let ui = &mut cols[1];
        section(ui, "Live activity", |ui| {
            if let Some((bands, duck, amb)) = tel {
                gain_meter(ui, "Ambience", amb, 12.0);
                gain_meter(ui, "Explosion duck", duck, 12.0);
                for (b, n) in ["Low <220 Hz", "Mid", "High >2.2 kHz"].iter().enumerate() {
                    gain_meter(ui, n, bands[b], 12.0);
                }
            } else {
                hint(ui, "Start processing to see live gain changes.");
            }
        });
        ui.add_space(8.0);
        section(ui, "Advanced (Custom preset)", |ui| {
            let custom = g.preset == GamingPreset::Custom;
            ui.add_enabled_ui(custom, |ui| {
                if ui.checkbox(&mut g.use_advanced, "Use explicit per-band settings").changed() && g.use_advanced {
                    g.advanced = g.derived();
                    g.advanced_ambience = g.derived_ambience();
                }
            });
            if !custom {
                hint(ui, "Select the Custom preset to edit individual bands.");
            }
            if custom && g.use_advanced {
                advanced_gaming(ui, g);
            }
        });
    });
}

fn advanced_gaming(ui: &mut egui::Ui, g: &mut GamingParams) {
    let a = &mut g.advanced_ambience;
    ui.label(RichText::new("Ambience suppression (STFT)").strong());
    ui.checkbox(&mut a.enabled, "enabled");
    ui.add(egui::Slider::new(&mut a.depth_db, 0.0..=12.0).suffix(" dB").text("depth"));
    ui.add(egui::Slider::new(&mut a.floor_window_s, 0.5..=5.0).suffix(" s").text("stationary after"));
    ui.add(egui::Slider::new(&mut a.sensitivity_db, -6.0..=12.0).suffix(" dB").text("onset sensitivity"));
    ui.add(egui::Slider::new(&mut a.release_ms, 20.0..=300.0).suffix(" ms").text("release"));
    ui.add_space(6.0);
    let m = &mut g.advanced;
    ui.label(RichText::new("Multiband").strong());
    ui.checkbox(&mut m.enabled, "enabled");
    ui.add(egui::Slider::new(&mut m.split_low_hz, 80.0..=500.0).logarithmic(true).suffix(" Hz").text("low/mid split"));
    ui.add(egui::Slider::new(&mut m.split_high_hz, 1000.0..=6000.0).logarithmic(true).suffix(" Hz").text("mid/high split"));
    for (b, name) in ["Low", "Mid", "High"].iter().enumerate() {
        egui::CollapsingHeader::new(format!("{name} band")).id_salt(format!("band{b}")).show(ui, |ui| {
            let d = &mut m.dynamics[b];
            ui.add(egui::Slider::new(&mut m.band_gain_db[b], -12.0..=12.0).suffix(" dB").text("band gain"));
            ui.checkbox(&mut d.comp_enabled, "compressor");
            ui.add(egui::Slider::new(&mut d.comp_threshold_db, -50.0..=0.0).suffix(" dB").text("threshold"));
            ui.add(egui::Slider::new(&mut d.comp_ratio, 1.0..=10.0).text("ratio"));
            ui.checkbox(&mut d.up_enabled, "upward compression (lift quiet detail)");
            ui.add(egui::Slider::new(&mut d.up_threshold_db, -70.0..=-20.0).suffix(" dB").text("lift below"));
            ui.add(egui::Slider::new(&mut d.up_ratio, 1.0..=4.0).text("lift ratio"));
            ui.add(egui::Slider::new(&mut d.up_max_gain_db, 0.0..=15.0).suffix(" dB").text("max lift"));
            ui.add(egui::Slider::new(&mut d.up_noise_margin_db, 3.0..=20.0).suffix(" dB").text("above noise floor by"));
            ui.checkbox(&mut d.exp_enabled, "expander (reduce hiss)");
            ui.add(egui::Slider::new(&mut d.exp_threshold_db, -90.0..=-30.0).suffix(" dB").text("expander threshold"));
            ui.add(egui::Slider::new(&mut d.attack_ms, 0.5..=50.0).logarithmic(true).suffix(" ms").text("attack"));
            ui.add(egui::Slider::new(&mut d.release_ms, 20.0..=1000.0).logarithmic(true).suffix(" ms").text("release"));
            let t = &mut m.transient[b];
            ui.checkbox(&mut t.enabled, "transient emphasis");
            ui.add(egui::Slider::new(&mut t.attack_amount, -1.0..=1.5).text("onset amount"));
            ui.add(egui::Slider::new(&mut t.max_gain_db, 0.0..=12.0).suffix(" dB").text("max onset gain"));
        });
    }
    ui.checkbox(&mut m.low_duck.enabled, "low-band ducking (explosions)");
    ui.add(egui::Slider::new(&mut m.low_duck.max_depth_db, 0.0..=15.0).suffix(" dB").text("max duck"));
    ui.add(egui::Slider::new(&mut m.low_duck.threshold_db, -50.0..=-10.0).suffix(" dB").text("duck above"));
}

// ───────────────────────────── EQ ─────────────────────────────

fn fmt_hz(f: f64) -> String {
    if f >= 1000.0 {
        format!("{}k", (f / 100.0).round() / 10.0)
    } else {
        format!("{}", f.round())
    }
}

fn kind_name(k: FilterKind) -> &'static str {
    match k {
        FilterKind::Peak => "Peak",
        FilterKind::LowShelf => "Low shelf",
        FilterKind::HighShelf => "High shelf",
        FilterKind::LowPass => "Low pass",
        FilterKind::HighPass => "High pass",
        FilterKind::AllPass => "All pass",
    }
}

fn eq_presets() -> Vec<(&'static str, EqParams)> {
    let flat = EqParams::default();
    let mut presence = EqParams::default();
    // gentle presence lift where footstep scuffs and clicks live; small low-mid cut
    presence.bands[3].gain_db = -2.0; // 250 Hz
    presence.bands[7].gain_db = 2.0; // 4 kHz
    presence.bands[6].gain_db = 1.0; // 2 kHz
    let mut bass_cut = EqParams::default();
    bass_cut.bands[0].gain_db = -4.0;
    bass_cut.bands[1].gain_db = -2.0;
    let mut warm = EqParams::default();
    warm.bands[1].gain_db = 2.0;
    warm.bands[9].gain_db = -2.0;
    vec![("Flat", flat), ("Footstep presence (mild)", presence), ("Less bass", bass_cut), ("Warm", warm)]
}

pub fn eq(app: &mut CosmosApp, ui: &mut egui::Ui) {
    let fs = app.pipeline.as_ref().map(|p| p.sample_rate as f32).unwrap_or(app.settings.sample_rate as f32);
    let eq = &mut app.profile.eq;
    ui.horizontal(|ui| {
        ui.checkbox(&mut eq.enabled, RichText::new("Equalizer enabled").strong());
        ui.separator();
        ui.label("Presets:");
        for (n, p) in eq_presets() {
            if ui.button(n).clicked() {
                *eq = p;
            }
        }
    });
    hint(ui, "Drag the points to set frequency and gain; edit Q and filter type in the table. The EQ runs after binaural rendering (headphone correction / taste) and does not change direction cues between channels.");

    // response curve
    let n = 400;
    let curve: Vec<[f64; 2]> = (0..n)
        .map(|i| {
            let lf = (20f64).log10() + (i as f64 / (n - 1) as f64) * ((20_000f64).log10() - (20f64).log10());
            let f = 10f64.powf(lf) as f32;
            [lf, if eq.enabled { eq.response_db(fs, f) as f64 } else { 0.0 }]
        })
        .collect();
    let handles: Vec<(usize, [f64; 2])> = eq.bands.iter().enumerate().filter(|(_, b)| b.enabled).map(|(i, b)| (i, [(b.freq as f64).log10(), if matches!(b.kind, FilterKind::LowPass | FilterKind::HighPass | FilterKind::AllPass) { 0.0 } else { b.gain_db as f64 }])).collect();
    let selected = app.eq_selected;
    let resp = Plot::new("eq_plot")
        .height(300.0)
        .allow_drag(false)
        .allow_zoom(false)
        .allow_scroll(false)
        .allow_boxed_zoom(false)
        .allow_double_click_reset(false)
        .show_x(false)
        .x_axis_formatter(|m: GridMark, _| fmt_hz(10f64.powf(m.value)))
        .x_grid_spacer(egui_plot::log_grid_spacer(10))
        .label_formatter(|_| None)
        .show(ui, |pui| {
            pui.set_plot_bounds_x((20f64).log10()..=(20_000f64).log10());
            pui.set_plot_bounds_y(-16.0..=16.0);
            pui.line(Line::new("0 dB", PlotPoints::new(vec![[1.0, 0.0], [5.0, 0.0]])).color(Color32::DARK_GRAY));
            pui.line(Line::new("Response", PlotPoints::new(curve)).color(ACCENT).width(2.5));
            for (i, p) in &handles {
                let sel = selected == Some(*i);
                pui.points(Points::new(format!("band {}", i + 1), PlotPoints::new(vec![*p])).radius(if sel { 8.0 } else { 6.0 }).color(if sel { Color32::WHITE } else { Color32::from_rgb(240, 200, 80) }).filled(true));
            }
        });
    let tr = resp.transform;
    let r = &resp.response;
    if r.drag_started() || r.clicked() {
        if let Some(pp) = r.interact_pointer_pos() {
            let near = handles.iter().map(|(i, p)| (*i, tr.position_from_point(&egui_plot::PlotPoint::new(p[0], p[1])).distance(pp))).filter(|(_, d)| *d < 14.0).min_by(|a, b| a.1.partial_cmp(&b.1).unwrap());
            app.eq_drag = near.map(|(i, _)| i);
            if let Some((i, _)) = near {
                app.eq_selected = Some(i);
            }
        }
    }
    if r.dragged() {
        if let (Some(i), Some(pp)) = (app.eq_drag, r.interact_pointer_pos()) {
            let v = tr.value_from_position(pp);
            let b = &mut eq.bands[i];
            b.freq = 10f32.powf(v.x as f32).clamp(20.0, 20_000.0).round();
            if !matches!(b.kind, FilterKind::LowPass | FilterKind::HighPass | FilterKind::AllPass) {
                b.gain_db = ((v.y as f32) * 10.0).round().clamp(-150.0, 150.0) / 10.0;
            }
        }
    }
    if r.drag_stopped() {
        app.eq_drag = None;
    }

    ui.horizontal(|ui| {
        ui.add(egui::Slider::new(&mut eq.preamp_db, -15.0..=6.0).suffix(" dB").text("Preamp"));
        if ui.button("Auto preamp (avoid clipping)").clicked() {
            eq.preamp_db = eq.auto_preamp_db(fs);
        }
        if eq.bands.len() < MAX_BANDS && ui.button("+ Add band").clicked() {
            eq.bands.push(EqBand::peak(1000.0, 1.0, 0.0));
        }
    });
    let mut remove = None;
    egui::Grid::new("eq_bands").striped(true).num_columns(7).spacing([10.0, 4.0]).show(ui, |ui| {
        for h in ["#", "on", "type", "frequency", "gain", "Q", ""] {
            ui.label(RichText::new(h).strong());
        }
        ui.end_row();
        for (i, b) in eq.bands.iter_mut().enumerate() {
            let sel = app.eq_selected == Some(i);
            if ui.selectable_label(sel, format!("{}", i + 1)).clicked() {
                app.eq_selected = Some(i);
            }
            ui.checkbox(&mut b.enabled, "");
            egui::ComboBox::from_id_salt(("kind", i)).selected_text(kind_name(b.kind)).width(100.0).show_ui(ui, |ui| {
                for k in [FilterKind::Peak, FilterKind::LowShelf, FilterKind::HighShelf, FilterKind::LowPass, FilterKind::HighPass] {
                    ui.selectable_value(&mut b.kind, k, kind_name(k));
                }
            });
            let sp = b.freq as f64 * 0.01;
            ui.add(egui::DragValue::new(&mut b.freq).range(20.0..=20_000.0).speed(sp).suffix(" Hz"));
            ui.add_enabled(!matches!(b.kind, FilterKind::LowPass | FilterKind::HighPass | FilterKind::AllPass), egui::DragValue::new(&mut b.gain_db).range(-15.0..=15.0).speed(0.1).suffix(" dB"));
            ui.add(egui::DragValue::new(&mut b.q).range(0.1..=10.0).speed(0.01));
            if ui.small_button("✖").on_hover_text("remove band").clicked() {
                remove = Some(i);
            }
            ui.end_row();
        }
    });
    if let Some(i) = remove {
        eq.bands.remove(i);
        app.eq_selected = None;
        app.eq_drag = None;
    }
}

// ───────────────────────────── Advanced ─────────────────────────────

pub fn advanced(app: &mut CosmosApp, ui: &mut egui::Ui) {
    ui.columns(2, |cols| {
        let ui = &mut cols[0];
        section(ui, "Audio engine", |ui| {
            let s = &mut app.settings;
            egui::Grid::new("eng").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
                ui.label("Sample rate");
                ui.horizontal(|ui| {
                    for r in [44_100u32, 48_000, 96_000] {
                        ui.selectable_value(&mut s.sample_rate, r, format!("{} kHz", r as f32 / 1000.0));
                    }
                });
                ui.end_row();
                ui.label("Device buffer");
                egui::ComboBox::from_id_salt("buf").selected_text(s.buffer_frames.map(|b| format!("{b} frames")).unwrap_or("driver default".into())).show_ui(ui, |ui| {
                    ui.selectable_value(&mut s.buffer_frames, None, "driver default");
                    for b in [64u32, 128, 256, 480, 512, 1024] {
                        ui.selectable_value(&mut s.buffer_frames, Some(b), format!("{b} frames"));
                    }
                });
                ui.end_row();
                ui.label("HRTF partition");
                ui.horizontal(|ui| {
                    for b in [64usize, 128, 256] {
                        ui.selectable_value(&mut s.block, b, b.to_string());
                    }
                });
                ui.end_row();
                ui.label("Sync cushion");
                ui.add(egui::Slider::new(&mut s.fifo_ms, 3.0..=40.0).suffix(" ms"));
                ui.end_row();
                ui.label("Start with Windows session");
                ui.checkbox(&mut s.autostart, "start processing when the app opens");
                ui.end_row();
            });
            let fs = s.sample_rate as f32;
            let lat = (s.fifo_ms * 0.001 * fs + s.block as f32 + cosmos_engine::dsp::stationary::LATENCY as f32 + 72.0) / fs * 1000.0;
            ui.label(format!("Estimated added latency ≈ {lat:.1} ms (+ device buffers). Smaller cushion/partition = lower latency, higher dropout risk."));
            if ui.button("Apply (restart processing)").clicked() {
                let was = app.pipeline.is_some();
                app.save_settings();
                if was {
                    app.start();
                }
            }
        });
        ui.add_space(8.0);
        section(ui, "DSP stages", |ui| {
            let p = &mut app.profile;
            ui.checkbox(&mut p.bypass, "Bypass everything (plain stereo downmix)");
            ui.checkbox(&mut p.spatial.enabled, "Binaural rendering");
            ui.checkbox(&mut p.gaming.enabled, "Gaming processing");
            ui.checkbox(&mut p.eq.enabled, "Equalizer");
            ui.checkbox(&mut p.output.limiter_enabled, "Output limiter");
            ui.add(egui::Slider::new(&mut p.output.ceiling_db, -6.0..=0.0).suffix(" dBFS").text("Limiter ceiling"));
            ui.add(egui::Slider::new(&mut p.output.master_gain_db, -20.0..=12.0).suffix(" dB").text("Master gain"));
        });
        ui.add_space(8.0);
        section(ui, "Devices (detected capabilities)", |ui| {
            hint(ui, "What Windows reports for each device. Cosmos never assumes capabilities the device does not report.");
            for d in &app.devices {
                egui::CollapsingHeader::new(&d.name).id_salt(&d.id).show(ui, |ui| {
                    ui.label(RichText::new(d.capability_report()).monospace().small());
                });
            }
        });

        let ui = &mut cols[1];
        section(ui, "Profiles", |ui| {
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut app.profile_name).desired_width(200.0));
                if ui.button("Save").clicked() && !app.profile_name.trim().is_empty() {
                    app.profile.name = app.profile_name.trim().to_string();
                    let path = profiles_dir().join(format!("{}.json", slug(&app.profile.name)));
                    match app.profile.save(&path) {
                        Ok(()) => app.status = format!("Saved {}", path.display()),
                        Err(e) => app.error = Some(format!("save: {e}")),
                    }
                }
            });
            let mut load = None;
            let mut delete = None;
            for (name, path) in list_profiles() {
                ui.horizontal(|ui| {
                    ui.label(&name);
                    if ui.small_button("load").clicked() {
                        load = Some(path.clone());
                    }
                    if ui.small_button("delete").clicked() {
                        delete = Some(path.clone());
                    }
                });
            }
            if let Some(p) = load {
                match Profile::load(&p) {
                    Ok(pr) => {
                        app.profile_name = pr.name.clone();
                        app.profile = pr;
                    }
                    Err(e) => app.error = Some(format!("load: {e}")),
                }
            }
            if let Some(p) = delete {
                let _ = std::fs::remove_file(p);
            }
            hint(ui, &format!("Stored in {}", profiles_dir().display()));
            ui.separator();
            ui.label(RichText::new("Backup for Windows reinstall").strong());
            ui.horizontal(|ui| {
                ui.label("Folder:");
                ui.add(egui::TextEdit::singleline(&mut app.settings.backup_dir).hint_text(r"D:\CosmosKit\profiles").desired_width(260.0));
            });
            ui.horizontal(|ui| {
                let dir = app.settings.backup_dir.trim().to_string();
                if ui.add_enabled(!dir.is_empty(), egui::Button::new("Back up settings + profiles")).clicked() {
                    app.backup_to(&dir);
                }
                if ui.add_enabled(!dir.is_empty(), egui::Button::new("Restore")).clicked() {
                    app.restore_from(&dir);
                }
            });
            hint(ui, "Point this at the 'profiles' folder of your CosmosKit (USB stick or another drive). After reinstalling Windows, setup-after-reinstall.ps1 restores it automatically; devices are found again by name.");
            ui.separator();
            ui.horizontal(|ui| {
                ui.label("File:");
                ui.add(egui::TextEdit::singleline(&mut app.path_field).hint_text(r"C:\Users\me\Desktop\profile.json").desired_width(260.0));
            });
            ui.horizontal(|ui| {
                if ui.button("Import profile").clicked() {
                    match Profile::load(std::path::Path::new(app.path_field.trim())) {
                        Ok(pr) => {
                            app.profile_name = pr.name.clone();
                            app.profile = pr;
                        }
                        Err(e) => app.error = Some(format!("import: {e}")),
                    }
                }
                if ui.button("Export profile").clicked() {
                    if let Err(e) = app.profile.save(std::path::Path::new(app.path_field.trim())) {
                        app.error = Some(format!("export: {e}"));
                    }
                }
                if ui.button("Export HeSuVi HRIR (.wav)").on_hover_text("14-channel HRIR for HeSuVi / Equalizer APO, spatial part only").clicked() {
                    let r = export_hesuvi(&app.profile.spatial, app.path_field.trim(), app.settings.sample_rate);
                    match r {
                        Ok(m) => app.status = m,
                        Err(e) => app.error = Some(e),
                    }
                }
            });
            if ui.button("Reset to factory Competitive preset").clicked() {
                app.profile = Profile::preset(GamingPreset::CompetitiveFps);
                app.profile_name = app.profile.name.clone();
            }
        });
        ui.add_space(8.0);
        section(ui, "About", |ui| {
            ui.label("Cosmos 7.1 — open replacement software for C-Media based 7.1 USB headsets (RedGear Cosmo 7.1 and similar).");
            hint(ui, "HRTF data: MIT KEMAR (Gardner & Martin, MIT Media Lab). SOFA reader: libmysofa (BSD-3-Clause). GUI: egui/eframe (MIT/Apache-2.0). Audio I/O: cpal (Apache-2.0). Cosmos itself is MIT OR Apache-2.0. Not affiliated with RedGear or C-Media.");
        });
    });
}

fn export_hesuvi(sp: &SpatialParams, path: &str, rate: u32) -> Result<String, String> {
    if path.is_empty() {
        return Err("enter a file path first".into());
    }
    let irs = cosmos_engine::control::build_irs(sp, rate as f64, &cosmos_engine::control::new_cache())?;
    let order = [(0, 0), (0, 1), (6, 0), (6, 1), (4, 0), (4, 1), (2, 0), (1, 1), (1, 0), (7, 1), (7, 0), (5, 1), (5, 0), (2, 1)];
    let spec = hound::WavSpec { channels: 14, sample_rate: rate, bits_per_sample: 32, sample_format: hound::SampleFormat::Float };
    let mut w = hound::WavWriter::create(path, spec).map_err(|e| e.to_string())?;
    for i in 0..irs.len {
        for &(s, e) in &order {
            w.write_sample(irs.ir[s][e][i]).map_err(|e| e.to_string())?;
        }
    }
    w.finalize().map_err(|e| e.to_string())?;
    Ok(format!("Wrote {path} ({} taps @ {rate} Hz)", irs.len))
}
