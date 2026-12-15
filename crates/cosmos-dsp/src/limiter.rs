//! Linked look-ahead peak limiter (`docs/DSP_MATHEMATICS.md §6`).

use crate::util::{db_to_lin, time_coef};
use crate::{PlanarBuffer, MAX_CHANNELS};

#[derive(Clone, Debug)]
pub struct Limiter {
    pub enabled: bool,
    ceiling: f32,
    lookahead: usize,
    // delay lines (per channel ring of `lookahead+1`)
    delay: Vec<f32>,
    // sliding-min deque over required gains: (index, value)
    dq_idx: Vec<u64>,
    dq_val: Vec<f32>,
    dq_head: usize,
    dq_len: usize,
    pos: u64,
    gain: f32,
    att: f32,
    rel: f32,
    /// Smallest gain applied in the last block (for metering, linear).
    pub min_gain: f32,
}

impl Limiter {
    /// `ceiling_db`: output ceiling (e.g. -1 dBFS). `lookahead_ms` ~1.5 ms.
    pub fn new(sample_rate: f32, ceiling_db: f32, lookahead_ms: f32, release_ms: f32) -> Self {
        let lookahead = ((lookahead_ms * 0.001 * sample_rate).round() as usize).max(1);
        Self {
            enabled: true,
            ceiling: db_to_lin(ceiling_db),
            lookahead,
            delay: vec![0.0; MAX_CHANNELS * lookahead],
            dq_idx: vec![0; lookahead + 2],
            dq_val: vec![1.0; lookahead + 2],
            dq_head: 0,
            dq_len: 0,
            pos: 0,
            gain: 1.0,
            att: time_coef(lookahead_ms / 5.0, sample_rate),
            rel: time_coef(release_ms, sample_rate),
            min_gain: 1.0,
        }
    }

    pub fn latency(&self) -> usize {
        self.lookahead
    }

    pub fn set_ceiling_db(&mut self, db: f32) {
        self.ceiling = db_to_lin(db);
    }

    fn dq_push(&mut self, idx: u64, v: f32) {
        let cap = self.dq_idx.len();
        // pop from back while back >= v
        while self.dq_len > 0 {
            let back = (self.dq_head + self.dq_len - 1) % cap;
            if self.dq_val[back] >= v {
                self.dq_len -= 1;
            } else {
                break;
            }
        }
        let slot = (self.dq_head + self.dq_len) % cap;
        self.dq_idx[slot] = idx;
        self.dq_val[slot] = v;
        self.dq_len += 1;
    }

    fn dq_min(&mut self, oldest_valid: u64) -> f32 {
        let cap = self.dq_idx.len();
        while self.dq_len > 0 && self.dq_idx[self.dq_head] < oldest_valid {
            self.dq_head = (self.dq_head + 1) % cap;
            self.dq_len -= 1;
        }
        if self.dq_len == 0 {
            1.0
        } else {
            self.dq_val[self.dq_head]
        }
    }

    pub fn process(&mut self, buf: &mut PlanarBuffer) {
        let nch = buf.channels().min(MAX_CHANNELS);
        let cap = self.lookahead;
        self.min_gain = 1.0;
        for i in 0..buf.frames() {
            // required gain from the newest sample (linked over channels)
            let mut peak = 0.0f32;
            for c in 0..nch {
                peak = peak.max(buf.get(c, i).abs());
            }
            let req = if self.enabled && peak > self.ceiling { self.ceiling / peak } else { 1.0 };
            let n = self.pos;
            self.dq_push(n, req);
            let target = self.dq_min(n.saturating_sub(self.lookahead as u64));
            let c = if target < self.gain { self.att } else { self.rel };
            self.gain = c * self.gain + (1.0 - c) * target;
            let g = self.gain;
            let slot = (self.pos as usize) % cap;
            for ch in 0..nch {
                let line = &mut self.delay[ch * cap..(ch + 1) * cap];
                let x = buf.get(ch, i);
                let delayed = line[slot]; // written `lookahead` ticks ago
                line[slot] = x;
                let mut y = delayed * g;
                if self.enabled {
                    y = y.clamp(-self.ceiling, self.ceiling); // safety
                }
                buf.set(ch, i, y);
            }
            self.min_gain = self.min_gain.min(g);
            self.pos += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn never_exceeds_ceiling_and_delays() {
        let fs = 48_000.0;
        let mut lim = Limiter::new(fs, -1.0, 1.5, 50.0);
        let ceiling = db_to_lin(-1.0);
        let mut buf = PlanarBuffer::new(2, 1024);
        let mut over = 0usize;
        for blk in 0..20 {
            for i in 0..1024 {
                let n = blk * 1024 + i;
                let s = (2.0 * std::f32::consts::PI * 100.0 * n as f32 / fs).sin() * if n % 9000 < 500 { 3.0 } else { 0.3 };
                buf.set(0, i, s);
                buf.set(1, i, -s);
            }
            lim.process(&mut buf);
            for c in 0..2 {
                over += buf.ch(c).iter().filter(|x| x.abs() > ceiling + 1e-6).count();
            }
        }
        assert_eq!(over, 0);
    }

    #[test]
    fn transparent_below_ceiling() {
        let mut lim = Limiter::new(48_000.0, -1.0, 1.5, 50.0);
        let d = lim.latency();
        let mut buf = PlanarBuffer::new(1, 256);
        for i in 0..256 {
            buf.set(0, i, if i == 10 { 0.5 } else { 0.0 });
        }
        lim.process(&mut buf);
        assert!((buf.get(0, 10 + d) - 0.5).abs() < 1e-6);
    }
}
