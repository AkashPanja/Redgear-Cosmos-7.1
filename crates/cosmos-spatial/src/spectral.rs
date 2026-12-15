//! Offline spectral helpers (f64): magnitude, smoothing, minimum phase, delays, ITD,
//! band-limited resampling. Never called from the audio thread.

use realfft::num_complex::Complex64;
use realfft::RealFftPlanner;

pub struct Spectral {
    pub n: usize,
    planner: RealFftPlanner<f64>,
}

impl Spectral {
    pub fn new(n: usize) -> Self {
        assert!(n.is_power_of_two());
        Self { n, planner: RealFftPlanner::new() }
    }

    pub fn bins(&self) -> usize {
        self.n / 2 + 1
    }

    pub fn rfft_n(&mut self, x: &[f64], n: usize) -> Vec<Complex64> {
        let f = self.planner.plan_fft_forward(n);
        let mut buf = vec![0.0; n];
        let m = x.len().min(n);
        buf[..m].copy_from_slice(&x[..m]);
        let mut out = f.make_output_vec();
        f.process(&mut buf, &mut out).expect("fft");
        out
    }

    pub fn irfft_n(&mut self, spec: &[Complex64], n: usize) -> Vec<f64> {
        let f = self.planner.plan_fft_inverse(n);
        let mut s = spec.to_vec();
        s[0].im = 0.0;
        let last = s.len() - 1;
        s[last].im = 0.0;
        let mut out = vec![0.0; n];
        f.process(&mut s, &mut out).expect("ifft");
        let k = 1.0 / n as f64;
        out.iter_mut().for_each(|v| *v *= k);
        out
    }

    pub fn rfft(&mut self, x: &[f64]) -> Vec<Complex64> {
        self.rfft_n(x, self.n)
    }
    pub fn irfft(&mut self, spec: &[Complex64]) -> Vec<f64> {
        let n = self.n;
        self.irfft_n(spec, n)
    }

    /// 20·log10|X| of an IR, floored at −200 dB.
    pub fn mag_db(&mut self, ir: &[f64]) -> Vec<f64> {
        self.rfft(ir).iter().map(|c| 20.0 * c.norm().max(1e-10).log10()).collect()
    }

    /// Minimum-phase spectrum from a dB magnitude (real cepstrum folding).
    pub fn min_phase(&mut self, db: &[f64]) -> Vec<Complex64> {
        let n = self.n;
        let ln: Vec<Complex64> = db.iter().map(|d| Complex64::new(d * std::f64::consts::LN_10 / 20.0, 0.0)).collect();
        let c = self.irfft(&ln);
        let mut f = vec![0.0; n];
        f[0] = c[0];
        for i in 1..n / 2 {
            f[i] = 2.0 * c[i];
        }
        f[n / 2] = c[n / 2];
        let lc = self.rfft(&f);
        lc.iter().map(|z| z.exp()).collect()
    }

    /// Multiply by e^{−jωd} (fractional delay of `d` samples).
    pub fn delay(&self, spec: &mut [Complex64], d: f64) {
        let n = self.n as f64;
        for (k, z) in spec.iter_mut().enumerate() {
            let ph = -2.0 * std::f64::consts::PI * k as f64 * d / n;
            *z *= Complex64::from_polar(1.0, ph);
        }
    }
}

/// Frequency (Hz) of bin `k` for FFT size `n`.
#[inline]
pub fn bin_freq(k: usize, n: usize, fs: f64) -> f64 {
    k as f64 * fs / n as f64
}

/// Fractional-octave smoothing of a dB curve (power average within ±frac/2 octave).
pub fn smooth_db(db: &[f64], n: usize, fs: f64, frac: f64) -> Vec<f64> {
    let pow: Vec<f64> = db.iter().map(|d| 10f64.powf(d / 10.0)).collect();
    // prefix sums for O(1) window averages
    let mut pre = vec![0.0; pow.len() + 1];
    for i in 0..pow.len() {
        pre[i + 1] = pre[i] + pow[i];
    }
    let k = 2f64.powf(frac / 2.0);
    (0..db.len())
        .map(|i| {
            let f = bin_freq(i, n, fs).max(fs / n as f64);
            let lo = ((f / k) * n as f64 / fs).floor().max(0.0) as usize;
            let hi = (((f * k) * n as f64 / fs).ceil() as usize).min(db.len() - 1).max(lo);
            let avg = (pre[hi + 1] - pre[lo]) / (hi + 1 - lo) as f64;
            10.0 * avg.max(1e-20).log10()
        })
        .collect()
}

/// Interaural time difference in samples (positive = left ear leads = source on the left),
/// from the cross-correlation of the ≤1.5 kHz parts, with parabolic peak interpolation.
pub fn itd_samples(sp: &mut Spectral, left: &[f64], right: &[f64], fs: f64) -> f64 {
    let n = sp.n;
    let l = sp.rfft(left);
    let r = sp.rfft(right);
    let cutoff = 1500.0;
    // cross-spectrum R·conj(L): peak at lag τ where right(t) ≈ left(t−τ) → τ>0 means left leads
    let cross: Vec<Complex64> = l
        .iter()
        .zip(&r)
        .enumerate()
        .map(|(k, (a, b))| {
            let f = bin_freq(k, n, fs);
            let w = if f <= cutoff { 1.0 } else if f < 2.0 * cutoff { 0.5 * (1.0 + (std::f64::consts::PI * (f - cutoff) / cutoff).cos()) } else { 0.0 };
            b * a.conj() * w
        })
        .collect();
    let xc = sp.irfft(&cross);
    let max_lag = (0.0011 * fs).ceil() as isize;
    let at = |lag: isize| -> f64 { xc[lag.rem_euclid(n as isize) as usize] };
    let mut best = 0isize;
    for lag in -max_lag..=max_lag {
        if at(lag) > at(best) {
            best = lag;
        }
    }
    let (y0, y1, y2) = (at(best - 1), at(best), at(best + 1));
    let den = y0 - 2.0 * y1 + y2;
    let frac = if den.abs() > 1e-12 { 0.5 * (y0 - y2) / den } else { 0.0 };
    best as f64 + frac.clamp(-0.5, 0.5)
}

/// Index of the first sample ≥ −20 dB of the peak (onset).
pub fn onset(x: &[f64]) -> usize {
    let peak = x.iter().fold(0.0f64, |a, v| a.max(v.abs()));
    let thr = peak * 0.1;
    x.iter().position(|v| v.abs() >= thr).unwrap_or(0)
}

/// Band-limited resampling of a short IR by spectral zero-padding/truncation.
pub fn resample_ir(x: &[f64], fs_in: f64, fs_out: f64) -> Vec<f64> {
    if (fs_in - fs_out).abs() < 0.5 {
        return x.to_vec();
    }
    // choose n_in so that n_out = n_in·fs_out/fs_in is an integer (works for 44.1↔48↔96 kHz)
    let g = gcd(fs_in.round() as u64, fs_out.round() as u64);
    let (a, b) = ((fs_in.round() as u64 / g) as usize, (fs_out.round() as u64 / g) as usize);
    let mut n_in = a;
    while n_in < x.len() * 2 {
        n_in += a;
    }
    let n_out = n_in / a * b;
    let mut planner = RealFftPlanner::<f64>::new();
    let fwd = planner.plan_fft_forward(n_in);
    let mut buf = vec![0.0; n_in];
    buf[..x.len()].copy_from_slice(x);
    let mut spec = fwd.make_output_vec();
    fwd.process(&mut buf, &mut spec).unwrap();
    let inv = planner.plan_fft_inverse(n_out);
    let mut spec2 = inv.make_input_vec();
    let m = spec.len().min(spec2.len());
    spec2[..m].copy_from_slice(&spec[..m]);
    let last = spec2.len() - 1;
    spec2[0].im = 0.0;
    spec2[last].im = 0.0;
    let mut out = vec![0.0; n_out];
    inv.process(&mut spec2, &mut out).unwrap();
    let k = 1.0 / n_in as f64; // keeps sample amplitude
    let want = (x.len() as f64 * fs_out / fs_in).ceil() as usize;
    out.truncate(want);
    out.iter_mut().for_each(|v| *v *= k);
    out
}

fn gcd(a: u64, b: u64) -> u64 {
    if b == 0 {
        a
    } else {
        gcd(b, a % b)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn min_phase_preserves_magnitude_and_is_front_loaded() {
        let mut sp = Spectral::new(1024);
        // a delayed, smeared IR
        let mut ir = vec![0.0; 1024];
        ir[100] = 1.0;
        ir[110] = -0.5;
        ir[130] = 0.25;
        let db = sp.mag_db(&ir);
        let mp = sp.min_phase(&db);
        let t = sp.irfft(&mp);
        let db2 = sp.mag_db(&t);
        for k in 0..db.len() {
            assert!((db[k] - db2[k]).abs() < 0.01);
        }
        let e: f64 = t.iter().map(|v| v * v).sum();
        let e_head: f64 = t[..40].iter().map(|v| v * v).sum();
        assert!(e_head / e > 0.95);
    }

    #[test]
    fn itd_detects_delay() {
        let mut sp = Spectral::new(1024);
        let fs = 48_000.0;
        let mut l = vec![0.0; 1024];
        let mut r = vec![0.0; 1024];
        // band-limited pulse, right ear delayed by 20.4 samples
        let mut spec_l = sp.rfft(&{
            let mut v = vec![0.0; 1024];
            v[50] = 1.0;
            v
        });
        let mut spec_r = spec_l.clone();
        sp.delay(&mut spec_r, 20.4);
        for (k, z) in spec_l.iter_mut().enumerate() {
            if bin_freq(k, 1024, fs) > 4000.0 {
                *z = Default::default();
            }
        }
        for (k, z) in spec_r.iter_mut().enumerate() {
            if bin_freq(k, 1024, fs) > 4000.0 {
                *z = Default::default();
            }
        }
        l.copy_from_slice(&sp.irfft(&spec_l));
        r.copy_from_slice(&sp.irfft(&spec_r));
        let itd = itd_samples(&mut sp, &l, &r, fs);
        assert!((itd - 20.4).abs() < 0.3, "{itd}");
    }

    #[test]
    fn resample_keeps_sine_amplitude() {
        let x: Vec<f64> = (0..441).map(|i| (2.0 * std::f64::consts::PI * 1000.0 * i as f64 / 44_100.0).sin()).collect();
        let y = resample_ir(&x, 44_100.0, 48_000.0);
        assert_eq!(y.len(), 480);
        // compare in the middle (edges see wrap-around)
        for i in 100..380 {
            let expect = (2.0 * std::f64::consts::PI * 1000.0 * i as f64 / 48_000.0).sin();
            assert!((y[i] - expect).abs() < 0.02, "{i} {} {}", y[i], expect);
        }
    }
}
