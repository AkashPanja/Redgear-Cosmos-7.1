//! Deterministic synthetic test signals (seeded, so every run is repeatable).

use cosmos_engine::dsp::biquad::{Biquad, Coefs, FilterKind};

/// Small deterministic PRNG (LCG) → uniform [-1, 1).
pub struct Rng(u64);
impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407))
    }
    pub fn uniform(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((self.0 >> 40) as f32 / (1u64 << 24) as f32) * 2.0 - 1.0
    }
}

/// Pink-ish noise (Paul Kellet's economy filter), normalised to ~unit RMS / 4.
pub fn pink(n: usize, seed: u64) -> Vec<f32> {
    let mut r = Rng::new(seed);
    let (mut b0, mut b1, mut b2) = (0.0f32, 0.0f32, 0.0f32);
    (0..n)
        .map(|_| {
            let w = r.uniform();
            b0 = 0.99765 * b0 + w * 0.0990460;
            b1 = 0.96300 * b1 + w * 0.2965164;
            b2 = 0.57000 * b2 + w * 1.0526913;
            (b0 + b1 + b2 + w * 0.1848) * 0.25
        })
        .collect()
}

pub fn white(n: usize, seed: u64) -> Vec<f32> {
    let mut r = Rng::new(seed);
    (0..n).map(|_| r.uniform()).collect()
}

fn filt(x: &mut [f32], fs: f32, kind: FilterKind, f: f32, q: f32) {
    let mut b = Biquad::new(Coefs::design(kind, fs as f64, f as f64, q as f64, 0.0));
    b.process(x);
}

/// Scale to a target RMS in dBFS.
pub fn set_rms_db(x: &mut [f32], db: f32) {
    let rms = (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt().max(1e-12);
    let g = 10f32.powf(db / 20.0) / rms;
    x.iter_mut().for_each(|v| *v *= g);
}

/// Broadband noise burst with 5 ms raised-cosine ramps (localisation stimulus).
pub fn noise_burst(fs: f32, ms: f32, seed: u64) -> Vec<f32> {
    let n = (ms * 0.001 * fs) as usize;
    let mut x = white(n, seed);
    let r = (0.005 * fs) as usize;
    for i in 0..r.min(n / 2) {
        let w = 0.5 - 0.5 * (std::f32::consts::PI * i as f32 / r as f32).cos();
        x[i] *= w;
        x[n - 1 - i] *= w;
    }
    set_rms_db(&mut x, -20.0);
    x
}

/// Synthetic footstep: heel thump (60–200 Hz, 40 ms decay) + scuff (2–6 kHz noise, 30 ms).
/// Peak-normalised to `peak_db`.
pub fn footstep(fs: f32, seed: u64, peak_db: f32) -> Vec<f32> {
    let n = (0.12 * fs) as usize;
    let mut thump = white(n, seed);
    filt(&mut thump, fs, FilterKind::LowPass, 200.0, 0.7);
    filt(&mut thump, fs, FilterKind::HighPass, 60.0, 0.7);
    let mut scuff = white(n, seed + 1);
    filt(&mut scuff, fs, FilterKind::HighPass, 2000.0, 0.7);
    filt(&mut scuff, fs, FilterKind::LowPass, 6000.0, 0.7);
    let mut x = vec![0.0; n];
    for i in 0..n {
        let t = i as f32 / fs;
        let et = (-t / 0.040).exp() * (1.0 - (-t / 0.002).exp());
        let es = if t > 0.004 { (-(t - 0.004) / 0.030).exp() } else { 0.0 };
        x[i] = 2.0 * thump[i] * et + scuff[i] * es;
    }
    let peak = x.iter().fold(0.0f32, |a, v| a.max(v.abs())).max(1e-9);
    let g = 10f32.powf(peak_db / 20.0) / peak;
    x.iter_mut().for_each(|v| *v *= g);
    x
}

/// Explosion: low-passed noise rumble with 1.5 s decay.
pub fn explosion(fs: f32, seed: u64, peak_db: f32) -> Vec<f32> {
    let n = (1.5 * fs) as usize;
    let mut x = pink(n, seed);
    filt(&mut x, fs, FilterKind::LowPass, 300.0, 0.7);
    for (i, v) in x.iter_mut().enumerate() {
        *v *= (-(i as f32 / fs) / 0.5).exp();
    }
    let peak = x.iter().fold(0.0f32, |a, v| a.max(v.abs())).max(1e-9);
    let g = 10f32.powf(peak_db / 20.0) / peak;
    x.iter_mut().for_each(|v| *v *= g);
    x
}

/// Gunshot: broadband crack + body, 200 ms.
pub fn gunshot(fs: f32, seed: u64, peak_db: f32) -> Vec<f32> {
    let n = (0.2 * fs) as usize;
    let mut x = white(n, seed);
    for (i, v) in x.iter_mut().enumerate() {
        *v *= (-(i as f32 / fs) / 0.03).exp();
    }
    let peak = x.iter().fold(0.0f32, |a, v| a.max(v.abs())).max(1e-9);
    let g = 10f32.powf(peak_db / 20.0) / peak;
    x.iter_mut().for_each(|v| *v *= g);
    x
}

/// Exponential sine sweep 20 Hz → fs/2·0.9 (Farina), `secs` long, −6 dBFS.
pub fn log_sweep(fs: f32, secs: f32) -> Vec<f32> {
    let n = (secs * fs) as usize;
    let (f1, f2) = (20.0f64, (fs as f64) * 0.45);
    let t = secs as f64;
    let k = (f2 / f1).ln();
    (0..n)
        .map(|i| {
            let ti = i as f64 / fs as f64;
            (0.5 * (2.0 * std::f64::consts::PI * f1 * t / k * ((ti * k / t).exp() - 1.0)).sin()) as f32
        })
        .collect()
}
