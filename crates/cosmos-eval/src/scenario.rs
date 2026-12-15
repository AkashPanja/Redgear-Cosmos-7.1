//! Evaluation scenarios.
//!
//! 1. **Localisation sweep** — a 250 ms noise burst is panned (constant power) around the 7.1
//!    ring every 10°, rendered by each system and classified by the template model, using the
//!    matched listener (KEMAR) and a perturbed "different listener".
//! 2. **Footstep masking** — quiet footsteps behind-left under ambience, explosions and gunfire.
//!    The footstep and masker contributions at the ears are separated with the phase-inversion
//!    method (Hagerman & Olofsson 2004): y± = P(M ± F), F̂ = (y₊ − y₋)/2, M̂ = (y₊ + y₋)/2.
//!    Metrics are *ratios* (footstep-to-masker) so they are independent of playback loudness,
//!    plus the localisation of F̂ to check that direction survives the processing.

use cosmos_engine::spatial::hrir_prep::HrtfAnalysis;
use cosmos_engine::spatial::HrirDataset;
use cosmos_engine::Profile;

use crate::localization::{self as loc, Template};
use crate::render::{pan_ring, render, rms_db};
use crate::signals::*;

pub const FS: f32 = 48_000.0;

pub struct ListenerModels {
    pub matched: Vec<Template>,
    pub perturbed: Vec<Template>,
}

pub fn listener_models(max_el: f32) -> ListenerModels {
    let ds = HrirDataset::default_kemar();
    let a = HrtfAnalysis::new(&ds);
    let stim = noise_burst(FS, 250.0, 7);
    ListenerModels { matched: loc::templates(&ds, &a, &stim, max_el, 0.0, 0), perturbed: loc::templates(&ds, &a, &stim, max_el, 3.0, 99) }
}

#[derive(Clone, Debug, Default)]
pub struct LocResult {
    pub n: usize,
    pub mean_az_err: f32,
    pub mean_lat_err: f32,
    /// front/back confusion rate over targets ≥ 15° from the interaural axis
    pub fb_rate: f32,
    pub fb_n: usize,
    /// per target: (target az, predicted az)
    pub per_target: Vec<(f32, f32)>,
}

fn score(pairs: &[(f32, f32)]) -> LocResult {
    let n = pairs.len();
    let mut r = LocResult { n, per_target: pairs.to_vec(), ..Default::default() };
    let mut fb = 0;
    for &(t, p) in pairs {
        r.mean_az_err += loc::ang_err(t, p);
        r.mean_lat_err += (loc::lateral(t) - loc::lateral(p)).abs();
        if (t.abs() - 90.0).abs() >= 15.0 {
            r.fb_n += 1;
            if loc::front_back_confused(t, p) {
                fb += 1;
            }
        }
    }
    r.mean_az_err /= n as f32;
    r.mean_lat_err /= n as f32;
    r.fb_rate = fb as f32 / r.fb_n.max(1) as f32;
    r
}

/// Localisation sweep for one profile. Returns (matched, perturbed).
pub fn localization_sweep(profile: &Profile, models: &ListenerModels, step_deg: f32) -> (LocResult, LocResult) {
    let burst = noise_burst(FS, 250.0, 11);
    let pad = (0.15 * FS) as usize;
    let mut x = burst.clone();
    x.extend(std::iter::repeat_n(0.0, pad));
    let mut pm = Vec::new();
    let mut pp = Vec::new();
    let mut az = -180.0f32 + step_deg;
    while az <= 180.0 + 1e-3 {
        let input = pan_ring(&x, az, &profile.spatial.speaker_az);
        let y = render(profile, &input, FS, 256);
        let f = loc::features(&y[0], &y[1], FS, None);
        pm.push((az, loc::predict(&f, &models.matched).0));
        pp.push((az, loc::predict(&f, &models.perturbed).0));
        az += step_deg;
    }
    (score(&pm), score(&pp))
}

/// The footstep-masking scene (planar 8 ch, 6 s). Returns (masker, footsteps, onsets).
pub fn footstep_scene(footstep_az: f32, step_peak_db: f32, speaker_az: &[f32; 8]) -> ([Vec<f32>; 8], [Vec<f32>; 8], Vec<usize>) {
    let n = (6.0 * FS) as usize;
    let mut m: [Vec<f32>; 8] = Default::default();
    for (c, ch) in m.iter_mut().enumerate() {
        *ch = if c == 3 { vec![0.0; n] } else { let mut p = pink(n, 100 + c as u64); set_rms_db(&mut p, -45.0); p };
    }
    let add = |dst: &mut Vec<f32>, src: &[f32], at: usize, g: f32| {
        for (i, v) in src.iter().enumerate() {
            if at + i < dst.len() {
                dst[at + i] += g * v;
            }
        }
    };
    for (k, t) in [1.0f32, 3.6].iter().enumerate() {
        let e = explosion(FS, 200 + k as u64, -6.0);
        let at = (t * FS) as usize;
        add(&mut m[0], &e, at, 0.7);
        add(&mut m[2], &e, at, 0.7);
        add(&mut m[3], &e, at, 1.0);
    }
    for (k, t) in [2.0f32, 2.25, 2.5, 4.6, 4.8].iter().enumerate() {
        let g = gunshot(FS, 300 + k as u64, -10.0);
        add(&mut m[1], &g, (t * FS) as usize, 1.0);
    }
    let mut steps = vec![0.0; n];
    let mut onsets = Vec::new();
    let mut t = 0.3f32;
    let mut k = 0;
    while t < 5.7 {
        let s = footstep(FS, 400 + k, step_peak_db);
        let at = (t * FS) as usize;
        add(&mut steps, &s, at, 1.0);
        onsets.push(at);
        t += 0.45;
        k += 1;
    }
    let f = pan_ring(&steps, footstep_az, speaker_az);
    (m, f, onsets)
}

#[derive(Clone, Debug, Default)]
pub struct FootstepResult {
    /// footstep-to-masker ratio (dB) in 1–6 kHz during footstep windows, both ears summed
    pub fmr_band_db: f32,
    /// same, broadband
    pub fmr_broad_db: f32,
    /// FMR in windows that overlap loud events (explosion/gunfire tails)
    pub fmr_loud_db: f32,
    /// FMR in the other windows (masker = steady ambience only)
    pub fmr_quiet_db: f32,
    /// footstep power in its windows (broadband, both ears) relative to the mean power of the
    /// whole output (dB)
    pub step_re_mix_db: f32,
    /// output RMS (dBFS) of the full mix
    pub out_rms_db: f32,
    /// output peak (dBFS)
    pub out_peak_db: f32,
    /// predicted azimuth of the separated footsteps (matched / perturbed listener)
    pub step_pred_matched: f32,
    pub step_pred_perturbed: f32,
    /// separated footstep ITD (µs) and mean ILD (dB) 2–8 kHz
    pub step_itd_us: f32,
    pub step_ild_db: f32,
    /// separation residual: (M̂ − P(M)) relative to F̂ in the footstep windows, 1–6 kHz (dB);
    /// ≪ 0 means the phase-inversion separation is valid for this processor
    pub sep_residual_db: f32,
}

fn bandpass(x: &[f32], lo: f32, hi: f32) -> Vec<f32> {
    use cosmos_engine::dsp::biquad::{Biquad, Coefs, FilterKind};
    let mut y = x.to_vec();
    for _ in 0..2 {
        Biquad::new(Coefs::design(FilterKind::HighPass, FS as f64, lo as f64, 0.707, 0.0)).process(&mut y);
        Biquad::new(Coefs::design(FilterKind::LowPass, FS as f64, hi as f64, 0.707, 0.0)).process(&mut y);
    }
    y
}

fn window_energy(x: &[f32], onsets: &[usize], len: usize, sel: &dyn Fn(usize) -> bool) -> f64 {
    onsets
        .iter()
        .filter(|&&o| sel(o))
        .map(|&o| x[o.min(x.len())..(o + len).min(x.len())].iter().map(|v| (*v as f64).powi(2)).sum::<f64>())
        .sum()
}

pub fn footstep_eval(profile: &Profile, models: &ListenerModels, footstep_az: f32, step_peak_db: f32) -> FootstepResult {
    let (m, f, onsets) = footstep_scene(footstep_az, step_peak_db, &profile.spatial.speaker_az);
    let mix = |s: f32| -> [Vec<f32>; 8] { std::array::from_fn(|c| m[c].iter().zip(&f[c]).map(|(a, b)| a + s * b).collect()) };
    let yp = render(profile, &mix(1.0), FS, 256);
    let ym = render(profile, &mix(-1.0), FS, 256);
    let y0 = render(profile, &m, FS, 256);
    let fh: [Vec<f32>; 2] = std::array::from_fn(|e| yp[e].iter().zip(&ym[e]).map(|(a, b)| 0.5 * (a - b)).collect());
    let mh: [Vec<f32>; 2] = std::array::from_fn(|e| yp[e].iter().zip(&ym[e]).map(|(a, b)| 0.5 * (a + b)).collect());

    let win = (0.10 * FS) as usize;
    // loud windows: within 0.8 s after an explosion or 0.3 s after a gunshot
    let loud = |o: usize| {
        let t = o as f32 / FS;
        [1.0f32, 3.6].iter().any(|e| t >= *e && t < e + 0.8) || [2.0f32, 2.25, 2.5, 4.6, 4.8].iter().any(|g| t >= *g && t < g + 0.3)
    };
    let ratio = |lo: Option<(f32, f32)>, sel: &dyn Fn(usize) -> bool| -> f32 {
        let (mut ef, mut em) = (0.0, 0.0);
        for e in 0..2 {
            let (a, b) = match lo {
                Some((l, h)) => (bandpass(&fh[e], l, h), bandpass(&mh[e], l, h)),
                None => (fh[e].clone(), mh[e].clone()),
            };
            ef += window_energy(&a, &onsets, win, sel);
            em += window_energy(&b, &onsets, win, sel);
        }
        (10.0 * (ef / em.max(1e-30)).log10()) as f32
    };
    let all = |_: usize| true;
    // validity of the separation: M̂ − P(M) in the footstep windows (1–6 kHz) relative to F̂
    let (mut resid, mut fe) = (0.0, 0.0);
    for e in 0..2 {
        let d: Vec<f32> = mh[e].iter().zip(&y0[e]).map(|(a, b)| a - b).collect();
        resid += window_energy(&bandpass(&d, 1000.0, 6000.0), &onsets, win, &all);
        fe += window_energy(&bandpass(&fh[e], 1000.0, 6000.0), &onsets, win, &all);
    }
    let fmr_band_db = ratio(Some((1000.0, 6000.0)), &all);
    let fmr_broad_db = ratio(None, &all);
    let fmr_loud_db = ratio(Some((1000.0, 6000.0)), &loud);
    let quiet = |o: usize| !loud(o);
    let fmr_quiet_db = ratio(Some((1000.0, 6000.0)), &quiet);

    // localisation of the separated footsteps: concatenate the footstep windows
    let seg = (0.12 * FS) as usize;
    let cat = |x: &[f32]| -> Vec<f32> { onsets.iter().flat_map(|&o| x[o..(o + seg).min(x.len())].to_vec()).collect() };
    let (sl, sr) = (cat(&fh[0]), cat(&fh[1]));
    let feat = loc::features(&sl, &sr, FS, None);
    let ild: f32 = {
        let (bl, br) = (bandpass(&sl, 2000.0, 8000.0), bandpass(&sr, 2000.0, 8000.0));
        rms_db(&bl) - rms_db(&br)
    };
    let both: Vec<f32> = yp[0].iter().chain(&yp[1]).copied().collect();
    let step_pow = (0..2).map(|e| window_energy(&fh[e], &onsets, win, &all)).sum::<f64>() / (2 * onsets.len() * win) as f64;
    let mix_pow = both.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / both.len() as f64;
    let step_re_mix_db = (10.0 * (step_pow / mix_pow.max(1e-30)).log10()) as f32;
    FootstepResult {
        fmr_band_db,
        fmr_broad_db,
        fmr_loud_db,
        fmr_quiet_db,
        step_re_mix_db,
        out_rms_db: rms_db(&both),
        out_peak_db: 20.0 * both.iter().fold(0.0f32, |a, v| a.max(v.abs())).max(1e-9).log10(),
        step_pred_matched: loc::predict(&feat, &models.matched).0,
        step_pred_perturbed: loc::predict(&feat, &models.perturbed).0,
        step_itd_us: feat.itd_us,
        step_ild_db: ild,
        sep_residual_db: (10.0 * (resid / fe.max(1e-30)).log10()) as f32,
    }
}
