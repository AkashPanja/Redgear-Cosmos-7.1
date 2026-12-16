//! `cosmos-gaming` — quiet-cue ("footstep") clarity processing.
//!
//! Runs on the individual 7.1 channels **before** binaural rendering so that HRTF cues are
//! added after all level processing and cannot be flattened by it.
//!
//! What it does (see `docs/DSP_MATHEMATICS.md §4–8` and `docs/RESEARCH.md §9`):
//! * 3-band split (LR4) — LOW < 220 Hz (rumble/explosions), MID 220 Hz–2.2 kHz (step body,
//!   voices), HIGH > 2.2 kHz (scuffs, clicks, gear rattle).
//! * LOW: downward compression + sidechain ducking keyed by the linked LOW level → reduces
//!   upward spread of masking from explosions.
//! * MID/HIGH: noise-floor-gated upward compression (lifts quiet events, not hiss) and
//!   downward compression of loud events; HIGH also gets onset (transient) emphasis.
//! * Ambience suppression (STFT, `cosmos_dsp::stationary`): bins that stay near their
//!   long-term floor (rain, wind, engine hum, crowd) are lowered by up to 6 dB; bins with onsets
//!   pass unchanged. This is the only stage that improves the footstep-to-background ratio
//!   *inside* a band at the same instant (a band gain lifts the step and the background equally).
//! * Footstep detection (`cosmos_dsp::footstep`, inside the STFT stage): recognises footsteps
//!   from band structure, rhythm and direction and boosts only them, with one identical gain on
//!   every channel that carries the step (`docs/FOOTSTEPS.md`, measured P 0.99 / R 0.70 on the
//!   labelled benchmark).
//! * Gains are linked across channels (`link`, default 1.0) so the game's panning is kept.
//!
//! Limits: detection works from the mixed stream, with no game labels. Under loud music or
//! heavy rain many steps are missed (the dynamics stages still help there), and the first
//! 7–12 ms of a step come before the decision.

use serde::{Deserialize, Serialize};

use cosmos_dsp::dynamics::DynamicsParams;
use cosmos_dsp::multiband::{Multiband, MultibandMeters, MultibandParams};
use cosmos_dsp::transient::TransientParams;
use cosmos_dsp::ducker::DuckerParams;
use cosmos_dsp::footstep::{FootstepEvent, FootstepParams};
use cosmos_dsp::stationary::{StationaryParams, StationarySuppressor};
use cosmos_dsp::{PlanarBuffer, MAX_CHANNELS};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum GamingPreset {
    CompetitiveFps,
    NaturalGaming,
    Cinematic,
    Custom,
}

impl GamingPreset {
    pub const ALL: [GamingPreset; 4] = [GamingPreset::CompetitiveFps, GamingPreset::NaturalGaming, GamingPreset::Cinematic, GamingPreset::Custom];

    pub fn label(self) -> &'static str {
        match self {
            GamingPreset::CompetitiveFps => "Competitive FPS",
            GamingPreset::NaturalGaming => "Natural Gaming",
            GamingPreset::Cinematic => "Cinematic",
            GamingPreset::Custom => "Custom",
        }
    }

    /// Default macro amounts (footstep clarity, dynamics control) for the preset.
    pub fn macros(self) -> (f32, f32) {
        match self {
            GamingPreset::CompetitiveFps => (1.0, 1.0),
            GamingPreset::NaturalGaming => (0.5, 0.4),
            GamingPreset::Cinematic => (0.0, 0.15),
            GamingPreset::Custom => (0.6, 0.6),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GamingParams {
    pub enabled: bool,
    pub preset: GamingPreset,
    /// 0…1: upward compression + transient emphasis of quiet mid/high detail.
    pub footstep_amount: f32,
    /// 0…1: control of loud events (downward compression, LF masking reduction).
    pub dynamics_amount: f32,
    /// Channel link 0…1 (1 = panning exactly preserved).
    pub link: f32,
    /// Per-channel depth (canonical order FL FR FC LFE BL BR SL SR).
    pub channel_weight: [f32; 8],
    /// Explicit band settings; used verbatim when `preset == Custom && use_advanced`.
    pub use_advanced: bool,
    pub advanced: MultibandParams,
    /// Explicit ambience-suppression settings (Custom + advanced).
    pub advanced_ambience: StationaryParams,
    /// Footstep detection: enhance only what is recognised as footsteps, in proportion to the
    /// detection confidence (`docs/FOOTSTEPS.md`).
    pub footstep_detection: bool,
    /// Detection sensitivity 0…1 (higher: more and fainter steps, more false detections).
    pub footstep_sensitivity: f32,
    /// Explicit footstep-detector settings (Custom + advanced).
    pub advanced_footstep: FootstepParams,
}

impl Default for GamingParams {
    fn default() -> Self {
        let preset = GamingPreset::NaturalGaming;
        let (f, d) = preset.macros();
        let mut p = Self {
            enabled: true,
            preset,
            footstep_amount: f,
            dynamics_amount: d,
            link: 1.0,
            channel_weight: [1.0, 1.0, 0.6, 0.0, 1.0, 1.0, 1.0, 1.0],
            use_advanced: false,
            advanced: MultibandParams::default(),
            advanced_ambience: StationaryParams::default(),
            footstep_detection: true,
            footstep_sensitivity: 0.7,
            advanced_footstep: FootstepParams::default(),
        };
        p.advanced = p.derived();
        p.advanced_ambience = p.derived_ambience();
        p.advanced_footstep = p.derived_footstep();
        p
    }
}

impl GamingParams {
    pub fn with_preset(preset: GamingPreset) -> Self {
        let (f, d) = preset.macros();
        let mut p = Self { preset, footstep_amount: f, dynamics_amount: d, ..Default::default() };
        p.advanced = p.derived();
        p.advanced_ambience = p.derived_ambience();
        p.advanced_footstep = p.derived_footstep();
        p
    }

    /// Multiband settings derived from the two macro controls.
    pub fn derived(&self) -> MultibandParams {
        let f = self.footstep_amount.clamp(0.0, 1.0);
        let d = self.dynamics_amount.clamp(0.0, 1.0);
        let link = self.link.clamp(0.0, 1.0);
        let base = DynamicsParams { enabled: true, link, attack_ms: 5.0, release_ms: 150.0, ..Default::default() };
        let low = DynamicsParams {
            comp_enabled: d > 0.0,
            comp_threshold_db: -26.0,
            comp_ratio: 1.0 + 2.0 * d,
            comp_knee_db: 8.0,
            up_enabled: false,
            attack_ms: 10.0,
            release_ms: 200.0,
            ..base
        };
        let mid = DynamicsParams {
            comp_enabled: d > 0.0,
            comp_threshold_db: -16.0 - 6.0 * d,
            comp_ratio: 1.0 + 2.0 * d,
            comp_knee_db: 6.0,
            up_enabled: f > 0.0,
            up_threshold_db: -38.0,
            up_ratio: 1.0 + 1.5 * f,
            up_max_gain_db: 6.0 * f,
            up_noise_margin_db: 8.0,
            ..base
        };
        let high = DynamicsParams {
            comp_enabled: d > 0.0,
            comp_threshold_db: -18.0 - 4.0 * d,
            comp_ratio: 1.0 + 2.0 * d,
            comp_knee_db: 6.0,
            up_enabled: f > 0.0,
            up_threshold_db: -42.0,
            up_ratio: 1.0 + 2.0 * f,
            up_max_gain_db: 9.0 * f,
            up_noise_margin_db: 10.0,
            attack_ms: 2.0,
            release_ms: 120.0,
            ..base
        };
        MultibandParams {
            enabled: f > 0.0 || d > 0.0,
            split_low_hz: 220.0,
            split_high_hz: 2200.0,
            band_gain_db: [0.0; 3],
            dynamics: [low, mid, high],
            transient: [
                TransientParams::default(),
                TransientParams { enabled: f > 0.0, attack_amount: 0.25 * f, max_gain_db: 3.0 * f, gate_db: -65.0 },
                TransientParams { enabled: f > 0.0, attack_amount: 0.6 * f, max_gain_db: 6.0 * f, gate_db: -65.0 },
            ],
            transient_linked: link >= 0.99,
            low_duck: DuckerParams { enabled: d > 0.0, threshold_db: -30.0 - 4.0 * d, ratio: 2.0, max_depth_db: 10.0 * d, attack_ms: 10.0, release_ms: 300.0 },
        }
    }

    /// Ambience suppression derived from the footstep macro: up to 6 dB at full amount.
    pub fn derived_ambience(&self) -> StationaryParams {
        let f = self.footstep_amount.clamp(0.0, 1.0);
        StationaryParams { enabled: f > 0.0, depth_db: 6.0 * f, link: if self.link >= 0.99 { 1.0 } else { 0.0 }, ..Default::default() }
    }

    /// Footstep detector settings derived from the footstep macro.
    pub fn derived_footstep(&self) -> FootstepParams {
        let f = self.footstep_amount.clamp(0.0, 1.0);
        FootstepParams {
            enabled: self.footstep_detection && f > 0.0,
            sensitivity: self.footstep_sensitivity.clamp(0.0, 1.0),
            strength_db: 6.0 * f,
            dip_db: 2.0 * f,
            ..Default::default()
        }
    }

    pub fn effective_footstep(&self) -> FootstepParams {
        if self.preset == GamingPreset::Custom && self.use_advanced {
            FootstepParams { enabled: self.footstep_detection && self.advanced_footstep.enabled, ..self.advanced_footstep }
        } else {
            self.derived_footstep()
        }
    }

    pub fn effective_ambience(&self) -> StationaryParams {
        if self.preset == GamingPreset::Custom && self.use_advanced {
            self.advanced_ambience
        } else {
            self.derived_ambience()
        }
    }

    /// Settings actually applied to the processor.
    pub fn effective(&self) -> MultibandParams {
        if self.preset == GamingPreset::Custom && self.use_advanced {
            self.advanced.clone()
        } else {
            self.derived()
        }
    }
}

/// Real-time processor (8-channel, in place).
pub struct GamingProcessor {
    amb: StationarySuppressor,
    amb_params: StationaryParams,
    fs_params: FootstepParams,
    mb: Multiband,
    enabled: bool,
    weights: [f32; MAX_CHANNELS],
}

impl GamingProcessor {
    pub fn new(sample_rate: f32, max_block: usize, params: &GamingParams) -> Self {
        let amb_params = params.effective_ambience();
        let mut s = Self {
            amb: StationarySuppressor::new(sample_rate, 8, amb_params),
            amb_params,
            fs_params: params.effective_footstep(),
            mb: Multiband::new(sample_rate, 8, max_block, params.effective()),
            enabled: params.enabled,
            weights: params.channel_weight,
        };
        s.set_params(params);
        s
    }

    /// Allocation-free parameter update.
    pub fn set_params(&mut self, p: &GamingParams) {
        self.enabled = p.enabled;
        let mut w = [0.0; MAX_CHANNELS];
        for i in 0..8.min(MAX_CHANNELS) {
            w[i] = p.channel_weight[i].clamp(0.0, 1.5);
        }
        self.weights = w;
        self.amb.set_weights(&w);
        self.amb_params = p.effective_ambience();
        self.amb.set_params(self.amb_params);
        self.fs_params = p.effective_footstep();
        self.mb.set_params(p.effective());
    }

    /// Fixed processing delay in samples (the STFT stage always runs, see [`Self::process`]).
    pub fn latency(&self) -> usize {
        self.amb.latency()
    }

    /// Process in place. `active == false` (engine bypass) or a disabled processor fades the
    /// ambience stage to unity and skips the multiband stage; the STFT keeps running so the
    /// latency never changes (no time jump when toggling).
    pub fn process(&mut self, buf: &mut PlanarBuffer, active: bool) {
        let on = active && self.enabled;
        let want = if on { self.amb_params } else { StationaryParams { enabled: false, ..self.amb_params } };
        if want.enabled != self.amb.params().enabled {
            self.amb.set_params(want);
        }
        let fp = FootstepParams { enabled: on && self.fs_params.enabled, ..self.fs_params };
        self.amb.set_footstep_params(fp);
        self.amb.process(buf);
        if on {
            self.mb.process(buf, &self.weights);
        }
    }

    /// Current average ambience attenuation (dB, ≤ 0).
    pub fn ambience_db(&self) -> f32 {
        self.amb.meter_db
    }

    /// Footsteps recognised so far (confidence ≥ 0.5).
    pub fn footsteps_recognised(&self) -> u64 {
        self.amb.footstep().confident_total
    }

    /// Current footstep-enhancement confidence (0…1).
    pub fn footstep_confidence(&self) -> f32 {
        self.amb.footstep().confidence
    }

    /// Footstep onsets detected so far (count) and the most recent ones.
    pub fn footstep_events(&self) -> (u64, impl Iterator<Item = &FootstepEvent>) {
        let d = self.amb.footstep();
        (d.events_total, d.recent_events())
    }

    pub fn meters(&self) -> &MultibandMeters {
        &self.mb.meters
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn noise(seed: &mut u32) -> f32 {
        *seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (*seed >> 8) as f32 / (1u32 << 24) as f32 * 2.0 - 1.0
    }

    #[test]
    fn presets_are_ordered_by_strength() {
        let c = GamingParams::with_preset(GamingPreset::CompetitiveFps).derived();
        let n = GamingParams::with_preset(GamingPreset::NaturalGaming).derived();
        let m = GamingParams::with_preset(GamingPreset::Cinematic).derived();
        assert!(c.dynamics[2].up_max_gain_db > n.dynamics[2].up_max_gain_db);
        assert!(!m.dynamics[2].up_enabled);
    }

    /// Quiet rhythmic clicks on BL/BR under a loud steady front bed: the clicks must gain level
    /// relative to the bed (masking), and the BL/BR ratio of the panned click must be kept.
    /// (Gains are fully linked, so the bed's compression applies to the clicks too; what
    /// matters for audibility is the click-to-bed ratio.)
    #[test]
    fn lifts_quiet_transients_and_keeps_panning() {
        let fs = 48_000.0;
        let p = GamingParams::with_preset(GamingPreset::CompetitiveFps);
        let mut g = GamingProcessor::new(fs, 480, &p);
        let mut buf = PlanarBuffer::new(8, 480);
        let mut seed = 3u32;
        // energies over the last 100 blocks (BL/BR carry only the clicks, FL only the bed)
        let (mut click_in, mut click_bl, mut click_br, mut bed_in, mut bed_out) = (0.0f64, 0.0f64, 0.0f64, 0.0f64, 0.0f64);
        for blk in 0..400 {
            buf.clear();
            for i in 0..480 {
                let n = blk * 480 + i;
                let bed = 0.3 * noise(&mut seed);
                buf.set(0, i, bed);
                buf.set(1, i, bed);
                // footstep-like burst (−40 dBFS, ~15 ms decay) every 0.5 s, panned BL:BR = 1 : 0.5
                let t = n % 24_000;
                let click = if t < 2400 { 0.01 * noise(&mut seed) * (-(t as f32) / 720.0).exp() } else { 0.0 };
                buf.set(4, i, click);
                buf.set(5, i, click * 0.5);
                if blk > 300 {
                    click_in += (click * click) as f64;
                    bed_in += (bed * bed) as f64;
                }
            }
            g.process(&mut buf, true);
            if blk > 300 {
                for i in 0..480 {
                    click_bl += (buf.get(4, i) * buf.get(4, i)) as f64;
                    click_br += (buf.get(5, i) * buf.get(5, i)) as f64;
                    bed_out += (buf.get(0, i) * buf.get(0, i)) as f64;
                }
            }
        }
        let db = |e: f64| 10.0 * e.max(1e-30).log10() as f32;
        let lift = (db(click_bl) - db(bed_out)) - (db(click_in) - db(bed_in));
        assert!(lift > 2.0, "click-to-bed lift {lift} dB");
        let ratio = db(click_bl) - db(click_br);
        assert!((ratio - 6.02).abs() < 0.5, "panning ratio {ratio} dB (expected ~6)");
    }

    #[test]
    fn noise_floor_not_amplified() {
        // steady very quiet hiss (-70 dBFS) must not be lifted by the upward compressor
        let fs = 48_000.0;
        let mut g = GamingProcessor::new(fs, 480, &GamingParams::with_preset(GamingPreset::CompetitiveFps));
        let mut buf = PlanarBuffer::new(8, 480);
        let mut seed = 9u32;
        let (mut ein, mut eout) = (0.0f64, 0.0f64);
        for blk in 0..500 {
            for i in 0..480 {
                buf.set(0, i, 0.0003 * noise(&mut seed));
            }
            let e0: f64 = buf.ch(0).iter().map(|v| (v * v) as f64).sum();
            g.process(&mut buf, true);
            if blk > 250 {
                ein += e0;
                eout += buf.ch(0).iter().map(|v| (v * v) as f64).sum::<f64>();
            }
        }
        let gain = 10.0 * (eout / ein).log10();
        assert!(gain < 1.5, "hiss gain {gain} dB");
    }
}
