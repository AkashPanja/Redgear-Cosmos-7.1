//! Application state, settings persistence and pipeline control.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui;
use serde::{Deserialize, Serialize};

use cosmos_audio::routing::{self, CableStatus, SourceSide};
use cosmos_audio::{DeviceInfo, Pipeline, PipelineConfig, Source};
use cosmos_engine::gaming::GamingPreset;
use cosmos_engine::profile::config_dir;
use cosmos_engine::Profile;

use crate::kit;
use crate::system;
use crate::testlab::TestLab;
use crate::theme::{icon, p};
use crate::tray::{Tray, TrayAction};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Home,
    Spatial,
    Gaming,
    Eq,
    Settings,
    TestLab,
}

const NAV: [(Tab, &str, &str); 6] = [
    (Tab::Home, icon::HOME, "Home"),
    (Tab::Spatial, icon::SPEAKERS, "Spatial sound"),
    (Tab::Gaming, icon::GAME, "Gaming"),
    (Tab::Eq, icon::EQUALIZER, "Equalizer"),
    (Tab::TestLab, icon::TEST, "Test lab"),
    (Tab::Settings, icon::SETTINGS, "Settings"),
];

/// Current settings layout; older files are migrated in [`AppSettings::migrate`].
const SETTINGS_VERSION: u32 = 7;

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
    /// Turn spatial sound on as soon as Cosmos opens (and keep retrying until devices appear).
    pub autostart: bool,
    /// Start Cosmos (hidden, in the tray) when you sign in to Windows.
    pub start_with_windows: bool,
    /// The window's close button hides Cosmos to the tray; processing keeps running.
    pub close_to_tray: bool,
    /// Name shown for the headset on Home.
    pub headset_label: String,
    /// Apply the Windows volume/mute of the virtual cable to the headset output.
    pub follow_windows_volume: bool,
    /// Missing in files from older versions: reads as 0 so `migrate` upgrades them.
    #[serde(default)]
    pub settings_version: u32,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self { source_kind: SourceKind::Capture, source_id: String::new(), output_id: String::new(), source_name: String::new(), output_name: String::new(), backup_dir: String::new(), sample_rate: 48_000, buffer_frames: None, block: 128, fifo_ms: 20.0, autostart: true, start_with_windows: true, close_to_tray: true, headset_label: "RedGear Cosmo 7.1".into(), follow_windows_volume: true, settings_version: SETTINGS_VERSION }
    }
}

impl AppSettings {
    /// Settings saved by older versions: Cosmos now runs by itself by default.
    fn migrate(mut self) -> Self {
        if self.settings_version < 2 {
            self.autostart = true;
            self.start_with_windows = true;
            self.close_to_tray = true;
        }
        if self.settings_version < 3 {
            self.follow_windows_volume = true;
        }
        if self.settings_version < 4 {
            // v3 builds mis-read old files as already migrated and kept the old "autostart: off"
            self.autostart = true;
        }
        if self.settings_version < 7 && self.fifo_ms <= 10.0 {
            // a 10 ms cushion equals one capture packet: a single late packet clicked
            self.fifo_ms = 20.0;
        }
        if self.headset_label.trim().is_empty() {
            self.headset_label = "RedGear Cosmo 7.1".into();
        }
        self.settings_version = SETTINGS_VERSION;
        self
    }
}

/// The settings, and the settings version they were saved with (for one-time profile updates).
fn load_settings() -> (AppSettings, u32) {
    match std::fs::read_to_string(settings_path()).ok().and_then(|s| serde_json::from_str::<AppSettings>(&s).ok()) {
        Some(s) => {
            let v = s.settings_version;
            (s.migrate(), v)
        }
        None => (AppSettings::default(), SETTINGS_VERSION),
    }
}

/// One-time updates of the saved profile when a preset's defaults improve.
fn migrate_profile(profile: &mut Profile, saved_version: u32) -> bool {
    let mut changed = false;
    if saved_version < 5 && profile.gaming.preset == GamingPreset::CompetitiveFps && (profile.spatial.width - 1.1).abs() < 1e-3 {
        profile.spatial.width = 1.0; // Competitive FPS: 1.1 pulled sounds towards the sides
        changed = true;
    }
    if saved_version < 6 && (profile.gaming.link - 0.8).abs() < 1e-3 {
        // Fully linked gains keep the game's panning exactly (docs/FOOTSTEPS.md §8)
        profile.gaming.link = 1.0;
        if !profile.gaming.use_advanced {
            profile.gaming.advanced = profile.gaming.derived();
            profile.gaming.advanced_ambience = profile.gaming.derived_ambience();
        }
        changed = true;
    }
    changed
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
    tray: Option<Tray>,
    /// The cat logo, shown at the top of the navigation pane.
    logo: Option<egui::TextureHandle>,
    /// Set by another launch of Cosmos (single instance) or the tray: show the window.
    show_request: Arc<AtomicBool>,
    pub visible: bool,
    quitting: bool,
    /// The user turned spatial sound off by hand: do not switch it back on by itself.
    user_stopped: bool,
    last_auto_try: Option<Instant>,
    /// Registry state of the log-on entry, as last read or written.
    pub start_with_windows_actual: bool,
    pub started: Instant,
    volume: crate::winvol::VolumeReader,
    last_volume_poll: Instant,
    /// Windows volume currently applied (None when not following).
    pub windows_volume: Option<crate::winvol::EndpointVolume>,
    /// When each input channel last carried sound (to tell stereo content from real 7.1).
    pub chan_seen: [Option<Instant>; 8],
    /// Since when only the front pair has carried sound.
    pub stereo_since: Option<Instant>,
}

impl CosmosApp {
    pub fn new(cc: &eframe::CreationContext<'_>, background: bool, instance: Option<Arc<system::Instance>>) -> Self {
        crate::theme::apply(&cc.egui_ctx, None); // the logo red, not the Windows accent
        // light system surfaces (taskbar thumbnail, snap preview) to match the app
        cc.egui_ctx.send_viewport_cmd(egui::ViewportCommand::SetTheme(egui::SystemTheme::Light));

        let (settings, saved_version) = load_settings();
        let mut profile = Profile::load(&current_profile_path()).unwrap_or_else(|_| Profile::preset(GamingPreset::CompetitiveFps));
        if migrate_profile(&mut profile, saved_version) {
            let _ = profile.save(&current_profile_path());
        }
        let sofa_field = match &profile.spatial.hrtf {
            cosmos_engine::spatial::layout::HrtfChoice::SofaFile(p) => p.clone(),
            _ => String::new(),
        };
        let show_request = Arc::new(AtomicBool::new(false));
        if let Some(inst) = instance {
            let ctx = cc.egui_ctx.clone();
            inst.watch(show_request.clone(), move || ctx.request_repaint());
        }
        let ctx = cc.egui_ctx.clone();
        let tray = Tray::new(move || ctx.request_repaint());
        #[cfg(windows)]
        if let Ok(h) = raw_window_handle::HasWindowHandle::window_handle(cc) {
            if let raw_window_handle::RawWindowHandle::Win32(w) = h.as_raw() {
                system::set_window_icons(w.hwnd.get());
            }
        }
        let logo = eframe::icon_data::from_png_bytes(crate::tray::LOGO_PNG).ok().map(|d| {
            let img = egui::ColorImage::from_rgba_unmultiplied([d.width as usize, d.height as usize], &d.rgba);
            cc.egui_ctx.load_texture("cosmos-logo", img, egui::TextureOptions::LINEAR)
        });
        let mut app = Self {
            tab: Tab::Home,
            settings,
            profile_name: profile.name.clone(),
            saved_profile: profile.clone(),
            profile,
            devices: Vec::new(),
            cable: CableStatus::NotFound,
            pipeline: None,
            status: "Off".into(),
            error: None,
            dragging_speaker: None,
            eq_drag: None,
            eq_selected: None,
            path_field: String::new(),
            sofa_field,
            testlab: TestLab::default(),
            dirty_since: None,
            tray,
            logo,
            show_request,
            visible: !background,
            quitting: false,
            user_stopped: false,
            last_auto_try: None,
            start_with_windows_actual: system::start_with_windows_enabled(),
            started: Instant::now(),
            volume: crate::winvol::VolumeReader::new(),
            last_volume_poll: Instant::now(),
            windows_volume: None,
            chan_seen: [None; 8],
            stereo_since: None,
        };
        app.sync_start_with_windows();
        app.refresh_devices();
        if app.settings.autostart {
            app.last_auto_try = Some(Instant::now());
            app.start_quiet();
        }
        app.save_settings();
        app
    }

    /// Make the Windows log-on entry match the setting (also re-points it after the app moved).
    pub fn sync_start_with_windows(&mut self) {
        let want = self.settings.start_with_windows;
        if want != self.start_with_windows_actual || want {
            match system::set_start_with_windows(want) {
                Ok(()) => self.start_with_windows_actual = want,
                Err(e) => self.error = Some(format!("Start with Windows: {e}")),
            }
        }
    }

    pub fn is_running(&self) -> bool {
        self.pipeline.is_some()
    }

    /// Spatial sound on/off as the user sees it.
    pub fn set_sound(&mut self, on: bool) {
        if on {
            self.user_stopped = false;
            self.start();
        } else {
            self.user_stopped = true;
            self.stop();
        }
    }

    /// Start without reporting "choose devices" errors (used at log-on and for retries,
    /// when the headset or cable may simply not be ready yet).
    fn start_quiet(&mut self) {
        let had_error = self.error.clone();
        self.start();
        if self.pipeline.is_none() {
            self.error = had_error;
            self.status = "Waiting for the headset and virtual cable…".into();
        }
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
                self.settings = load_settings().0;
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
                self.status = format!("On · {} ch → binaural · {} kHz · {:.0} ms", p.input_channels, p.sample_rate / 1000, p.latency_ms);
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
            self.status = "Off".into();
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

    /// Runs every frame and also while the window is hidden (eframe `logic`).
    fn background(&mut self, ctx: &egui::Context) {
        // another launch of Cosmos asked us to show the window
        if self.show_request.swap(false, Ordering::SeqCst) {
            self.show(ctx);
        }
        let actions = self.tray.as_ref().map(|t| t.poll()).unwrap_or_default();
        for a in actions {
            match a {
                TrayAction::Show => self.show(ctx),
                TrayAction::ToggleSound => {
                    let on = !self.is_running();
                    self.set_sound(on);
                }
                TrayAction::ToggleBypass => self.profile.bypass = !self.profile.bypass,
                TrayAction::Quit => {
                    self.quitting = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
        }
        // close button: keep running in the tray
        if ctx.input(|i| i.viewport().close_requested()) && !self.quitting && self.settings.close_to_tray && self.tray.is_some() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            self.visible = false;
        }
        // keep spatial sound on: retry every 5 s while devices are missing (e.g. right after
        // log-on, or after the headset was unplugged)
        if self.settings.autostart && !self.user_stopped && self.pipeline.is_none() {
            let due = self.last_auto_try.is_none_or(|t| t.elapsed() > Duration::from_secs(5));
            if due {
                self.last_auto_try = Some(Instant::now());
                self.refresh_devices();
                self.start_quiet();
            }
            ctx.request_repaint_after(Duration::from_secs(1));
        }
        self.follow_volume();
        self.tick(ctx);
        let (running, bypass, status) = (self.is_running(), self.profile.bypass, self.status.clone());
        if let Some(t) = &mut self.tray {
            t.sync(running, bypass, &status);
        }
        if !self.visible {
            // eframe runs `logic` while hidden only when asked to
            ctx.request_repaint_after(Duration::from_millis(if running { 200 } else { 1000 }));
        }
    }

    /// Apply the Windows volume and mute of the cable to the headset output (polled every
    /// 100 ms; Windows does not apply a virtual cable's volume to what passes through it).
    fn follow_volume(&mut self) {
        let Some(p) = &self.pipeline else {
            self.windows_volume = None;
            return;
        };
        if self.last_volume_poll.elapsed() < Duration::from_millis(100) {
            return;
        }
        self.last_volume_poll = Instant::now();
        let target = if self.settings.follow_windows_volume {
            let src = self.device_name(&self.settings.source_id);
            let out = self.device_name(&self.settings.output_id);
            crate::winvol::follow_target(&src, self.settings.source_kind == SourceKind::Capture, &out)
        } else {
            None
        };
        self.windows_volume = target.and_then(|t| self.volume.read(&t));
        let db = self.windows_volume.map(|v| v.as_gain_db()).unwrap_or(0.0);
        p.controller.telemetry.external_gain_db.store(db);
    }

    fn show(&mut self, ctx: &egui::Context) {
        self.visible = true;
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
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
                self.status = "Off".into();
                // retry soon (auto-start) rather than immediately
                self.last_auto_try = Some(Instant::now());
            }
            if self.visible {
                ctx.request_repaint_after(Duration::from_millis(40));
            }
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

const TITLE_H: f32 = 40.0;
/// Left/right margin of the header and the page content.
const SIDE: f32 = 48.0;

impl CosmosApp {
    /// Custom title bar: small logo and name (drag to move, double-click to maximise) and the
    /// window controls.
    fn title_bar(&mut self, ui: &mut egui::Ui, maximized: bool) {
        let c = p();
        let rect = ui.max_rect();
        let bar = ui.interact(rect, ui.scope_id().with("titlebar"), egui::Sense::click_and_drag());
        if bar.double_clicked() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
        } else if bar.drag_started_by(egui::PointerButton::Primary) {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
        ui.horizontal_centered(|ui| {
            ui.add_space(16.0);
            let (r, _) = ui.allocate_exact_size(egui::vec2(18.0, 18.0), egui::Sense::hover());
            if let Some(t) = &self.logo {
                egui::Image::new(t).paint_at(ui, r);
            }
            ui.add_space(4.0);
            ui.label(egui::RichText::new("Cosmos 7.1").size(12.5).color(c.text2));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                let ctx = ui.ctx().clone();
                if kit::window_button(ui, kit::WindowButton::Close, TITLE_H) {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                let mk = if maximized { kit::WindowButton::Restore } else { kit::WindowButton::Maximize };
                if kit::window_button(ui, mk, TITLE_H) {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
                }
                if kit::window_button(ui, kit::WindowButton::Minimize, TITLE_H) {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                }
            });
        });
    }

    /// Short state text and colour for the header.
    pub fn state_text(&self) -> (&'static str, egui::Color32) {
        let c = p();
        if self.is_running() {
            if self.profile.bypass {
                ("Bypassed", c.caution)
            } else if self.is_building() {
                ("Preparing", c.caution)
            } else {
                ("Active", c.success)
            }
        } else if self.settings.autostart && !self.user_stopped {
            ("Waiting for devices", c.caution)
        } else {
            ("Off", c.text3)
        }
    }

    /// Header: the device name, its live state at the right, and the page tabs as pills.
    fn header(&mut self, ui: &mut egui::Ui) {
        let c = p();
        ui.add_space(14.0);
        ui.horizontal(|ui| {
            ui.add_space(SIDE);
            ui.label(egui::RichText::new(&self.settings.headset_label).family(crate::theme::bold()).size(34.0).color(c.text));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(SIDE);
                if let Some(v) = self.windows_volume {
                    let txt = if v.muted { "Muted".to_string() } else { format!("{:.0} dB", v.db.max(-99.0)) };
                    ui.label(egui::RichText::new(txt).size(15.0).color(c.text2));
                    kit::icon_label(ui, crate::theme::icon::VOLUME, 15.0, c.text2);
                    ui.add_space(18.0);
                }
                let (txt, col) = self.state_text();
                ui.label(egui::RichText::new(txt).family(crate::theme::semibold()).size(17.0).color(col));
                let (r, _) = ui.allocate_exact_size(egui::vec2(12.0, 12.0), egui::Sense::hover());
                ui.painter().circle_filled(r.center(), 5.5, col);
            });
        });
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            ui.add_space(SIDE - 2.0);
            ui.spacing_mut().item_spacing.x = 8.0;
            for (t, _g, label) in NAV {
                if kit::pill_tab(ui, label, self.tab == t) {
                    self.tab = t;
                }
            }
        });
    }

    /// Resizing from the window edges (the window has no system frame).
    fn edge_resize(ctx: &egui::Context) {
        use egui::ResizeDirection as D;
        let rect = ctx.content_rect();
        let Some(pos) = ctx.input(|i| i.pointer.hover_pos()) else { return };
        const M: f32 = 6.0;
        let (l, r, t, b) = (pos.x - rect.left() < M, rect.right() - pos.x < M, pos.y - rect.top() < M, rect.bottom() - pos.y < M);
        let dir = match (l, r, t, b) {
            (true, _, true, _) => D::NorthWest,
            (_, true, true, _) => D::NorthEast,
            (true, _, _, true) => D::SouthWest,
            (_, true, _, true) => D::SouthEast,
            (true, ..) => D::West,
            (_, true, ..) => D::East,
            (_, _, true, _) => D::North,
            (_, _, _, true) => D::South,
            _ => return,
        };
        let icon = match dir {
            D::West | D::East => egui::CursorIcon::ResizeHorizontal,
            D::North | D::South => egui::CursorIcon::ResizeVertical,
            D::NorthWest | D::SouthEast => egui::CursorIcon::ResizeNwSe,
            _ => egui::CursorIcon::ResizeNeSw,
        };
        ctx.set_cursor_icon(icon);
        if ctx.input(|i| i.pointer.primary_pressed()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(dir));
        }
    }
}

impl eframe::App for CosmosApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.background(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let c = p();
        let ctx = ui.ctx().clone();
        let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        egui::Panel::top("titlebar")
            .exact_size(TITLE_H)
            .resizable(false)
            .show_separator_line(false)
            .frame(egui::Frame::new().fill(c.bg))
            .show(ui, |ui| self.title_bar(ui, maximized));
        egui::Panel::top("header")
            .resizable(false)
            .show_separator_line(false)
            .frame(egui::Frame::new().fill(c.bg).inner_margin(egui::Margin { left: 0, right: 0, top: 0, bottom: 8 }))
            .show(ui, |ui| self.header(ui));
        egui::CentralPanel::no_frame().frame(egui::Frame::new().fill(c.bg)).show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink([false; 2]).show(ui, |ui| {
                let w = ui.available_width();
                // the Home page spreads across the window; other pages keep a readable width
                let max_w = if self.tab == Tab::Home { 1500.0f32 } else { 1040.0 };
                let side = ((w - max_w) / 2.0).max(0.0) + SIDE;
                ui.add_space(16.0);
                ui.horizontal_top(|ui| {
                    ui.add_space(side);
                    ui.vertical(|ui| {
                    ui.set_width((w - 2.0 * side).max(520.0));
                    if let Some(e) = self.error.clone() {
                        let mut dismiss = false;
                        kit::info_bar(ui, kit::Severity::Critical, "Something went wrong", &e, |ui| {
                            if ui.button("Dismiss").clicked() {
                                dismiss = true;
                            }
                        });
                        if dismiss {
                            self.error = None;
                        }
                    }
                    match self.tab {
                        Tab::Home => crate::home::ui(self, ui),
                        Tab::Spatial => crate::tabs::spatial(self, ui),
                        Tab::Gaming => crate::tabs::gaming(self, ui),
                        Tab::Eq => crate::tabs::eq(self, ui),
                        Tab::Settings => crate::tabs::settings(self, ui),
                        Tab::TestLab => crate::testlab::ui(self, ui),
                    }
                    ui.add_space(28.0);
                    });
                });
            });
        });
        if !maximized {
            // thin outline around the frameless window, and resizing from its edges
            let r = ctx.content_rect();
            ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("window-edge"))).rect_stroke(r, 0.0, egui::Stroke::new(1.0, egui::Color32::from_rgb(0xC8, 0xC8, 0xC8)), egui::StrokeKind::Inside);
            Self::edge_resize(&ctx);
        }
    }

    fn on_exit(&mut self) {
        self.save_current_profile();
        self.save_settings();
        self.pipeline = None;
    }
}

#[cfg(test)]
mod settings_tests {
    use super::*;

    #[test]
    fn old_settings_are_migrated_to_run_by_themselves() {
        // a file from before settings_version existed, with the old opt-in autostart left off
        let old = r#"{"source_kind":"Loopback","source_id":"","output_id":"","source_name":"","output_name":"","backup_dir":"","sample_rate":48000,"buffer_frames":null,"block":128,"fifo_ms":10.0,"autostart":false}"#;
        let s = serde_json::from_str::<AppSettings>(old).unwrap();
        assert_eq!(s.settings_version, 0);
        let s = s.migrate();
        assert!(s.autostart && s.start_with_windows && s.close_to_tray && s.follow_windows_volume);
        assert_eq!(s.settings_version, SETTINGS_VERSION);
        // a v3 file written by the build that skipped the migration
        let mut v3 = AppSettings { autostart: false, settings_version: 3, ..AppSettings::default() };
        v3 = v3.migrate();
        assert!(v3.autostart);
        // Competitive FPS profiles saved with the old 1.1 width move to 1.0, once
        let mut prof = Profile::preset(GamingPreset::CompetitiveFps);
        prof.spatial.width = 1.1;
        assert!(migrate_profile(&mut prof, 4));
        assert_eq!(prof.spatial.width, 1.0);
        prof.spatial.width = 1.1; // a later deliberate choice is kept
        assert!(!migrate_profile(&mut prof, 5));
        // from now on an explicit choice sticks
        let cur = AppSettings { autostart: false, ..AppSettings::default() }.migrate();
        assert!(!cur.autostart);
    }
}
