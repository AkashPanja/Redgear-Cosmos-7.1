//! CPU cost of the real-time path (offline, single thread, wall clock).

use std::time::Instant;

use cosmos_engine::{EngineController, Profile};

use crate::signals::pink;

#[derive(Clone, Debug)]
pub struct BenchResult {
    pub host_block: usize,
    pub sample_rate: f32,
    /// processing time / audio time (lower is better; 1.0 = full core)
    pub realtime_load: f64,
    /// worst single callback relative to its deadline (includes OS scheduling jitter)
    pub worst_callback_load: f64,
    /// 99.9th percentile callback time relative to its deadline
    pub p999_callback_load: f64,
    pub latency_ms: f32,
}

pub fn bench(profile: &Profile, fs: f32, host_block: usize, seconds: f32) -> BenchResult {
    let (mut ctl, mut rt) = EngineController::create(fs, 128, profile.clone());
    ctl.wait_ready();
    let n = (seconds * fs) as usize;
    let chans: Vec<Vec<f32>> = (0..8).map(|c| pink(n, 50 + c as u64)).collect();
    let mut input = vec![0.0f32; n * 8];
    for f in 0..n {
        for c in 0..8 {
            input[f * 8 + c] = chans[c][f] * 0.3;
        }
    }
    let mut out = vec![0.0f32; host_block * 2];
    // warm-up
    for b in input.chunks(host_block * 8).take(50) {
        rt.process_interleaved(b, 8, &mut out[..b.len() / 8 * 2], 2);
    }
    let deadline = host_block as f64 / fs as f64;
    let mut loads = Vec::with_capacity(n / host_block + 1);
    let t0 = Instant::now();
    for b in input.chunks(host_block * 8) {
        let t = Instant::now();
        rt.process_interleaved(b, 8, &mut out[..b.len() / 8 * 2], 2);
        loads.push(t.elapsed().as_secs_f64() / deadline);
    }
    let total = t0.elapsed().as_secs_f64();
    loads.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let worst = loads.last().copied().unwrap_or(0.0);
    let p999 = loads[((loads.len() as f64 * 0.999) as usize).min(loads.len() - 1)];
    ctl.poll();
    BenchResult { host_block, sample_rate: fs, realtime_load: total / seconds as f64, worst_callback_load: worst, p999_callback_load: p999, latency_ms: rt.latency() as f32 / fs * 1000.0 }
}
