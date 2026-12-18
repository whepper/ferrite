# SQAM validation matrix — Ferrite VBR ladder + tonality/ATH at VBR-5 (44.1 kHz excerpts)

Paired data only. No default-change recommendation is made beyond the paired deltas below.

## Headline paired deltas at VBR-5 vs defaults (OFF/OFF), all 16 tracks

Median of per-track (variant − OFF/OFF). Positive = variant scores higher / costs more bits.

| Variant | Metric | Median Δ | Min Δ | Max Δ | n |
|---|---|---:|---:|---:|---:|
| ATH-only | visqol | -0.2084 | -0.6310 | -0.0698 | 16 |
| ATH-only | zimtohrli | -0.3886 | -0.7555 | -0.0633 | 16 |
| ATH-only | kbps | -89.7055 | -129.6290 | -26.4950 | 16 |
| ATH-only | kbps% | -51.48 | -65.96 | -14.89 | 16 |
| tonality-only | visqol | -0.0005 | -0.0038 | +0.0018 | 16 |
| tonality-only | zimtohrli | -0.0023 | -0.0060 | +0.0012 | 16 |
| tonality-only | kbps | -5.4765 | -6.9710 | +0.4380 | 16 |
| tonality-only | kbps% | -2.88 | -3.97 | +0.44 | 16 |
| both | visqol | -0.2083 | -0.6358 | -0.0705 | 16 |
| both | zimtohrli | -0.3913 | -0.7533 | -0.0648 | 16 |
| both | kbps | -89.9780 | -130.4670 | -29.5730 | 16 |
| both | kbps% | -51.98 | -66.54 | -16.62 | 16 |

Signed per-track deltas (metric points; kbps in results.csv):

| Track | Group | LUFS | ΔATH visq | ΔATH zim | ΔTON visq | ΔTON zim | ΔBOTH visq | ΔBOTH zim |
|---:|---|---:|---:|---:|---:|---:|---:|---:|
| 8 | ensemble | -15.75 | -0.2195 | -0.3896 | -0.0016 | -0.0037 | -0.2196 | -0.3875 |
| 10 | ensemble | -19.09 | -0.2676 | -0.6282 | +0.0011 | -0.0023 | -0.2667 | -0.6322 |
| 27 | percussion | -24.19 | -0.1924 | -0.1609 | +0.0007 | -0.0027 | -0.1931 | -0.1617 |
| 28 | percussion | -16.90 | -0.2513 | -0.4946 | -0.0002 | -0.0016 | -0.2506 | -0.4913 |
| 31 | percussion | -17.68 | -0.1444 | -0.2047 | -0.0038 | -0.0022 | -0.1471 | -0.2064 |
| 35 | HF | -17.56 | -0.1622 | -0.1249 | +0.0018 | -0.0004 | -0.1614 | -0.1190 |
| 39 | ensemble | -15.76 | -0.1352 | -0.2065 | +0.0018 | -0.0004 | -0.1369 | -0.2063 |
| 40 | HF | -27.06 | -0.2481 | -0.3368 | +0.0008 | -0.0005 | -0.2489 | -0.3350 |
| 41 | HF | -14.12 | -0.1055 | -0.2706 | -0.0008 | +0.0012 | -0.1044 | -0.2700 |
| 44 | vocal | -18.95 | -0.2625 | -0.6175 | -0.0001 | -0.0021 | -0.2628 | -0.6174 |
| 48 | ensemble | -16.91 | -0.1872 | -0.4345 | -0.0027 | -0.0043 | -0.1883 | -0.4479 |
| 61 | vocal | -17.32 | -0.1973 | -0.4639 | -0.0015 | -0.0038 | -0.1971 | -0.4712 |
| 63 | vocal | -17.72 | -0.5608 | -0.6209 | -0.0011 | -0.0060 | -0.5605 | -0.6203 |
| 65 | ensemble | -12.85 | -0.0698 | -0.0633 | -0.0003 | -0.0032 | -0.0705 | -0.0648 |
| 67 | ensemble | -22.44 | -0.6310 | -0.7555 | -0.0017 | -0.0015 | -0.6358 | -0.7533 |
| 69 | ensemble | -22.97 | -0.2555 | -0.3877 | -0.0011 | -0.0028 | -0.2552 | -0.3951 |

## Grouped medians (VBR-5 paired deltas)

### vocal — tracks [44, 61, 63]

| Variant | Δvisqol med | Δzimtohrli med | Δkbps med | Δkbps% med |
|---|---:|---:|---:|---:|
| ATH-only | -0.2625 | -0.6175 | -94.82 | -50.90 |
| tonality-only | -0.0011 | -0.0038 | -6.13 | -3.13 |
| both | -0.2628 | -0.6174 | -96.41 | -51.75 |

### percussion — tracks [27, 28, 31]

| Variant | Δvisqol med | Δzimtohrli med | Δkbps med | Δkbps% med |
|---|---:|---:|---:|---:|
| ATH-only | -0.1924 | -0.2047 | -74.02 | -50.29 |
| tonality-only | -0.0002 | -0.0022 | -6.74 | -3.96 |
| both | -0.1931 | -0.2064 | -76.02 | -51.10 |

### HF — tracks [35, 40, 41]

| Variant | Δvisqol med | Δzimtohrli med | Δkbps med | Δkbps% med |
|---|---:|---:|---:|---:|
| ATH-only | -0.1622 | -0.2706 | -89.63 | -64.56 |
| tonality-only | +0.0008 | -0.0004 | -0.97 | -0.56 |
| both | -0.1614 | -0.2700 | -89.88 | -64.46 |

### ensemble — tracks [8, 10, 39, 48, 65, 67, 69]

| Variant | Δvisqol med | Δzimtohrli med | Δkbps med | Δkbps% med |
|---|---:|---:|---:|---:|
| ATH-only | -0.2195 | -0.3896 | -89.78 | -47.59 |
| tonality-only | -0.0011 | -0.0028 | -5.65 | -2.75 |
| both | -0.2196 | -0.3951 | -90.08 | -48.56 |

### loud (LUFS ≥ -17.62) — tracks [61, 28, 35, 41, 8, 39, 48, 65]

| Variant | Δvisqol med | Δzimtohrli med | Δkbps med | Δkbps% med |
|---|---:|---:|---:|---:|
| ATH-only | -0.1747 | -0.3301 | -84.08 | -54.25 |
| tonality-only | -0.0005 | -0.0024 | -5.51 | -2.88 |
| both | -0.1749 | -0.3288 | -85.28 | -54.83 |

### quiet (LUFS < -17.62) — tracks [44, 63, 27, 31, 40, 10, 67, 69]

| Variant | Δvisqol med | Δzimtohrli med | Δkbps med | Δkbps% med |
|---|---:|---:|---:|---:|
| ATH-only | -0.2590 | -0.5026 | -92.22 | -51.48 |
| tonality-only | -0.0006 | -0.0023 | -5.48 | -2.70 |
| both | -0.2590 | -0.5063 | -93.14 | -51.98 |

## VBR ladder at OFF/OFF (medians over 16 tracks)

| VBR | Median actual kbps | Median ViSQOL | Median Zimtohrli MOS |
|---:|---:|---:|---:|
| 0 | — | — | — | n=0 (invalid --vbr value, 16/16 failed) |
| 1 | 87.417 | 4.6237 | 4.8175 | n=16 |
| 2 | 94.854 | 4.6409 | 4.8501 | n=16 |
| 3 | 98.096 | 4.6552 | 4.8747 | n=16 |
| 4 | 109.055 | 4.6682 | 4.9033 | n=16 |
| 5 | 174.681 | 4.7027 | 4.9758 | n=16 |
| 6 | 177.969 | 4.7049 | 4.9766 | n=16 |
| 7 | 219.476 | 4.7082 | 4.9900 | n=16 |

- actual_kbps: 3 decreasing step(s) across 16 tracks × 6 steps: track 28 VBR3: 107.0350→102.5600; track 41 VBR3: 92.4740→80.0950; track 39 VBR3: 99.9990→99.7990.
- visqol: 7 decreasing step(s) across 16 tracks × 6 steps: track 44 VBR3: 4.6669→4.6645; track 44 VBR7: 4.6980→4.6967; track 28 VBR3: 4.7014→4.6890; track 28 VBR7: 4.7216→4.7193; track 35 VBR3: 4.6259→4.6240; track 41 VBR3: 4.7045→4.7023; track 41 VBR6: 4.7074→4.7066.
- zimtohrli: 4 decreasing step(s) across 16 tracks × 6 steps: track 27 VBR6: 4.9834→4.9824; track 28 VBR3: 4.9481→4.9289; track 35 VBR6: 4.9906→4.9903; track 41 VBR3: 4.9177→4.9122.

- Saturation VBR6→7 actual_kbps: median Δ +43.8840, range [+21.4770, +71.4450] (16/16 positive, 0/16 negative, 0/16 equal).
- Saturation VBR6→7 visqol: median Δ +0.0051, range [-0.0023, +0.0120] (14/16 positive, 2/16 negative, 0/16 equal).
- Saturation VBR6→7 zimtohrli: median Δ +0.0136, range [+0.0035, +0.0315] (16/16 positive, 0/16 negative, 0/16 equal).
- Step VBR5→6: median Δkbps +3.97, Δvisqol +0.0017, Δzim +0.0008.
- Step VBR4→5: median Δkbps +66.31, Δvisqol +0.0235, Δzim +0.0740.

## Worst regressions at VBR-5 (largest negative paired deltas)
- ATH-only visqol: track 67 -0.6310, track 63 -0.5608, track 10 -0.2676
- ATH-only zimtohrli: track 67 -0.7555, track 10 -0.6282, track 63 -0.6209
- tonality-only visqol: track 31 -0.0038, track 48 -0.0027, track 67 -0.0017
- tonality-only zimtohrli: track 63 -0.0060, track 48 -0.0043, track 61 -0.0038
- both visqol: track 67 -0.6358, track 63 -0.5605, track 10 -0.2667
- both zimtohrli: track 67 -0.7533, track 10 -0.6322, track 63 -0.6203

## ViSQOL vs Zimtohrli disagreement
- ATH-only: sign agreement 16/16.
- tonality-only: sign agreement 10/16.
- both: sign agreement 16/16.
  - tonality-only track 10: Δvisqol +0.0011 vs Δzim -0.0023
  - tonality-only track 27: Δvisqol +0.0007 vs Δzim -0.0027
  - tonality-only track 35: Δvisqol +0.0018 vs Δzim -0.0004
  - tonality-only track 39: Δvisqol +0.0018 vs Δzim -0.0004
  - tonality-only track 41: Δvisqol -0.0008 vs Δzim +0.0012
  - tonality-only track 40: Δvisqol +0.0008 vs Δzim -0.0005
- Pearson r between ΔViSQOL and ΔZimtohrli over 48 paired cells: 0.895.

## Failures
- VBR-0: 16/16 failed by design of the CLI (`error: invalid --vbr value: 0 (expected 1..7)`), rc=2, no output. All other 160 encodes succeeded and probed AAC-LC 44100 Hz stereo.
- Metric failures: none (160 ViSQOL pairs + 16 identical ceilings; 160 Zimtohrli pairs).
- Identical-pair ViSQOL ceilings: [4.7321, 4.7321, 4.7321, 4.7321, 4.7321, 4.7321, 4.7321, 4.7321, 4.7321, 4.7321, 4.7321, 4.7321, 4.7321, 4.7321, 4.7321, 4.7321] (expected 4.73210).

## Limitations and method (read before citing any number)
- **Excerpt boundaries: RMS windows were used.** For tracks >60 s the 30 s highest-RMS window (5 s hop, stdlib RMS over decoded WAV) in `excerpt-manifest.csv` was used. The EBU Tech 3253 handbook PDF (sha256 780194d4…9555fd9, verified against the supplied copy, 143228 B) was extracted with stdlib zlib string scraping (no pdftotext/pdfinfo locally) and its sub-item index timings logged to `logs/tech3253-index-timings.txt`; per the supplementary instruction those boundaries were **not** used to redo or refine the RMS excerpts. RMS and handbook boundaries therefore differ for several >60 s tracks (e.g. track 31 RMS offset 65 s vs handbook items soft 0:34 / hard 0:33 / roll 0:35).
- **Castanets gain:** only track 27 had TP > 0 dB (measured +1.23 dBTP, matching the register warning) and received the specified −2.0 dB pre-encode gain (`volume=-2.0dB` in excerpt extraction); every other excerpt gain is 0.0 dB. LUFS/TP in the manifest are pre-gain loudnorm measurements of the trimmed excerpt.
- **44.1 kHz:** SQAM is 44.1 kHz-only. Encodes stayed native 44100 Hz (`--resample off` on every encode; ffprobe AAC-LC 44100 stereo per encode). For scoring only, reference and decoded audio were resampled to 48 kHz, following the repo harnesses (visqol-sweep decodes `-ar 48000`; Zimtohrli's API is defined on 48 kHz float32). Alignment used a measured lag (1741–1742 samples at 48 kHz = 1600 samples at 44.1 kHz), not a fixed 1600 trim. Track 31's first-2 s residual check is meaningless (near-silent soft-stick opening; residual −4096 on its 10 encodes) while its global lag is 1741 like all others.
- **SQAM-only overfit risk:** 16 fixed excerpts from one disc, selected by RMS (loudest 30 s for long tracks) — results do not generalise to the full tracks, to 48 kHz, to mono, or to other corpora. No tuning was performed on this matrix; it is measurement only.
- **Metrics:** ViSQOL v3 audio mode, conformance 300, pinned Docker image `jonashaag/visqol:v3@sha256:693652aa…` (binary sha256 568b4d8f…, model 1e8246ed…, verified in-container). ViSQOL mixes stereo to mono. Zimtohrli: google/zimtohrli bca3c9cd… via pyohrli in a scratch venv (numpy 2.5.5), per-channel distance averaged, MOS from `mos_from_zimtohrli`. Scores are not comparable across the two metrics' absolute scales; only paired deltas within a metric are interpreted.
- **Bitrates** are ADTS file bytes × 8 / excerpt duration (headers included, per repo convention).
- **Versions/commands:** aac-convert 1.3.0 (`cargo build --locked -p aac-convert --release` at d1c99c3); ffmpeg 9.0.2; encode flags per §Method in logs (FPE engine explicit, `--tonality 0/1`, `--ath/--no-ath`, `--resample off`). No default-change recommendation is made.
- Defaults note: at this HEAD both perceptual models are **off by default** (OD-42), so OFF/OFF is the shipped default; ON rows are explicit opt-ins reproducing the pre-OD-42 lane flags.
