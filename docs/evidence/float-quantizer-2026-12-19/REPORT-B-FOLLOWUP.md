# Variant B follow-up — optimized exact-float quantizer, CPU, and matched-bitrate study

**Status: SCRATCH-ONLY, REPORT-ONLY, OBJECTIVE EVIDENCE — NOT LISTENING, NOT OWNER ACCEPTANCE, NOT AN IMPLEMENTATION AUTHORIZATION.**  
**Date:** 2026-12-19  
**Baseline:** `main @ d307e71e5beb4c0c06d7d46eaed524b88180e09f` (Ferrite 2.0.1), clean.  
**Follow-up to:** `REPORT.md` in the same scratch study directory (owner request: “Let's further explore B”).  
**Scope:** scratch copies only; no repository files, commits, pushes, pins, or production changes. All retained follow-up artifacts are under:

`/private/var/folders/6h/83xm7ljx4sz5njxdhkjsq53h0000gn/T/opencode/float-quant-study/`

All scratch audio is deleted after scoring; the repository working tree remains untouched and clean.

---

## 1. Executive summary

- **Optimization works technically and preserves output.** Variant B was optimized with band-invariant `exp2` hoisting, a two-square-root `x^(3/4)` fast path with near-integer `powf` fallback, an 8192-entry `powf(4/3)` inverse table, sign-free distortion/energy arithmetic, and zero-line fast paths. Sampled accuracy vs `powf(0.75)` is max 1 ULP / 1.11e-16; all generated bitstreams are **byte-identical to naive B** (80/80 VBR streams match the original study hashes; 100/100 CBR streams match naive B). All 540 encodes × 3 reps are deterministic.
- **CPU: major improvement, still above baseline.** On SQAM16, naive B median encode CPU was **+90.7 % / +139.7 % / +140.2 % / +160.1 %** over baseline at VBR-2/5/6/7; optimized B is **+19.0 % / +31.8 % / +32.7 % / +39.5 %** (CBR targets +22.1–35.7 %; fixtures4 VBR +13.8–23.7 %, CBR +8.7–16.7 %). The extra CPU over naive B drops by **37.5–46.8 %**; on the 1368 s profiling track, naive B 2.70 s → optimized B 1.48 s vs baseline 1.10 s (+35 %). Profile shows libm `pow` drops from 43 % of leaf samples to zero; remaining gap is scalar two-sqrt forward + table lookup/distortion, with per-band `exp2`/`log2` small.
- **Matched-bitrate answer: NO quality benefit; slightly worse.** At matched FPE CBR rates (96/128/160/192/256 kbps, delivered rates matched within ≤0.36 kbps SQAM except one fixture +1.2 kbps), optimized B is slightly worse than baseline on both metrics: pooled SQAM16 (80 pairs) ViSQOL Δ median **−0.00219** (20 up / 60 down), Zimtohrli Δ median **−0.0042** (12 up / 68 down); fixtures4 (20 pairs) ViSQOL **−0.00115** (3/17), Zimtohrli **−0.0027** (0/18, 2 ties). All five SQAM CBR targets have negative medians on both metrics. The prior VBR gains were bitrate-confounded: at B’s VBR rates, interpolated baseline VBR curves are slightly higher on ViSQOL (median −0.00296; VBR-2 −0.00553) and the Zim VBR-2 gain collapses to ~0.
- **Native-f64 boundary is not the cap.** The Q31 mapping error is ≤0.5 LSB (2.33e-10 full scale). A synthetic probe shows the integer table differs from the exact-forward law on 6.67 % of valid lines, while ±0.5 LSB boundary perturbation changes the floor on only 0.29 % (0.072 % random residual) with max |Δq|=1. Removing the boundary is a larger S3→S4 contract rewrite (~3–5 engineer-days scalar) and would not convert B into a matched-rate win; not recommended.
- **Recommendation:** **reject production adoption of optimized Variant B and do not proceed to SIMD/productionization on quality grounds; keep current OD-40 hybrid SCF + Q31 quantizer.** The optimization patch is retained as scratch evidence. Checks passed: Q31 lane 72/72 byte-identical (fixtures × 9 profiles × naive/optimized B vs base), baseline FPE matches repo main 4/4 fixtures, all 200 CBR streams decode/validate as AAC-LC stereo, repository clean and untouched.

---

## 2. What was optimized in Variant B

Starting point: the scratch `variant-b` source and patch record from `REPORT.md` (exact-float S3/S4/S6 quantizer on the existing Q31 spectrum contract, FPE-only thread-local gate, Q31 lane untouched).

`src/variant-b-opt/src/aac_enc/quant_f64.rs` changes relative to naive Variant B (scratch-only):

| Change | Naive B | Optimized B | Effect / exactness |
|---|---|---|---|
| Band gain `exp2` factors | `exp2(-3·gain/16)` and `exp2(gain/4+30)` evaluated per line | Hoisted once per band/call (`forward_scale`/`inverse_scale`) | Same f64 expressions, same argument order; bit-identical values. |
| Forward `x^(3/4)` | `powf(0.75)` per line | `sqrt(x * sqrt(x))` per line | Sampled 4M Q31 fractions vs `powf(0.75)`: max 1 ULP, max abs error 1.11e-16. |
| Floor-boundary safety | pure `powf` | Fast path if `mag < 16384` and fractional part strictly inside `1e-8 .. 1−1e-8`; otherwise recompute with the original `powf(0.75)` expression | Preserves every floor decision relative to naive B; fallback is rare and uses the exact naive expression. |
| Inverse `|q|^(4/3)` | `powf(4/3)` per line | `LazyLock<[f64; 8192]>` table filled once with `(q as f64).powf(4/3)` | Values are bit-identical to per-line powf on the same platform/libm; one-time init of 8192 entries per process. |
| Inverse sign | Signed inverse computed, then `.abs()`/square in both callers | Sign omitted in distortion/energy (`inv` consumed only via `abs()`/`inv*inv`) | Sign-invariant result; removes per-line sign branch. |
| Zero lines | Full `powf`/inverse arithmetic | `spec == 0` returns q=0; distortion loop skips s=0 entirely; energy loop skips s=0,q=0 | Exact: naive q=0 and contribution 0. |
| Per-line conversions/format | Two int→f64 conversions and branchy table/sign handling | Single magnitude conversion reused for forward and distortion; unsigned q magnitude index; sign applied with conditional negate | Bit-identical outputs. |

**Accuracy/output statement:** optimized B VBR outputs on SQAM16 + fixtures4 (VBR-2/5/6/7) and CBR outputs on all five targets were compared byte-for-byte to naive B (and the VBR hashes to the original study’s `encodes-core.json`); all compared streams are identical, so the prior objective scores for naive B apply unchanged to optimized B at VBR. Within the fallback guard, the fast `sqrt` identity changes only sub-integer fractional bits; the guard catches the boundary cases to keep floors identical. Determinism: all repeated encodes (3 reps) are byte-identical (see §5).

---

## 3. CPU profiling before/after optimization

**Method.** CPU was measured with the same process-CPU methodology as `REPORT.md` (median of 3 sequential encodes per stream, all 540 encodes in `logs/fu-encodes.json`). For function-level attribution, `/usr/bin/sample <pid> 1` (1 ms leaf samples) was run on a quiet host while encoding a scratch 6×-repeated `sqam-63` VBR-6 input (1368 s, 58 MB temporary WAV, deleted in cleanup) with each binary; percentages below are top-of-stack leaf samples over total sampled leaves in the 1 s window (`logs/fu-sample-base.txt`, `fu-sample-b.txt`, `fu-sample-b-opt.txt`; summarized in `logs/fu-profile-summary.txt`). Operation-level synthetic timings are in `logs/fu-microbench.log` and accuracy checks in `logs/fu-pow-accuracy.log`.

| Leaf-sample category (top-of-stack, 1 ms samples) | Baseline count (%) | Naive B count (%) | Optimized B count (%) |
|---|---:|---:|---:|
| Total sampled leaves in window | 782 | 784 | 816 |
| `quant_neon::calc_sfb_dist_sum_neon` | 93 (11.9 %) | — | — |
| `quant_neon::calc_sfb_quant_energy_and_dist_sums_neon` | 22 (2.8 %) | — | — |
| libm `pow` (incl. stub) | — | 337 (43.0 %) | 0 |
| `quant_f64::calc_sfb_dist_q31` body | — | 182 (23.2 %) | 289 (35.4 %) |
| `quant_f64::calc_sfb_quant_energy_and_dist_q31` body | — | 10 (1.3 %) | 28 (3.4 %) |
| `q31::calc_ld_data` | 51 (6.5 %) | <5 (<0.6 %) | 10 (1.2 %) |
| libm `exp2` | 6 (0.8 %) | 7 (0.9 %) | 13 (1.6 %) |
| libm `log2` | 12 (1.5 %) | 5 (0.7 %) | 17 (2.1 %) |
| `scf::estimate_channel_with_inv_ws` (SCF search) | 158 (20.2 %) | 64 (8.2 %) | 122 (15.0 %) |
| All other collapsed/unlisted leaves (common encoder/OS) | 440 (56.3 %) | 179 (22.8 %) | 337 (41.3 %) |

Note: leaf attribution is symbol-level; `calc_sfb_dist_q31` body includes inlined forward sqrt evaluation, inverse table lookup and distortion accumulation, while libm calls that were not inlined are separate rows. Inlining differs by binary (for example NEON kernels are out-of-line symbols while some FPE helpers inline), so SCF/inlined attribution is not directly comparable between binaries; quantizer-owned rows are the intended comparison.

**Where the time went.**

- **Naive B:** per-line `powf` (forward `x^(3/4)` and inverse `|q|^(4/3)`) plus per-line gain `exp2` dominate: libm `pow` alone is 43.0 % of leaf samples, quantizer body (`calc_sfb_dist_q31` 23.2 % + energy/dist 1.3 %) 24.5 %, and `exp2`/`log2` add 1.6 %. That matches the +90.7–160.1 % median CPU over baseline across the SQAM16 VBR/CBR matrix (and +144.7 % on the long profiling track).
- **Optimized B:** the libm `pow` leaf is gone. The remaining `quant_f64::calc_sfb_dist_q31` body (forward two-sqrt evaluation, inverse table lookup, distortion arithmetic) is still the largest quantizer leaf (35.4 %), energy/distortion 3.4 %, `q31::calc_ld_data` 1.2 %, `log2` 2.1 %, and `exp2` 1.6 %. Median CPU is now **+19.0 % (VBR-2), +31.8 % (VBR-5), +32.7 % (VBR-6), +39.5 % (VBR-7)** on SQAM16 and **+25.8–35.7 %** over CBR targets (fixtures4 **+8.7–23.7 %**), a ~2–4× reduction in the extra CPU over naive B (but not parity with the integer NEON baseline).
- **Microbenchmark:** `powf(0.75)` 4.39 ns vs `sqrt(x*sqrt(x))` 1.21 ns (~3.6×); `powf(4/3)` family replaced by 0.62 ns table lookup (8192-entry table init 67 µs once per process); `exp2` 1.27 ns; `log2` 2.13 ns; synthetic fused forward+inverse+distortion line 1.59 ns. The lower-bound synthetic loop is not the full encoder, but confirms the instruction-level win.
- **Remaining gap / SIMD potential:** the optimized kernel is scalar `f64`; the baseline kernel is NEON `i32` and a larger share of baseline’s total is elsewhere. Forward `x^(3/4)` is naturally 2-lane NEON `f64` (two `vsqrtq_f64`); inverse table gather remains scalar (or small lookup), and per-band `log2`/`exp2` could be hoisted/cached by integer gain/energy bucketing. A NEON prototype would need lane-wise `MAX_QUANT` early-out and q-store semantics plus differential bit-exact tests; estimate **1–2 engineer-days** for a NEON prototype and **3–5 engineer-days** for production scalar+NEON/AVX2 exact paths. First-order, halving the remaining quantizer leaf cost would move total encode CPU to roughly +10–20 % over baseline; closing the rest would require native-f64 boundary/SIMD redesign (see §5), not more scalar micro-optimization.

---

## 4. Matched-bitrate evaluation

### 4.1 Method

- **Matched CBR matrix:** five FPE CBR targets — 96, 128, 160, 192 and 256 kbps (`--bitrate`, native sample rate, ADTS, `--resample off`, `--engine fpe`) — on all 16 SQAM16 excerpts (44.1 kHz) and all four repository fixtures (48 kHz), for baseline and optimized B: 200 streams, each encoded 3 times with process CPU timing and byte-determinism assertions. Delivered bitrates are effectively matched: SQAM16 max |Δkbps| ≤ 0.363 kbps (median Δ% 0.000–0.0002 %); fixtures4 max |Δkbps| ≤ 1.200 kbps (one track at CBR-128, +0.94 %; other medians ≤ 0.05 %). Raw bitrates/CPU per target are in the table below.
- **Metrics:** ViSQOL v3 pinned `jonashaag/visqol:v3` (`sha256:693652aa…`), audio mode, conformance 300 on every pair, SVR model, 200 CBR streams + 20 identical-pair ceilings (all ceilings **4.73210125**), eight balanced Docker batches, total wall 594.8 s. Zimtohrli via `pyohrli 0.2.1` (`mos_from_zimtohrli`, per-channel distance mean) on the same 200 aligned 48 kHz streams. Decode/alignment uses ffmpeg 9.0.2; ffprobe confirms AAC-LC stereo at the source rate for every stream.
- **Paired statistics:** Δ = optimized B − baseline on the same track and CBR target. Positive Δ means optimized B is better for quality; for CPU the table shows per-track paired % change vs baseline. "Up/down/tie" counts signed cells; pooled SQAM n=80 (16 tracks × 5 targets), fixtures n=20 (4 × 5).
- **Secondary VBR curve check:** optimized B VBR outputs are byte-identical to the prior study’s naive B (80/80 streams), so the original VBR-2/5/6/7 base/B ViSQOL, Zimtohrli and delivered-bitrate values are reused unchanged; only CPU is newly measured in the same 3-rep matrix. For each B VBR point whose delivered bitrate lies inside the baseline’s VBR-2/5/6/7 bitrate range, baseline score is linearly interpolated in `log(delivered kbps)` and compared with B at the same rate. This sparse 4-point interpolation is only a secondary check (44/64 SQAM and 9/16 fixtures points in range; 20 SQAM + 7 fixtures points, mostly VBR-5/6/7 where B’s bitrate exceeds the baseline VBR-7 rate, are outside the baseline range and excluded).

### 4.2 Answer: no matched-bitrate quality benefit — optimized B is slightly worse on both metrics

**SQAM16 CBR pooled (80 track×target pairs):** ViSQOL Δ median **−0.00219** (mean −0.00264, range −0.01531…+0.01984), **20 up / 60 down / 0 tie**; Zimtohrli Δ median **−0.0042** (mean −0.0052, range −0.1118…+0.1948), **12 up / 68 down / 0 tie**. All five CBR-target ViSQOL medians are negative (−0.00322, −0.00342, −0.00161, −0.00261, −0.00075), as are all five Zimtohrli medians (−0.0127, −0.0072, −0.0055, −0.0042, −0.00060). Only 2/16 SQAM tracks have a positive mean ViSQOL delta across targets (1/16 on Zimtohrli); both metrics improve together in 6/80 cells and regress together in 54/80.

**Fixtures4 CBR pooled (20 pairs):** ViSQOL Δ median **−0.00115** (mean −0.00133; **3 up / 17 down**); Zimtohrli Δ median **−0.0027** (mean −0.0055; **0 up / 18 down / 2 tie**); no fixture track has a positive mean on either metric; both up 0/20, both down 16/20.

**Secondary VBR interpolation (at B’s bitrate on base curve):** SQAM16 ViSQOL Δ median **−0.00296** (6 up / 38 down), including VBR-2 **−0.00553** (2/14) and VBR-5 **−0.00338** (0/15); fixtures4 median −0.00092 (4/5). Zimtohrli interpolation is near zero/mixed (+0.0008 SQAM median, 29/15; +0.0001 fixtures4), versus the unadjusted VBR-2 Zim gain of +0.0393 — i.e. B’s apparent VBR quality gains disappear or turn negative once rate is matched. Combined with the direct CBR result, **the extra bits explain the VBR gains**; optimized B does not deliver a real quality-per-bit improvement at matched rate.

The CPU improvement does not change this conclusion: optimized B still uses a median **+22.1–35.7 %** CPU on SQAM16 CBR and +8.7–16.7 % on fixtures4, while delivering slightly lower objective quality at matched bitrate. The answer to the report’s first bounded question is **no**.

### 4.3 Tables

### CPU time (paired per-track % vs base; process user+sys median of 3 runs)

| Dataset | Profile | base CPU s | naive B CPU s | naive B Δ% | opt B CPU s | opt B Δ% | opt vs naive Δ% |
|---|---|---:|---:|---|---:|---|---|
| sqam16 | VBR-2 | 0.0982 | 0.1863 | +90.7 [+72.0, +107.1] | 0.1150 | +19.0 [+10.1, +27.0] | -37.5 [-40.2, -33.9] |
| sqam16 | VBR-5 | 0.1019 | 0.2411 | +139.7 [+110.2, +162.7] | 0.1342 | +31.8 [+12.7, +40.7] | -44.6 [-47.0, -40.6] |
| sqam16 | VBR-6 | 0.1023 | 0.2469 | +140.2 [+112.5, +163.9] | 0.1358 | +32.7 [+28.4, +39.9] | -44.6 [-47.8, -39.0] |
| sqam16 | VBR-7 | 0.1081 | 0.2899 | +160.1 [+128.3, +183.8] | 0.1524 | +39.5 [+30.1, +51.4] | -46.8 [-49.3, -39.8] |
| sqam16 | CBR-96 | 0.1082 | 0.2409 | +117.3 [+85.6, +131.5] | 0.1411 | +29.9 [+15.8, +34.7] | -40.0 [-43.2, -37.5] |
| sqam16 | CBR-128 | 0.1088 | 0.2300 | +109.8 [+69.4, +135.5] | 0.1321 | +25.8 [+4.3, +35.8] | -40.5 [-43.3, -38.4] |
| sqam16 | CBR-160 | 0.1225 | 0.3104 | +147.7 [+94.4, +168.9] | 0.1690 | +35.7 [+14.2, +41.4] | -45.8 [-48.3, -41.2] |
| sqam16 | CBR-192 | 0.1184 | 0.2820 | +144.0 [+89.0, +172.1] | 0.1527 | +33.5 [+9.7, +45.0] | -45.6 [-48.3, -41.9] |
| sqam16 | CBR-256 | 0.1361 | 0.3016 | +121.6 [+94.7, +161.3] | 0.1643 | +22.1 [+10.5, +37.7] | -45.0 [-47.5, -43.0] |
| fixtures4 | VBR-2 | 0.0324 | 0.0552 | +70.6 [+65.0, +79.7] | 0.0366 | +13.8 [+11.5, +15.6] | -33.4 [-36.5, -31.1] |
| fixtures4 | VBR-5 | 0.0327 | 0.0676 | +98.0 [+82.7, +124.6] | 0.0409 | +22.0 [+18.6, +29.6] | -38.2 [-42.3, -34.9] |
| fixtures4 | VBR-6 | 0.0330 | 0.0686 | +97.7 [+83.6, +125.4] | 0.0413 | +21.6 [+18.6, +29.3] | -38.5 [-42.6, -35.1] |
| fixtures4 | VBR-7 | 0.0342 | 0.0753 | +106.0 [+86.8, +161.5] | 0.0446 | +23.7 [+20.4, +44.0] | -39.6 [-44.9, -35.5] |
| fixtures4 | CBR-96 | 0.0404 | 0.0710 | +69.5 [+43.5, +103.1] | 0.0454 | +8.7 [-4.4, +25.8] | -35.7 [-38.1, -33.0] |
| fixtures4 | CBR-128 | 0.0455 | 0.0770 | +73.4 [+51.8, +99.0] | 0.0492 | +9.8 [-1.6, +22.0] | -36.7 [-38.7, -34.7] |
| fixtures4 | CBR-160 | 0.0514 | 0.0934 | +89.9 [+59.0, +140.6] | 0.0559 | +13.7 [+1.7, +36.6] | -39.6 [-43.2, -36.0] |
| fixtures4 | CBR-192 | 0.0525 | 0.0966 | +91.9 [+64.1, +139.7] | 0.0600 | +16.7 [+2.6, +36.6] | -39.5 [-43.0, -36.1] |
| fixtures4 | CBR-256 | 0.0607 | 0.1127 | +89.0 [+73.2, +109.7] | 0.0683 | +13.7 [+8.4, +17.9] | -40.1 [-43.9, -36.6] |

### Matched-bitrate CBR: delivered rate and CPU

| Dataset | Target | n | base kbps median | opt B kbps median | max abs Δkbps | Δkbps% median [min,max] | opt CPU Δ% median [min,max] |
|---|---|---:|---:|---:|---:|---|---|
| sqam16 | CBR-96 | 16 | 96.00 | 96.16 | 0.341 | +0.000 [-0.004, +0.355] | +29.9 [+15.8, +34.7] |
| sqam16 | CBR-128 | 16 | 128.02 | 128.19 | 0.363 | +0.000 [-0.003, +0.284] | +25.8 [+4.3, +35.8] |
| sqam16 | CBR-160 | 16 | 160.08 | 160.22 | 0.278 | +0.000 [+0.000, +0.174] | +35.7 [+14.2, +41.4] |
| sqam16 | CBR-192 | 16 | 192.12 | 192.12 | 0.362 | +0.000 [-0.001, +0.188] | +33.5 [+9.7, +45.0] |
| sqam16 | CBR-256 | 16 | 256.19 | 256.19 | 0.222 | +0.000 [-0.001, +0.087] | +22.1 [+10.5, +37.7] |
| fixtures4 | CBR-96 | 4 | 96.49 | 96.53 | 0.096 | +0.047 [-0.011, +0.100] | +8.7 [-4.4, +25.8] |
| fixtures4 | CBR-128 | 4 | 128.01 | 128.61 | 1.200 | +0.007 [-0.006, +0.937] | +9.8 [-1.6, +22.0] |
| fixtures4 | CBR-160 | 4 | 160.76 | 160.76 | 0.010 | +0.001 [-0.006, +0.004] | +13.7 [+1.7, +36.6] |
| fixtures4 | CBR-192 | 4 | 192.88 | 192.90 | 0.048 | +0.012 [-0.004, +0.025] | +16.7 [+2.6, +36.6] |
| fixtures4 | CBR-256 | 4 | 256.63 | 256.62 | 0.038 | -0.000 [-0.005, +0.015] | +13.7 [+8.4, +17.9] |

### Matched-bitrate CBR: objective-quality paired deltas (opt B − base)

| Dataset | Target | n | ΔViSQOL median [min,max] | ViSQOL up/down/tie | ΔZimtohrli median [min,max] | Zim up/down/tie | mean ViSQOL base→opt | mean Zim base→opt |
|---|---|---:|---|---|---|---|---|---|
| sqam16 | CBR-96 | 16 | -0.00322 [-0.01531, +0.01984] | 6/10/0 | -0.0127 [-0.1118, +0.1948] | 5/11/0 | 4.6314→4.6289 | 4.7451→4.7395 |
| sqam16 | CBR-128 | 16 | -0.00342 [-0.01286, +0.00249] | 1/15/0 | -0.0072 [-0.0247, +0.0067] | 2/14/0 | 4.6639→4.6596 | 4.8914→4.8820 |
| sqam16 | CBR-160 | 16 | -0.00161 [-0.01093, +0.00190] | 4/12/0 | -0.0055 [-0.0130, +0.0010] | 1/15/0 | 4.6824→4.6799 | 4.9389→4.9329 |
| sqam16 | CBR-192 | 16 | -0.00261 [-0.00869, +0.00120] | 4/12/0 | -0.0042 [-0.0119, +0.0023] | 1/15/0 | 4.6911→4.6881 | 4.9656→4.9615 |
| sqam16 | CBR-256 | 16 | -0.00075 [-0.00644, +0.00374] | 5/11/0 | -0.0006 [-0.0029, +0.0005] | 3/13/0 | 4.6968→4.6960 | 4.9867→4.9859 |
| **sqam16 pooled** | all targets | 80 | -0.00219 [-0.01531, +0.01984] | 20/60/0 | -0.0042 [-0.1118, +0.1948] | 12/68/0 | both up 6/80, both down 54/80 | tracks mean up (ViSQOL/Zim): 2/16, 1/16 |
| fixtures4 | CBR-96 | 4 | -0.00181 [-0.00364, +0.00187] | 1/3/0 | -0.0107 [-0.0421, -0.0062] | 0/4/0 | 4.6731→4.6717 | 4.8592→4.8418 |
| fixtures4 | CBR-128 | 4 | -0.00310 [-0.00518, -0.00185] | 0/4/0 | -0.0045 [-0.0087, -0.0016] | 0/4/0 | 4.7036→4.7003 | 4.9365→4.9316 |
| fixtures4 | CBR-160 | 4 | -0.00115 [-0.00171, -0.00056] | 0/4/0 | -0.0020 [-0.0044, -0.0003] | 0/4/0 | 4.7159→4.7147 | 4.9668→4.9647 |
| fixtures4 | CBR-192 | 4 | -0.00080 [-0.00271, -0.00004] | 0/4/0 | -0.0020 [-0.0073, -0.0001] | 0/4/0 | 4.7204→4.7193 | 4.9826→4.9798 |
| fixtures4 | CBR-256 | 4 | -0.00000 [-0.00013, +0.00103] | 2/2/0 | -0.0001 [-0.0006, +0.0000] | 0/2/2 | 4.7232→4.7235 | 4.9926→4.9924 |
| **fixtures4 pooled** | all targets | 20 | -0.00115 [-0.00518, +0.00187] | 3/17/0 | -0.0027 [-0.0421, +0.0000] | 0/18/2 | both up 0/20, both down 16/20 | tracks mean up (ViSQOL/Zim): 0/4, 0/4 |

### Per-track CBR mean deltas across 5 targets (opt B − base)

| Dataset | Track | mean ΔViSQOL | ViSQOL up targets | mean ΔZimtohrli | Zim up targets |
|---|---|---:|---:|---:|---:|
| sqam16 | sqam-08 | -0.00205 | 1/5 | -0.0033 | 1/5 |
| sqam16 | sqam-10 | -0.00053 | 2/5 | -0.0023 | 1/5 |
| sqam16 | sqam-27 | -0.00401 | 1/5 | -0.0286 | 1/5 |
| sqam16 | sqam-28 | +0.00246 | 2/5 | +0.0310 | 1/5 |
| sqam16 | sqam-31 | -0.00263 | 2/5 | -0.0104 | 0/5 |
| sqam16 | sqam-35 | -0.00199 | 2/5 | -0.0052 | 0/5 |
| sqam16 | sqam-39 | -0.00591 | 1/5 | -0.0146 | 0/5 |
| sqam16 | sqam-40 | -0.00137 | 0/5 | -0.0041 | 1/5 |
| sqam16 | sqam-41 | -0.00551 | 0/5 | -0.0164 | 0/5 |
| sqam16 | sqam-44 | -0.00278 | 1/5 | -0.0015 | 2/5 |
| sqam16 | sqam-48 | -0.00404 | 1/5 | -0.0068 | 0/5 |
| sqam16 | sqam-61 | -0.00296 | 1/5 | -0.0056 | 1/5 |
| sqam16 | sqam-63 | -0.00451 | 1/5 | -0.0035 | 1/5 |
| sqam16 | sqam-65 | +0.00093 | 2/5 | -0.0032 | 1/5 |
| sqam16 | sqam-67 | -0.00503 | 1/5 | -0.0011 | 2/5 |
| sqam16 | sqam-69 | -0.00224 | 2/5 | -0.0071 | 0/5 |
| fixtures4 | fixture-m7-music | -0.00167 | 0/5 | -0.0059 | 0/5 |
| fixtures4 | fixture-m7-speech-clean | -0.00196 | 1/5 | -0.0021 | 0/5 |
| fixtures4 | fixture-m7-speech-pauses | -0.00070 | 0/5 | -0.0016 | 0/5 |
| fixtures4 | fixture-m8-music-eroica | -0.00100 | 2/5 | -0.0123 | 0/5 |

### VBR existing profiles: B output byte-identical to original naive-B study; quality deltas reused

| Dataset | Profile | n | Δkbps% median [min,max] | ΔViSQOL median [min,max] | ViSQOL up/down/tie | ΔZim median [min,max] | Zim up/down/tie |
|---|---|---:|---|---|---|---|---|
| sqam16 | VBR-2 | 16 | +17.67 [+12.18, +35.30] | +0.00443 [-0.00525, +0.02247] | 13/3/0 | +0.0393 [+0.0050, +0.0691] | 16/0/0 |
| sqam16 | VBR-5 | 16 | +8.64 [+6.10, +24.46] | +0.00027 [-0.00266, +0.00176] | 10/6/0 | +0.0050 [+0.0014, +0.0202] | 16/0/0 |
| sqam16 | VBR-6 | 16 | +8.52 [+6.14, +24.71] | +0.00024 [-0.00332, +0.00317] | 10/6/0 | +0.0048 [+0.0013, +0.0197] | 16/0/0 |
| sqam16 | VBR-7 | 16 | +7.98 [+5.27, +21.41] | -0.00020 [-0.00355, +0.00291] | 7/9/0 | +0.0019 [+0.0004, +0.0092] | 16/0/0 |
| fixtures4 | VBR-2 | 4 | +18.00 [+8.35, +20.34] | +0.00795 [-0.00001, +0.01209] | 3/1/0 | +0.0146 [+0.0118, +0.0564] | 4/0/0 |
| fixtures4 | VBR-5 | 4 | +11.23 [+6.16, +14.82] | -0.00028 [-0.00208, +0.00266] | 2/2/0 | +0.0016 [+0.0006, +0.0107] | 4/0/0 |
| fixtures4 | VBR-6 | 4 | +11.41 [+6.20, +15.67] | +0.00070 [-0.00196, +0.00113] | 3/1/0 | +0.0015 [+0.0007, +0.0103] | 4/0/0 |
| fixtures4 | VBR-7 | 4 | +9.50 [+5.22, +14.32] | +0.00024 [-0.00057, +0.00437] | 3/1/0 | +0.0008 [+0.0003, +0.0019] | 4/0/0 |

### Secondary check: B score at its bitrate vs interpolated base VBR curve (VBR-2/5/6/7)

| Dataset | Scope | n | ΔViSQOL vs interp base median [min,max] | up/down/tie | ΔZim vs interp base median [min,max] | up/down/tie |
|---|---|---:|---|---|---|---|
| sqam16 | all 4 profiles | 44 | -0.00296 [-0.02062, +0.00578] | 6/38/0 | +0.0008 [-0.0274, +0.0133] | 29/15/0 |
| sqam16 | VBR-2 | 16 | -0.00553 [-0.02062, +0.00578] | 2/14/0 | +0.0039 [-0.0274, +0.0133] | 10/6/0 |
| sqam16 | VBR-5 | 15 | -0.00338 [-0.00755, -0.00023] | 0/15/0 | +0.0006 [-0.0025, +0.0037] | 10/5/0 |
| sqam16 | VBR-6 | 13 | -0.00131 [-0.00736, +0.00084] | 4/9/0 | +0.0008 [-0.0027, +0.0026] | 9/4/0 |
| fixtures4 | all 4 profiles | 9 | -0.00092 [-0.00997, +0.00145] | 4/5/0 | +0.0001 [-0.0130, +0.0049] | 5/4/0 |
| fixtures4 | VBR-2 | 4 | -0.00204 [-0.00997, +0.00145] | 2/2/0 | -0.0037 [-0.0130, +0.0049] | 2/2/0 |
| fixtures4 | VBR-5 | 3 | -0.00315 [-0.00737, -0.00092] | 0/3/0 | -0.0007 [-0.0023, +0.0001] | 1/2/0 |
| fixtures4 | VBR-6 | 2 | +0.00078 [+0.00012, +0.00143] | 2/0/0 | +0.0008 [+0.0004, +0.0013] | 2/0/0 |


---

## 5. Native-float spectrum boundary assessment

**Where it is.** `stream_driver.rs:2443` (short) and `:2458` (long) map the FPE `f64` spectrum into Q31 with `energy::map_spectrum_to_q31_into(spectrum, mdct_scale, &mut spec_q31)`. `energy.rs:436-444` computes `factor = 2^(31 - mdct_scale)` and rounds every line with `.round().clamp(i32::MIN as f64, i32::MAX as f64) as i32`. That mapped `i32` slice is what S4/SCF and the optimal-quantizer search consume; `calc_sfb_dist`/`calc_sfb_quant_energy_and_dist` also return Q31 Ld. The FPE lane is therefore exact-float *inside* the quantizer law but still quantized at the spectrum input boundary.

**How large is the boundary perturbation?** Rounding error is at most 0.5 Q31 LSB = `2^-32` ≈ 2.33e-10 of the full-scale linear spectral coefficient before the `mdct_scale` factor. A scratch analysis probe (`scripts/fu_probe_boundary.py`, `logs/fu-boundary-probe.log`, 200k synthetic samples: gain uniform in [-128,128], magnitude log-uniform 2^-24..1, random signs) compared:

- **Q31 table quantizer vs exact-float forward law on the same Q31 input:** 6.666 % of valid lines differed (12,578 / 188,686; max |Δq| = 17). This is the table/fixed-point granularity Variant B removes.
- **Exact-float law sensitivity to Q31 boundary rounding:** a worst-case ±0.5 LSB perturbation changed the floor of only **0.291 %** of lines (582 / 200,000; random uniform residual 0.072 %, 144/200,000; max |Δq| = 1). Sensitivity is concentrated in tiny lines: 0.61 % in 2^-24..2^-16, 0.21 % in 2^-16..2^-8, 0.07 % in 2^-8..2^-4, 0.04 % in 2^-4..1.

This synthetic probe is not an actual-spectrum measurement, but the gap is large (~20× worst-case, ~90× random-residual): the table's integer-granularity errors are much larger than the boundary's 0.5-LSB perturbation. Together with the matched-bitrate result in §4 (no objective-quality win from B at equal delivered rate), the boundary is **not** the cap that prevented B from winning; removing it would not rescue the matched-bitrate result and would instead be a larger contract rewrite.

**Feasibility if pursued later.** A native-f64 boundary would touch the S3→S4 interface (`map_spectrum_to_q31_into` removal or a parallel f64 path), all quantizer APIs and callers in `scf.rs`/`rate.rs`/`stream_driver.rs` (which pass Q31 `i32` spectra and compare Q31 Ld distortion/energy caches), the Q31-return rounding conventions (`ld_f`/`q31_of_ld_f`), the SIMD quantizer dispatch, and the FPE pin corpus. A bounded scalar-only FPE proof would be ~3–5 engineer-days before SIMD, plus re-validation and pin work; it is not recommended on current evidence.

---

## 6. Checks (Q31 parity, baseline, decode, determinism)

- **Baseline / repository:** `HEAD = d307e71e5beb4c0c06d7d46eaed524b88180e09f`; `git status --short` empty before and after. Source copy `src/base` code/text is identical to `rust/` except the scratch OD-40 corpus test appended to `is_ms.rs`; copies of tracked fixture audio were removed during cleanup (§10).
- **Baseline FPE reproduction:** freshly built baseline binary SHA-256 `6b9a8fc9…ad8f2` produced ADTS byte-identical to the repository prebuilt `rust/target/release/aac-convert` on all four fixtures at VBR-6: 255,079 / 125,211 / 122,754 / 239,990 B (`logs/fu-parity.log`; 4/4).
- **Q31 lane byte-identical:** 72/72 comparisons (4 fixtures × 9 profiles: VBR-2/5/6/7 + CBR-96/128/160/192/256; base vs naive B vs optimized B) are byte-identical (`logs/fu-parity.log`; `PARITY_OK`).
- **Determinism and output equality:** all 540 follow-up encodes (20 tracks × 9 profiles × 3 variants) were run 3 times each: every output byte-identical across reps, all rc=0. Optimized-B VBR outputs equal the original study’s naive-B `encodes-core.json` hashes on all 80/80 streams (base also 80/80); naive B equals optimized B on all 100/100 CBR streams. Because optimized B VBR outputs are byte-identical to the prior study’s naive B, the prior study’s VBR objective scores apply unchanged.
- **Decode/alignment:** all 200 CBR streams (base + optimized B, 5 targets, 20 tracks) passed `ffprobe` as AAC-LC stereo at source rate (44.1 or 48 kHz) and decoded with ffmpeg 9.0.2. Measured 48 kHz lags reproduce the prior study: SQAM 1741/1742, fixtures 1600; residual lag 0 or ±1 except the known `sqam-31` −4096 near-silent-opening case; NCC range recorded in `logs/fu-alignment.log` (0.926–1.000). VBR streams were byte-identical to previously validated streams.
- **Matched-rate verification:** CBR delivered bitrate differs between base and optimized B by a small amount: SQAM16 max |Δkbps| ≤ 0.363 kbps (median Δ% 0.000–0.0002%); fixtures4 max |Δkbps| ≤ 1.200 kbps at CBR-128 (one track; median Δ% ≤ 0.05%). Rates are effectively matched (table in §4).

---

## 7. Risks, complexity, and productionization

- **Cross-platform determinism remains open.** The fast `sqrt` chain and basic f64 arithmetic are deterministic IEEE operations, but the inverse table and `powf` fallback depend on the platform libm for `powf(4/3)`/`powf(0.75)`, and hoisted `exp2` depends on libm too. A production version would need fixed precomputed bit-exact tables/constants or a correctly-rounded implementation and cross-platform differential tests (macOS arm64 vs Linux x86_64/aarch64); the guard threshold would need to be validated for the chosen pow implementation.
- **No SIMD yet.** The optimized scalar kernel is still slower than the Q31 NEON table kernel; see §3 for the remaining gap and concrete SIMD feasibility. NEON/AVX2 exact-f64 paths would need per-lane floor/early-out handling and scalar inverse gathers, plus differential bit-exact tests and target-specific code; estimated 3–5 engineer-days for a production-grade scalar+SIMD exact quantizer.
- **Bitstream/test churn is unavoidable if adopted.** Every FPE output moves at a fixed mode (the FPE pin corpus would need explicit owner-approved re-recording), and the scratch FPE-only thread-local gate / flag mechanism is not a production design.
- **Matched-bitrate quality result must justify the change**; see §4 and §8 recommendation.
- **Native-f64 spectrum boundary is not free to remove:** it is the S3→S4 contract and touches `quantize_spectrum`, `calc_sfb_dist`, `calc_sfb_quant_energy_and_dist`, SCF search call sites, SIMD backends, and Q31 Ld return contracts; it would be a larger rewrite than this follow-up.

---

## 8. Recommendation and effort estimate

**Recommendation: reject production adoption of optimized Variant B; close the Variant B quality inquiry and keep current `main` (OD-40 hybrid SCF + Q31 quantizer). Do not proceed to NEON/SIMD or productionization on quality grounds.**

- **Why reject despite the CPU success:** the optimization removes the naive prototype’s CPU blocker (extra CPU over baseline cut from +90.7–160.1 % to +19.0–39.5 % on SQAM16 VBR and +25.8–35.7 % on CBR; byte-identical outputs, deterministic), but the matched-bitrate experiment directly answers the follow-up question negatively: at equal delivered bitrates, optimized B is slightly worse on both ViSQOL and Zimtohrli on pooled SQAM16 and fixtures4, with all five CBR target medians negative. The earlier apparent VBR quality gains were bitrate-confounded (secondary VBR interpolation also shows negative ViSQOL at matched rate and collapses the Zim gain). Exact-float quantizer laws therefore do not buy a quality-per-bit improvement over the current hybrid; adding +19–40 % CPU for a small matched-rate regression is not justified.
- **Variant B effort estimate:** the bounded scalar optimization was ~80 net lines in scratch (`quant_f64.rs` 141 → 223 lines) and is done. If the owner separately wants an exact-float quantizer as an engineering/code-modernization goal independent of quality, the next bounded step would be a NEON/AVX2 exact-f64 kernel prototype (**1–2 engineer-days**; scalar + SIMD production paths, cross-platform libm determinism, differential tests and owner-approved FPE pin re-records: **3–5 engineer-days**). Native-f64 spectrum-boundary removal would be an additional **3–5 engineer-days** scalar (more with SIMD) and is not warranted: the boundary is not the limiting factor.
- **Next bounded experiment:** none recommended for B. Archive `patches/variant-b-opt-quant-f64.patch` and the study evidence; revisit only under a new explicit owner decision with a quality hypothesis that matched-bitrate testing can satisfy.
- **Repository action:** none. No pins were re-recorded, no tests/docs/production files changed, no commits/pushes. All study artifacts remain scratch-only and report-only (not listening, not owner acceptance, not implementation authorization).

---

## 9. Limitations

- Objective metrics only (ViSQOL v3, Zimtohrli, delivered bitrate, process CPU); **no listening test** was performed.
- Matched-bitrate work uses five FPE CBR targets (96/128/160/192/256 kbps) on SQAM16 + the four repository fixtures; VBR curves use the prior study’s VBR-2/5/6/7 points and linear interpolation in log-bitrate as a secondary check.
- Single host/platform: macOS arm64, Rust 1.99.1, ffmpeg/ffprobe 9.0.2, `jonashaag/visqol:v3`, pyohrli 0.2.1. CPU values are process user+sys time on this host under a quiet single-process encode loop.
- Optimized B still quantizes the Q31 spectrum image; native-f64 boundary is not implemented.
- All conclusions are report-only working evidence; they do not accept any increment, close any gate, change any default, or authorize implementation.

---

## 10. Artifacts

All retained follow-up artifacts are under:

`/private/var/folders/6h/83xm7ljx4sz5njxdhkjsq53h0000gn/T/opencode/float-quant-study/`

### 10.1 Cleanup record

- before: audio files=794
- after: audio files=0
- /private/var/folders/6h/83xm7ljx4sz5njxdhkjsq53h0000gn/T/opencode/float-quant-study/work/manifest.json
- /private/var/folders/6h/83xm7ljx4sz5njxdhkjsq53h0000gn/T/opencode/float-quant-study/work/probe_pow_acc
- Derived audio in the scratch tree (follow-up CBR encodes, aligned/decoded WAVs, long profiling WAV, smoke WAV/adts, plus copies of tracked repository fixture audio under `src/`) was deleted after scoring; original held-out sources outside the study directory were untouched. Bulky `target-*` build trees were removed; `src/` code copies, `patches/`, `logs/`, `scripts/`, `work/manifest.json`, `REPORT.md`, and `REPORT-B-FOLLOWUP.md` are retained.
- Repository `/Users/jeroen/Documents/Code/ferrite` remained untouched: `HEAD = d307e71e5beb4c0c06d7d46eaed524b88180e09f`, `git status --short` empty. No pins, tests, defaults, commits, pushes, or production files were changed.

### 10.2 Key evidence files

| Artifact (relative to study root) | Size (B) | SHA-256 |
|---|---:|---|
| `logs/fu-encodes.json` | 560256 | `2f01a791fdeeecddfe05b86fbe05aab41529917a954ebee328ed19094c631302` |
| `logs/fu-alignment.json` | 223090 | `a4afec73421026da26e06680d053ecd0bb8dbb43ca28fad01aecd515cc10b401` |
| `logs/fu-zimtohrli.json` | 55569 | `d092ca5c7dd607fa63afc37efd80698a512408ab5a4bdca9f7d51f108acee383` |
| `logs/fu-visqol.json` | 28239 | `15fd0b5ed480591cc2701741025bf2bb09ba87fd263531d731bc73df80f9f736` |
| `logs/fu-visqol-ceiling.json` | 1360 | `944dd530aa14b089a9b246eaf1f84afcc5b2fd118252235474971ce28ca5cd96` |
| `logs/fu-visqol-main-results-combined.csv` | 8505 | `dbee3e775e1e6c0ac7dbca6f88d643208419643a42332d0ed835aaef7e349d56` |
| `logs/fu-cbr-paired-deltas.csv` | 24549 | `d1c8a2eae329cb0a5a59c6c8689f4ed44b88cc14ab1b583e4b98853bd29aa137` |
| `logs/fu-summary.json` | 108835 | `356a2c04cb6330305159bad14e8127be7f80c0dcc90c34b1b4df0c94d893fb51` |
| `logs/fu-parity.log` | 6155 | `b57cf3ba317cc1dba3965178c9348ff2f6ca1ce76729b610872bfb1eb0fa1a70` |
| `logs/fu-parity.json` | 227 | `babbfc28212f28a0231d7027bfb9fa89b798f1539346e44993c2e34b9e5d4450` |
| `logs/fu-profile-summary.txt` | 1745 | `481a569091d17aecd9d7a2e1b53d861d1772c36a23ed94455da2feb5ad956f42` |
| `logs/fu-pow-accuracy.log` | 356 | `aa77bd4c9ec644020f4f90836fc277bb611781234e528a0d1a39926caa264a51` |
| `logs/fu-boundary-probe.log` | 502 | `9906441b7006a067d8372858614b2b37ba12c7ec4aeff892bb4f5a7e12e3440e` |
| `logs/fu-microbench.log` | 270 | `a2185070b91f6dc52e12d4ba86cc2afc363078e77e6e2e8d28745c5d29e628cd` |
| `logs/fu-visqol-run.log` | 887 | `6d820ab9be0f8f66601ebcbef6b77f1339a2ae7510272cc3be8095895d5d3b4b` |
| `logs/fu-encode.log` | 1297 | `a29898017b33d37a57d9837414727cec5f14fac85591039a4c05454555e9f78f` |
| `logs/fu-align-run.log` | 3874 | `f9021aad3052d97b673202f805d5331bd86f70c10c608fe8d06b9ccae762d691` |
| `logs/fu-zim-run.log` | 811 | `881cec3b61458a0804cab9f910cc788957bc17ca51a3aa0d985d95d1db5f83e8` |
| `logs/fu-env.log` | 1064 | `76bef88e7f1342f3c0090b9f9146c8fa751b88f43863b7d35610d7007d60dac7` |
| `logs/fu-cleanup.log` | 251 | `337f88342e5536282867a75b398e1daef04eed7827c4876676e33c32da363e81` |
| `work/manifest.json` | 10755 | `e810d0981791931b7eb64929742713230c879fab1706fe0826c4cb66acbddea0` |

Additionally retained per-batch ViSQOL logs/results: `logs/fu-visqol-batch{0..7}.log`, `logs/fu-visqol-batch{0..7}-results.csv`; sample profiles: `logs/fu-sample-base.txt`, `logs/fu-sample-b.txt`, `logs/fu-sample-b-opt.txt`; build logs: `logs/fu-build-base.log`, `fu-build-b.log`, `fu-build-b-opt.log`.

### 10.3 Scripts and patches

| Artifact (relative to study root) | Size (B) | SHA-256 |
|---|---:|---|
| `patches/variant-a-scf.patch` | 1358 | `29f8db56bd2169471c312beb6ff9b1df4f8ff463f6b0ecb6875eed9001f24725` |
| `patches/variant-b-gates.patch` | 4059 | `20f07c0132276e821a2c0776cb9b9fb47952e4d628816b7abc306cb7f9c56829` |
| `patches/variant-b-opt-quant-f64.patch` | 8871 | `15c3d5163aab5614e766351de2720c5f02d475fea674211eff611df67d0a41f6` |
| `patches/variant-b-quant-f64.patch` | 4529 | `1b83b46ed19a0e2d16df7c33779a43d187d22f38022a8b7f7b664efea369eef6` |
| `patches/variant-c-gates.patch` | 5232 | `3d8fa018e9d668587ad5ee5f5dc038bf37d2026f6fe151d3077dc9d1891e9666` |
| `scripts/analyze.py` | 6510 | `1f526ea6a0ace59476ceb9d75a2989a790f5352637ddbcf7f986e289efce7563` |
| `scripts/analyze_od40.py` | 2673 | `ee45716cbff2f0d9ddc0b9d3742890e64f2ee8761fe2fe15e866c57ce01106f8` |
| `scripts/build_manifest.py` | 2530 | `54a7f1d9ce560d2fcef1aa2ae6bb3933df42811195d01ca383d858ea118c5d9c` |
| `scripts/cleanup_audio.sh` | 1331 | `d086804c92ad16239587a100272cdde507f0d7161d5a00fc6952595e902222f5` |
| `scripts/decode_align.py` | 6281 | `dacaae705a69f7211e781910908824a10d4a00a471b22e8d1b510f63020de8c0` |
| `scripts/encode_matrix.py` | 5697 | `6edc5539fc1bdae24009dcd7dfcf5d42bb4fa3573ad772599fed44f76cb51a22` |
| `scripts/fu_align.py` | 7189 | `c588049d74d18c296757a29911a1b4a9b22c422f170535d7c1aa749eceebb2f9` |
| `scripts/fu_analyze.py` | 15113 | `23077fcb62c2205fd12c2a49076907c52a115e09e6e03bf7a2e0dbb65e0ae1a8` |
| `scripts/fu_checks.sh` | 3482 | `ee8f50596a8386f13301002ae921d81e3bd7206ea2eae9c12c652aebc877e336` |
| `scripts/fu_encode.py` | 5843 | `2f14f80573b2e4a2856ce17dcce624f4a0b668a3bb062d1156286b0766266765` |
| `scripts/fu_microbench.rs` | 3692 | `0d0052690b90c5accdfdf0b75ec61667b28bded8dbc992f3a6a0658b09f9f046` |
| `scripts/fu_probe_boundary.py` | 4245 | `7c5c5989ac8f3b9c6ae868efb2c577d6e9582360c0ee23a738305475a19806d7` |
| `scripts/fu_profile_summary.py` | 2434 | `2f772c2ab258e8ec5ee2aefc030cf46e9f5e6fde03d5f7955af292e29bed7a35` |
| `scripts/fu_render_artifacts.py` | 4950 | `9c1ef324c8927b3dd87178306cfbbc81191c64b51dbc98aa212cc591aa3bbebf` |
| `scripts/fu_render_results.py` | 5125 | `804e2154c3160e57afcf2a92c6f0c0e6af3c55f8c9241a7bee048ae5bc3cb4a9` |
| `scripts/fu_score_visqol.py` | 6974 | `e1e2357e692bd1dadc298415e365b98d76d8be3786cdd911cacf5e6e5852dc37` |
| `scripts/fu_score_zim.py` | 2433 | `45d98b42009e9601c0b606a0a272fa0344ce7b2bffbb1ee31e5129e95e57603b` |
| `scripts/probe_pow_acc.rs` | 2932 | `47dc94c7c1758af0dc131aa863f2d74b908107ff6c8048752adc1aaab9265ad8` |
| `scripts/probe_quant_formula.py` | 2863 | `f5fda7ea9867f8c909be26a76816dcaf2f35aa50d63ab1cf67d14d38b1f7ae7c` |
| `scripts/render_artifacts.py` | 4587 | `fad36f8317726c8ab3e268259c99ce7e2c50aa58129c37309d6230c2d3346170` |
| `scripts/render_results.py` | 9447 | `b18b5cfeb9c3054bddeebdf23af82968063f9d555657f8060a814c5759ca767d` |
| `scripts/score_visqol.py` | 6976 | `52e90ba3e2cd701bd88799de114250b701bcec4fea4646c34b3c720286997a1a` |
| `scripts/score_zim.py` | 2333 | `481d7948ab8133eca5808e2f43bd103b3858cfe0e667991ca1fd278134cdb90b` |
| `scripts/verify_parity.sh` | 2524 | `9caecc8337df13b462a8a2a726798935c10e4d8da318b5185c9af8a7a46cc302` |

### 10.4 Reproduction sketch (from `main @ d307e71`)

1. Scratch source copies: start from the `REPORT.md` study (`src/base`, `src/variant-b`) and append the scratch-only OD-40 test; apply `patches/variant-b-opt-quant-f64.patch` to `src/variant-b-opt/src/aac_enc/quant_f64.rs` (relative to the naive Variant B file). Build `target-base`, `target-b`, `target-b-opt` with fresh per-variant `CARGO_TARGET_DIR` and `cargo build --locked --release -p aac-convert`.
2. Encode matrix: `python3 scripts/fu_encode.py --name fu-encodes` (20 tracks × 9 profiles × base/b/bopt × 3 reps, CPU via `RUSAGE_CHILDREN`, sequential on a quiet host).
3. CBR alignment: `venv/bin/python scripts/fu_align.py --encodes fu-encodes.json --variants base,bopt --profiles cbr96,cbr128,cbr160,cbr192,cbr256 --out-json fu-alignment.json --out-log fu-alignment.log --dir fu-aligned`; then `venv/bin/python scripts/fu_score_zim.py --alignment fu-alignment.json --name fu-zimtohrli`, `python3 scripts/fu_score_visqol.py --alignment fu-alignment.json --batches 8 --workers 8 --name fu-visqol`.
4. Checks/probes: `bash scripts/fu_checks.sh`; `rustc -O scripts/probe_pow_acc.rs -o work/fu-probe_pow_acc && work/fu-probe_pow_acc > logs/fu-pow-accuracy.log`; `python3 scripts/fu_probe_boundary.py > logs/fu-boundary-probe.log`; `rustc -O scripts/fu_microbench.rs -o work/fu-microbench && work/fu-microbench > logs/fu-microbench.log`; sample profiles on the long repeated track with `/usr/bin/sample <pid> 1`.
5. Analyze/render: `python3 scripts/fu_analyze.py` (writes `fu-cbr-paired-deltas.csv`, `fu-summary.json`) then `python3 scripts/fu_render_results.py`; `bash scripts/cleanup_audio.sh` after scoring.
