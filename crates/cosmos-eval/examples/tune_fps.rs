//! Sweep the Competitive FPS settings through the localisation model and the footstep scene.
//!
//! `cargo run --release -p cosmos-eval --example tune_fps`
//!
//! Columns: lateral bias = mean(|lateral(pred)| − |lateral(target)|) in degrees (> 0: sounds
//! heard further to the side than they are), lat err = mean |lateral error|, F/B = front/back
//! confusion rate; for the footstep scene, FMR = footstep-to-masker ratio in 1–6 kHz (dB) in
//! quiet and loud moments, and the predicted direction of footsteps at −140°, −60° and 30°.

use cosmos_engine::gaming::GamingPreset;
use cosmos_engine::Profile;
use cosmos_eval::localization as loc;
use cosmos_eval::scenario::{footstep_eval, listener_models, localization_sweep, LocResult};

fn bias(r: &LocResult) -> f32 {
    r.per_target.iter().map(|&(t, p)| loc::lateral(p).abs() - loc::lateral(t).abs()).sum::<f32>() / r.n as f32
}

fn main() {
    let models = listener_models(0.0);
    let base = Profile::preset(GamingPreset::CompetitiveFps);
    let only = std::env::args().nth(1);
    let mut cands: Vec<(String, Profile)> = vec![("plain HRIR".into(), cosmos_eval::systems::plain_hrir())];
    for width in [1.0f32, 1.1] {
        for enh in [1.0f32, 1.2, 1.4] {
            for link in [0.8f32, 1.0] {
                for foot in [0.6f32, 1.0] {
                    let mut p = base.clone();
                    p.spatial.width = width;
                    p.spatial.spectral_enhance = enh;
                    p.gaming.link = link;
                    p.gaming.footstep_amount = foot;
                    p.gaming.advanced = p.gaming.derived();
                    p.gaming.advanced_ambience = p.gaming.derived_ambience();
                    cands.push((format!("w{width:.1} enh{enh:.1} link{link:.1} foot{foot:.1}"), p));
                }
            }
        }
    }
    if let Some(f) = only {
        cands.retain(|(n, _)| n.contains(&f) || n == "plain HRIR");
    }
    let rows: Vec<String> = std::thread::scope(|s| {
        let hs: Vec<_> = cands
            .iter()
            .map(|(name, p)| {
                let models = &models;
                s.spawn(move || {
                    let (m, q) = localization_sweep(p, models, 15.0);
                    let steps: Vec<_> = [-140.0f32, -60.0, 30.0].iter().map(|&az| footstep_eval(p, models, az, -30.0)).collect();
                    let fmr_q = steps.iter().map(|r| r.fmr_quiet_db).sum::<f32>() / 3.0;
                    let fmr_l = steps.iter().map(|r| r.fmr_loud_db).sum::<f32>() / 3.0;
                    let dirs: Vec<String> = steps.iter().map(|r| format!("{:5.0}", r.step_pred_perturbed)).collect();
                    format!(
                        "{name:34} | bias {:+5.1} {:+5.1} | lat err {:5.1} {:5.1} | F/B {:4.0}% {:4.0}% | FMR quiet {:+5.1} loud {:+5.1} | steps {}",
                        bias(&m),
                        bias(&q),
                        m.mean_lat_err,
                        q.mean_lat_err,
                        m.fb_rate * 100.0,
                        q.fb_rate * 100.0,
                        fmr_q,
                        fmr_l,
                        dirs.join(" ")
                    )
                })
            })
            .collect();
        hs.into_iter().map(|h| h.join().unwrap()).collect()
    });
    println!("{:34} | bias matched/other | lat err m/o | F/B m/o | footstep FMR dB | dir of steps at -140 -60 30 (other listener)", "setting");
    for r in rows {
        println!("{r}");
    }
}
