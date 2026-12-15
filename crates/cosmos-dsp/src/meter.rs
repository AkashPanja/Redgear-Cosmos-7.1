//! Block peak / RMS metering.

use crate::util::lin_to_db;
use crate::{PlanarBuffer, MAX_CHANNELS};

#[derive(Clone, Copy, Debug, Default)]
pub struct Levels {
    pub peak_db: [f32; MAX_CHANNELS],
    pub rms_db: [f32; MAX_CHANNELS],
    pub channels: usize,
}

/// Measure peak and RMS of each channel of the current block.
pub fn measure(buf: &PlanarBuffer) -> Levels {
    let mut l = Levels { channels: buf.channels().min(MAX_CHANNELS), ..Default::default() };
    let n = buf.frames().max(1) as f32;
    for c in 0..l.channels {
        let ch = buf.ch(c);
        let peak = ch.iter().fold(0.0f32, |a, x| a.max(x.abs()));
        let rms = (ch.iter().map(|x| x * x).sum::<f32>() / n).sqrt();
        l.peak_db[c] = lin_to_db(peak);
        l.rms_db[c] = lin_to_db(rms);
    }
    l
}
