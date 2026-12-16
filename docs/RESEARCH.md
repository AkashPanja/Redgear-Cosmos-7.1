# Technical Research Report (Phase 1)

Status legend: **[C]** confirmed · **[A]** assumption · **[T]** needs hardware test.
Legacy package details are in [`HARDWARE_ANALYSIS.md`](HARDWARE_ANALYSIS.md).

## 1. Legacy driver architecture (summary)

C-Media generic stack, 2011–2015 vintage [C]: `CMUAC.sys` (UAC1/2 PortCls miniport that can
expose 2/4/6/8-channel render formats) + `CMEffectAPO.dll` (GFX/LFX APOs: Xear Surround
Headphone, Virtual Speaker Shifter, EAX-style reverb, virtual bass, smart volume, 10-band EQ)
+ `FaceLift` UI + `osConfLib.dll` (DeviceIoControl to a private driver interface for hardware
EQ / Xear 7.1 switching). Virtual 7.1 = 8 virtual speakers on an azimuth ring with per-speaker
gain (–13…+4 dB); no elevation, no head-tracking, no gaming dynamics.

The newer manufacturer release is **not available**; nothing in this project is derived from
it. Our target is to equal or exceed it using published spatial-audio techniques.

## 2. Windows audio integration options

| Option | Gives games an 8-ch endpoint? | Latency | Risk / effort | Verdict |
|---|---|---|---|---|
| Keep legacy CMUAC.sys + APO | Yes | low | 2015 kernel driver, unsigned for modern HVCI/Memory-Integrity in many cases [A], closed DSP | Rejected (rule 14, stability) |
| Write our own **APO** (SFX/MFX) on the inbox driver | **No** – APO cannot change the endpoint channel count exposed by `usbaudio.sys`; also requires signed COM DLL in audiodg, strict RT rules, and since Win 11 APOs must be packaged with a driver (Driver Store / ExtensionINF) | lowest | high, needs EV signing | Future option, not v1 |
| **Virtual audio device (8-ch) → our app → headset** via WASAPI | **Yes** | ~10–30 ms total (buffering both sides) | no kernel code of our own; uses an existing signed virtual cable (VB-Audio CABLE, Virtual Audio Cable, or a SysVAD-based device) | **Chosen**; VB-CABLE specifically, see VIRTUAL_DEVICE.md (an own test-signed driver conflicts with Secure Boot and anti-cheat) |
| Windows Sonic / Spatial Audio API (ISpatialAudioClient) | Yes for games that use the spatial API | low | Only Microsoft's/Dolby's/DTS's renderers can be registered as spatial-sound providers (requires partnership) [C, public docs] | Not possible for a third party |
| WASAPI exclusive mode on the headset | n/a (output side only) | lowest output latency | Blocks other apps from using the headset — acceptable because all apps go to the virtual device | Offered as an option |

**Chosen pipeline [C design]:**
`Game → "Cosmos 7.1" virtual device (Windows speaker setup = 7.1) → WASAPI capture
(loopback of the virtual render endpoint, or the cable's capture side) → Cosmos engine →
WASAPI render → USB headset (stereo)`.
This is the same topology used by HeSuVi/ArtTune setups (VB-CABLE + Equalizer APO), but with
our own engine instead of Equalizer APO.

## 3. USB headphone communication

* UAC is class-compliant: Windows' inbox `usbaudio.sys` (UAC1) / `usbaudio2.sys` (UAC2) drive
  it with no vendor driver [C – Windows docs; the INF matches UAC devices].
* Vendor-specific DSP (HW EQ, Xear 71 switch) is reachable only through CMUAC.sys private
  IOCTLs [C]. Re-implementing those as raw USB control transfers would require writing a
  WinUSB/libusb filter on the audio interface, which Windows does not allow while the audio
  class driver owns it; risk of bricking EEPROM settings. **Not implemented** [design decision].
* Volume / mute buttons: standard HID consumer control handled by Windows [A][T]; our app
  follows the endpoint volume, it does not need to read HID.

## 4. Audio channel configuration

WAVEFORMATEXTENSIBLE 7.1 mask `KSAUDIO_SPEAKER_7POINT1_SURROUND` (0x63F) channel order [C]:
`FL, FR, FC, LFE, BL, BR, SL, SR`. The engine uses this order internally. Common game
behaviour [A, widely documented]: games query the endpoint mix format; if it is 8 ch they emit
discrete 7.1 (Unreal, Unity, Wwise, FMOD, Source 2 all support it); if 2 ch they render their
own stereo panning and our engine should **not** pretend to know where sounds came from.

Stereo input handling: we offer (a) pass-through with optional crossfeed, or (b) a passive
matrix upmix — but we document that upmixing cannot recover rear information.

## 5. Processing pipeline (decided)

```
8-ch capture ─► input trim / per-channel gain (legacy –13…+4 dB range)
             ─► Gaming Enhancement (per channel, BEFORE binaural):
                  STFT ambience suppression (stationary bins −≤6 dB, onsets unity)
                  noise-floor-aware upward compression (multiband, linked gains)
                  transient emphasis in "cue" band, LF masking reduction (sidechain duck)
             ─► Spatial: bass-management split (LFE + <~120 Hz bypass HRTF)
                  8 × HRIR pair partitioned convolution → L/R sum
                  optional short early-reflection room (externalisation)
             ─► Parametric EQ (≥10 bands, headphone correction / taste)
             ─► Output dynamics: limiter (true-peak-ish, lookahead) → stereo out
```

Rationale: all level-changing processing on *individual channels* uses **linked** gain
(same gain applied across channels for a given band) so inter-channel level differences — and
therefore the panning that the game encoded — are preserved. Binaural ITD/ILD/spectral cues are
added *after* dynamics so compressors can never flatten them.

## 6. DSP libraries considered (Rust)

| Crate | Use | License | Status | Decision |
|---|---|---|---|---|
| `cpal` | Cross-platform audio I/O (WASAPI backend, loopback via input-on-output-device) | Apache-2.0 | mature, active | **Use** |
| `realfft` / `rustfft` | Real FFT for partitioned convolution & analysis | MIT/Apache-2.0 | mature, SIMD (AVX/SSE/NEON) | **Use** |
| `rubato` | Async/sync resampling | MIT | active | Use only when HRIR rate ≠ device rate (offline, never per-block) |
| `dasp` | sample conversion helpers | MIT/Apache | low activity | Not needed (trivial code written in-house) |
| `nih-plug` | VST3/CLAP plugin framework | ISC (VST3 bindings GPL) | active | Not needed for v1; engine is framework-agnostic so a CLAP plugin can wrap it later |
| `windows` (windows-rs) | Win32/COM: endpoint properties, MMDevice, process priority (MMCSS) | MIT/Apache | Microsoft-maintained | Use for Windows-only extras |
| `egui` / `eframe` | Immediate-mode GUI | MIT/Apache | active | **Use** |
| `serde` + `serde_json` | Profiles / config | MIT/Apache | mature | **Use** |
| `rtrb` | Wait-free SPSC ring buffer between capture and render callbacks | MIT/Apache | mature | **Use** |
| `hound` | WAV read/write for tests/CLI | Apache-2.0 | mature | **Use** |
| `hdf5-reader` | SOFA (AES69) loading: pure-Rust HDF5 reader, no C | MIT/Apache | active | **Use** (replaced vendored libmysofa + `libz-sys`; output byte-identical on 5 SOFA files) |

## 7. Reference repositories — inspection results

| Repo | License (verified in repo) | What it actually contains | Usable for us |
|---|---|---|---|
| **ArtIsWar/ArtTuneDB** | Code: **GPL-3.0**; tune library: **CC BY-NC-SA 4.0** | PowerShell installer that chains VB-CABLE (8/16-ch endpoints) → Voicemeeter → Equalizer APO → HeSuVi HRIR (`EAC_Default.wav`) + JSFX "ATK Spatial Engine" (1,844 lines): 3-band crossover (800 Hz / 3 kHz), FC self-sound suppression, gated adaptive EQ (+3 dB @300 Hz, +6 dB @2.5 kHz with loudness gate −20 dBFS), per-band transient shaping (front vs surround), downward expansion. Credits "Saike's Transience" | **Ideas only** (architecture validation: per-channel processing *before* HRIR, multiband transient shaping, loudness-gated boosts). GPL/NC code & data **not copied** into this permissively licensed project |
| **ValveSoftware/steam-audio** | Apache-2.0 | `core/src/core/hrtf_database.cpp`, `binaural_effect.cpp`, `overlap_save_convolution_effect.cpp`, `sofa_hrtf_map.cpp`: SOFA loading, nearest/bilinear HRTF interpolation in magnitude/phase domain, overlap-save FFT convolution, spatial blend, min-phase option | **Algorithms re-implemented** (overlap-save, magnitude interpolation idea, spatial blend). C++ SDK not linked: large dependency, our 8 fixed directions don't need its runtime |
| **kcat/openal-soft** | LGPL-2.1 (library); BSD-3/Apache parts | `core/hrtf.cpp`: HRIRs stored **minimum-phase + separate integer/fractional delays**, 4-point blending; `utils/makemhr`: **diffuse-field equalisation** (power average over sphere, range-limited inverse); `uhjfilter`, ambisonic decode | **Algorithms re-implemented** (min-phase + ITD split, DFE with limited dynamic range). Not linked (LGPL dynamic-linking obligations, not needed) |
| **moondin/footstep-sound-enhancer** | **No license file** (all rights reserved by default) | Python: 4th-order Butterworth band-pass 200–800 Hz, RMS > threshold ⇒ multiply *whole* stereo buffer by 2 and `tanh` clip | **Rejected.** Algorithm boosts every loud sound in the band (including gunfire), adds clipping distortion, gain-pumps the whole mix, ignores direction. Serves as a "what not to do" baseline |
| **hoene/libmysofa** | BSD-3-Clause | Pure-C HDF5 subset reader for SOFA, checks, k-d tree lookup, interpolation, min-phase, loudness normalisation; ships `MIT_KEMAR_normal_pinna.sofa` | Was used (vendored C); **replaced** by a pure-Rust loader with identical output. Still the source of the bundled KEMAR file |

Also inspected: `videolabs/libspatialaudio` (LGPL, MIT-licensed MIT-KEMAR tables) and the
SADIE subset in `resonance-audio` (Apache-2.0, SH-domain only) — not used.

## 8. HRTF implementation approaches

1. **Direct convolution with measured HRIRs at fixed speaker angles** (HeSuVi-style) —
   simplest, exact for 8 fixed virtual speakers. **Chosen** (+ improvements below).
2. Ambisonic decoding (OpenAL Soft / Resonance) — efficient for many moving sources; adds
   spatial smearing for discrete 7.1 content. Not needed.
3. Parametric/structural models (spherical head + pinna) — good ITD/ILD, weak spectral
   cues. Used only to sanity-check ITD.

Improvements beyond a plain HeSuVi chain (all from published work):

* **Diffuse-field equalisation** with limited range (OpenAL makemhr; Larcher et al. 1998) —
  removes the dummy-head/measurement-loudspeaker coloration that otherwise reads as
  "boxy/muffled", without destroying directional spectral detail.
* **Minimum-phase HRIR + explicit ITD** (Kulkarni et al. 1999: listeners can't distinguish
  min-phase+delay from measured HRIRs) — allows clean ITD scaling (`spatial width`) and
  sub-sample delays.
* **Spectral-cue contrast enhancement** (Brungart & Romigh 2009, "Spectral HRTF enhancement
  improves vertical-polar auditory localization"): `|H_e| = |H_avg|·(|H|/|H_avg|)^α`, α≈1.3–1.6,
  where `H_avg` is the lateral-angle mean. Exaggerates front/back and elevation cues that
  non-individual HRTFs render too weakly → fewer front/back confusions.
* **Bass management**: <120 Hz bypasses HRTF (cues there are pure ITD of < 0.7 ms and
  inaudible as spectral cues) → no comb-filter boom, less CPU in long IRs.
* **Short early reflections** (6 image sources, 20 ms max) rendered through HRIRs: improves
  externalisation (Begault 2001); late reverb deliberately omitted for competitive use.
* **User HRTF choice**: any SOFA file (SimpleFreeFieldHRIR) — personalised or better-matched
  HRTFs give the largest single accuracy gain.

## 9. Footstep / quiet-cue enhancement techniques

Honest constraint: a mixed (even 8-ch) game stream carries **no semantic labels**. Footsteps
share spectrum with gunfire shells, reloads, rain. No filter can isolate "footsteps"; we can
only make *quiet, transient, mid/high-band events* more audible relative to *loud, sustained,
low-band events* while keeping them where they were.

Techniques evaluated:

| Technique | Effect | Use |
|---|---|---|
| Static EQ boost 2–5 kHz | Louder hiss & gunfire too; harsh | Only small, optional |
| Upward compression (noise-floor aware) | Raises quiet content, leaves loud content | **Core** — per band, with noise-floor gate so silence/hiss isn't amplified |
| Downward compression / limiting of loud events | Stops explosions masking | **Core**, linked across channels |
| Transient emphasis (dual-envelope difference, attack-only) | Sharpens onsets (steps, clicks) without raising sustained beds | **Core** in "cue band" 1–6 kHz |
| Sidechain ducking of LF band by LF energy (masking reduction) | Explosion rumble masks 200 Hz–1 kHz content via upward spread of masking; ducking LF during loud LF events reduces it | **Core**, gentle |
| Spectral (STFT) masking reduction | Planned as analysis-only because of latency/artefact concerns. **Revised after measurement:** the evaluation showed that band gains cannot change the footstep-to-background ratio *within* a band at the same instant. A short STFT (N=256, 5.3 ms) with a minimum-statistics floor and a bounded Wiener gain keeps artefacts low (90 ms gain release) | **Core** since the evaluation milestone: `cosmos_dsp::stationary`, DSP_MATHEMATICS §13 |
| Channel-aware weighting | Surrounds (SL/SR/BL/BR) in shooters carry most off-screen cues; centre often carries own-weapon/self sounds (ArtTune "FC self-suppression") | Configurable per-channel enhancement weights |

## 10. Performance & latency

* Block size 128–480 frames at 48 kHz. HRIR length 512 taps (10.7 ms) after DFE/min-phase.
* Uniform partitioned overlap-save convolution, partition = block size B, FFT 2B:
  cost per block ≈ 8 ch × 2 ears × P complex MACs × (B+1) + 8 forward FFTs + 2 inverse FFTs
  (frequency-domain delay line shared per input channel; ears summed in frequency domain).
  For B=256, P=2: ~33k complex MACs + 10 FFTs → well under 1 % of one modern core.
* Engine latency (measured, constant across profiles): STFT stage 256 + renderer block FIFO
  (B = 128) + limiter look-ahead 72 → 456 samples = 9.5 ms at 48 kHz. Add the capture/render
  sync cushion (default 10 ms) and WASAPI buffering (≈ 2 × device period each side).
* Measured CPU (release build, 4-vCPU Linux container, 48 kHz, 8-ch input): plain HRIR ≈ 3 %
  of one core, full Competitive ≈ 12 %. Most of that is the per-sample dB↔linear conversion
  in the multiband stage; computing gains at control rate is a known future optimisation.
  See docs/results/EVALUATION_RESULTS.md §3.
* Real-time rules: no allocation, locks, I/O, or FFT planning inside callbacks; parameters
  arrive through a wait-free queue; HRIR sets are prepared on a worker thread and swapped
  atomically.
