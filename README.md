# Cosmos 7.1

Open replacement software for C-Media-based 7.1 USB gaming headsets, built for the
**RedGear Cosmo 7.1** after its manufacturer shut down. It renders game 7.1 audio binaurally
for headphones, with processing that makes quiet, sudden sounds (footsteps) easier to hear
and locate without moving them or simply making everything louder.

Written in Rust for Windows 10/11 (WASAPI). The DSP, spatial and evaluation crates also build
and test on Linux and macOS.

> **Status:** working engine, GUI, CLI and evaluation. Tested automatically and with an
> objective model. It has **not yet been tested on the physical headset** or with listeners;
> see [Testing status](#testing-status).

## What it does

```
Game (7.1) → virtual 7.1 cable → Cosmos → your USB headset (stereo)
             ┌─────────────────────────────────────────────────────────┐
             │ ambience suppression → footstep/dynamics processing     │  per channel,
             │ (STFT)                 (3-band, linked, before HRTF)     │  direction kept
             │ → binaural 7.1 (HRTF: KEMAR or your SOFA file)          │
             │ → 10+ band parametric EQ → limiter                      │
             └─────────────────────────────────────────────────────────┘
```

* **Virtual 7.1 / binaural rendering.** Measured HRTFs: built-in MIT KEMAR, or any `.sofa`
  file. The pipeline adds diffuse-field EQ, front/back spectral-cue enhancement, adjustable
  ITD width, short early reflections for externalisation, partitioned FFT convolution and
  bass management.
* **Footstep clarity.** Processing runs on each channel *before* binaural rendering:
  * STFT ambience suppression (steady background down by up to 6 dB, onsets untouched);
  * noise-floor-gated upward compression of quiet mid/high detail;
  * transient emphasis;
  * explosion ducking and compression of loud events.

  Gains are linked across channels, so the game's panning is preserved.
* **Presets:** Competitive FPS, Natural Gaming, Cinematic, and Custom with per-band control.
* **Parametric EQ:** 10 bands by default (up to 16) with peak and low/high shelf filters,
  plus low/high-pass and an interactive graph.
* **Dynamics:** compressor, expander, upward compressor, multiband, sidechain ducking,
  transient shaper and look-ahead limiter. All are adjustable and can be bypassed.
* **Test Lab:** a blind, loudness-matched localisation test that compares your profile with a
  plain-HRIR reference and exports results as CSV.
* **CLI:** `cosmos-cli devices | check-setup | backup | restore | render | testsignals | eval | bench | export-hesuvi | run`.

Cosmos installs **no drivers** and never modifies the RedGear/C-Media driver.

![Spatial Audio tab](docs/images/spatial.png)
![Equalizer tab](docs/images/equalizer.png)

## Measured results (objective model, not listening tests)

From [`docs/results/EVALUATION_RESULTS.md`](docs/results/EVALUATION_RESULTS.md),
regenerated with `cosmos-cli eval`. "Plain HRIR" is a stand-in for a conventional virtual 7.1
such as the legacy Xear processing, which cannot be run here. It is not a measurement of the
legacy driver.

| | Stereo downmix | Plain HRIR | Cosmos Competitive |
|---|---:|---:|---:|
| Mean azimuth error, matched / different listener | 90° / 90° | 15.8° / 25.7° | 6.4° / 6.4° |
| Front/back confusions, matched / different listener | 50% / 50% | 13% / 30% | 0% / 0% |
| Footstep level relative to the whole mix (rear-left, −32 dBFS steps) | −34.0 dB | −33.3 dB | **−24.8 dB** |
| Footstep-to-ambience ratio 1–6 kHz (same scene) | −8.5 dB | −9.6 dB | −7.5 dB |
| Footstep direction after processing (target −140°) | lost (0°) | −140° | −135° |
| CPU, 48 kHz, one core (Linux container) | 2 % | 3 % | 12 % |

The localisation figures come from a template-matching cue model built on the same KEMAR data.
They show that the cues point the right way. They do not show what a given person will hear.
The footstep figures are ratios, so they cannot improve by playing louder.

## Quick start (Windows)

**Download:** grab `Cosmos-7.1-<version>-setup.exe` (or the zip with the illustrated guide) from
the [Releases page](https://github.com/AkashPanja/Redgear-Cosmos-7.1/releases). The full
step-by-step guide with screenshots is [docs/USER_GUIDE.md](docs/USER_GUIDE.md).

1. Install **VB-Audio Virtual Cable** (free, signed by its publisher). No test mode, no
   Secure Boot change; it works with Vanguard, Ricochet and BattlEye.
   In *Sound settings → Playback*, configure *CABLE Input* as **7.1 Surround**, 48 kHz, and
   make it the default output (or select it in the game).
2. Set your headset to 48 kHz as well.
3. Run the installer (Windows SmartScreen: *More info → Run anyway*; it is not code-signed),
   then open **Cosmos 7.1** from Start. It finds the cable and the headset by itself and
   starts with Windows from then on.
4. In games choose speaker / 7.1 output and turn the game's own HRTF off. The Home page shows
   *Game audio: 7.1 surround* when the game really sends 7.1.
5. Choose **Competitive FPS** in Gaming. Use **A/B** to compare, and the **Test lab** to check
   whether it helps *you*.

Added latency is about 30 ms: 9.5 ms engine plus a 20 ms sync cushion plus device buffers. The
cushion grows by itself if the cable delivers audio late (clicks), and shrinks back after a
minute without problems.

**Reinstalling Windows?** Build a *CosmosKit* folder on a USB stick once
(`scripts\make-kit.ps1`); afterwards `setup-after-reinstall.cmd` reinstalls Cosmos and the
cable, restores your profiles and checks the 7.1 setup. See
[VIRTUAL_DEVICE.md](docs/VIRTUAL_DEVICE.md).

## Building

```bash
cargo test --release --workspace         # all unit/integration tests
cargo run --release -p cosmos-app        # GUI
cargo run --release -p cosmos-cli -- eval  # regenerate the evaluation report
scripts/build-windows.sh                 # cross-compile Windows exes + portable zip (MinGW)
iscc installer\cosmos.iss                # Windows installer (Inno Setup 6, on Windows)
```

Linux builds need `libasound2-dev` (ALSA headers) for the audio crate.

## Documentation

| Document | Contents |
|---|---|
| [HARDWARE_ANALYSIS.md](docs/HARDWARE_ANALYSIS.md) | What the legacy archive shows about the headset and driver: confirmed, assumed, to-test |
| [RESEARCH.md](docs/RESEARCH.md) | Windows integration options, reference projects and licences, HRTF and footstep techniques |
| [ARCHITECTURE.md](docs/ARCHITECTURE.md) | Crates, real-time design, signal path, presets |
| [DSP_MATHEMATICS.md](docs/DSP_MATHEMATICS.md) | Every algorithm with equations |
| [VIRTUAL_DEVICE.md](docs/VIRTUAL_DEVICE.md) | Why VB-CABLE instead of an own (test-signed) driver, automatic routing, reinstall kit |
| [TESTING.md](docs/TESTING.md) | Automated tests, objective evaluation, listening-test procedure |
| [DEVELOPMENT_LOG.md](docs/DEVELOPMENT_LOG.md) | Phase-by-phase log, including mistakes found and fixed |

## Testing status

* ✅ 59 automated tests (DSP math, convolution equivalence, click-free swaps, panning
  preservation, drift compensation, model self-test, device routing, backup/restore).
* ✅ Objective evaluation with ablation (see above).
* ⏳ **Not yet done:** running on the RedGear headset itself (`cosmos-cli devices` will show
  what it really supports), blind listening tests with players, and measuring the legacy
  driver's output in an isolated Windows VM (procedure in TESTING.md).

## Licence and credits

Cosmos is dual-licensed MIT OR Apache-2.0. Bundled third-party material:

* **MIT KEMAR HRTF** (Gardner & Martin, MIT Media Lab), see `assets/hrtf/README.md`.

Reference projects were studied for ideas only, with no code copied. Their licences are
reviewed in RESEARCH.md §7. Not affiliated with RedGear, Redwood Interactive or C-Media.
