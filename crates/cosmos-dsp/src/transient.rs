//! Dual-envelope transient shaper (`docs/DSP_MATHEMATICS.md §7`).

use serde::{Deserialize, Serialize};

use crate::envelope::{Detector, Envelope};
use crate::util::{db_to_lin, lin_to_db};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TransientParams {
    pub enabled: bool,
    /// dB of gain per dB of (fast − slow) envelope difference. +: sharpen, −: soften.
    pub attack_amount: f32,
    /// Maximum absolute gain change in dB.
    pub max_gain_db: f32,
    /// Below this level (dBFS) the shaper does nothing (avoids amplifying hiss onsets).
    pub gate_db: f32,
}

impl Default for TransientParams {
    fn default() -> Self {
        Self { enabled: false, attack_amount: 0.5, max_gain_db: 6.0, gate_db: -70.0 }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct TransientShaper {
    fast: Envelope,
    slow: Envelope,
}

impl TransientShaper {
    pub fn new(sample_rate: f32) -> Self {
        Self {
            fast: Envelope::new(sample_rate, 0.5, 15.0, Detector::Peak),
            slow: Envelope::new(sample_rate, 15.0, 150.0, Detector::Peak),
        }
    }

    pub fn reset(&mut self) {
        self.fast.reset();
        self.slow.reset();
    }

    /// Gain in dB that would be applied to `x` (updates detector state).
    #[inline(always)]
    pub fn gain_db(&mut self, x: f32, p: &TransientParams) -> f32 {
        let f = lin_to_db(self.fast.tick(x));
        let s = lin_to_db(self.slow.tick(x));
        if !p.enabled || f < p.gate_db {
            return 0.0;
        }
        let delta = (f - s).max(0.0);
        (p.attack_amount * delta).clamp(-p.max_gain_db, p.max_gain_db)
    }

    #[inline(always)]
    pub fn tick(&mut self, x: f32, p: &TransientParams) -> f32 {
        x * db_to_lin(self.gain_db(x, p))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn boosts_onset_not_sustain() {
        let fs = 48_000.0;
        let p = TransientParams { enabled: true, attack_amount: 1.0, max_gain_db: 6.0, gate_db: -90.0 };
        let mut t = TransientShaper::new(fs);
        let mut onset_gain = 0.0f32;
        let mut sustain_gain = 0.0f32;
        for i in 0..48_000 {
            let x = if i >= 4800 { 0.25 * (2.0 * std::f32::consts::PI * 2000.0 * i as f32 / fs).sin() } else { 0.0 };
            let g = t.gain_db(x, &p);
            if (4800..4800 + 240).contains(&i) {
                onset_gain = onset_gain.max(g);
            }
            if i > 40_000 {
                sustain_gain = sustain_gain.max(g);
            }
        }
        assert!(onset_gain > 4.0, "{onset_gain}");
        // residual envelope ripple on a steady sine stays below 1 dB
        assert!(sustain_gain < 1.0, "{sustain_gain}");
    }
}
