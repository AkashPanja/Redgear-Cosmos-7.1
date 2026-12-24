//! The real-time part of the engine. Everything in `process_*` is allocation-free and lock-free:
//! new settings arrive as boxed values over a wait-free SPSC queue and the replaced boxes are
//! sent back on a second queue so they are dropped on the control thread.

use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Instant;

use cosmos_dsp::limiter::Limiter;
use cosmos_dsp::meter;
use cosmos_dsp::peq::ParametricEq;
use cosmos_dsp::util::{db_to_lin, lin_to_db};
use cosmos_dsp::PlanarBuffer;
use cosmos_gaming::GamingProcessor;
use cosmos_spatial::convolver::FilterSet;
use cosmos_spatial::BinauralRenderer;

use crate::profile::{Profile, MAX_BOOST_DB};
use crate::telemetry::Telemetry;

/// Largest chunk processed at once; host buffers are split into chunks of at most this size.
pub const MAX_CHUNK: usize = 1024;
/// Longest BRIR the renderer accepts (samples at the device rate).
pub const MAX_IR_LEN: usize = 8192;

pub enum Command {
    Profile(Box<Profile>),
    Filters(Box<FilterSet>),
}

pub enum Garbage {
    Profile(Box<Profile>),
    Filters(Box<FilterSet>),
}

pub struct EngineRt {
    sample_rate: f32,
    cmd_rx: rtrb::Consumer<Command>,
    garbage_tx: rtrb::Producer<Garbage>,
    profile: Box<Profile>,
    canon: PlanarBuffer,
    out: PlanarBuffer,
    gaming: GamingProcessor,
    renderer: BinauralRenderer,
    eq: ParametricEq,
    limiter: Limiter,
    master: f32,
    /// Audio boost (linear, >= 1).
    boost: f32,
    /// Current external volume x boost (linear), ramped towards its target.
    ext_gain: f32,
    src_channels: usize,
    telemetry: Arc<Telemetry>,
}

impl EngineRt {
    pub(crate) fn new(sample_rate: f32, block: usize, profile: Profile, cmd_rx: rtrb::Consumer<Command>, garbage_tx: rtrb::Producer<Garbage>, telemetry: Arc<Telemetry>) -> Self {
        let mut s = Self {
            sample_rate,
            cmd_rx,
            garbage_tx,
            canon: PlanarBuffer::new(8, MAX_CHUNK),
            out: PlanarBuffer::new(2, MAX_CHUNK),
            gaming: GamingProcessor::new(sample_rate, MAX_CHUNK, &profile.gaming),
            renderer: BinauralRenderer::new(sample_rate, block, MAX_IR_LEN),
            eq: ParametricEq::new(sample_rate, &profile.eq),
            limiter: Limiter::new(sample_rate, profile.output.ceiling_db, 1.5, 80.0),
            master: 1.0,
            boost: 1.0,
            ext_gain: 1.0,
            src_channels: 8,
            profile: Box::new(profile),
            telemetry,
        };
        s.apply_profile();
        s.telemetry.sample_rate.store(sample_rate as u32, std::sync::atomic::Ordering::Relaxed);
        s.telemetry.latency_frames.store(s.latency() as u32, std::sync::atomic::Ordering::Relaxed);
        s
    }

    /// Processing latency in frames (STFT ambience stage + renderer block FIFO + limiter
    /// look-ahead). Constant for the life of the engine, whatever the profile.
    pub fn latency(&self) -> usize {
        self.gaming.latency() + self.renderer.latency() + self.limiter.latency()
    }

    pub fn sample_rate(&self) -> f32 {
        self.sample_rate
    }

    fn apply_profile(&mut self) {
        let p = &self.profile;
        self.gaming.set_params(&p.gaming);
        self.renderer.set_params(&p.spatial, self.src_channels);
        self.renderer.set_enabled(p.spatial.enabled && !p.bypass);
        self.eq.set_params(&p.eq);
        let boost_db = p.output.boost_db.clamp(0.0, MAX_BOOST_DB);
        self.boost = db_to_lin(boost_db);
        // a boost without a limiter would clip on every loud sound
        self.limiter.enabled = p.output.limiter_enabled || boost_db > 0.0;
        self.limiter.set_ceiling_db(p.output.ceiling_db);
        self.master = db_to_lin(p.output.master_gain_db.clamp(-40.0, 12.0));
    }

    fn retire(&mut self, g: Garbage) {
        if let Err(rtrb::PushError::Full(g)) = self.garbage_tx.push(g) {
            // Queue full (control thread stalled): leak rather than free on the audio thread.
            std::mem::forget(g);
        }
    }

    fn handle_commands(&mut self) {
        while let Ok(cmd) = self.cmd_rx.pop() {
            match cmd {
                Command::Profile(p) => {
                    let old = std::mem::replace(&mut self.profile, p);
                    self.retire(Garbage::Profile(old));
                    self.apply_profile();
                }
                Command::Filters(f) => {
                    if let Some(displaced) = self.renderer.set_filters(f) {
                        self.retire(Garbage::Filters(displaced));
                    }
                }
            }
        }
        if let Some(f) = self.renderer.take_retired() {
            self.retire(Garbage::Filters(f));
        }
    }

    /// Process interleaved input (`in_ch` channels, any layout handled by the profile's
    /// `input_layout`) into interleaved output (`out_ch` channels; binaural in 0/1, extra
    /// channels silent, mono = average). Frame counts of input and output must match.
    pub fn process_interleaved(&mut self, input: &[f32], in_ch: usize, output: &mut [f32], out_ch: usize) {
        let t0 = Instant::now();
        self.handle_commands();
        let in_ch = in_ch.max(1);
        let out_ch = out_ch.max(1);
        let frames = (input.len() / in_ch).min(output.len() / out_ch);
        if in_ch != self.src_channels {
            self.src_channels = in_ch;
            self.renderer.set_params(&self.profile.spatial, in_ch);
            self.renderer.set_enabled(self.profile.spatial.enabled && !self.profile.bypass);
        }
        // stream width, published every block (the first block may already match the default)
        self.telemetry.input_channels.store(in_ch as u32, std::sync::atomic::Ordering::Relaxed);
        let map = self.profile.spatial.input_layout.map(in_ch);
        let mut in_peak = [0.0f32; 8];
        let mut pos = 0;
        while pos < frames {
            let n = MAX_CHUNK.min(frames - pos);
            self.canon.set_frames(n);
            self.canon.clear();
            for (src, spk) in map.iter().enumerate().take(in_ch) {
                let dst = spk.index();
                for i in 0..n {
                    let v = input[(pos + i) * in_ch + src];
                    in_peak[dst] = in_peak[dst].max(v.abs());
                    self.canon.set(dst, i, v);
                }
            }
            self.process_canonical_chunk();
            for i in 0..n {
                let (l, r) = (self.out.get(0, i), self.out.get(1, i));
                let o = &mut output[(pos + i) * out_ch..(pos + i + 1) * out_ch];
                if out_ch == 1 {
                    o[0] = 0.5 * (l + r);
                } else {
                    o[0] = l;
                    o[1] = r;
                    o[2..].fill(0.0);
                }
            }
            pos += n;
        }
        // zero any trailing output the input didn't cover
        output[frames * out_ch..].fill(0.0);
        // telemetry
        let t = &self.telemetry;
        for c in 0..8 {
            t.in_peak_db[c].store(lin_to_db(in_peak[c]));
        }
        let elapsed = t0.elapsed().as_secs_f32();
        let budget = frames.max(1) as f32 / self.sample_rate;
        let load = elapsed / budget;
        t.cpu_load.store(load);
        if load > t.cpu_load_peak.load() {
            t.cpu_load_peak.store(load);
        }
        t.blocks.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        t.filters_ready.store(self.renderer.has_filters(), std::sync::atomic::Ordering::Relaxed);
    }

    /// Process the 8-channel canonical buffer in `self.canon` into `self.out`.
    fn process_canonical_chunk(&mut self) {
        let bypass = self.profile.bypass;
        self.gaming.process(&mut self.canon, !bypass);
        self.renderer.process(&self.canon, &mut self.out);
        if !bypass {
            self.eq.process(&mut self.out);
        }
        // external volume (Windows volume of the cable) and boost, ramped over the chunk to
        // avoid clicks; the limiter below catches the peaks
        let ext_db = self.telemetry.external_gain_db.load();
        let target = if ext_db <= -100.0 { 0.0 } else { db_to_lin(ext_db.min(12.0)) * self.boost };
        let (from, to) = (self.ext_gain, target);
        self.ext_gain = target;
        if self.master != 1.0 || from != 1.0 || to != 1.0 {
            for c in 0..2 {
                let out = self.out.ch_mut(c);
                let n = out.len().max(1) as f32;
                for (i, v) in out.iter_mut().enumerate() {
                    let g = from + (to - from) * (i as f32 + 1.0) / n;
                    *v *= self.master * g;
                }
            }
        }
        self.limiter.process(&mut self.out);
        let t = &self.telemetry;
        let lv = meter::measure(&self.out);
        t.out_peak_db[0].store(lv.peak_db[0]);
        t.out_peak_db[1].store(lv.peak_db[1]);
        t.limiter_gr_db.store(lin_to_db(self.limiter.min_gain));
        let m = self.gaming.meters();
        for b in 0..3 {
            let g = m.band_gain_db[b].iter().fold(f32::MIN, |a, &v| if v.abs() > a.abs() { v } else { a });
            t.band_gain_db[b].store(if g == f32::MIN { 0.0 } else { g });
        }
        t.duck_db.store(m.duck_db);
        t.ambience_db.store(self.gaming.ambience_db());
        t.footstep_confidence.store(self.gaming.footstep_confidence());
        t.footsteps.store(self.gaming.footsteps_recognised(), Ordering::Relaxed);
    }

    /// Process planar canonical 8-channel input directly (offline rendering / tests).
    pub fn process_planar(&mut self, input: &PlanarBuffer, src_channels: usize, out: &mut PlanarBuffer) {
        self.handle_commands();
        if src_channels != self.src_channels {
            self.src_channels = src_channels;
            self.renderer.set_params(&self.profile.spatial, src_channels);
            self.renderer.set_enabled(self.profile.spatial.enabled && !self.profile.bypass);
        }
        let n = input.frames();
        out.set_frames(n);
        let mut pos = 0;
        while pos < n {
            let m = MAX_CHUNK.min(n - pos);
            self.canon.set_frames(m);
            for c in 0..8 {
                for i in 0..m {
                    self.canon.set(c, i, input.get(c, pos + i));
                }
            }
            self.process_canonical_chunk();
            for c in 0..2 {
                for i in 0..m {
                    out.set(c, pos + i, self.out.get(c, i));
                }
            }
            pos += m;
        }
    }
}
