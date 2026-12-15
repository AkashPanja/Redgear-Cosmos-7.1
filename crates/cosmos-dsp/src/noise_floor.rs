//! Minimum-statistics noise-floor tracker (`docs/DSP_MATHEMATICS.md §5`).
//!
//! The floor is the minimum of the smoothed level over a sliding window (default 2 s),
//! computed from `SUB` sub-window minima (Martin 2001 style). It therefore re-converges within
//! one window after any change — including recovery from digital silence, which is ignored
//! (levels below −100 dBFS carry no information about the playback noise floor).

const SUB: usize = 8;
const SILENCE_DB: f32 = -100.0;

#[derive(Clone, Copy, Debug)]
pub struct NoiseFloor {
    sub_len: usize,
    count: usize,
    cur_min: f32,
    mins: [f32; SUB],
    idx: usize,
    floor_db: f32,
}

impl NoiseFloor {
    /// `window_s`: length of the minimum search window in seconds (1–4 s typical).
    pub fn new(sample_rate: f32, window_s: f32) -> Self {
        let sub_len = ((window_s.max(0.1) * sample_rate) / SUB as f32).max(1.0) as usize;
        Self { sub_len, count: 0, cur_min: f32::MAX, mins: [f32::MAX; SUB], idx: 0, floor_db: SILENCE_DB }
    }

    pub fn reset(&mut self) {
        self.count = 0;
        self.cur_min = f32::MAX;
        self.mins = [f32::MAX; SUB];
        self.floor_db = SILENCE_DB;
    }

    /// Feed a smoothed level in dB; returns the floor estimate in dB.
    #[inline(always)]
    pub fn tick(&mut self, level_db: f32) -> f32 {
        if level_db > SILENCE_DB && level_db < self.cur_min {
            self.cur_min = level_db;
        }
        self.count += 1;
        if self.count >= self.sub_len {
            self.count = 0;
            self.mins[self.idx] = self.cur_min;
            self.idx = (self.idx + 1) % SUB;
            self.cur_min = f32::MAX;
            let m = self.mins.iter().cloned().fold(f32::MAX, f32::min);
            if m < f32::MAX {
                self.floor_db = m;
            }
        } else if self.cur_min < self.floor_db {
            self.floor_db = self.cur_min; // falls immediately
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
        let mut nf = NoiseFloor::new(fs, 2.0);
        let mut v = 0.0;
        for i in 0..10_000 {
            let lvl = if i % 1000 < 100 { -10.0 } else { -60.0 };
            v = nf.tick(lvl);
        }
        assert!((v + 60.0).abs() < 0.01, "{v}");
    }

    #[test]
    fn recovers_from_silence_and_level_changes() {
        let fs = 1000.0;
        let mut nf = NoiseFloor::new(fs, 2.0);
        for _ in 0..3000 {
            nf.tick(-180.0); // digital silence: ignored
        }
        let mut v = 0.0;
        for _ in 0..500 {
            v = nf.tick(-70.0);
        }
        assert!((v + 70.0).abs() < 0.01, "{v}");
        // bed rises by 20 dB: floor follows within one window (~2 s)
        for _ in 0..2600 {
            v = nf.tick(-50.0);
        }
        assert!((v + 50.0).abs() < 0.01, "{v}");
    }
}
