//! Lock-free telemetry shared between the audio thread (writer) and the UI (reader).

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

/// f32 stored in an AtomicU32 (relaxed ordering is fine for meters).
#[derive(Default)]
pub struct AtomicF32(AtomicU32);

impl AtomicF32 {
    pub fn new(v: f32) -> Self {
        Self(AtomicU32::new(v.to_bits()))
    }
    #[inline]
    pub fn store(&self, v: f32) {
        self.0.store(v.to_bits(), Ordering::Relaxed)
    }
    #[inline]
    pub fn load(&self) -> f32 {
        f32::from_bits(self.0.load(Ordering::Relaxed))
    }
}

#[derive(Default)]
pub struct Telemetry {
    pub in_peak_db: [AtomicF32; 8],
    pub out_peak_db: [AtomicF32; 2],
    /// Gain applied by the gaming processor, per band (max over channels, dB).
    pub band_gain_db: [AtomicF32; 3],
    pub duck_db: AtomicF32,
    /// Average STFT ambience attenuation (dB, ≤ 0).
    pub ambience_db: AtomicF32,
    pub limiter_gr_db: AtomicF32,
    /// Footstep-enhancement confidence (0…1) and footsteps recognised so far.
    pub footstep_confidence: AtomicF32,
    pub footsteps: AtomicU64,
    /// DSP time / real-time budget of the last callback (0…1+).
    pub cpu_load: AtomicF32,
    pub cpu_load_peak: AtomicF32,
    pub blocks: AtomicU64,
    pub input_channels: AtomicU32,
    pub sample_rate: AtomicU32,
    pub latency_frames: AtomicU32,
    /// Jitter cushion (FIFO target) between the game source and the headset, in frames.
    /// It grows after a dropout and shrinks back slowly while playback stays clean.
    pub cushion_frames: AtomicU32,
    pub underruns: AtomicU64,
    pub overruns: AtomicU64,
    pub filters_ready: AtomicBool,
    pub building_filters: AtomicBool,
    /// Volume set from outside the profile (written by the app, read by the engine):
    /// dB, 0 = unity (the default), at or below -100 = muted. The app uses it to follow
    /// the Windows volume of the virtual cable, which Windows does not apply itself.
    pub external_gain_db: AtomicF32,
}

impl Telemetry {
    pub fn new() -> Self {
        let t = Self::default();
        for m in &t.in_peak_db {
            m.store(-120.0);
        }
        for m in &t.out_peak_db {
            m.store(-120.0);
        }
        t
    }
}
