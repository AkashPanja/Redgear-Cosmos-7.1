//! Clock-drift compensation between two free-running devices (virtual 7.1 capture and the
//! USB headset). A PI controller keeps the FIFO fill near its target by varying the read
//! ratio by at most ±0.5 %; frames are interpolated with 4-point cubic Hermite.
//!
//! Loop design (continuous time, fill error x in frames, drift d = producer/consumer − 1):
//! `x' = fs·(d − Kp·x − I)`, `I' = Ki·x`. With `fs·Kp = 1/τ` (τ = 2 s) and critical damping
//! `fs·Ki = (1/2τ)²`. The fill is low-passed (τ_m = 0.5 s) first because bursty capture
//! callbacks make the raw fill jump by a whole device buffer.
//! All methods are allocation-free after construction.

pub struct DriftCompensator {
    channels: usize,
    /// last 4 input frames (interleaved), oldest first
    hist: Vec<f32>,
    /// fractional read position between hist[1] and hist[2]
    frac: f64,
    ratio: f64,
    integ: f64,
    target_fill: f64,
    fs: f64,
    smoothed: f64,
    pub underruns: u64,
}

impl DriftCompensator {
    pub fn new(channels: usize, target_fill_frames: usize, sample_rate: f64) -> Self {
        Self {
            channels,
            hist: vec![0.0; 4 * channels],
            frac: 1.0,
            ratio: 1.0,
            integ: 0.0,
            target_fill: target_fill_frames as f64,
            fs: sample_rate,
            smoothed: target_fill_frames as f64,
            underruns: 0,
        }
    }

    pub fn ratio(&self) -> f64 {
        self.ratio
    }
    pub fn target_fill(&self) -> usize {
        self.target_fill as usize
    }
    /// Change the fill the controller steers towards (e.g. a larger jitter cushion).
    pub fn set_target(&mut self, frames: usize) {
        self.target_fill = frames as f64;
    }

    /// Start reading afresh after the source was quiet: forget the old samples and the
    /// fill history (the clock-drift estimate is kept).
    pub fn resync(&mut self, fill_frames: usize) {
        self.hist.fill(0.0);
        self.frac = 1.0;
        self.smoothed = fill_frames as f64;
    }

    /// Update the ratio from the current FIFO fill (frames) before producing `frames` frames.
    pub fn update(&mut self, fill_frames: usize, frames: usize) {
        const TAU: f64 = 2.0;
        const TAU_M: f64 = 0.5;
        let dt = frames as f64 / self.fs;
        let a = (-dt / TAU_M).exp();
        self.smoothed = a * self.smoothed + (1.0 - a) * fill_frames as f64;
        let x = self.smoothed - self.target_fill;
        let kp = 1.0 / (TAU * self.fs);
        let ki = 1.0 / (4.0 * TAU * TAU * self.fs);
        self.integ = (self.integ + ki * x * dt).clamp(-0.004, 0.004);
        self.ratio = (1.0 + kp * x + self.integ).clamp(0.995, 1.005);
    }

    fn push_frame(&mut self, frame: &[f32]) {
        let c = self.channels;
        self.hist.copy_within(c.., 0);
        self.hist[3 * c..].copy_from_slice(&frame[..c]);
    }

    /// Produce `out.len()/channels` frames, pulling input frames with `next(&mut frame) -> bool`
    /// (false = FIFO empty → the last frame is held and an underrun is counted).
    pub fn produce(&mut self, out: &mut [f32], frame: &mut [f32], mut next: impl FnMut(&mut [f32]) -> bool) {
        let c = self.channels;
        let frames = out.len() / c;
        for i in 0..frames {
            while self.frac >= 1.0 {
                if !next(frame) {
                    self.underruns += 1;
                    frame[..c].copy_from_slice(&self.hist[3 * c..4 * c]);
                    // glide towards silence on underrun (≈ 4 ms), not a hard cut
                    for v in frame[..c].iter_mut() {
                        *v *= 0.995;
                    }
                }
                self.push_frame(&frame[..c]);
                self.frac -= 1.0;
            }
            let t = self.frac as f32;
            for ch in 0..c {
                let (y0, y1, y2, y3) = (self.hist[ch], self.hist[c + ch], self.hist[2 * c + ch], self.hist[3 * c + ch]);
                // Catmull-Rom / cubic Hermite between y1 and y2
                let a = -0.5 * y0 + 1.5 * y1 - 1.5 * y2 + 0.5 * y3;
                let b = y0 - 2.5 * y1 + 2.0 * y2 - 0.5 * y3;
                let cc = -0.5 * y0 + 0.5 * y2;
                out[i * c + ch] = ((a * t + b) * t + cc) * t + y1;
            }
            self.frac += self.ratio;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;

    #[test]
    fn unity_ratio_is_transparent_with_two_frame_delay() {
        let mut d = DriftCompensator::new(1, 100, 48_000.0);
        let input: Vec<f32> = (0..64).map(|i| (i as f32 * 0.3).sin()).collect();
        let mut q: VecDeque<f32> = input.iter().cloned().collect();
        let mut out = vec![0.0; 60];
        let mut fr = [0.0f32];
        d.produce(&mut out, &mut fr, |f| q.pop_front().map(|v| f[0] = v).is_some());
        for i in 3..60 {
            assert!((out[i] - input[i - 2]).abs() < 1e-6, "{i}");
        }
    }

    #[test]
    fn controller_tracks_faster_producer() {
        // producer runs 0.1 % fast; fill must stay bounded (no overflow) thanks to ratio > 1
        let mut d = DriftCompensator::new(1, 960, 48_000.0);
        let mut q: VecDeque<f32> = VecDeque::new();
        for _ in 0..960 {
            q.push_back(0.0);
        }
        let mut produced = 0.0f64;
        let mut consumed = 0usize;
        let mut out = vec![0.0; 256];
        let mut fr = [0.0f32];
        // 120 s of audio: consumer pulls 256-frame callbacks, producer delivers 480-frame bursts
        // at a 0.1 % faster clock
        for _ in 0..(120 * 48_000 / 256) {
            consumed += 256;
            while produced + 480.0 <= consumed as f64 * 1.001 {
                for _ in 0..480 {
                    q.push_back(0.0);
                }
                produced += 480.0;
            }
            d.update(q.len(), 256);
            d.produce(&mut out, &mut fr, |f| q.pop_front().map(|v| f[0] = v).is_some());
        }
        assert!((q.len() as f64 - 960.0).abs() < 600.0, "fill {}", q.len());
        assert!((d.ratio() - 1.001).abs() < 3e-4, "ratio {}", d.ratio());
        assert_eq!(d.underruns, 0);
    }
}
