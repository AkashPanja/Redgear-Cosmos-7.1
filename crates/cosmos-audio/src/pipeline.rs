//! Capture → engine → render pipeline.
//!
//! ```text
//! [source]  virtual 7.1 device (loopback of its render side, or its capture side)
//!    │ cpal input callback: push interleaved f32 into a wait-free SPSC FIFO
//!    ▼
//! [FIFO] ──► cpal output callback: drift-compensated pull ─► EngineRt ─► headset
//! ```
//! The output callback does all DSP; neither callback allocates or locks.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use anyhow::{anyhow, bail, Context, Result};
use cpal::traits::{DeviceTrait, StreamTrait};
use cpal::{BufferSize, StreamConfig};

use cosmos_engine::{EngineController, Profile};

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
        Self { source: Source::Capture(String::new()), output: String::new(), sample_rate: 48_000, buffer_frames: None, block: 128, fifo_ms: 10.0 }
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

        let (controller, mut engine) = EngineController::create(rate as f32, cfg.block, profile);
        let status = Arc::new(PipelineStatus::default());
        let tel = controller.telemetry.clone();

        let in_chn = in_ch as usize;
        let target = ((cfg.fifo_ms.max(2.0) * 0.001 * rate as f32) as usize).max(cfg.block);
        let cap = (target * 8).max(rate as usize / 2) * in_chn;
        let (mut prod, mut cons) = rtrb::RingBuffer::<f32>::new(cap);

        let tel_in = tel.clone();
        let st_in = status.clone();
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
        let max_frames = 16_384usize;
        let mut scratch = vec![0.0f32; max_frames * in_chn];
        let mut frame = vec![0.0f32; in_chn];
        let mut drift = DriftCompensator::new(in_chn, target, rate as f64);
        let mut primed = false;
        let tel_out = tel.clone();
        let st_out = status.clone();
        let output = out_dev.build_output_stream::<f32, _, _>(
            out_cfg,
            move |out: &mut [f32], _| {
                let fill = cons.slots() / in_chn;
                if !primed {
                    if fill < target {
                        out.fill(0.0);
                        return;
                    }
                    primed = true;
                }
                let frames_total = out.len() / out_chn;
                drift.update(fill, frames_total);
                let before = drift.underruns;
                let mut done = 0;
                while done < frames_total {
                    let n = (frames_total - done).min(max_frames);
                    let sc = &mut scratch[..n * in_chn];
                    drift.produce(sc, &mut frame, |f| match cons.read_chunk(in_chn) {
                        Ok(chunk) => {
                            let (a, b) = chunk.as_slices();
                            f[..a.len()].copy_from_slice(a);
                            f[a.len()..a.len() + b.len()].copy_from_slice(b);
                            chunk.commit_all();
                            true
                        }
                        Err(_) => false,
                    });
                    engine.process_interleaved(sc, in_chn, &mut out[done * out_chn..(done + n) * out_chn], out_chn);
                    done += n;
                }
                if drift.underruns != before {
                    tel_out.underruns.fetch_add(drift.underruns - before, Ordering::Relaxed);
                    primed = false; // re-prime after a dropout instead of crackling
                }
            },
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
