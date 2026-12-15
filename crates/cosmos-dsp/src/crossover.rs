//! Linkwitz–Riley 4th-order crossovers (`docs/DSP_MATHEMATICS.md §2`).

use crate::biquad::{Biquad, Coefs, FilterKind};

const BW_Q: f64 = std::f64::consts::FRAC_1_SQRT_2;

/// 2-way LR4 split: `low + high` is a 2nd-order all-pass (flat magnitude).
#[derive(Clone, Debug)]
pub struct Lr4 {
    lp: [Biquad; 2],
    hp: [Biquad; 2],
}

impl Lr4 {
    pub fn new(sample_rate: f32, fc: f32) -> Self {
        let lp = Coefs::design(FilterKind::LowPass, sample_rate as f64, fc as f64, BW_Q, 0.0);
        let hp = Coefs::design(FilterKind::HighPass, sample_rate as f64, fc as f64, BW_Q, 0.0);
        Self { lp: [Biquad::new(lp); 2], hp: [Biquad::new(hp); 2] }
    }

    pub fn set_freq(&mut self, sample_rate: f32, fc: f32) {
        let lp = Coefs::design(FilterKind::LowPass, sample_rate as f64, fc as f64, BW_Q, 0.0);
        let hp = Coefs::design(FilterKind::HighPass, sample_rate as f64, fc as f64, BW_Q, 0.0);
        for b in &mut self.lp {
            b.set(lp);
        }
        for b in &mut self.hp {
            b.set(hp);
        }
    }

    pub fn reset(&mut self) {
        self.lp.iter_mut().chain(self.hp.iter_mut()).for_each(|b| b.reset());
    }

    /// Returns (low, high).
    #[inline(always)]
    pub fn tick(&mut self, x: f32) -> (f32, f32) {
        let l0 = self.lp[0].tick(x);
        let l = self.lp[1].tick(l0);
        let h0 = self.hp[0].tick(x);
        let h = self.hp[1].tick(h0);
        (l, h)
    }
}

/// 3-band LR4 split with all-pass phase compensation of the low band.
#[derive(Clone, Debug)]
pub struct ThreeBand {
    x1: Lr4,
    x2: Lr4,
    ap_low: Biquad,
}

impl ThreeBand {
    pub fn new(sample_rate: f32, f1: f32, f2: f32) -> Self {
        let mut s = Self { x1: Lr4::new(sample_rate, f1), x2: Lr4::new(sample_rate, f2), ap_low: Biquad::default() };
        s.set_freqs(sample_rate, f1, f2);
        s
    }

    pub fn set_freqs(&mut self, sample_rate: f32, f1: f32, f2: f32) {
        let f2 = f2.max(f1 * 1.5);
        self.x1.set_freq(sample_rate, f1);
        self.x2.set_freq(sample_rate, f2);
        self.ap_low.set(Coefs::design(FilterKind::AllPass, sample_rate as f64, f2 as f64, BW_Q, 0.0));
    }

    pub fn reset(&mut self) {
        self.x1.reset();
        self.x2.reset();
        self.ap_low.reset();
    }

    /// Returns `[low, mid, high]`; their sum is an all-pass of the input.
    #[inline(always)]
    pub fn tick(&mut self, x: f32) -> [f32; 3] {
        let (lo, rest) = self.x1.tick(x);
        let (mid, high) = self.x2.tick(rest);
        [self.ap_low.tick(lo), mid, high]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone_gain(f: f32, mut sys: impl FnMut(f32) -> f32) -> f32 {
        let fs = 48_000.0;
        let n = 48_000;
        // RMS ratio (a sampled peak under-reads high-frequency tones).
        let (mut ein, mut eout) = (0.0f64, 0.0f64);
        for i in 0..n {
            let x = (2.0 * std::f32::consts::PI * f * i as f32 / fs).sin();
            let y = sys(x);
            if i > n / 2 {
                ein += (x * x) as f64;
                eout += (y * y) as f64;
            }
        }
        (10.0 * (eout / ein).log10()) as f32
    }

    #[test]
    fn three_band_sum_is_flat() {
        for f in [40.0, 200.0, 250.0, 800.0, 2000.0, 2500.0, 8000.0, 16000.0] {
            let mut tb = ThreeBand::new(48_000.0, 250.0, 2500.0);
            let g = tone_gain(f, |x| tb.tick(x).iter().sum());
            assert!(g.abs() < 0.05, "f={f} g={g}");
        }
    }

    #[test]
    fn lr4_crossover_point_is_minus6() {
        let mut x = Lr4::new(48_000.0, 1000.0);
        let g = tone_gain(1000.0, |s| x.tick(s).0);
        assert!((g + 6.02).abs() < 0.1, "{g}");
    }

    #[test]
    fn bands_separate() {
        let mut tb = ThreeBand::new(48_000.0, 250.0, 2500.0);
        let g = tone_gain(8000.0, |x| tb.tick(x)[0]);
        assert!(g < -40.0, "{g}");
    }
}
