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

## Known open items

* Run the reinstall kit on a real Windows install (fresh VM is enough).

* Run on the real headset: `cosmos-cli devices`, the channel walk, and the frequency sweep.
* Blind listening tests with several players (Test Lab).
* Measure the legacy Xear output in an isolated Windows VM (TESTING.md).
* CPU: compute multiband gains at control rate instead of per sample (about 8 % → about
  2 % expected).
* Object-based input (Windows Sonic for Headphones / ISpatialAudioClient). This would remove
  the 7.1 phantom-panning limit measured at 115°.
