//! Diagnose clicks while Cosmos runs: record the virtual cable (what the game sends) and the
//! headset (what Cosmos plays) through WASAPI loopback for a few seconds, log the capture
//! callback timing, and look for discontinuities in both.
//!
//! cargo run --release -p cosmos-audio --example probe_clicks [seconds]

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use cosmos_audio::devices::{device_by_id, enumerate};
use cpal::traits::{DeviceTrait, StreamTrait};

struct Rec {
    ch: usize,
    data: Vec<f32>,
    packets: Vec<(f64, usize)>,
}

fn record(name_part: &str, t0: Instant) -> anyhow::Result<(cpal::Stream, Arc<Mutex<Rec>>, String)> {
    let info = enumerate()
        .into_iter()
        .find(|d| d.name.contains(name_part) && d.max_output_channels() > 0)
        .ok_or_else(|| anyhow::anyhow!("no output device matching {name_part}"))?;
    let dev = device_by_id(&info.id).ok_or_else(|| anyhow::anyhow!("open {}", info.name))?;
    let cfg = dev.default_output_config()?;
    let ch = cfg.channels() as usize;
    let rec = Arc::new(Mutex::new(Rec { ch, data: Vec::with_capacity(48_000 * ch * 20), packets: Vec::new() }));
    let r2 = rec.clone();
    let stream = dev.build_input_stream::<f32, _, _>(
        cpal::StreamConfig { channels: cfg.channels(), sample_rate: cfg.sample_rate(), buffer_size: cpal::BufferSize::Default },
        move |d: &[f32], _| {
            let mut r = r2.lock().unwrap();
            let c = r.ch;
            r.packets.push((t0.elapsed().as_secs_f64(), d.len() / c));
            r.data.extend_from_slice(d);
        },
        |e| eprintln!("stream error: {e}"),
        None,
    )?;
    stream.play()?;
    Ok((stream, rec, format!("{} ({ch} ch @ {} Hz)", info.name, cfg.sample_rate())))
}

fn report(label: &str, r: &Rec) {
    let c = r.ch;
    let frames = r.data.len() / c;
    println!("\n== {label}: {frames} frames, {} callbacks", r.packets.len());
    // callback timing
    let mut sizes: Vec<usize> = r.packets.iter().map(|p| p.1).collect();
    sizes.sort();
    let mut gaps: Vec<f64> = r.packets.windows(2).map(|w| (w[1].0 - w[0].0) * 1000.0).collect();
    gaps.sort_by(|a, b| a.partial_cmp(b).unwrap());
    if !gaps.is_empty() {
        let q = |v: &[f64], p: f64| v[((v.len() - 1) as f64 * p) as usize];
        println!("  callback interval ms: median {:.1}  p95 {:.1}  p99 {:.1}  max {:.1}", q(&gaps, 0.5), q(&gaps, 0.95), q(&gaps, 0.99), gaps[gaps.len() - 1]);
        println!("  frames per callback: min {} median {} max {}", sizes[0], sizes[sizes.len() / 2], sizes[sizes.len() - 1]);
        let long = gaps.iter().filter(|g| **g > 25.0).count();
        // effective rate: frames delivered after the first callback / time span
        let (t_a, t_b) = (r.packets[0].0, r.packets[r.packets.len() - 1].0);
        let fr: usize = r.packets[1..].iter().map(|p| p.1).sum();
        println!("  effective rate: {:.1} Hz over {:.1} s", fr as f64 / (t_b - t_a), t_b - t_a);
        println!("  callbacks later than 25 ms: {long}");
    }
    // discontinuities: sample-to-sample jumps far above the local level
    let mono: Vec<f32> = (0..frames).map(|i| (0..c).map(|k| r.data[i * c + k]).sum::<f32>() / c as f32).collect();
    let mut clicks = Vec::new();
    let win = 240;
    for i in (win..frames.saturating_sub(win)).step_by(1) {
        let d2 = (mono[i + 1] - 2.0 * mono[i] + mono[i - 1]).abs();
        if d2 < 0.02 {
            continue;
        }
        // local typical second difference
        let mut s = 0.0f32;
        for j in (i - win)..(i - 4) {
            s += (mono[j + 1] - 2.0 * mono[j] + mono[j - 1]).abs();
        }
        let typ = s / (win - 4) as f32;
        if d2 > 12.0 * typ.max(1e-4) {
            if clicks.last().map_or(true, |l: &usize| i - *l > 480) {
                clicks.push(i);
            }
        }
    }
    // exact-silence holes inside sound (≥ 2 ms of zeros between loud parts)
    let mut holes = 0;
    let mut run = 0;
    for i in 0..frames {
        if mono[i] == 0.0 {
            run += 1;
        } else {
            if run >= 96 && i > run + 1 && mono[i - run - 1].abs() > 1e-3 {
                holes += 1;
            }
            run = 0;
        }
    }
    let peak = mono.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    println!("  peak {:.3}  clicks (sharp jumps) {}  zero holes {}", peak, clicks.len(), holes);
    let secs: Vec<String> = clicks.iter().take(12).map(|i| format!("{:.3}s", *i as f64 / 48_000.0)).collect();
    if !secs.is_empty() {
        println!("  first clicks at: {}", secs.join(" "));
    }
}

/// Average magnitude spectrum (dB) of the loud parts, 8192-point Hann, 50 % overlap.
fn spectrum(r: &Rec) -> Vec<f32> {
    const N: usize = 8192;
    let c = r.ch;
    let frames = r.data.len() / c;
    let mono: Vec<f32> = (0..frames).map(|i| (0..c).map(|k| r.data[i * c + k]).sum::<f32>()).collect();
    let mut planner = realfft::RealFftPlanner::<f32>::new();
    let fft = planner.plan_fft_forward(N);
    let mut acc = vec![0.0f64; N / 2 + 1];
    let mut buf = vec![0.0f32; N];
    let mut spec = fft.make_output_vec();
    let mut count = 0;
    let mut pos = 0;
    while pos + N <= frames {
        let seg = &mono[pos..pos + N];
        if seg.iter().map(|v| v * v).sum::<f32>() / N as f32 > 1e-9 {
            for i in 0..N {
                let w = 0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / N as f32).cos();
                buf[i] = seg[i] * w;
            }
            fft.process(&mut buf, &mut spec).unwrap();
            for (a, s) in acc.iter_mut().zip(&spec) {
                *a += s.norm_sqr() as f64;
            }
            count += 1;
        }
        pos += N / 2;
    }
    acc.iter().map(|a| (10.0 * (a / count.max(1) as f64 + 1e-20).log10()) as f32).collect()
}

/// Narrow peaks: bins that stand ≥ 12 dB above the median of ±40 bins around them.
fn tones(sp: &[f32], hz_per_bin: f32) -> Vec<(f32, f32)> {
    let mut out = Vec::new();
    for i in 45..sp.len() - 45 {
        if sp[i] < sp[i - 1] || sp[i] < sp[i + 1] {
            continue;
        }
        let mut nb: Vec<f32> = (i - 40..i + 40).filter(|j| j.abs_diff(i) > 3).map(|j| sp[j]).collect();
        nb.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let excess = sp[i] - nb[nb.len() / 2];
        if excess > 12.0 {
            out.push((i as f32 * hz_per_bin, excess));
        }
    }
    out.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap());
    out.truncate(10);
    out
}

fn main() -> anyhow::Result<()> {
    let secs: f64 = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(10.0);
    let t0 = Instant::now();
    let (s1, cable, n1) = record("CABLE Input", t0)?;
    let (s2, head, n2) = record("USB Audio Device", t0)?;
    println!("recording {secs} s from\n  game  : {n1}\n  output: {n2}");
    std::thread::sleep(Duration::from_secs_f64(secs));
    drop(s1);
    drop(s2);
    report("game audio into the cable", &cable.lock().unwrap());
    report("headset output from Cosmos", &head.lock().unwrap());
    let hz = 48_000.0 / 8192.0;
    let (si, so) = (spectrum(&cable.lock().unwrap()), spectrum(&head.lock().unwrap()));
    println!("\n== tonal peaks (Hz, dB above surroundings)");
    println!("  game  : {:?}", tones(&si, hz).iter().map(|(f, e)| format!("{f:.0}:{e:.0}")).collect::<Vec<_>>());
    println!("  output: {:?}", tones(&so, hz).iter().map(|(f, e)| format!("{f:.0}:{e:.0}")).collect::<Vec<_>>());
    // band levels, output relative to input (both normalised to their 200-2000 Hz level)
    let band = |sp: &[f32], lo: f32, hi: f32| {
        let (a, b) = ((lo / hz) as usize, (hi / hz) as usize);
        let p: f64 = sp[a..b].iter().map(|d| 10f64.powf(*d as f64 / 10.0)).sum::<f64>() / (b - a) as f64;
        10.0 * p.log10()
    };
    let (ri, ro) = (band(&si, 200.0, 2000.0), band(&so, 200.0, 2000.0));
    for (lo, hi) in [(20.0, 100.0), (100.0, 200.0), (500.0, 1000.0), (1000.0, 2000.0), (2000.0, 4000.0), (4000.0, 8000.0), (8000.0, 16000.0), (16000.0, 23000.0)] {
        println!("  {lo:>6.0}-{hi:<6.0} Hz  game {:+6.1} dB  output {:+6.1} dB", band(&si, lo, hi) - ri, band(&so, lo, hi) - ro);
    }
    Ok(())
}
