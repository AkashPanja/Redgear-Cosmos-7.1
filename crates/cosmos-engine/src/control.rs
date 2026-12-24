//! Non-real-time side: applies profiles, builds HRIR filter sets on a worker thread,
//! and frees objects retired by the audio thread.

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use cosmos_spatial::convolver::FilterSet;
use cosmos_spatial::hrir_prep::{build_speaker_irs, HrtfAnalysis, PrepConfig, SpeakerIrs};
use cosmos_spatial::layout::HrtfChoice;
use cosmos_spatial::{HrirDataset, SpatialParams};

use crate::profile::Profile;
use crate::rt::{Command, EngineRt, Garbage, MAX_IR_LEN};
use crate::telemetry::Telemetry;

pub type AnalysisCache = Arc<Mutex<HashMap<String, Arc<HrtfAnalysis>>>>;

/// An empty HRTF analysis cache (for offline tools).
pub fn new_cache() -> AnalysisCache {
    Arc::new(Mutex::new(HashMap::new()))
}

fn cache_key(c: &HrtfChoice) -> String {
    match c {
        HrtfChoice::BuiltinKemar => "builtin:kemar".into(),
        HrtfChoice::SofaFile(p) => format!("file:{p}"),
    }
}

/// Load (or fetch from cache) the analysis for an HRTF choice. Slow; worker threads only.
pub fn analysis_for(choice: &HrtfChoice, cache: &AnalysisCache) -> Result<Arc<HrtfAnalysis>, String> {
    let key = cache_key(choice);
    if let Some(a) = cache.lock().unwrap().get(&key) {
        return Ok(a.clone());
    }
    let ds = match choice {
        HrtfChoice::BuiltinKemar => HrirDataset::default_kemar(),
        HrtfChoice::SofaFile(p) => HrirDataset::from_file(Path::new(p)).map_err(|e| format!("{p}: {e}"))?,
    };
    let a = Arc::new(HrtfAnalysis::new(&ds));
    cache.lock().unwrap().insert(key, a.clone());
    Ok(a)
}

/// Build the speaker IRs for a parameter set (blocking).
pub fn build_irs(params: &SpatialParams, fs: f64, cache: &AnalysisCache) -> Result<SpeakerIrs, String> {
    let a = analysis_for(&params.hrtf, cache)?;
    let cfg = PrepConfig::from_params(params, fs);
    let irs = build_speaker_irs(&a, params, &cfg);
    if irs.len > MAX_IR_LEN {
        return Err(format!("IR too long ({} > {MAX_IR_LEN})", irs.len));
    }
    Ok(irs)
}

pub struct EngineController {
    cmd_tx: rtrb::Producer<Command>,
    garbage_rx: rtrb::Consumer<Garbage>,
    pub telemetry: Arc<Telemetry>,
    sample_rate: f32,
    block: usize,
    current: Profile,
    built: Option<SpatialParams>,
    job: Option<(SpatialParams, JoinHandle<Result<FilterSet, String>>)>,
    pending: Option<SpatialParams>,
    cache: AnalysisCache,
    pub last_error: Option<String>,
    pub filter_description: String,
}

impl EngineController {
    /// Create a controller/real-time pair. `block` is the HRIR partition size (latency).
    pub fn create(sample_rate: f32, block: usize, profile: Profile) -> (EngineController, EngineRt) {
        let (cmd_tx, cmd_rx) = rtrb::RingBuffer::new(64);
        let (garbage_tx, garbage_rx) = rtrb::RingBuffer::new(256);
        let telemetry = Arc::new(Telemetry::new());
        let rt = EngineRt::new(sample_rate, block, profile.clone(), cmd_rx, garbage_tx, telemetry.clone());
        let mut c = EngineController {
            cmd_tx,
            garbage_rx,
            telemetry,
            sample_rate,
            block,
            current: profile.clone(),
            built: None,
            job: None,
            pending: None,
            cache: Arc::new(Mutex::new(HashMap::new())),
            last_error: None,
            filter_description: String::new(),
        };
        c.request_filters(profile.spatial);
        (c, rt)
    }

    pub fn profile(&self) -> &Profile {
        &self.current
    }
    pub fn sample_rate(&self) -> f32 {
        self.sample_rate
    }
    pub fn block(&self) -> usize {
        self.block
    }
    pub fn is_building(&self) -> bool {
        self.job.is_some()
    }

    /// Send a new profile to the audio thread; schedules a filter rebuild if needed.
    pub fn apply(&mut self, p: &Profile) {
        if *p == self.current {
            return;
        }
        let need_filters = match (&self.job, &self.built) {
            (Some((building, _)), _) => p.spatial.filters_differ(building),
            (None, Some(b)) => p.spatial.filters_differ(b),
            (None, None) => true,
        };
        self.current = p.clone();
        if self.cmd_tx.push(Command::Profile(Box::new(p.clone()))).is_err() {
            self.last_error = Some("engine command queue full".into());
        }
        if need_filters {
            self.request_filters(p.spatial.clone());
        }
    }

    fn request_filters(&mut self, sp: SpatialParams) {
        if self.job.is_some() {
            self.pending = Some(sp);
            return;
        }
        let cache = self.cache.clone();
        let fs = self.sample_rate as f64;
        let block = self.block;
        let sp2 = sp.clone();
        self.telemetry.building_filters.store(true, Ordering::Relaxed);
        let h = std::thread::Builder::new()
            .name("cosmos-hrir-build".into())
            .spawn(move || build_irs(&sp2, fs, &cache).map(|irs| FilterSet::from_irs(&irs, block)))
            .expect("spawn worker");
        self.job = Some((sp, h));
    }

    /// Call regularly (e.g. each UI frame): frees retired objects, delivers finished filters.
    pub fn poll(&mut self) {
        while let Ok(g) = self.garbage_rx.pop() {
            drop(g);
        }
        let finished = self.job.as_ref().is_some_and(|(_, h)| h.is_finished());
        if finished {
            let (sp, h) = self.job.take().unwrap();
            match h.join() {
                Ok(Ok(f)) => {
                    self.filter_description = f.description.clone();
                    if self.cmd_tx.push(Command::Filters(Box::new(f))).is_err() {
                        self.last_error = Some("engine command queue full".into());
                    } else {
                        self.built = Some(sp);
                        self.last_error = None;
                    }
                }
                Ok(Err(e)) => self.last_error = Some(e),
                Err(_) => self.last_error = Some("filter build thread panicked".into()),
            }
            self.telemetry.building_filters.store(false, Ordering::Relaxed);
            if let Some(next) = self.pending.take() {
                if self.built.as_ref().is_none_or(|b| next.filters_differ(b)) {
                    self.request_filters(next);
                }
            }
        }
    }

    /// Block until no filter build is outstanding (CLI / tests).
    pub fn wait_ready(&mut self) {
        while self.job.is_some() || self.pending.is_some() {
            self.poll();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        self.poll();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cosmos_gaming::GamingPreset;

    #[test]
    fn end_to_end_interleaved_and_hot_swap() {
        let (mut ctl, mut rt) = EngineController::create(48_000.0, 128, Profile::preset(GamingPreset::CompetitiveFps));
        ctl.wait_ready();
        assert!(ctl.last_error.is_none(), "{:?}", ctl.last_error);
        // 8-ch input: noise burst on SR only
        let frames = 4800;
        let mut input = vec![0.0f32; frames * 8];
        let mut seed = 1u32;
        for i in 0..frames {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            input[i * 8 + 7] = ((seed >> 8) as f32 / (1u32 << 24) as f32 - 0.5) * 0.2;
        }
        let mut out = vec![0.0f32; frames * 2];
        // first call delivers the filters; process a few times
        for _ in 0..3 {
            rt.process_interleaved(&input, 8, &mut out, 2);
        }
        let (mut el, mut er) = (0.0f32, 0.0f32);
        for i in 0..frames {
            el += out[i * 2] * out[i * 2];
            er += out[i * 2 + 1] * out[i * 2 + 1];
        }
        assert!(er > 3.0 * el, "right ear should dominate: {el} {er}");
        // change a filter-affecting parameter → rebuild + swap without panics
        let mut p = ctl.profile().clone();
        p.spatial.width = 1.25;
        ctl.apply(&p);
        ctl.wait_ready();
        rt.process_interleaved(&input, 8, &mut out, 2);
        rt.process_interleaved(&input, 8, &mut out, 2);
        ctl.poll(); // collect garbage
        assert!(out.iter().all(|v| v.is_finite() && v.abs() <= 1.0));
        assert!(ctl.telemetry.cpu_load.load() >= 0.0);
    }

    /// Quiet sound gets louder by the boost; loud sound stays under the ceiling, even when the
    /// user switched the limiter off; mute stays silent.
    #[test]
    fn boost_lifts_quiet_sound_without_clipping() {
        let peak = |amp: f32, boost_db: f32, ext_db: f32| {
            let mut prof = Profile::reference_downmix();
            prof.output.limiter_enabled = false;
            prof.output.boost_db = boost_db;
            let (mut ctl, mut rt) = EngineController::create(48_000.0, 128, prof);
            ctl.wait_ready();
            ctl.telemetry.external_gain_db.store(ext_db);
            let frames = 9600;
            let input: Vec<f32> = (0..frames * 2).map(|i| amp * (std::f32::consts::TAU * 440.0 * (i / 2) as f32 / 48_000.0).sin()).collect();
            let mut out = vec![0.0f32; frames * 2];
            rt.process_interleaved(&input, 2, &mut out, 2);
            out[frames..].iter().fold(0.0f32, |a, v| a.max(v.abs()))
        };
        let (plain, boosted) = (peak(0.05, 0.0, 0.0), peak(0.05, 12.0, 0.0));
        let lift = 20.0 * (boosted / plain).log10();
        assert!((lift - 12.0).abs() < 0.1, "lift {lift}");
        let ceiling = 10f32.powf(-1.0 / 20.0);
        assert!(peak(0.9, 12.0, 0.0) <= ceiling + 1e-4);
        assert_eq!(peak(0.9, 12.0, -120.0), 0.0);
        // out-of-range values from a hand-edited profile are held to the maximum
        assert!((peak(0.05, 60.0, 0.0) - boosted).abs() < 1e-4);
    }

    #[test]
    fn stereo_input_and_bypass() {
        let mut prof = Profile::reference_downmix();
        prof.output.limiter_enabled = false;
        let (mut ctl, mut rt) = EngineController::create(48_000.0, 128, prof);
        ctl.wait_ready();
        let frames = 1024;
        let input: Vec<f32> = (0..frames * 2).map(|i| if i % 2 == 0 { 0.25 } else { 0.0 }).collect();
        let mut out = vec![0.0f32; frames * 2];
        rt.process_interleaved(&input, 2, &mut out, 2);
        // bypass = plain downmix: left stays on the left after the block latency
        let late = &out[(600 * 2)..];
        assert!(late.iter().step_by(2).all(|v| (*v - 0.25).abs() < 1e-3));
        assert!(late.iter().skip(1).step_by(2).all(|v| v.abs() < 1e-6));
    }
}
