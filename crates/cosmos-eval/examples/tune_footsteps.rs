//! Which processing stage costs footstep localisation? Renders the Test lab's footstep
//! stimulus (two steps, −12 dB peak, constant-power panned on the 7.1 ring) through a profile
//! and stage-by-stage variants of it, and classifies the result with the template model
//! (templates built from the same footstep stimulus).
//!
//! `cargo run --release -p cosmos-eval --example tune_footsteps [-- path/to/current_profile.json]`

use cosmos_engine::gaming::GamingPreset;
use cosmos_engine::spatial::hrir_prep::HrtfAnalysis;
use cosmos_engine::spatial::HrirDataset;
use cosmos_engine::Profile;
use cosmos_eval::localization as loc;
use cosmos_eval::render::{pan_ring, render};
use cosmos_eval::signals::footstep;

const FS: f32 = 48_000.0;

fn stimulus(seed: u64) -> Vec<f32> {
    let mut x = footstep(FS, seed ^ 7, -12.0);
    x.extend(std::iter::repeat_n(0.0, (0.25 * FS) as usize));
    x.extend(footstep(FS, seed ^ 8, -12.0));
    x
}

struct Score {
    lat_err: f32,
    pull: f32,
    fb: f32,
    between_err: f32,
}

fn run(p: &Profile, matched: &[loc::Template], other: &[loc::Template]) -> (Score, Score) {
    let spk = [-30.0f32, 30.0, 0.0, -140.0, 140.0, -90.0, 90.0];
    let mut res = [vec![], vec![]];
    let mut az = -175.0f32;
    let mut seed = 1u64;
    while az < 180.0 {
        // stimulus in a 1.2 s window, like a Test lab trial (processing state from silence)
        let mut x = stimulus(seed);
        seed += 1;
        let pre = (0.3 * FS) as usize;
        let mut sig = vec![0.0; pre];
        sig.append(&mut x);
        sig.extend(std::iter::repeat_n(0.0, (0.35 * FS) as usize));
        let input = pan_ring(&sig, az, &p.spatial.speaker_az);
        let y = render(p, &input, FS, 512);
        let f = loc::features(&y[0][pre..], &y[1][pre..], FS, None);
        res[0].push((az, loc::predict(&f, matched).0));
        res[1].push((az, loc::predict(&f, other).0));
        az += 10.0;
    }
    let score = |v: &Vec<(f32, f32)>| {
        let n = v.len() as f32;
        let mut s = Score { lat_err: 0.0, pull: 0.0, fb: 0.0, between_err: 0.0 };
        let mut nb: f32 = 0.0;
        let mut nfb: f32 = 0.0;
        for &(t, pr) in v {
            let le = (loc::lateral(t) - loc::lateral(pr)).abs();
            s.lat_err += le / n;
            s.pull += (loc::lateral(pr).abs() - loc::lateral(t).abs()) / n;
            if spk.iter().all(|&a| loc::ang_err(a, t) > 10.0) {
                s.between_err += le;
                nb += 1.0;
            }
            if (t.abs() - 90.0).abs() >= 15.0 {
                nfb += 1.0;
                if loc::front_back_confused(t, pr) {
                    s.fb += 1.0;
                }
            }
        }
        s.between_err /= nb.max(1.0);
        s.fb = 100.0 * s.fb / nfb.max(1.0);
        s
    };
    (score(&res[0]), score(&res[1]))
}

fn main() {
    let ds = HrirDataset::default_kemar();
    let a = HrtfAnalysis::new(&ds);
    let st = stimulus(1234);
    let matched = loc::templates(&ds, &a, &st, 0.0, 0.0, 0);
    let other = loc::templates(&ds, &a, &st, 0.0, 3.0, 99);

    let user: Profile = match std::env::args().nth(1) {
        Some(path) => Profile::load(std::path::Path::new(&path)).expect("profile"),
        None => Profile::preset(GamingPreset::CompetitiveFps),
    };
    let custom = |f: &dyn Fn(&mut Profile)| {
        let mut p = user.clone();
        p.gaming.preset = GamingPreset::Custom;
        p.gaming.use_advanced = true;
        p.gaming.advanced = user.gaming.effective();
        p.gaming.advanced_ambience = user.gaming.effective_ambience();
        f(&mut p);
        p
    };
    let mut no_gaming = user.clone();
    no_gaming.gaming.enabled = false;
    let mut cands: Vec<(&str, Profile)> = vec![
        ("plain HRIR", cosmos_eval::systems::plain_hrir()),
        ("your profile", user.clone()),
        ("- footstep stage off", no_gaming.clone()),
        ("- ambience suppression off", custom(&|p| p.gaming.advanced_ambience.enabled = false)),
        ("- multiband off", custom(&|p| p.gaming.advanced.enabled = false)),
        ("- transient lift off", custom(&|p| p.gaming.advanced.transient.iter_mut().for_each(|t| t.enabled = false))),
        ("- upward compression off", custom(&|p| p.gaming.advanced.dynamics.iter_mut().for_each(|d| d.up_enabled = false))),
        ("  channel link 1.0", custom(&|p| p.gaming.advanced.dynamics.iter_mut().for_each(|d| d.link = 1.0))),
        ("- front/back enhance 1.0", {
            let mut p = user.clone();
            p.spatial.spectral_enhance = 1.0;
            p
        }),
        ("- room off", {
            let mut p = user.clone();
            p.spatial.room_amount = 0.0;
            p
        }),
    ];
    if let Ok(only) = std::env::var("ONLY") {
        cands.retain(|(n, _)| n.contains(&only));
    }
    let rows: Vec<String> = std::thread::scope(|s| {
        let hs: Vec<_> = cands
            .iter()
            .map(|(name, p)| {
                let (m, o) = (&matched, &other);
                s.spawn(move || {
                    let (a, b) = run(p, m, o);
                    format!(
                        "{name:28} | lateral err {:5.1} {:5.1} | between speakers {:5.1} {:5.1} | side pull {:+5.1} {:+5.1} | F/B {:4.0}% {:4.0}%",
                        a.lat_err, b.lat_err, a.between_err, b.between_err, a.pull, b.pull, a.fb, b.fb
                    )
                })
            })
            .collect();
        hs.into_iter().map(|h| h.join().unwrap()).collect()
    });
    println!("{:28} | (matched listener, other listener)", "variant");
    for r in rows {
        println!("{r}");
    }
}
