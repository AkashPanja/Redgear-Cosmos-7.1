# Testing

Three layers. Each checks something the other two cannot.

1. **Unit / integration tests** (`cargo test --release --workspace`): mathematical
   correctness and real-time behaviour of every module.
2. **Objective evaluation** (`cosmos-cli eval`): reproducible proxies for localisation and
   footstep audibility. Results are in `docs/results/EVALUATION_RESULTS.md`.
3. **Blind listening tests** (GUI → Test Lab): the only test of what a person actually hears.

No claim in this repository about "better localisation" rests on loudness. Every footstep
metric is either a *ratio* (footstep : masker) or is normalised to the overall mix level.
The listening test plays every stimulus at the same RMS.

## 1. Automated tests (summary)

| Crate | What is verified |
|---|---|
| cosmos-dsp | RBJ designs and stability. LR4 sums flat (RMS ratio). Envelope time constants. Compressor/expander/upward curves incl. soft-knee continuity. Fully linked dynamics keep a 6.02 dB inter-channel ratio. Noise floor recovers after silence. Limiter never exceeds the ceiling and has exact latency. Transient shaper boosts onsets but not sustain (< 1 dB ripple). STFT stage is an exact delayed identity at unity and attenuates a steady bed by 5.8 dB while a +15 dB burst loses ≤ 0.2 dB. |
| cosmos-spatial | KEMAR SOFA loads (pure-Rust reader); cartesian positions convert as libmysofa did. Lateral speakers give ITD 0.5–0.9 ms and correct ILD sign. Width scales ITD by about 1.3. Partitioned convolution equals direct convolution. Odd host block sizes give identical output. Filter swap is click-free. |
| cosmos-gaming | Presets are ordered by strength. Quiet BL/BR clicks are lifted > 2 dB with the 6 dB BL:BR panning kept. Hiss is not amplified (< 1.5 dB). |
| cosmos-engine | Profile JSON round-trip and atomic save/load. Config backup/restore copies settings and profiles, skips broken JSON and unrelated files, and fails on a missing folder. End-to-end interleaved processing: a source on SR is louder in the right ear, and hot filter swap works. Stereo bypass equals the downmix. |
| cosmos-audio | Routing: no cable → none suggested; stereo cable → recording side suggested with a "set 7.1" warning and the cable never chosen as headset; 8-ch recording side preferred, loopback of an 8-ch playback side used when the recording side is stereo; saved devices re-attached by name after ids change, unplugged headset not replaced, direction respected. Drift compensator is transparent at unity ratio (exact 2-frame delay). It tracks a producer clock 0.1 % fast with bursty 480/256-frame timing over 120 s: ratio within 3·10⁻⁴ of 1.001, bounded FIFO fill, no underruns. |
| cosmos-eval | Localisation model self-test: raw KEMAR horizontal-plane HRIRs (new noise token) are classified with 0.0° mean error and no front/back confusions. Pan law is constant-power. |

## 2. Objective evaluation

`cosmos-cli eval` (about 90 s, release build) writes `docs/results/EVALUATION_RESULTS.md`.
`--quick` runs a 30° sweep with one scenario.

### Systems compared

| System | Meaning |
|---|---|
| Stereo downmix | Unprocessed reference: what a stereo headset plays without virtual surround. |
| Plain HRIR | **Proxy for the legacy software.** Diffuse-field-equalised KEMAR, no cue enhancement, no room, no gaming stage. It stands for a conventional virtual-7.1 implementation such as Xear's. It is *not* a measurement of the legacy driver (see below). |
| Cosmos Natural / Competitive | The new presets. |

#### Why the legacy driver is represented by a proxy

The legacy DSP lives in CMEffectAPO.dll, a Windows APO bound to the CMUAC kernel driver. It
cannot run in this Linux build environment. Installing it on a Windows machine is possible
only under the project rule "do not install unknown kernel drivers on the primary Windows
installation", so in a VM or on a spare machine. Its HRTF is proprietary, and its internal
parameters are not recoverable from the files. The procedure to measure the real legacy
output (for whoever can run it in an isolated Windows VM with USB pass-through) is:

1. `cosmos-cli testsignals out/` writes 8-channel test WAVs.
2. Play `rotation_10deg_7.1.wav` through the legacy driver with Xear Surround enabled.
   Record the headset's analog output with a loopback cable or a binaural head, or record
   the APO's output digitally with WASAPI loopback of the headset endpoint.
3. Run the recording through the same localisation model. The cut points are fixed:
   36 × 300 ms.

Until that is done, every statement here compares against the proxy, not against the legacy
software.

### Metrics

* **Localisation sweep.** A noise burst is panned (constant power) around the 7.1 ring
  every 10°, rendered, and classified by the template model (DSP_MATHEMATICS §12). Metrics:
  mean azimuth error, mean lateral error, and front/back confusion rate. Targets within 15°
  of ±90° are excluded from the confusion rate.
  * *Matched listener*: templates from the same KEMAR set the renderer uses. This is an upper
    bound.
  * *Different listener*: templates with random ±3 dB 1/6-octave deviations above 4 kHz.
    This approximates a listener whose ears differ from KEMAR. Robustness to it matters more
    than the matched score.
* **Footstep masking scenario.** A 6 s 7.1 scene with ambience, explosions, gunfire and 13
  synthetic footsteps. Footstep and masker contributions at the ears are separated by phase
  inversion. Metrics:
  * FMR (footstep-to-masker ratio) in 1–6 kHz and broadband, over all windows,
    ambience-only windows and loud-event windows.
  * Footstep level relative to the whole mix.
  * Predicted direction, ITD and ILD of the separated footsteps, to check that direction is
    preserved.
  * Separation residual: the validity of the phase-inversion method for that processor. At
    −10 dB, FMR values carry about ±1 dB uncertainty.
* **Ablation.** Each gaming stage is switched off in turn, to show what it actually
  contributes.
* **CPU.** Average load and the 99.9th-percentile and worst callback time relative to the
  deadline, at host blocks 128 and 480.

### Known limitations of the objective evaluation

* The localisation model is a cue-matching proxy, not a validated perceptual model. It
  rewards spectral contrast (α > 1) in the same way that published experiments do (Brungart
  & Romigh 2009), but it may overestimate the size of the effect.
* The footsteps, ambience and weapons are synthetic. Real games have reverberant, layered
  sound. The scenario tests mechanisms, not any particular game.
* Panning between widely spaced virtual speakers (e.g. 115° between SR at 90° and BR at 140°)
  is pulled towards the speakers by every HRIR system, Cosmos included. This is a limit of
  channel-based 7.1, not of the renderer. Object-based audio (Windows Sonic / Atmos game
  APIs) would be needed to remove it.

## 3. Blind listening test (GUI → Test Lab)

Procedure, recommended for any claim:

1. Use the headset you will play with, at a comfortable level (the test equalises loudness
   automatically, −26 dBFS RMS per stimulus).
2. Choose **Footsteps** (or **Noise burst**), 12–24 trials per system. Optionally include
   plain stereo.
3. Do not use training mode in a measured run. Training mode shows the correct answer and
   teaches the cues, which is useful but biases the result.
4. Repeat on at least two different days and compare the CSVs. With 12 trials per system,
   differences under about 10° mean error or about 15 % confusions are within chance.
5. Report the CSV, the profile JSON and the HRTF used.

The systems are labelled only on the results screen. Stimulus order is shuffled across
systems, and directions are rotated and jittered per run, so neither position nor sequence
gives the answer away.

## 4. Hardware tests (on the real headset)

See HARDWARE_ANALYSIS.md §"Required tests". In short: `cosmos-cli devices` (formats the
endpoint really accepts), `cosmos-cli testsignals` + `channel_walk_7.1.wav` (routing),
and `sweep_FL_7.1.wav` (frequency response with and without Cosmos).
