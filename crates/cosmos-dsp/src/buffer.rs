//! Planar (non-interleaved) multichannel buffer with fixed capacity.

/// Planar audio buffer: `channels` contiguous lanes of `capacity` samples each.
/// `frames` (≤ capacity) is the number of valid samples in the current block.
#[derive(Clone, Debug)]
pub struct PlanarBuffer {
    data: Vec<f32>,
    channels: usize,
    capacity: usize,
    frames: usize,
}

impl PlanarBuffer {
    pub fn new(channels: usize, capacity: usize) -> Self {
        Self { data: vec![0.0; channels * capacity], channels, capacity, frames: capacity }
    }

    #[inline]
    pub fn channels(&self) -> usize {
        self.channels
    }
    #[inline]
    pub fn frames(&self) -> usize {
        self.frames
    }
    #[inline]
    pub fn capacity(&self) -> usize {
        self.capacity
    }

    /// Set the number of valid frames (panics if above capacity — a programming error).
    #[inline]
    pub fn set_frames(&mut self, frames: usize) {
        assert!(frames <= self.capacity, "block larger than buffer capacity");
        self.frames = frames;
    }

    #[inline]
    pub fn ch(&self, c: usize) -> &[f32] {
        let s = c * self.capacity;
        &self.data[s..s + self.frames]
    }

    #[inline]
    pub fn ch_mut(&mut self, c: usize) -> &mut [f32] {
        let s = c * self.capacity;
        &mut self.data[s..s + self.frames]
    }

    /// Mutable access to two different channels at once (`a < b`).
    pub fn pair_mut(&mut self, a: usize, b: usize) -> (&mut [f32], &mut [f32]) {
        assert!(a < b && b < self.channels);
        let (cap, n) = (self.capacity, self.frames);
        let (lo, hi) = self.data.split_at_mut(b * cap);
        (&mut lo[a * cap..a * cap + n], &mut hi[..n])
    }

    /// Sample accessor (channel, frame).
    #[inline]
    pub fn get(&self, c: usize, i: usize) -> f32 {
        self.data[c * self.capacity + i]
    }

    #[inline]
    pub fn set(&mut self, c: usize, i: usize, v: f32) {
        self.data[c * self.capacity + i] = v;
    }

    pub fn clear(&mut self) {
        let n = self.frames;
        for c in 0..self.channels {
            self.ch_mut(c)[..n].fill(0.0);
        }
    }

    /// Copy from an interleaved slice with `src_ch` channels; missing channels are zeroed.
    pub fn read_interleaved(&mut self, src: &[f32], src_ch: usize) {
        let frames = (src.len() / src_ch.max(1)).min(self.capacity);
        self.frames = frames;
        for c in 0..self.channels {
            let base = c * self.capacity;
            if c < src_ch {
                for i in 0..frames {
                    self.data[base + i] = src[i * src_ch + c];
                }
            } else {
                self.data[base..base + frames].fill(0.0);
            }
        }
    }

    /// Write to an interleaved slice with `dst_ch` channels (extra destination channels zeroed).
    pub fn write_interleaved(&self, dst: &mut [f32], dst_ch: usize) {
        let frames = (dst.len() / dst_ch.max(1)).min(self.frames);
        for i in 0..frames {
            for c in 0..dst_ch {
                dst[i * dst_ch + c] = if c < self.channels { self.data[c * self.capacity + i] } else { 0.0 };
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn interleave_roundtrip() {
        let src: Vec<f32> = (0..16).map(|x| x as f32).collect();
        let mut b = PlanarBuffer::new(2, 16);
        b.read_interleaved(&src, 2);
        assert_eq!(b.frames(), 8);
        assert_eq!(b.ch(1)[3], 7.0);
        let mut out = vec![0.0; 16];
        b.write_interleaved(&mut out, 2);
        assert_eq!(out, src);
    }
}
