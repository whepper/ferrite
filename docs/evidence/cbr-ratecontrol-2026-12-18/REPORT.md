# FPE CBR root-cause rate-control prototype — scratch report (2026-12-18)

## Bottom line

**Recommended candidate: `r6144_spend16`** (with `spend8` as the lower-risk fallback).
Both are FPE-CBR-only policies; Q31 CBR and all VBR paths are byte-identical to
baseline in the gated checks. Both are reproducible from clean proposal diffs:

- Primary proposal: `patches/proposed-r6144-spend16.patch`
- Conservative proposal (no reservoir/frame-size change): `patches/proposed-spend8.patch`

The main win is not the larger reservoir by itself. It is a FPE-CBR-only
**filler-to-quantization spend loop**: when a frame's quantized audio is below the
existing CBR minimum raw frame budget, the gain loop lowers the quantizer gain
(in finer-quality direction) instead of leaving the reserve to be filled later by
padding. The loop is bounded by the existing min/max envelope, a fixed number of
spend steps, and the frame element-buffer cap. A higher iteration bound plus a
no-band-drop gain fallback removes the baseline crash-recovery band drops, and the
larger candidate additionally widens the reservoir horizon and lowers the floor.

Against baseline at the same delivered bitrate on all three tested sets:

- **CBR-192**: ViSQOL improves by **+0.0270** (SQAM16), **+0.0034** (fixtures),
  and **+0.1319** (Personal Test) for `spend8`; `r6144_spend16` is virtually the
  same (**+0.0272 / +0.0041 / +0.1317**). Zimtohrli improves in the same direction
  with no track regressions for `r6144_spend16`.
- **CBR-256** beats natural VBR-6 on all three sets in ViSQOL mean for both
  finalists; it also beats natural VBR-7 on the fixtures set. In Zimtohrli it
  beats or nearly ties VBR-6 (above on SQAM16/fixtures; 0.0012 below on
  Personal), and remains slightly below VBR-7 on SQAM16/Personal where VBR-7 is
  not rate-constrained at the same target.
- **CBR-320** improves slightly over baseline; the primary `r6144_spend16` beats
  natural VBR-7 on fixtures and marginally on Personal Test and ties natural
  VBR-7 on SQAM16 (within 0.0001 mean ViSQOL; `spend8` is within 0.00052 below
  VBR-7 on Personal and 0.00016 below on SQAM16).
- **Filler is reduced sharply** (for example SQAM16 CBR-192 raw fill share
  19.54% → 11.90% / 11.21%; CBR-256 32.58% → 13.87% / 11.56%; Personal CBR-192
  3.79% → 0.42% / 0.17%) while delivered kbps stays within **0.83%** of target.
- **Crash-recovery band drops drop to zero** in all tested finalist streams
  (baseline had up to 20.31% crash frames on Personal CBR-192).
- **All 2,592 matrix encodes** passed ADTS structural validation and summary
  checks; Q31 CBR/VBR and FPE VBR6/VBR7 sample hashes match the fixed baseline
  binary byte-for-byte.

Larger reservoir alone is only a small win; removing the filler floor without the
quality-spend loop is **not** acceptable because it drops delivered bitrate
(-18% to -65%) instead of reallocating bits (see rejected levers below).

## Scope and repository state

- Work was scratch-only; **no edits, commits, or pushes were made to the repo**.
- Verified at completion: `/Users/jeroen/Documents/Code/ferrite` branch `main`,
  `HEAD == origin/main == 8abdcd5c01c996e5747ddf76906773eb4d148c15`, `git status
  --short` empty, `git rev-list --left-right --count HEAD...origin/main == 0 0`.
- Existing mapping fix `8abdcd5` was kept unchanged: stereo CBR-192/256 resolve
  to VBR-6 at this channel/bitrate boundary; stereo CBR-320 resolves to VBR-7.
  The prototype did not change profile mapping.
- Scratch root: `/private/var/folders/6h/83xm7ljx4sz5njxdhkjsq53h0000gn/T/opencode/corpus-candidates/cbr-ratecontrol/`.
- Personal Test audio was anonymized as `L01`–`L12`; no personal source filename
  appears in deliverables. All personal-derived audio (encoded ADTS, aligned
  WAVs, references, ViSQOL pool) was deleted after metrics; residual personal
  audio count is **0**. Logs/results contain only anonymized IDs, hashes,
  counters, and scores.

## Code map and baseline findings

Baseline source was exported from `8abdcd5` into `src/base-src/` (`rust/` tree)
and prototype edits live in `src/proto-src/`. Relevant production code:

| Area | File | Key points in baseline |
|---|---|---|
| FPE CBR profile mapping | `rust/src/aac_enc/config.rs` (`psy_profile`, `FPE_CBR_VBR7_MIN_PER_CHANNEL_BPS`) | 160 kbit/s per effective channel threshold; stereo 192/256 → VBR-6, stereo 320 → VBR-7 |
| CBR reservoir / envelope | `rust/src/aac_enc/rate.rs` (`CBR_RESERVOIR_BITS_PER_EFF_CHAN = 1024`, `CbrQcParams`, `bit_res_redistribution`, `prepare_grants`) | Stereo CBR capacity was only 2,048 bits total (1,024 per effective channel), initial level half full |
| Gain loop / failure handling | `rate.rs` (`qc_main_frame_slice`, `reduce_bit_consumption`, `MAX_ITERATIONS = 5`, `MAX_OUTER_PASSES = 25`, `crash_recovery`, `exit_matrix_step`) | Baseline could enter crash recovery after 5 gain iterations, dropping `maxSfbPerGroup`/bandwidth to fit |
| Fill / finalize | `rate.rs` (`update_fill_bits`, `fill_extension_bits`, `finalize_bit_consumption`) | Quiet frames padded up to `min_raw_bits`; when reservoir full, floor becomes the frame average → filler on easy frames |
| Per-frame driver / budget | `rust/src/aac_enc/stream_driver.rs` (`step_frame_inner`, per-frame QC budget and `qc_main_frame_slice` call) | Passed `MAX_ITERATIONS` unconditionally and constructed `CbrQcParams` from reservoir level |
| Element buffer bound | `rate.rs` (`MIN_BUFSIZE_PER_EFF_CHAN = 6144`) | Element dynamic-bit constraint is `el_dyn > channels * 6144 - el_static`; an uncapped large reservoir envelope can exceed what the gain loop can satisfy |

The prototype instrumentation added optional `FERRITE_TRACE_FRAMES` frame lines
(trace counters collected into matrix result JSON; raw trace streams were not
kept). The env knobs were gated by a `fpe_cbr_proto` check
(`PsyEngineKind::Fpe && bitrate_mode.is_cbr()`), so Q31 CBR and every VBR path
ignore them.

## Prototype design and candidate matrix

New scratch controls (`CbrQcParams` / `StreamEncoder`, env-gated):

| Control | Meaning |
|---|---|
| `FERRITE_RC_RESERVOIR_PER_CH` | Per-effective-channel reservoir capacity in bits (baseline 1024) |
| `FERRITE_RC_INIT_PCT` | Initial reservoir percentage (baseline 50) |
| `FERRITE_RC_MAX_ITERS` | QC gain-loop iteration bound (baseline 5) |
| `FERRITE_RC_MAX_OUTER` | QC outer-pass bound (baseline 25) |
| `FERRITE_RC_NO_CRASH_DROP` | Smooth gain-bump fallback instead of crash-recovery `maxSfb` band drop |
| `FERRITE_RC_MIN_FLOOR_ZERO` | Diagnostic: set CBR fill floor to zero (not recommended) |
| `FERRITE_RC_MAX_RAW_BIAS` | Diagnostic cap on reservoir borrow above average |
| `FERRITE_RC_SPEND_MIN` / `FERRITE_RC_SPEND_STEPS` | Filler-to-quantization spend loop and max downward steps |
| `FERRITE_TRACE_FRAMES` | Per-frame diagnostic trace (not production) |

Also added a FPE-CBR-only raw envelope cap to
`channels * MIN_BUFSIZE_PER_EFF_CHAN` (12,288 raw bits stereo). This was required:
with reservoir ≥3072 per channel and the OLD iteration bound, a personal CBR-320
frame hit the element-buffer constraint and failed with `QuantError` at frame
316 because the envelope asked for more raw bits than the gain loop could satisfy.
The cap is applied only to FPE CBR; Q31 CBR keeps baseline bytes.

All candidates (full config strings in `logs/candidate-matrix.csv`):

- `base` — untouched 8abdcd5 policy.
- Reservoir sweep: `r2048`, `r3072`, `r4096`, `r6144`, `r8192`.
- Initial-level test: `r6144_i25`, `r6144_i0`.
- Iteration/crash-fallback sweep: `it8`, `it12`, `nc5`, `nc8`, `nc12`.
- Combined reservoir + iterations/crash fallback: `r2048_it12_nc`,
  `r3072_it12_nc`, `r4096_it12_nc`, `r6144_it12_nc`, `r8192_it12_nc`,
  `r6144_it20_nc`.
- Borrow-cap diagnostics: `r6144_b2048`, `r6144_b4096`.
- Zero-floor diagnostics: `r6144_mz`, `r6144_it12_nc_mz`.
- Spend-loop family: `spend4`, `spend8`, `r6144_spend8`, `r6144_spend16`.
  - `spend8`: baseline reservoir, spend steps 8, max iters 32, max outer 80,
    no-crash-drop on.
  - `r6144_spend16`: reservoir 6144/eff ch, spend steps 16, max iters 48,
    max outer 100, no-crash-drop on.

## Evaluation method

- **Sets**:
  - **SQAM16**: 16 original SQAM excerpts (548 s total; individual tracks
    20–59 s), 44.1 kHz stereo 16-bit.
  - **Fixtures**: the four repo 48 kHz stereo 16-bit fixtures under
    `rust/src/aac_enc/testdata/` (`m7-music-stereo-48k.wav`,
    `m7-speech-clean-stereo-48k.wav`, `m7-speech-pauses-stereo-48k.wav`,
    `m8-music-eroica-stereo-48k.wav`; 40 s total).
  - **Personal Test**: 12 local-only copyrighted dense-music FLACs, anonymized
    `L01`–`L12`, 215.04 s total (all 12 scored; 7 are ≥15 s).
- **Targets**: CBR-192, CBR-256, CBR-320; natural VBR-6 and VBR-7 references.
- **Zimtohrli**: pinned `pyohrli 0.2.1` venv from the prior diagnosis
  (`sqam-matrix/work/zim-venv`, file SHA-256 recorded in prior tools log);
  per-channel distance averaged on aligned 48 kHz stereo WAV pairs; MOS maps via
  `mos_from_zimtohrli`.
- **ViSQOL**: pinned Docker image `jonashaag/visqol:v3` (image ID
  `sha256:693652aa4c919538ecfdd2759a813493e34f01216d20c4b6dcae2104f40658d1`), model
  `/visqol/model/libsvm_nu_svr_model.txt`, conformance version 300. Main finalist
  run: 203 unique pairs in 4 duration-balanced batches, all 203 conformance-300
  checks passed (batch row counts 51/51/50/51); 9 additional spend8 streams whose
  bitstreams were SHA-identical to a deduplicated non-finalist stream were scored
  separately (`logs/visqol-missing.json`, 9/9 conformance-300). Baseline and
  natural references on SQAM16/Personal Test were reused by output SHA-256 from
  the prior `cbr-diagnosis` pinned scores; fixtures baseline/natural references
  were scored fresh. Finalists have ViSQOL coverage n=16/4/12 for every target.
- **Validity**: every matrix stream passed a pure ADTS 7-byte-header/frame-length
  parser (2,819,043 frames across 2,592 streams; no trailing/sync/frame-length errors), summary line
  and byte-count checks. Finalists and references were additionally decoded by
  FFmpeg to 48 kHz stereo PCM with alignment/lag checks (alignment summary files
  in `logs/`); 2,592/2,592 matrix outputs valid, AAC-LC object type 2, max ADTS
  frame length 1,526 bytes for `r6144_spend16` and 1,185 bytes for baseline.

## Results — aggregate tables

All values are pooled by track duration for kbps/fill/crash and unweighted
per-track means for Zimtohrli/ViSQOL (median in parentheses where shown). Natural
references are not forced to the CBR target and are shown for context. Dash means
not scored for that intermediate candidate (screen candidates below were scored
with Zimtohrli first; full ViSQOL was reserved for baseline/natural/finalists).

### SQAM16 (n=16; 548 s)

**CBR-192**

| candidate | kbps | fill % raw | crash % | passes mean/max | Zim mean | ViSQOL mean (median) | n Z/V |
|---|---:|---:|---:|---:|---:|---:|---|
| base | 192.25 | 19.54 | 7.39 | 2.27 / 7 | 4.942141 | 4.663834 (4.672569) | 16/16 |
| it12 (screen) | 192.25 | 19.53 | 0.07 | 2.34 / 14 | 4.961359 | — | 16/— |
| nc12 (screen) | 192.25 | 19.53 | 0.00 | 2.34 / 20 | 4.961536 | — | 16/— |
| r6144_it12_nc (screen) | 192.18 | 18.45 | 0.00 | 2.21 / 20 | 4.962923 | — | 16/— |
| spend4 (screen) | 192.25 | 13.64 | 0.00 | 3.35 / 19 | 4.964494 | — | 16/— |
| **spend8** | 192.25 | 11.90 | 0.00 | 3.67 / 19 | 4.964904 | 4.690823 (4.702743) | 16/16 |
| r6144_spend8 (screen) | 192.18 | 11.83 | 0.00 | 3.38 / 19 | 4.965582 | — | 16/— |
| **r6144_spend16** | 192.18 | 11.21 | 0.00 | 3.55 / 19 | 4.965598 | 4.691079 (4.703342) | 16/16 |
| natural VBR-6 | 179.55 | 0.00 | — | 1.00 / — | 4.976042 | 4.695806 (4.704941) | 16/16 |

**CBR-256**

| candidate | kbps | fill % raw | crash % | passes mean/max | Zim mean | ViSQOL mean (median) | n Z/V |
|---|---:|---:|---:|---:|---:|---:|---|
| base | 256.33 | 32.58 | 0.26 | 1.15 / 7 | 4.974951 | 4.694878 (4.704422) | 16/16 |
| it12 / nc12 (screen) | 256.33 | 32.58 | 0.00 | 1.16 / 11 | 4.975072 | — | 16/— |
| spend4 (screen) | 256.33 | 19.99 | 0.00 | 3.68 / 11 | 4.984092 | — | 16/— |
| **spend8** | 256.33 | 13.87 | 0.00 | 4.89 / 11 | 4.986329 | 4.696899 (4.705572) | 16/16 |
| **r6144_spend16** | 256.20 | 11.56 | 0.00 | 5.24 / 17 | 4.986671 | 4.696841 (4.704499) | 16/16 |
| natural VBR-6 | 179.55 | 0.00 | — | 1.00 / — | 4.976042 | 4.695806 (4.704941) | 16/16 |
| natural VBR-7 | 224.14 | 0.00 | — | 1.00 / — | 4.990376 | 4.700713 (4.708210) | 16/16 |

**CBR-320**

| candidate | kbps | fill % raw | crash % | passes mean/max | Zim mean | ViSQOL mean (median) | n Z/V |
|---|---:|---:|---:|---:|---:|---:|---|
| base | 320.41 | 31.85 | 0.06 | 1.06 / 7 | 4.990017 | 4.700297 (4.708184) | 16/16 |
| **spend8** | 320.41 | 14.95 | 0.00 | 4.91 / 10 | 4.994399 | 4.700554 (4.708749) | 16/16 |
| **r6144_spend16** | 320.26 | 11.84 | 0.00 | 5.59 / 17 | 4.994655 | 4.700620 (4.708647) | 16/16 |
| natural VBR-7 | 224.14 | 0.00 | — | 1.00 / — | 4.990376 | 4.700713 (4.708210) | 16/16 |

### Four repo fixtures (n=4; 40 s)

**CBR-192**

| candidate | kbps | fill % raw | crash % | passes mean/max | Zim mean | ViSQOL mean (median) | n Z/V |
|---|---:|---:|---:|---:|---:|---:|---|
| base | 192.89 | 25.93 | 1.22 | 1.32 / 7 | 4.968005 | 4.716304 (4.720418) | 4/4 |
| **spend8** | 192.89 | 10.59 | 0.00 | 5.48 / 11 | 4.981754 | 4.719710 (4.725854) | 4/4 |
| **r6144_spend16** | 192.89 | 2.37 | 0.00 | 7.54 / 17 | 4.982635 | 4.720365 (4.726662) | 4/4 |
| natural VBR-6 | 148.61 | 0.00 | — | 1.00 / — | 4.981778 | 4.719108 (4.725931) | 4/4 |

**CBR-256**

| candidate | kbps | fill % raw | crash % | passes mean/max | Zim mean | ViSQOL mean (median) | n Z/V |
|---|---:|---:|---:|---:|---:|---:|---|
| base | 257.13 | 42.67 | 0.00 | 1.00 / 4 | 4.981770 | 4.719115 (4.725947) | 4/4 |
| **spend8** | 257.14 | 20.86 | 0.00 | 7.03 / 9 | 4.992151 | 4.722853 (4.728519) | 4/4 |
| **r6144_spend16** | 256.63 | 7.83 | 0.00 | 11.03 / 17 | 4.992600 | 4.723241 (4.728918) | 4/4 |
| natural VBR-6 | 148.61 | 0.00 | — | 1.00 / — | 4.981778 | 4.719108 (4.725931) | 4/4 |
| natural VBR-7 | 184.45 | 0.00 | — | 1.00 / — | 4.994208 | 4.719969 (4.727695) | 4/4 |

**CBR-320**

| candidate | kbps | fill % raw | crash % | passes mean/max | Zim mean | ViSQOL mean (median) | n Z/V |
|---|---:|---:|---:|---:|---:|---:|---|
| base | 321.43 | 42.98 | 0.00 | 1.00 / 1 | 4.994208 | 4.719969 (4.727695) | 4/4 |
| **spend8** | 321.45 | 24.38 | 0.00 | 7.14 / 9 | 4.997436 | 4.723425 (4.729874) | 4/4 |
| **r6144_spend16** | 320.93 | 13.09 | 0.00 | 11.26 / 17 | 4.997674 | 4.723643 (4.730147) | 4/4 |
| natural VBR-7 | 184.45 | 0.00 | — | 1.00 / — | 4.994208 | 4.719969 (4.727695) | 4/4 |

### Personal Test (n=12, local-only, anonymized L01–L12; 215.04 s)

**CBR-192**

| candidate | kbps | fill % raw | crash % | passes mean/max | Zim mean | ViSQOL mean (median) | n Z/V |
|---|---:|---:|---:|---:|---:|---:|---|
| base | 192.51 | 3.79 | 20.31 | 3.33 / 7 | 4.794360 | 4.539789 (4.576309) | 12/12 |
| **spend8** | 192.51 | 0.42 | 0.00 | 4.32 / 18 | 4.898861 | 4.671683 (4.683093) | 12/12 |
| **r6144_spend16** | 192.65 | 0.17 | 0.00 | 4.02 / 19 | 4.899893 | 4.671527 (4.683013) | 12/12 |
| natural VBR-6 | 236.97 | 0.00 | — | 1.00 / — | 4.963480 | 4.685310 (4.702190) | 12/12 |

**CBR-256**

| candidate | kbps | fill % raw | crash % | passes mean/max | Zim mean | ViSQOL mean (median) | n Z/V |
|---|---:|---:|---:|---:|---:|---:|---|
| base | 256.64 | 15.43 | 2.04 | 1.56 / 7 | 4.948604 | 4.675231 (4.691246) | 12/12 |
| **spend8** | 256.65 | 1.79 | 0.00 | 4.46 / 14 | 4.960554 | 4.685678 (4.700293) | 12/12 |
| **r6144_spend16** | 256.63 | 0.27 | 0.00 | 4.43 / 17 | 4.962271 | 4.685868 (4.700590) | 12/12 |
| natural VBR-6 | 236.97 | 0.00 | — | 1.00 / — | 4.963480 | 4.685310 (4.702190) | 12/12 |
| natural VBR-7 | 297.58 | 0.00 | — | 1.00 / — | 4.985761 | 4.691749 (4.703954) | 12/12 |

**CBR-320**

| candidate | kbps | fill % raw | crash % | passes mean/max | Zim mean | ViSQOL mean (median) | n Z/V |
|---|---:|---:|---:|---:|---:|---:|---|
| base | 320.81 | 13.14 | 0.58 | 1.44 / 7 | 4.978991 | 4.686824 (4.700252) | 12/12 |
| **spend8** | 320.81 | 1.63 | 0.00 | 4.15 / 11 | 4.983432 | 4.691229 (4.705895) | 12/12 |
| **r6144_spend16** | 320.75 | 0.32 | 0.00 | 4.18 / 17 | 4.983866 | 4.691768 (4.705932) | 12/12 |
| natural VBR-7 | 297.58 | 0.00 | — | 1.00 / — | 4.985761 | 4.691749 (4.703954) | 12/12 |

## Lever evidence and interpretation

### What changed, and what did not

- **Larger reservoir alone is modest.** On SQAM16 CBR-192, changing reservoir
  from 1024 to 6144 per channel moved crashes only 7.39% → 6.78%, fill 19.54% →
  18.45%, and Zim mean 4.9421 → 4.9474, with a small frame-size/borrow benefit;
  it also raised max frame sizes. It helps transient/loud frames but cannot move
  bits between tracks or fix filler on easy frames. Reservoir 8192 showed no
  meaningful further counter improvement, and initial 25%/0% slightly lowered
  actual bitrate (e.g. CBR-192 192.25 → 192.09/192.00 kbps) without filler/crash
  gains.
- **Crash/band-drop policy fixes the collapse.** `nc12` (and `it12`) cut SQAM
  CBR-192 Zim from 4.94214 → 4.96154 and Personal CBR-192 crash frames 20.31% →
  0%. That accounts for most of the gap on corrupted frames, with almost no
  filler change. `nc5`/`nc8`/`nc12` outputs converged to the same easy-track
  decisions on the tested matrix; higher bounds were needed once spend steps
  consume the gain-loop iteration budget.
- **Filler-to-quality spend is the main quality lever.** It leaves delivered kbps
  within target tolerance (max track delta 0.83% for `r6144_spend16`, 0.75% for
  `spend8`/base) while replacing padding with finer quantization:
  - SQAM16 CBR-256 ViSQOL 4.694878 → 4.696899 / 4.696841 (beats natural VBR-6
    4.695806); Zim 4.974951 → 4.986329 / 4.986671 (natural VBR-6 4.976042).
  - SQAM16 CBR-320 ViSQOL 4.700297 → 4.700554 / 4.700620 (natural VBR-7
    4.700713); Zim beats VBR-7 by +0.0040/+0.0043.
  - Fixtures CBR-256 ViSQOL 4.719115 → 4.722853 / 4.723241 (natural VBR-6
    4.719108, VBR-7 4.719969); CBR-320 ViSQOL 4.719969 → 4.723425 / 4.723643.
  - Personal CBR-192 ViSQOL 4.539789 → 4.671683 / 4.671527 (natural VBR-6
    4.685310, but natural VBR-6 there uses 236.97 kbps average); CBR-256
    ViSQOL 4.675231 → 4.685678 / 4.685868 vs natural VBR-6 4.685310; CBR-320
    4.686824 → 4.691229 / 4.691768 vs natural VBR-7 4.691749.
  - `spend4` already captures most of the gain (SQAM16 CBR-192 Zim 4.96449);
    `spend8` adds more filler reduction; `spend16` adds smaller gains at the cost
    of more passes.
- **Removing the fill floor without quality spending is rejected.** `r6144_mz`
  and `r6144_it12_nc_mz` drive filler to 0% but reduce delivered bitrate by
  -18% (SQAM CBR-192), -32% (CBR-256), -31% (CBR-320), and down to -65% on a
  short personal clip; crashes remain unless combined with the iteration fix.
  This proves the apparent filler was real budget that needed reallocation, not
  merely a movable floor.
- **Bound-safety finding.** With `FERRITE_RC_RESERVOIR_PER_CH` ≥3072, personal
  L11 CBR-320 originally failed at frame 316 (`QuantError` in
  `reduce_bit_consumption`, iterations 6 > max 5) when the frame envelope
  exceeded `2 * MIN_BUFSIZE_PER_EFF_CHAN`; capping FPE-CBR `max_raw_bits` at
  `channels * MIN_BUFSIZE_PER_EFF_CHAN` and/or adding the higher iteration /
  no-crash-drop policy removes failures (2,592/2,592 matrix streams OK). The
  production proposal includes the cap.

### Regressions and costs

- `r6144_spend16` maximizes quality and minimizes residual filler but raises the
  peak ADTS frame length from 1,185 bytes (baseline) to **1,526 bytes** (still
  far below ADTS's 13-bit length ceiling and within the 6,144-bit per-channel
  element buffer cap) and encoding CPU sum for the 96-stream matrix from 15.31 s
  to 18.68 s (**+22%**). `spend8` has **no frame-size increase** (peak 1,185
  bytes) and +20% CPU sum; quality differences are tiny (ViSQOL ±0.0002 across
  most cells), which is why it is kept as the conservative proposal.
- Pass counts rise as intended (baseline SQAM CBR-256 mean 1.15; spend8 4.89;
  `r6144_spend16` 5.24; fixtures CBR-320 mean 1.00 → 7.14 → 11.26; max passes 19
  and max final-pass iterations 43/51 across tested matrix). All loops are
  bounded by `spend_max_steps`, `max_iterations`, `max_outer_passes`, and the raw
  frame cap; no timeouts/failures occurred.
- Isolated ViSQOL regressions versus baseline are small and counterbalanced:
  `spend8`: 1 SQAM CBR-192 loss (T31 -0.00545), 4 SQAM CBR-256 losses (max
  -0.00071), 6 SQAM CBR-320 losses (max -0.00262), 1 fixture loss (-0.00063 at
  CBR-192), 1 Personal CBR-192 loss (-0.00063), none CBR-256, 2 Personal CBR-320
  losses (max -0.00535 at L02). `r6144_spend16`: 1/2/7 SQAM losses (max
  -0.00303/-0.00138/-0.00317), 1 fixture CBR-192 loss (-0.00014), 1 Personal
  CBR-192 loss (-0.00055), 2 Personal CBR-256 losses (max -0.00064), 1 Personal
  CBR-320 loss (-0.00266). Zimtohrli had **zero** losses for `r6144_spend16`
  across all 96 candidate/target/track cells (and only one tiny fixture CBR-192
  loss for `spend8`).
- Filler is reduced, not always literally zero (alignment and bounded-step
  residue): `r6144_spend16` leaves 2.37% raw fixture fill at CBR-192 and 13.09% at
  CBR-320, and 0.17–0.32% on Personal; `spend8` leaves 10.59–24.38% on fixtures
  and 0.42–1.79% personal.

## Proposed production patches (scratch only, not applied)

Both patches are unified diffs relative to repo paths (`a/rust/...`), generated
from the clean `src/base-src` export in `src/proposal-spend8/` and
`src/proposal-r6144-spend16/`. They contain no env variables and no trace code;
the FPE-only policy is selected in `StreamEncoder` by `psy_engine == Fpe &&
bitrate_mode.is_cbr()`:

- `patches/proposed-r6144-spend16.patch` — primary proposal:
  `FPE_CBR_RESERVOIR_BITS_PER_EFF_CHAN=6144`, max iters 48, max outer 100,
  spend steps 16, no-crash-drop, raw frame cap.
- `patches/proposed-spend8.patch` — conservative proposal:
  baseline reservoir 1024/eff channel, max iters 32, max outer 80, spend steps 8,
  no-crash-drop, raw frame cap.

Common code changes: `rate.rs` gains explicit `max_outer_passes`,
`no_crash_drop`, `spend_to_min`, `spend_max_steps` fields on `CbrQcParams`; the
QC loop uses the bounded spend state (`spend_attempts`, `spend_locked`,
`spend_before_bits`, `next_pass_spend`) and the gain-bump fallback instead of
`crash_recovery` band dropping for this policy; `stream_driver.rs` selects the
policy only for FPE CBR, applies the `MIN_BUFSIZE_PER_EFF_CHAN * channels` cap,
and leaves Q31 CBR on baseline params (`MAX_ITERATIONS`, `MAX_OUTER_PASSES`,
reservoir 1024/eff channel, spend/no-crash disabled) and VBR untouched.

Validation done on the proposals:

- `git apply --check` passes for both patches on the clean repo (no modifications).
- Built both proposals in scratch release mode; fixture outputs match the
  corresponding prototype candidate hashes **12/12** for each proposal.
- Proposal `spend8` sample hash checks versus fixed baseline binary:
  Q31 CBR-192 `02a14a799d04`, Q31 CBR-256 `e3967fb03029`, Q31 VBR-6
  `ff7bc5162740`, FPE VBR-6 `ba63399ec34e`, FPE VBR-7 `0f45aa1227b8` — all EQUAL
  to baseline. Prototype env-knob gating also verified 10/10 equal lanes
  (FPE CBR/VBR, Q31 CBR/VBR, with env knobs on Q31/VBR paths), plus Q31 mono
  CBR-256 equal to baseline.
- `patches/prototype-env-knobs.patch` preserves the full scratch instrumentation
  diff (not a production patch).

### Risk / rollback

- FPE CBR bitstreams intentionally change; any golden/hash pins for FPE CBR need
  intentional updates. Q31 CBR and all VBR paths must stay bit-identical.
- Primary patch uses a larger reservoir horizon (6× baseline) and therefore
  occasionally larger valid ADTS frames (peak 1,526 vs 1,185 bytes); verify
  decoder/buffer expectations across all supported targets and platforms. The
  conservative `spend8` patch avoids reservoir/frame-size growth if that risk is
  unacceptable.
- Only stereo 44.1 kHz (SQAM/Personal) and stereo 48 kHz fixtures at CBR-192/256/320
  were measured. Mono, low bitrates (<192 stereo / <160 per channel), and
  other sample-rate boundary cases still require full coverage before merge.
- Spending increases QC passes and CPU; keep the step/iteration/outer bounds and
  consider profiling worst-case content before rollout.
- Rollback is a single revert of the split `rate.rs` / `stream_driver.rs` change;
  because the policy is gated to FPE CBR, reverting restores baseline outputs
  exactly without affecting VBR/Q31 paths. The patches are scratch-only and not
  committed.

### Required tests before applying upstream

1. Rust unit tests for: spend step progress/lock/overshoot restore, `MAX_QUANT`
   restore, raw cap, outer/iteration bounds, no-crash-drop fallback termination,
   and Q31/VBR disabled-policy parity.
2. Repo gates: `cd rust && cargo test --locked -p aac-convert`,
   `cargo test --locked -p ferrite-aac --lib`,
   `.github/scripts/run-self-contained-lib-tests.sh`, `quality-invariants.sh`,
   and `rust/tools/check-licensing.sh` + `git diff --check` (per AGENTS.md).
3. Explicit byte-hash regression checks: Q31 CBR/VBR and FPE VBR6/VBR7 unchanged;
   FPE CBR192/256/320 decode/length/determinism and target bitrate within ±1%
   across mono/stereo 44.1/48 kHz, including boundary rates 128/160/192/256/320.
4. Full corpus metric spot-check and ADTS/FFmpeg decode validation on changed
   FPE CBR golden fixtures before updating any pinned hashes.

## Artifacts

- `report.md` — this report
- `results.csv` — per-stream detailed rows (2,656 rows: 2,592 candidate streams
  across 27 candidates/sets/targets + 64 natural-reference rows; columns include
  kbps, fill/crash/pass/reservoir counters, ADTS validity/frame lengths,
  Zimtohrli and ViSQOL where measured, and provenance)
- `results-summary.csv` — per set/candidate/target aggregates
- `patches/proposed-r6144-spend16.patch`, `patches/proposed-spend8.patch`,
  `patches/prototype-env-knobs.patch`
- `logs/` — build/prototype logs, matrix JSONs, candidate config catalog,
  Zim JSONs, alignment JSONs, ViSQOL JSONs/CSVs/logs, final verification:
  `logs/final-verification.json` confirms repo clean at `8abdcd5`, both proposal
  patches apply-check clean, 2,592/2,592 matrix streams OK, and personal-derived
  audio cleanup residual = 0.
- `scripts/` — reproducible scratch harness (`00` matrix encode/trace,
  `02` alignment, `03` Zimtohrli, `04` ViSQOL, `04b` missing-dedup ViSQOL,
  `05` proposal generator, `06` aggregate, `07` finalize/cleanup).
