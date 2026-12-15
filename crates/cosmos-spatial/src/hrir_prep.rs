//! HRIR preparation pipeline (`docs/DSP_MATHEMATICS.md §11`). Runs on a worker thread.

use crate::layout::{SpatialParams, Speaker, SPEAKERS};
use crate::sofa::{sph_to_unit, HrirDataset};
use crate::spectral::{bin_freq, itd_samples, onset, resample_ir, smooth_db, Spectral};

/// Fixed delay (samples) given to the near ear so fractional ITDs stay causal.
pub const BASE_DELAY: f64 = 8.0;

/// Per-dataset analysis, independent of user settings; build once per HRTF choice.
pub struct HrtfAnalysis {
    pub fs: f64,
    pub nfft: usize,
    pub name: String,
    pub dirs: Vec<[f64; 3]>,
    /// Lateral angle (deg) per measurement, + = left.
    pub lateral: Vec<f64>,
    /// Area weight per measurement.
    pub weight: Vec<f64>,
    /// dB magnitude per (m, ear): index `m*2+ear`.
    pub mag: Vec<Vec<f64>>,
    /// Diffuse-field dB (smoothed, range-limited), common to both ears.
    pub df_db: Vec<f64>,
    /// ITD in samples per measurement (+ = left leads).
    pub itd: Vec<f64>,
}

impl HrtfAnalysis {
    pub fn new(ds: &HrirDataset) -> Self {
        let fs = ds.sample_rate as f64;
        let nfft = (ds.len * 4).next_power_of_two().max(2048);
        let mut sp = Spectral::new(nfft);
        let m = ds.count();
        let dirs: Vec<[f64; 3]> = ds.positions.iter().map(|p| sph_to_unit(p[0], p[1]).map(|v| v as f64)).collect();
        let lateral = dirs.iter().map(|u| u[1].clamp(-1.0, 1.0).asin().to_degrees()).collect();
        let mut mag = Vec::with_capacity(m * 2);
        let mut itd = Vec::with_capacity(m);
        for mi in 0..m {
            let l: Vec<f64> = ds.ear(mi, 0).iter().map(|&v| v as f64).collect();
            let r: Vec<f64> = ds.ear(mi, 1).iter().map(|&v| v as f64).collect();
            mag.push(sp.mag_db(&l));
            mag.push(sp.mag_db(&r));
            itd.push(itd_samples(&mut sp, &l, &r, fs));
        }
        // Area weights: square of mean angular distance to the 4 nearest neighbours.
        let weight: Vec<f64> = (0..m)
            .map(|i| {
                let mut d: Vec<f64> = (0..m).filter(|&j| j != i).map(|j| angle(&dirs[i], &dirs[j])).collect();
                d.sort_by(|a, b| a.partial_cmp(b).unwrap());
                let k = d.len().min(4).max(1);
                let mean = d[..k].iter().sum::<f64>() / k as f64;
                mean * mean
            })
            .collect();
        // Diffuse-field power average.
        let bins = nfft / 2 + 1;
        let mut p = vec![0.0f64; bins];
        let wsum: f64 = weight.iter().sum::<f64>() * 2.0;
        for mi in 0..m {
            for e in 0..2 {
                for (k, d) in mag[mi * 2 + e].iter().enumerate() {
                    p[k] += weight[mi] * 10f64.powf(d / 10.0);
                }
            }
        }
        let mut df: Vec<f64> = p.iter().map(|v| 10.0 * (v / wsum).max(1e-20).log10()).collect();
        df = smooth_db(&df, nfft, fs, 1.0 / 3.0);
        let max = df.iter().cloned().fold(f64::MIN, f64::max);
        df.iter_mut().for_each(|d| *d = d.max(max - 20.0));
        Self { fs, nfft, name: ds.name.clone(), dirs, lateral, weight, mag, df_db: df, itd }
    }

    /// Indices and weights of up to 3 nearest measurements (inverse angular distance).
    fn neighbours(&self, u: &[f64; 3]) -> Vec<(usize, f64)> {
        let mut d: Vec<(usize, f64)> = self.dirs.iter().enumerate().map(|(i, v)| (i, angle(u, v))).collect();
        d.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap());
        if d[0].1 < 1e-4 {
            return vec![(d[0].0, 1.0)];
        }
        let k = 3.min(d.len());
        let ws: Vec<f64> = d[..k].iter().map(|x| 1.0 / (x.1 + 1e-6)).collect();
        let sum: f64 = ws.iter().sum();
        d[..k].iter().zip(ws).map(|(x, w)| (x.0, w / sum)).collect()
    }
}

/// Great-circle angle between unit vectors (radians).
fn angle(a: &[f64; 3], b: &[f64; 3]) -> f64 {
    (a[0] * b[0] + a[1] * b[1] + a[2] * b[2]).clamp(-1.0, 1.0).acos()
}

/// Settings that shape the generated filters.
#[derive(Clone, Debug)]
pub struct PrepConfig {
    pub fs_out: f64,
    /// Direct IR length at `fs_out`.
    pub ir_len: usize,
    pub width: f64,
    pub enhance: f64,
    pub diffuse_eq: bool,
    pub distance_m: f64,
    pub room_amount: f64,
    /// Room width (y), depth (x), height (z) in metres; ears 1.2 m above the floor.
    pub room: [f64; 3],
}

impl PrepConfig {
    pub fn from_params(p: &SpatialParams, fs_out: f64) -> Self {
        Self {
            fs_out,
            ir_len: ((p.ir_len.clamp(128, 2048) as f64) * fs_out / 48_000.0).round() as usize,
            width: p.width.clamp(0.5, 1.5) as f64,
            enhance: p.spectral_enhance.clamp(0.5, 2.5) as f64,
            diffuse_eq: p.diffuse_eq,
            distance_m: p.distance_m.clamp(0.5, 5.0) as f64,
            room_amount: p.room_amount.clamp(0.0, 1.0) as f64,
            room: [4.5, 5.5, 2.8],
        }
    }
}

/// Final per-speaker binaural IRs at the output sample rate.
#[derive(Clone, Debug)]
pub struct SpeakerIrs {
    pub fs: f64,
    pub len: usize,
    /// `ir[speaker][ear]`; the LFE entry is all zeros (LFE bypasses HRTF).
    pub ir: Vec<[Vec<f32>; 2]>,
    /// Delay of the near-ear onset in samples at `fs` (bass path is delayed to match).
    pub base_delay: usize,
    pub description: String,
}

/// Build one direction's HRIR pair (time domain, dataset rate, length nfft) with optional extra
/// dB tilt applied to the magnitude (used for reflection absorption).
fn build_direction(a: &HrtfAnalysis, sp: &mut Spectral, u: &[f64; 3], cfg: &PrepConfig, tilt: Option<&[f64]>) -> [Vec<f64>; 2] {
    let nb = a.nfft / 2 + 1;
    let nbrs = a.neighbours(u);
    let mut db = [vec![0.0f64; nb], vec![0.0f64; nb]];
    let mut itd = 0.0;
    for &(i, w) in &nbrs {
        for e in 0..2 {
            for k in 0..nb {
                db[e][k] += w * a.mag[i * 2 + e][k];
            }
        }
        itd += w * a.itd[i];
    }
    if cfg.diffuse_eq {
        for e in 0..2 {
            for k in 0..nb {
                db[e][k] -= a.df_db[k];
            }
        }
    }
    // spectral-cue contrast enhancement relative to the cone-of-confusion mean
    if (cfg.enhance - 1.0).abs() > 1e-3 {
        let lat = u[1].clamp(-1.0, 1.0).asin().to_degrees();
        let members: Vec<usize> = (0..a.dirs.len()).filter(|&m| (a.lateral[m] - lat).abs() < 6.0).collect();
        if members.len() >= 4 {
            let wsum: f64 = members.iter().map(|&m| a.weight[m]).sum();
            for e in 0..2 {
                let mut mean = vec![0.0f64; nb];
                for &m in &members {
                    let w = a.weight[m] / wsum;
                    for k in 0..nb {
                        let v = a.mag[m * 2 + e][k] - if cfg.diffuse_eq { a.df_db[k] } else { 0.0 };
                        mean[k] += w * v;
                    }
                }
                let mean = smooth_db(&mean, a.nfft, a.fs, 1.0 / 6.0);
                for k in 0..nb {
                    let f = bin_freq(k, a.nfft, a.fs);
                    let s = ramp(f, 1000.0, 3000.0) * (1.0 - ramp(f, 16_000.0, 20_000.0));
                    let alpha = 1.0 + (cfg.enhance - 1.0) * s;
                    db[e][k] = (mean[k] + alpha * (db[e][k] - mean[k])).clamp(-60.0, 24.0);
                }
            }
        }
    }
    if let Some(t) = tilt {
        for e in 0..2 {
            for k in 0..nb {
                db[e][k] += t[k];
            }
        }
    }
    let itd = itd * cfg.width;
    let (dl, dr) = if itd >= 0.0 { (BASE_DELAY, BASE_DELAY + itd) } else { (BASE_DELAY - itd, BASE_DELAY) };
    let mut out = [Vec::new(), Vec::new()];
    for (e, d) in [(0usize, dl), (1, dr)] {
        let mut h = sp.min_phase(&db[e]);
        sp.delay(&mut h, d);
        out[e] = sp.irfft(&h);
    }
    out
}

fn ramp(f: f64, a: f64, b: f64) -> f64 {
    if f <= a {
        0.0
    } else if f >= b {
        1.0
    } else {
        0.5 - 0.5 * (std::f64::consts::PI * (f - a) / (b - a)).cos()
    }
}

/// Generate the 8 virtual-speaker BRIRs (direct + optional early reflections).
pub fn build_speaker_irs(a: &HrtfAnalysis, params: &SpatialParams, cfg: &PrepConfig) -> SpeakerIrs {
    let mut sp = Spectral::new(a.nfft);
    let fs = a.fs;
    let c_sound = 343.0;
    let direct_len = (cfg.ir_len as f64 * fs / cfg.fs_out).ceil() as usize;
    let room_extra = if cfg.room_amount > 0.0 { (0.030 * fs) as usize } else { 0 };
    let total = direct_len + room_extra;
    let fade = 32usize.min(direct_len / 4);
    // absorption tilt for reflections: 1st-order low-pass at 6 kHz
    let tilt: Vec<f64> = (0..a.nfft / 2 + 1).map(|k| -10.0 * (1.0 + (bin_freq(k, a.nfft, fs) / 6000.0).powi(2)).log10()).collect();

    let mut irs: Vec<[Vec<f64>; 2]> = Vec::with_capacity(8);
    for spk in SPEAKERS {
        if spk == Speaker::LFE {
            irs.push([vec![0.0; total], vec![0.0; total]]);
            continue;
        }
        let (az_c, el) = params.direction(spk.index());
        let u = sph_to_unit(-az_c, el).map(|v| v as f64); // compass → SOFA azimuth
        let d = build_direction(a, &mut sp, &u, cfg, None);
        let mut pair = [vec![0.0; total], vec![0.0; total]];
        for e in 0..2 {
            for i in 0..direct_len {
                let w = if i + fade >= direct_len { 0.5 + 0.5 * (std::f64::consts::PI * (i + fade - direct_len) as f64 / fade as f64).cos() } else { 1.0 };
                pair[e][i] = d[e][i] * w;
            }
        }
        if cfg.room_amount > 0.0 {
            let r = cfg.distance_m.min(cfg.room[0].min(cfg.room[1]) * 0.45);
            let p = [u[0] * r, u[1] * r, u[2] * r];
            let (hx, hy) = (cfg.room[1] / 2.0, cfg.room[0] / 2.0);
            let (floor, ceil) = (-1.2, cfg.room[2] - 1.2);
            let images = [
                [2.0 * hx - p[0], p[1], p[2]],
                [-2.0 * hx - p[0], p[1], p[2]],
                [p[0], 2.0 * hy - p[1], p[2]],
                [p[0], -2.0 * hy - p[1], p[2]],
                [p[0], p[1], 2.0 * ceil - p[2]],
                [p[0], p[1], 2.0 * floor - p[2]],
            ];
            let rho = 0.7;
            for img in images {
                let dist = (img[0] * img[0] + img[1] * img[1] + img[2] * img[2]).sqrt();
                let ui = [img[0] / dist, img[1] / dist, img[2] / dist];
                let delay = ((dist - r) / c_sound * fs).round() as usize;
                let amp = cfg.room_amount * rho * r / dist;
                let refl = build_direction(a, &mut sp, &ui, cfg, Some(&tilt));
                for e in 0..2 {
                    for i in 0..direct_len {
                        let w = if i + fade >= direct_len { 0.5 + 0.5 * (std::f64::consts::PI * (i + fade - direct_len) as f64 / fade as f64).cos() } else { 1.0 };
                        if delay + i < total {
                            pair[e][delay + i] += amp * refl[e][i] * w;
                        }
                    }
                }
            }
        }
        irs.push(pair);
    }

    // Normalise: centre speaker's 200–500 Hz response = 0 dB (matches the bass bypass path).
    let fc = &irs[Speaker::FC.index()];
    let mut acc = 0.0f64;
    let mut cnt = 0.0f64;
    for e in 0..2 {
        let db = sp.mag_db(&fc[e]);
        for (k, d) in db.iter().enumerate() {
            let f = bin_freq(k, a.nfft, fs);
            if (200.0..=500.0).contains(&f) {
                acc += d;
                cnt += 1.0;
            }
        }
    }
    // resample_ir keeps sample amplitude; an IR must keep its frequency response → × fs_in/fs_out
    let norm = 10f64.powf(-(acc / cnt.max(1.0)) / 20.0) * fs / cfg.fs_out;

    let mut out = Vec::with_capacity(8);
    let mut len_out = 0;
    for pair in irs {
        let l = resample_ir(&pair[0], fs, cfg.fs_out);
        let r = resample_ir(&pair[1], fs, cfg.fs_out);
        len_out = l.len();
        out.push([l.iter().map(|v| (v * norm) as f32).collect(), r.iter().map(|v| (v * norm) as f32).collect()]);
    }
    let base_delay = (BASE_DELAY * cfg.fs_out / fs).round() as usize;
    SpeakerIrs {
        fs: cfg.fs_out,
        len: len_out,
        ir: out,
        base_delay,
        description: format!(
            "{} | DFE {} | α {:.2} | width {:.2} | room {:.2} @ {:.1} m",
            a.name,
            if cfg.diffuse_eq { "on" } else { "off" },
            cfg.enhance,
            cfg.width,
            cfg.room_amount,
            cfg.distance_m
        ),
    }
}

/// Convenience: measure the onset of each ear in an IR pair (samples).
pub fn pair_onsets(ir: &[Vec<f32>; 2]) -> (usize, usize) {
    let l: Vec<f64> = ir[0].iter().map(|&v| v as f64).collect();
    let r: Vec<f64> = ir[1].iter().map(|&v| v as f64).collect();
    (onset(&l), onset(&r))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn energy(x: &[f32]) -> f32 {
        x.iter().map(|v| v * v).sum()
    }

    #[test]
    fn speakers_have_correct_lateral_cues() {
        let ds = HrirDataset::default_kemar();
        let a = HrtfAnalysis::new(&ds);
        let p = SpatialParams { room_amount: 0.0, ..Default::default() };
        let cfg = PrepConfig::from_params(&p, 48_000.0);
        let irs = build_speaker_irs(&a, &p, &cfg);
        assert_eq!(irs.ir.len(), 8);
        // SR (+90 compass, right): right ear louder and earlier
        let sr = &irs.ir[Speaker::SR.index()];
        assert!(energy(&sr[1]) > 3.0 * energy(&sr[0]));
        let (ol, or) = pair_onsets(sr);
        assert!(ol > or + 20, "onsets {ol} {or}");
        // SL mirror
        let sl = &irs.ir[Speaker::SL.index()];
        assert!(energy(&sl[0]) > 3.0 * energy(&sl[1]));
        // centre roughly symmetric
        let c = &irs.ir[Speaker::FC.index()];
        let ratio = energy(&c[0]) / energy(&c[1]);
        assert!((0.7..1.4).contains(&ratio), "{ratio}");
        // ITD of a lateral source ≈ 0.6–0.8 ms
        let itd_ms = (ol as f64 - or as f64) / 48.0;
        assert!((0.5..0.9).contains(&itd_ms), "{itd_ms}");
    }

    #[test]
    fn width_scales_itd() {
        let ds = HrirDataset::default_kemar();
        let a = HrtfAnalysis::new(&ds);
        let base = SpatialParams { room_amount: 0.0, ..Default::default() };
        let wide = SpatialParams { width: 1.3, ..base.clone() };
        let i1 = build_speaker_irs(&a, &base, &PrepConfig::from_params(&base, 48_000.0));
        let i2 = build_speaker_irs(&a, &wide, &PrepConfig::from_params(&wide, 48_000.0));
        let (l1, r1) = pair_onsets(&i1.ir[Speaker::SR.index()]);
        let (l2, r2) = pair_onsets(&i2.ir[Speaker::SR.index()]);
        let d1 = l1 as f64 - r1 as f64;
        let d2 = l2 as f64 - r2 as f64;
        assert!((d2 / d1 - 1.3).abs() < 0.1, "{d1} {d2}");
    }
}
