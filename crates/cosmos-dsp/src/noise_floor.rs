//! Minimum-statistics style noise-floor tracker (`docs/DSP_MATHEMATICS.md §5`).

#[derive(Clone, Copy, Debug)]
pub struct NoiseFloor {
    floor_db: f32,
    rise_per_sample: f32,
    min_db: f32,
}

impl NoiseFloor {
    /// `rise_db_per_s`: how fast the estimate may climb (default 3 dB/s).
    pub fn new(sample_rate: f32, rise_db_per_s: f32) -> Self {
        Self { floor_db: 0.0, rise_per_sample: rise_db_per_s / sample_rate, min_db: -120.0 }
    }

    /// Start high so the first real levels pull the estimate down immediately.
    pub fn reset(&mut self) {
        self.floor_db = 0.0;
    }

    /// Feed a smoothed level in dB; returns the floor estimate in dB.
    #[inline(always)]
    pub fn tick(&mut self, level_db: f32) -> f32 {
        if level_db < self.floor_db {
            self.floor_db = level_db.max(self.min_db);
        } else {
            self.floor_db += self.rise_per_sample;
        }
        self.floor_db
    }

    #[inline]
    pub fn value(&self) -> f32 {
        self.floor_db
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tracks_floor_ignores_bursts() {
        let fs = 1000.0;
        let mut nf = NoiseFloor::new(fs, 3.0);
        // 10 s of -60 dB bed with 100 ms bursts at -10 dB every second
        let mut v = 0.0;
        for i in 0..10_000 {
            let lvl = if i % 1000 < 100 { -10.0 } else { -60.0 };
            v = nf.tick(lvl);
        }
        assert!(v < -57.0 && v >= -60.0, "{v}");
    }
}
