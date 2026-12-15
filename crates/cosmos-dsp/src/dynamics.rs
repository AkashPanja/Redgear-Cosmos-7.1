//! Compressor / expander / upward compressor with channel linking.
//! See `docs/DSP_MATHEMATICS.md §4–5`.

use serde::{Deserialize, Serialize};

use crate::envelope::{Detector, Envelope, GainSmoother};
use crate::noise_floor::NoiseFloor;
use crate::util::{db_to_lin, lin_to_db};
use crate::{PlanarBuffer, MAX_CHANNELS};

/// Soft-knee downward compression gain (dB, ≤ 0) for input level `l` (dBFS).
#[inline]
pub fn compress_gain_db(l: f32, t: f32, r: f32, w: f32) -> f32 {
    let r = r.max(1.0);
    let d = l - t;
    let out = if 2.0 * d < -w {
        l
    } else if w > 0.0 && 2.0 * d.abs() <= w {
        l + (1.0 / r - 1.0) * (d + w * 0.5).powi(2) / (2.0 * w)
    } else {
        t + d / r
    };
    out - l
}

/// Downward expansion gain (dB, ≤ 0) below threshold `t`, limited to `range` (positive dB).
#[inline]
pub fn expand_gain_db(l: f32, t: f32, r: f32, w: f32, range: f32) -> f32 {
    let r = r.max(1.0);
    let d = l - t;
    let g = if 2.0 * d > w {
        0.0
    } else if w > 0.0 && 2.0 * d.abs() <= w {
        (r - 1.0) * -(d - w * 0.5).powi(2) / (2.0 * w)
    } else {
        (r - 1.0) * d
    };
    g.max(-range.abs())
}

/// Upward compression gain (dB, ≥ 0) for content below `t`, capped at `max_gain`.
#[inline]
pub fn upward_gain_db(l: f32, t: f32, r: f32, max_gain: f32) -> f32 {
    if l >= t {
        0.0
    } else {
        ((t - l) * (1.0 - 1.0 / r.max(1.0))).min(max_gain)
    }
}

/// Parameters for one dynamics stage. All stages are individually bypassable.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DynamicsParams {
    pub enabled: bool,
    // Downward compressor
    pub comp_enabled: bool,
    pub comp_threshold_db: f32,
    pub comp_ratio: f32,
    pub comp_knee_db: f32,
    // Downward expander (noise/bed reduction)
    pub exp_enabled: bool,
    pub exp_threshold_db: f32,
    pub exp_ratio: f32,
    pub exp_range_db: f32,
    // Upward compressor (quiet-detail lift)
    pub up_enabled: bool,
    pub up_threshold_db: f32,
    pub up_ratio: f32,
    pub up_max_gain_db: f32,
    /// Content less than this many dB above the tracked noise floor is not lifted.
    pub up_noise_margin_db: f32,
    // Timing
    pub attack_ms: f32,
    pub release_ms: f32,
    pub detector_rms: bool,
    pub makeup_db: f32,
    /// 0 = independent channels, 1 = fully linked (panning exactly preserved).
    pub link: f32,
}

impl Default for DynamicsParams {
    fn default() -> Self {
        Self {
            enabled: false,
            comp_enabled: true,
            comp_threshold_db: -18.0,
            comp_ratio: 3.0,
            comp_knee_db: 6.0,
            exp_enabled: false,
            exp_threshold_db: -60.0,
            exp_ratio: 1.5,
            exp_range_db: 12.0,
            up_enabled: false,
            up_threshold_db: -40.0,
            up_ratio: 2.0,
            up_max_gain_db: 9.0,
            up_noise_margin_db: 8.0,
            attack_ms: 5.0,
            release_ms: 120.0,
            detector_rms: true,
            makeup_db: 0.0,
            link: 1.0,
        }
    }
}

impl DynamicsParams {
    /// Static (steady-state) gain in dB for a level `l` with a given noise floor.
    pub fn static_gain_db(&self, l: f32, noise_floor_db: f32) -> f32 {
        let mut g = 0.0;
        if self.comp_enabled {
            g += compress_gain_db(l, self.comp_threshold_db, self.comp_ratio, self.comp_knee_db);
        }
        if self.exp_enabled {
            g += expand_gain_db(l, self.exp_threshold_db, self.exp_ratio, 6.0, self.exp_range_db);
        }
        if self.up_enabled {
            let up = upward_gain_db(l, self.up_threshold_db, self.up_ratio, self.up_max_gain_db);
            let w = ((l - (noise_floor_db + self.up_noise_margin_db)) / 6.0).clamp(0.0, 1.0);
            g += up * w;
        }
        g + self.makeup_db
    }
}

/// Multichannel dynamics processor with configurable linking.
#[derive(Clone, Debug)]
pub struct LinkedDynamics {
    pub params: DynamicsParams,
    sample_rate: f32,
    env: [Envelope; MAX_CHANNELS],
    floor: [NoiseFloor; MAX_CHANNELS],
    smooth: [GainSmoother; MAX_CHANNELS],
    /// Last applied gain per channel (dB) — for metering.
    pub gain_db: [f32; MAX_CHANNELS],
}

impl LinkedDynamics {
    pub fn new(sample_rate: f32, params: DynamicsParams) -> Self {
        let mode = if params.detector_rms { Detector::Rms } else { Detector::Peak };
        let env = Envelope::new(sample_rate, params.attack_ms, params.release_ms, mode);
        let sm = GainSmoother::new(sample_rate, params.attack_ms * 0.5, params.release_ms * 0.5);
        Self {
            params,
            sample_rate,
            env: [env; MAX_CHANNELS],
            floor: [NoiseFloor::new(sample_rate, 3.0); MAX_CHANNELS],
            smooth: [sm; MAX_CHANNELS],
            gain_db: [0.0; MAX_CHANNELS],
        }
    }

    pub fn set_params(&mut self, p: DynamicsParams) {
        let mode = if p.detector_rms { Detector::Rms } else { Detector::Peak };
        for e in &mut self.env {
            let v = e.value();
            *e = Envelope::new(self.sample_rate, p.attack_ms, p.release_ms, mode);
            e.tick(v); // approximately keep state
        }
        for s in &mut self.smooth {
            s.set_times(self.sample_rate, p.attack_ms * 0.5, p.release_ms * 0.5);
        }
        self.params = p;
    }

    pub fn reset(&mut self) {
        self.env.iter_mut().for_each(|e| e.reset());
        self.floor.iter_mut().for_each(|f| f.reset());
        self.smooth.iter_mut().for_each(|s| s.state = 0.0);
    }

    /// Compute (without applying) per-channel gains in dB for frame `i` of `buf`.
    /// `weights` scale the gain per channel (0 = channel untouched).
    #[inline(always)]
    pub fn compute_frame(&mut self, buf: &PlanarBuffer, i: usize, nch: usize, weights: &[f32; MAX_CHANNELS], out: &mut [f32; MAX_CHANNELS]) {
        let p = &self.params;
        let mut raw = [0.0f32; MAX_CHANNELS];
        let mut max_level = -180.0f32;
        let mut max_floor = -180.0f32;
        let mut levels = [0.0f32; MAX_CHANNELS];
        for c in 0..nch {
            let lvl = lin_to_db(self.env[c].tick(buf.get(c, i)));
            let fl = self.floor[c].tick(lvl);
            levels[c] = lvl;
            raw[c] = p.static_gain_db(lvl, fl);
            if lvl > max_level {
                max_level = lvl;
                max_floor = fl;
            }
        }
        // Linked gain is computed from the loudest channel (classic stereo-link behaviour).
        let linked = p.static_gain_db(max_level, max_floor);
        let k = p.link.clamp(0.0, 1.0);
        for c in 0..nch {
            let target = (k * linked + (1.0 - k) * raw[c]) * weights[c];
            out[c] = self.smooth[c].tick(target);
        }
        let _ = levels;
    }

    /// Process in place. `weights[c]` scales the dynamics depth per channel.
    pub fn process(&mut self, buf: &mut PlanarBuffer, weights: &[f32; MAX_CHANNELS]) {
        if !self.params.enabled {
            return;
        }
        let nch = buf.channels().min(MAX_CHANNELS);
        let mut g = [0.0f32; MAX_CHANNELS];
        for i in 0..buf.frames() {
            self.compute_frame(buf, i, nch, weights, &mut g);
            for c in 0..nch {
                let v = buf.get(c, i) * db_to_lin(g[c]);
                buf.set(c, i, v);
            }
        }
        self.gain_db[..nch].copy_from_slice(&g[..nch]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compressor_curve() {
        // hard knee: above threshold slope 1/R
        assert_eq!(compress_gain_db(-30.0, -20.0, 4.0, 0.0), 0.0);
        assert!((compress_gain_db(-4.0, -20.0, 4.0, 0.0) - (-12.0)).abs() < 1e-5);
        // soft knee is continuous at the knee edges
        let a = compress_gain_db(-23.0 + 1e-4, -20.0, 4.0, 6.0);
        assert!(a.abs() < 1e-3);
        let b = compress_gain_db(-17.0, -20.0, 4.0, 6.0);
        let c = compress_gain_db(-17.0 + 1e-4, -20.0, 4.0, 0.0);
        assert!((b - c).abs() < 1e-3);
    }

    #[test]
    fn upward_and_noise_gate() {
        let mut p = DynamicsParams { comp_enabled: false, up_enabled: true, up_threshold_db: -40.0, up_ratio: 2.0, up_max_gain_db: 12.0, up_noise_margin_db: 6.0, ..Default::default() };
        p.enabled = true;
        // -50 dB signal with floor at -80: lifted by (10)*(1-1/2)=5 dB
        assert!((p.static_gain_db(-50.0, -80.0) - 5.0).abs() < 1e-4);
        // signal sitting on the floor is not lifted
        assert_eq!(p.static_gain_db(-70.0, -70.0), 0.0);
        // capped
        assert!((p.static_gain_db(-70.0, -120.0) - 12.0).abs() < 1e-4);
    }

    #[test]
    fn expander() {
        assert_eq!(expand_gain_db(-40.0, -60.0, 2.0, 0.0, 20.0), 0.0);
        assert!((expand_gain_db(-70.0, -60.0, 2.0, 0.0, 20.0) + 10.0).abs() < 1e-4);
        assert!((expand_gain_db(-100.0, -60.0, 2.0, 0.0, 20.0) + 20.0).abs() < 1e-4);
    }

    #[test]
    fn fully_linked_preserves_level_ratios() {
        // Two channels with a 6 dB level difference must keep exactly 6 dB after compression.
        let fs = 48_000.0;
        let p = DynamicsParams { enabled: true, comp_threshold_db: -30.0, comp_ratio: 4.0, link: 1.0, ..Default::default() };
        let mut d = LinkedDynamics::new(fs, p);
        let mut buf = PlanarBuffer::new(2, 4800);
        for blk in 0..10 {
            for i in 0..4800 {
                let s = (2.0 * std::f32::consts::PI * 440.0 * (blk * 4800 + i) as f32 / fs).sin() * 0.5;
                buf.set(0, i, s);
                buf.set(1, i, s * 0.5);
            }
            d.process(&mut buf, &[1.0; MAX_CHANNELS]);
        }
        let r = (0..4800).map(|i| buf.get(0, i).abs()).fold(0.0, f32::max) / (0..4800).map(|i| buf.get(1, i).abs()).fold(0.0, f32::max);
        assert!((lin_to_db(r) - 6.02).abs() < 0.05, "{}", lin_to_db(r));
        assert!(d.gain_db[0] < -3.0);
    }
}
