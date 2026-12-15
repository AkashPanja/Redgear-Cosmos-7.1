//! RBJ-cookbook biquads in Transposed Direct Form II (f64 state).
//! See `docs/DSP_MATHEMATICS.md §1`.

use serde::{Deserialize, Serialize};

/// Biquad filter types.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FilterKind {
    Peak,
    LowShelf,
    HighShelf,
    LowPass,
    HighPass,
    AllPass,
}

/// Normalised biquad coefficients (a0 = 1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Coefs {
    pub b0: f64,
    pub b1: f64,
    pub b2: f64,
    pub a1: f64,
    pub a2: f64,
}

impl Coefs {
    pub const IDENTITY: Coefs = Coefs { b0: 1.0, b1: 0.0, b2: 0.0, a1: 0.0, a2: 0.0 };

    /// Design a filter. Parameters are clamped to safe ranges:
    /// `freq ∈ [10, 0.45 fs]`, `q ∈ [0.1, 18]`, `gain_db ∈ [-24, 18]`.
    pub fn design(kind: FilterKind, sample_rate: f64, freq: f64, q: f64, gain_db: f64) -> Coefs {
        let f = freq.clamp(10.0, 0.45 * sample_rate);
        let q = q.clamp(0.1, 18.0);
        let g = gain_db.clamp(-24.0, 18.0);
        let a = 10f64.powf(g / 40.0);
        let w0 = 2.0 * std::f64::consts::PI * f / sample_rate;
        let (sw, cw) = w0.sin_cos();
        let alpha = sw / (2.0 * q);
        let sa = 2.0 * a.sqrt() * alpha;
        let (b0, b1, b2, a0, a1, a2) = match kind {
            FilterKind::Peak => (1.0 + alpha * a, -2.0 * cw, 1.0 - alpha * a, 1.0 + alpha / a, -2.0 * cw, 1.0 - alpha / a),
            FilterKind::LowShelf => (
                a * ((a + 1.0) - (a - 1.0) * cw + sa),
                2.0 * a * ((a - 1.0) - (a + 1.0) * cw),
                a * ((a + 1.0) - (a - 1.0) * cw - sa),
                (a + 1.0) + (a - 1.0) * cw + sa,
                -2.0 * ((a - 1.0) + (a + 1.0) * cw),
                (a + 1.0) + (a - 1.0) * cw - sa,
            ),
            FilterKind::HighShelf => (
                a * ((a + 1.0) + (a - 1.0) * cw + sa),
                -2.0 * a * ((a - 1.0) + (a + 1.0) * cw),
                a * ((a + 1.0) + (a - 1.0) * cw - sa),
                (a + 1.0) - (a - 1.0) * cw + sa,
                2.0 * ((a - 1.0) - (a + 1.0) * cw),
                (a + 1.0) - (a - 1.0) * cw - sa,
            ),
            FilterKind::LowPass => ((1.0 - cw) / 2.0, 1.0 - cw, (1.0 - cw) / 2.0, 1.0 + alpha, -2.0 * cw, 1.0 - alpha),
            FilterKind::HighPass => ((1.0 + cw) / 2.0, -(1.0 + cw), (1.0 + cw) / 2.0, 1.0 + alpha, -2.0 * cw, 1.0 - alpha),
            FilterKind::AllPass => (1.0 - alpha, -2.0 * cw, 1.0 + alpha, 1.0 + alpha, -2.0 * cw, 1.0 - alpha),
        };
        Coefs { b0: b0 / a0, b1: b1 / a0, b2: b2 / a0, a1: a1 / a0, a2: a2 / a0 }
    }

    /// Complex response at frequency `freq` → (magnitude in dB, phase in radians).
    pub fn response(&self, sample_rate: f64, freq: f64) -> (f64, f64) {
        let w = 2.0 * std::f64::consts::PI * freq / sample_rate;
        // z^-1 = e^{-jw}
        let (s1, c1) = (-w).sin_cos();
        let (s2, c2) = (-2.0 * w).sin_cos();
        let nr = self.b0 + self.b1 * c1 + self.b2 * c2;
        let ni = self.b1 * s1 + self.b2 * s2;
        let dr = 1.0 + self.a1 * c1 + self.a2 * c2;
        let di = self.a1 * s1 + self.a2 * s2;
        let num = (nr * nr + ni * ni).sqrt();
        let den = (dr * dr + di * di).sqrt();
        (20.0 * (num / den).max(1e-12).log10(), ni.atan2(nr) - di.atan2(dr))
    }

    /// True if both poles are strictly inside the unit circle (Jury criterion for 2nd order).
    pub fn is_stable(&self) -> bool {
        self.a2.abs() < 1.0 && self.a1.abs() < 1.0 + self.a2
    }
}

/// One biquad section with TDF-II state.
#[derive(Clone, Copy, Debug)]
pub struct Biquad {
    pub c: Coefs,
    z1: f64,
    z2: f64,
}

impl Default for Biquad {
    fn default() -> Self {
        Self { c: Coefs::IDENTITY, z1: 0.0, z2: 0.0 }
    }
}

impl Biquad {
    pub fn new(c: Coefs) -> Self {
        Self { c, z1: 0.0, z2: 0.0 }
    }

    /// Replace coefficients, keeping state (TDF-II tolerates this well).
    #[inline]
    pub fn set(&mut self, c: Coefs) {
        self.c = c;
    }

    pub fn reset(&mut self) {
        self.z1 = 0.0;
        self.z2 = 0.0;
    }

    #[inline(always)]
    pub fn tick(&mut self, x: f32) -> f32 {
        let x = x as f64;
        let c = &self.c;
        let y = c.b0 * x + self.z1;
        self.z1 = crate::util::flush(c.b1 * x - c.a1 * y + self.z2);
        self.z2 = crate::util::flush(c.b2 * x - c.a2 * y);
        y as f32
    }

    pub fn process(&mut self, buf: &mut [f32]) {
        for s in buf.iter_mut() {
            *s = self.tick(*s);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const FS: f64 = 48_000.0;

    #[test]
    fn peak_gain_at_center() {
        let c = Coefs::design(FilterKind::Peak, FS, 1000.0, 1.0, 6.0);
        let (db, _) = c.response(FS, 1000.0);
        assert!((db - 6.0).abs() < 0.01, "{db}");
        let (db_far, _) = c.response(FS, 50.0);
        assert!(db_far.abs() < 0.1);
    }

    #[test]
    fn shelves() {
        let ls = Coefs::design(FilterKind::LowShelf, FS, 200.0, 0.707, -6.0);
        assert!((ls.response(FS, 20.0).0 + 6.0).abs() < 0.2);
        assert!(ls.response(FS, 10_000.0).0.abs() < 0.1);
        let hs = Coefs::design(FilterKind::HighShelf, FS, 4000.0, 0.707, 4.0);
        assert!((hs.response(FS, 18_000.0).0 - 4.0).abs() < 0.3);
        assert!(hs.response(FS, 100.0).0.abs() < 0.1);
    }

    #[test]
    fn lowpass_minus3db() {
        let c = Coefs::design(FilterKind::LowPass, FS, 1000.0, std::f64::consts::FRAC_1_SQRT_2, 0.0);
        assert!((c.response(FS, 1000.0).0 + 3.0103).abs() < 0.05);
    }

    #[test]
    fn allpass_flat() {
        let c = Coefs::design(FilterKind::AllPass, FS, 1000.0, 0.7, 0.0);
        for f in [50.0, 500.0, 1000.0, 5000.0, 15000.0] {
            assert!(c.response(FS, f).0.abs() < 1e-6);
        }
    }

    #[test]
    fn all_designs_stable_over_range() {
        for kind in [FilterKind::Peak, FilterKind::LowShelf, FilterKind::HighShelf, FilterKind::LowPass, FilterKind::HighPass, FilterKind::AllPass] {
            for f in [10.0, 31.0, 100.0, 1000.0, 10_000.0, 21_000.0, 30_000.0] {
                for q in [0.1, 0.5, 0.707, 4.0, 18.0] {
                    for g in [-24.0, -6.0, 0.0, 12.0, 18.0] {
                        assert!(Coefs::design(kind, FS, f, q, g).is_stable(), "{kind:?} {f} {q} {g}");
                    }
                }
            }
        }
    }

    #[test]
    fn time_domain_matches_response() {
        // Steady-state amplitude of a sinusoid through a peak filter equals |H|.
        let c = Coefs::design(FilterKind::Peak, FS, 2000.0, 2.0, 9.0);
        let mut bq = Biquad::new(c);
        let n = 48_000;
        let mut peak = 0.0f32;
        for i in 0..n {
            let x = (2.0 * std::f64::consts::PI * 2000.0 * i as f64 / FS).sin() as f32;
            let y = bq.tick(x);
            if i > n / 2 {
                peak = peak.max(y.abs());
            }
        }
        assert!((20.0 * (peak as f64).log10() - 9.0).abs() < 0.05);
    }
}
