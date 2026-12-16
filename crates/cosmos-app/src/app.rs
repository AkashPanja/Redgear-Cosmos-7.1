//! Application state, settings persistence and pipeline control.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use eframe::egui;
use serde::{Deserialize, Serialize};

use cosmos_audio::routing::{self, CableStatus, SourceSide};
use cosmos_audio::{DeviceInfo, Pipeline, PipelineConfig, Source};
use cosmos_engine::gaming::GamingPreset;
use cosmos_engine::profile::config_dir;
use cosmos_engine::Profile;

use crate::testlab::TestLab;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Dashboard,
    Spatial,
    Gaming,
    Eq,
    Advanced,
    TestLab,
}

fn kind_of(side: SourceSide) -> SourceKind {
    match side {
        SourceSide::Capture => SourceKind::Capture,
        SourceSide::Loopback => SourceKind::Loopback,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SourceKind {
    /// Capture side of a virtual 7.1 cable (recommended).
    Capture,
    /// Loopback of a render device.
    Loopback,
}

/// Application settings (not part of a sound profile).
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub source_kind: SourceKind,
    pub source_id: String,
    pub output_id: String,
    /// Device names, remembered so that devices can be found again after a Windows reinstall
    /// (endpoint ids change, names do not).
    pub source_name: String,
    pub output_name: String,
    /// Folder of the reinstall kit's backup (Advanced → Backup).
    pub backup_dir: String,
    pub sample_rate: u32,
    pub buffer_frames: Option<u32>,
    pub block: usize,
    pub fifo_ms: f32,
    pub autostart: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self { source_kind: SourceKind::Capture, source_id: String::new(), output_id: String::new(), source_name: String::new(), output_name: String::new(), backup_dir: String::new(), sample_rate: 48_000, buffer_frames: None, block: 128, fifo_ms: 10.0, autostart: false }
    }
}

fn settings_path() -> PathBuf {
    config_dir().join("settings.json")
}
fn current_profile_path() -> PathBuf {
    config_dir().join("current_profile.json")
}

pub struct CosmosApp {
    pub tab: Tab,
    pub settings: AppSettings,
    pub profile: Profile,
    pub devices: Vec<DeviceInfo>,
    pub cable: CableStatus,
    pub pipeline: Option<Pipeline>,
    pub status: String,
    pub error: Option<String>,
    pub dragging_speaker: Option<usize>,
    pub eq_drag: Option<usize>,
    pub eq_selected: Option<usize>,
    pub profile_name: String,
    pub path_field: String,
    pub sofa_field: String,
    pub testlab: TestLab,
    dirty_since: Option<Instant>,
    saved_profile: Profile,
}

impl CosmosApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let mut style = (*cc.egui_ctx.global_style()).clone();
        style.visuals = egui::Visuals::dark();
        style.visuals.selection.bg_fill = crate::widgets::ACCENT.gamma_multiply(0.7);
        style.spacing.item_spacing = egui::vec2(8.0, 6.0);
        cc.egui_ctx.set_global_style(style);

        let settings: AppSettings = std::fs::read_to_string(settings_path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        let profile = Profile::load(&current_profile_path()).unwrap_or_else(|_| Profile::preset(GamingPreset::CompetitiveFps));
        let sofa_field = match &profile.spatial.hrtf {
            cosmos_engine::spatial::layout::HrtfChoice::SofaFile(p) => p.clone(),
            _ => String::new(),
        };
        let mut app = Self {
            tab: Tab::Dashboard,
            settings,
            profile_name: profile.name.clone(),
            saved_profile: profile.clone(),
            profile,
            devices: Vec::new(),
            cable: CableStatus::NotFound,
            pipeline: None,
            status: "Stopped".into(),
            error: None,
            dragging_speaker: None,
            eq_drag: None,
            eq_selected: None,
            path_field: String::new(),
            sofa_field,
            testlab: TestLab::default(),
            dirty_since: None,
        };
        app.refresh_devices();
        if app.settings.autostart {
            app.start();
        }
        app
    }

    /// Re-enumerate devices. Saved devices are re-attached by id, or by name when the id
    /// changed (Windows reinstall, other USB port); anything not found is auto-detected.
    pub fn refresh_devices(&mut self) {
        self.devices = cosmos_audio::enumerate();
        let sug = routing::suggest(&self.devices);
        self.cable = sug.cable.clone();
        let st = &mut self.settings;
        let want_input = st.source_kind == SourceKind::Capture;
        match routing::resolve(&self.devices, &st.source_id, &st.source_name, want_input) {
            Some(id) => st.source_id = id,
            None => {
                if let Some((side, id)) = sug.source {
                    st.source_kind = kind_of(side);
                    st.source_id = id;
                }
            }
        }
        match routing::resolve(&self.devices, &st.output_id, &st.output_name, false) {
            Some(id) => st.output_id = id,
            // a remembered headset that is merely unplugged stays selected ("not connected")
            None if st.output_name.is_empty() || st.output_id.is_empty() => {
                if let Some(id) = sug.output {
                    st.output_id = id;
                }
            }
            None => {}
        }
        self.remember_names();
    }

    /// Ignore the saved routing and pick the cable and headset automatically.
    pub fn auto_detect(&mut self) {
        self.settings.source_id.clear();
        self.settings.source_name.clear();
        self.settings.output_id.clear();
        self.settings.output_name.clear();
        self.refresh_devices();
        self.status = self.cable.explain();
    }

    fn remember_names(&mut self) {
        for (id, name) in [(&self.settings.source_id, &mut self.settings.source_name), (&self.settings.output_id, &mut self.settings.output_name)] {
            if let Some(d) = self.devices.iter().find(|d| &d.id == id) {
                *name = d.name.clone();
            }
        }
    }

    /// Copy settings and profiles to a folder (the reinstall kit).
    pub fn backup_to(&mut self, dir: &str) {
        self.remember_names();
        self.save_settings();
        let _ = self.profile.save(&current_profile_path());
        match cosmos_engine::profile::copy_config(&config_dir(), std::path::Path::new(dir)) {
            Ok(n) => self.status = format!("Backed up {n} file(s) to {dir}"),
            Err(e) => self.error = Some(format!("backup: {e}")),
        }
    }

    /// Restore settings and profiles from a folder, then reload them.
    pub fn restore_from(&mut self, dir: &str) {
        self.stop();
        match cosmos_engine::profile::copy_config(std::path::Path::new(dir), &config_dir()) {
            Ok(n) => {
                let keep_dir = self.settings.backup_dir.clone();
                self.settings = std::fs::read_to_string(settings_path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
                self.settings.backup_dir = keep_dir;
                if let Ok(p) = Profile::load(&current_profile_path()) {
                    self.profile_name = p.name.clone();
                    self.saved_profile = p.clone();
                    self.profile = p;
                }
                self.refresh_devices();
                self.save_settings();
                self.status = format!("Restored {n} file(s) from {dir}");
            }
            Err(e) => self.error = Some(format!("restore: {e}")),
        }
    }

    pub fn device_name(&self, id: &str) -> String {
        self.devices.iter().find(|d| d.id == id).map(|d| d.name.clone()).unwrap_or_else(|| if id.is_empty() { "(none)".into() } else { "(not connected)".into() })
    }

    pub fn start(&mut self) {
        self.stop();
        self.testlab.stop_playback();
        let source = match self.settings.source_kind {
            SourceKind::Capture => Source::Capture(self.settings.source_id.clone()),
            SourceKind::Loopback => Source::Loopback(self.settings.source_id.clone()),
        };
        if self.settings.source_id.is_empty() || self.settings.output_id.is_empty() {
            self.error = Some("Choose a 7.1 source and a headset output first.".into());
            return;
        }
        if self.settings.source_id == self.settings.output_id && self.settings.source_kind == SourceKind::Loopback {
            self.error = Some("Loopback source and output are the same device: this would feed the output back into itself.".into());
            return;
        }
        self.remember_names();
        let cfg = PipelineConfig { source, output: self.settings.output_id.clone(), sample_rate: self.settings.sample_rate, buffer_frames: self.settings.buffer_frames, block: self.settings.block, fifo_ms: self.settings.fifo_ms };
        match Pipeline::start(&cfg, self.profile.clone()) {
            Ok(p) => {
                self.status = format!("Running: {} ch in → {} ch out @ {} Hz, ≈{:.1} ms added latency", p.input_channels, p.output_channels, p.sample_rate, p.latency_ms);
                self.error = None;
                self.pipeline = Some(p);
            }
            Err(e) => {
                self.error = Some(format!("{e:#}"));
                self.status = "Stopped".into();
            }
        }
        self.save_settings();
    }

    pub fn stop(&mut self) {
        if self.pipeline.take().is_some() {
            self.status = "Stopped".into();
        }
    }

    pub fn save_settings(&self) {
        let _ = std::fs::create_dir_all(config_dir());
        if let Ok(s) = serde_json::to_string_pretty(&self.settings) {
            let tmp = settings_path().with_extension("json.tmp");
            if std::fs::write(&tmp, s).is_ok() {
                let _ = std::fs::rename(tmp, settings_path());
            }
        }
    }

    /// Apply a built-in preset: gaming settings, spatial cue settings and EQ of the preset;
    /// keeps the HRTF choice, speaker layout and input routing of the current profile.
    pub fn apply_preset(&mut self, p: GamingPreset) {
        let mut n = Profile::preset(p);
        n.spatial.hrtf = self.profile.spatial.hrtf.clone();
        n.spatial.speaker_az = self.profile.spatial.speaker_az;
        n.spatial.speaker_el = self.profile.spatial.speaker_el;
        n.spatial.speaker_gain_db = self.profile.spatial.speaker_gain_db;
        n.spatial.input_layout = self.profile.spatial.input_layout;
        n.spatial.stereo_mode = self.profile.spatial.stereo_mode;
        n.spatial.ir_len = self.profile.spatial.ir_len;
        n.output = self.profile.output.clone();
        self.profile = n;
        self.profile_name = self.profile.name.clone();
    }

    fn tick(&mut self, ctx: &egui::Context) {
        if let Some(p) = &mut self.pipeline {
            p.controller.apply(&self.profile);
            p.controller.poll();
            if let Some(e) = &p.controller.last_error {
                self.error = Some(format!("Filter build: {e}"));
            }
            if p.status.error.load(std::sync::atomic::Ordering::Relaxed) {
                let msg = p.status.message.lock().map(|m| m.clone()).unwrap_or_default();
                self.error = Some(format!("Audio stream stopped: {msg}. The device may have been unplugged or changed format."));
                self.pipeline = None;
                self.status = "Stopped".into();
            }
            ctx.request_repaint_after(Duration::from_millis(40));
        }
        self.testlab.poll(ctx);
        // debounce-save the current profile
        if self.profile != self.saved_profile {
            let since = *self.dirty_since.get_or_insert_with(Instant::now);
            if since.elapsed() > Duration::from_millis(1500) {
                self.save_current_profile();
            } else {
                ctx.request_repaint_after(Duration::from_millis(300));
            }
        }
    }

    fn save_current_profile(&mut self) {
        let _ = std::fs::create_dir_all(config_dir());
        if self.profile.save(&current_profile_path()).is_ok() {
            self.saved_profile = self.profile.clone();
            self.dirty_since = None;
        }
    }

    pub fn telemetry(&self) -> Option<&cosmos_engine::Telemetry> {
        self.pipeline.as_ref().map(|p| &*p.controller.telemetry)
    }

    pub fn is_building(&self) -> bool {
        self.pipeline.as_ref().is_some_and(|p| p.controller.is_building())
    }
}

impl eframe::App for CosmosApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.tick(&ctx);
        egui::Panel::top("top").show(ui, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.heading(egui::RichText::new("COSMOS 7.1").strong().color(crate::widgets::ACCENT));
                ui.separator();
                for (t, label) in [(Tab::Dashboard, "Dashboard"), (Tab::Spatial, "Spatial Audio"), (Tab::Gaming, "Gaming Mode"), (Tab::Eq, "Equalizer"), (Tab::Advanced, "Advanced"), (Tab::TestLab, "Test Lab")] {
                    ui.selectable_value(&mut self.tab, t, label);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let running = self.pipeline.is_some();
                    if ui.add(egui::Button::new(if running { "■ Stop" } else { "▶ Start" }).min_size(egui::vec2(80.0, 24.0))).clicked() {
                        if running {
                            self.stop();
                        } else {
                            self.start();
                        }
                    }
                    let mut bypass = self.profile.bypass;
                    if ui.toggle_value(&mut bypass, "Bypass (A/B)").on_hover_text("Plain stereo downmix, no processing. Use it to compare.").changed() {
                        self.profile.bypass = bypass;
                    }
                    ui.label(egui::RichText::new(&self.profile.name).italics());
                });
            });
            ui.add_space(2.0);
        });
        egui::Panel::bottom("status").show(ui, |ui| {
            ui.horizontal(|ui| {
                let col = if self.pipeline.is_some() { egui::Color32::from_rgb(90, 200, 120) } else { ui.visuals().weak_text_color() };
                ui.colored_label(col, "●");
                ui.label(&self.status);
                if self.is_building() {
                    ui.spinner();
                    ui.label("building HRTF filters…");
                }
                if let Some(t) = self.telemetry() {
                    ui.separator();
                    ui.label(format!("DSP load {:.1}%", t.cpu_load.load() * 100.0));
                    let (u, o) = (t.underruns.load(std::sync::atomic::Ordering::Relaxed), t.overruns.load(std::sync::atomic::Ordering::Relaxed));
                    if u + o > 0 {
                        ui.colored_label(egui::Color32::from_rgb(230, 170, 60), format!("dropouts {u}/{o}"));
                    }
                }
            });
            if let Some(e) = self.error.clone() {
                ui.horizontal(|ui| {
                    ui.colored_label(egui::Color32::from_rgb(240, 90, 80), format!("⚠ {e}"));
                    if ui.small_button("dismiss").clicked() {
                        self.error = None;
                    }
                });
            }
        });
        egui::CentralPanel::default_margins().show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink([false; 2]).show(ui, |ui| match self.tab {
                Tab::Dashboard => crate::tabs::dashboard(self, ui),
                Tab::Spatial => crate::tabs::spatial(self, ui),
                Tab::Gaming => crate::tabs::gaming(self, ui),
                Tab::Eq => crate::tabs::eq(self, ui),
                Tab::Advanced => crate::tabs::advanced(self, ui),
                Tab::TestLab => crate::testlab::ui(self, ui),
            });
        });
    }

    fn on_exit(&mut self) {
        self.save_current_profile();
        self.save_settings();
        self.pipeline = None;
    }
}
