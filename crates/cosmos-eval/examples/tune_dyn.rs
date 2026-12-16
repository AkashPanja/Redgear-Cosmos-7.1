//! Loud-event handling for footsteps: variants of the Competitive FPS multiband settings.
//!
//! `cargo run --release -p cosmos-eval --example tune_dyn`

use cosmos_engine::gaming::GamingPreset;
use cosmos_engine::Profile;
use cosmos_eval::localization as loc;
use cosmos_eval::scenario::{footstep_eval, listener_models, localization_sweep};

fn main() {
    let models = listener_models(0.0);
    let mut base = Profile::preset(GamingPreset::CompetitiveFps);
    base.spatial.width = 1.0;
    let custom = |f: &dyn Fn(&mut Profile)| {
        let mut p = base.clone();
        p.gaming.preset = GamingPreset::Custom;
        p.gaming.use_advanced = true;
        p.gaming.advanced = p.gaming.derived();
        p.gaming.advanced_ambience = p.gaming.derived_ambience();
        f(&mut p);
        p
    };
    let cands: Vec<(&str, Profile)> = vec![
        ("A current (width 1.0)", base.clone()),
        ("B mid/high comp 3:1 -22 dB", custom(&|p| {
            for b in 1..3 {
                p.gaming.advanced.dynamics[b].comp_ratio = 3.0;
                p.gaming.advanced.dynamics[b].comp_threshold_db = -22.0;
            }
        })),
        ("C B + low duck 10 dB", custom(&|p| {
            for b in 1..3 {
                p.gaming.advanced.dynamics[b].comp_ratio = 3.0;
                p.gaming.advanced.dynamics[b].comp_threshold_db = -22.0;
            }
            p.gaming.advanced.low_duck.max_depth_db = 10.0;
            p.gaming.advanced.low_duck.threshold_db = -34.0;
        })),
        ("D C + fast release 60 ms", custom(&|p| {
            for b in 1..3 {
                p.gaming.advanced.dynamics[b].comp_ratio = 3.0;
                p.gaming.advanced.dynamics[b].comp_threshold_db = -22.0;
                p.gaming.advanced.dynamics[b].release_ms = 60.0;
            }
            p.gaming.advanced.low_duck.max_depth_db = 10.0;
            p.gaming.advanced.low_duck.threshold_db = -34.0;
        })),
        ("E D + low comp 4:1", custom(&|p| {
            for b in 1..3 {
                p.gaming.advanced.dynamics[b].comp_ratio = 3.0;
                p.gaming.advanced.dynamics[b].comp_threshold_db = -22.0;
                p.gaming.advanced.dynamics[b].release_ms = 60.0;
            }
            p.gaming.advanced.dynamics[0].comp_ratio = 4.0;
            p.gaming.advanced.low_duck.max_depth_db = 10.0;
            p.gaming.advanced.low_duck.threshold_db = -34.0;
        })),
        ("F E + more lift (high +12 dB)", custom(&|p| {
            for b in 1..3 {
                p.gaming.advanced.dynamics[b].comp_ratio = 3.0;
                p.gaming.advanced.dynamics[b].comp_threshold_db = -22.0;
                p.gaming.advanced.dynamics[b].release_ms = 60.0;
            }
            p.gaming.advanced.dynamics[0].comp_ratio = 4.0;
            p.gaming.advanced.dynamics[2].up_max_gain_db = 12.0;
            p.gaming.advanced.dynamics[1].up_max_gain_db = 8.0;
            p.gaming.advanced.low_duck.max_depth_db = 10.0;
            p.gaming.advanced.low_duck.threshold_db = -34.0;
        })),
    ];
    let rows: Vec<String> = std::thread::scope(|s| {
        let hs: Vec<_> = cands
            .iter()
            .map(|(name, p)| {
                let models = &models;
                s.spawn(move || {
                    let (m, q) = localization_sweep(p, models, 15.0);
                    let bias = q.per_target.iter().map(|&(t, pr)| loc::lateral(pr).abs() - loc::lateral(t).abs()).sum::<f32>() / q.n as f32;
                    let st: Vec<_> = [-140.0f32, -60.0, 30.0].iter().map(|&az| footstep_eval(p, models, az, -30.0)).collect();
                    let avg = |f: &dyn Fn(&cosmos_eval::scenario::FootstepResult) -> f32| st.iter().map(f).sum::<f32>() / 3.0;
                    format!(
                        "{name:30} | FMR quiet {:+5.1} loud {:+5.1} | step vs mix {:+5.1} dB | out rms {:6.1} peak {:5.1} | lat err {:4.1}/{:4.1} bias {:+4.1} F/B {:3.0}% | sep resid {:5.1}",
                        avg(&|r| r.fmr_quiet_db),
                        avg(&|r| r.fmr_loud_db),
                        avg(&|r| r.step_re_mix_db),
                        avg(&|r| r.out_rms_db),
                        avg(&|r| r.out_peak_db),
                        m.mean_lat_err,
                        q.mean_lat_err,
                        bias,
                        q.fb_rate * 100.0,
                        avg(&|r| r.sep_residual_db),
                    )
                })
            })
            .collect();
        hs.into_iter().map(|h| h.join().unwrap()).collect()
    });
    for r in rows {
        println!("{r}");
    }
}
