//! Multichannel parametric EQ (`docs/DSP_MATHEMATICS.md §9`).

use serde::{Deserialize, Serialize};

use crate::biquad::{Biquad, Coefs, FilterKind};
use crate::util::db_to_lin;
use crate::{PlanarBuffer, MAX_CHANNELS};

/// Maximum EQ bands (requirement: ≥ 10).
pub const MAX_BANDS: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct EqBand {
    pub enabled: bool,
    pub kind: FilterKind,
    pub freq: f32,
    pub q: f32,
    pub gain_db: f32,
}

impl EqBand {
    pub fn peak(freq: f32, q: f32, gain_db: f32) -> Self {
        Self { enabled: true, kind: FilterKind::Peak, freq, q, gain_db }
    }
    pub fn coefs(&self, sample_rate: f32) -> Coefs {
        if !self.enabled {
            return Coefs::IDENTITY;
        }
        Coefs::design(self.kind, sample_rate as f64, self.freq as f64, self.q as f64, self.gain_db as f64)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EqParams {
    pub enabled: bool,
    pub preamp_db: f32,
    pub bands: Vec<EqBand>,
}

impl Default for EqParams {
    /// 10 bands at ISO octave centres, all flat.
    fn default() -> Self {
        let freqs = [31.0, 62.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0];
        let mut bands: Vec<EqBand> = freqs.iter().map(|&f| EqBand::peak(f, 1.0, 0.0)).collect();
        bands[0].kind = FilterKind::LowShelf;
        bands[0].q = 0.707;
        bands[9].kind = FilterKind::HighShelf;
        bands[9].q = 0.707;
        Self { enabled: true, preamp_db: 0.0, bands }
    }
}

impl EqParams {
    /// Total magnitude response (dB) at `freq`, including pre-amp.
    pub fn response_db(&self, sample_rate: f32, freq: f32) -> f32 {
        let mut db = self.preamp_db as f64;
        for b in self.bands.iter().take(MAX_BANDS) {
            if b.enabled {
                db += b.coefs(sample_rate).response(sample_rate as f64, freq as f64).0;
            }
        }
        db as f32
    }

    /// Suggested pre-amp so the curve never exceeds 0 dB (1/24-octave scan 20 Hz–20 kHz).
    pub fn auto_preamp_db(&self, sample_rate: f32) -> f32 {
        let mut p = self.clone();
        p.preamp_db = 0.0;
        let mut max = f32::MIN;
        let mut f = 20.0f32;
        while f <= 20_000.0 {
            max = max.max(p.response_db(sample_rate, f));
            f *= 2f32.powf(1.0 / 24.0);
        }
        -max.max(0.0)
    }
}

/// Real-time EQ processor; coefficients are recomputed only in `set_params`.
#[derive(Clone, Debug)]
pub struct ParametricEq {
    sample_rate: f32,
    enabled: bool,
    preamp: f32,
    nbands: usize,
    coefs: [Coefs; MAX_BANDS],
    state: [[Biquad; MAX_BANDS]; MAX_CHANNELS],
}

impl ParametricEq {
    pub fn new(sample_rate: f32, params: &EqParams) -> Self {
        let mut s = Self {
            sample_rate,
            enabled: true,
            preamp: 1.0,
            nbands: 0,
            coefs: [Coefs::IDENTITY; MAX_BANDS],
            state: [[Biquad::default(); MAX_BANDS]; MAX_CHANNELS],
        };
        s.set_params(params);
        s
    }

    /// Update from parameters. Allocation-free; safe to call between audio blocks.
    pub fn set_params(&mut self, p: &EqParams) {
        self.enabled = p.enabled;
        self.preamp = db_to_lin(p.preamp_db);
        self.nbands = p.bands.len().min(MAX_BANDS);
        for (i, b) in p.bands.iter().take(MAX_BANDS).enumerate() {
            self.coefs[i] = b.coefs(self.sample_rate);
        }
        for ch in &mut self.state {
            for (i, bq) in ch.iter_mut().enumerate().take(self.nbands) {
                bq.set(self.coefs[i]);
            }
        }
    }

    pub fn process(&mut self, buf: &mut PlanarBuffer) {
        if !self.enabled {
            return;
        }
        let nch = buf.channels().min(MAX_CHANNELS);
        for c in 0..nch {
            let st = &mut self.state[c];
            let nb = self.nbands;
            for x in buf.ch_mut(c).iter_mut() {
                let mut v = *x * self.preamp;
                for bq in st.iter_mut().take(nb) {
                    if bq.c != Coefs::IDENTITY {
                        v = bq.tick(v);
                    }
                }
                *x = v;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn default_is_flat_and_has_10_bands() {
        let p = EqParams::default();
        assert!(p.bands.len() >= 10);
        for f in [20.0, 100.0, 1000.0, 10_000.0] {
            assert!(p.response_db(48_000.0, f).abs() < 1e-3);
        }
    }

    #[test]
    fn auto_preamp_prevents_boost() {
        let mut p = EqParams::default();
        p.bands[6].gain_db = 6.0;
        let pre = p.auto_preamp_db(48_000.0);
        assert!((pre + 6.0).abs() < 0.1, "{pre}");
    }

    #[test]
    fn processing_matches_response() {
        let mut p = EqParams::default();
        p.bands[5].gain_db = -9.0; // 1 kHz
        let mut eq = ParametricEq::new(48_000.0, &p);
        let mut buf = PlanarBuffer::new(1, 48_000);
        for i in 0..48_000 {
            buf.set(0, i, (2.0 * std::f32::consts::PI * 1000.0 * i as f32 / 48_000.0).sin());
        }
        eq.process(&mut buf);
        let peak = buf.ch(0)[24_000..].iter().fold(0.0f32, |a, x| a.max(x.abs()));
        let expect = p.response_db(48_000.0, 1000.0);
        assert!((crate::util::lin_to_db(peak) - expect).abs() < 0.05);
    }
}
