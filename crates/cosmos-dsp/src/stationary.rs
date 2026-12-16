//! STFT stationary-component suppressor ("ambience suppression"), `docs/DSP_MATHEMATICS.md §13`.
//!
//! Per channel and per STFT bin, a slowly rising / quickly falling floor tracker estimates the
//! *stationary* part of the spectrum (ambience, rain, wind, engine hum, crowd). Bins whose
//! short-term power stays near that floor are attenuated by up to `depth_db`; bins that rise
//! well above it (onsets: steps, scuffs, clicks, reload sounds) pass at unity gain. Gains are
//! real and ≥ the depth floor, so transient phase/ITD and inter-channel levels are untouched.
//!
//! This is spectral subtraction in its mildest form (bounded Wiener-like gain with smoothing).
//! It does not identify footsteps; it favours non-stationary over stationary energy, which is
//! what reduces *simultaneous* masking of quiet transients by steady background sound.
//!
//! Real-time: all buffers allocated in `new`; FFT N = 256, hop 64 (sqrt-Hann WOLA, perfect
//! reconstruction at unity gain); fixed latency of [`LATENCY`] samples.

use std::sync::Arc;

use realfft::num_complex::Complex;
use realfft::{ComplexToReal, RealFftPlanner, RealToComplex};
use serde::{Deserialize, Serialize};

use crate::buffer::PlanarBuffer;
use crate::footstep::{FootstepDetector, FootstepParams};

pub const N: usize = 256;
pub const HOP: usize = 64;
pub const BINS: usize = N / 2 + 1;
/// Sub-windows of the minimum-statistics floor tracker.
const SUB: usize = 6;
/// Absolute floor (bin power of white noise at about −100 dBFS): digital silence must not pull
/// the estimate to zero.
const ABS_MIN: f32 = 1e-8;
/// Ratio mean/minimum of the slow power estimate for stationary noise (calibrated in tests).
const FLOOR_BIAS: f32 = 2.0;
/// Algorithmic delay in samples (independent of sample rate).
pub const LATENCY: usize = N;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StationaryParams {
    pub enabled: bool,
    /// Maximum attenuation of stationary bins (dB, 0…12).
    pub depth_db: f32,
    /// Frequency range processed (outside: unity gain).
    pub lo_hz: f32,
    pub hi_hz: f32,
    /// Minimum-statistics window (s): sounds that persist longer than this count as stationary.
    pub floor_window_s: f32,
    /// Sensitivity (dB): scales the estimated SNR before the Wiener gain. Positive values keep
    /// more of low-SNR onsets (and more background); 0 = plain Wiener law.
    pub sensitivity_db: f32,
    /// Gain re-close time after an onset (ms).
    pub release_ms: f32,
    /// Channel link 0…1: 1 computes one gain per bin from the channel-summed spectrum and
    /// applies it to every channel, so inter-channel ratios (the game's panning) are kept.
    pub link: f32,
}

impl Default for StationaryParams {
    fn default() -> Self {
        Self { enabled: false, depth_db: 0.0, lo_hz: 300.0, hi_hz: 14_000.0, floor_window_s: 1.5, sensitivity_db: 0.0, release_ms: 90.0, link: 0.0 }
    }
}

struct Chan {
    inbuf: [f32; N],
    acc: [f32; N],
    outq: [f32; HOP],
    p_fast: [f32; BINS],
    p_slow: [f32; BINS],
    floor: [f32; BINS],
    cur_min: [f32; BINS],
    sub_min: [[f32; BINS]; SUB],
    gain: [f32; BINS],
}

impl Chan {
    fn new() -> Box<Self> {
        Box::new(Self { inbuf: [0.0; N], acc: [0.0; N], outq: [0.0; HOP], p_fast: [0.0; BINS], p_slow: [0.0; BINS], floor: [ABS_MIN; BINS], cur_min: [f32::MAX; BINS], sub_min: [[f32::MAX; BINS]; SUB], gain: [1.0; BINS] })
    }
}

pub struct StationarySuppressor {
    fs: f32,
    p: StationaryParams,
    ch: Vec<Box<Chan>>,
    /// per-channel spectra of the current frame
    specs: Vec<Vec<Complex<f32>>>,
    footstep: FootstepDetector,
    weights: [f32; 8],
    fft: Arc<dyn RealToComplex<f32>>,
    ifft: Arc<dyn ComplexToReal<f32>>,
    win: [f32; N],
    time: Vec<f32>,
    scratch_f: Vec<Complex<f32>>,
    scratch_i: Vec<Complex<f32>>,
    pos: usize,
    depth_cur: f32,
    // per-frame coefficients
    a_fast: f32,
    a_slow: f32,
    sub_len: usize,
    sub_count: usize,
    sub_idx: usize,
    rel: f32,
    a_depth: f32,
    snr_scale: f32,
    k_lo: usize,
    k_hi: usize,
    /// average attenuation applied in the last frame (dB, ≤ 0), for meters
    pub meter_db: f32,
}

impl StationarySuppressor {
    pub fn new(fs: f32, channels: usize, p: StationaryParams) -> Self {
        let mut planner = RealFftPlanner::<f32>::new();
        let fft = planner.plan_fft_forward(N);
        let ifft = planner.plan_fft_inverse(N);
        let mut win = [0.0; N];
        for (i, w) in win.iter_mut().enumerate() {
            *w = (0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / N as f32).cos()).sqrt();
        }
        let mut s = Self {
            fs,
            p,
            ch: (0..channels).map(|_| Chan::new()).collect(),
            specs: (0..channels).map(|_| vec![Complex::new(0.0, 0.0); BINS]).collect(),
            footstep: FootstepDetector::new(fs, FootstepParams::default()),
            weights: [1.0; 8],
            time: fft.make_input_vec(),
            scratch_f: fft.make_scratch_vec(),
            scratch_i: ifft.make_scratch_vec(),
            fft,
            ifft,
            win,
            pos: 0,
            depth_cur: 0.0,
            a_fast: 0.0,
            a_slow: 0.0,
            sub_len: 1,
            sub_count: 0,
            sub_idx: 0,
            rel: 0.0,
            a_depth: 0.0,
            snr_scale: 1.0,
            k_lo: 0,
            k_hi: 0,
            meter_db: 0.0,
        };
        s.set_params(p);
        s
    }

    pub fn latency(&self) -> usize {
        LATENCY
    }

    pub fn params(&self) -> &StationaryParams {
        &self.p
    }

    /// Allocation-free.
    pub fn set_params(&mut self, p: StationaryParams) {
        self.p = p;
        let frame_rate = self.fs / HOP as f32;
        let coef = |tau_s: f32| 1.0 - (-1.0 / (tau_s * frame_rate)).exp();
        self.a_fast = coef(0.004);
        self.a_slow = coef(0.040);
        self.sub_len = ((p.floor_window_s.clamp(0.3, 10.0) * frame_rate) / SUB as f32).round().max(1.0) as usize;
        self.rel = (-1.0 / (p.release_ms.max(1.0) * 0.001 * frame_rate)).exp();
        self.a_depth = coef(0.05);
        self.snr_scale = 10f32.powf(p.sensitivity_db.clamp(-10.0, 20.0) / 10.0);
        let bin = |f: f32| ((f * N as f32 / self.fs).round() as usize).min(BINS - 1);
        self.k_lo = bin(p.lo_hz.max(0.0));
        self.k_hi = bin(p.hi_hz.min(self.fs * 0.5)).max(self.k_lo);
    }

    /// Per-channel depth multiplier (e.g. 0 for LFE).
    fn bin(&self, f: f32) -> usize {
        ((f * N as f32 / self.fs).round() as usize).min(BINS - 1)
    }

    pub fn footstep(&self) -> &FootstepDetector {
        &self.footstep
    }

    pub fn set_footstep_params(&mut self, p: FootstepParams) {
        if p != *self.footstep.params() {
            self.footstep.set_params(p);
        }
    }

    pub fn set_weights(&mut self, w: &[f32]) {
        for (d, s) in self.weights.iter_mut().zip(w) {
            *d = s.clamp(0.0, 1.5);
        }
    }

    pub fn reset(&mut self) {
        for c in self.ch.iter_mut() {
            **c = *Chan::new();
        }

        self.pos = 0;
        self.sub_count = 0;
        self.sub_idx = 0;
    }

    /// Process the buffer in place (any block size). Always runs (constant latency); at depth 0
    /// the output is the input delayed by [`LATENCY`] samples.
    pub fn process(&mut self, buf: &mut PlanarBuffer) {
        let frames = buf.frames();
        let nch = buf.channels().min(self.ch.len());
        let mut i = 0;
        while i < frames {
            let n = (HOP - self.pos).min(frames - i);
            if self.footstep.params().enabled {
                for c in 0..nch {
                    self.footstep.feed_low(c, &buf.ch(c)[i..i + n]);
                }
            }
            for c in 0..nch {
                let st = &mut self.ch[c];
                let x = &mut buf.ch_mut(c)[i..i + n];
                st.inbuf[N - HOP + self.pos..N - HOP + self.pos + n].copy_from_slice(x);
                x.copy_from_slice(&st.outq[self.pos..self.pos + n]);
            }
            self.pos += n;
            i += n;
            if self.pos == HOP {
                self.pos = 0;
                self.frame(nch);
            }
        }
    }

    /// Update one floor tracker (`st`) with power `pw` for every bin.
    fn track(st: &mut Chan, pw: &[f32; BINS], a_fast: f32, a_slow: f32) {
        for k in 0..BINS {
            st.p_fast[k] += a_fast * (pw[k] - st.p_fast[k]);
            st.p_slow[k] += a_slow * (pw[k] - st.p_slow[k]);
            let ps = st.p_slow[k].max(ABS_MIN);
            st.cur_min[k] = st.cur_min[k].min(ps);
            let mut m = st.cur_min[k];
            for j in 0..SUB {
                m = m.min(st.sub_min[j][k]);
            }
            st.floor[k] = m;
        }
    }

    /// Wiener-like ambience gain for one bin (smoothed in `g`).
    #[inline]
    fn amb_gain(st: &mut Chan, k: usize, depth: f32, snr_scale: f32, rel: f32) -> f32 {
        let (a, b) = (k.saturating_sub(1), (k + 1).min(BINS - 1));
        let pf = (st.p_fast[a] + st.p_fast[k] + st.p_fast[b]) / 3.0;
        let fl = (st.floor[a] + st.floor[k] + st.floor[b]) / 3.0;
        let gamma = pf / (fl * FLOOR_BIAS);
        let xi = (gamma - 1.0).max(0.0) * snr_scale;
        let g_floor = 10f32.powf(-depth / 20.0);
        let g_target = (xi / (1.0 + xi)).max(g_floor);
        let g = &mut st.gain[k];
        *g = if g_target > *g { g_target } else { g_target + rel * (*g - g_target) };
        *g
    }

    fn frame(&mut self, nch: usize) {
        let target = if self.p.enabled { self.p.depth_db.clamp(0.0, 12.0) } else { 0.0 };
        self.depth_cur += self.a_depth * (target - self.depth_cur);
        let active = self.depth_cur > 0.01;
        let link = self.p.link.clamp(0.0, 1.0);
        let fs_on = self.footstep.params().enabled;
        let scale = 1.0 / (2.0 * N as f32);
        let mut att_sum = 0.0f32;
        let mut att_n = 0usize;
        self.sub_count += 1;
        let end_sub = self.sub_count >= self.sub_len;
        if end_sub {
            self.sub_count = 0;
        }
        // ---- 1. analysis of every channel; linked (summed) power ----
        let mut chan_rise = [0.0f32; 8];
        let mut band_pw = [[0.0f32; 3]; 8];
        let mut snr = [[-60.0f32; BINS]; 8];
        let ms_scale = 4.0 / (N as f32 * N as f32);
        let edges = [self.bin(500.0), self.bin(1500.0), self.bin(4000.0), self.bin(8000.0)];
        let (klo, khi) = (self.bin(self.footstep.params().lo_hz), self.bin(self.footstep.params().hi_hz));
        for c in 0..nch {
            let st = &mut self.ch[c];
            for k in 0..N {
                self.time[k] = st.inbuf[k] * self.win[k];
            }
            let _ = self.fft.process_with_scratch(&mut self.time, &mut self.specs[c], &mut self.scratch_f);
            let mut pw = [0.0f32; BINS];
            for k in 0..BINS {
                pw[k] = self.specs[c][k].norm_sqr() + 1e-20;
            }
            Self::track(st, &pw, self.a_fast, self.a_slow);
            if end_sub {
                st.sub_min[self.sub_idx] = st.cur_min;
                st.cur_min = [f32::MAX; BINS];
            }
            if fs_on && c < 8 {
                for k in klo..=khi {
                    chan_rise[c] += (pw[k] - st.floor[k] * FLOOR_BIAS).max(0.0);
                }
                for b in 0..3 {
                    band_pw[c][b] = pw[edges[b]..edges[b + 1]].iter().sum::<f32>() * ms_scale;
                }
                for k in klo..=khi {
                    snr[c][k] = 10.0 * (pw[k] / (st.floor[k] * FLOOR_BIAS).max(1e-20)).log10();
                }
            }
        }
        // ---- 2. footstep detection (one gain for all of the step's channels) ----
        if fs_on {
            self.footstep.analyze(nch, &band_pw, &snr, &chan_rise);
        } else {
            self.footstep.analyze_idle();
        }
        // ---- 3. ambience gains: per channel, then linked as the per-bin maximum ----
        // The maximum keeps inter-channel ratios (one gain for all channels) and never lets a
        // loud stationary bed in one channel push down a cue in another: a bin is only
        // suppressed while it is stationary in every channel.
        let mut g_lk = [0.0f32; BINS];
        for c in 0..nch {
            let st = &mut self.ch[c];
            let depth = self.depth_cur * self.weights.get(c).copied().unwrap_or(1.0);
            for k in self.k_lo..=self.k_hi {
                st.gain[k] = if active && depth > 0.01 { Self::amb_gain(st, k, depth, self.snr_scale, self.rel) } else { 1.0 };
                g_lk[k] = g_lk[k].max(st.gain[k]);
            }
        }
        // ---- 4. apply, synthesis ----
        for c in 0..nch {
            let st = &mut self.ch[c];
            let spec = &mut self.specs[c];
            if active {
                for k in self.k_lo..=self.k_hi {
                    let g = link * g_lk[k] + (1.0 - link) * st.gain[k];
                    spec[k] *= g;
                    att_sum += g;
                    att_n += 1;
                }
            }
            if fs_on || self.footstep.active() {
                let (gs, go, w) = self.footstep.gains(c);
                for k in 0..BINS {
                    spec[k] *= go[k] + w * (gs[k] - go[k]);
                }
            }
            spec[0].im = 0.0;
            spec[BINS - 1].im = 0.0;
            let _ = self.ifft.process_with_scratch(spec, &mut self.time, &mut self.scratch_i);
            for k in 0..N {
                st.acc[k] += self.time[k] * self.win[k] * scale;
            }
            st.outq.copy_from_slice(&st.acc[..HOP]);
            st.acc.copy_within(HOP.., 0);
            st.acc[N - HOP..].fill(0.0);
            st.inbuf.copy_within(HOP.., 0);
        }
        if end_sub {
            self.sub_idx = (self.sub_idx + 1) % SUB;
        }
        self.meter_db = if att_n > 0 { 20.0 * (att_sum / att_n as f32).max(1e-6).log10() } else { 0.0 };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lcg(s: &mut u32) -> f32 {
        *s = s.wrapping_mul(1664525).wrapping_add(1013904223);
        (*s >> 8) as f32 / (1u32 << 24) as f32 * 2.0 - 1.0
    }

    #[test]
    fn unity_is_delayed_identity() {
        let mut s = StationarySuppressor::new(48_000.0, 2, StationaryParams::default());
        let mut seed = 1;
        let x: Vec<f32> = (0..4000).map(|_| lcg(&mut seed)).collect();
        let (mut a, mut b) = (Vec::new(), Vec::new());
        let mut buf = PlanarBuffer::new(2, 37);
        for chunk in x.chunks(37) {
            buf.set_frames(chunk.len());
            for (i, v) in chunk.iter().enumerate() {
                buf.set(0, i, *v);
                buf.set(1, i, -*v);
            }
            s.process(&mut buf);
            a.extend_from_slice(buf.ch(0));
            b.extend_from_slice(buf.ch(1));
        }
        for i in LATENCY..4000 {
            assert!((a[i] - x[i - LATENCY]).abs() < 1e-5, "{i}: {} vs {}", a[i], x[i - LATENCY]);
            assert!((b[i] + x[i - LATENCY]).abs() < 1e-5);
        }
    }

    /// Steady noise is attenuated by ≈ depth; a burst 15 dB above it keeps (almost) its level.
    #[test]
    fn attenuates_stationary_keeps_onsets() {
        let fs = 48_000.0;
        let p = StationaryParams { enabled: true, depth_db: 6.0, lo_hz: 0.0, hi_hz: 24_000.0, ..Default::default() };
        let mut s = StationarySuppressor::new(fs, 1, p);
        let mut seed = 9;
        let n = 4 * 48_000;
        let mut bed: Vec<f32> = (0..n).map(|_| 0.01 * lcg(&mut seed)).collect();
        let mut burst = vec![0.0f32; n];
        for i in (3 * 48_000)..(3 * 48_000 + 2400) {
            burst[i] = 0.06 * lcg(&mut seed);
        }
        // run bed alone and bed+burst (same bed) → burst contribution by difference
        let mut y0 = bed.clone();
        let mut y1: Vec<f32> = bed.iter().zip(&burst).map(|(a, b)| a + b).collect();
        let mut s2 = StationarySuppressor::new(fs, 1, p);
        let run = |s: &mut StationarySuppressor, y: &mut Vec<f32>| {
            let mut buf = PlanarBuffer::new(1, 256);
            for c in y.chunks_mut(256) {
                buf.set_frames(c.len());
                buf.ch_mut(0).copy_from_slice(c);
                s.process(&mut buf);
                c.copy_from_slice(buf.ch(0));
            }
        };
        run(&mut s, &mut y0);
        run(&mut s2, &mut y1);
        let e = |x: &[f32]| x.iter().map(|v| v * v).sum::<f32>();
        // high-pass both (processed range starts at 300 Hz): white noise is mostly above anyway
        let bed_in = e(&bed[2 * 48_000..3 * 48_000]);
        let bed_out = e(&y0[2 * 48_000 + LATENCY..3 * 48_000 + LATENCY]);
        let bed_db = 10.0 * (bed_out / bed_in).log10();
        let b0 = 3 * 48_000 + LATENCY;
        let diff: Vec<f32> = y1[b0..b0 + 2400].iter().zip(&y0[b0..b0 + 2400]).map(|(a, b)| a - b).collect();
        let burst_db = 10.0 * (e(&diff) / e(&burst[3 * 48_000..3 * 48_000 + 2400])).log10();
        eprintln!("bed {bed_db:.2} dB, burst {burst_db:.2} dB");
        assert!(bed_db < -5.5 && bed_db > -6.5, "bed {bed_db}");
        assert!(burst_db > -0.5, "burst {burst_db}");
        bed.clear();
    }
}
