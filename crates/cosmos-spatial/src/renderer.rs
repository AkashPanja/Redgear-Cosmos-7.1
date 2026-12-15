//! Real-time 8-channel → binaural renderer.
//!
//! Signal flow per canonical channel `c` (FL FR FC LFE BL BR SL SR):
//! ```text
//! x_c ·g_c ─► LR4 split @ f_bm ─► high ─► HRIR_c (L,R) ─┐
//!                               └► low ──────────────────┼─► Σ (delayed by base_delay) to both ears
//! LFE ·g_lfe ─► LP 120 Hz ───────────────────────────────┘
//! ```
//! Processing runs in fixed blocks of `B` frames through an internal FIFO, so the host may
//! deliver any frame count; latency is `B` frames.

use cosmos_dsp::biquad::{Biquad, Coefs, FilterKind};
use cosmos_dsp::crossover::Lr4;
use cosmos_dsp::util::db_to_lin;
use cosmos_dsp::PlanarBuffer;

use crate::convolver::{Convolver, FilterSet};
use crate::layout::{SpatialParams, Speaker, StereoMode};

const NCH: usize = 8;

pub struct BinauralRenderer {
    fs: f32,
    block: usize,
    conv: Convolver,
    filters: Option<Box<FilterSet>>,
    incoming: Option<Box<FilterSet>>,
    retired: Option<Box<FilterSet>>,
    split: [Lr4; NCH],
    lfe_lp: [Biquad; 2],
    gains: [f32; NCH],
    lfe_gain: f32,
    out_gain: f32,
    enabled: bool,
    stereo_mode: StereoMode,
    /// number of active input channels (2 = stereo source)
    src_channels: usize,
    bass_xover: f32,
    // block FIFO
    in_hi: PlanarBuffer,
    in_fill: usize,
    bass_delay: Vec<f32>,
    bass_pos: usize,
    bass_block: Vec<f32>,
    out_blk: PlanarBuffer,
    out_read: usize,
}

impl BinauralRenderer {
    /// `max_ir_len`: longest IR (samples) that will ever be loaded.
    pub fn new(sample_rate: f32, block: usize, max_ir_len: usize) -> Self {
        let parts = max_ir_len.div_ceil(block).max(1);
        let lp = Coefs::design(FilterKind::LowPass, sample_rate as f64, 120.0, std::f64::consts::FRAC_1_SQRT_2, 0.0);
        let mut out_blk = PlanarBuffer::new(2, block);
        out_blk.set_frames(block);
        Self {
            fs: sample_rate,
            block,
            conv: Convolver::new(NCH, block, parts),
            filters: None,
            incoming: None,
            retired: None,
            split: [(); NCH].map(|_| Lr4::new(sample_rate, 100.0)),
            lfe_lp: [Biquad::new(lp); 2],
            gains: [1.0; NCH],
            lfe_gain: 1.0,
            out_gain: db_to_lin(-3.0),
            enabled: true,
            stereo_mode: StereoMode::Virtualize,
            src_channels: 8,
            bass_xover: 100.0,
            in_hi: PlanarBuffer::new(NCH, block),
            in_fill: 0,
            bass_delay: vec![0.0; 64],
            bass_pos: 0,
            bass_block: vec![0.0; block],
            out_blk,
            // start "empty": first B output samples are the latency (zeros)
            out_read: block,
        }
    }

    pub fn latency(&self) -> usize {
        self.block
    }
    pub fn block(&self) -> usize {
        self.block
    }
    pub fn sample_rate(&self) -> f32 {
        self.fs
    }
    pub fn max_ir_len(&self) -> usize {
        self.conv.max_parts() * self.block
    }
    pub fn has_filters(&self) -> bool {
        self.filters.is_some()
    }
    pub fn description(&self) -> &str {
        self.filters.as_ref().map(|f| f.description.as_str()).unwrap_or("no HRTF loaded")
    }

    /// Apply the cheap (non-filter) parameters. Allocation-free.
    pub fn set_params(&mut self, p: &SpatialParams, src_channels: usize) {
        self.enabled = p.enabled;
        self.stereo_mode = p.stereo_mode;
        self.src_channels = src_channels;
        for i in 0..NCH {
            self.gains[i] = db_to_lin(p.speaker_gain_db[i].clamp(-13.0, 4.0));
        }
        self.lfe_gain = db_to_lin(p.lfe_gain_db.clamp(-24.0, 10.0));
        self.out_gain = db_to_lin(p.output_gain_db.clamp(-24.0, 12.0));
        let x = p.bass_xover_hz.clamp(40.0, 200.0);
        if x != self.bass_xover {
            self.bass_xover = x;
            for s in &mut self.split {
                s.set_freq(self.fs, x);
            }
        }
    }

    /// Enable/disable HRTF rendering (disabled = ITU stereo downmix). Allocation-free.
    pub fn set_enabled(&mut self, on: bool) {
        self.enabled = on;
    }

    /// Queue a new filter set (crossfaded in on the next block). Returns a set that the caller
    /// must drop off the audio thread, if one was displaced before it was ever used.
    pub fn set_filters(&mut self, f: Box<FilterSet>) -> Option<Box<FilterSet>> {
        assert_eq!(f.block, self.block, "filter block size mismatch");
        self.incoming.replace(f)
    }

    /// Take a retired filter set so it can be dropped on a non-real-time thread.
    pub fn take_retired(&mut self) -> Option<Box<FilterSet>> {
        self.retired.take()
    }

    /// Process `input` (canonical 8-ch order, any frame count) into `out` (2 ch, same count).
    pub fn process(&mut self, input: &PlanarBuffer, out: &mut PlanarBuffer) {
        let n = input.frames();
        out.set_frames(n);
        let bypass_hrtf = !self.enabled || self.filters.is_none() && self.incoming.is_none() || (self.src_channels <= 2 && self.stereo_mode == StereoMode::Passthrough);
        for i in 0..n {
            // feed one frame
            let mut bass = 0.0f32;
            for c in 0..NCH {
                let x = input.get(c, i) * self.gains[c];
                if c == Speaker::LFE.index() {
                    let l0 = self.lfe_lp[0].tick(x * self.lfe_gain);
                    bass += self.lfe_lp[1].tick(l0);
                    self.in_hi.set(c, self.in_fill, 0.0);
                } else if bypass_hrtf {
                    self.in_hi.set(c, self.in_fill, x);
                } else {
                    let (lo, hi) = self.split[c].tick(x);
                    bass += lo;
                    self.in_hi.set(c, self.in_fill, hi);
                }
            }
            self.bass_block[self.in_fill] = bass;
            self.in_fill += 1;
            if self.in_fill == self.block {
                self.run_block(bypass_hrtf);
                self.in_fill = 0;
                self.out_read = 0;
            }
            let (l, r) = if self.out_read < self.block {
                (self.out_blk.get(0, self.out_read), self.out_blk.get(1, self.out_read))
            } else {
                (0.0, 0.0)
            };
            self.out_read += 1;
            // headroom gain only on the HRTF path; the downmix reference stays at unity
            let g = if bypass_hrtf { 1.0 } else { self.out_gain };
            out.set(0, i, l * g);
            out.set(1, i, r * g);
        }
    }

    fn run_block(&mut self, bypass_hrtf: bool) {
        let b = self.block;
        // swap in new filters (crossfade from the old ones)
        let mut fade_from: Option<Box<FilterSet>> = None;
        if let Some(newf) = self.incoming.take() {
            fade_from = self.filters.replace(newf);
        }
        // base delay is 8–20 samples; the 64-sample bass delay line was sized for it up front
        let base_delay = self.filters.as_ref().map(|f| f.base_delay.min(self.bass_delay.len() - 1)).unwrap_or(0);
        if bypass_hrtf {
            // ITU-R BS.775 style stereo downmix (what an unprocessed stereo endpoint would get)
            let k = std::f32::consts::FRAC_1_SQRT_2;
            for i in 0..b {
                let g = |c: Speaker| self.in_hi.get(c.index(), i);
                let bass = self.bass_block[i];
                let l = g(Speaker::FL) + k * (g(Speaker::FC) + g(Speaker::SL) + g(Speaker::BL)) + k * bass;
                let r = g(Speaker::FR) + k * (g(Speaker::FC) + g(Speaker::SR) + g(Speaker::BR)) + k * bass;
                self.out_blk.set(0, i, l);
                self.out_blk.set(1, i, r);
            }
            if let Some(f) = fade_from {
                self.retired = Some(f);
            }
            return;
        }
        let filters = self.filters.as_ref().expect("filters present when not bypassed");
        {
            let in_hi = &self.in_hi;
            let (l, r) = self.out_blk.pair_mut(0, 1);
            self.conv.process_block(|c| in_hi.ch(c), filters, fade_from.as_deref(), l, r);
        }
        // bass path: delayed to align with the HRIR near-ear onset, sent to both ears
        let len = self.bass_delay.len();
        for i in 0..b {
            self.bass_delay[self.bass_pos] = self.bass_block[i];
            let rd = (self.bass_pos + len - base_delay) % len;
            let v = self.bass_delay[rd];
            self.bass_pos = (self.bass_pos + 1) % len;
            let l = self.out_blk.get(0, i) + v;
            let r = self.out_blk.get(1, i) + v;
            self.out_blk.set(0, i, l);
            self.out_blk.set(1, i, r);
        }
        if let Some(f) = fade_from {
            self.retired = Some(f);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hrir_prep::{build_speaker_irs, HrtfAnalysis, PrepConfig};
    use crate::sofa::HrirDataset;

    fn make(p: &SpatialParams) -> BinauralRenderer {
        let ds = HrirDataset::default_kemar();
        let a = HrtfAnalysis::new(&ds);
        let irs = build_speaker_irs(&a, p, &PrepConfig::from_params(p, 48_000.0));
        let mut r = BinauralRenderer::new(48_000.0, 128, 4096);
        r.set_params(p, 8);
        assert!(r.set_filters(Box::new(FilterSet::from_irs(&irs, 128))).is_none());
        r
    }

    fn render(r: &mut BinauralRenderer, ch: usize, n: usize, f: impl Fn(usize) -> f32, host_block: usize) -> PlanarBuffer {
        let mut all = PlanarBuffer::new(2, n);
        let mut inb = PlanarBuffer::new(8, host_block);
        let mut outb = PlanarBuffer::new(2, host_block);
        let mut pos = 0;
        while pos < n {
            let m = host_block.min(n - pos);
            inb.set_frames(m);
            inb.clear();
            for i in 0..m {
                inb.set(ch, i, f(pos + i));
            }
            r.process(&inb, &mut outb);
            for i in 0..m {
                all.set(0, pos + i, outb.get(0, i));
                all.set(1, pos + i, outb.get(1, i));
            }
            pos += m;
        }
        all
    }

    #[test]
    fn side_left_is_lateralised_and_latency_is_block() {
        let p = SpatialParams { room_amount: 0.0, ..Default::default() };
        let mut r = make(&p);
        let out = render(&mut r, Speaker::SL.index(), 9600, |i| if i == 1000 { 1.0 } else { 0.0 }, 100);
        let el: f32 = out.ch(0).iter().map(|v| v * v).sum();
        let er: f32 = out.ch(1).iter().map(|v| v * v).sum();
        assert!(el > 3.0 * er, "{el} {er}");
        // nothing comes out before the impulse + block latency
        assert!(out.ch(0)[..1000 + 128].iter().all(|v| v.abs() < 1e-6));
    }

    #[test]
    fn odd_host_blocks_match_aligned_blocks() {
        let p = SpatialParams { room_amount: 0.3, ..Default::default() };
        let sig = |i: usize| ((i * 7919) % 1000) as f32 / 1000.0 - 0.5;
        let a = render(&mut make(&p), Speaker::BR.index(), 4800, sig, 128);
        let b = render(&mut make(&p), Speaker::BR.index(), 4800, sig, 37);
        for i in 0..4800 {
            assert!((a.get(0, i) - b.get(0, i)).abs() < 1e-5);
        }
    }

    #[test]
    fn filter_swap_is_click_free() {
        let p = SpatialParams { room_amount: 0.0, ..Default::default() };
        let mut r = make(&p);
        let sine = |i: usize| (2.0 * std::f32::consts::PI * 500.0 * i as f32 / 48_000.0).sin() * 0.5;
        let _ = render(&mut r, Speaker::FL.index(), 4800, sine, 128);
        let p2 = SpatialParams { width: 1.3, spectral_enhance: 1.5, ..p.clone() };
        let ds = HrirDataset::default_kemar();
        let a = HrtfAnalysis::new(&ds);
        let irs = build_speaker_irs(&a, &p2, &PrepConfig::from_params(&p2, 48_000.0));
        r.set_filters(Box::new(FilterSet::from_irs(&irs, 128)));
        let out = render(&mut r, Speaker::FL.index(), 4800, |i| sine(i + 4800), 128);
        // max sample-to-sample jump stays in the range of a 500 Hz sine (no discontinuity)
        let max_step = out.ch(0).windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
        let peak = out.ch(0).iter().fold(0.0f32, |a, v| a.max(v.abs()));
        assert!(max_step < peak * 2.0 * std::f32::consts::PI * 500.0 / 48_000.0 * 1.6 + 1e-4, "{max_step} {peak}");
        assert!(r.take_retired().is_some());
    }
}
