# DSP Mathematics

Every algorithm in the engine, with its equations, parameters and the source file that
implements it. Sample rate `fs`, block size `B`. dB ↔ linear: `g = 10^(dB/20)`.

---

## 1. Biquad filters (`crates/cosmos-dsp/src/biquad.rs`)

Coefficients from R. Bristow-Johnson, *Audio EQ Cookbook*. With
`A = 10^(G/40)`, `ω0 = 2π f0/fs`, `α = sin ω0 / (2Q)`:

| Type | b0 | b1 | b2 | a0 | a1 | a2 |
|---|---|---|---|---|---|---|
| Peak | 1+αA | −2cosω0 | 1−αA | 1+α/A | −2cosω0 | 1−α/A |
| Low shelf | A[(A+1)−(A−1)cosω0+2√Aα] | 2A[(A−1)−(A+1)cosω0] | A[(A+1)−(A−1)cosω0−2√Aα] | (A+1)+(A−1)cosω0+2√Aα | −2[(A−1)+(A+1)cosω0] | (A+1)+(A−1)cosω0−2√Aα |
| High shelf | A[(A+1)+(A−1)cosω0+2√Aα] | −2A[(A−1)+(A+1)cosω0] | A[(A+1)+(A−1)cosω0−2√Aα] | (A+1)−(A−1)cosω0+2√Aα | 2[(A−1)−(A+1)cosω0] | (A+1)−(A−1)cosω0−2√Aα |
| Low-pass | (1−cosω0)/2 | 1−cosω0 | (1−cosω0)/2 | 1+α | −2cosω0 | 1−α |
| High-pass | (1+cosω0)/2 | −(1+cosω0) | (1+cosω0)/2 | 1+α | −2cosω0 | 1−α |
| All-pass | 1−α | −2cosω0 | 1+α | 1+α | −2cosω0 | 1−α |

All normalised by `a0`. Shelves use the shelf-slope form with `Q` (0.707 = Butterworth-like).

**Structure:** Transposed Direct Form II in `f64` state:
```
y  = b0·x + z1
z1 = b1·x − a1·y + z2
z2 = b2·x − a2·y
```
TDF-II has the lowest round-off noise of the 2nd-order direct forms with floating point and
tolerates per-block coefficient changes without large transients. Stability: poles inside the
unit circle for all `0 < f0 < fs/2`, `Q > 0` (guaranteed by the cookbook designs); the code
clamps `f0 ∈ [10 Hz, 0.45·fs]`, `Q ∈ [0.1, 18]`, `G ∈ [−24, +18] dB`.

Magnitude response for the EQ graph: `H(e^{jω}) = (b0 + b1 z⁻¹ + b2 z⁻²)/(1 + a1 z⁻¹ + a2 z⁻²)`
evaluated at `z = e^{jω}`; a cascade multiplies responses (adds dB).

## 2. Linkwitz–Riley crossovers (`crossover.rs`)

LR4 = two cascaded 2nd-order Butterworth sections (`Q = 1/√2`) at the same `fc`.
`LP4 + HP4` is an all-pass with flat magnitude. Three bands with crossovers `f1 < f2`:

```
low  = AP2(LP4_f1(x))          AP2 = 2nd-order all-pass at f2 (Q = 1/√2) … phase-matches
mid  = LP4_f2(HP4_f1(x))
high = HP4_f2(HP4_f1(x))
low + mid + high = AP_f1(x)·AP_f2(x)      (flat magnitude, identical phase on every channel)
```
Identical phase on every channel ⇒ inter-channel timing cues are preserved.

## 3. Envelope followers (`envelope.rs`)

One-pole smoothing with separate attack/release:
`c = exp(−1/(τ·fs))`, `e[n] = c·e[n−1] + (1−c)·x[n]` with `c = c_att` if `x>e` else `c_rel`.
Detector input is `|x|` (peak) or `x²` (RMS, square root taken after smoothing). Levels are
converted to dBFS: `L = 20·log10(max(e, 1e−9))`.

## 4. Gain computers (`dynamics.rs`)

Soft-knee static curves (Giannoulis, Massberg & Reiss, *JAES* 2012), threshold `T`, ratio
`R`, knee `W` (dB):

**Downward compressor**
```
         L                               2(L−T) < −W
Lout =   L + (1/R − 1)(L − T + W/2)²/(2W) 2|L−T| ≤ W
         T + (L − T)/R                    2(L−T) > W
gain_dB = Lout − L
```
**Limiter** = compressor with `R → ∞`, plus look-ahead (§6).

**Downward expander / gate** (below `T`): `gain_dB = (R−1)(L−T)` for `L<T` (with knee),
clamped to `range_dB` (≤ 0).

**Upward compressor** (raises quiet material, core of "quiet-cue" enhancement):
```
gain_dB = min(G_max, (T_u − L)(1 − 1/R_u))   for L < T_u, else 0
```
**Noise-floor gate for the upward compressor:** with noise-floor estimate `N` (§5) and
margin `M` (dB): `w = clamp((L − (N + M))/6 dB, 0, 1)`; `gain_dB ← w·gain_dB`.
So content less than `M` dB above the floor (hiss, room tone) is not raised.

Gain smoothing: the dB gain is smoothed with attack (gain falling) / release (gain rising)
one-poles before conversion to linear, preventing zipper noise and pumping.

**Linking** (preserves panning). For channels `k` with individual gains `g_k` (dB) and a
group gain `g_link = min_k g_k` for reductions or computed from the max level across
channels:
`g_k' = λ·g_link + (1−λ)·g_k`, `λ ∈ [0,1]` (`link`). `λ = 1` is fully linked: identical gain
on all channels ⇒ inter-channel level differences (and hence pairwise amplitude panning
between virtual speakers) are exactly preserved. Default `λ = 0.75` in Competitive mode
(maximum inter-channel level-difference distortion bounded by `(1−λ)·|g_i − g_j|`).

## 5. Noise-floor estimation (`noise_floor.rs`)

Minimum statistics (after Martin 2001, simplified): the floor is the minimum of the smoothed
level `L[n]` (dB) over a sliding window `T_w` (2 s), tracked as the minimum of `S = 8`
sub-window minima so it costs O(1) per sample and needs no allocation:
```
cur_min ← min(cur_min, L)            (levels below −100 dBFS = digital silence are ignored)
every T_w/S samples: push cur_min into ring of S, reset cur_min
N = min(ring ∪ {cur_min})
```
The floor falls immediately and rises at the latest one window after the bed gets louder.
(An earlier "slow rise" tracker failed the hiss test: after digital silence it sat at −120 dB
for ~15 s and the upward compressor lifted steady hiss by 9.6 dB. The window design fixes this
and the regression test `noise_floor_not_amplified` guards it.)

## 6. Look-ahead limiter (`limiter.rs`)

Required gain per sample `g_req[n] = min(1, T/|x[n]|)` (max over channels — linked).
Look-ahead `D` samples (1.5 ms). Gain = sliding minimum over the next `D` samples (monotonic
deque on a fixed ring buffer, O(1) amortised, no allocation), then smoothed with a release
one-pole and an attack one-pole whose time constant is `D/5` so the gain reaches the target
before the delayed peak arrives. Output `y[n] = x[n−D]·g[n]`, followed by a safety clamp to
`±T`. Latency `D` samples.

## 7. Transient emphasis (`transient.rs`)

Dual-envelope difference (as in SPL Transient Designer–style shapers):
fast follower `E_f` (τ_att 0.5 ms, τ_rel 15 ms), slow follower `E_s` (τ_att 15 ms, τ_rel 150 ms),
in dB: `Δ = L_f − L_s ≥ 0` during an onset. `gain_dB = clamp(k·Δ, −G_max, G_max)` where
`k = attack amount` (positive sharpens, negative softens). Sustain is untouched. Applied per
band and per channel; for a source panned between two channels the same onset occurs in both
channels so both get comparable gains.

## 8. Sidechain ducking / masking reduction (`ducker.rs`, `cosmos-gaming`)

Upward spread of masking: a loud low-frequency masker raises the masked threshold of
higher frequencies (Zwicker). Masking reduction: key `K` = linked level of the LOW band
(< f1) across all channels. When `K > T_d`: `gain_low_dB = −min(D_max,(K − T_d)(1 − 1/R_d))`
applied to the LOW band only (mid/high untouched). Generic ducker: same equation with an
arbitrary key signal.

## 9. Parametric EQ (`peq.rs`)

Cascade of `N ≥ 10` biquads (§1), each enabled/disabled independently, plus pre-gain.
Automatic pre-gain suggestion = `−max_f(|H(f)| dB)` over a 1/24-octave grid to avoid clipping.

## 10. FFT convolution (`crates/cosmos-spatial/src/convolver.rs`)

Binaural rendering is
```
L[n] = Σ_c (x_c * h_{c,L})[n],   R[n] = Σ_c (x_c * h_{c,R})[n]
```
**Uniform partitioned overlap-save (UPOLS)** with partition length `B`, FFT size `2B`
(real FFT, `B+1` bins). IR of length `N` is split into `P = ⌈N/B⌉` partitions `h_p`;
`H_p = FFT_{2B}([h_p, 0_B])`. For each input channel a frequency-domain delay line (FDL) of
the last `P` input spectra `X_{c,i}` (FFT of the last `2B` samples) is kept:
```
Y_ear = Σ_c Σ_{p=0}^{P−1} X_{c, i−p} · H_{c,ear,p}           (complex MAC per bin)
y_ear = last B samples of IFFT_{2B}(Y_ear)
```
Cost per block: `C` forward FFTs, 2 inverse FFTs, `2·C·P·(B+1)` complex MACs. Summation of
the ears happens in the frequency domain, so the number of inverse FFTs is 2 regardless of `C`.
Latency: `B` samples (block accumulation), no extra delay from the algorithm itself.

Filter swaps (new HRTF/settings) crossfade linearly over one block between the outputs
computed with the old and new spectra — both use the same FDL, so the switch is click-free.

## 11. HRIR preparation (`crates/cosmos-spatial/src/hrir_prep.rs`)

Run once on a worker thread, never in the audio callback.

1. **Selection / interpolation.** Speaker direction `(az, el)` → unit vector `u`. The K = 3
   nearest measurements by great-circle angle `θ_k`; weights `w_k ∝ 1/(θ_k + ε)`
   (exact match ⇒ that measurement). Interpolation is done on **log-magnitude** and on
   **delays** separately (Steam Audio / OpenAL approach), never on raw HRIRs, which would comb-filter.
2. **ITD extraction.** Each ear IR is low-passed (≤ 1.5 kHz); the interaural cross-correlation
   lag maximum, refined with parabolic interpolation, gives `ITD` (sub-sample). Onset of the
   earlier ear: first sample above −20 dB of its peak.
3. **Diffuse-field equalisation (DFE).**
   `P_DF(f) = Σ_m w_m (|H_{m,L}(f)|² + |H_{m,R}(f)|²) / (2 Σ w_m)`, `w_m = cos(el_m)`
   (area weight for an az/el grid). Smoothed to 1/3 octave, its dB range is limited
   to `[max − 20 dB, max]` before inversion (as in OpenAL makemhr) so deep notches are not
   boosted. `H_eq = H / √P_DF`.
4. **Spectral-cue contrast enhancement** (Brungart & Romigh 2009). Lateral angle
   `ψ = asin(u_y)` (interaural axis). Cone mean
   `M(f) = mean_{m: |ψ_m − ψ| < 6°} 20log10|H_eq,m(f)|` (per ear).
   `E(f) = M(f) + α(f)·(20log10|H_eq(f)| − M(f))`, `α(f) = 1 + (α−1)·s(f)` where `s` rises
   smoothly from 0 at 1 kHz to 1 at 3 kHz. Below 1 kHz (ITD region) the response is unchanged;
   the cone mean keeps the ILD, only the direction-specific (front/back/elevation) spectral
   detail is scaled by `α` (default 1.0 = off, 1.4 = "enhanced", max 2.0).
5. **Minimum-phase reconstruction** via the real cepstrum (FFT size 4096):
   `c = IFFT(ln|H|)`; fold `ĉ[0]=c[0], ĉ[n]=2c[n] (0<n<N/2), ĉ[N/2]=c[N/2], else 0`;
   `H_min = exp(FFT(ĉ))`.
6. **Re-insert ITD** with spatial-width scaling: `ITD' = s_w · ITD` (`s_w ∈ [0.8, 1.3]`),
   delays `d_near = d0`, `d_far = d0 + |ITD'|`; fractional delays applied as linear phase
   `e^{−jωd}` on the min-phase spectrum. Truncate to `N_ir` taps with a 32-sample half-Hann
   fade-out.
7. **Distance / room (optional BRIR).** Shoebox room `W×D×H` centred on the listener;
   first-order image sources for each virtual speaker at distance `r`: 6 reflections with
   delay `Δt = (|s_img| − r)/c`, amplitude `ρ·r/|s_img|`, wall reflectance `ρ = √(1−a)`,
   and a 1st-order low-pass for absorption; each reflection is rendered with the HRIR of its
   own arrival direction and summed into the speaker's IR (`room_amount` scales them).
   Direct path is normalised to 0 dB so "distance" changes direct-to-reflected ratio, not loudness.
8. **Bass management.** All channels are split with LR4 at `f_bm` (default 100 Hz).
   The low parts (and LFE at `g_LFE`, default −3 dB after its own 120 Hz LP) are summed and
   sent equally to both ears; HRIRs process only the high parts. (MIT-KEMAR data is unreliable
   below ~150 Hz anyway because of the measurement loudspeaker.)
9. **Loudness normalisation.** All speaker IR pairs are scaled by one common factor so that
   the front-centre pair has unit energy summed over both ears ⇒ relative levels between
   directions (part of the ILD/direction cue) are preserved.

## 12. Localisation model used for evaluation (`crates/cosmos-eval`)

Template matching against the reference HRTF set (Baumgartner et al. 2014-inspired but
simplified, *not* a validated perceptual model):

* Features of a binaural signal: broadband ITD (IACC lag, < 1.5 kHz), ILD in 1/3-octave bands
  200 Hz–16 kHz, and monaural **positive spectral gradient** profile 4–16 kHz of each ear.
* Distance to each template direction: `D = w_itd·|ΔITD|/100 µs + w_ild·rms(ΔILD) +
  w_sg·rms(ΔSG)`; predicted direction = argmin.
* Reported metrics: absolute azimuth error, front/back confusion rate (prediction in the
  wrong hemisphere relative to the interaural axis), lateral error.
* Because the "listener" templates are an HRTF set, a renderer using the *same* set is a
  matched-listener upper bound. To approximate a different listener, templates are also
  built from a spectrally perturbed copy (random ±3 dB 1/6-octave deviations above 4 kHz).

## 13. STFT ambience (stationary-component) suppression (`stationary.rs`)

Why it exists: every gain stage in §4–8 applies *one* gain to a whole band of a channel.
When a footstep and steady background (rain, wind, engine, crowd) share a band at the same
instant, such a gain moves both together, and the footstep-to-background ratio inside the band
does not change. The evaluation confirmed this: the multiband stage improved loudness range
but not the simultaneous in-band ratio. Changing that ratio needs a method that can tell the
two apart within a band, and the usable difference is **stationarity**.

* STFT: N = 256, hop H = 64 (75 % overlap), √Hann analysis and synthesis windows. Σ w² = 2 at
  this overlap, so the synthesis scale is 1/(2N) with the unnormalised inverse FFT. At unity
  gain the stage is an exact delay of N = 256 samples (5.3 ms at 48 kHz), which is verified
  by a test.
* Per channel c and bin k: `P = |X|²`, fast average P_f (τ = 4 ms) and slow average P_s
  (τ = 40 ms), both one-pole at the frame rate f_s/H.
* Floor by minimum statistics (Martin 2001, simplified). F is the minimum of P_s over a
  1.5 s window, kept as 6 sub-window minima. The floor falls at once and rises after at most
  one window. It is clamped to ≥ 10⁻⁸, about −100 dBFS bin power, so digital silence cannot
  pull it to zero (the same failure mode found and fixed in §5).
* The decision uses a 3-bin average, which lowers the variance:
  `γ = P̄_f / (B·F̄)`. B = 2 (3 dB) is the measured ratio of mean power to minimum-statistics
  floor for stationary noise, calibrated in a test so that noise sits at γ ≈ 1.
* Gain is a Wiener law on the a-priori SNR `ξ = s·max(γ−1, 0)`, with s set by the
  sensitivity: `G = max(ξ/(1+ξ), 10^(−D/20))`, where D is the depth (Competitive 6 dB,
  Natural 3 dB). An earlier linear dB ramp between SNR thresholds attenuated moderate-SNR
  footstep bins by several dB. The Wiener law keeps them within ≈ 0.2 dB (test:
  `attenuates_stationary_keeps_onsets`, which gives −5.8 dB on a steady bed and −0.2 dB on a
  +15 dB burst).
* Smoothing: G opens instantly and closes with a 90 ms release, which suppresses "musical
  noise" and keeps step tails. The depth itself is smoothed with τ = 50 ms, so enabling and
  disabling is click-free.
* Gains are real, non-negative and ≤ 1, applied identically to both components of the
  complex bin. Phase, and therefore ITD and onset timing, is untouched. Per-channel depth
  uses the gaming channel weights (LFE = 0).
* Range: 300 Hz–14 kHz. Below that the low-band ducker is responsible.
* Limitation, measured: at very low footstep SNR (step energy about 10 dB under the
  ambience in its window) part of the step is attenuated together with the background. The
  net in-band gain there is +1.4 dB at 6 dB depth, compared with +4 dB at moderate SNR.
  Spectral subtraction cannot separate what is below the floor.

The stage always runs, even in bypass (at depth 0 it is a pure delay). This keeps the engine
latency constant, so toggling presets never causes a time jump.
