# Exact-float scalefactor / quantizer study — FPE P1 item 2

**Status: SCRATCH-ONLY, REPORT-ONLY, OBJECTIVE EVIDENCE — NOT LISTENING, NOT OWNER ACCEPTANCE, NOT AN IMPLEMENTATION AUTHORIZATION.**  
**Date:** 2026-12-19  
**Baseline:** `main @ d307e71e5beb4c0c06d7d46eaed524b88180e09f` (Ferrite 2.0.1), clean.  
**Scope:** owner-approved P1 item 2 from `docs/ferrite-critical-review-2026-12-17.md` (“Float engine keeps fixed-point limits”), performed only in scratch copies. No repository files, commits, pins, code, or tests were changed. All prototype sources, logs, metrics, CSVs/JSON, scripts, and patches are under:

`/private/var/folders/6h/83xm7ljx4sz5njxdhkjsq53h0000gn/T/opencode/float-quant-study/`

All audio in the scratch tree (derived study audio plus copies of tracked repository test-fixture audio under `src/`) has been deleted after scoring; the repository working tree remains untouched and clean.

---

## 1. Executive summary

- **Where fixed-point granularity still lives on the FPE path.** The FPE value arithmetic is native `f64` through S1/S2/PE/SCF, but three OD-40 hybrid levers remain in `scf.rs` (`calcSfbRelevantLines` width/inverse-Ld table, `minSfMaxQuant` peak-Ld table, and `>>` truncation at the Q31 view), and the shared S3/S4/S6 quantizer (`quant.rs` + NEON/AVX2 kernels) remains table-based Q31 on both engines. The FPE frontend also still images its continuous spectrum to Q31 at `map_spectrum_to_q31_into` for the quantizer contract.
- **Variant A (exact-float SCF laws).** Removing the three OD-40 hybrid levers is a small, feasible change (`scf.rs` f64 impl only). On current `main` it lowers delivered bitrate on every SQAM16 track/profile tested: median **−4.40 %** (VBR-2), **−2.67 %** (VBR-5), **−2.65 %** (VBR-6), **−2.30 %** (VBR-7); Zimtohrli MOS falls on 63/64 cells and ViSQOL MOS-LQO medians are negative at all four profiles (SQAM16 median **−0.00114 / −0.00046 / −0.00049 / −0.00044**; 11/16 tracks down at each profile; fixtures4 negative at all profiles, 4/4 down at VBR-6 and VBR-7). On the current 15-material OD-40 decision corpus it moves total FPE bytes **−2.08 %** (31 072 vs 31 733 B), with 2/15 materials in ±1 % and 10/15 in ±3 %. **It does not reproduce the historical OD-40 −13.36 % collapse on current `main`** (the historical baseline 28 950 B was measured on an earlier code/config state; current baseline is 31 733 B after later FPE/perceptual-default changes), but it does leave the current output band and moves every FPE stream while lowering objective quality.
- **Variant B (exact-float quantizer laws on the existing Q31 spectrum contract).** A bounded, working prototype is feasible without changing the Q31 spectrum/bitstream contract or touching the Q31 lane: forward exact law `floor(|s|^(3/4)·2^(−3QSS/16) + K/32768)`, inverse exact law `sign(q)·|q|^(4/3)·2^(QSS/4+30)`, exact float distortion/energy accumulation, and exact final `quantize_spectrum` for FPE only. On SQAM16 it raises delivered bitrate: median **+17.67 %** (VBR-2), **+8.64 %** (VBR-5), **+8.52 %** (VBR-6), **+7.98 %** (VBR-7), and raises Zimtohrli MOS on every SQAM16 cell (median **+0.0393**, **+0.0050**, **+0.0048**, **+0.0019**). ViSQOL improves clearly only at VBR-2 (SQAM16 median **+0.00443**, 13/16 up; fixtures **+0.00795**, 3/4 up); at VBR-5/6/7 its medians are **+0.00027 / +0.00024 / −0.00020** (10/16, 10/16, 7/16 up; ranges straddle zero) and fixtures4 are mixed. The cost is large: naive `powf` prototype encode CPU time rises **+92.6 %**, **+136.2 %**, **+140.3 %**, **+157.5 %** median; it has no SIMD implementation and is measured on the Q31 spectrum image (not a native-float spectrum rewrite).
- **Variant C (A+B).** Combined bitrate is **+13.60 %**, **+5.52 %**, **+5.46 %**, **+5.32 %** median at VBR-2/5/6/7; Zimtohrli MOS improves on 63/64 SQAM16 cells; ViSQOL is positive at VBR-2 (**+0.00206**, 11/16 up) and VBR-5 (**+0.00041**, 10/16 up) but mixed/negative at VBR-6 (**−0.00007**, 9/16 down) and VBR-7 (**−0.00063**, 9/16 down), with fixtures4 mixed. CPU rises similarly to B (**+87.1 %**, **+134.4 %**, **+134.9 %**, **+154.8 %**).
- **Q31 parity / safety.** All 48 Q31 fixture×VBR comparisons (4 fixtures × VBR-2/5/6/7 × A/B/C) and Q31 CBR-192 comparisons are byte-identical to baseline; Q31 corpus byte counts are identical in the OD-40 corpus probe; baseline FPE reproduces the tracked `main` source tree and matches the repository prebuilt binary’s ADTS outputs on all four fixtures. All 320 core encodes were repeated three times with byte-identical output and all decoded/validated as AAC-LC stereo.
- **Recommendation:** **do not adopt A, B, or C as a production change on this evidence.** Keep the current OD-40 hybrid SCF and Q31 quantizer. A fails the faithfulness band on current output and lowers both objective quality metrics; B/C trade a significant bitrate and CPU increase for objective gains that are mostly confined to Zimtohrli or the low-bitrate VBR-2 ViSQOL score and are mixed at VBR-5–7, with no matched-bitrate evidence, SIMD/portability analysis, or listening validation. See §7 for bounded next steps and effort estimates.

---

## 2. Discovery and code map

Read before work, in order:

1. `docs/fpe/INDEX.md` (authority/provenance rules; OD-40 entry).
2. `docs/fpe/STATUS.md` (current state and P2.5b/OD-40 history).
3. `docs/fpe/assessment/Phase2-OD40-float-scf-pin-rerecord-2026-12-16.md` (five-bit A/B probe and chosen three-lever hybrid; exact-law mask 0 was **−13.36 %**, hybrid mask 19 was **+0.01 %** on the then corpus).
4. `docs/fpe/adr/0005-representation-lane-retention.md` (decision 1: quantizer keeps Q31 spectrum + `mdctScale`; Stage-2 addendum records the OD-40 retention at integer-valued SCN sites).
5. `docs/ferrite-critical-review-2026-12-17.md`, P1 item “Float engine keeps fixed-point limits” (`quant.rs:302-335`, `scf.rs:654-667`; run a proper exact-float comparison with listening/decoder-backed metrics).

### 2.1 Location of the remaining granularity

| Area | Current `main` location | What is still fixed-point / Q31 |
|---|---|---|
| SCF lane scalar | `rust/src/aac_enc/scf.rs:629-800` (`ScfLd` for `i32`/`f64`) | Q31 lane is exact integer reference. FPE `f64` lane is mostly native float, but `shr` (`:758-760`) truncates at the Q31 view; default `table_ld_of_q31` (`:660-662`) and `table_inv_ld_shr` (`:665-667`) use `q31::calc_ld_data`/`calc_inv_ld_data`. The existing `ld_of_q31` f64 hook is unused in production and decodes a Q31 Ld rather than computing a log. |
| `calcSfbRelevantLines` | `rust/src/aac_enc/scf.rs:849-873` | `width_ld = L::table_ld_of_q31(wide)` (`:868`); line count = `accu.table_inv_ld_shr(1).to_plain_count()` (`:871`). Both are OD-40 hybrid table levers on the FPE lane. |
| `minSfMaxQuant` floor | `rust/src/aac_enc/scf.rs:2431-2475` | `tmp_ld = L::table_ld_of_q31(peak)` (`:2464`), followed by `((C1_CONST + tmp_ld) >> 23) + 1` with `floor_guard` always true on f64. The table grain is amplified ×256 into the scf floor. |
| Other SCF Ld arithmetic | `rust/src/aac_enc/scf.rs:639-800` and call sites `:1336`, `:1783`, `:2001-2002` | `f64` `inv_ld_shr`, `mul_const`, `mul` are exact float (OD-40 refuted the `invLd >> DIST_SHIFT` table hypothesis; forcing the table there was identical on all 15 materials). `to_q31` rounds only at Q31-return gates. |
| FPE value stages | `rust/src/aac_enc/fpe/orchestrate.rs`, `energy.rs`, `thresholds.rs`, plus `pe_f64.rs`, `threshold_vbr_f64.rs` | Native `f64` value lane. One known PE exception remains in `pe_f64.rs:155` (`prepare_sfb_pe_f64` uses `CalcInvLdData` table because its output is a plain line count; OD-39 ruling 1). This was not altered by this study. |
| Float→Q31 spectrum boundary | `rust/src/aac_enc/stream_driver.rs:2443`, `:2458`; `rust/src/aac_enc/energy.rs:436-450` (`map_spectrum_to_q31_into`) | FPE spectrum is rounded to Q31 at the single `mdctScale` boundary before S4/quantizer. This is the Stage-1/Phase-2 contract; B intentionally kept it. |
| Quantizer forward | `rust/src/aac_enc/quant.rs:263-335` (`quantize_line`, `quantize_line_body`) | `QUANT_TABLE_Q` (2^(q/4)/2), `fixmuldiv2_ds`, 512-entry `MTAB_3_4` (x^0.75 Q15), `QUANT_TABLE_E`, dead-zone `QUANT_K0/K1`, `>>15` truncation; AMR64 `fmult`/`fixmuldiv2` semantics. |
| Quantizer inverse | `rust/src/aac_enc/quant.rs:337-381` (`inv_quantize_line`) | `MTAB_4_3` (x^4/3 Q31), `SPEC_EXP_MANT`/`SPEC_EXP_SHIFT`, Q31 `fmult`; returns half-spectrum Q31 units. |
| Quantizer entry points | `rust/src/aac_enc/quant.rs:396-489` (`quantize_spectrum`), `:508-516` (`accumulate_dist`), `:518-629` (`calc_sfb_dist`), `:699-793` (`calc_sfb_quant_energy_and_dist`) | All consume Q31 `i32` spectra and return Q31 Ld (`log2/64`) distortion/energy. `quantize_spectrum` is called from `rate.rs:2491` (gain retry fresh pass) and `rate.rs:3513` (test/convenience path); S4 search calls `calc_sfb_dist` / quantized-line APIs; `seed_quant` seeds QC pass 0. |
| SIMD quantizer | `rust/src/aac_enc/quant_neon.rs`, `quant_avx2.rs` (selected in `quant.rs`) | Bit-identical table/fixed-point SIMD mirrors; any production exact-float quantizer needs equivalent deterministic vector paths or scalar fallback policy. |

### 2.2 What the code map implies

- Variant A is a narrow change to the `ScfLd for f64` methods (or equivalent exact helpers): no layout, API, or Q31 changes are needed.
- Variant B cannot call the existing `f64` `ScfLd` methods alone because `calc_sfb_dist`/`quantize_spectrum` still speak Q31 and return Q31 Ld. A bounded prototype can still keep the Q31 spectrum/scf/bitstream contract and replace only the quantizer math for the FPE arm, with a thread-local FPE flag; productionizing it would require removing/changing the flag, vectorizing or budgeting scalar exact math, and handling cross-platform `f64` determinism.

---

## 3. Prototype variants (scratch only)

Base source copy `src/base` was created as an exact copy of `rust/` at `d307e71` (plus a scratch-only test appended to `is_ms.rs`, not part of the shipped code). Variants are separate copies; patches are in `patches/`. Copied test-fixture audio files were removed from all `src/` copies during final cleanup (§9.1); code and text files are otherwise retained.

| Variant | Source changes vs current `main` FPE | Q31 lane / other paths |
|---|---|---|
| **A** exact SCF laws | `scf.rs` f64 impl: `shr` becomes exact division by `2^k`; override `table_ld_of_q31` with exact `ld_f(q31_input/2^31)`; override `table_inv_ld_shr` with exact `inv_ld_f(self)/2^k` (i.e. remove all three OD-40 hybrid levers). | Q31 `i32` impl unchanged; quantizer/boundary untouched. |
| **B** exact quantizer laws | New `quant_f64.rs` (~160 lines): exact forward `floor(|spec/2^31|^(3/4)·2^(−3QSS/16) + K/32768)`, exact inverse `sign(q)·|q|^(4/3)·2^(QSS/4+30)`, `calc_sfb_dist`/`energy` via `Σdiff²/2^29` and `Σinv²/2^31` with `ld_f`, exact `quantize_spectrum`/`quantize_sfb_lines_into`; FPE-only thread-local gate set by `frame_s4_stage`/`frame_qc_stage` in `stream_driver.rs`. | Q31 lane flag false = original code path unchanged; `spec` remains Q31 image; Q31 `calc_sfb_dist_scalar` etc. untouched. Native-float spectrum quantizer (removing `map_spectrum_to_q31_into`) is **not** included; that is a larger contract change. |
| **C** A+B | Both patches applied. | Same Q31 guarantees. |

Exact forward/inverse formulas were checked against the Q31 tables in Python (`scripts/probe_quant_formula.py`): differences are small quantizer-step table effects (e.g. ≤1 LSB on typical valid bands; up to table-grain scale at extreme high q/gain), which is the intended comparison. The FPE-only flag is a scratch experimental mechanism, not a production design.

---

## 4. Measurement method

- **Corpus:** 16 local held-out SQAM excerpts at 44.1 kHz stereo (`sqam16`, durations 20–57 s, sources kept outside the repo and outside this study) plus the 4 repository 48 kHz fixtures (`m7-music-stereo-48k.wav`, `m7-speech-clean-stereo-48k.wav`, `m7-speech-pauses-stereo-48k.wav`, `m8-music-eroica-stereo-48k.wav`; 10 s each). Manifest + source SHA-256s: `work/manifest.json`.
- **Profiles:** FPE VBR-2, VBR-5, VBR-6, VBR-7; native sample rate (`--resample off`), ADTS output, `--engine fpe`. Variants: base, A, B, C.
- **Encode timing / determinism:** each of the 320 core encodes was run 3 times sequentially to fresh outputs; process CPU time (`resource.getrusage(RUSAGE_CHILDREN)` user+sys delta) and wall time recorded; all three output SHA-256s required identical; summary line parsed for bytes/frames/profile/encoder. Encoding used the release binaries in `target-{base,a,b,c}/release/aac-convert`.
- **Decode and alignment:** every encode was probed with `ffprobe` (AAC-LC, source rate 44.1/48 kHz, stereo) and decoded with `ffmpeg` 9.0.2 to 48 kHz s16 stereo; measured full-track lag via normalized cross-correlation (±8192 samples) against a 48 kHz resampled reference; trimmed/padded to reference length; residual ±4096-sample search on first 2 s recorded. Lags: SQAM `1741/1742` samples at 48 kHz (expected 44.1 kHz codec delay mapped); fixtures `1600`. Residual lag 0 on 265/320 streams, +1 on 39, and −4096 on all 16 `sqam-31` streams (near-silent excerpt opening; prior protocol notes this residual check is meaningless for that track).
- **Metrics:** delivered kbps = ADTS file bytes × 8 / duration / 1000; **ViSQOL** v3 pinned Docker `jonashaag/visqol:v3` (`sha256:693652aa…`, conformance 300, audio mode, SVR model; identical-pair ceiling check); **Zimtohrli** via scratch venv `pyohrli 0.2.1` (`mos_from_zimtohrli`, per-channel distances averaged); encode CPU time. All scores are aligned-pair objective metrics, not listening.
- **OD-40 decision corpus:** a scratch-only test appended to `src/aac_enc/fpe/tests/is_ms.rs` in each source copy runs the pinned 15-material `materials()` corpus through `R21BHarness` (production `StreamEncoder` VBR-5 FPE and Q31 lanes) and prints per-material ADTS bytes and the Q31 control lengths; no assertions/pins were edited. Each variant was built with a fresh target directory after discovering that a shared Cargo target directory reused the base test binary; only fresh logs are used here.
- **Q31 / baseline verification:** `scripts/verify_parity.sh`; all Q31 fixture encodes compared byte-for-byte; baseline FPE ADTS outputs compared to repository prebuilt binary on the four fixtures; source copy compared with `rust/` at measurement time (only the scratch test file differed from `main` in code/text; fixture audio copies were removed in final cleanup).

---

## 5. Results

### 5.1 Baseline, Q31, and determinism checks

- Baseline source copy equalled `main @ d307e71` `rust/` at measurement time (only difference in code/text: appended scratch-only OD-40 corpus test in `src/base/.../is_ms.rs`, not part of the release binary; copied fixture audio was removed in final cleanup, §9.1).
- Baseline FPE release binary 2.0.1 (ADTS, VBR-6) produces byte-identical output to the repository prebuilt `rust/target/release/aac-convert` 2.0.0 on all 4 fixtures: 255 079 / 125 211 / 122 754 / 239 990 B (see `logs/parity.log`).
- Q31 reference parity: 48/48 fixture × VBR-2/5/6/7 × A/B/C Q31-lane encodes are byte-identical to baseline; Q31 CBR-192 (`m7-music`) is identical for A/B/C; no Q31 corpus lengths moved in the 15-material probe (all q_len values identical; see §5.4).
- Determinism: all 320 core encodes repeated 3 times with identical bytes/hashes; all return code 0; all outputs probed AAC-LC stereo at the source rate.
- Derived audio is private/local scratch only and is deleted after scoring (repository untouched; `git status --short` empty at end).

### 5.2 SQAM16 held-out set (16 tracks, 44.1 kHz stereo; paired deltas vs current FPE baseline)

Delivered kbps, ViSQOL, Zimtohrli and CPU tables below report per-track paired deltas; complete per-track rows for all profiles are in `logs/paired-deltas.csv`, aggregate JSON in `logs/aggregate.json`.

**Delivered bitrate (paired vs base, %) — median [min, max] and direction counts**

| Profile | Variant | n | Δkbps% median [min, max] | lower / higher |
|---|---|---:|---|---|
| VBR-2 | A | 16 | -4.40 [-5.72, -3.69] | 16/16 lower, 0/16 higher |
| VBR-2 | B | 16 | +17.67 [+12.18, +35.30] | 0/16 lower, 16/16 higher |
| VBR-2 | C | 16 | +13.60 [+8.15, +30.63] | 0/16 lower, 16/16 higher |
| VBR-5 | A | 16 | -2.67 [-3.61, -2.24] | 16/16 lower, 0/16 higher |
| VBR-5 | B | 16 | +8.64 [+6.10, +24.46] | 0/16 lower, 16/16 higher |
| VBR-5 | C | 16 | +5.52 [+2.82, +20.65] | 0/16 lower, 16/16 higher |
| VBR-6 | A | 16 | -2.65 [-3.66, -2.26] | 16/16 lower, 0/16 higher |
| VBR-6 | B | 16 | +8.52 [+6.14, +24.71] | 0/16 lower, 16/16 higher |
| VBR-6 | C | 16 | +5.46 [+2.87, +20.89] | 0/16 lower, 16/16 higher |
| VBR-7 | A | 16 | -2.30 [-3.51, -2.01] | 16/16 lower, 0/16 higher |
| VBR-7 | B | 16 | +7.98 [+5.27, +21.41] | 0/16 lower, 16/16 higher |
| VBR-7 | C | 16 | +5.32 [+2.44, +17.95] | 0/16 lower, 16/16 higher |

**ViSQOL MOS-LQO (paired vs base, Δ points) — median [min, max] and direction counts**

| Profile | Variant | n | ΔViSQOL median [min, max] | up / down |
|---|---|---:|---|---|
| VBR-2 | A | 16 | -0.00114 [-0.00678, +0.00141] | 5/16 up, 11/16 down |
| VBR-2 | B | 16 | +0.00443 [-0.00525, +0.02247] | 13/16 up, 3/16 down |
| VBR-2 | C | 16 | +0.00206 [-0.00646, +0.01465] | 11/16 up, 5/16 down |
| VBR-5 | A | 16 | -0.00046 [-0.00335, +0.00149] | 5/16 up, 11/16 down |
| VBR-5 | B | 16 | +0.00027 [-0.00266, +0.00176] | 10/16 up, 6/16 down |
| VBR-5 | C | 16 | +0.00041 [-0.00520, +0.00302] | 10/16 up, 6/16 down |
| VBR-6 | A | 16 | -0.00049 [-0.00406, +0.00161] | 5/16 up, 11/16 down |
| VBR-6 | B | 16 | +0.00024 [-0.00332, +0.00317] | 10/16 up, 6/16 down |
| VBR-6 | C | 16 | -0.00007 [-0.00510, +0.00203] | 7/16 up, 9/16 down |
| VBR-7 | A | 16 | -0.00044 [-0.00282, +0.00126] | 5/16 up, 11/16 down |
| VBR-7 | B | 16 | -0.00020 [-0.00355, +0.00291] | 7/16 up, 9/16 down |
| VBR-7 | C | 16 | -0.00063 [-0.00379, +0.00260] | 7/16 up, 9/16 down |

**Zimtohrli MOS (paired vs base, Δ points) — median [min, max] and direction counts**

| Profile | Variant | n | ΔZimtohrli median [min, max] | up / down |
|---|---|---:|---|---|
| VBR-2 | A | 16 | -0.0140 [-0.0279, -0.0033] | 0/16 up, 16/16 down |
| VBR-2 | B | 16 | +0.0393 [+0.0050, +0.0691] | 16/16 up, 0/16 down |
| VBR-2 | C | 16 | +0.0276 [-0.0001, +0.0521] | 15/16 up, 1/16 down |
| VBR-5 | A | 16 | -0.0023 [-0.0047, -0.0006] | 0/16 up, 16/16 down |
| VBR-5 | B | 16 | +0.0050 [+0.0014, +0.0202] | 16/16 up, 0/16 down |
| VBR-5 | C | 16 | +0.0032 [+0.0004, +0.0183] | 16/16 up, 0/16 down |
| VBR-6 | A | 16 | -0.0021 [-0.0038, +0.0003] | 1/16 up, 15/16 down |
| VBR-6 | B | 16 | +0.0048 [+0.0013, +0.0197] | 16/16 up, 0/16 down |
| VBR-6 | C | 16 | +0.0032 [+0.0003, +0.0178] | 16/16 up, 0/16 down |
| VBR-7 | A | 16 | -0.0009 [-0.0028, -0.0003] | 0/16 up, 16/16 down |
| VBR-7 | B | 16 | +0.0019 [+0.0004, +0.0092] | 16/16 up, 0/16 down |
| VBR-7 | C | 16 | +0.0011 [+0.0000, +0.0083] | 16/16 up, 0/16 down |

**Encode CPU time (paired vs base, %; process user+sys, median of 3 runs) — median [min, max] and direction counts**

| Profile | Variant | n | ΔCPU% median [min, max] | lower / higher |
|---|---|---:|---|---|
| VBR-2 | A | 16 | -1.1 [-4.9, +11.3] | 13/16 lower, 3/16 higher |
| VBR-2 | B | 16 | +92.6 [+68.6, +108.9] | 0/16 lower, 16/16 higher |
| VBR-2 | C | 16 | +87.1 [+62.4, +104.0] | 0/16 lower, 16/16 higher |
| VBR-5 | A | 16 | -1.5 [-6.9, +25.7] | 14/16 lower, 2/16 higher |
| VBR-5 | B | 16 | +136.2 [+113.5, +192.6] | 0/16 lower, 16/16 higher |
| VBR-5 | C | 16 | +134.4 [+108.6, +153.5] | 0/16 lower, 16/16 higher |
| VBR-6 | A | 16 | -1.7 [-5.5, +1.2] | 13/16 lower, 3/16 higher |
| VBR-6 | B | 16 | +140.3 [+113.8, +153.6] | 0/16 lower, 16/16 higher |
| VBR-6 | C | 16 | +134.9 [+107.5, +151.9] | 0/16 lower, 16/16 higher |
| VBR-7 | A | 16 | -2.0 [-3.3, +14.4] | 14/16 lower, 2/16 higher |
| VBR-7 | B | 16 | +157.5 [+132.2, +181.8] | 0/16 lower, 16/16 higher |
| VBR-7 | C | 16 | +154.8 [+129.4, +182.3] | 0/16 lower, 16/16 higher |

### 5.3 Four repository 48 kHz fixtures (paired deltas vs current FPE baseline)

**Delivered bitrate (paired vs base, %) — median [min, max] and direction counts**

| Profile | Variant | n | Δkbps% median [min, max] | lower / higher |
|---|---|---:|---|---|
| VBR-2 | A | 4 | -3.24 [-4.16, -2.79] | 4/4 lower, 0/4 higher |
| VBR-2 | B | 4 | +18.00 [+8.35, +20.34] | 0/4 lower, 4/4 higher |
| VBR-2 | C | 4 | +13.58 [+4.85, +17.08] | 0/4 lower, 4/4 higher |
| VBR-5 | A | 4 | -2.53 [-2.82, -2.42] | 4/4 lower, 0/4 higher |
| VBR-5 | B | 4 | +11.23 [+6.16, +14.82] | 0/4 lower, 4/4 higher |
| VBR-5 | C | 4 | +8.00 [+2.83, +11.91] | 0/4 lower, 4/4 higher |
| VBR-6 | A | 4 | -2.61 [-2.86, -2.52] | 4/4 lower, 0/4 higher |
| VBR-6 | B | 4 | +11.41 [+6.20, +15.67] | 0/4 lower, 4/4 higher |
| VBR-6 | C | 4 | +8.26 [+2.85, +12.67] | 0/4 lower, 4/4 higher |
| VBR-7 | A | 4 | -2.43 [-2.56, -2.17] | 4/4 lower, 0/4 higher |
| VBR-7 | B | 4 | +9.50 [+5.22, +14.32] | 0/4 lower, 4/4 higher |
| VBR-7 | C | 4 | +6.63 [+2.51, +11.46] | 0/4 lower, 4/4 higher |

**ViSQOL MOS-LQO (paired vs base, Δ points) — median [min, max] and direction counts**

| Profile | Variant | n | ΔViSQOL median [min, max] | up / down |
|---|---|---:|---|---|
| VBR-2 | A | 4 | -0.00029 [-0.00496, +0.00668] | 2/4 up, 2/4 down |
| VBR-2 | B | 4 | +0.00795 [-0.00001, +0.01209] | 3/4 up, 1/4 down |
| VBR-2 | C | 4 | +0.00155 [-0.00184, +0.00659] | 2/4 up, 2/4 down |
| VBR-5 | A | 4 | -0.00035 [-0.00226, +0.00010] | 1/4 up, 3/4 down |
| VBR-5 | B | 4 | -0.00028 [-0.00208, +0.00266] | 2/4 up, 2/4 down |
| VBR-5 | C | 4 | -0.00058 [-0.00195, +0.00130] | 2/4 up, 2/4 down |
| VBR-6 | A | 4 | -0.00083 [-0.00236, -0.00008] | 0/4 up, 4/4 down |
| VBR-6 | B | 4 | +0.00070 [-0.00196, +0.00113] | 3/4 up, 1/4 down |
| VBR-6 | C | 4 | +0.00003 [-0.00292, +0.00057] | 2/4 up, 2/4 down |
| VBR-7 | A | 4 | -0.00107 [-0.00313, -0.00031] | 0/4 up, 4/4 down |
| VBR-7 | B | 4 | +0.00024 [-0.00057, +0.00437] | 3/4 up, 1/4 down |
| VBR-7 | C | 4 | +0.00056 [-0.00089, +0.00323] | 2/4 up, 2/4 down |

**Zimtohrli MOS (paired vs base, Δ points) — median [min, max] and direction counts**

| Profile | Variant | n | ΔZimtohrli median [min, max] | up / down |
|---|---|---:|---|---|
| VBR-2 | A | 4 | -0.0103 [-0.0156, -0.0050] | 0/4 up, 4/4 down |
| VBR-2 | B | 4 | +0.0146 [+0.0118, +0.0564] | 4/4 up, 0/4 down |
| VBR-2 | C | 4 | +0.0074 [+0.0057, +0.0365] | 4/4 up, 0/4 down |
| VBR-5 | A | 4 | -0.0007 [-0.0045, -0.0004] | 0/4 up, 4/4 down |
| VBR-5 | B | 4 | +0.0016 [+0.0006, +0.0107] | 4/4 up, 0/4 down |
| VBR-5 | C | 4 | +0.0006 [-0.0000, +0.0066] | 3/4 up, 1/4 down |
| VBR-6 | A | 4 | -0.0007 [-0.0044, -0.0004] | 0/4 up, 4/4 down |
| VBR-6 | B | 4 | +0.0015 [+0.0007, +0.0103] | 4/4 up, 0/4 down |
| VBR-6 | C | 4 | +0.0006 [+0.0000, +0.0055] | 3/4 up, 0/4 down |
| VBR-7 | A | 4 | -0.0004 [-0.0013, -0.0002] | 0/4 up, 4/4 down |
| VBR-7 | B | 4 | +0.0008 [+0.0003, +0.0019] | 4/4 up, 0/4 down |
| VBR-7 | C | 4 | +0.0003 [+0.0001, +0.0007] | 4/4 up, 0/4 down |

**Encode CPU time (paired vs base, %; process user+sys, median of 3 runs) — median [min, max] and direction counts**

| Profile | Variant | n | ΔCPU% median [min, max] | lower / higher |
|---|---|---:|---|---|
| VBR-2 | A | 4 | +1.1 [-1.7, +3.5] | 1/4 lower, 3/4 higher |
| VBR-2 | B | 4 | +68.5 [+63.4, +77.0] | 0/4 lower, 4/4 higher |
| VBR-2 | C | 4 | +62.0 [+51.9, +72.6] | 0/4 lower, 4/4 higher |
| VBR-5 | A | 4 | -1.0 [-1.7, -0.4] | 4/4 lower, 0/4 higher |
| VBR-5 | B | 4 | +94.2 [+72.5, +121.4] | 0/4 lower, 4/4 higher |
| VBR-5 | C | 4 | +91.9 [+69.3, +117.0] | 0/4 lower, 4/4 higher |
| VBR-6 | A | 4 | -0.1 [-2.0, +0.7] | 2/4 lower, 2/4 higher |
| VBR-6 | B | 4 | +102.5 [+80.0, +123.5] | 0/4 lower, 4/4 higher |
| VBR-6 | C | 4 | +99.1 [+78.6, +137.2] | 0/4 lower, 4/4 higher |
| VBR-7 | A | 4 | -1.0 [-3.3, +0.2] | 3/4 lower, 1/4 higher |
| VBR-7 | B | 4 | +96.7 [+78.4, +158.4] | 0/4 lower, 4/4 higher |
| VBR-7 | C | 4 | +93.5 [+76.9, +155.2] | 0/4 lower, 4/4 higher |

### 5.4 OD-40 15-material decision corpus probe (VBR-5 FPE, current `main` baseline)

Per-material ADTS bytes from the scratch-only corpus test; Q31 column is the Q31 control lane length and was identical across all four variants (all 15 values unchanged).

| Material | sr | frames | base bytes | A bytes (Δ%) | B bytes (Δ%) | C bytes (Δ%) | Q31 bytes (all variants) |
|---|---:|---:|---:|---|---|---|---:|
| sine-stereo | 48000 | 49 | 3212 | 3053 (-4.95%) | 3522 (+9.65%) | 3449 (+7.38%) | 3147 |
| onset-stereo | 48000 | 49 | 2475 | 2416 (-2.38%) | 2694 (+8.85%) | 2651 (+7.11%) | 2359 |
| stepdown-stereo | 48000 | 49 | 2326 | 2224 (-4.39%) | 2492 (+7.14%) | 2439 (+4.86%) | 2236 |
| multitone-stereo | 48000 | 32 | 2312 | 2290 (-0.95%) | 2504 (+8.30%) | 2477 (+7.14%) | 2846 |
| tonal-noise-stereo | 48000 | 26 | 10750 | 10582 (-1.56%) | 11190 (+4.09%) | 10934 (+1.71%) | 10645 |
| quiet-sine-stereo | 48000 | 32 | 2543 | 2492 (-2.01%) | 2622 (+3.11%) | 2574 (+1.22%) | 2709 |
| sine-stereo-44100 | 44100 | 32 | 1697 | 1669 (-1.65%) | 1946 (+14.67%) | 1897 (+11.79%) | 1968 |
| onset-stereo-44100 | 44100 | 32 | 1120 | 1108 (-1.07%) | 1220 (+8.93%) | 1197 (+6.88%) | 1220 |
| silence-stereo | 48000 | 8 | 120 | 120 (+0.00%) | 120 (+0.00%) | 120 (+0.00%) | 120 |
| probe-panned-48k | 48000 | 12 | 726 | 755 (+3.99%) | 845 (+16.39%) | 828 (+14.05%) | 686 |
| probe-outphase-48k | 48000 | 12 | 714 | 691 (-3.22%) | 792 (+10.92%) | 784 (+9.80%) | 672 |
| probe-centred-48k | 48000 | 12 | 681 | 656 (-3.67%) | 797 (+17.03%) | 779 (+14.39%) | 667 |
| probe-narrow-48k | 48000 | 12 | 1303 | 1285 (-1.38%) | 1451 (+11.36%) | 1426 (+9.44%) | 1336 |
| probe-quiet-48k | 48000 | 12 | 1048 | 1035 (-1.24%) | 1109 (+5.82%) | 1091 (+4.10%) | 1060 |
| probe-panned-44100 | 44100 | 12 | 706 | 696 (-1.42%) | 792 (+12.18%) | 768 (+8.78%) | 717 |

| Variant | Corpus bytes | Δ bytes | Δ% | median per-material % | min / max % | within ±1% | within ±3% |
|---|---:|---:|---:|---:|---|---:|---:|
| A | 31072 | -661 | -2.08% | -1.56% | -4.95% / +3.99% | 2/15 | 10/15 |
| B | 34096 | +2363 | +7.45% | +8.93% | +0.00% / +17.03% | 1/15 | 1/15 |
| C | 33414 | +1681 | +5.30% | +7.14% | +0.00% / +14.39% | 1/15 | 3/15 |

Historical note: OD-40’s recorded corpus was 28 946 B (OD-39) → 28 950 B (hybrid) with exact mask 0 = 25 080 B on the then branch/config. On current `main` baseline is 31 733 B, and exact A is 31 072 B (−2.08 %), so the old −13.36 % collapse is **not** reproduced on current `main`. The current baseline and VE outputs differ from the historical state because later main changes (notably the perceptual-model removal/perceptual-default reversal and subsequent FPE evolution; historical baseline 28 950 vs current 31 733, +9.63 %) changed the SCF inputs/thresholds; the exact-law sensitivity is therefore expected to differ in magnitude. A still moves every FPE stream and exceeds the historical ±3 % per-material band on 5/15 materials and the ±0.5 % corpus band (see table).

### 5.5 ViSQOL, Zimtohrli, alignment and decoder provenance

- ViSQOL: 320 stream pairs (80 baseline + 3×80 variant-vs-reference scores; 240 variant-vs-base paired comparisons) scored with pinned `jonashaag/visqol:v3` (conformance 300) across 8 balanced Docker batches (total elapsed 937.8 s wall); identical-pair ceiling n=20, min=4.73210125, max=4.73210125, unique rounded8=[4.73210125].
- Zimtohrli: 320 aligned streams scored with scratch venv `pyohrli 0.2.1` (`mos_from_zimtohrli`, per-channel distance average); ffmpeg 9.0.2 decode and alignment; lags SQAM 1741/1742 samples, fixtures 1600; residual lag 0 on 265/320, +1 on 39, −4096 on the 16 `sqam-31` (near-silent opening) streams.
- Every encode passed ffprobe AAC-LC at its source rate (44.1 kHz SQAM, 48 kHz fixtures), stereo. All 320 decoded cleanly with ffmpeg. See `logs/alignment.json`, `logs/alignment.log`, `logs/visqol-run.log`, `logs/visqol-*.log`.

### 5.6 Per-track paired deltas at VBR-6 (full all-profile CSV: `logs/paired-deltas.csv`)

| Track | Dataset | A Δkbps% | A ΔViSQOL | A ΔZim | B Δkbps% | B ΔViSQOL | B ΔZim | C Δkbps% | C ΔViSQOL | C ΔZim |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| fixture-m7-music | fixtures4 | -2.55 | -0.00008 | -0.0009 | +6.20 | +0.00082 | +0.0023 | +2.85 | +0.00057 | +0.0009 |
| fixture-m7-speech-clean | fixtures4 | -2.52 | -0.00008 | -0.0004 | +15.67 | +0.00057 | +0.0007 | +12.67 | -0.00023 | +0.0000 |
| fixture-m7-speech-pauses | fixtures4 | -2.67 | -0.00236 | -0.0006 | +14.54 | -0.00196 | +0.0007 | +11.69 | -0.00292 | +0.0003 |
| fixture-m8-music-eroica | fixtures4 | -2.86 | -0.00157 | -0.0044 | +8.28 | +0.00113 | +0.0103 | +4.82 | +0.00028 | +0.0055 |
| sqam-08 | sqam16 | -2.40 | -0.00036 | -0.0023 | +6.81 | +0.00060 | +0.0046 | +3.94 | +0.00051 | +0.0020 |
| sqam-10 | sqam16 | -2.52 | +0.00001 | -0.0018 | +6.91 | +0.00081 | +0.0035 | +3.97 | +0.00162 | +0.0018 |
| sqam-27 | sqam16 | -2.26 | -0.00034 | +0.0003 | +6.28 | +0.00237 | +0.0043 | +3.37 | +0.00203 | +0.0026 |
| sqam-28 | sqam16 | -2.71 | -0.00226 | -0.0007 | +10.26 | -0.00332 | +0.0017 | +7.05 | -0.00276 | +0.0010 |
| sqam-31 | sqam16 | -3.51 | -0.00406 | -0.0018 | +13.43 | -0.00041 | +0.0038 | +10.05 | -0.00063 | +0.0020 |
| sqam-35 | sqam16 | -3.66 | +0.00033 | -0.0007 | +21.49 | +0.00097 | +0.0027 | +17.64 | -0.00510 | +0.0025 |
| sqam-39 | sqam16 | -3.12 | +0.00161 | -0.0016 | +18.88 | -0.00011 | +0.0050 | +15.28 | -0.00006 | +0.0041 |
| sqam-40 | sqam16 | -2.60 | +0.00109 | -0.0007 | +6.14 | +0.00121 | +0.0013 | +2.87 | +0.00166 | +0.0003 |
| sqam-41 | sqam16 | -3.52 | -0.00080 | -0.0029 | +24.71 | +0.00024 | +0.0197 | +20.89 | -0.00111 | +0.0178 |
| sqam-44 | sqam16 | -2.63 | -0.00027 | -0.0037 | +9.43 | -0.00039 | +0.0089 | +6.40 | -0.00008 | +0.0075 |
| sqam-48 | sqam16 | -2.68 | -0.00168 | -0.0029 | +7.93 | +0.00024 | +0.0068 | +4.85 | -0.00089 | +0.0042 |
| sqam-61 | sqam16 | -2.71 | -0.00108 | -0.0038 | +9.11 | -0.00075 | +0.0093 | +6.08 | +0.00191 | +0.0064 |
| sqam-63 | sqam16 | -2.60 | +0.00070 | -0.0038 | +7.40 | +0.00317 | +0.0094 | +4.35 | +0.00115 | +0.0060 |
| sqam-65 | sqam16 | -2.60 | -0.00183 | -0.0033 | +7.35 | +0.00006 | +0.0072 | +3.89 | -0.00060 | +0.0038 |
| sqam-67 | sqam16 | -2.83 | -0.00105 | -0.0025 | +9.84 | +0.00074 | +0.0081 | +6.67 | +0.00099 | +0.0060 |
| sqam-69 | sqam16 | -2.34 | -0.00063 | -0.0018 | +6.54 | -0.00015 | +0.0035 | +3.65 | -0.00025 | +0.0017 |


---

## 6. Costs, complexity, and risks

- **Variant A:** code cost is tiny (three f64-lane laws; ~15 lines in scratch, no layout changes), encode CPU essentially unchanged (SQAM16 medians −1.1 % to −2.0 %; fixtures4 medians −1.0 % to +1.1 %; individual SQAM16 runs range −6.9 % to +25.7 %). Risks: every FPE stream moves, every FPE pin/test literal would need re-recording if adopted (not done), the current OD-40 band is exceeded on a majority of the decision corpus, and both objective metrics fall slightly but consistently (Zimtohrli 63/64 SQAM cells down; ViSQOL SQAM medians negative at all four profiles with 11/16 tracks down each, fixtures negative at all profiles and 4/4 down at VBR-6/7). Its 13.36 % historical collapse was not reproduced on current `main`, but the change still violates the current baseline band.
- **Variant B:** scratch prototype ~160 lines; naive `f64::powf` per line is expensive (~2.0–2.6× CPU). Production cost would include: optimized `x^(3/4)`/`x^(4/3)` (e.g. sqrt/cbrt identities or cached tables), scalar + NEON/AVX2 determinism, avoiding per-line rounding differences across macOS/Linux/libm, deciding whether to remove the Q31 spectrum boundary or keep it, and re-recording/regressing FPE test pins. Risks: cross-platform float determinism, SIMD performance, bitstream/decoder compatibility (all 320 outputs decoded cleanly here with ffmpeg, but no listening evidence), and the bitrate increase itself is not a matched-bitrate quality win without further evidence. Objective gains are modest and bitrate-confounded: Zimtohrli rises on all 64 SQAM16 cells, but ViSQOL improves clearly only at VBR-2 (+0.00443 median SQAM, +0.00795 fixtures) and is within ±0.0003 median/mixed at VBR-5–7 (6–9/16 tracks down).
- **Variant C:** carries B's CPU cost and A's SCF movement; net bitrate increase is smaller than B because A saves bits, but CPU is still ~2× baseline, and ViSQOL is mixed/negative at VBR-6 and VBR-7 (9/16 tracks down each, medians −0.00007 and −0.00063); no cost or bitrate advantage over B is demonstrated at matched objective score.
- **Common:** all variants change FPE-only paths; Q31 reference lane remained byte-identical in fixture tests and in the OD-40 corpus probe. No production pins, tests, or documentation were changed in the repository.

---

## 7. Recommendation and effort estimate

**Recommendation: reject variants A, B and C as production changes on this evidence; keep the current OD-40 hybrid SCF and the shared Q31 quantizer. Treat this study as report-only and leave the repository unchanged.**

- **Variant A (exact SCF): reject.** It is a very small change (~15 lines in scratch; f64 `ScfLd` laws only), so implementation effort would be under a day if authorized, but it moves every FPE stream, violates the current faithfulness band on most OD-40 probe materials (corpus −2.08 %; only 2/15 materials within ±1 %, 10/15 within ±3 %; worst −4.95 %), and lowers both objective metrics systematically: Zimtohrli is down on 63/64 SQAM16 cells and ViSQOL medians are negative at all four profiles (11/16 tracks down each), with fixtures4 ViSQOL negative at all profiles and 4/4 down at VBR-6/7. It does not reproduce the historical −13.36 % collapse on current `main`; the historical result belonged to the earlier baseline/config, but the current movement is still a broad, unvalidated FPE divergence rather than an improvement. Productionizing it would require an explicit owner band decision, full pin/test re-records, and perceptual validation; not recommended.
- **Variant B (exact quantizer): reject for now; do not start production work without a new owner decision.** The bounded prototype proves feasibility without redesigning the Q31 spectrum/bitstream contract and keeps the Q31 lane byte-identical, but it costs +7.98–17.67 % bitrate on SQAM16 (+9.50–18.00 % on fixtures4), roughly doubles-to-triples naive encode CPU, and its objective gains are modest and bitrate-confounded: Zimtohrli rises on all 64 SQAM16 cells, while ViSQOL improves clearly only at VBR-2 (+0.00443 median SQAM16, +0.00795 fixtures), and at VBR-5/6/7 its medians are within ±0.0003 with 6–9/16 tracks down (fixtures mixed). No matched-bitrate comparison or listening evidence exists. A production-grade version would need optimized exact arithmetic (avoiding per-line `powf`), deterministic scalar and NEON/AVX2 paths, cross-platform libm/determinism testing, and test/pin re-records. Estimated effort if the owner prioritizes it: **2–3 engineer-days** for optimized exact math and a matched-bitrate/objective follow-up sweep; **5–10 engineer-days** for a production-grade FPE-only implementation with SIMD/portability, regression tests, documentation and review, plus separate listening/perceptual validation.
- **Variant C (A+B): reject.** It combines B’s CPU cost with A’s SCF movement; ViSQOL is mixed/negative at VBR-6/7 (medians −0.00007 and −0.00063; 9/16 down each) and fixtures are mixed, while bitrate is still +5.32–13.60 % and CPU +87–155 % median. No table shows it dominating B or the current baseline. No separate work estimate is warranted.
- **Repository action:** none. No pins were re-recorded, no defaults changed, and no production/test code or docs were edited. If the owner later wants a follow-up, the first bounded question should be whether an optimized exact quantizer provides a matched-bitrate benefit; A alone is not worth pursuing on the current evidence.

---

## 8. Limitations and open points

- Objective-only study; **no listening test** was performed. ViSQOL and Zimtohrli are objective proxies; the OD-11 listening phase remains open.
- Only four VBR profiles (VBR-2/5/6/7) and 20 excerpts (16 SQAM + 4 fixtures) were scored. VBR-1/3/4 and CBR-192/256 were not scored in this bounded pass (CBR/VBR-1..7 full sweeps would add substantial ViSQOL time).
- Variant B is a **bounded prototype on the existing Q31 spectrum boundary**, not a native-f64 spectrum quantizer; boundary quantization remains.
- Single host/platform: macOS arm64, Rust 1.99.1, ffmpeg 9.0.2, `jonashaag/visqol:v3`, pyohrli 0.2.1. Cross-platform f64/libm/SIMD determinism was not tested.
- SQAM excerpts are local held-out material; no derived audio remains in the repository or scratch after scoring; only metrics/hashes/logs/scripts are retained.
- All conclusions are report-only working evidence; they do not accept any increment, close any gate, change any default, or authorize implementation.

---

## 9. Artifacts

All retained artifacts are under the scratch directory:

`/private/var/folders/6h/83xm7ljx4sz5njxdhkjsq53h0000gn/T/opencode/float-quant-study/`

### 9.1 Cleanup record

- `scripts/cleanup_audio.sh`: before cleanup **891** audio files (`*.wav`, `*.adts`, `*.raw`, `*.m4a`, `*.flac`, `*.aac`, `*.mp3`, `*.ogg`, `*.opus`) under the study directory; after cleanup **0**.
- Deleted: derived encode/decode/aligned/smoke/ViSQOL work audio (`work/{aligned,encodes,smoke,visqol,visqol-smoke}`), copies of tracked repository test-fixture audio under `src/`, and bulky scratch build trees `target-*`. Retained: `REPORT.md`, `work/manifest.json`, `logs/`, `scripts/`, `patches/`, and `src/` code copies.
- The held-out SQAM excerpts outside the study directory were not modified or deleted. The repository `/Users/jeroen/Documents/Code/ferrite` was not modified; final `git status --short` is empty and HEAD is `d307e71e5beb4c0c06d7d46eaed524b88180e09f`.
- An initial OD-40 corpus run that used a shared Cargo target directory reused the base test binary and was discarded; only the fresh per-variant logs (`logs/od40-{base,variant-a,variant-b,variant-c}-fresh.log`) are retained.

### 9.2 Key evidence files

| Artifact (relative to study root) | Size (B) | SHA-256 |
|---|---:|---|
| `logs/encodes-core.json` | 327726 | `b0dc548c7b3e8b56f89361d33b2e2261b6c25798bef6b17d25c7d61711f25fa9` |
| `logs/alignment.json` | 350256 | `6ade50f089384a171c0c043fc42e97b449de8ff1cf1b1c5f46dc80ecb95d027f` |
| `logs/zimtohrli.json` | 87747 | `170b447b3d07e3c7ec89c99bb7bdfdd0dcc3aed27614464d4069350a4988e780` |
| `logs/visqol.json` | 43895 | `f01a221a565db7dc6a863b2592945affbb4ca4d1a20c8895e383a15a0397620e` |
| `logs/visqol-ceiling.json` | 1360 | `944dd530aa14b089a9b246eaf1f84afcc5b2fd118252235474971ce28ca5cd96` |
| `logs/visqol-main-results-combined.csv` | 12285 | `f9e16d3ccc9c204f9b93178a9cd0b3091132f63da57add1f0d01bc58aba247a8` |
| `logs/paired-deltas.csv` | 80901 | `2e06bdc9d865cd13728603ffa623ac38f99b6a2c3de52c278bb59577fc401b55` |
| `logs/aggregate.json` | 76491 | `7ca8a7ba620d8a7d509b7287f60a40d01e2f2fe77fad59787657a3363b67295e` |
| `logs/od40-corpus.json` | 11440 | `1a638744e0b4a40fe7f11646e24d59092b4682c8a94780940f6b0d0eecbc41de` |
| `logs/od40-corpus.csv` | 1169 | `227ef9ce77d7c7055cbbbf50c02e291f261357bed461ab8612dfe05b5541d9a6` |
| `logs/parity.log` | 623 | `abb34c29895eee671679a02c156c65e034ef6132deee1c7d735c227d61ab5564` |
| `logs/env.log` | 883 | `6a5a5aa6e096a0f25423231f6242d01e003c764ea4b1555af91d76b2b3380b3f` |
| `work/manifest.json` | 10755 | `e810d0981791931b7eb64929742713230c879fab1706fe0826c4cb66acbddea0` |

### 9.3 Scripts and variant patches

| Artifact (relative to study root) | Size (B) | SHA-256 |
|---|---:|---|
| `patches/variant-a-scf.patch` | 1358 | `29f8db56bd2169471c312beb6ff9b1df4f8ff463f6b0ecb6875eed9001f24725` |
| `patches/variant-b-gates.patch` | 4059 | `20f07c0132276e821a2c0776cb9b9fb47952e4d628816b7abc306cb7f9c56829` |
| `patches/variant-b-quant-f64.patch` | 4529 | `1b83b46ed19a0e2d16df7c33779a43d187d22f38022a8b7f7b664efea369eef6` |
| `patches/variant-c-gates.patch` | 5232 | `3d8fa018e9d668587ad5ee5f5dc038bf37d2026f6fe151d3077dc9d1891e9666` |
| `scripts/analyze.py` | 6510 | `1f526ea6a0ace59476ceb9d75a2989a790f5352637ddbcf7f986e289efce7563` |
| `scripts/analyze_od40.py` | 2673 | `ee45716cbff2f0d9ddc0b9d3742890e64f2ee8761fe2fe15e866c57ce01106f8` |
| `scripts/build_manifest.py` | 2530 | `54a7f1d9ce560d2fcef1aa2ae6bb3933df42811195d01ca383d858ea118c5d9c` |
| `scripts/cleanup_audio.sh` | 1197 | `9fb22a9a43911c8f3fe2a5ba97da71aedfca09d3ab69c88368e190326d8a8ff8` |
| `scripts/decode_align.py` | 6281 | `dacaae705a69f7211e781910908824a10d4a00a471b22e8d1b510f63020de8c0` |
| `scripts/encode_matrix.py` | 5697 | `6edc5539fc1bdae24009dcd7dfcf5d42bb4fa3573ad772599fed44f76cb51a22` |
| `scripts/probe_quant_formula.py` | 2863 | `f5fda7ea9867f8c909be26a76816dcaf2f35aa50d63ab1cf67d14d38b1f7ae7c` |
| `scripts/render_artifacts.py` | 4587 | `fad36f8317726c8ab3e268259c99ce7e2c50aa58129c37309d6230c2d3346170` |
| `scripts/render_results.py` | 9447 | `b18b5cfeb9c3054bddeebdf23af82968063f9d555657f8060a814c5759ca767d` |
| `scripts/score_visqol.py` | 6976 | `52e90ba3e2cd701bd88799de114250b701bcec4fea4646c34b3c720286997a1a` |
| `scripts/score_zim.py` | 2333 | `481d7948ab8133eca5808e2f43bd103b3858cfe0e667991ca1fd278134cdb90b` |
| `scripts/verify_parity.sh` | 2524 | `9caecc8337df13b462a8a2a726798935c10e4d8da318b5185c9af8a7a46cc302` |

Additional retained logs (not hashed individually here): `logs/alignment.log`, `logs/od40-base-fresh.log`, `logs/od40-variant-a-fresh.log`, `logs/od40-variant-b-fresh.log`, `logs/od40-variant-c-fresh.log`, `logs/visqol-run.log`, `logs/visqol-smoke.log`, and per-batch `logs/visqol-batch{0..7}.log` / `logs/visqol-batch{0..7}-results.csv`.

### 9.4 Reproduction sketch (from `main @ d307e71`)

1. Copy `rust/` four times into scratch (`src/base`, `src/variant-a`, `src/variant-b`, `src/variant-c`); base is unchanged. Apply `patches/variant-a-scf.patch` to A; apply `patches/variant-b-gates.patch` plus `patches/variant-b-quant-f64.patch` to B; C adds the A change to B (see `patches/variant-c-gates.patch`; its `quant_f64.rs` is identical to B’s). Patch headers record the original scratch paths.
2. Append the scratch-only `scratch_od40_corpus_lengths` test to `src/*/src/aac_enc/fpe/tests/is_ms.rs` (already present in the retained `src/` code copies). Build release binaries in fresh per-variant Cargo target directories with `CARGO_TARGET_DIR` (do not share a target directory); run the OD-40 probe with a fresh `CARGO_TARGET_DIR` for each variant as well. Binary SHA-256s are recorded in `logs/env.log`.
3. Recreate the audio inputs from `work/manifest.json`, then run in order: `scripts/build_manifest.py`, `scripts/encode_matrix.py`, `scripts/decode_align.py`, `scripts/score_zim.py`, `scripts/score_visqol.py --batches 8 --workers 8 --name visqol`, `scripts/analyze.py`, `scripts/render_results.py`, and `scripts/analyze_od40.py`. `scripts/verify_parity.sh` reproduces the Q31/baseline checks.
4. After scoring, `scripts/cleanup_audio.sh` removes all audio; `REPORT.md` section 5 is rendered from the retained JSON/CSV/log artifacts.
