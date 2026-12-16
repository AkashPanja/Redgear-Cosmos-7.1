//! `cosmos-cli` — command-line front end for the Cosmos engine.
//!
//! ```text
//! cosmos-cli devices                         list audio devices and their real capabilities
//! cosmos-cli render IN.wav OUT.wav [P]       offline render (any channel count → binaural)
//! cosmos-cli testsignals DIR                 write 8-channel test WAVs (channel walk, scene, sweep)
//! cosmos-cli eval [--out FILE] [--quick]     objective evaluation → Markdown report
//! cosmos-cli bench [P] [--block N]           CPU cost of the real-time path
//! cosmos-cli export-hesuvi OUT.wav [P]       14-channel HeSuVi/Equalizer APO HRIR
//! cosmos-cli export-profile OUT.json [P]     write a profile JSON for editing
//! cosmos-cli run --source S --output ID [P]  headless real-time processing
//! cosmos-cli check-setup                     is the virtual 7.1 cable installed and set to 7.1?
//! cosmos-cli backup DIR / restore DIR        settings + profiles for a Windows reinstall
//!
//! P = --preset competitive|natural|cinematic|custom|plain|downmix  or  --profile FILE.json
//! S = capture:<device id> | loopback:<output device id>
//! ```

use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};

use cosmos_engine::gaming::GamingPreset;
use cosmos_engine::spatial::layout::InputLayout;
use cosmos_engine::Profile;

struct Args(Vec<String>);

impl Args {
    fn flag(&mut self, name: &str) -> bool {
        if let Some(i) = self.0.iter().position(|a| a == name) {
            self.0.remove(i);
            true
        } else {
            false
        }
    }
    fn opt(&mut self, name: &str) -> Result<Option<String>> {
        if let Some(i) = self.0.iter().position(|a| a == name) {
            if i + 1 >= self.0.len() {
                bail!("{name} needs a value");
            }
            let v = self.0.remove(i + 1);
            self.0.remove(i);
            Ok(Some(v))
        } else {
            Ok(None)
        }
    }
    fn positional(&mut self, what: &str) -> Result<String> {
        if self.0.is_empty() || self.0[0].starts_with("--") {
            bail!("missing {what}");
        }
        Ok(self.0.remove(0))
    }
    fn finish(&self) -> Result<()> {
        if !self.0.is_empty() {
            bail!("unexpected arguments: {:?}", self.0);
        }
        Ok(())
    }
}

fn profile_from(args: &mut Args) -> Result<Profile> {
    if let Some(path) = args.opt("--profile")? {
        return Profile::load(Path::new(&path)).with_context(|| format!("loading profile {path}"));
    }
    let name = args.opt("--preset")?.unwrap_or_else(|| "natural".into());
    Ok(match name.to_ascii_lowercase().as_str() {
        "competitive" | "fps" => Profile::preset(GamingPreset::CompetitiveFps),
        "natural" => Profile::preset(GamingPreset::NaturalGaming),
        "cinematic" => Profile::preset(GamingPreset::Cinematic),
        "custom" => Profile::preset(GamingPreset::Custom),
        "plain" => cosmos_eval::systems::plain_hrir(),
        "downmix" | "bypass" => Profile::reference_downmix(),
        other => bail!("unknown preset '{other}'"),
    })
}

fn main() {
    let mut argv: Vec<String> = std::env::args().skip(1).collect();
    if argv.is_empty() || argv[0] == "-h" || argv[0] == "--help" {
        print!("{}", include_str!("usage.txt"));
        return;
    }
    let cmd = argv.remove(0);
    let mut args = Args(argv);
    let r = match cmd.as_str() {
        "devices" | "probe" => devices(&mut args),
        "render" => render(&mut args),
        "testsignals" => testsignals(&mut args),
        "eval" => eval(&mut args),
        "bench" => bench(&mut args),
        "export-hesuvi" => export_hesuvi(&mut args),
        "export-profile" => export_profile(&mut args),
        "run" => run(&mut args),
        "check-setup" => check_setup(&mut args),
        "backup" => backup(&mut args),
        "restore" => restore(&mut args),
        _ => Err(anyhow::anyhow!("unknown command '{cmd}' (try --help)")),
    };
    if let Err(e) = r {
        eprintln!("error: {e:#}");
        std::process::exit(1);
    }
}

fn devices(args: &mut Args) -> Result<()> {
    args.finish()?;
    let list = cosmos_audio::enumerate();
    if list.is_empty() {
        println!("no audio devices found");
    }
    for d in list {
        println!("{}", d.capability_report());
    }
    Ok(())
}

/// Is the virtual 7.1 cable installed and set to 7.1? Exit code 0 = ready, 2 = no cable,
/// 3 = cable present but not 8 channels (used by scripts/setup-after-reinstall.ps1).
fn check_setup(args: &mut Args) -> Result<()> {
    args.finish()?;
    let list = cosmos_audio::enumerate();
    let s = cosmos_audio::routing::suggest(&list);
    let name = |id: &Option<String>| id.as_ref().and_then(|id| list.iter().find(|d| &d.id == id)).map(|d| d.name.clone()).unwrap_or_else(|| "(none)".into());
    println!("cable:   {}", s.cable.explain());
    println!("source:  {}", name(&s.source.as_ref().map(|x| x.1.clone())));
    println!("headset: {}", name(&s.output));
    let code = match s.cable {
        cosmos_audio::CableStatus::Ready { .. } => 0,
        cosmos_audio::CableStatus::NotFound => 2,
        cosmos_audio::CableStatus::NotSurround { .. } => 3,
    };
    std::process::exit(code);
}

/// Copy settings and profiles to DIR (reinstall kit).
fn backup(args: &mut Args) -> Result<()> {
    let dir = args.positional("backup folder")?;
    args.finish()?;
    let n = cosmos_engine::profile::copy_config(&cosmos_engine::profile::config_dir(), Path::new(&dir))?;
    println!("backed up {n} file(s) to {dir}");
    Ok(())
}

/// Restore settings and profiles from DIR. Existing configuration is first copied to a
/// time-stamped folder next to it.
fn restore(args: &mut Args) -> Result<()> {
    let dir = args.positional("backup folder")?;
    args.finish()?;
    let cfg = cosmos_engine::profile::config_dir();
    if cfg.is_dir() {
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let old = cfg.with_file_name(format!("{}-before-restore-{stamp}", cfg.file_name().and_then(|n| n.to_str()).unwrap_or("cosmos")));
        let n = cosmos_engine::profile::copy_config(&cfg, &old)?;
        if n > 0 {
            println!("previous configuration saved to {}", old.display());
        }
    }
    let n = cosmos_engine::profile::copy_config(Path::new(&dir), &cfg)?;
    println!("restored {n} file(s) from {dir} to {}", cfg.display());
    Ok(())
}

fn read_wav(path: &Path) -> Result<(u32, usize, Vec<f32>)> {
    let mut r = hound::WavReader::open(path).with_context(|| format!("opening {}", path.display()))?;
    let spec = r.spec();
    let data: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Float => r.samples::<f32>().collect::<std::result::Result<_, _>>()?,
        hound::SampleFormat::Int => {
            let scale = 1.0 / (1u64 << (spec.bits_per_sample - 1)) as f32;
            r.samples::<i32>().map(|s| s.map(|v| v as f32 * scale)).collect::<std::result::Result<_, _>>()?
        }
    };
    Ok((spec.sample_rate, spec.channels as usize, data))
}

fn write_wav(path: &Path, fs: u32, channels: usize, data: &[f32]) -> Result<()> {
    if let Some(dir) = path.parent() {
        if !dir.as_os_str().is_empty() {
            std::fs::create_dir_all(dir)?;
        }
    }
    let spec = hound::WavSpec { channels: channels as u16, sample_rate: fs, bits_per_sample: 32, sample_format: hound::SampleFormat::Float };
    let mut w = hound::WavWriter::create(path, spec)?;
    for v in data {
        w.write_sample(*v)?;
    }
    w.finalize()?;
    Ok(())
}

fn render(args: &mut Args) -> Result<()> {
    let input = PathBuf::from(args.positional("input wav")?);
    let output = PathBuf::from(args.positional("output wav")?);
    let profile = profile_from(args)?;
    args.finish()?;
    let (fs, ch, data) = read_wav(&input)?;
    if ch > 8 {
        bail!("{ch} channels: at most 8 supported");
    }
    let (mut ctl, mut rt) = cosmos_engine::EngineController::create(fs as f32, 128, profile);
    ctl.wait_ready();
    if let Some(e) = &ctl.last_error {
        bail!("filter build failed: {e}");
    }
    let lat = rt.latency();
    let frames = data.len() / ch;
    let mut padded = data;
    padded.resize((frames + lat) * ch, 0.0);
    let mut out = vec![0.0f32; (frames + lat) * 2];
    let block = 512;
    for (i, o) in padded.chunks(block * ch).zip(out.chunks_mut(block * 2)) {
        rt.process_interleaved(i, ch, o, 2);
    }
    ctl.poll();
    write_wav(&output, fs, 2, &out[lat * 2..])?;
    let layout = InputLayout::Auto.map(ch).iter().map(|s| s.short()).collect::<Vec<_>>().join(" ");
    println!("rendered {frames} frames @ {fs} Hz, {ch} ch ({layout}) → {} (latency {lat} frames compensated)", output.display());
    Ok(())
}

fn testsignals(args: &mut Args) -> Result<()> {
    use cosmos_eval::render::pan_ring;
    use cosmos_eval::signals::*;
    let dir = PathBuf::from(args.positional("output directory")?);
    args.finish()?;
    let fs = 48_000u32;
    let f = fs as f32;
    let speaker_az = cosmos_engine::spatial::SpatialParams::default().speaker_az;
    let interleave = |p: &[Vec<f32>; 8]| -> Vec<f32> {
        let n = p[0].len();
        let mut v = vec![0.0; n * 8];
        for i in 0..n {
            for c in 0..8 {
                v[i * 8 + c] = p[c][i];
            }
        }
        v
    };
    // 1. channel walk: 0.5 s pink burst on each channel in turn (identifies routing problems)
    let seg = (0.75 * f) as usize;
    let mut walk: [Vec<f32>; 8] = std::array::from_fn(|_| vec![0.0; seg * 8]);
    for c in 0..8 {
        let mut b = pink((0.5 * f) as usize, c as u64);
        set_rms_db(&mut b, -24.0);
        walk[c][c * seg..c * seg + b.len()].copy_from_slice(&b);
    }
    write_wav(&dir.join("channel_walk_7.1.wav"), fs, 8, &interleave(&walk))?;
    // 2. rotation: noise bursts circling the listener (10° steps, clockwise from front)
    let mut rot: [Vec<f32>; 8] = Default::default();
    for (k, az) in (0..36).map(|k| (k, k as f32 * 10.0)) {
        let mut b = noise_burst(f, 200.0, 1000 + k);
        b.extend(std::iter::repeat_n(0.0, (0.1 * f) as usize));
        let p = pan_ring(&b, az, &speaker_az);
        for c in 0..8 {
            rot[c].extend_from_slice(&p[c]);
        }
    }
    write_wav(&dir.join("rotation_10deg_7.1.wav"), fs, 8, &interleave(&rot))?;
    // 3. footstep masking scene (footsteps behind-left)
    let (m, fsteps, _) = cosmos_eval::scenario::footstep_scene(-140.0, -30.0, &speaker_az);
    let mix: [Vec<f32>; 8] = std::array::from_fn(|c| m[c].iter().zip(&fsteps[c]).map(|(a, b)| a + b).collect());
    write_wav(&dir.join("footsteps_rear_left_scene_7.1.wav"), fs, 8, &interleave(&mix))?;
    // 4. sweep on FL (frequency response checks)
    let sw = log_sweep(f, 5.0);
    let mut s8: [Vec<f32>; 8] = std::array::from_fn(|_| vec![0.0; sw.len()]);
    s8[0] = sw;
    write_wav(&dir.join("sweep_FL_7.1.wav"), fs, 8, &interleave(&s8))?;
    println!("wrote test signals to {} (8 ch, order FL FR FC LFE BL BR SL SR, 48 kHz float)", dir.display());
    Ok(())
}

fn eval(args: &mut Args) -> Result<()> {
    let out = PathBuf::from(args.opt("--out")?.unwrap_or_else(|| "docs/results/EVALUATION_RESULTS.md".into()));
    let quick = args.flag("--quick");
    args.finish()?;
    let mut opt = cosmos_eval::report::Options::default();
    if quick {
        opt.step_deg = 30.0;
        opt.bench_seconds = 2.0;
        opt.footsteps = vec![(-140.0, -32.0)];
        opt.ablation = false;
    }
    let t0 = std::time::Instant::now();
    let md = cosmos_eval::report::run(&opt, |s| eprintln!("[{:6.1}s] {s}", t0.elapsed().as_secs_f32()));
    if let Some(d) = out.parent() {
        std::fs::create_dir_all(d)?;
    }
    std::fs::write(&out, &md)?;
    println!("{md}");
    eprintln!("report written to {}", out.display());
    Ok(())
}

fn bench(args: &mut Args) -> Result<()> {
    let profile = profile_from(args)?;
    let block: usize = args.opt("--block")?.map(|s| s.parse()).transpose()?.unwrap_or(128);
    let rate: f32 = args.opt("--rate")?.map(|s| s.parse()).transpose()?.unwrap_or(48_000.0);
    let secs: f32 = args.opt("--seconds")?.map(|s| s.parse()).transpose()?.unwrap_or(10.0);
    args.finish()?;
    let b = cosmos_eval::bench::bench(&profile, rate, block, secs);
    println!(
        "{}: {} Hz, host block {}: average load {:.2}% of one core, worst callback {:.1}% of its deadline, engine latency {:.2} ms",
        profile.name,
        rate,
        block,
        b.realtime_load * 100.0,
        b.worst_callback_load * 100.0,
        b.latency_ms
    );
    Ok(())
}

fn export_hesuvi(args: &mut Args) -> Result<()> {
    let out = PathBuf::from(args.positional("output wav")?);
    let profile = profile_from(args)?;
    let rate: f64 = args.opt("--rate")?.map(|s| s.parse()).transpose()?.unwrap_or(48_000.0);
    args.finish()?;
    let irs = cosmos_engine::control::build_irs(&profile.spatial, rate, &cosmos_engine::control::new_cache()).map_err(anyhow::Error::msg)?;
    // HeSuVi 14-channel order (speaker → ear):
    // FL→L FL→R SL→L SL→R BL→L BL→R FC→L FR→R FR→L SR→R SR→L BR→R BR→L FC→R
    const FL: usize = 0;
    const FR: usize = 1;
    const FC: usize = 2;
    const BL: usize = 4;
    const BR: usize = 5;
    const SL: usize = 6;
    const SR: usize = 7;
    let order = [(FL, 0), (FL, 1), (SL, 0), (SL, 1), (BL, 0), (BL, 1), (FC, 0), (FR, 1), (FR, 0), (SR, 1), (SR, 0), (BR, 1), (BR, 0), (FC, 1)];
    let n = irs.len;
    let mut data = vec![0.0f32; n * 14];
    for i in 0..n {
        for (c, &(s, e)) in order.iter().enumerate() {
            data[i * 14 + c] = irs.ir[s][e][i];
        }
    }
    write_wav(&out, rate as u32, 14, &data)?;
    println!("wrote {} ({} taps @ {} Hz, 14 ch HeSuVi order) — {}", out.display(), n, rate, irs.description);
    println!("note: Cosmos applies bass management, footstep processing and EQ outside the HRIRs; an HRIR export carries only the spatial part.");
    Ok(())
}

fn export_profile(args: &mut Args) -> Result<()> {
    let out = PathBuf::from(args.positional("output json")?);
    let profile = profile_from(args)?;
    args.finish()?;
    profile.save(&out)?;
    println!("wrote {}", out.display());
    Ok(())
}

fn run(args: &mut Args) -> Result<()> {
    use cosmos_audio::{Pipeline, PipelineConfig, Source};
    let src = args.opt("--source")?.context("--source capture:<id> | loopback:<id> required (see `devices`)")?;
    let output = args.opt("--output")?.context("--output <device id> required (see `devices`)")?;
    let rate: u32 = args.opt("--rate")?.map(|s| s.parse()).transpose()?.unwrap_or(48_000);
    let buffer: Option<u32> = args.opt("--buffer")?.map(|s| s.parse()).transpose()?;
    let profile = profile_from(args)?;
    args.finish()?;
    let source = if let Some(id) = src.strip_prefix("capture:") {
        Source::Capture(id.into())
    } else if let Some(id) = src.strip_prefix("loopback:") {
        Source::Loopback(id.into())
    } else {
        bail!("--source must start with capture: or loopback:");
    };
    let cfg = PipelineConfig { source, output, sample_rate: rate, buffer_frames: buffer, ..Default::default() };
    let mut p = Pipeline::start(&cfg, profile)?;
    println!("running: {} ch in → {} ch out @ {} Hz, latency ≈ {:.1} ms. Press Enter to stop.", p.input_channels, p.output_channels, p.sample_rate, p.latency_ms);
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut s = String::new();
        let _ = std::io::stdin().read_line(&mut s);
        let _ = tx.send(());
    });
    loop {
        if rx.recv_timeout(std::time::Duration::from_millis(500)).is_ok() {
            break;
        }
        p.controller.poll();
        if p.status.error.load(std::sync::atomic::Ordering::Relaxed) {
            bail!("stream error: {}", p.status.message.lock().unwrap());
        }
        let t = &p.controller.telemetry;
        eprint!(
            "\rCPU {:5.1}% (peak {:5.1}%)  out {:6.1}/{:6.1} dBFS  limiter {:4.1} dB  xruns {}/{}   ",
            t.cpu_load.load() * 100.0,
            t.cpu_load_peak.load() * 100.0,
            t.out_peak_db[0].load(),
            t.out_peak_db[1].load(),
            t.limiter_gr_db.load(),
            t.underruns.load(std::sync::atomic::Ordering::Relaxed),
            t.overruns.load(std::sync::atomic::Ordering::Relaxed)
        );
    }
    eprintln!();
    Ok(())
}
