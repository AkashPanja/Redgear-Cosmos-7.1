//! Labelled footstep benchmark (`docs/FOOTSTEPS.md` §8).
//!
//! Synthetic 7.1 scenes with known footstep onsets, built from separate *step* and *masker*
//! layers so that enhancement can be measured by phase inversion (Hagerman & Olofsson 2004):
//! processing `s + m` and `s − m` gives `s_out = (A + B) / 2`, `m_out = (A − B) / 2`.
//!
//! Everything is seeded: every run produces the same scenes and numbers.

use cosmos_engine::dsp::biquad::{Biquad, Coefs, FilterKind};
use cosmos_engine::dsp::footstep::{FootstepEvent, FootstepParams};
use cosmos_engine::dsp::stationary::{StationaryParams, StationarySuppressor};
use cosmos_engine::dsp::PlanarBuffer;
use cosmos_engine::gaming::{GamingParams, GamingPreset, GamingProcessor};

use crate::render::pan_ring;
use crate::signals::{explosion, gunshot, pink, white, Rng};

pub const FS: f32 = 48_000.0;
pub const BLOCK: usize = 480;
/// Speaker azimuths of the canonical 7.1 layout (FL FR FC LFE BL BR SL SR).
pub const SPK: [f32; 8] = [-30.0, 30.0, 0.0, 0.0, -140.0, 140.0, -90.0, 90.0];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Surface {
    Concrete,
    Wood,
    Metal,
    Gravel,
    Soft,
}

pub type Multi = [Vec<f32>; 8];

fn zeros(n: usize) -> Multi {
    std::array::from_fn(|_| vec![0.0; n])
}

fn filt(x: &mut [f32], kind: FilterKind, f: f32, q: f32) {
    let mut b = Biquad::new(Coefs::design(kind, FS as f64, f as f64, q as f64, 0.0));
    b.process(x);
}

fn band(mut x: Vec<f32>, lo: f32, hi: f32) -> Vec<f32> {
    filt(&mut x, FilterKind::HighPass, lo, 0.707);
    filt(&mut x, FilterKind::LowPass, hi, 0.707);
    x
}

fn norm_peak(x: &mut [f32], peak_db: f32) {
    let p = x.iter().fold(0.0f32, |a, v| a.max(v.abs())).max(1e-9);
    let g = 10f32.powf(peak_db / 20.0) / p;
    x.iter_mut().for_each(|v| *v *= g);
}

fn env(t: f32, attack: f32, decay: f32) -> f32 {
    (-t / decay).exp() * (1.0 - (-t / attack).exp())
}

/// Decaying sinusoidal modes (resonances of wood/metal).
fn modes(n: usize, freqs: &[f32], decay: f32, seed: u64) -> Vec<f32> {
    let mut r = Rng::new(seed);
    let ph: Vec<f32> = freqs.iter().map(|_| r.uniform() * 3.14).collect();
    (0..n)
        .map(|i| {
            let t = i as f32 / FS;
            freqs.iter().zip(&ph).map(|(f, p)| (std::f32::consts::TAU * f * t + p).sin()).sum::<f32>() * (-t / decay).exp()
        })
        .collect()
}

/// One footstep on a given surface, peak-normalised.
pub fn step(seed: u64, peak_db: f32, surface: Surface) -> Vec<f32> {
    let n = (0.25 * FS) as usize;
    let thump = band(white(n, seed), 60.0, 220.0);
    let mut x = vec![0.0f32; n];
    match surface {
        Surface::Concrete | Surface::Soft => {
            let (scuff_lo, scuff_hi, sg, td) = if surface == Surface::Soft { (900.0, 3000.0, 0.35, 0.06) } else { (2000.0, 6000.0, 1.0, 0.04) };
            let scuff = band(white(n, seed + 1), scuff_lo, scuff_hi);
            for i in 0..n {
                let t = i as f32 / FS;
                let es = if t > 0.004 { env(t - 0.004, 0.001, 0.03) } else { 0.0 };
                x[i] = 2.0 * thump[i] * env(t, 0.002, td) + sg * scuff[i] * es;
            }
        }
        Surface::Wood => {
            let m = modes(n, &[410.0, 640.0, 930.0, 1370.0], 0.05, seed + 2);
            let scuff = band(white(n, seed + 1), 1500.0, 5000.0);
            for i in 0..n {
                let t = i as f32 / FS;
                x[i] = 1.6 * thump[i] * env(t, 0.002, 0.035) + 0.5 * m[i] * env(t, 0.001, 0.05) + 0.5 * scuff[i] * env(t, 0.001, 0.02);
            }
        }
        Surface::Metal => {
            let m = modes(n, &[1830.0, 2710.0, 3940.0, 5120.0], 0.12, seed + 2);
            for i in 0..n {
                let t = i as f32 / FS;
                x[i] = 1.4 * thump[i] * env(t, 0.002, 0.03) + 0.35 * m[i] * env(t, 0.0005, 0.12);
            }
        }
        Surface::Gravel => {
            let mut r = Rng::new(seed + 3);
            let grit = band(white(n, seed + 1), 2000.0, 9000.0);
            let mut g = vec![0.0f32; n];
            for _ in 0..14 {
                let at = ((r.uniform() * 0.5 + 0.5) * 0.09 * FS) as usize;
                let len = (0.0015 * FS) as usize;
                let a = 0.4 + 0.6 * (r.uniform() * 0.5 + 0.5);
                for j in 0..len.min(n - at) {
                    g[at + j] += a * grit[at + j] * (1.0 - j as f32 / len as f32);
                }
            }
            for i in 0..n {
                let t = i as f32 / FS;
                x[i] = 1.3 * thump[i] * env(t, 0.002, 0.04) + 1.2 * g[i];
            }
        }
    }
    norm_peak(&mut x, peak_db);
    x
}

fn kick(seed: u64, peak_db: f32) -> Vec<f32> {
    let n = (0.3 * FS) as usize;
    let mut ph = 0.0f32;
    let mut x: Vec<f32> = (0..n)
        .map(|i| {
            let t = i as f32 / FS;
            ph += std::f32::consts::TAU * (50.0 + 90.0 * (-t / 0.03).exp()) / FS;
            ph.sin() * (-t / 0.15).exp()
        })
        .collect();
    let _ = seed;
    norm_peak(&mut x, peak_db);
    x
}

fn snare(seed: u64, peak_db: f32) -> Vec<f32> {
    let n = (0.25 * FS) as usize;
    let nz = band(white(n, seed), 250.0, 7000.0);
    let mut x: Vec<f32> = (0..n)
        .map(|i| {
            let t = i as f32 / FS;
            nz[i] * (-t / 0.09).exp() + 0.6 * (std::f32::consts::TAU * 190.0 * t).sin() * (-t / 0.05).exp()
        })
        .collect();
    norm_peak(&mut x, peak_db);
    x
}

fn hihat(seed: u64, peak_db: f32) -> Vec<f32> {
    let n = (0.08 * FS) as usize;
    let nz = band(white(n, seed), 6500.0, 14000.0);
    let mut x: Vec<f32> = (0..n).map(|i| nz[i] * (-(i as f32 / FS) / 0.025).exp()).collect();
    norm_peak(&mut x, peak_db);
    x
}

fn click(seed: u64, peak_db: f32) -> Vec<f32> {
    let n = (0.006 * FS) as usize;
    let nz = band(white(n, seed), 2000.0, 9000.0);
    let mut x: Vec<f32> = (0..n).map(|i| nz[i] * (1.0 - i as f32 / n as f32)).collect();
    norm_peak(&mut x, peak_db);
    x
}

fn casing(seed: u64, peak_db: f32) -> Vec<f32> {
    let n = (0.12 * FS) as usize;
    let mut x = modes(n, &[3150.0, 4720.0, 6380.0], 0.035, seed);
    norm_peak(&mut x, peak_db);
    x
}

/// Door/crate impact: footstep-like thump + latch click, but never rhythmic.
fn door(seed: u64, peak_db: f32) -> Vec<f32> {
    let mut x = step(seed, 0.0, Surface::Wood);
    let c = click(seed + 9, -6.0);
    for (i, v) in c.iter().enumerate() {
        x[(0.03 * FS) as usize + i] += v;
    }
    norm_peak(&mut x, peak_db);
    x
}

/// Simple Schroeder reverb (wet only), decorrelated per `variant`.
fn reverb(x: &[f32], rt60: f32, variant: usize) -> Vec<f32> {
    let base = [29.7f32, 37.1, 41.1, 43.7];
    let n = x.len();
    let mut out = vec![0.0f32; n];
    for (j, d) in base.iter().enumerate() {
        let dl = ((d * (1.0 + 0.07 * ((variant * 3 + j) % 7) as f32)) * 0.001 * FS) as usize;
        let g = 10f32.powf(-3.0 * dl as f32 / (rt60 * FS));
        let mut buf = vec![0.0f32; n];
        for i in 0..n {
            let fb = if i >= dl { buf[i - dl] } else { 0.0 };
            buf[i] = x[i] + g * fb;
            out[i] += 0.25 * fb;
        }
    }
    for (dms, g) in [(5.0f32, 0.7f32), (1.7, 0.7)] {
        let dl = (dms * 0.001 * FS) as usize + variant;
        let inp = out.clone();
        let mut y = vec![0.0f32; n];
        for i in 0..n {
            let xd = if i >= dl { inp[i - dl] } else { 0.0 };
            let yd = if i >= dl { y[i - dl] } else { 0.0 };
            y[i] = -g * inp[i] + xd + g * yd;
        }
        out = y;
    }
    out
}

fn add_at(dst: &mut [f32], src: &[f32], at: usize, g: f32) {
    for (i, v) in src.iter().enumerate() {
        if at + i < dst.len() {
            dst[at + i] += g * v;
        }
    }
}

fn add_panned(dst: &mut Multi, src: &[f32], at: usize, az: f32) {
    let p = pan_ring(src, az, &SPK);
    for c in 0..8 {
        add_at(&mut dst[c], &p[c], at, 1.0);
    }
}

pub struct Scene {
    pub name: &'static str,
    pub steps: Multi,
    pub masker: Multi,
    /// footstep onsets (sample index)
    pub labels: Vec<usize>,
}

impl Scene {
    pub fn len(&self) -> usize {
        self.steps[0].len()
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    pub fn mix(&self, sign: f32) -> Multi {
        std::array::from_fn(|c| self.steps[c].iter().zip(&self.masker[c]).map(|(s, m)| s + sign * m).collect())
    }
}

#[derive(Clone, Copy)]
struct Walk {
    start_s: f32,
    count: usize,
    interval_s: f32,
    az0: f32,
    az1: f32,
    peak_db: f32,
    surface: Surface,
    /// 0 = dry; otherwise RT60 (s) of added room reverb
    rt60: f32,
    /// low-pass (air absorption / distance), 0 = none
    lowpass: f32,
}

fn walk(s: &mut Scene, w: Walk, seed: u64) {
    let mut r = Rng::new(seed);
    let mut t = w.start_s;
    let n = s.len();
    let mut dry = vec![0.0f32; n];
    for i in 0..w.count {
        let at = (t * FS) as usize;
        if at >= n {
            break;
        }
        // left/right alternation: slight level and timing variation, like real gait
        let pk = w.peak_db + if i % 2 == 0 { 0.0 } else { -1.5 } + r.uniform() * 1.0;
        let mut x = step(seed * 100 + i as u64, pk, w.surface);
        if w.lowpass > 0.0 {
            filt(&mut x, FilterKind::LowPass, w.lowpass, 0.707);
        }
        let az = w.az0 + (w.az1 - w.az0) * i as f32 / w.count.max(2) as f32;
        add_panned(&mut s.steps, &x, at, az);
        add_at(&mut dry, &x, at, 1.0);
        s.labels.push(at);
        t += w.interval_s * (1.0 + 0.06 * r.uniform());
    }
    if w.rt60 > 0.0 {
        for c in 0..8 {
            if c == 3 {
                continue;
            }
            let wet = reverb(&dry, w.rt60, c);
            add_at(&mut s.steps[c], &wet, 0, 0.5 / (7f32).sqrt());
        }
    }
    s.labels.sort_unstable();
}

fn diffuse(s: &mut Multi, mut gen: impl FnMut(usize) -> Vec<f32>) {
    for c in 0..8 {
        if c == 3 {
            continue;
        }
        let x = gen(c);
        add_at(&mut s[c], &x, 0, 1.0);
    }
}

fn rms_set(mut x: Vec<f32>, db: f32) -> Vec<f32> {
    crate::signals::set_rms_db(&mut x, db);
    x
}

fn room_tone(s: &mut Scene, seed: u64, db: f32) {
    let n = s.len();
    diffuse(&mut s.masker, |c| rms_set(band(pink(n, seed + c as u64), 80.0, 4000.0), db));
}

fn music(s: &mut Scene, seed: u64, level: f32) {
    let n = s.len();
    let mut mono = band(pink(n, seed), 100.0, 2500.0);
    crate::signals::set_rms_db(&mut mono, -30.0 + level);
    let mut t = 0.0;
    let mut i = 0u64;
    while ((t + 0.3) * FS) < n as f32 {
        let at = (t * FS) as usize;
        if i % 2 == 0 {
            add_at(&mut mono, &kick(seed + i, -10.0 + level), at, 1.0);
        }
        if i % 4 == 2 {
            add_at(&mut mono, &snare(seed + i, -13.0 + level), at, 1.0);
        }
        add_at(&mut mono, &hihat(seed + i, -24.0 + level), at, 1.0);
        t += 0.25;
        i += 1;
    }
    // stereo music bed on FL/FR (centre phantom), a little in the sides
    add_at(&mut s.masker[0], &mono, 0, 0.7);
    add_at(&mut s.masker[1], &mono, 0, 0.7);
    add_at(&mut s.masker[6], &mono, 0, 0.25);
    add_at(&mut s.masker[7], &mono, 0, 0.25);
}

fn combat(s: &mut Scene, seed: u64) {
    let n = s.len();
    let mut r = Rng::new(seed);
    let mut t = 0.8f32;
    let mut k = 0u64;
    while ((t + 1.6) * FS) < n as f32 {
        let az = -45.0 + 30.0 * r.uniform();
        for b in 0..3 {
            let at = ((t + 0.09 * b as f32) * FS) as usize;
            add_panned(&mut s.masker, &gunshot(FS, seed + k, -3.0), at, az);
            k += 1;
        }
        // brass falling after the burst
        for b in 0..3 {
            let at = ((t + 0.5 + 0.11 * b as f32) * FS) as usize;
            add_panned(&mut s.masker, &casing(seed + k + b, -30.0), at, az + 10.0);
        }
        if k % 6 == 3 {
            add_panned(&mut s.masker, &explosion(FS, seed + k, -2.0), ((t + 1.3) * FS) as usize, 160.0);
        }
        t += 2.2 + 1.2 * (r.uniform() * 0.5 + 0.5);
    }
}

fn rain(s: &mut Scene, seed: u64, db: f32) {
    let n = s.len();
    diffuse(&mut s.masker, |c| {
        let mut x = rms_set(band(white(n, seed + c as u64), 800.0, 10_000.0), db);
        // droplets: sparse clicks
        let mut r = Rng::new(seed + 50 + c as u64);
        let count = (n as f32 / FS * 25.0) as usize;
        for _ in 0..count {
            let at = ((r.uniform() * 0.5 + 0.5) * (n - 400) as f32) as usize;
            add_at(&mut x, &click(seed + at as u64, db + 6.0), at, 1.0);
        }
        x
    });
}

fn wind(s: &mut Scene, seed: u64, db: f32) {
    let n = s.len();
    diffuse(&mut s.masker, |c| {
        let mut x = band(pink(n, seed + 30 + c as u64), 40.0, 700.0);
        for (i, v) in x.iter_mut().enumerate() {
            let t = i as f32 / FS;
            *v *= 10f32.powf((3.0 * (std::f32::consts::TAU * (0.17 + 0.02 * c as f32) * t).sin()) / 20.0);
        }
        rms_set(x, db)
    });
}

fn sfx(s: &mut Scene, seed: u64) {
    let n = s.len();
    let mut r = Rng::new(seed);
    let mut t = 0.5f32;
    let mut k = 0u64;
    while ((t + 0.5) * FS) < n as f32 {
        let at = (t * FS) as usize;
        let az = 180.0 * r.uniform();
        match k % 3 {
            0 => add_panned(&mut s.masker, &door(seed + k, -16.0), at, az),
            1 => {
                add_panned(&mut s.masker, &click(seed + k, -26.0), at, az);
                add_panned(&mut s.masker, &click(seed + k + 1, -28.0), at + (0.12 * FS) as usize, az);
            }
            _ => add_panned(&mut s.masker, &casing(seed + k, -28.0), at, az),
        }
        k += 1;
        t += 0.9 + 1.6 * (r.uniform() * 0.5 + 0.5);
    }
}

fn new_scene(name: &'static str, secs: f32) -> Scene {
    let n = (secs * FS) as usize;
    Scene { name, steps: zeros(n), masker: zeros(n), labels: Vec::new() }
}

const W: Walk = Walk { start_s: 1.0, count: 30, interval_s: 0.55, az0: 0.0, az1: 0.0, peak_db: -20.0, surface: Surface::Concrete, rt60: 0.0, lowpass: 0.0 };

/// The benchmark scenes. Names starting with `neg_` contain no footsteps.
pub fn scenes() -> Vec<Scene> {
    let mut v = Vec::new();
    let secs = 24.0;
    {
        let mut s = new_scene("walk_quiet", secs);
        room_tone(&mut s, 1, -60.0);
        walk(&mut s, Walk { count: 38, az0: 60.0, az1: 120.0, ..W }, 11);
        v.push(s);
    }
    {
        let mut s = new_scene("surfaces", secs);
        room_tone(&mut s, 2, -55.0);
        let surf = [Surface::Concrete, Surface::Wood, Surface::Metal, Surface::Gravel, Surface::Soft];
        for (i, &sf) in surf.iter().enumerate() {
            walk(&mut s, Walk { start_s: 0.5 + 4.6 * i as f32, count: 7, interval_s: 0.5, az0: -150.0 + 70.0 * i as f32, az1: -140.0 + 70.0 * i as f32, surface: sf, ..W }, 20 + i as u64);
        }
        v.push(s);
    }
    {
        let mut s = new_scene("running", secs);
        room_tone(&mut s, 3, -55.0);
        walk(&mut s, Walk { count: 66, interval_s: 0.32, az0: -120.0, az1: -60.0, surface: Surface::Gravel, ..W }, 31);
        v.push(s);
    }
    {
        let mut s = new_scene("music", secs);
        music(&mut s, 4, 0.0);
        walk(&mut s, Walk { count: 38, az0: 140.0, az1: 100.0, peak_db: -24.0, ..W }, 41);
        v.push(s);
    }
    {
        let mut s = new_scene("combat", secs);
        room_tone(&mut s, 5, -50.0);
        combat(&mut s, 5);
        walk(&mut s, Walk { count: 38, az0: 100.0, az1: 60.0, peak_db: -22.0, surface: Surface::Wood, ..W }, 51);
        v.push(s);
    }
    {
        let mut s = new_scene("distant", secs);
        room_tone(&mut s, 6, -62.0);
        walk(&mut s, Walk { count: 38, az0: 30.0, az1: 10.0, peak_db: -38.0, lowpass: 2500.0, rt60: 0.5, ..W }, 61);
        v.push(s);
    }
    {
        let mut s = new_scene("reverberant", secs);
        room_tone(&mut s, 7, -55.0);
        walk(&mut s, Walk { count: 38, az0: -60.0, az1: -100.0, surface: Surface::Wood, rt60: 1.2, ..W }, 71);
        v.push(s);
    }
    {
        let mut s = new_scene("overlap_sfx", secs);
        room_tone(&mut s, 8, -55.0);
        sfx(&mut s, 8);
        walk(&mut s, Walk { count: 38, az0: 0.0, az1: -30.0, peak_db: -22.0, surface: Surface::Metal, ..W }, 81);
        v.push(s);
    }
    {
        let mut s = new_scene("rain_wind", secs);
        rain(&mut s, 9, -30.0);
        wind(&mut s, 9, -24.0);
        walk(&mut s, Walk { count: 38, az0: -100.0, az1: -80.0, peak_db: -22.0, surface: Surface::Soft, ..W }, 91);
        v.push(s);
    }
    {
        let mut s = new_scene("rain_moderate", secs);
        rain(&mut s, 10, -42.0);
        wind(&mut s, 10, -36.0);
        walk(&mut s, Walk { count: 38, az0: -100.0, az1: -80.0, peak_db: -22.0, surface: Surface::Soft, ..W }, 101);
        v.push(s);
    }
    {
        let mut s = new_scene("neg_music", secs);
        music(&mut s, 104, 0.0);
        v.push(s);
    }
    {
        let mut s = new_scene("neg_combat", secs);
        room_tone(&mut s, 105, -50.0);
        combat(&mut s, 105);
        v.push(s);
    }
    {
        let mut s = new_scene("neg_rain_wind", secs);
        rain(&mut s, 109, -30.0);
        wind(&mut s, 109, -24.0);
        v.push(s);
    }
    {
        let mut s = new_scene("neg_sfx", secs);
        room_tone(&mut s, 108, -55.0);
        sfx(&mut s, 108);
        v.push(s);
    }
    v
}

// ---------------------------------------------------------------------------------------------
// Running processors

/// Process a multichannel signal in host-sized blocks.
pub fn run(x: &Multi, mut f: impl FnMut(&mut PlanarBuffer)) -> Multi {
    let n = x[0].len();
    let mut out = zeros(n);
    let mut buf = PlanarBuffer::new(8, BLOCK);
    let mut i = 0;
    while i < n {
        let m = BLOCK.min(n - i);
        buf.set_frames(m);
        for c in 0..8 {
            buf.ch_mut(c).copy_from_slice(&x[c][i..i + m]);
        }
        f(&mut buf);
        for c in 0..8 {
            out[c][i..i + m].copy_from_slice(buf.ch(c));
        }
        i += m;
    }
    out
}

/// Detector-only processor (ambience suppression off): returns the output and every event.
pub fn detect(x: &Multi, p: FootstepParams) -> (Multi, Vec<FootstepEvent>) {
    let mut sup = StationarySuppressor::new(FS, 8, StationaryParams::default());
    sup.set_footstep_params(FootstepParams { enabled: true, ..p });
    let mut ev = Vec::new();
    let mut seen = 0u64;
    let out = run(x, |b| {
        sup.process(b);
        let d = sup.footstep();
        let new = (d.events_total - seen) as usize;
        let all: Vec<FootstepEvent> = d.recent_events().copied().collect();
        ev.extend_from_slice(&all[all.len() - new.min(all.len())..]);
        seen = d.events_total;
    });
    (out, ev)
}

/// Fixed delay of the STFT stage (samples).
pub fn latency() -> usize {
    StationarySuppressor::new(FS, 1, StationaryParams::default()).latency()
}

/// Detection metrics for one scene.
#[derive(Clone, Copy, Debug, Default)]
pub struct DetScore {
    pub tp: usize,
    pub fp: usize,
    pub fn_: usize,
    pub latency_ms: f32,
    pub minutes: f32,
    /// detected steps whose boosted channel set contained every channel carrying ≥ −20 dB
    /// (re its strongest channel) of the step's direct sound
    pub channels_ok: usize,
}

impl DetScore {
    pub fn precision(&self) -> f32 {
        if self.tp + self.fp == 0 {
            1.0
        } else {
            self.tp as f32 / (self.tp + self.fp) as f32
        }
    }
    pub fn recall(&self) -> f32 {
        if self.tp + self.fn_ == 0 {
            1.0
        } else {
            self.tp as f32 / (self.tp + self.fn_) as f32
        }
    }
    pub fn f1(&self) -> f32 {
        let (p, r) = (self.precision(), self.recall());
        if p + r == 0.0 {
            0.0
        } else {
            2.0 * p * r / (p + r)
        }
    }
    pub fn fp_per_min(&self) -> f32 {
        self.fp as f32 / self.minutes.max(1e-6)
    }
    pub fn add(&mut self, o: &DetScore) {
        let tp = (self.tp + o.tp).max(1) as f32;
        self.latency_ms = (self.latency_ms * self.tp as f32 + o.latency_ms * o.tp as f32) / tp;
        self.tp += o.tp;
        self.channels_ok += o.channels_ok;
        self.fp += o.fp;
        self.fn_ += o.fn_;
        self.minutes += o.minutes;
    }
}

/// Match events with `confidence ≥ thr` to labels: an event counts for a label if it is decided
/// between the onset and onset + 100 ms.
pub fn score(labels: &[usize], ev: &[FootstepEvent], thr: f32, len: usize) -> DetScore {
    score_with(labels, ev, thr, len, |_, _| true)
}

/// Channels carrying ≥ −20 dB of a step (direct part: first 30 ms after onset).
pub fn step_channels(scene: &Scene, onset: usize) -> u8 {
    let w = (0.03 * FS) as usize;
    let e: Vec<f64> = (0..8).map(|c| energy(&scene.steps[c], onset, onset + w)).collect();
    let mx = e.iter().cloned().fold(0.0, f64::max);
    (0..8).filter(|&c| e[c] >= 0.01 * mx && mx > 0.0).fold(0u8, |m, c| m | (1 << c))
}

/// As [`score`], counting `channels_ok` with `ok(onset, event)`.
pub fn score_with(labels: &[usize], ev: &[FootstepEvent], thr: f32, len: usize, ok: impl Fn(usize, &FootstepEvent) -> bool) -> DetScore {
    let win = (0.1 * FS) as u64;
    let mut used = vec![false; labels.len()];
    let mut s = DetScore { minutes: len as f32 / FS / 60.0, ..Default::default() };
    let mut lat = 0.0f64;
    for e in ev.iter().filter(|e| e.confidence >= thr) {
        let d = e.decided_at;
        let hit = labels.iter().enumerate().find(|(i, &o)| !used[*i] && d >= o as u64 && d <= o as u64 + win);
        match hit {
            Some((i, &o)) => {
                used[i] = true;
                s.tp += 1;
                if ok(o, e) {
                    s.channels_ok += 1;
                }
                lat += (d - o as u64) as f64;
            }
            None => {
                // a second detection of an already-matched step is a false positive too
                s.fp += 1;
            }
        }
    }
    s.fn_ = used.iter().filter(|u| !**u).count();
    s.latency_ms = if s.tp > 0 { (lat / s.tp as f64 / FS as f64 * 1000.0) as f32 } else { 0.0 };
    s
}

// ---------------------------------------------------------------------------------------------
// Enhancement metrics (Hagerman separation)

#[derive(Clone, Copy, Debug, Default)]
pub struct EnhScore {
    /// change of footstep-to-masker ratio inside step windows (dB, + = better)
    pub fmr_gain_db: f32,
    /// change of the step layer's level (dB)
    pub step_gain_db: f32,
    /// change of the masker level outside step windows (dB): pumping/colour of the bed
    pub masker_outside_db: f32,
    /// mean |ΔILD| of the step layer between its two loudest channels (dB)
    pub ild_dev_db: f32,
    /// output peak (dBFS, before the engine limiter)
    pub peak_db: f32,
}

fn energy(x: &[f32], a: usize, b: usize) -> f64 {
    x[a.min(x.len())..b.min(x.len())].iter().map(|v| (*v as f64) * (*v as f64)).sum()
}

/// Measure a processor `make()` on a scene (two runs: s+m and s−m).
pub fn enhancement<P: FnMut(&mut PlanarBuffer)>(scene: &Scene, mut make: impl FnMut() -> P) -> EnhScore {
    let lat = latency();
    let a = run(&scene.mix(1.0), make());
    let b = run(&scene.mix(-1.0), make());
    let n = scene.len();
    let s_out: Multi = std::array::from_fn(|c| (0..n).map(|i| 0.5 * (a[c][i] + b[c][i])).collect());
    let m_out: Multi = std::array::from_fn(|c| (0..n).map(|i| 0.5 * (a[c][i] - b[c][i])).collect());
    let w = (0.12 * FS) as usize;
    let mut inside = vec![false; n];
    for &o in &scene.labels {
        for v in inside.iter_mut().skip(o).take(w) {
            *v = true;
        }
    }
    let (mut si, mut mi, mut so, mut mo, mut mo_out, mut mi_out) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
    for c in 0..8 {
        for i in 0..n.saturating_sub(lat) {
            let (s0, m0, s1, m1) = (scene.steps[c][i] as f64, scene.masker[c][i] as f64, s_out[c][i + lat] as f64, m_out[c][i + lat] as f64);
            if inside[i] {
                si += s0 * s0;
                mi += m0 * m0;
                so += s1 * s1;
                mo += m1 * m1;
            } else {
                mi_out += m0 * m0;
                mo_out += m1 * m1;
            }
        }
    }
    let db = |x: f64| 10.0 * x.max(1e-30).log10();
    let fmr_gain = if mi > 0.0 && mo > 0.0 { (db(so) - db(mo)) - (db(si) - db(mi)) } else { db(so) - db(si) };
    // channel integrity of the step layer
    let mut dev = 0.0;
    let mut cnt = 0;
    for &o in &scene.labels {
        let (s0, s1) = (o, o + w);
        let mut e: Vec<(f64, usize)> = (0..8).map(|c| (energy(&scene.steps[c], s0, s1), c)).collect();
        e.sort_by(|x, y| y.0.partial_cmp(&x.0).unwrap());
        let (c1, c2) = (e[0].1, e[1].1);
        if e[1].0 < e[0].0 * 0.01 {
            continue; // single-channel step: no ratio to keep
        }
        let ild_in = db(e[0].0) - db(e[1].0);
        let ild_out = db(energy(&s_out[c1], s0 + lat, s1 + lat)) - db(energy(&s_out[c2], s0 + lat, s1 + lat));
        dev += (ild_out - ild_in).abs();
        cnt += 1;
    }
    let peak = a.iter().flat_map(|c| c.iter()).fold(0.0f32, |p, v| p.max(v.abs()));
    EnhScore {
        fmr_gain_db: fmr_gain as f32,
        step_gain_db: (db(so) - db(si)) as f32,
        masker_outside_db: (db(mo_out) - db(mi_out)) as f32,
        ild_dev_db: if cnt > 0 { (dev / cnt as f64) as f32 } else { 0.0 },
        peak_db: 20.0 * peak.max(1e-9).log10(),
    }
}

/// The systems compared in the A/B.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum System {
    /// unprocessed (STFT pass-through, same latency)
    Bypass,
    /// footstep detector + linked enhancement only
    FootstepOnly,
    /// shipping Competitive FPS gaming chain without footstep detection
    Fps,
    /// Competitive FPS + footstep detection
    FpsFootstep,
    /// Competitive FPS, every stage fully channel-linked (link = 1), + footstep detection
    FpsLinkedFootstep,
}

pub fn system(sys: System, fp: FootstepParams) -> impl FnMut(&mut PlanarBuffer) {
    let mut gp = GamingParams::with_preset(GamingPreset::CompetitiveFps);
    gp.footstep_detection = matches!(sys, System::FpsFootstep | System::FpsLinkedFootstep);
    if sys == System::FpsLinkedFootstep {
        gp.link = 1.0;
        gp.advanced = gp.derived();
        gp.advanced_ambience = gp.derived_ambience();
    }
    let mut g = GamingProcessor::new(FS, BLOCK, &gp);
    let mut sup = StationarySuppressor::new(FS, 8, StationaryParams::default());
    sup.set_footstep_params(FootstepParams { enabled: sys == System::FootstepOnly, ..fp });
    move |b: &mut PlanarBuffer| match sys {
        System::Bypass | System::FootstepOnly => sup.process(b),
        _ => g.process(b, true),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scene(name: &str) -> Scene {
        scenes().into_iter().find(|s| s.name == name).unwrap()
    }

    /// Regression guard for the measured detector behaviour (docs/FOOTSTEPS.md §8): a quiet
    /// walk is found, gunfire and explosions alone are not footsteps.
    #[test]
    fn walk_is_detected_and_gunfire_is_not() {
        let fp = FootstepParams { enabled: true, ..Default::default() };
        let s = scene("walk_quiet");
        let (_, ev) = detect(&s.mix(1.0), fp);
        let d = score(&s.labels, &ev, 0.5, s.len());
        assert!(d.recall() >= 0.9 && d.fp == 0, "walk: {d:?}");
        let n = scene("neg_combat");
        let (_, ev) = detect(&n.mix(1.0), fp);
        let d = score(&n.labels, &ev, 0.5, n.len());
        assert_eq!(d.fp, 0, "combat-only: {d:?}");
    }

    /// The enhancement must not change a step's channel balance (same gain on all its
    /// channels) while it raises the step against a masker in another direction.
    #[test]
    fn enhancement_keeps_step_panning() {
        let fp = FootstepParams { enabled: true, ..Default::default() };
        let s = scene("walk_quiet");
        let e = enhancement(&s, || system(System::FootstepOnly, fp));
        assert!(e.ild_dev_db < 0.1, "{e:?}");
        assert!(e.fmr_gain_db > 1.5, "{e:?}");
    }
}
