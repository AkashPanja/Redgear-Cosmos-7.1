//! Footstep detection / enhancement benchmark (docs/FOOTSTEPS.md §8).
//!
//! `cargo run --release -p cosmos-eval --example footstep_bench`
//! Env: SENS (0…1, default: the shipped default), THR (confidence threshold, default 0.5).

use std::time::Instant;

use cosmos_engine::dsp::footstep::FootstepParams;
use cosmos_eval::footbench::*;

fn env(k: &str, d: f32) -> f32 {
    std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(d)
}

fn main() {
    let sens = env("SENS", FootstepParams::default().sensitivity);
    let thr = env("THR", 0.5);
    let fp = FootstepParams { enabled: true, sensitivity: sens, ..Default::default() };
    let scenes = scenes();
    if let Ok(name) = std::env::var("DUMP") {
        for s in scenes.iter().filter(|s| s.name == name) {
            let (_, ev) = detect(&s.mix(1.0), fp);
            let lab: Vec<String> = s.labels.iter().map(|l| format!("{:.3}", *l as f32 / FS)).collect();
            println!("labels: {}", lab.join(" "));
            for e in &ev {
                let t = e.decided_at as f32 / FS;
                let near = s.labels.iter().any(|&l| { let d = t - l as f32 / FS; (0.0..0.1).contains(&d) });
                println!("{t:8.3}  pl {:.2}  conf {:.2}  track {:3}  {}", e.plausibility, e.confidence, e.track, if near { "STEP" } else { "" });
            }
        }
        return;
    }
    println!("## Detection (sensitivity {sens}, confidence >= {thr})\n");
    println!("| scene | steps | TP | FP | FN | precision | recall | F1 | FP/min | latency ms | plausible-only recall | step channels all boosted |");
    println!("|---|---|---|---|---|---|---|---|---|---|---|---|");
    let mut pos = DetScore::default();
    let mut neg = DetScore::default();
    for s in &scenes {
        let (_, ev) = detect(&s.mix(1.0), fp);
        let d = score_with(&s.labels, &ev, thr, s.len(), |o, e| {
            let truth = step_channels(s, o);
            truth & e.channels == truth
        });
        let any = score(&s.labels, &ev, 0.0, s.len());
        println!(
            "| {} | {} | {} | {} | {} | {:.2} | {:.2} | {:.2} | {:.1} | {:.1} | {:.2} | {} |",
            s.name, s.labels.len(), d.tp, d.fp, d.fn_, d.precision(), d.recall(), d.f1(), d.fp_per_min(), d.latency_ms, any.recall(),
            if d.tp > 0 { format!("{}/{}", d.channels_ok, d.tp) } else { "–".into() }
        );
        if s.labels.is_empty() { neg.add(&d) } else { pos.add(&d) }
    }
    let mut all = pos;
    all.add(&neg);
    println!(
        "| **footstep scenes** | | {} | {} | {} | {:.2} | {:.2} | {:.2} | {:.1} | {:.1} | | {}/{} |",
        pos.tp, pos.fp, pos.fn_, pos.precision(), pos.recall(), pos.f1(), pos.fp_per_min(), pos.latency_ms, pos.channels_ok, pos.tp
    );
    println!("| **negative scenes** | | | {} | | | | | {:.1} | | | |", neg.fp, neg.fp_per_min());
    println!("| **all** | | {} | {} | {} | {:.2} | {:.2} | {:.2} | {:.1} | | | |\n", all.tp, all.fp, all.fn_, all.precision(), all.recall(), all.f1(), all.fp_per_min());

    if std::env::var("DET_ONLY").is_ok() {
        return;
    }
    println!("## Enhancement A/B (Hagerman separation; dB)\n");
    println!("| scene | system | FMR gain | step level | masker outside steps | ΔILD step | peak dBFS |");
    println!("|---|---|---|---|---|---|---|");
    for s in scenes.iter().filter(|s| !s.labels.is_empty()) {
        for sys in [System::Bypass, System::FootstepOnly, System::Fps, System::FpsFootstep, System::FpsLinkedFootstep] {
            let e = enhancement(s, || system(sys, fp));
            println!(
                "| {} | {:?} | {:+.2} | {:+.2} | {:+.2} | {:.2} | {:.1} |",
                s.name, sys, e.fmr_gain_db, e.step_gain_db, e.masker_outside_db, e.ild_dev_db, e.peak_db
            );
        }
    }
    println!("\n## CPU (8 ch, 48 kHz, {BLOCK}-sample blocks)\n");
    let x = scenes[4].mix(1.0);
    let secs = x[0].len() as f32 / FS;
    for sys in [System::Bypass, System::FootstepOnly, System::Fps, System::FpsFootstep, System::FpsLinkedFootstep] {
        let mut best = f32::MAX;
        for _ in 0..3 {
            let t = Instant::now();
            let _ = run(&x, system(sys, fp));
            best = best.min(t.elapsed().as_secs_f32());
        }
        println!("- {sys:?}: {:.1} ms per second of audio ({:.2} % of one core)", best / secs * 1000.0, best / secs * 100.0);
    }
}
