//! Capture → engine → render pipeline.
//!
//! ```text
//! [source]  virtual 7.1 device (loopback of its render side, or its capture side)
//!    │ cpal input callback: push interleaved f32 into a wait-free SPSC FIFO
//!    ▼
//! [FIFO] ──► cpal output callback: drift-compensated pull ─► EngineRt ─► headset
//! ```
//! The output callback does all DSP; neither callback allocates or locks.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use anyhow::{anyhow, bail, Context, Result};
use cpal::traits::{DeviceTrait, StreamTrait};
use cpal::{BufferSize, StreamConfig};

use cosmos_engine::{EngineController, EngineRt, Profile, Telemetry};

use crate::devices::device_by_id;
use crate::drift::DriftCompensator;

#[derive(Clone, Debug)]
pub enum Source {
    /// Record what is being played to this output device (WASAPI loopback).
    Loopback(String),
    /// A capture device (e.g. "CABLE Output" of a virtual cable).
    Capture(String),
}

#[derive(Clone, Debug)]
pub struct PipelineConfig {
    pub source: Source,
    /// Output device id (the headset).
    pub output: String,
    pub sample_rate: u32,
    /// Requested device buffer in frames (None = driver default).
    pub buffer_frames: Option<u32>,
    /// HRIR partition size (engine latency), e.g. 128.
    pub block: usize,
    /// FIFO target fill in milliseconds (jitter cushion between the two devices).
    pub fifo_ms: f32,
}

impl Default for PipelineConfig {
    fn default() -> Self {
        Self { source: Source::Capture(String::new()), output: String::new(), sample_rate: 48_000, buffer_frames: None, block: 128, fifo_ms: 20.0 }
    }
}

#[derive(Default)]
pub struct PipelineStatus {
    pub error: AtomicBool,
    pub message: Mutex<String>,
}

pub struct Pipeline {
    _input: cpal::Stream,
    _output: cpal::Stream,
    pub controller: EngineController,
    pub status: Arc<PipelineStatus>,
    pub input_channels: u16,
    pub output_channels: u16,
    pub sample_rate: u32,
    /// Estimated added latency in ms (FIFO target + engine).
    pub latency_ms: f32,
}

fn pick_channels(ranges: impl Iterator<Item = cpal::SupportedStreamConfigRange>, rate: u32, prefer: &[u16]) -> Option<u16> {
    let v: Vec<_> = ranges.filter(|r| (r.min_sample_rate()..=r.max_sample_rate()).contains(&rate) && r.sample_format() == cpal::SampleFormat::F32).collect();
    for p in prefer {
        if v.iter().any(|r| r.channels() == *p) {
            return Some(*p);
        }
    }
    v.iter().map(|r| r.channels()).max()
}

impl Pipeline {
    pub fn start(cfg: &PipelineConfig, profile: Profile) -> Result<Pipeline> {
        let out_dev = device_by_id(&cfg.output).ok_or_else(|| anyhow!("output device not found: {}", cfg.output))?;
        let (in_dev, loopback) = match &cfg.source {
            Source::Loopback(id) => (device_by_id(id).ok_or_else(|| anyhow!("loopback device not found: {id}"))?, true),
            Source::Capture(id) => (device_by_id(id).ok_or_else(|| anyhow!("capture device not found: {id}"))?, false),
        };
        let rate = cfg.sample_rate;
        // Loopback streams use the render endpoint's mix format.
        let in_ch = if loopback {
            let c = in_dev.default_output_config().context("loopback device has no output config")?;
            if c.sample_rate() != rate {
                bail!("the 7.1 source runs at {} Hz but Cosmos is set to {rate} Hz. Set both devices to the same rate in Windows Sound settings (48 kHz recommended).", c.sample_rate());
            }
            c.channels()
        } else {
            pick_channels(in_dev.supported_input_configs()?, rate, &[8, 6, 2]).ok_or_else(|| anyhow!("capture device does not support {rate} Hz float"))?
        };
        let out_ch = pick_channels(out_dev.supported_output_configs()?, rate, &[2, 1, 8, 6])
            .ok_or_else(|| anyhow!("headset does not support {rate} Hz. Set it to {rate} Hz in Windows Sound settings."))?;
        let buffer_size = cfg.buffer_frames.map(BufferSize::Fixed).unwrap_or(BufferSize::Default);
        let in_cfg = StreamConfig { channels: in_ch, sample_rate: rate, buffer_size };
        let out_cfg = StreamConfig { channels: out_ch, sample_rate: rate, buffer_size };

        let (controller, engine) = EngineController::create(rate as f32, cfg.block, profile);
        let status = Arc::new(PipelineStatus::default());
        let tel = controller.telemetry.clone();

        let in_chn = in_ch as usize;
        let target = ((cfg.fifo_ms.max(2.0) * 0.001 * rate as f32) as usize).max(cfg.block);
        let cap = (target * 8).max(rate as usize / 2) * in_chn;
        let (mut prod, cons) = rtrb::RingBuffer::<f32>::new(cap);

        let tel_in = tel.clone();
        let st_in = status.clone();
        let input_packets = Arc::new(AtomicU64::new(0));
        let packets_in = input_packets.clone();
        let input = in_dev.build_input_stream::<f32, _, _>(
            in_cfg,
            move |data: &[f32], _| {
                let want = data.len() - data.len() % in_chn;
                let n = want.min(prod.slots() - prod.slots() % in_chn);
                if n < want {
                    tel_in.overruns.fetch_add(1, Ordering::Relaxed);
                }
                if let Ok(chunk) = prod.write_chunk_uninit(n) {
                    chunk.fill_from_iter(data[..n].iter().copied());
                }
                packets_in.fetch_add(1, Ordering::Relaxed);
            },
            move |e| {
                st_in.error.store(true, Ordering::Relaxed);
                if let Ok(mut m) = st_in.message.lock() {
                    *m = format!("capture: {e}");
                }
            },
            None,
        )?;

        let out_chn = out_ch as usize;
        let mut stage = OutputStage::new(cons, engine, in_chn, out_chn, target, rate, input_packets, tel.clone());
        let st_out = status.clone();
        let output = out_dev.build_output_stream::<f32, _, _>(
            out_cfg,
            move |out: &mut [f32], _| stage.process(out),
            move |e| {
                st_out.error.store(true, Ordering::Relaxed);
                if let Ok(mut m) = st_out.message.lock() {
                    *m = format!("output: {e}");
                }
            },
            None,
        )?;
        input.play()?;
        output.play()?;
        let latency_ms = (target + cfg.block + 72) as f32 / rate as f32 * 1000.0;
        Ok(Pipeline { _input: input, _output: output, controller, status, input_channels: in_ch, output_channels: out_ch, sample_rate: rate, latency_ms })
    }
}

/// The output side: drift-compensated pull from the FIFO, then the engine.
///
/// WASAPI loopback delivers *no data at all* while nothing plays to the virtual device, so
/// the FIFO regularly runs dry between sounds (a notification after silence, say). The
/// engine therefore runs on every callback, on silence when there is no input: its HRTF
/// convolution, STFT and dynamics state then decay naturally, instead of replaying the end
/// of the previous sound as a burst when the next one starts. Only gaps while the source is
/// still delivering are counted as dropouts.
pub(crate) struct OutputStage {
    cons: rtrb::Consumer<f32>,
    engine: EngineRt,
    drift: DriftCompensator,
    scratch: Vec<f32>,
    frame: Vec<f32>,
    in_chn: usize,
    out_chn: usize,
    target: usize,
    primed: bool,
    /// input callbacks so far (written by the capture side)
    input_packets: Arc<AtomicU64>,
    packets_seen: u64,
    /// the FIFO ran dry last callback: a dropout if the source kept delivering since
    pending_gap: bool,
    /// frames of fully silent output while there was no input
    silent_frames: usize,
    /// the configured cushion; `target` grows above it after dropouts
    base_target: usize,
    max_target: usize,
    /// frames played since the last dropout (to shrink the cushion back slowly)
    clean_frames: usize,
    /// fade-in gain after (re)starting to read, so a resumed stream does not click
    fade: f32,
    rate: usize,
    tel: Arc<Telemetry>,
}

const MAX_FRAMES: usize = 16_384;

impl OutputStage {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(cons: rtrb::Consumer<f32>, engine: EngineRt, in_chn: usize, out_chn: usize, target: usize, rate: u32, input_packets: Arc<AtomicU64>, tel: Arc<Telemetry>) -> Self {
        Self {
            cons,
            engine,
            drift: DriftCompensator::new(in_chn, target, rate as f64),
            scratch: vec![0.0; MAX_FRAMES * in_chn],
            frame: vec![0.0; in_chn],
            in_chn,
            out_chn,
            target,
            primed: false,
            input_packets,
            packets_seen: 0,
            pending_gap: false,
            silent_frames: 0,
            base_target: target,
            max_target: (rate as usize / 10).max(target), // 100 ms
            clean_frames: 0,
            fade: 0.0,
            rate: rate as usize,
            tel,
        }
    }

    pub(crate) fn process(&mut self, out: &mut [f32]) {
        let (in_chn, out_chn) = (self.in_chn, self.out_chn);
        let packets = self.input_packets.load(Ordering::Relaxed);
        if self.pending_gap {
            // the FIFO ran dry last time: a real dropout only if the source is still delivering
            if packets != self.packets_seen {
                self.tel.underruns.fetch_add(1, Ordering::Relaxed);
                // the source is jitterier than the cushion: make it bigger (up to 100 ms)
                self.target = (self.target + self.target / 2).min(self.max_target);
                self.drift.set_target(self.target);
                self.clean_frames = 0;
            }
            self.pending_gap = false;
        }
        self.packets_seen = packets;

        let fill = self.cons.slots() / in_chn;
        if !self.primed && fill >= self.target {
            self.primed = true;
            self.drift.resync(fill);
        }
        let frames_total = out.len() / out_chn;
        if !self.primed && self.silent_frames >= self.rate {
            // a second of silence in, silence out: every filter has settled to zero, so the
            // engine can rest until the source delivers again (saves CPU between sounds)
            out.fill(0.0);
            return;
        }
        if self.primed {
            self.drift.update(fill, frames_total);
            // a minute without dropouts: give back 10 % of the extra cushion (latency)
            self.clean_frames += frames_total;
            if self.clean_frames > 60 * self.rate && self.target > self.base_target {
                self.target = (self.target - (self.target - self.base_target).div_ceil(10)).max(self.base_target);
                self.drift.set_target(self.target);
                self.clean_frames = 0;
            }
        }
        self.tel.cushion_frames.store(self.target as u32, Ordering::Relaxed);
        let before = self.drift.underruns;
        let mut done = 0;
        while done < frames_total {
            let n = (frames_total - done).min(MAX_FRAMES);
            let sc = &mut self.scratch[..n * in_chn];
            if self.primed {
                let cons = &mut self.cons;
                self.drift.produce(sc, &mut self.frame, |f| match cons.read_chunk(in_chn) {
                    Ok(chunk) => {
                        let (a, b) = chunk.as_slices();
                        f[..a.len()].copy_from_slice(a);
                        f[a.len()..a.len() + b.len()].copy_from_slice(b);
                        chunk.commit_all();
                        true
                    }
                    Err(_) => false,
                });
                // fade in over ~5 ms after (re)starting
                if self.fade < 1.0 {
                    let step = 1.0 / (0.005 * self.rate as f32);
                    for f in sc.chunks_exact_mut(in_chn) {
                        self.fade = (self.fade + step).min(1.0);
                        for v in f {
                            *v *= self.fade;
                        }
                    }
                }
            } else {
                sc.fill(0.0); // nothing to play: keep the engine running on silence
            }
            let o = &mut out[done * out_chn..(done + n) * out_chn];
            self.engine.process_interleaved(sc, in_chn, o, out_chn);
            if self.primed || o.iter().any(|v| v.abs() > 1e-7) {
                self.silent_frames = 0;
            } else {
                self.silent_frames += n;
            }
            done += n;
        }
        if self.primed && self.drift.underruns != before {
            self.primed = false; // wait for a full cushion again before reading
            self.fade = 0.0;
            self.pending_gap = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cosmos_engine::gaming::GamingPreset;

    const RATE: u32 = 48_000;
    const CB: usize = 480; // 10 ms callbacks
    const IN: usize = 8;

    fn stage() -> (OutputStage, rtrb::Producer<f32>, Arc<AtomicU64>, Arc<Telemetry>) {
        let (ctl, engine) = EngineController::create(RATE as f32, 128, Profile::preset(GamingPreset::CompetitiveFps));
        let (prod, cons) = rtrb::RingBuffer::<f32>::new(RATE as usize * IN);
        let packets = Arc::new(AtomicU64::new(0));
        let tel = ctl.telemetry.clone();
        std::mem::forget(ctl); // keep the command channel open for the engine
        (OutputStage::new(cons, engine, IN, 2, CB, RATE, packets.clone(), tel.clone()), prod, packets, tel)
    }

    fn push(prod: &mut rtrb::Producer<f32>, packets: &AtomicU64, frames: usize, mut sample: impl FnMut(usize) -> f32, t0: &mut usize) {
        for i in 0..frames {
            let v = sample(*t0 + i);
            for _ in 0..IN {
                prod.push(v).unwrap();
            }
        }
        *t0 += frames;
        packets.fetch_add(1, Ordering::Relaxed);
    }

    fn peak(x: &[f32]) -> f32 {
        x.iter().fold(0.0, |m, v| m.max(v.abs()))
    }

    /// A sound, a second of nothing (loopback delivers no data), then a silent stream starts
    /// (how every new sound begins): the output must stay silent, with no burst of the old sound.
    #[test]
    fn no_burst_of_old_audio_when_the_next_sound_starts() {
        let (mut st, mut prod, packets, tel) = stage();
        let mut out = vec![0.0f32; CB * 2];
        let mut t = 0usize;
        let mut rng = 0x1234_5678u32;
        let mut noise = move |_| {
            rng ^= rng << 13;
            rng ^= rng >> 17;
            rng ^= rng << 5;
            (rng as f32 / u32::MAX as f32 - 0.5) * 0.8
        };
        push(&mut prod, &packets, CB, &mut noise, &mut t);
        for _ in 0..50 {
            push(&mut prod, &packets, CB, &mut noise, &mut t);
            st.process(&mut out);
        }
        assert!(peak(&out) > 0.01, "the sound should be audible");
        // source goes quiet: no data at all for 1 s
        for _ in 0..100 {
            st.process(&mut out);
        }
        assert!(peak(&out) < 1e-4, "tails must have decayed, got {}", peak(&out));
        // the next sound's stream opens with silence
        let mut worst = 0.0f32;
        push(&mut prod, &packets, CB, |_| 0.0, &mut t);
        for _ in 0..20 {
            push(&mut prod, &packets, CB, |_| 0.0, &mut t);
            st.process(&mut out);
            worst = worst.max(peak(&out));
        }
        assert!(worst < 1e-4, "stale audio replayed when the stream restarted: peak {worst}");
        assert_eq!(tel.underruns.load(Ordering::Relaxed), 0, "a quiet source is not a dropout");
    }

    /// A source that keeps delivering but too little is a real dropout and is counted.
    #[test]
    fn starved_source_counts_dropouts() {
        let (mut st, mut prod, packets, tel) = stage();
        let mut out = vec![0.0f32; CB * 2];
        let mut t = 0usize;
        let tone = |i: usize| (i as f32 * 0.05).sin() * 0.3;
        push(&mut prod, &packets, CB, tone, &mut t);
        for _ in 0..40 {
            push(&mut prod, &packets, CB / 2, tone, &mut t);
            st.process(&mut out);
        }
        assert!(tel.underruns.load(Ordering::Relaxed) > 0);
    }

    /// Like the virtual cable in games: 10 ms packets, but one in 30 arrives a packet late
    /// (two then come together). The cushion must grow so that, once adapted, nothing drops
    /// and the output has no sharp jumps.
    #[test]
    fn late_packets_stop_clicking_once_the_cushion_has_grown() {
        let (ctl, engine) = EngineController::create(RATE as f32, 128, Profile::preset(GamingPreset::CompetitiveFps));
        let (mut prod, cons) = rtrb::RingBuffer::<f32>::new(RATE as usize * IN);
        let packets = Arc::new(AtomicU64::new(0));
        let tel = ctl.telemetry.clone();
        std::mem::forget(ctl);
        // the shipped 20 ms cushion
        let mut st = OutputStage::new(cons, engine, IN, 2, CB, RATE, packets.clone(), tel.clone()); // the old 10 ms cushion: must grow
        let mut out = vec![0.0f32; CB * 2];
        let mut t = 0usize;
        let tone = |i: usize| (i as f32 * 2.0 * std::f32::consts::PI * 220.0 / RATE as f32).sin() * 0.3;
        let mut held = false;
        let mut run = |st: &mut OutputStage, prod: &mut rtrb::Producer<f32>, t: &mut usize, held: &mut bool, k: usize, out: &mut Vec<f32>| {
            if k % 30 == 7 {
                *held = true; // this packet is late
            } else {
                let n = if *held { 2 } else { 1 };
                for _ in 0..n {
                    push(prod, &packets, CB, tone, t);
                }
                *held = false;
            }
            st.process(out);
        };
        for k in 0..3000 {
            run(&mut st, &mut prod, &mut t, &mut held, k, &mut out); // 30 s to adapt
        }
        let before = tel.underruns.load(Ordering::Relaxed);
        let mut worst = 0.0f32;
        let mut prev = [out[out.len() - 2], out[out.len() - 1]];
        for k in 3000..6000 {
            run(&mut st, &mut prod, &mut t, &mut held, k, &mut out);
            for f in out.chunks_exact(2) {
                worst = worst.max((f[0] - prev[0]).abs()).max((f[1] - prev[1]).abs());
                prev = [f[0], f[1]];
            }
        }
        let after = tel.underruns.load(Ordering::Relaxed);
        assert_eq!(after, before, "still dropping after adapting ({before} then {after}); cushion {}", tel.cushion_frames.load(Ordering::Relaxed));
        // a 220 Hz tone at 0.3 changes by < 0.01 per sample; a click jumps far more
        assert!(worst < 0.05, "sharp jump {worst}");
    }
}
