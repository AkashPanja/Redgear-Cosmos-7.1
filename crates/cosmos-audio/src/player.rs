//! One-shot playback of a pre-rendered stereo buffer (used by the GUI's blind listening test).
//! The buffer is moved into the callback before the stream starts; the callback only copies.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use anyhow::{anyhow, Context, Result};
use cpal::traits::{DeviceTrait, StreamTrait};
use cpal::{BufferSize, StreamConfig};

use crate::devices::device_by_id;

/// Default (rate, channels) of an output device.
pub fn output_format(id: &str) -> Result<(u32, u16)> {
    let d = device_by_id(id).ok_or_else(|| anyhow!("output device not found"))?;
    let c = d.default_output_config().context("no output config")?;
    Ok((c.sample_rate(), c.channels()))
}

pub struct Player {
    _stream: cpal::Stream,
    done: Arc<AtomicBool>,
}

impl Player {
    /// Play interleaved stereo `data` at `rate` on device `id` (rate must be the device rate).
    pub fn play(id: &str, data: Vec<f32>, rate: u32) -> Result<Player> {
        let d = device_by_id(id).ok_or_else(|| anyhow!("output device not found"))?;
        let ch = d.default_output_config().context("no output config")?.channels();
        let cfg = StreamConfig { channels: ch, sample_rate: rate, buffer_size: BufferSize::Default };
        let done = Arc::new(AtomicBool::new(false));
        let done_cb = done.clone();
        let chn = ch as usize;
        let mut pos = 0usize;
        let frames = data.len() / 2;
        let stream = d.build_output_stream::<f32, _, _>(
            cfg,
            move |out: &mut [f32], _| {
                for f in out.chunks_mut(chn) {
                    let (l, r) = if pos < frames { (data[pos * 2], data[pos * 2 + 1]) } else { (0.0, 0.0) };
                    match chn {
                        1 => f[0] = 0.5 * (l + r),
                        _ => {
                            f[0] = l;
                            f[1] = r;
                            f[2..].fill(0.0);
                        }
                    }
                    pos += 1;
                }
                if pos >= frames {
                    done_cb.store(true, Ordering::Relaxed);
                }
            },
            |e| eprintln!("player: {e}"),
            None,
        )?;
        stream.play()?;
        Ok(Player { _stream: stream, done })
    }

    pub fn is_done(&self) -> bool {
        self.done.load(Ordering::Relaxed)
    }
}
