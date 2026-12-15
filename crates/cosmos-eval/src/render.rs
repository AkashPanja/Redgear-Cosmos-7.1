//! Offline rendering through the real engine (same code path as the live audio callback).

use cosmos_engine::{EngineController, Profile};

/// Render planar 8-channel input (canonical order FL FR FC LFE BL BR SL SR) through `profile`.
/// Returns latency-compensated binaural output `[left, right]` of the same length.
pub fn render(profile: &Profile, input: &[Vec<f32>; 8], fs: f32, host_block: usize) -> [Vec<f32>; 2] {
    let (mut ctl, mut rt) = EngineController::create(fs, 128, profile.clone());
    ctl.wait_ready();
    if let Some(e) = &ctl.last_error {
        panic!("filter build failed: {e}");
    }
    let n = input[0].len();
    let lat = rt.latency();
    let total = n + lat;
    let mut out = [Vec::with_capacity(total), Vec::with_capacity(total)];
    let mut ibuf = vec![0.0f32; host_block * 8];
    let mut obuf = vec![0.0f32; host_block * 2];
    let mut pos = 0;
    let mut first = true;
    while pos < total {
        let fr = host_block.min(total - pos);
        for f in 0..fr {
            for c in 0..8 {
                ibuf[f * 8 + c] = input[c].get(pos + f).copied().unwrap_or(0.0);
            }
        }
        rt.process_interleaved(&ibuf[..fr * 8], 8, &mut obuf[..fr * 2], 2);
        if first {
            // the filter set arrives through the command queue on the first callback
            first = false;
            ctl.poll();
        }
        for f in 0..fr {
            out[0].push(obuf[f * 2]);
            out[1].push(obuf[f * 2 + 1]);
        }
        pos += fr;
    }
    ctl.poll();
    out[0].drain(..lat);
    out[1].drain(..lat);
    out
}

/// Constant-power pan of a mono signal to compass azimuth `az` over the horizontal speaker
/// ring of the given speaker azimuths (LFE, index 3, excluded).
pub fn pan_ring(x: &[f32], az: f32, speaker_az: &[f32; 8]) -> [Vec<f32>; 8] {
    let mut ring: Vec<(f32, usize)> = (0..8).filter(|&i| i != 3).map(|i| (speaker_az[i].rem_euclid(360.0), i)).collect();
    ring.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
    let a = az.rem_euclid(360.0);
    let mut out: [Vec<f32>; 8] = Default::default();
    for o in out.iter_mut() {
        *o = vec![0.0; x.len()];
    }
    for k in 0..ring.len() {
        let (a0, i0) = ring[k];
        let (mut a1, i1) = ring[(k + 1) % ring.len()];
        if a1 <= a0 {
            a1 += 360.0;
        }
        let mut t = a;
        if t < a0 {
            t += 360.0;
        }
        if t >= a0 && t < a1 {
            let p = (t - a0) / (a1 - a0) * std::f32::consts::FRAC_PI_2;
            let (g0, g1) = (p.cos(), p.sin());
            for (j, v) in x.iter().enumerate() {
                out[i0][j] += g0 * v;
                out[i1][j] += g1 * v;
            }
            break;
        }
    }
    out
}

pub fn rms_db(x: &[f32]) -> f32 {
    let e = x.iter().map(|v| (*v as f64) * (*v as f64)).sum::<f64>() / x.len().max(1) as f64;
    (10.0 * e.max(1e-30).log10()) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pan_is_constant_power_and_hits_speakers() {
        let az = cosmos_engine::spatial::SpatialParams::default().speaker_az;
        let x = vec![1.0f32; 4];
        for t in [0.0f32, 15.0, 60.0, 140.0, 180.0, -100.0, -30.0] {
            let p = pan_ring(&x, t, &az);
            let e: f32 = p.iter().map(|c| c[0] * c[0]).sum();
            assert!((e - 1.0).abs() < 1e-5, "{t}: {e}");
        }
        let p = pan_ring(&x, 140.0, &az);
        assert!((p[5][0] - 1.0).abs() < 1e-6);
        let p = pan_ring(&x, -140.0, &az);
        assert!((p[4][0] - 1.0).abs() < 1e-6);
    }
}
