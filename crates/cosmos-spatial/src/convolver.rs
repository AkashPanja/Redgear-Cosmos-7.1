//! Uniform partitioned overlap-save convolution, N inputs → 2 ears
//! (`docs/DSP_MATHEMATICS.md §10`). `process_block` is allocation- and lock-free.

use std::sync::Arc;

use realfft::num_complex::Complex32;
use realfft::{ComplexToReal, RealFftPlanner, RealToComplex};

use crate::hrir_prep::SpeakerIrs;

/// Frequency-domain filter partitions for `nch` inputs × 2 ears. Built off the audio thread.
pub struct FilterSet {
    pub block: usize,
    pub parts: usize,
    pub nch: usize,
    /// index `((ch*2 + ear)*parts + p)*(block+1) + bin`
    spec: Vec<Complex32>,
    /// Which input channels have non-zero filters.
    pub active: [bool; 8],
    pub base_delay: usize,
    pub description: String,
}

impl FilterSet {
    pub fn from_irs(irs: &SpeakerIrs, block: usize) -> Self {
        let nch = irs.ir.len().min(8);
        let parts = irs.len.div_ceil(block).max(1);
        let bins = block + 1;
        let mut planner = RealFftPlanner::<f32>::new();
        let fft = planner.plan_fft_forward(2 * block);
        let mut spec = vec![Complex32::default(); nch * 2 * parts * bins];
        let mut tbuf = vec![0.0f32; 2 * block];
        let mut out = fft.make_output_vec();
        let mut active = [false; 8];
        for ch in 0..nch {
            for ear in 0..2 {
                let ir = &irs.ir[ch][ear];
                if ir.iter().any(|v| *v != 0.0) {
                    active[ch] = true;
                }
                for p in 0..parts {
                    tbuf.fill(0.0);
                    let s = p * block;
                    let e = (s + block).min(ir.len());
                    if s < e {
                        tbuf[..e - s].copy_from_slice(&ir[s..e]);
                    }
                    fft.process(&mut tbuf, &mut out).unwrap();
                    let o = ((ch * 2 + ear) * parts + p) * bins;
                    spec[o..o + bins].copy_from_slice(&out);
                }
            }
        }
        Self { block, parts, nch, spec, active, base_delay: irs.base_delay, description: irs.description.clone() }
    }

    #[inline]
    fn part(&self, ch: usize, ear: usize, p: usize) -> &[Complex32] {
        let bins = self.block + 1;
        let o = ((ch * 2 + ear) * self.parts + p) * bins;
        &self.spec[o..o + bins]
    }
}

pub struct Convolver {
    block: usize,
    bins: usize,
    nch: usize,
    max_parts: usize,
    fwd: Arc<dyn RealToComplex<f32>>,
    inv: Arc<dyn ComplexToReal<f32>>,
    /// last 2B input samples per channel
    hist: Vec<f32>,
    /// frequency-domain delay line `[ch][slot][bin]`
    fdl: Vec<Complex32>,
    head: usize,
    /// consecutive silent blocks per channel (skip MACs once the FDL is all zeros)
    silent: [usize; 8],
    acc: [Vec<Complex32>; 2],
    acc_b: [Vec<Complex32>; 2],
    tbuf: Vec<f32>,
    tout: Vec<f32>,
    scratch_f: Vec<Complex32>,
    scratch_i: Vec<Complex32>,
}

impl Convolver {
    /// `max_parts`: largest filter length (in blocks) this instance will ever use.
    pub fn new(nch: usize, block: usize, max_parts: usize) -> Self {
        let mut planner = RealFftPlanner::<f32>::new();
        let fwd = planner.plan_fft_forward(2 * block);
        let inv = planner.plan_fft_inverse(2 * block);
        let bins = block + 1;
        Self {
            block,
            bins,
            nch,
            max_parts,
            scratch_f: fwd.make_scratch_vec(),
            scratch_i: inv.make_scratch_vec(),
            fwd,
            inv,
            hist: vec![0.0; nch * 2 * block],
            fdl: vec![Complex32::default(); nch * max_parts * bins],
            head: 0,
            silent: [usize::MAX / 2; 8],
            acc: [vec![Complex32::default(); bins], vec![Complex32::default(); bins]],
            acc_b: [vec![Complex32::default(); bins], vec![Complex32::default(); bins]],
            tbuf: vec![0.0; 2 * block],
            tout: vec![0.0; 2 * block],
        }
    }

    pub fn block(&self) -> usize {
        self.block
    }
    pub fn max_parts(&self) -> usize {
        self.max_parts
    }

    pub fn reset(&mut self) {
        self.hist.fill(0.0);
        self.fdl.fill(Complex32::default());
        self.silent = [usize::MAX / 2; 8];
    }

    fn accumulate(&self, f: &FilterSet, acc: &mut [Vec<Complex32>; 2]) {
        let bins = self.bins;
        for a in acc.iter_mut() {
            a.fill(Complex32::default());
        }
        let parts = f.parts.min(self.max_parts);
        for ch in 0..self.nch.min(f.nch) {
            if !f.active[ch] || self.silent[ch] > parts {
                continue;
            }
            for p in 0..parts {
                let slot = (self.head + self.max_parts - p) % self.max_parts;
                let x = &self.fdl[(ch * self.max_parts + slot) * bins..(ch * self.max_parts + slot + 1) * bins];
                for (ear, a) in acc.iter_mut().enumerate() {
                    let h = f.part(ch, ear, p);
                    for k in 0..bins {
                        a[k] += x[k] * h[k];
                    }
                }
            }
        }
    }

    fn inverse(&mut self, ear_spec: &mut [Complex32], out: &mut [f32]) {
        ear_spec[0].im = 0.0;
        ear_spec[self.bins - 1].im = 0.0;
        let _ = self.inv.process_with_scratch(ear_spec, &mut self.tout, &mut self.scratch_i);
        let k = 1.0 / (2 * self.block) as f32;
        for (o, v) in out.iter_mut().zip(&self.tout[self.block..]) {
            *o = v * k;
        }
    }

    /// Convolve one block. `input(ch)` yields the B new samples of channel `ch`.
    /// `fade_from`: if set, output is crossfaded from that filter set to `f` over the block.
    pub fn process_block<'a>(&mut self, input: impl Fn(usize) -> &'a [f32], f: &FilterSet, fade_from: Option<&FilterSet>, out_l: &mut [f32], out_r: &mut [f32]) {
        let b = self.block;
        let bins = self.bins;
        self.head = (self.head + 1) % self.max_parts;
        for ch in 0..self.nch {
            let x = input(ch);
            let silent = x.iter().all(|v| *v == 0.0);
            self.silent[ch] = if silent { self.silent[ch].saturating_add(1) } else { 0 };
            let h = &mut self.hist[ch * 2 * b..(ch + 1) * 2 * b];
            h.copy_within(b.., 0);
            h[b..].copy_from_slice(&x[..b]);
            let slot = (ch * self.max_parts + self.head) * bins;
            if self.silent[ch] > self.max_parts + 1 {
                continue; // FDL slot is already zero from earlier silent blocks
            }
            if silent && h.iter().all(|v| *v == 0.0) {
                self.fdl[slot..slot + bins].fill(Complex32::default());
                continue;
            }
            self.tbuf.copy_from_slice(h);
            let _ = self.fwd.process_with_scratch(&mut self.tbuf, &mut self.fdl[slot..slot + bins], &mut self.scratch_f);
        }
        let mut acc = std::mem::take(&mut self.acc);
        self.accumulate(f, &mut acc);
        self.inverse(&mut acc[0], out_l);
        self.inverse(&mut acc[1], out_r);
        if let Some(old) = fade_from {
            let mut acc_b = std::mem::take(&mut self.acc_b);
            self.accumulate(old, &mut acc_b);
            // reuse acc buffers' time-domain via temporary outputs in tbuf
            let mut tmp_l = std::mem::take(&mut self.tbuf);
            {
                let (ol, or) = tmp_l.split_at_mut(b);
                self.inverse(&mut acc_b[0], ol);
                self.inverse(&mut acc_b[1], &mut or[..b]);
                for i in 0..b {
                    let w = (i as f32 + 0.5) / b as f32;
                    out_l[i] = w * out_l[i] + (1.0 - w) * ol[i];
                    out_r[i] = w * out_r[i] + (1.0 - w) * or[i];
                }
            }
            self.tbuf = tmp_l;
            self.acc_b = acc_b;
        }
        self.acc = acc;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn direct_conv(x: &[f32], h: &[f32]) -> Vec<f32> {
        let mut y = vec![0.0; x.len()];
        for n in 0..x.len() {
            for (k, hk) in h.iter().enumerate() {
                if n >= k {
                    y[n] += hk * x[n - k];
                }
            }
        }
        y
    }

    #[test]
    fn matches_direct_convolution() {
        let b = 64;
        let len = 300; // 5 partitions, not a multiple of B
        let mut seed = 7u32;
        let mut rnd = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 8) as f32 / (1u32 << 24) as f32 - 0.5
        };
        let mut irs = SpeakerIrs { fs: 48_000.0, len, ir: Vec::new(), base_delay: 0, description: String::new() };
        for _ in 0..2 {
            irs.ir.push([(0..len).map(|_| rnd()).collect(), (0..len).map(|_| rnd()).collect()]);
        }
        let f = FilterSet::from_irs(&irs, b);
        let mut conv = Convolver::new(2, b, 8);
        let n = b * 20;
        let x: Vec<Vec<f32>> = (0..2).map(|_| (0..n).map(|_| rnd()).collect()).collect();
        let mut yl = vec![0.0; n];
        let mut yr = vec![0.0; n];
        for blk in 0..n / b {
            let s = blk * b;
            let (ol, or) = (&mut yl[s..s + b], &mut yr[s..s + b]);
            conv.process_block(|c| &x[c][s..s + b], &f, None, ol, or);
        }
        let mut el = vec![0.0; n];
        let mut er = vec![0.0; n];
        for c in 0..2 {
            let dl = direct_conv(&x[c], &irs.ir[c][0]);
            let dr = direct_conv(&x[c], &irs.ir[c][1]);
            for i in 0..n {
                el[i] += dl[i];
                er[i] += dr[i];
            }
        }
        for i in 0..n {
            assert!((yl[i] - el[i]).abs() < 1e-3, "L {i}: {} vs {}", yl[i], el[i]);
            assert!((yr[i] - er[i]).abs() < 1e-3, "R {i}");
        }
    }
}
