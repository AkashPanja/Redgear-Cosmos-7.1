//! Template-matching localisation model (`docs/DSP_MATHEMATICS.md §12`).
//!
//! NOT a validated perceptual model. It is a repeatable, objective proxy that checks whether
//! the binaural cues a listener relies on (ITD, ILD, monaural spectral gradients) point to the
//! intended direction. Listening tests remain the final judge (see `docs/TESTING.md`).

use realfft::RealFftPlanner;

use cosmos_engine::spatial::hrir_prep::HrtfAnalysis;
use cosmos_engine::spatial::HrirDataset;

use crate::signals::Rng;

/// Binaural cue features of a signal pair.
#[derive(Clone, Debug)]
pub struct Features {
    pub itd_us: f32,
    pub ild_db: Vec<f32>,
    /// positive spectral gradient profile per ear (4–16 kHz, 1/6 octave)
    pub sg: [Vec<f32>; 2],
    /// raw band levels per ear (dB) — used to derive `sg`
    pub level: [Vec<f32>; 2],
}

fn bands(lo: f32, hi: f32, frac: f32) -> Vec<(f32, f32)> {
    let mut v = Vec::new();
    let mut f = lo;
    let k = 2f32.powf(frac / 2.0);
    while f * k <= hi {
        v.push((f / k, f * k));
        f *= 2f32.powf(frac);
    }
    v
}

fn band_levels(spec: &[f32], fs: f32, nfft: usize, b: &[(f32, f32)]) -> Vec<f32> {
    b.iter()
        .map(|(lo, hi)| {
            let k0 = (lo * nfft as f32 / fs).ceil() as usize;
            let k1 = ((hi * nfft as f32 / fs).floor() as usize).min(spec.len() - 1).max(k0);
            let e: f32 = spec[k0..=k1].iter().sum::<f32>() / (k1 + 1 - k0) as f32;
            10.0 * e.max(1e-20).log10()
        })
        .collect()
}

/// Per-band dB offset applied to both ears' levels before features are derived (e.g. to move
/// signals rendered with raw HRIRs into the diffuse-field-equalised domain).
pub struct DfOffset {
    pub fs: f32,
    pub nfft: usize,
    pub db: Vec<f64>,
}

/// Extract features from a binaural signal.
pub fn features(l: &[f32], r: &[f32], fs: f32, df_subtract: Option<&DfOffset>) -> Features {
    let n = l.len().max(r.len());
    let nfft = (2 * n).next_power_of_two();
    let mut planner = RealFftPlanner::<f32>::new();
    let fft = planner.plan_fft_forward(nfft);
    let spec = |x: &[f32]| {
        let mut b = vec![0.0; nfft];
        b[..x.len()].copy_from_slice(x);
        let mut o = fft.make_output_vec();
        fft.process(&mut b, &mut o).unwrap();
        o
    };
    let (xl, xr) = (spec(l), spec(r));
    // ITD: cross-correlation of the < 1.5 kHz parts
    let cut = (1500.0 * nfft as f32 / fs) as usize;
    let mut cross: Vec<_> = xl.iter().zip(&xr).enumerate().map(|(k, (a, b))| if k <= cut { b * a.conj() } else { Default::default() }).collect();
    let inv = planner.plan_fft_inverse(nfft);
    let mut xc = vec![0.0; nfft];
    cross[0].im = 0.0;
    let last = cross.len() - 1;
    cross[last].im = 0.0;
    inv.process(&mut cross, &mut xc).unwrap();
    let maxlag = (0.001 * fs) as isize;
    let at = |lag: isize| xc[lag.rem_euclid(nfft as isize) as usize];
    let mut best = 0isize;
    for lag in -maxlag..=maxlag {
        if at(lag) > at(best) {
            best = lag;
        }
    }
    let (y0, y1, y2) = (at(best - 1), at(best), at(best + 1));
    let den = y0 - 2.0 * y1 + y2;
    let frac = if den.abs() > 1e-20 { (0.5 * (y0 - y2) / den).clamp(-0.5, 0.5) } else { 0.0 };
    let itd_us = (best as f32 + frac) / fs * 1e6;

    let pl: Vec<f32> = xl.iter().map(|c| c.norm_sqr()).collect();
    let pr: Vec<f32> = xr.iter().map(|c| c.norm_sqr()).collect();
    let ild_b = bands(250.0, 16_000.0, 1.0 / 3.0);
    let sg_b = bands(4000.0, 16_000.0, 1.0 / 6.0);
    let off = |b: &[(f32, f32)]| -> Vec<f32> {
        match df_subtract {
            None => vec![0.0; b.len()],
            Some(d) => b
                .iter()
                .map(|(lo, hi)| {
                    let fc = (lo * hi).sqrt();
                    let k = ((fc * d.nfft as f32 / d.fs) as usize).min(d.db.len() - 1);
                    d.db[k] as f32
                })
                .collect(),
        }
    };
    let ild: Vec<f32> = band_levels(&pl, fs, nfft, &ild_b).iter().zip(band_levels(&pr, fs, nfft, &ild_b)).map(|(a, b)| a - b).collect();
    let o = off(&sg_b);
    let lev = [
        band_levels(&pl, fs, nfft, &sg_b).iter().zip(&o).map(|(a, b)| a - b).collect::<Vec<f32>>(),
        band_levels(&pr, fs, nfft, &sg_b).iter().zip(&o).map(|(a, b)| a - b).collect::<Vec<f32>>(),
    ];
    let sg = [grad(&lev[0]), grad(&lev[1])];
    Features { itd_us, ild_db: ild, sg, level: lev }
}

fn grad(x: &[f32]) -> Vec<f32> {
    x.windows(2).map(|w| (w[1] - w[0]).max(0.0)).collect()
}

fn rms_diff(a: &[f32], b: &[f32]) -> f32 {
    let n = a.len().min(b.len()).max(1);
    (a.iter().zip(b).map(|(x, y)| (x - y) * (x - y)).sum::<f32>() / n as f32).sqrt()
}

/// Distance between two feature sets (weights documented in DSP_MATHEMATICS §12).
pub fn distance(a: &Features, b: &Features) -> f32 {
    (a.itd_us - b.itd_us).abs() / 40.0 + rms_diff(&a.ild_db, &b.ild_db) / 1.5 + 0.5 * (rms_diff(&a.sg[0], &b.sg[0]) + rms_diff(&a.sg[1], &b.sg[1])) / 1.0
}

pub struct Template {
    /// compass azimuth (+ right), elevation
    pub az: f32,
    pub el: f32,
    pub f: Features,
}

/// Build listener templates from an HRTF set: each measurement within `max_el` of the horizontal
/// plane, rendered with `stim`, in the diffuse-field-equalised domain. `perturb_db` > 0 adds a
/// fixed random ±perturb_db deviation per 1/6-octave band above 4 kHz (a "different listener").
pub fn templates(ds: &HrirDataset, a: &HrtfAnalysis, stim: &[f32], max_el: f32, perturb_db: f32, seed: u64) -> Vec<Template> {
    let df = DfOffset { fs: a.fs as f32, nfft: a.nfft, db: a.df_db.clone() };
    let mut out = Vec::new();
    let mut rng = Rng::new(seed);
    let nb = bands(4000.0, 16_000.0, 1.0 / 6.0).len();
    let pert: [Vec<f32>; 2] = [(0..nb).map(|_| rng.uniform() * perturb_db).collect(), (0..nb).map(|_| rng.uniform() * perturb_db).collect()];
    for m in 0..ds.count() {
        let [az, el, _] = ds.positions[m];
        if el.abs() > max_el {
            continue;
        }
        let l = conv(stim, ds.ear(m, 0));
        let r = conv(stim, ds.ear(m, 1));
        let mut f = features(&l, &r, ds.sample_rate, Some(&df));
        if perturb_db > 0.0 {
            for e in 0..2 {
                for (v, p) in f.level[e].iter_mut().zip(&pert[e]) {
                    *v += p;
                }
                f.sg[e] = grad(&f.level[e]);
            }
        }
        let compass = ((-az + 540.0) % 360.0) - 180.0;
        out.push(Template { az: compass, el, f });
    }
    out
}

/// Direct convolution (offline only).
pub fn conv(x: &[f32], h: &[f32]) -> Vec<f32> {
    let n = x.len() + h.len() - 1;
    let nfft = n.next_power_of_two();
    let mut planner = RealFftPlanner::<f32>::new();
    let fwd = planner.plan_fft_forward(nfft);
    let inv = planner.plan_fft_inverse(nfft);
    let mut a = vec![0.0; nfft];
    a[..x.len()].copy_from_slice(x);
    let mut b = vec![0.0; nfft];
    b[..h.len()].copy_from_slice(h);
    let mut sa = fwd.make_output_vec();
    let mut sb = fwd.make_output_vec();
    fwd.process(&mut a, &mut sa).unwrap();
    fwd.process(&mut b, &mut sb).unwrap();
    let mut p: Vec<_> = sa.iter().zip(&sb).map(|(x, y)| x * y).collect();
    let mut y = vec![0.0; nfft];
    inv.process(&mut p, &mut y).unwrap();
    y.truncate(n);
    y.iter_mut().for_each(|v| *v /= nfft as f32);
    y
}

/// Predicted (az, el) for a binaural signal.
pub fn predict(f: &Features, t: &[Template]) -> (f32, f32) {
    let best = t.iter().min_by(|a, b| distance(f, &a.f).partial_cmp(&distance(f, &b.f)).unwrap()).unwrap();
    (best.az, best.el)
}

/// Wrapped absolute angle difference in degrees.
pub fn ang_err(a: f32, b: f32) -> f32 {
    let d = (a - b).rem_euclid(360.0);
    d.min(360.0 - d)
}

/// Front/back confusion: target and prediction on opposite sides of the interaural axis
/// (targets within 15° of ±90° are excluded by the caller).
pub fn front_back_confused(target: f32, pred: f32) -> bool {
    target.to_radians().cos().signum() != pred.to_radians().cos().signum()
}

/// Lateral angle (deg, + right) of a compass azimuth at elevation 0.
pub fn lateral(az: f32) -> f32 {
    az.to_radians().sin().asin().to_degrees()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::signals::noise_burst;

    /// Raw KEMAR horizontal-plane measurements rendered with a *different* noise token must be
    /// classified to (nearly) the right direction by the matched templates.
    #[test]
    fn self_consistency_on_raw_hrirs() {
        let ds = HrirDataset::default_kemar();
        let a = HrtfAnalysis::new(&ds);
        let t = templates(&ds, &a, &noise_burst(ds.sample_rate, 250.0, 7), 20.0, 0.0, 0);
        let df = DfOffset { fs: a.fs as f32, nfft: a.nfft, db: a.df_db.clone() };
        let stim = noise_burst(ds.sample_rate, 250.0, 123);
        let (mut err, mut n, mut fb) = (0.0, 0, 0);
        for m in 0..ds.count() {
            let [az, el, _] = ds.positions[m];
            if el != 0.0 {
                continue;
            }
            let target = ((-az + 540.0) % 360.0) - 180.0;
            let f = features(&conv(&stim, ds.ear(m, 0)), &conv(&stim, ds.ear(m, 1)), ds.sample_rate, Some(&df));
            let (p, _) = predict(&f, &t);
            err += ang_err(target, p);
            n += 1;
            if (target.abs() - 90.0).abs() >= 15.0 && front_back_confused(target, p) {
                fb += 1;
            }
        }
        let mean = err / n as f32;
        eprintln!("self-test: {n} directions, mean error {mean:.2}°, fb {fb}");
        assert!(mean < 3.0 && fb == 0, "mean {mean}, fb {fb}");
    }

    #[test]
    fn ang_helpers() {
        assert_eq!(ang_err(170.0, -170.0), 20.0);
        assert!(front_back_confused(30.0, 150.0));
        assert!(!front_back_confused(30.0, 60.0));
        assert!((lateral(150.0) - 30.0).abs() < 1e-3);
    }
}
