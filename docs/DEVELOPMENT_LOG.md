# Development log

A phase-by-phase record of what was built, what was measured, and what went wrong and was
fixed. Mistakes are kept here on purpose, because several of them changed the design.

## Phase 1 — legacy analysis and research

* The archive was extracted into an isolated directory. Nothing was executed and no driver
  was installed. Findings are in HARDWARE_ANALYSIS.md, with confirmed / assumed / to-test
  markers.
* The INF at first looked garbled because the converter treated it as UTF-16. It is plain
  ASCII.
* **Result:** generic C-Media UAC driver (CMUAC.sys) + Xear APOs (CMEffectAPO.dll) +
  FaceLift UI. The 7.1 is virtual (APO). The exact PID is unknown and must be read on the
  device.
* Reference repositories were inspected for algorithms and licences (RESEARCH.md §7).
  * ArtTuneDB: GPL-3 code and CC BY-NC-SA data, so ideas only.
  * Steam Audio: Apache-2.0, ideas only.
  * OpenAL Soft: LGPL, ideas only.
  * footstep-sound-enhancer: no licence, and technically a band-pass filter with a ×2
    tanh boost, so rejected.
  * libmysofa: BSD-3, vendored.
* The SOFA file from a candidate HRTF source turned out to be a Python pickle. It was
  **not loaded** (code-execution risk). MIT KEMAR in SOFA format, from libmysofa's test
  data, is used instead.

## Phase 3 — DSP crate

* RBJ biquads (TDF-II, f64 state), LR4 crossovers, envelopes, gain computers, noise floor,
  limiter, transient shaper, ducker, multiband, PEQ.
* Fixed: a borrow error in the crossover (nested `tick` calls).
* Fixed: the three-band flatness test failed at 8 kHz (−0.64 dB). Cause: a sampled-peak
  artefact. The test now uses an RMS ratio.
* Fixed: the limiter delay was one sample too long (ring length look-ahead + 1).

## Phase 4 — spatial engine

* libmysofa compiled from vendored C via `cc`. Fixes:
  * `M_PI` was undefined under C99, so the build uses `gnu99` + `_USE_MATH_DEFINES`;
  * missing zlib symbols, so `use libz_sys as _` forces the link.
* HRIR preparation: interpolation, diffuse-field EQ, spectral-cue enhancement, minimum
  phase, ITD re-insertion, early reflections, normalisation, resampling.
  * Fixed: resampled IRs lost gain, so they are now multiplied by fs_in/fs_out.
* Uniform partitioned convolution is verified against direct convolution and for odd host
  block sizes. The filter swap is crossfaded and verified click-free.

## Phase 5 — gaming enhancement and engine

* Presets map to multiband settings through two macros (footstep clarity, loud-event
  control).
* **Bug found by the gaming test:** hiss was lifted by 9.6 dB. Cause: the noise-floor
  tracker started at −120 dB and rose slowly, and digital silence pulled it back down. It
  was rewritten as windowed minimum statistics that ignore < −100 dB, and a recovery test
  was added.
* Engine: rtrb command and garbage queues, atomics telemetry. Fixed: the binaural output gain
  was also applied in bypass, which broke the bypass = downmix test.

## Phase 2/7 — audio I/O

* cpal 0.18 (WASAPI): device enumeration, capability report, capture/loopback → render
  pipeline.
* Drift compensation: the first PI design limit-cycled. It was redesigned in continuous time
  (τ = 2 s, critically damped, smoothed fill) and tested with bursty 480/256-frame timing
  for 120 s.

## Phase 8 (part 1) — objective evaluation

* Built a template-matching localisation model. Self-test on raw KEMAR: 0.0° error.
* Footstep scenario with phase-inversion separation.
* **Finding 1:** the first run showed *no* improvement in in-band footstep-to-masker ratio
  from the multiband stage. This is expected physics: a band gain moves the step and the
  simultaneous background together. The multiband stage helps loudness range (footstep vs
  the whole mix, +8.5 dB) but not simultaneous masking.
* **Decision:** add an STFT stationary-component suppressor (previously planned as
  "analysis only"). RESEARCH.md §9 was updated.
* **Finding 2:** the first version attenuated the footsteps themselves by several dB.
  Causes:
  * a cold-start floor (the same bug class as the noise floor), fixed with minimum
    statistics;
  * a linear dB gain ramp that punished moderate-SNR bins, replaced by a bounded Wiener
    law.

  After the fix: a steady bed loses 5.8 dB, a +15 dB burst loses 0.2 dB.
* Also found: the first test of the STFT stage reported only −2.4 dB on the bed. This was a
  test error, not a DSP error: 43 % of the white noise was outside the processed band.
* **Ablation** (rear-left steps at −32 dBFS):
  * transient emphasis gives the largest in-band gain;
  * ambience suppression gives +1.4 dB on its own at that (very low) SNR and up to +4 dB at
    moderate SNR;
  * upward compression slightly lowers the in-window ratio but provides the loudness-range
    benefit.
* Stage latency is now constant (9.5 ms engine) because the STFT runs even in bypass.

## Phase 6 — GUI

* eframe/egui 0.38 (new `App::ui` API, `Panel::top`), egui_plot 0.39.
* Tabs:
  * Dashboard: routing, presets, meters.
  * Spatial: draggable speaker ring, HRTF/SOFA, cue sliders.
  * Gaming Mode: presets, macros, channel depth, advanced per-band settings.
  * Equalizer: interactive response graph with draggable bands, table, presets, auto
    preamp.
  * Advanced: engine settings, DSP stage toggles, profiles, import/export, HeSuVi export,
    device capabilities.
  * Test Lab: blind loudness-matched localisation test with CSV export.
* Settings and the current profile are saved atomically and debounced.

## Phase 9 — packaging

* `scripts/build-windows.sh`: MinGW cross-build plus a portable zip.
* `installer/cosmos.iss` (Inno Setup 6):
  * per-user install by default;
  * no drivers;
  * backs up `%APPDATA%\CosmosAudio` on install and uninstall;
  * asks before deleting settings.
* The cross-build succeeded:
  * `cosmos.exe` is 27 MB and `cosmos-cli.exe` is 7.8 MB (release, x86_64-pc-windows-gnu);
  * the portable zip is 13 MB;
  * both executables import only Windows system DLLs (no MinGW runtime DLLs to ship).
* Not yet verified:
  * the Windows binaries have not been run, because neither Windows nor Wine is available
    in the build container;
  * the Inno Setup compiler is not available here either, so the installer script must be
    compiled on Windows.
* The GUI was verified on Linux under Xvfb: all six tabs render without errors.

## Virtual device and reinstall kit

* A test-signed SysVAD-based driver was planned, then dropped before any driver code was
  written: the user plays Valorant, Warzone and GTA V Online, whose anti-cheat systems
  (Vanguard, Ricochet, BattlEye) require Secure Boot and/or refuse Test Mode, and test
  signing cannot be enabled while Secure Boot is on. Paid signing is not wanted. Chosen
  instead: VB-Audio Virtual Cable (free, publisher-signed). Rationale in VIRTUAL_DEVICE.md.
* `cosmos-audio::routing`: automatic choice of cable side (8-ch recording, else loopback of
  an 8-ch playback endpoint) and headset; devices re-attached by name when ids change.
* GUI: cable status line, Auto-detect button, backup/restore of settings and profiles.
* CLI: `check-setup` (exit codes for scripts), `backup`, `restore`.
* `scripts/make-kit.ps1` and `scripts/kit/setup-after-reinstall.{ps1,cmd}`: SHA-256 check of
  kit files, Authenticode check of the VB-CABLE installer, no security-setting changes,
  no automatic restart.
* Bug found and fixed: the installer backed up `%APPDATA%\Cosmos`, but the app stores its
  settings in `%APPDATA%\CosmosAudio`. ARCHITECTURE.md had the same wrong path.
* Installer: `PrivilegesRequiredOverridesAllowed=commandline dialog` so that the script can
  force a per-user install with `/CURRENTUSER`.
* Verified here: 59 tests pass; both PowerShell scripts parse (PowerShell 7 on Linux); the
  checksum logic accepts good files and rejects a modified one; backup → restore round trip
  through the CLI. Not verified: running the scripts on Windows.

## Phase — all Rust (2026-12-16)

* libmysofa (vendored C) and `libz-sys` replaced by a pure-Rust SOFA loader on
  `hdf5-reader` (`default-features = false`; deflate through `miniz_oxide`). Removed:
  `crates/cosmos-spatial/build.rs`, the C shim, `third_party/libmysofa`, the `cc` build
  dependency. `HrirDataset`'s API is unchanged; `SofaError::Open` now carries a message.
* Same checks as before: `Conventions = SOFA`, `SimpleFreeFieldHRIR`, Data.IR M×2×N,
  sampling rate 8–384 kHz, Data.Delay applied; cartesian SourcePosition → spherical
  exactly like `mysofa_c2s`.
* Verified: the loaded dataset (sample rate, positions, every IR sample) is byte-identical
  to the libmysofa loader on the embedded KEMAR file and on four SOFA files from
  sofacoustics.org (MIT KEMAR large pinna, CIPIC subject 003, ARI NH2, ClubFritz1:
  2016 directions × 1024 taps). 60 tests pass.
* No C compiler is needed any more. `.cargo/config.toml` sets
  `-C link-self-contained=yes` so windows-gnu builds link with the linker and import libs
  that ship with Rust, even if another MinGW is on PATH (WinLibs GCC 16 fails to link from
  a path with a space). Minimum Rust raised to 1.85 (`hdf5-reader`).

## Known open items

* Run the reinstall kit on a real Windows install (fresh VM is enough).

* Run on the real headset: `cosmos-cli devices`, the channel walk, and the frequency sweep.
* Blind listening tests with several players (Test Lab).
* Measure the legacy Xear output in an isolated Windows VM (TESTING.md).
* CPU: compute multiband gains at control rate instead of per sample (about 8 % → about
  2 % expected).
* Object-based input (Windows Sonic for Headphones / ISpatialAudioClient). This would remove
  the 7.1 phantom-panning limit measured at 115°.

## Phase — Windows 11 UI, always-on, icon, notification noise, footsteps (2026-12-16)

- **UI**: Fluent-style dark UI (Segoe UI Variable, Segoe Fluent Icons, Windows accent colour),
  Home page in the style of Logi Options+; the app pins egui's dark theme for both theme slots
  (light app mode had leaked egui's light defaults into some pages).
- **Always on**: starts with Windows in the tray (`--background`, HKCU Run), turns spatial
  sound on by itself and retries every 5 s, closes to the tray, single instance. Settings
  migration fixed: a missing `settings_version` now reads as 0, so old files are upgraded.
- **Windows volume**: loopback capture is pre-volume, so Cosmos applies the CABLE Input
  endpoint's volume/mute itself (`winvol.rs`, ramped `external_gain_db`).
- **Icon**: the cat logo is embedded (build.rs → windres) as resources 1 (on) and 2 (off,
  grey, tray); a whisker-free cut is used at 16–24 px.
- **Notification noise**: loopback delivers no data while nothing plays, and the output
  callback skipped the engine while waiting, so the next sound began with the stale end of
  the previous one (peak 0.84 in `pipeline::tests::no_burst_of_old_audio_…`). The engine now
  runs on silence until its state has settled (then rests), resyncs the drift compensator
  on restart, and only gaps while the source still delivers count as dropouts.
- **Footsteps** (from a listener's test-lab run: responses pulled ~21° towards the sides,
  4/12 front/back confusions with either system; and `examples/tune_fps.rs`):
  Competitive FPS width 1.1 → 1.0 (model lateral error 7.1° → 4.6°, bias +5.4° → +2.9°);
  firmer loud-event handling (mid/high 3:1 at −22/−22 dB, low duck 10 dB) raises footsteps
  1.6 dB relative to the whole mix with no localisation cost (`examples/tune_dyn.rs`).
  Dynamics cannot separate footsteps from a simultaneous explosion in the same band (loud-
  window FMR moved only ≈0.2 dB). Phantom directions between the front and side virtual
  speakers still collapse towards ±90° (model: −60° → −90°).

## Phase — Footstep detection with spatial preservation (2026-12-16)

- Assessment first (`docs/FOOTSTEPS.md` §1–§7): the chain had no footstep detection, and its
  per-channel ambience gains, 0.8 dynamics link and per-channel transient shaping changed the
  game's channel balance (measured afterwards: up to 2.25 dB on the step's channels).
- New `cosmos-dsp::footstep`: per-channel 5-band analysis, SuperFlux onset detection with
  per-channel robust adaptive thresholds, plausibility rules, a 4-track gait tracker
  (interval, direction, spectral signature, clutter) and confidence-scaled enhancement with
  one gain on all channels carrying the step. Runs inside the existing STFT: no added latency.
- Ambience gain linked as the per-bin maximum over channels; default `link` 1.0 (settings v6
  migrates saved profiles once; Custom advanced settings are left alone).
- Labelled benchmark (`cosmos-eval::footbench`, example `footstep_bench`): 14 scenes, 405 steps.
  Shipped defaults: P 0.99, R 0.70, F1 0.82, 0.7 FP/min in footstep scenes, decision latency
  9.7 ms; FMR +3.5 to +11.5 dB with the step's channel balance within 0.2 dB in dry scenes.
  Weak spots: music (R 0.26), heavy rain (R 0), first steps of a walker.
- GUI: Gaming → Footstep detection, Detection sensitivity, live confidence and count.
- Tests: 68 pass (new: detection regression, panning integrity, linked click-to-bed test).
