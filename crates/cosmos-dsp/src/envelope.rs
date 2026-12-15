//! Attack/release envelope followers (`docs/DSP_MATHEMATICS.md §3`).

use crate::util::time_coef;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Detector {
    Peak,
    Rms,
}

#[derive(Clone, Copy, Debug)]
pub struct Envelope {
    att: f32,
    rel: f32,
    state: f32,
    mode: Detector,
}

impl Envelope {
    pub fn new(sample_rate: f32, attack_ms: f32, release_ms: f32, mode: Detector) -> Self {
        Self { att: time_coef(attack_ms, sample_rate), rel: time_coef(release_ms, sample_rate), state: 0.0, mode }
    }

    pub fn set_times(&mut self, sample_rate: f32, attack_ms: f32, release_ms: f32) {
        self.att = time_coef(attack_ms, sample_rate);
        self.rel = time_coef(release_ms, sample_rate);
    }

    pub fn reset(&mut self) {
        self.state = 0.0;
    }

    /// Feed one sample; returns the linear envelope.
    #[inline(always)]
    pub fn tick(&mut self, x: f32) -> f32 {
        let v = match self.mode {
            Detector::Peak => x.abs(),
            Detector::Rms => x * x,
        };
        let c = if v > self.state { self.att } else { self.rel };
        self.state = c * self.state + (1.0 - c) * v;
        if self.state < 1e-20 {
            self.state = 0.0;
        }
        match self.mode {
            Detector::Peak => self.state,
            Detector::Rms => self.state.sqrt(),
        }
    }

    #[inline]
    pub fn value(&self) -> f32 {
        match self.mode {
            Detector::Peak => self.state,
            Detector::Rms => self.state.sqrt(),
        }
    }
}

/// One-pole smoother for gain values (dB domain), separate up/down times.
#[derive(Clone, Copy, Debug)]
pub struct GainSmoother {
    down: f32,
    up: f32,
    pub state: f32,
}

impl GainSmoother {
    /// `down_ms`: time constant when gain decreases (attack), `up_ms`: when it rises (release).
    pub fn new(sample_rate: f32, down_ms: f32, up_ms: f32) -> Self {
        Self { down: time_coef(down_ms, sample_rate), up: time_coef(up_ms, sample_rate), state: 0.0 }
    }
    pub fn set_times(&mut self, sample_rate: f32, down_ms: f32, up_ms: f32) {
        self.down = time_coef(down_ms, sample_rate);
        self.up = time_coef(up_ms, sample_rate);
    }
    #[inline(always)]
    pub fn tick(&mut self, target_db: f32) -> f32 {
        let c = if target_db < self.state { self.down } else { self.up };
        self.state = c * self.state + (1.0 - c) * target_db;
        self.state
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rms_of_sine() {
        let mut e = Envelope::new(48_000.0, 50.0, 50.0, Detector::Rms);
        let mut v = 0.0;
        for i in 0..48_000 {
            v = e.tick((2.0 * std::f32::consts::PI * 1000.0 * i as f32 / 48_000.0).sin());
        }
        assert!((v - std::f32::consts::FRAC_1_SQRT_2).abs() < 0.02, "{v}");
    }

    #[test]
    fn attack_time_constant() {
        // After one time constant a step reaches 1 - 1/e ≈ 63 %.
        let mut e = Envelope::new(48_000.0, 10.0, 100.0, Detector::Peak);
        let mut v = 0.0;
        for _ in 0..480 {
            v = e.tick(1.0);
        }
        assert!((v - 0.632).abs() < 0.01, "{v}");
    }
}
