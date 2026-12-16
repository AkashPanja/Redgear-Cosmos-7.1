//! Blind localisation test ("Test Lab").
//!
//! Short stimuli are rendered offline from random directions through two or three systems
//! (current profile, plain-HRIR reference, optionally the stereo downmix), loudness-matched,
//! shuffled and played without telling the listener which system is which. The listener clicks
//! the perceived direction. Results: absolute azimuth error, front/back confusions and lateral
//! error per system, exportable as CSV. This is the perceptual check that the objective
//! evaluation (`cosmos-cli eval`) cannot replace.

use std::thread::JoinHandle;

use eframe::egui::{self, Color32, RichText};
use egui_plot::{Plot, PlotPoints, Points};

use cosmos_audio::Player;
use cosmos_engine::Profile;
use cosmos_eval::localization::{ang_err, front_back_confused, lateral};
use cosmos_eval::render::{pan_ring, render};
use cosmos_eval::signals::{footstep, noise_burst, set_rms_db, Rng};

use crate::app::CosmosApp;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Stimulus {
    Noise,
    Footsteps,
}

struct Stim {
    cond: usize,
    az: f32,
    audio: Vec<f32>,
}

struct Prepared {
    rate: u32,
    labels: Vec<String>,
    trials: Vec<Stim>,
}

pub struct TrialResult {
    pub cond: usize,
    pub target: f32,
    pub response: f32,
}

pub struct TestLab {
    pub per_condition: usize,
    pub include_downmix: bool,
    pub stimulus: Stimulus,
    pub training: bool,
    job: Option<JoinHandle<Result<Prepared, String>>>,
    prepared: Option<Prepared>,
    player: Option<Player>,
    current: usize,
    plays: usize,
    results: Vec<TrialResult>,
    feedback: Option<(f32, f32)>,
    message: String,
}

impl Default for TestLab {
    fn default() -> Self {
        Self { per_condition: 12, include_downmix: false, stimulus: Stimulus::Footsteps, training: false, job: None, prepared: None, player: None, current: 0, plays: 0, results: Vec::new(), feedback: None, message: String::new() }
    }
}

impl TestLab {
    pub fn stop_playback(&mut self) {
        self.player = None;
    }

    pub fn poll(&mut self, ctx: &egui::Context) {
        if self.job.as_ref().is_some_and(|j| j.is_finished()) {
            match self.job.take().unwrap().join() {
                Ok(Ok(p)) => {
                    self.prepared = Some(p);
                    self.current = 0;
                    self.plays = 0;
                    self.results.clear();
                    self.feedback = None;
                    self.message.clear();
                }
                Ok(Err(e)) => self.message = e,
                Err(_) => self.message = "preparation failed".into(),
            }
        }
        if self.job.is_some() || self.player.as_ref().is_some_and(|p| !p.is_done()) {
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
        }
        if self.player.as_ref().is_some_and(|p| p.is_done()) {
            self.player = None;
        }
    }

    fn prepare(&mut self, current: Profile, output: String) {
        let n = self.per_condition.max(4);
        let with_dm = self.include_downmix;
        let stim_kind = self.stimulus;
        let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(1);
        self.message = "Rendering stimuli…".into();
        self.job = Some(std::thread::spawn(move || -> Result<Prepared, String> {
            let (rate, _) = cosmos_audio::player::output_format(&output).map_err(|e| format!("{e:#}"))?;
            let fs = rate as f32;
            let mut a = current;
            a.bypass = false;
            let mut conds = vec![("Current profile".to_string(), a), ("Plain HRIR reference".to_string(), cosmos_eval::systems::plain_hrir())];
            if with_dm {
                conds.push(("Stereo downmix".to_string(), Profile::reference_downmix()));
            }
            let mut rng = Rng::new(seed);
            // the stimulus: either a noise burst or a pair of footsteps
            let mono = match stim_kind {
                Stimulus::Noise => noise_burst(fs, 250.0, seed ^ 0x55),
                Stimulus::Footsteps => {
                    let mut x = footstep(fs, seed ^ 7, -12.0);
                    x.extend(std::iter::repeat_n(0.0, (0.25 * fs) as usize));
                    x.extend(footstep(fs, seed ^ 8, -12.0));
                    x
                }
            };
            let seg = mono.len() + (0.35 * fs) as usize;
            let gap = (0.3 * fs) as usize;
            let mut trials = Vec::new();
            for (ci, (_, prof)) in conds.iter().enumerate() {
                // directions: n evenly spaced, randomly rotated, ±5° jitter
                let rot = rng.uniform() * 180.0;
                let dirs: Vec<f32> = (0..n).map(|k| ((k as f32 * 360.0 / n as f32 + rot + rng.uniform() * 5.0 + 540.0).rem_euclid(360.0) - 180.0).round()).collect();
                let total = dirs.len() * (seg + gap);
                let mut input: [Vec<f32>; 8] = std::array::from_fn(|_| vec![0.0; total]);
                for (k, az) in dirs.iter().enumerate() {
                    let p = pan_ring(&mono, *az, &prof.spatial.speaker_az);
                    for c in 0..8 {
                        input[c][k * (seg + gap)..k * (seg + gap) + mono.len()].copy_from_slice(&p[c]);
                    }
                }
                let y = render(prof, &input, fs, 512);
                for (k, az) in dirs.iter().enumerate() {
                    let o = k * (seg + gap);
                    let mut l = y[0][o..o + seg].to_vec();
                    let mut r = y[1][o..o + seg].to_vec();
                    // loudness match: same RMS over both ears for every stimulus
                    let mut both: Vec<f32> = l.iter().chain(&r).copied().collect();
                    let before = both.iter().map(|v| v * v).sum::<f32>().sqrt();
                    set_rms_db(&mut both, -26.0);
                    let g = if before > 0.0 { both.iter().map(|v| v * v).sum::<f32>().sqrt() / before } else { 0.0 };
                    l.iter_mut().chain(r.iter_mut()).for_each(|v| *v *= g);
                    let audio: Vec<f32> = l.iter().zip(&r).flat_map(|(a, b)| [a.clamp(-1.0, 1.0), b.clamp(-1.0, 1.0)]).collect();
                    trials.push(Stim { cond: ci, az: *az, audio });
                }
            }
            // shuffle (Fisher–Yates)
            for i in (1..trials.len()).rev() {
                let j = (((rng.uniform() + 1.0) * 0.5) * (i + 1) as f32) as usize;
                trials.swap(i, j.min(i));
            }
            Ok(Prepared { rate, labels: conds.into_iter().map(|(l, _)| l).collect(), trials })
        }));
    }

    fn csv(&self) -> String {
        let labels = self.prepared.as_ref().map(|p| p.labels.clone()).unwrap_or_default();
        let mut s = String::from("trial,system,target_deg,response_deg,abs_error_deg,front_back_confusion\n");
        for (i, r) in self.results.iter().enumerate() {
            let fb = (r.target.abs() - 90.0).abs() >= 15.0 && front_back_confused(r.target, r.response);
            s += &format!("{},{},{},{},{:.1},{}\n", i + 1, labels.get(r.cond).cloned().unwrap_or_default(), r.target, r.response, ang_err(r.target, r.response), fb as u8);
        }
        s
    }
}

pub fn ui(app: &mut CosmosApp, ui: &mut egui::Ui) {
    crate::kit::page_header(ui, "Test lab", "Blind listening tests: hear a sound, click where it came from. Compare HRTFs and settings with real numbers.");
    ui.label(crate::kit::strong("Blind localisation test"));
    ui.label(RichText::new("Stimuli come from random directions, rendered by your current profile and by a plain-HRIR reference, at equal loudness and in random order. You are not told which system played. Click where you heard the sound. This is the honest way to check whether the processing actually helps you.").color(ui.visuals().weak_text_color()));
    ui.add_space(6.0);
    let running_prepare = app.testlab.job.is_some();
    let in_test = app.testlab.prepared.as_ref().is_some_and(|p| app.testlab.current < p.trials.len());

    if !in_test {
        egui::Frame::group(ui.style()).inner_margin(10.0).show(ui, |ui| {
            let t = &mut app.testlab;
            ui.horizontal(|ui| {
                ui.label("Stimulus:");
                ui.selectable_value(&mut t.stimulus, Stimulus::Footsteps, "Footsteps");
                ui.selectable_value(&mut t.stimulus, Stimulus::Noise, "Noise burst");
            });
            ui.add(egui::Slider::new(&mut t.per_condition, 4..=36).text("trials per system"));
            ui.checkbox(&mut t.include_downmix, "Also test plain stereo (no virtual surround)");
            ui.checkbox(&mut t.training, "Training mode (show the correct direction after each answer)");
            ui.label(format!("Output: {}", app.device_name(&app.settings.output_id)));
            ui.horizontal(|ui| {
                let can = !running_prepare && !app.settings.output_id.is_empty();
                if ui.add_enabled(can, egui::Button::new("Prepare test")).clicked() {
                    app.stop();
                    let (p, o) = (app.profile.clone(), app.settings.output_id.clone());
                    app.testlab.prepare(p, o);
                }
                if running_prepare {
                    ui.spinner();
                }
                ui.label(&app.testlab.message);
            });
            ui.label(RichText::new("Real-time processing is stopped during the test so the stimuli are heard exactly as rendered.").small());
        });
    }

    let t = &mut app.testlab;
    if let Some((total, rate, audio)) = t.prepared.as_ref().map(|p| (p.trials.len(), p.rate, p.trials.get(t.current).map(|s| s.audio.clone()))) {
        if t.current < total {
            let audio = audio.unwrap_or_default();
            ui.add_space(8.0);
            ui.label(RichText::new(format!("Trial {} of {}", t.current + 1, total)).size(18.0).strong());
            let mut abort = false;
            ui.horizontal(|ui| {
                let playing = t.player.is_some();
                if ui.add_enabled(!playing && t.plays < 3, egui::Button::new(RichText::new("▶ Play").size(18.0)).min_size(egui::vec2(120.0, 40.0))).clicked() {
                    match Player::play(&app.settings.output_id, audio, rate) {
                        Ok(pl) => {
                            t.player = Some(pl);
                            t.plays += 1;
                        }
                        Err(e) => t.message = format!("{e:#}"),
                    }
                }
                ui.label(format!("plays left: {}", 3 - t.plays));
                if ui.button("Abort test").clicked() {
                    abort = true;
                }
            });
            if abort {
                t.prepared = None;
                t.player = None;
            }
            if t.prepared.is_none() {
                return;
            }
            let p = t.prepared.as_ref().unwrap();
            let stim = &p.trials[t.current];
            let mut marks = Vec::new();
            if let Some((tg, rs)) = t.feedback {
                marks.push((rs, Color32::from_rgb(0xD9, 0x8E, 0x04)));
                marks.push((tg, Color32::from_rgb(90, 200, 120)));
            }
            let enabled = t.plays > 0 && t.feedback.is_none();
            if let Some(az) = crate::widgets::direction_picker(ui, 360.0, enabled, &marks) {
                let az = (az + 540.0).rem_euclid(360.0) - 180.0;
                t.results.push(TrialResult { cond: stim.cond, target: stim.az, response: az });
                if t.training {
                    t.feedback = Some((stim.az, az));
                } else {
                    t.current += 1;
                    t.plays = 0;
                }
            }
            if t.feedback.is_some() {
                ui.label("green = correct direction, yellow = your answer");
                if ui.button("Next").clicked() {
                    t.feedback = None;
                    t.current += 1;
                    t.plays = 0;
                }
            }
            if !t.message.is_empty() {
                ui.colored_label(Color32::from_rgb(0xC4, 0x2B, 0x1C), &t.message);
            }
        } else {
            results(ui, t);
        }
    }
}

fn results(ui: &mut egui::Ui, t: &mut TestLab) {
    let p = t.prepared.as_ref().unwrap();
    ui.add_space(8.0);
    ui.add_space(8.0);
    ui.label(crate::kit::strong("Results"));
    egui::Grid::new("res").striped(true).num_columns(5).spacing([16.0, 4.0]).show(ui, |ui| {
        for h in ["System", "Trials", "Mean azimuth error", "Front/back confusions", "Mean lateral error"] {
            ui.label(RichText::new(h).strong());
        }
        ui.end_row();
        for (ci, label) in p.labels.iter().enumerate() {
            let rs: Vec<&TrialResult> = t.results.iter().filter(|r| r.cond == ci).collect();
            let n = rs.len().max(1) as f32;
            let err = rs.iter().map(|r| ang_err(r.target, r.response)).sum::<f32>() / n;
            let lat = rs.iter().map(|r| (lateral(r.target) - lateral(r.response)).abs()).sum::<f32>() / n;
            let eligible: Vec<_> = rs.iter().filter(|r| (r.target.abs() - 90.0).abs() >= 15.0).collect();
            let fb = eligible.iter().filter(|r| front_back_confused(r.target, r.response)).count();
            ui.label(label);
            ui.label(rs.len().to_string());
            ui.label(format!("{err:.1}°"));
            ui.label(format!("{:.0}% ({fb}/{})", 100.0 * fb as f32 / eligible.len().max(1) as f32, eligible.len()));
            ui.label(format!("{lat:.1}°"));
            ui.end_row();
        }
    });
    ui.label(RichText::new("With 12 trials per system, differences under ~10° or ~15% confusions are within chance. Repeat the test (and on different days) before drawing conclusions.").small());
    let colors = [Color32::from_rgb(230, 60, 60), Color32::from_rgb(90, 170, 230), Color32::from_rgb(0xD9, 0x8E, 0x04)];
    Plot::new("res_plot").height(280.0).width(420.0).data_aspect(1.0).legend(egui_plot::Legend::default()).show(ui, |pui| {
        pui.line(egui_plot::Line::new("ideal", PlotPoints::new(vec![[-180.0, -180.0], [180.0, 180.0]])).color(Color32::DARK_GRAY));
        for (ci, label) in p.labels.iter().enumerate() {
            let pts: Vec<[f64; 2]> = t.results.iter().filter(|r| r.cond == ci).map(|r| [r.target as f64, r.response as f64]).collect();
            pui.points(Points::new(label.clone(), PlotPoints::new(pts)).radius(4.0).color(colors[ci % 3]).filled(true));
        }
    });
    ui.label(RichText::new("x = true direction, y = your answer (degrees, + = right). Points near the diagonal are correct; points near ±180° off the diagonal are front/back confusions.").small());
    ui.horizontal(|ui| {
        if ui.button("Save results as CSV").clicked() {
            let dir = cosmos_engine::profile::config_dir().join("testlab");
            let _ = std::fs::create_dir_all(&dir);
            let ts = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
            let path = dir.join(format!("localisation_{ts}.csv"));
            t.message = match std::fs::write(&path, t.csv()) {
                Ok(()) => format!("saved {}", path.display()),
                Err(e) => format!("save failed: {e}"),
            };
        }
        if ui.button("New test").clicked() {
            t.prepared = None;
            t.results.clear();
        }
    });
    if !t.message.is_empty() {
        ui.label(&t.message);
    }
}
