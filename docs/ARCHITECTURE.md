# Architecture

Cosmos is a Rust workspace. Each module is a separate crate and can be tested on its own;
only `cosmos-audio` and `cosmos-app` touch the operating system.

```
crates/
  cosmos-dsp      DSP primitives: biquads, LR4 crossovers, envelopes, dynamics, noise floor,
                  limiter, transient shaper, ducker, multiband, PEQ, STFT ambience suppression
  cosmos-spatial  SOFA loading (pure Rust, hdf5-reader), HRIR preparation, partitioned
                  convolution, 7.1 → binaural renderer
  cosmos-gaming   Gaming Enhancement: presets → ambience suppression + multiband processing
  cosmos-engine   real-time processor (EngineRt) + non-real-time controller, profiles, telemetry
  cosmos-audio    Device Manager (enumeration, capability report), capture→render pipeline,
                  drift compensation, one-shot player (cpal → WASAPI on Windows)
  cosmos-eval     test signals, localisation model, scenarios, benchmark, report
  cosmos-cli      command-line tools (probe, render, eval, bench, export, headless run)
  cosmos-app      egui desktop application (the UI module)
```

The six modules named in the development guide map onto these crates:

| Guide module | Crate(s) |
|---|---|
| Audio Engine | `cosmos-engine` (`EngineRt`, `EngineController`) |
| DSP Engine | `cosmos-dsp` |
| Spatial Engine | `cosmos-spatial` |
| Gaming Enhancement | `cosmos-gaming` |
| Device Manager | `cosmos-audio::devices`, `cosmos-audio::pipeline` |
| UI | `cosmos-app` (GUI), `cosmos-cli` |

## Windows signal path

```
Game ──7.1──► virtual cable render endpoint (e.g. VB-CABLE set to 7.1, 48 kHz)
                     │ (Windows mixes all apps into it)
                     ▼
            cable capture endpoint ──WASAPI shared capture──► cosmos input callback
                                                                    │ rtrb SPSC FIFO
                                                                    ▼
            headset render endpoint ◄──WASAPI shared render── cosmos output callback
            (RedGear / C-Media USB, 2 ch)                         drift compensation
                                                                   EngineRt::process
```

Why this route and not an APO or a kernel driver (details in RESEARCH.md §2):

* A user-mode APO cannot change the channel count the endpoint advertises. The headset's
  endpoint only accepts the formats its driver exposes, and an APO DLL must be registered
  against the driver's INF. Doing that for the legacy CMUAC driver would mean modifying the
  original installation, which the project rules forbid.
* A virtual audio driver needs kernel-mode signing. Existing signed virtual cables already
  solve this, so Cosmos does not ship a driver.
* WASAPI loopback of the headset itself is also supported (`Source::Loopback`), but then
  the game only renders the channel count the headset endpoint accepts.

Every callback runs in the audio threads cpal creates (WASAPI event-driven, MMCSS
"Pro Audio" on Windows).

## Real-time / control split

```
             ┌──────────────── control thread (GUI / CLI) ────────────────┐
             │ EngineController                                             │
             │   apply(profile) ──► Command::Profile(Box<Profile>) ──┐       │
             │   worker thread builds HRIR FilterSet ──► Command::Filters │  │
             │   poll(): drops Garbage returned by the audio thread       │  │
             └────────────────────────────────────────────────────────────┘  │
                         rtrb SPSC (wait-free)  ▲                 │          │
                                                │ Garbage          ▼          │
             ┌──────────────── audio thread ───────────────────────────────┐
             │ EngineRt::process_interleaved                                 │
             │   handle_commands (swap boxes; old ones go back as Garbage)   │
             │   layout map → GamingProcessor → BinauralRenderer → PEQ →      │
             │   master → Limiter → interleave                                │
             │   telemetry (atomics)                                          │
             └──────────────────────────────────────────────────────────────┘
```

Rules enforced by this design:

* The audio thread never allocates, frees, locks, does file I/O or plans an FFT. Profiles
  and filter sets arrive as `Box`es through a wait-free queue. Displaced boxes go back
  through a second queue and are freed on the control thread. If that queue is ever full,
  the box is leaked rather than freed on the audio thread.
* Parameter changes that only need coefficients (EQ, dynamics, gains) are applied at once
  and without allocation. Changes that need new HRIRs (HRTF set, speaker positions, width,
  cue enhancement, room, IR length) are built on a worker thread. They are then swapped in
  with a one-block crossfade in the frequency-domain delay line, so there is no click.
* `EngineRt::latency()` is constant for the lifetime of an engine (the STFT stage runs even
  in bypass), so toggling presets or bypass never shifts timing.

## Processing chain (per block, `rt.rs`)

1. **Layout map** — the interleaved input of N channels goes into canonical 7.1 order
   (FL FR FC LFE BL BR SL SR) according to `InputLayout` (Auto chooses from N). Stereo is
   either virtualised on FL/FR or passed through.
2. **Gaming** (`cosmos-gaming`, before binaural, per channel):
   1. STFT ambience suppression (DSP_MATHEMATICS §13).
   2. Three-band LR4 split at 220 Hz / 2.2 kHz.
   3. Low band: downward compression plus ducking keyed by the linked low-band level.
   4. Mid and high bands: noise-floor-gated upward compression, downward compression and
      transient emphasis.
   5. Gains are linked across channels (λ = 0.8), so panning is preserved.
3. **Binaural renderer** (`cosmos-spatial`). Bass management sends everything below the
   crossover, plus LFE, to both ears without an HRTF. Each speaker is convolved with its
   prepared HRIR pair (uniform partitioned overlap-save), and the ears are summed in the
   frequency domain.
4. **Parametric EQ** on the binaural output (taste or headphone correction).
5. **Master gain → look-ahead limiter** (ceiling −1 dBFS by default).

## HRIR preparation (worker thread, `hrir_prep.rs`)

SOFA → per-measurement log-magnitude and ITD analysis (cached per HRTF choice) → for each
virtual speaker:

1. K = 3 nearest-neighbour interpolation.
2. Diffuse-field equalisation.
3. Spectral-cue enhancement α.
4. Cepstral minimum phase.
5. Fractional ITD scaled by width.
6. Early reflections from a shoebox image source.
7. Normalisation.
8. Resampling to the device rate.

Details: DSP_MATHEMATICS §11.

## Presets

All numbers come from `Profile::preset` (`crates/cosmos-engine/src/profile.rs`) and
`GamingParams::derived` / `derived_ambience` (`crates/cosmos-gaming/src/lib.rs`).

| Setting | Competitive FPS | Natural Gaming | Cinematic | Custom (start) |
|---|---|---|---|---|
| Footstep clarity macro | 1.0 | 0.5 | 0.0 | 0.6 |
| Loud-event control macro | 1.0 | 0.4 | 0.15 | 0.6 |
| → ambience suppression depth | 6 dB | 3 dB | off | 3.6 dB |
| → mid / high max upward lift | 6 / 9 dB | 3 / 4.5 dB | off | 3.6 / 5.4 dB |
| → low-band compression ratio | 3:1 | 1.8:1 | 1.3:1 | 2.2:1 |
| → explosion duck depth | 6 dB | 2.4 dB | 0.9 dB | 3.6 dB |
| Front/back cue enhancement α | 1.4 | 1.2 | 1.0 | 1.0 |
| Spatial width (ITD scale) | 1.1 | 1.0 | 1.0 | 1.0 |
| Room reflections | 0.12 | 0.22 | 0.45 | 0.25 |
| Virtual speaker distance | 1.2 m | 1.5 m | 2.5 m | 1.5 m |
| LFE level | 0 dB | 0 dB | +3 dB | 0 dB |
| EQ | 80 Hz low shelf −3 dB | flat | flat | flat |
| Channel link | 0.8 | 0.8 | 0.8 | 0.8 |
| Channel depth weights | FL FR 1, FC 0.6, LFE 0, surrounds 1 | same | same | same |

Choosing a preset in the GUI keeps the HRTF choice, speaker layout, input layout and output
settings, and replaces everything else.

## Persistence

* `%APPDATA%\CosmosAudio\settings.json`: device selection, sample rate, buffers.
* `%APPDATA%\CosmosAudio\current_profile.json`: auto-saved, debounced 1.5 s.
* `%APPDATA%\CosmosAudio\profiles\*.json`: named profiles.
* `%APPDATA%\CosmosAudio\testlab\*.csv`: listening-test results.

All writes go to a temp file and are then renamed, so a crash cannot leave a half-written
profile. On Linux/macOS the base directory is `$XDG_CONFIG_HOME/cosmos` or `~/.config/cosmos`.

## Legacy software

The RedGear package (C-Media CMUAC driver, Xear APOs, FaceLift UI) is analysed in
HARDWARE_ANALYSIS.md. Cosmos does not load, patch, replace or depend on any of it. It works
with the headset through the standard Windows endpoint, whether the legacy driver or the
in-box Microsoft USB Audio driver is installed.
