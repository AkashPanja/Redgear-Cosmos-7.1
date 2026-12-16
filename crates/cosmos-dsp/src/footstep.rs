//! Footstep detection and spatially-preserving enhancement (`docs/FOOTSTEPS.md`).
//!
//! Runs inside the STFT frame of [`crate::stationary::StationarySuppressor`] (N = 256,
//! hop 64 at 48 kHz → one analysis frame every 1.33 ms) and adds **no latency**:
//!
//! 1. *Band analysis* — per channel, five band levels: 40–150 and 150–500 Hz from time-domain
//!    filters (the STFT is too coarse there), 500–1500, 1500–4000 and 4000–8000 Hz from the
//!    STFT; each with a background tracker.
//! 2. *Transient detection* — per channel, weighted positive spectral flux against the maximum
//!    of the levels 4–8 hops ago (SuperFlux), compared with that channel's adaptive threshold
//!    (mean + k·deviation); the onset is the channel with the largest margin, peak-picked with a
//!    100 ms refractory period.
//! 3. *Candidate scoring* — plausibility from the band rises: contact/scuff energy present,
//!    not low-band only (kick, explosion), not top-band only (hi-hat, clicks), not very loud
//!    and broadband (gunfire). A decay check 150 ms later flags sustained sounds.
//! 4. *Temporal classification* — up to four tracks (walkers). An onset joins a track when its
//!    channel direction, band signature and timing fit; confidence grows with matched steps and
//!    decays when steps stop. Isolated impacts are capped at [`ISOLATED_CAP`].
//! 5. *Enhancement* — one real gain per bin, identical on **every channel that carries the
//!    detected step** (its inter-channel ratios, i.e. the game's panning of the step, are kept
//!    exactly): bins dominated by the step are raised by up to `strength_db · confidence`. The
//!    other channels (maskers in other directions) get only a small, equal dip while a
//!    confident step plays — spatial unmasking without moving anything.
//!
//! Real-time: no allocation after `new`, no locks; events go to a fixed ring for meters/tests.

use serde::{Deserialize, Serialize};

use crate::biquad::{Biquad, Coefs, FilterKind};
use crate::stationary::{BINS, HOP, N};

/// Highest confidence an impact gets without rhythm support.
pub const ISOLATED_CAP: f32 = 0.45;
const NB: usize = 5;
const TRACKS: usize = 4;
const EVENTS: usize = 256;
const HIST: usize = 8;
const FLUX_LAG: usize = 4;
/// Ring neighbours of each canonical 7.1 channel (FL FR FC LFE BL BR SL SR). Games pan a
/// point source between adjacent speakers, so a step's partner channel is one of these.
const NEIGHBOURS: [[usize; 2]; 8] = [[2, 6], [2, 7], [0, 1], [3, 3], [6, 5], [7, 4], [0, 4], [1, 5]];

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FootstepParams {
    pub enabled: bool,
    /// Detection sensitivity 0…1 (higher: lower thresholds, more detections).
    pub sensitivity: f32,
    /// Maximum boost of event-dominated bins at full confidence (dB, 0…12).
    pub strength_db: f32,
    /// Attenuation of the other bins while a confident footstep plays (dB, 0…6).
    pub dip_db: f32,
    /// Release of the enhancement after a step (ms).
    pub release_ms: f32,
    /// Enhanced frequency range (Hz).
    pub lo_hz: f32,
    pub hi_hz: f32,
}

impl Default for FootstepParams {
    fn default() -> Self {
        Self { enabled: false, sensitivity: 0.7, strength_db: 6.0, dip_db: 2.0, release_ms: 80.0, lo_hz: 400.0, hi_hz: 9000.0 }
    }
}

/// A detected onset (for meters, logs and evaluation).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FootstepEvent {
    /// Input sample index at which the decision was made (onset ≈ 2–4 hops earlier).
    pub decided_at: u64,
    /// Plausibility of the onset on its own (0…1).
    pub plausibility: f32,
    /// Footstep confidence at the onset (0…1): plausibility × rhythm/track support.
    pub confidence: f32,
    /// Track it joined (255 = none).
    pub track: u8,
    /// Channels found to carry the onset (bit c = channel c); all of them get the same gain.
    pub channels: u8,
}

#[derive(Clone, Copy, Debug, Default)]
struct Track {
    active: bool,
    last: u64,
    /// inter-step interval estimate in frames (0 = unknown)
    interval: f32,
    dir: [f32; 8],
    sig: [f32; NB],
    conf: f32,
    steps: u32,
    /// other onsets from the same direction between steps (music, machinery: busy sources)
    clutter: f32,
}

#[derive(Clone, Copy, Debug)]
struct Pending {
    at: u64,
    peak: f32,
    track: u8,
    check_at: u64,
}

pub struct FootstepDetector {
    fs: f32,
    p: FootstepParams,
    frame: u64,
    edge: [usize; 4],
    k_lo: usize,
    k_hi: usize,
    low: [[Biquad; 4]; 8],
    low_acc: [[f32; 2]; 8],
    low_n: usize,
    /// per-channel band levels (dB), their history (for flux) and background
    lvl: [[f32; NB]; 8],
    hist: [[[f32; NB]; 8]; HIST],
    hi: usize,
    bg: [[f32; NB]; 8],
    /// channel that carried the last onset
    onset_ch: usize,
    rise_hist: [[f32; 8]; HIST],
    odf: [f32; 3],
    /// per-channel statistics of the onset function (adaptive threshold)
    odf_mean: [f32; 8],
    odf_dev: [f32; 8],
    refractory_until: u64,
    pending: Option<Pending>,
    tracks: [Track; TRACKS],
    env: f32,
    env_target_rel: f32,
    /// per-bin gain for the step's channels / for all other channels
    gain: [f32; BINS],
    gain_other: [f32; BINS],
    /// channels carrying the current step, and each channel's smoothed membership 0…1
    src: [bool; 8],
    src_w: [f32; 8],
    // time constants (per frame)
    a_lvl: f32,
    a_bg_up: f32,
    a_bg_fast: f32,
    a_low: f32,
    a_stat: f32,
    rel: f32,
    fast_rel: f32,
    g_rel: f32,
    events: [FootstepEvent; EVENTS],
    pub events_total: u64,
    /// Onsets recognised as footsteps with confidence ≥ 0.5.
    pub confident_total: u64,
    /// Current enhancement confidence (meter).
    pub confidence: f32,
}

fn db(p: f32) -> f32 {
    10.0 * (p.max(1e-12)).log10()
}

fn cosine(a: &[f32], b: &[f32]) -> f32 {
    let (mut ab, mut aa, mut bb) = (0.0, 0.0, 0.0);
    for (x, y) in a.iter().zip(b) {
        ab += x * y;
        aa += x * x;
        bb += y * y;
    }
    if aa <= 0.0 || bb <= 0.0 {
        0.0
    } else {
        ab / (aa * bb).sqrt()
    }
}

fn smooth01(x: f32, lo: f32, hi: f32) -> f32 {
    ((x - lo) / (hi - lo)).clamp(0.0, 1.0)
}

impl FootstepDetector {
    pub fn new(fs: f32, p: FootstepParams) -> Self {
        let hp = |f: f64| Biquad::new(Coefs::design(FilterKind::HighPass, fs as f64, f, 0.707, 0.0));
        let lp = |f: f64| Biquad::new(Coefs::design(FilterKind::LowPass, fs as f64, f, 0.707, 0.0));
        let mut s = Self {
            fs,
            p,
            frame: 0,
            edge: [0; 4],
            k_lo: 0,
            k_hi: 0,
            // 40–150 Hz and 150–500 Hz band-pass (high-pass + low-pass each)
            low: [(); 8].map(|_| [hp(40.0), lp(150.0), hp(150.0), lp(500.0)]),
            low_acc: [[0.0; 2]; 8],
            low_n: 0,
            lvl: [[-120.0; NB]; 8],
            hist: [[[-120.0; NB]; 8]; HIST],
            hi: 0,
            bg: [[-120.0; NB]; 8],
            onset_ch: 0,
            rise_hist: [[0.0; 8]; HIST],
            odf: [0.0; 3],
            odf_mean: [0.0; 8],
            odf_dev: [1.0; 8],
            refractory_until: 0,
            pending: None,
            tracks: [Track::default(); TRACKS],
            env: 0.0,
            env_target_rel: 0.0,
            gain: [1.0; BINS],
            gain_other: [1.0; BINS],
            src: [false; 8],
            src_w: [0.0; 8],
            a_lvl: 0.0,
            a_bg_up: 0.0,
            a_bg_fast: 0.0,
            a_low: 0.0,
            a_stat: 0.0,
            rel: 0.0,
            fast_rel: 0.0,
            g_rel: 0.0,
            events: [FootstepEvent::default(); EVENTS],
            events_total: 0,
            confident_total: 0,
            confidence: 0.0,
        };
        let bin = |f: f32| ((f * N as f32 / fs).round() as usize).min(BINS - 1);
        s.edge = [bin(500.0), bin(1500.0), bin(4000.0), bin(8000.0)];
        let fr = fs / HOP as f32;
        let coef = |tau_s: f32| 1.0 - (-1.0 / (tau_s * fr)).exp();
        s.a_lvl = coef(0.003);
        s.a_bg_up = coef(1.5);
        s.a_bg_fast = coef(0.15);
        s.a_low = coef(0.006);
        s.a_stat = coef(0.5);
        s.fast_rel = (-1.0 / (0.015 * fr)).exp();
        s.g_rel = (-1.0 / (0.030 * fr)).exp();
        s.set_params(p);
        s
    }

    pub fn params(&self) -> &FootstepParams {
        &self.p
    }

    pub fn set_params(&mut self, p: FootstepParams) {
        self.p = p;
        let fr = self.fs / HOP as f32;
        self.rel = (-1.0 / (p.release_ms.clamp(10.0, 500.0) * 0.001 * fr)).exp();
        let bin = |f: f32| ((f * N as f32 / self.fs).round() as usize).min(BINS - 1);
        self.k_lo = bin(p.lo_hz.max(0.0));
        self.k_hi = bin(p.hi_hz.min(self.fs * 0.5)).max(self.k_lo);
        if !p.enabled {
            self.gain = [1.0; BINS];
            self.gain_other = [1.0; BINS];
            self.env = 0.0;
        }
    }

    /// Feed one channel's time block (for the two low analysis bands). Call for every channel,
    /// then [`Self::analyze`] once per hop.
    pub fn feed_low(&mut self, c: usize, x: &[f32]) {
        if c >= 8 {
            return;
        }
        let f = &mut self.low[c];
        let acc = &mut self.low_acc[c];
        for &v in x {
            let a0 = f[0].tick(v);
            let a = f[1].tick(a0);
            let b0 = f[2].tick(v);
            let b = f[3].tick(b0);
            acc[0] += a * a;
            acc[1] += b * b;
        }
        if c == 0 {
            self.low_n += x.len();
        }
    }

    /// The per-bin gains of this frame: `(step, other, w)`; channel `c` gets
    /// `other + w · (step − other)` with `w` its membership of the step's channel set
    /// (1 for every channel carrying the step, so they all get the identical `step` gain).
    pub fn gains(&self, c: usize) -> (&[f32; BINS], &[f32; BINS], f32) {
        (&self.gain, &self.gain_other, if c < 8 { self.src_w[c] } else { 0.0 })
    }

    /// Whether any gain is still away from unity.
    pub fn active(&self) -> bool {
        self.gain.iter().chain(self.gain_other.iter()).any(|&g| g != 1.0)
    }

    /// Detected onsets, oldest first: the last `min(events_total, 256)` entries.
    pub fn recent_events(&self) -> impl Iterator<Item = &FootstepEvent> {
        let n = (self.events_total as usize).min(EVENTS);
        let start = (self.events_total as usize + EVENTS - n) % EVENTS;
        (0..n).map(move |i| &self.events[(start + i) % EVENTS])
    }

    /// A frame while detection is disabled: let a remaining boost fade out.
    pub fn analyze_idle(&mut self) {
        self.env = 0.0;
        self.confidence = 0.0;
        for g in self.gain.iter_mut().chain(self.gain_other.iter_mut()) {
            *g = 1.0 + self.g_rel * (*g - 1.0);
            if (*g - 1.0).abs() < 1e-4 {
                *g = 1.0;
            }
        }
    }

    /// One STFT frame.
    /// * `band_pw[c]` — channel `c` power in the 500–1500, 1500–4000, 4000–8000 Hz bands
    ///   (mean square, from the STFT);
    /// * `snr_db[c][k]` — channel `c` power above its stationary floor (dB), for the soft mask;
    /// * `chan_rise[c]` — channel energy above its floor in the enhanced range (direction).
    pub fn analyze(&mut self, nch: usize, band_pw: &[[f32; 3]; 8], snr_db: &[[f32; BINS]; 8], chan_rise: &[f32; 8]) {
        self.frame += 1;
        let t = self.frame;
        let nch = nch.min(8);
        // ---- 1. per-channel band levels (dB re full-scale mean square) ----
        let n = self.low_n.max(1) as f32;
        self.low_n = 0;
        const W: [f32; NB] = [0.5, 0.8, 1.0, 1.2, 1.0];
        // SuperFlux-style reference (Böck & Widmer 2013): the maximum level of the frames
        // FLUX_LAG..HIST ago, so the normal frame-to-frame wobble of noise and dense textures
        // does not count as new energy; only a rise above its recent peak does.
        let mut old = [[-200.0f32; NB]; 8];
        for j in FLUX_LAG..=HIST {
            let h = &self.hist[(self.hi + HIST - j) % HIST];
            for c in 0..8 {
                for b in 0..NB {
                    old[c][b] = old[c][b].max(h[c][b]);
                }
            }
        }
        let s = self.p.sensitivity.clamp(0.0, 1.0);
        let k = 6.0 - 3.5 * s;
        let min_odf = 16.0 - 8.0 * s;
        // detection function: the largest margin of any channel's flux over its own threshold
        let mut odf = f32::MIN;
        let mut odf_ch = 0usize;
        let mut rise = [0.0f32; 8];
        for c in 0..nch {
            let raw = [self.low_acc[c][0] / n, self.low_acc[c][1] / n, band_pw[c][0], band_pw[c][1], band_pw[c][2]];
            self.low_acc[c] = [0.0; 2];
            let (lvl, bg) = (&mut self.lvl[c], &mut self.bg[c]);
            let mut o = 0.0;
            for b in 0..NB {
                let l = db(raw[b]);
                // low bands: a 64-sample power estimate of a < 500 Hz band is noisy (one 100 Hz
                // cycle spans 480 samples), so they are smoothed over ~6 ms
                let a = if b < 2 { self.a_low } else { self.a_lvl.max(if l > lvl[b] { 0.6 } else { 0.0 }) };
                lvl[b] += a * (l - lvl[b]);
                // background: follows drops quickly, rises slowly (sounds lasting ≳1.5 s)
                // (far below the level, e.g. at start-up: settle within ~0.4 s)
                let bgr = if lvl[b] < bg[b] { 0.05 } else if lvl[b] - bg[b] > 30.0 { self.a_bg_fast } else { self.a_bg_up };
                bg[b] += bgr * (lvl[b] - bg[b]);
                // ---- 2. onset detection function: weighted positive flux ----
                if lvl[b] > -95.0 {
                    o += W[b] * (lvl[b] - old[c][b]).max(0.0);
                    // linear energy increase (direction of the onset across channels)
                    // (only genuine jumps: a busy bed's normal ±2 dB wobble must not steer it)
                    if b >= 2 && lvl[b] - old[c][b] > 4.0 {
                        rise[c] += W[b] * (10f32.powf(lvl[b] * 0.1) - 10f32.powf(old[c][b] * 0.1));
                    }
                }
            }
            let thr = self.odf_mean[c] + k * self.odf_dev[c] + min_odf;
            // channel statistics (not updated inside onsets)
            // (robust to sparse outliers such as raindrops: rise 4× slower than fall)
            if o < thr {
                let am = if o > self.odf_mean[c] { 0.25 * self.a_stat } else { self.a_stat };
                self.odf_mean[c] += am * (o - self.odf_mean[c]);
                let d = (o - self.odf_mean[c]).abs();
                let ad = if d > self.odf_dev[c] { 0.25 * self.a_stat } else { self.a_stat };
                self.odf_dev[c] += ad * (d - self.odf_dev[c]);
            }
            if o - thr > odf {
                odf = o - thr;
                odf_ch = c;
            }
        }
        for c in 0..8 {
            self.rise_hist[self.hi][c] = rise[c];
        }
        self.hist[self.hi] = self.lvl;
        self.hi = (self.hi + 1) % HIST;
        self.odf = [self.odf[1], self.odf[2], odf];
        let peak = self.odf[1] > 0.0 && self.odf[1] >= self.odf[0] && self.odf[1] > self.odf[2];
        if self.p.enabled && peak && t >= self.refractory_until {
            self.refractory_until = t + (0.10 * self.fs / HOP as f32) as u64;
            self.onset_ch = odf_ch;
            // direction: the onset frame's energy rise (peak was one frame ago)
            let r = self.rise_hist[(self.hi + HIST - 2) % HIST];
            let _ = chan_rise;
            self.on_onset(t, &r);
        }
        // ---- 3. decay check of the last onset ----
        if let Some(pd) = self.pending {
            let l = &self.lvl[self.onset_ch];
            let up = l[2].max(l[3]).max(l[4]);
            if t <= pd.at + (0.03 * self.fs / HOP as f32) as u64 {
                self.pending = Some(Pending { peak: pd.peak.max(up), ..pd });
            } else if t >= pd.check_at {
                if up > pd.peak - 8.0 {
                    // sustained: not a footstep; release now and discount the track
                    self.env_target_rel = self.fast_rel;
                    if (pd.track as usize) < TRACKS {
                        let tr = &mut self.tracks[pd.track as usize];
                        tr.conf *= 0.5;
                        tr.steps = tr.steps.saturating_sub(1);
                    }
                }
                self.pending = None;
            }
        }
        // ---- 4. track ageing ----
        let fr = self.fs / HOP as f32;
        for tr in self.tracks.iter_mut().filter(|t| t.active) {
            let since = (t - tr.last) as f32;
            let expect = if tr.interval > 0.0 { tr.interval * 1.6 } else { 1.0 * fr };
            if since > expect {
                tr.conf *= 1.0 - 1.0 / (0.7 * fr); // ~0.7 s time constant once steps stop
            }
            if since > 4.0 * fr {
                tr.active = false;
            }
        }
        // ---- 5. enhancement gains ----
        let rel = if self.env_target_rel > 0.0 { self.env_target_rel } else { self.rel };
        self.env *= rel;
        if self.env < 0.02 {
            self.env_target_rel = 0.0;
        }
        self.confidence = self.env;
        if !self.p.enabled || self.env < 0.01 {
            for g in self.gain.iter_mut().chain(self.gain_other.iter_mut()) {
                *g = 1.0 + self.g_rel * (*g - 1.0);
            }
            return;
        }
        let boost = self.p.strength_db.clamp(0.0, 12.0) * self.env;
        let dip = self.p.dip_db.clamp(0.0, 6.0) * smooth01(self.env, 0.4, 0.8);
        for c in 0..8 {
            let target = if self.src[c] { 1.0 } else { 0.0 };
            self.src_w[c] += 0.3 * (target - self.src_w[c]); // ~5 ms
        }
        let g_rel = self.g_rel;
        let smooth = |g: &mut f32, target_db: f32| {
            let target = 10f32.powf(target_db / 20.0);
            *g = if target > *g { target } else { target + g_rel * (*g - target) };
        };
        for k in 0..BINS {
            let in_range = k >= self.k_lo && k <= self.k_hi;
            // the step's bins: highest SNR over the step's channels
            let mut snr = -60.0f32;
            for c in 0..8 {
                if self.src[c] {
                    snr = snr.max(snr_db[c][k]);
                }
            }
            let m = if in_range { smooth01(snr, 3.0, 12.0) } else { 0.0 };
            smooth(&mut self.gain[k], boost * m - dip * (1.0 - m));
            smooth(&mut self.gain_other[k], if in_range { -dip } else { 0.0 });
        }
    }

    fn on_onset(&mut self, t: u64, chan_rise: &[f32; 8]) {
        let fr = self.fs / HOP as f32;
        // rise above background and flux per band at the peak
        let oc = self.onset_ch;
        let mut above = [0.0f32; NB];
        for b in 0..NB {
            above[b] = (self.lvl[oc][b] - self.bg[oc][b]).max(0.0);
        }
        let contact = above[2].max(above[3]);
        let impact = above[0].max(above[1]);
        let top = above[4];
        let loud = self.lvl[oc].iter().fold(-200.0f32, |a, &v| a.max(v));
        // plausibility rules (docs/FOOTSTEPS.md §4.3)
        let mut pl = smooth01(contact, 4.0, 12.0); // contact/scuff energy present
        if contact < 3.0 && impact > 9.0 {
            pl = pl.min(0.1); // low band only: kick drum, explosion, thump
        }
        if top > 10.0 && contact < 0.4 * top && impact < 4.0 {
            pl *= 0.4; // top band only: hi-hat, clicks, ticks
        }
        if loud > -14.0 {
            pl *= 0.15; // very loud: gunfire, explosions (footsteps rarely approach full scale)
        }
        // direction (unit vector of channel amplitudes) and band signature
        let mut dir = [0.0f32; 8];
        let tot: f32 = chan_rise.iter().sum();
        if tot > 0.0 {
            for c in 0..8 {
                dir[c] = (chan_rise[c] / tot).sqrt();
            }
        }
        let mut sig = [0.0f32; NB];
        for b in 0..NB {
            sig[b] = above[b].min(40.0);
        }
        // ---- temporal classification ----
        let mut best: Option<(usize, f32)> = None;
        for (i, tr) in self.tracks.iter().enumerate().filter(|(_, t)| t.active) {
            let dt = (t - tr.last) as f32;
            let max_dt = if tr.interval > 0.0 { (2.2 * tr.interval).min(1.7 * fr) } else { 0.85 * fr };
            if dt < 0.22 * fr || dt > max_dt {
                continue;
            }
            let dcos = cosine(&dir, &tr.dir);
            let scos = cosine(&sig, &tr.sig);
            if dcos < 0.85 || scos < 0.75 {
                continue;
            }
            let timing = if tr.interval > 0.0 {
                let e1 = (dt - tr.interval).abs() / tr.interval;
                let e2 = (dt - 2.0 * tr.interval).abs() / (2.0 * tr.interval);
                1.0 - smooth01(e1.min(e2 + 0.1), 0.15, 0.45)
            } else {
                0.7
            };
            let fit = timing * smooth01(dcos, 0.85, 0.97).max(0.3) * smooth01(scos, 0.75, 0.95).max(0.3);
            if fit > 0.0 && best.is_none_or(|(_, f)| fit > f) {
                best = Some((i, fit));
            }
        }
        let mut track = 255u8;
        let mut conf = ISOLATED_CAP * pl;
        if pl >= 0.25 {
            match best {
                Some((i, fit)) => {
                    let tr = &mut self.tracks[i];
                    let dt = (t - tr.last) as f32;
                    let single = if tr.interval > 0.0 && (dt - 2.0 * tr.interval).abs() < (dt - tr.interval).abs() { dt * 0.5 } else { dt };
                    tr.interval = if tr.interval > 0.0 { 0.7 * tr.interval + 0.3 * single } else { single };
                    for c in 0..8 {
                        tr.dir[c] = 0.6 * tr.dir[c] + 0.4 * dir[c];
                    }
                    let nrm = tr.dir.iter().map(|v| v * v).sum::<f32>().sqrt().max(1e-9);
                    tr.dir.iter_mut().for_each(|v| *v /= nrm);
                    for b in 0..NB {
                        tr.sig[b] = 0.6 * tr.sig[b] + 0.4 * sig[b];
                    }
                    tr.steps += 1;
                    tr.last = t;
                    tr.conf += (1.0 - tr.conf) * 0.5 * fit * pl;
                    conf = conf.max(tr.conf * (0.5 + 0.5 * pl) * (1.0 - 0.3 * tr.clutter).max(0.0));
                    tr.clutter *= 0.6;
                    track = i as u8;
                }
                None => {
                    // start a new track in the weakest slot
                    let slot = (0..TRACKS).min_by(|&a, &b| {
                        let ka = if self.tracks[a].active { self.tracks[a].conf } else { -1.0 };
                        let kb = if self.tracks[b].active { self.tracks[b].conf } else { -1.0 };
                        ka.partial_cmp(&kb).unwrap_or(std::cmp::Ordering::Equal)
                    });
                    if let Some(s) = slot {
                        self.tracks[s] = Track { active: true, last: t, interval: 0.0, dir, sig, conf: 0.0, steps: 1, clutter: 0.0 };
                        track = s as u8;
                    }
                }
            }
        }
        // busy-source check: onsets from a track's direction that did not join it
        for (i, tr) in self.tracks.iter_mut().enumerate() {
            if tr.active && i as u8 != track && t > tr.last && cosine(&dir, &tr.dir) >= 0.9 {
                tr.clutter = (tr.clutter + 1.0).min(3.0);
            }
        }
        // the step's channels: every channel within 30 dB of its strongest one (all of them get
        // the identical gain, so its inter-channel ratios cannot change; leaving out a component
        // weaker than −30 dB cannot audibly move the image)
        // Under a masker the partner channel's rise can be hidden, so the strongest channel's
        // two ring neighbours are always included.
        let (top, mx) = dir.iter().enumerate().fold((0usize, 0.0f32), |a, (c, &v)| if v > a.1 { (c, v) } else { a });
        let mut src = [false; 8];
        for c in 0..8 {
            src[c] = mx > 0.0 && dir[c] >= 0.0316 * mx;
        }
        if mx > 0.0 && top != 3 {
            for &c in &NEIGHBOURS[top] {
                src[c] = true;
            }
        }
        let mask = (0..8).filter(|&c| src[c]).fold(0u8, |m, c| m | (1 << c));
        if conf > self.env {
            self.src = src;
            self.env = conf;
            self.env_target_rel = 0.0;
        }
        let up = self.lvl[oc][2].max(self.lvl[oc][3]).max(self.lvl[oc][4]);
        self.pending = Some(Pending { at: t, peak: up, track, check_at: t + (0.15 * fr) as u64 });
        let ev = FootstepEvent { decided_at: t * HOP as u64, plausibility: pl, confidence: conf, track, channels: mask };
        self.events[(self.events_total as usize) % EVENTS] = ev;
        self.events_total += 1;
        if conf >= 0.5 {
            self.confident_total += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disabled_is_unity() {
        let mut d = FootstepDetector::new(48_000.0, FootstepParams::default());
        for _ in 0..100 {
            d.analyze(8, &[[1e-3; 3]; 8], &[[30.0; BINS]; 8], &[1.0; 8]);
        }
        assert!(!d.active());
        assert_eq!(d.events_total, 0);
    }
}
