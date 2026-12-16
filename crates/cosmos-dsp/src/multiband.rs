//! 3-band multichannel dynamics: per-band linked dynamics, per-band transient shaping and
//! low-band sidechain ducking (masking reduction). Building block of the gaming engine.

use serde::{Deserialize, Serialize};

use crate::crossover::ThreeBand;
use crate::ducker::{Ducker, DuckerParams};
use crate::dynamics::{DynamicsParams, LinkedDynamics};
use crate::transient::{TransientParams, TransientShaper};
use crate::util::db_to_lin;
use crate::{PlanarBuffer, MAX_CHANNELS};

pub const BANDS: usize = 3;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MultibandParams {
    pub enabled: bool,
    pub split_low_hz: f32,
    pub split_high_hz: f32,
    pub band_gain_db: [f32; BANDS],
    pub dynamics: [DynamicsParams; BANDS],
    pub transient: [TransientParams; BANDS],
    /// Duck the LOW band using the linked LOW-band level as key (masking reduction).
    pub low_duck: DuckerParams,
    /// Transient shaping keyed by the loudest channel and applied equally to all channels
    /// (keeps the game's panning); `false` = per-channel shaping (legacy).
    pub transient_linked: bool,
}

impl Default for MultibandParams {
    fn default() -> Self {
        Self {
            enabled: false,
            split_low_hz: 250.0,
            split_high_hz: 2000.0,
            band_gain_db: [0.0; BANDS],
            dynamics: [DynamicsParams::default(); BANDS],
            transient: [TransientParams::default(); BANDS],
            low_duck: DuckerParams::default(),
            transient_linked: false,
        }
    }
}

/// Metering snapshot (written each block, read by the engine).
#[derive(Clone, Copy, Debug, Default)]
pub struct MultibandMeters {
    pub band_gain_db: [[f32; MAX_CHANNELS]; BANDS],
    pub duck_db: f32,
}

pub struct Multiband {
    params: MultibandParams,
    sample_rate: f32,
    split: [ThreeBand; MAX_CHANNELS],
    bands: [PlanarBuffer; BANDS],
    dyn_: [LinkedDynamics; BANDS],
    trans: [[TransientShaper; MAX_CHANNELS]; BANDS],
    ducker: Ducker,
    pub meters: MultibandMeters,
}

impl Multiband {
    pub fn new(sample_rate: f32, channels: usize, max_block: usize, params: MultibandParams) -> Self {
        let split = ThreeBand::new(sample_rate, params.split_low_hz, params.split_high_hz);
        Self {
            sample_rate,
            split: [(); MAX_CHANNELS].map(|_| split.clone()),
            bands: [(); BANDS].map(|_| PlanarBuffer::new(channels, max_block)),
            dyn_: [0, 1, 2].map(|b| LinkedDynamics::new(sample_rate, params.dynamics[b])),
            trans: [(); BANDS].map(|_| [TransientShaper::new(sample_rate); MAX_CHANNELS]),
            ducker: Ducker::new(sample_rate, &params.low_duck),
            meters: MultibandMeters::default(),
            params,
        }
    }

    pub fn params(&self) -> &MultibandParams {
        &self.params
    }

    pub fn set_params(&mut self, p: MultibandParams) {
        if p.split_low_hz != self.params.split_low_hz || p.split_high_hz != self.params.split_high_hz {
            for s in &mut self.split {
                s.set_freqs(self.sample_rate, p.split_low_hz, p.split_high_hz);
            }
        }
        for b in 0..BANDS {
            self.dyn_[b].set_params(p.dynamics[b]);
        }
        self.ducker.set_params(&p.low_duck);
        self.params = p;
    }

    /// Process in place. `weights[c]` (0..1+) scales the dynamics/transient depth per channel
    /// (e.g. LFE 0, centre reduced). Band split always runs so toggling is click-free.
    pub fn process(&mut self, buf: &mut PlanarBuffer, weights: &[f32; MAX_CHANNELS]) {
        if !self.params.enabled {
            return;
        }
        let nch = buf.channels().min(MAX_CHANNELS);
        let n = buf.frames();
        for b in &mut self.bands {
            b.set_frames(n);
        }
        // 1. split
        for c in 0..nch {
            for i in 0..n {
                let [l, m, h] = self.split[c].tick(buf.get(c, i));
                self.bands[0].set(c, i, l);
                self.bands[1].set(c, i, m);
                self.bands[2].set(c, i, h);
            }
        }
        // 2. low-band ducking keyed by linked low-band level (max |x| over channels)
        let mut duck_db = 0.0;
        if self.params.low_duck.enabled {
            for i in 0..n {
                let mut key = 0.0f32;
                for c in 0..nch {
                    key = key.max(self.bands[0].get(c, i).abs());
                }
                duck_db = self.ducker.tick(key, &self.params.low_duck);
                let g = db_to_lin(duck_db);
                for c in 0..nch {
                    let v = self.bands[0].get(c, i) * g;
                    self.bands[0].set(c, i, v);
                }
            }
        }
        self.meters.duck_db = duck_db;
        // 3. per-band dynamics (linked) + transient shaping (per channel, weighted)
        for b in 0..BANDS {
            self.dyn_[b].process(&mut self.bands[b], weights);
            self.meters.band_gain_db[b] = self.dyn_[b].gain_db;
            let tp = self.params.transient[b];
            if tp.enabled && self.params.transient_linked {
                let sh = &mut self.trans[b][0];
                for i in 0..n {
                    let mut key = 0.0f32;
                    for c in 0..nch {
                        key = key.max(self.bands[b].get(c, i).abs());
                    }
                    let g = db_to_lin(sh.gain_db(key, &tp));
                    for c in 0..nch {
                        let v = self.bands[b].get(c, i) * g;
                        self.bands[b].set(c, i, v);
                    }
                }
            } else if tp.enabled {
                for c in 0..nch {
                    let w = weights[c];
                    let sh = &mut self.trans[b][c];
                    for x in self.bands[b].ch_mut(c).iter_mut() {
                        let g = sh.gain_db(*x, &tp) * w;
                        *x *= db_to_lin(g);
                    }
                }
            }
        }
        // 4. recombine with band gains
        let bg = self.params.band_gain_db.map(db_to_lin);
        for c in 0..nch {
            for i in 0..n {
                let v = self.bands[0].get(c, i) * bg[0] + self.bands[1].get(c, i) * bg[1] + self.bands[2].get(c, i) * bg[2];
                buf.set(c, i, v);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn neutral_settings_are_allpass() {
        let fs = 48_000.0;
        let mut p = MultibandParams::default();
        p.enabled = true;
        let mut mb = Multiband::new(fs, 2, 512, p);
        let mut energy_in = 0.0f64;
        let mut energy_out = 0.0f64;
        let mut buf = PlanarBuffer::new(2, 512);
        let mut seed = 1u32;
        for _ in 0..200 {
            for i in 0..512 {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                let x = (seed >> 8) as f32 / (1u32 << 24) as f32 - 0.5;
                buf.set(0, i, x);
                buf.set(1, i, x);
                energy_in += (x * x) as f64;
            }
            mb.process(&mut buf, &[1.0; MAX_CHANNELS]);
            energy_out += buf.ch(0).iter().map(|x| (x * x) as f64).sum::<f64>();
        }
        let ratio_db = 10.0 * (energy_out / energy_in).log10();
        assert!(ratio_db.abs() < 0.1, "{ratio_db}");
    }
}
