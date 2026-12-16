## Detection (sensitivity 0.7, confidence >= 0.5)

| scene | steps | TP | FP | FN | precision | recall | F1 | FP/min | latency ms | plausible-only recall | step channels all boosted |
|---|---|---|---|---|---|---|---|---|---|---|---|
| walk_quiet | 38 | 36 | 0 | 2 | 1.00 | 0.95 | 0.97 | 0.0 | 10.5 | 1.00 | 36/36 |
| surfaces | 35 | 25 | 0 | 10 | 1.00 | 0.71 | 0.83 | 0.0 | 8.7 | 1.00 | 25/25 |
| running | 66 | 63 | 0 | 3 | 1.00 | 0.95 | 0.98 | 0.0 | 12.0 | 1.00 | 63/63 |
| music | 38 | 10 | 2 | 28 | 0.83 | 0.26 | 0.40 | 5.0 | 6.8 | 0.74 | 10/10 |
| combat | 38 | 25 | 0 | 13 | 1.00 | 0.66 | 0.79 | 0.0 | 7.5 | 0.87 | 25/25 |
| distant | 38 | 36 | 0 | 2 | 1.00 | 0.95 | 0.97 | 0.0 | 11.9 | 1.00 | 36/36 |
| reverberant | 38 | 36 | 0 | 2 | 1.00 | 0.95 | 0.97 | 0.0 | 7.2 | 1.00 | 36/36 |
| overlap_sfx | 38 | 33 | 1 | 5 | 0.97 | 0.87 | 0.92 | 2.5 | 6.8 | 0.92 | 33/33 |
| rain_wind | 38 | 0 | 0 | 38 | 1.00 | 0.00 | 0.00 | 0.0 | 0.0 | 0.00 | – |
| rain_moderate | 38 | 19 | 0 | 19 | 1.00 | 0.50 | 0.67 | 0.0 | 11.8 | 0.79 | 19/19 |
| neg_music | 0 | 0 | 3 | 0 | 0.00 | 1.00 | 0.00 | 7.5 | 0.0 | 1.00 | – |
| neg_combat | 0 | 0 | 0 | 0 | 1.00 | 1.00 | 1.00 | 0.0 | 0.0 | 1.00 | – |
| neg_rain_wind | 0 | 0 | 0 | 0 | 1.00 | 1.00 | 1.00 | 0.0 | 0.0 | 1.00 | – |
| neg_sfx | 0 | 0 | 0 | 0 | 1.00 | 1.00 | 1.00 | 0.0 | 0.0 | 1.00 | – |
| **footstep scenes** | | 283 | 3 | 122 | 0.99 | 0.70 | 0.82 | 0.7 | 9.7 | | 283/283 |
| **negative scenes** | | | 3 | | | | | 1.9 | | | |
| **all** | | 283 | 6 | 122 | 0.98 | 0.70 | 0.82 | 1.1 | | | |

## Enhancement A/B (Hagerman separation; dB)

| scene | system | FMR gain | step level | masker outside steps | ΔILD step | peak dBFS |
|---|---|---|---|---|---|---|
| walk_quiet | Bypass | +0.00 | -0.00 | -0.00 | 0.00 | -19.2 |
| walk_quiet | FootstepOnly | +3.19 | +4.32 | +0.04 | 0.00 | -14.1 |
| walk_quiet | Fps | +3.03 | +4.36 | +1.08 | 0.00 | -13.5 |
| walk_quiet | FpsFootstep | +6.57 | +8.93 | +0.93 | 0.00 | -8.4 |
| walk_quiet | FpsLinkedFootstep | +6.57 | +8.93 | +0.93 | 0.00 | -8.4 |
| surfaces | Bypass | -0.00 | -0.00 | -0.00 | 0.00 | -19.1 |
| surfaces | FootstepOnly | +2.33 | +3.01 | +0.03 | 0.02 | -13.6 |
| surfaces | Fps | +1.98 | +2.95 | +0.62 | 0.00 | -13.6 |
| surfaces | FpsFootstep | +4.55 | +6.33 | +0.57 | 0.03 | -9.2 |
| surfaces | FpsLinkedFootstep | +4.55 | +6.33 | +0.57 | 0.03 | -9.2 |
| running | Bypass | +0.00 | -0.00 | -0.00 | 0.00 | -19.6 |
| running | FootstepOnly | +2.17 | +2.69 | +0.05 | 0.00 | -15.3 |
| running | Fps | +3.46 | +4.91 | +0.96 | 0.00 | -10.8 |
| running | FpsFootstep | +5.50 | +7.74 | +0.97 | 0.00 | -9.0 |
| running | FpsLinkedFootstep | +5.50 | +7.74 | +0.97 | 0.00 | -9.0 |
| music | Bypass | -0.00 | -0.00 | -0.00 | 0.00 | -7.9 |
| music | FootstepOnly | +2.18 | +2.23 | +0.03 | 0.18 | -7.6 |
| music | Fps | +8.00 | +1.56 | -6.13 | 0.00 | -7.7 |
| music | FpsFootstep | +10.91 | +4.81 | -5.91 | 0.21 | -7.0 |
| music | FpsLinkedFootstep | +10.91 | +4.81 | -5.91 | 0.21 | -7.0 |
| combat | Bypass | -0.00 | -0.00 | -0.00 | 0.00 | -2.6 |
| combat | FootstepOnly | +3.25 | +3.47 | +0.31 | 0.09 | -2.1 |
| combat | Fps | +8.11 | +1.39 | -5.56 | 0.00 | 8.1 |
| combat | FpsFootstep | +11.46 | +5.11 | -5.24 | 0.10 | 8.1 |
| combat | FpsLinkedFootstep | +11.46 | +5.11 | -5.24 | 0.10 | 8.1 |
| distant | Bypass | +0.00 | -0.00 | -0.00 | 0.00 | -39.9 |
| distant | FootstepOnly | +1.53 | +1.78 | +0.03 | 0.20 | -39.1 |
| distant | Fps | +1.30 | +2.46 | +1.15 | 0.35 | -31.8 |
| distant | FpsFootstep | +3.48 | +5.20 | +1.17 | 0.66 | -29.7 |
| distant | FpsLinkedFootstep | +3.48 | +5.20 | +1.17 | 0.66 | -29.7 |
| reverberant | Bypass | -0.00 | -0.00 | -0.00 | 0.00 | -19.6 |
| reverberant | FootstepOnly | +3.51 | +4.61 | +0.04 | 0.85 | -13.8 |
| reverberant | Fps | +1.63 | +2.42 | +0.81 | 0.61 | -14.8 |
| reverberant | FpsFootstep | +5.01 | +7.08 | +0.80 | 1.40 | -9.6 |
| reverberant | FpsLinkedFootstep | +5.01 | +7.08 | +0.80 | 1.40 | -9.6 |
| overlap_sfx | Bypass | -0.00 | -0.00 | -0.00 | 0.00 | -16.2 |
| overlap_sfx | FootstepOnly | +3.98 | +4.28 | +1.09 | 0.14 | -14.5 |
| overlap_sfx | Fps | +2.47 | +3.48 | +1.86 | 0.01 | -11.3 |
| overlap_sfx | FpsFootstep | +6.75 | +7.96 | +2.95 | 0.16 | -10.4 |
| overlap_sfx | FpsLinkedFootstep | +6.75 | +7.96 | +2.95 | 0.16 | -10.4 |
| rain_wind | Bypass | -0.00 | -0.00 | -0.00 | 0.00 | -7.7 |
| rain_wind | FootstepOnly | -0.00 | +0.00 | +0.01 | 0.00 | -7.7 |
| rain_wind | Fps | -0.74 | -3.40 | -2.63 | 0.02 | -9.9 |
| rain_wind | FpsFootstep | -0.74 | -3.40 | -2.62 | 0.02 | -9.1 |
| rain_wind | FpsLinkedFootstep | -0.74 | -3.40 | -2.62 | 0.02 | -9.1 |
| rain_moderate | Bypass | -0.00 | -0.00 | -0.00 | 0.00 | -18.5 |
| rain_moderate | FootstepOnly | +0.34 | +0.48 | +0.01 | 0.07 | -17.6 |
| rain_moderate | Fps | -0.07 | -0.76 | -0.67 | 0.03 | -18.3 |
| rain_moderate | FpsFootstep | +0.47 | -0.01 | -0.65 | 0.13 | -16.6 |
| rain_moderate | FpsLinkedFootstep | +0.47 | -0.01 | -0.65 | 0.13 | -16.6 |

## CPU (8 ch, 48 kHz, 480-sample blocks)

- Bypass: 7.8 ms per second of audio (0.78 % of one core)
- FootstepOnly: 26.2 ms per second of audio (2.62 % of one core)
- Fps: 221.3 ms per second of audio (22.13 % of one core)
- FpsFootstep: 236.2 ms per second of audio (23.62 % of one core)
- FpsLinkedFootstep: 222.1 ms per second of audio (22.21 % of one core)
