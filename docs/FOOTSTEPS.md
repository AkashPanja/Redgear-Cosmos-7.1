# Footstep detection and enhancement — assessment, research and design

Status: §1–§7 were written **before** implementation (2026-12-16) and are kept as written;
§8 lists what changed during implementation and why, §9 the measured results.

## 1. Current architecture (as found)

| Aspect | Finding |
|---|---|
| Capture | Games output discrete **7.1 PCM** to the VB-CABLE render endpoint ("CABLE Input", 8 ch). Cosmos reads it with **WASAPI loopback** (`cosmos-audio/pipeline.rs`, cpal). |
| Format | 48 kHz, **f32**, 8 channels, canonical order FL FR FC LFE BL BR SL SR. Shared-mode device buffers (≈10 ms). |
| Transport | Lock-free SPSC FIFO (rtrb) → output callback with drift compensation (PI controller, cubic interpolation). FIFO target 10 ms. |
| Engine order | `cosmos-engine/rt.rs`: **gaming stage (8 ch, before HRTF)** → binaural renderer (8 virtual speakers, partitioned HRIR convolution, block 128) → EQ → limiter → headset (stereo). |
| Gaming stage | `cosmos-gaming`: (1) `StationarySuppressor` (STFT N=256, hop 64, sqrt-Hann WOLA, 5.3 ms latency) attenuates stationary bins; (2) 3-band `Multiband` (220 Hz / 2.2 kHz split): downward + upward compression, transient shaper per band, low-band ducker. |
| Latency | FIFO 10 ms + STFT 5.3 ms + HRIR block 2.7 ms + device buffers. |
| Spatial | Direction is carried by the **inter-channel level ratios** of the 7.1 mix (the game pans each source to speakers); the renderer turns each channel into a virtual speaker with KEMAR (or a user SOFA) HRIRs, ITD scale ("width") and spectral front/back cue enhancement. |
| Footstep logic today | None that *identifies* footsteps. "Footstep clarity" = ambience suppression depth + upward compression + transient emphasis, all level/onset-driven, applied to every sound. |

## 2. Weaknesses responsible for poor footstep handling

1. **No detection.** Every transient (gunshot, reload, music drum, door) gets the same lift as a
   footstep; footsteps get no more help than any other sound. There is no notion of confidence.
2. **Spatial cues are modified.** The 7.1 channel ratios *are* the direction. Today:
   - the STFT ambience gain is computed **per channel** (each channel has its own floor), so a
     bin's gain differs between channels → the panned position of that bin moves;
   - dynamics are linked only 80 % (`link: 0.8`) and **transient shaping is per channel**;
   - per-channel "depth" weights (FC 0.6) process neighbouring channels differently, which
     shifts phantom images between FC and FL/FR.
   This contradicts the requirement to preserve spatial information.
3. **Broadband, level-driven gains.** Upward compression lifts *everything* quiet, including
   the background between steps (pumping, noise lift), and cannot separate a footstep from a
   simultaneous explosion in the same band (measured earlier: loud-window footstep-to-masker
   ratio moved only ≈0.2 dB across all dynamics settings, `examples/tune_dyn.rs`).
4. **No temporal model.** Footsteps are rhythmic, directionally consistent and spectrally
   similar from step to step; nothing uses that.
5. **No ground-truth evaluation.** Existing evaluation measures masking ratios and localisation,
   not detection precision/recall.

What works and is kept: the WOLA STFT framework (perfect reconstruction, fixed latency), the
floor tracker, the limiter, the renderer, the drift-compensated transport.

## 3. Research findings (techniques evaluated)

**Transient/onset features.** Short-time RMS alone triggers on any loud event and misses
footsteps under steady noise. *Spectral flux* (positive change of log band energy) is the
standard onset-detection function (Bello et al. 2005; Dixon 2006) and is robust to stationary
background because the background cancels in the difference. *Adaptive thresholds* (running
median/mean + k·deviation of the detection function) beat fixed thresholds when the mix level
changes. Zero-crossing rate is a cheap proxy for spectral centroid; with an STFT already
available, the centroid of the onset *rise* is the more direct feature, so ZCR is not used.
Peak picking with a minimum inter-onset interval (≈60 ms) prevents double triggers.

**Band analysis.** Footsteps = heel/toe *impact* (low/low-mid, 60–500 Hz, ~40 ms decay) +
*scuff/contact* (broadband noise, typically 1.5–6 kHz, 20–60 ms) + surface-specific
resonance (wood, metal) or granular texture (gravel, snow). The bands 40–150, 150–500,
500–1500, 1500–4000, 4000–8000 Hz are used as analysis bands. With N=256 at 48 kHz the STFT
resolution is 187.5 Hz, too coarse for 40–150 Hz, so the two lowest bands are measured with
time-domain band-pass filters; the upper three from the STFT. Gunshots: very fast, very loud,
energy in *all* bands with a long tail. Explosions: dominated by < 300 Hz, long. Music drums:
kick = low band only; hi-hat = 4–8 kHz only; snare = broadband but periodic on a musical
grid and spectrally invariant.

**Temporal recognition.** Gait cadence is ≈1.5–2.2 steps/s walking and ≈2.5–3.5 steps/s
running (inter-step intervals ≈0.28–0.7 s); consecutive steps of one walker are similar in
spectrum and — in a 7.1 game mix — in **channel distribution** (the walker's direction
changes slowly). A small tracker (a few concurrent tracks, interval estimate, direction and
spectral signature, confidence that grows with matched steps and decays when steps stop) is
the standard sound-event-tracking approach and costs microseconds per onset.

**Spatial analysis.** ITD/ILD/HRTF cues are created *later*, by the renderer, from the channel
ratios. The right way to preserve them is therefore to apply **one real gain per
time-frequency bin to all channels** (fully linked): inter-channel ratios — and so panning,
phase and timing — are then exactly unchanged. No stereo widening, no re-panning, no
per-channel timing change. (Re-estimating phantom directions between speakers would change
positions on purpose; that is out of scope here and noted in §7.)

**Enhancement.** Confidence-scaled *soft spectral masking*: boost only bins whose current
energy is dominated by the new event (current power ≫ tracked background), smoothly in time
(fast attack, ~80 ms release), bounded (+6 dB default), optional mild dip of
non-event bins while a confident footstep plays (improves footstep-to-masker ratio without
raising the mix level), followed by the existing peak limiter. Low confidence ⇒ gain → 0 dB.

**Machine learning (Phase 3).**
- *Data*: ESC-50 is CC BY-NC (non-commercial only) and has 40 clips per class; FSD50K is
  CC-BY/CC0 per clip with a "Walk, footsteps" class but weak (clip-level) labels; the AxonLab
  footsteps set I could not verify the licence or contents of offline, so I make no claim about it.
- *Models*: a small CNN/CRNN on 64-band log-mel features is cheap in CPU terms (estimate: a
  few MFLOP per inference at 10–20 inferences/s — an estimate, not measured), but needs a
  ≥250–1000 ms context window, so it **cannot decide at the onset** without adding that much
  latency. Its natural role is a *track-level* prior (is this track footsteps?), not gating
  individual onsets.
- *Decision*: DSP baseline now (causal, explainable, measurable, no licence risk, zero extra
  latency). ML is an optional later stage feeding track confidence; the interface below
  (`track confidence`) is where it would plug in.

## 4. Proposed algorithm

Per STFT hop (64 samples, 1.33 ms), on the **linked** (channel-summed) power spectrum:

1. **FrequencyBandAnalyzer** — five band energies (two from time-domain band-pass envelopes,
   three from the STFT), each with a background tracker (slow rise ~1.5 s, fast fall).
2. **TransientDetector** — per-band flux `F_b = max(0, L_b(t) − L_b(t−4 hops))` in dB; onset
   function `ODF = Σ w_b F_b`; adaptive threshold `μ + k·σ` of ODF (exponential, ~0.5 s) with a
   minimum absolute rise; peak picking with a 60 ms refractory period.
3. **FootstepCandidateDetector** — at each onset, a feature vector: band rises, rise above
   background, onset level, high/low balance, broadbandness, and the 8-channel **direction
   vector** of the rise. Rules give a plausibility score in 0…1 (impact + contact energy
   present; not overwhelmingly loud; not low-band-only (kick/explosion); not high-band-only
   (hi-hat/click)). Then, over the next ≤120 ms, the **decay** is checked (footsteps decay
   ≥10 dB within ~150 ms); events that do not decay lose confidence and are not used to
   extend tracks.
4. **TemporalFootstepClassifier** — up to 4 tracks. An onset joins a track when direction
   cosine ≥ 0.9, spectral similarity ≥ 0.8 and the interval since the track's last step is
   0.2–1.2 s and consistent with its interval estimate. Confidence rises with each matched
   step (walking/running recognised from the interval), decays after the expected next step
   fails to arrive. Isolated plausible impacts are capped at 0.45 confidence. Output: event
   confidence available **at the onset frame** (track prior × instantaneous evidence), so
   enhancement needs no look-ahead.
5. **AdaptiveEnhancementProcessor** — per-bin linked gain
   `G[k] = 1 + (G_max − 1) · c · m[k]` (500 Hz–8 kHz, smooth edges), with soft mask
   `m[k] = clamp((P[k]/B[k] − 1)/(R − 1), 0, 1)` and optional dip of non-event bins.
   Attack 1 hop, release ~80 ms.
6. **SpatialAudioPreserver** — not a processor but an invariant: the same `G[k]` multiplies
   every channel's spectrum in the existing WOLA frame. Verified by a test that measures
   inter-channel level ratios before/after.
7. **Output** — existing renderer, EQ and limiter.

## 5. Processing architecture

- New module `cosmos-dsp/src/footstep.rs` (analysis, detector, classifier, mask) — no FFT of
  its own; consumes the linked power spectrum and a time-domain low-band feed.
- `StationarySuppressor::frame` is restructured into: FFT all channels → update floors →
  *footstep analysis on the linked spectrum* → per-channel gain = ambience gain × **linked**
  footstep gain → IFFT. Same STFT, **no added latency**.
- Ambience suppression gets a `link` option (gain from the channel-summed spectrum) so it can
  also preserve panning.
- Parameters (`FootstepParams`): enabled, sensitivity, strength (max boost), masker dip,
  release, band weights — serialisable, updated through the existing allocation-free
  `set_params` path (the engine receives parameter changes as commands, no locks).
- Bypass: strength 0 / disabled → unity gain (the STFT keeps running so latency is constant).

## 6. Expected trade-offs

- Detection is causal: the first steps of a new walker get only "plausible impact"
  confidence (mild boost); from the 2nd–3rd matched step the boost is full. Accepting a
  short look-ahead would improve first-step decisions but costs latency — not done.
- Rule-based scoring is tuned on synthetic scenes; real game audio will need tuning
  (sensitivity control exposed). Over-tuning to the synthetic set is a real risk; §8 reports
  metrics per scene so failure modes stay visible.
- Linked gains preserve direction exactly but cannot boost a footstep in one channel while a
  masker sits in another channel at the same frequency (both get the same gain).
- CPU: one extra pass over 129 bins per hop plus small bookkeeping — expected ≪ the HRIR
  convolution; measured in §8.

## 7. Out of scope / not claimed

- No re-panning or "reconstructed" 3D positions: directions are exactly what the game panned.
- Phantom sources between virtual speakers collapsing towards ±90° (seen in listening tests)
  is a renderer question, separate from footstep detection.

## 8. As built (changes from the design above, each driven by a measurement)

| Design (§4) | As built | Why (benchmark finding) |
|---|---|---|
| Analysis on the channel-summed spectrum | Band levels, flux and thresholds **per channel**; the onset is the channel with the largest margin over its own threshold | A quiet step in one channel under a loud bed in another was invisible in the sum |
| Flux vs. the level 4 hops ago | **SuperFlux** reference: max of the levels 4–8 hops ago (Böck & Widmer 2013); low bands smoothed over 6 ms | 64-sample band powers of noise wobble ±5 dB, which produced 10–13 dB of "flux" from rain/wind alone |
| Threshold mean + k·σ | Per channel, statistics rise 4× slower than they fall | Raindrop clicks inflated the threshold |
| Direction from energy above the floor | Direction from the onset frame's **energy jumps > 4 dB in the ≥ 500 Hz bands** | Music-bed wobble and noisy low bands made every onset look like it came from the music's speakers |
| "Broadband" gunshot rule | Removed; gunfire is rejected by the level rule | It also rejected every step on a silent channel (no background) |
| — | Track **clutter**: other onsets from a track's direction between its steps lower its confidence | Music backbeats (snare every 1 s, kick/hats between) formed fake "walkers" |
| Gait interval 0.2–1.2 s | 0.22–0.85 s for a new track, ≤ 2.2 intervals once known; refractory 100 ms | Gravel steps double-triggered; snare at 1.0 s matched |
| One gain on all channels | One gain on **all channels carrying the step** (every channel within 30 dB of its strongest + that channel's two ring neighbours); a small equal dip on the others; membership ramps over ~5 ms | A gain on *all* channels also raises maskers from other directions: a quiet rhythmic burst behind the listener under a loud front bed rose only +0.75 dB vs the bed; with step-channel gains +3.6 dB, panning ratio unchanged (6.02 → 6.02 dB) |
| Ambience gain per channel (existing) | Per channel, then **linked as the per-bin maximum** over channels | Per-channel gains shifted step panning by up to 2.2 dB; a sum-based linked gain pushed a quiet rear cue down 5 dB under a front bed |
| Dynamics link 0.8 (existing) | Default **1.0** (compression and transient shaping linked), migrated once in saved profiles (settings v6) | See trade-off below |

Parameters (`FootstepParams`, serialised in the profile under `gaming.advanced_footstep`; the
GUI exposes *Footstep detection* on/off, *Detection sensitivity* and — via *Footstep clarity* —
strength):

| Parameter | Default | Meaning |
|---|---|---|
| `sensitivity` | 0.7 | threshold: k = 6 − 3.5 s, minimum flux 16 − 8 s dB |
| `strength_db` | 6 × Footstep clarity | max boost of the step's bins at confidence 1 |
| `dip_db` | 2 × Footstep clarity | dip of other channels / non-step bins while confident |
| `release_ms` | 80 | enhancement release |
| `lo_hz`, `hi_hz` | 400, 9000 | enhanced range (the low thump is not boosted: rumble) |

## 9. Results (measured, `cargo run --release -p cosmos-eval --example footstep_bench`)

Full output: [`footstep_bench_results.md`](footstep_bench_results.md). 14 synthetic 24 s scenes, 7.1
at 48 kHz, 405 labelled steps; a detection counts if decided 0–100 ms after the labelled onset
with confidence ≥ 0.5. Everything is seeded and reproducible. **These are synthetic scenes; no
listening test has been run yet** — real game audio may differ.

### Detection (shipped defaults)

| scene | P | R | F1 | FP/min | latency |
|---|---|---|---|---|---|
| quiet walk | 1.00 | 0.95 | 0.97 | 0 | 10.5 ms |
| 5 surfaces (short 7-step walks) | 1.00 | 0.71 | 0.83 | 0 | 8.7 ms |
| running on gravel | 1.00 | 0.95 | 0.98 | 0 | 12.0 ms |
| under music with drums | 0.83 | 0.26 | 0.40 | 5.0 | 6.8 ms |
| combat (gunfire, explosions) | 1.00 | 0.66 | 0.79 | 0 | 7.5 ms |
| distant (−38 dBFS, low-passed, reverb) | 1.00 | 0.95 | 0.97 | 0 | 11.9 ms |
| reverberant (RT60 1.2 s) | 1.00 | 0.95 | 0.97 | 0 | 7.2 ms |
| overlapping SFX (doors, clicks, brass) | 0.97 | 0.87 | 0.92 | 2.5 | 6.8 ms |
| heavy rain + wind (≈0 dB SNR) | – | 0.00 | 0.00 | 0 | – |
| moderate rain + wind | 1.00 | 0.50 | 0.67 | 0 | 11.8 ms |
| **all footstep scenes** | **0.99** | **0.70** | **0.82** | **0.7** | **9.7 ms** |
| music / combat / rain / SFX without steps | – | – | – | 7.5 / 0 / 0 / 0 | – |

Development history on the same scenes (sensitivity 0.5 unless noted): first version F1 0.67
(10.3 FP/min in footstep scenes); + direction from energy rise, refractory, gait bounds 0.69;
− broadband rule, + clutter 0.74; + direction gating, background warm-up 0.80; sensitivity 0.7
0.83; per-channel thresholds, SuperFlux and robust statistics kept F1 at 0.80–0.82 while
raising moderate-rain recall from 0.0 to 0.50.

Recall ceiling by design: the first one or two steps of a new walker stay below confidence 0.5
(isolated impacts are capped at 0.45 and still get a mild boost). Latency is the time from
onset to the decision; the enhancement starts at the decision, so the first ~7–12 ms of a step
are not boosted (no look-ahead is used).

### Enhancement and spatial integrity (Hagerman separation)

FMR = change in footstep-to-masker ratio inside step windows; ΔILD = mean change of the level
difference between the step's two strongest channels (0 = panning unchanged).

| scene | before: v0.1 FPS chain (link 0.8) FMR / ΔILD | FPS linked, no detection | **FPS + detection (default)** FMR / ΔILD |
|---|---|---|---|
| quiet walk | +5.3 / 0.08 | +3.0 / 0.00 | **+6.6 / 0.00** |
| surfaces | +3.9 / 0.52 | +2.0 / 0.00 | **+4.6 / 0.03** |
| running | +6.1 / 0.38 | +3.5 / 0.00 | **+5.5 / 0.00** |
| music | +11.2 / 2.25 | +8.0 / 0.00 | **+10.9 / 0.21** |
| combat | +8.9 / 1.57 | +8.1 / 0.00 | **+11.5 / 0.10** |
| distant | +3.5 / 2.19 | +1.3 / 0.35 | **+3.5 / 0.66** |
| reverberant | +3.4 / 1.42 | +1.6 / 0.61 | **+5.0 / 1.40** |
| overlapping SFX | +3.2 / 1.61 | +2.5 / 0.01 | **+6.8 / 0.16** |
| heavy rain + wind | −0.2 / 0.40 | −0.7 / 0.02 | −0.7 / 0.02 |

* The new default matches or beats the old chain's footstep-to-masker gain in 6 of 9 scenes while
  the step's channel balance stays within 0.2 dB in dry scenes (old chain: up to 2.25 dB).
* Reverberant/distant ΔILD: the step's *direct* sound is boosted on all of its channels; its
  diffuse reverb tail in far channels is not, which the ±120 ms energy window counts. The
  direct sound decides perceived direction (precedence effect).
* Every detected step had all channels carrying ≥ −20 dB of its direct sound boosted (283/283).
* Detection alone (no FPS chain): +1.5 to +4.0 dB FMR with ΔILD ≤ 0.2 dB (dry/masked scenes).
* Output peaks rise with the boost (e.g. quiet walk −14.1 dBFS vs −19.2 bypass); the engine's
  limiter follows. Combat peaks above 0 dBFS come from the existing chain's make-up gain before
  the limiter (unchanged by this work).

Trade-off kept visible: with *Channel link* lowered to 0.8 (old behaviour) a quiet burst behind
the listener under a loud steady front bed is lifted +8.9 dB vs the bed (+11.3 with detection),
against +3.6 dB fully linked — but sounds whose channels carry different maskers then move by
1.5–3 dB of channel balance. The default follows the requirement to keep the game's positioning.

### CPU (offline, one core, 8 ch × 48 kHz, 480-sample blocks)

Timings vary ±25 % between runs on this machine; ranges over four runs:

| path | ms per second of audio |
|---|---|
| STFT stage, bypass | 4–8 |
| STFT stage + footstep detection | 14–26 (detection ≈ +1–2 % of one core) |
| full FPS chain (default) | 170–221 |
| full FPS chain + detection | 179–236 |

No allocation, locks or I/O in the processing path; parameter changes use the existing
allocation-free `set_params` route. Memory: ≈ 20 KB of detector state (8 channels × filters,
levels, 8-frame history, 4 tracks, 256-event ring).

### ML (Phase 3) — not implemented

Not needed for the measured precision (0.99). Where it would help is recall under music and
heavy noise: a small CRNN on log-mel frames as a *track-level* prior (is this track footsteps?)
fed into the tracker's confidence. Expected cost (estimate, not measured): 1–3 % of a core at
10 inferences/s, +250–500 ms before a new track is confirmed, a training set with clear licences
(FSD50K per-clip CC licences; ESC-50 is non-commercial only). The detector exposes per-onset
features and track confidence where such a model would plug in.

## 10. Limitations and next steps

1. **Synthetic evaluation only.** Next: label onsets in real game captures (Test lab recording)
   and run the same metrics; then a blind A/B listening test in Test lab.
2. **Music**: recall 0.26 and 5–7.5 FP/min from backbeats. Options: beat-grid detection
   (music onsets are exactly periodic), or a learned track prior.
3. **Heavy noise**: steps at ≈0 dB band SNR are not found (nor, probably, heard).
4. **First steps**: confidence needs 2–3 matched steps; a 2–3 ms look-ahead would boost
   the first milliseconds of each step at the cost of latency.
5. **Reverb tails** in far channels are not boosted (see ΔILD above).
