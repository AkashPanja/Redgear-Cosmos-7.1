//! Sidechain ducker (`docs/DSP_MATHEMATICS.md §8`).

use serde::{Deserialize, Serialize};

use crate::envelope::{Detector, Envelope, GainSmoother};
use crate::util::lin_to_db;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DuckerParams {
    pub enabled: bool,
    pub threshold_db: f32,
    pub ratio: f32,
    /// Maximum attenuation (positive dB).
    pub max_depth_db: f32,
    pub attack_ms: f32,
    pub release_ms: f32,
}

impl Default for DuckerParams {
    fn default() -> Self {
        Self { enabled: false, threshold_db: -24.0, ratio: 2.0, max_depth_db: 6.0, attack_ms: 10.0, release_ms: 250.0 }
    }
}

/// Computes a ducking gain from a key (sidechain) signal.
#[derive(Clone, Copy, Debug)]
pub struct Ducker {
    env: Envelope,
    smooth: GainSmoother,
    sample_rate: f32,
}

impl Ducker {
    pub fn new(sample_rate: f32, p: &DuckerParams) -> Self {
        Self {
            env: Envelope::new(sample_rate, p.attack_ms, p.release_ms, Detector::Rms),
            smooth: GainSmoother::new(sample_rate, p.attack_ms, p.release_ms),
            sample_rate,
        }
    }

    pub fn set_params(&mut self, p: &DuckerParams) {
        self.env.set_times(self.sample_rate, p.attack_ms, p.release_ms);
        self.smooth.set_times(self.sample_rate, p.attack_ms, p.release_ms);
    }

    /// Static ducking curve (dB, ≤ 0).
    #[inline]
    pub fn curve(level_db: f32, p: &DuckerParams) -> f32 {
        if level_db <= p.threshold_db {
            0.0
        } else {
            -((level_db - p.threshold_db) * (1.0 - 1.0 / p.ratio.max(1.0))).min(p.max_depth_db.abs())
        }
    }

    /// Feed one key sample, returns gain in dB to apply to the ducked signal.
    #[inline(always)]
    pub fn tick(&mut self, key: f32, p: &DuckerParams) -> f32 {
        let l = lin_to_db(self.env.tick(key));
        let target = if p.enabled { Self::curve(l, p) } else { 0.0 };
        self.smooth.tick(target)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn curve_shape() {
        let p = DuckerParams { enabled: true, threshold_db: -20.0, ratio: 2.0, max_depth_db: 6.0, ..Default::default() };
        assert_eq!(Ducker::curve(-30.0, &p), 0.0);
        assert!((Ducker::curve(-10.0, &p) + 5.0).abs() < 1e-5);
        assert!((Ducker::curve(0.0, &p) + 6.0).abs() < 1e-5);
    }
}
