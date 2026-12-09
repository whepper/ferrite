# OD-40 — Phase 2 P2.5b (native `f64` S4/SCF Ld lanes): faithfulness hybrid and pin re-record

**Date:** 2026-12-16
**Branch:** `feat/p2-5b-float-scf-closure` from `main @ 5918f8d` (P2.5a-4b, PR [#110](https://github.com/whepper/ferrite/pull/110))
**PR:** [#111](https://github.com/whepper/ferrite/pull/111)
**Status:** **OWNER DECIDED (OD-40) — option 1, "do not accept the −13.36 % collapse"; hybrid applied and disposition executed.**
**Owner statement (project conversation):** *"Choose **Option 1** — do not accept the −13.36% collapse. Run the OD-39-style A/B probe on the suspect S4 sites in `scf.rs` (`calcSfbRelevantLines` and the `invLd >> DIST_SHIFT` chains) to pinpoint the exact faithfulness defect, apply the minimal C-table hybrid where needed so the corpus is cleanly back inside the pre-registered band, and report the before → after numbers. Once it's inside the band, re-record any remaining moved pins under OD-40 (retaining superseded literals verbatim)."*

---

## 1. What was measured

P2.5b moved the three S4/SCF Ld lanes (`energy_ld`, `threshold_ld`, `form_factor_ld`) to native
`f64` on the FPE arm and the corpus fell **28 946 → 25 080 bytes (−13.36 %)** against a
`≤ +0.5 %` bound, with only **1/15** materials inside ±1.0 %. That was reported as a faithfulness
defect, not an intended divergence, and not accepted.

## 2. The A/B probe

A temporary five-bit probe (`FERRITE_AB`, thread-local, removed before merge) forced each suspect
site onto either the exact law or C's `q31` table, one class at a time, and the whole 15-material
corpus was re-measured per mask. The lever set was the complete space in which the `f64` lane can
differ from the Q31 reference:

| bit | site class | exact law (bit clear) | table/Q31 law (bit set) |
|---|---|---|---|
| 0 | `calcSfbRelevantLines` (`width_ld` + the inverse-Ld line count) | `ld_f` / `inv_ld_f` | `q31::calc_ld_data` / `calc_inv_ld_data` |
| 1 | `minSfMaxQuant` (`CalcLdData(maxSpec)`) | `ld_f` | `q31::calc_ld_data` |
| 2 | `invLd >> DIST_SHIFT` contribution chains | `inv_ld_f` | `q31::calc_inv_ld_data`, viewed |
| 3 | `fMult` | exact product | `(a·b) >> 31` truncation |
| 4 | `>>` | exact divide | truncation at the Q31 view |

Measured (corpus bytes, Δ vs the OD-39 baseline, and the band counters):

| mask | sites on the Q31 side | corpus | Δ | within ±1.0 % | within \|Δ\| ≤ 3.0 % | worst |
|---:|---|---:|---:|---:|---:|---:|
| 0 | none (all exact) | 25 080 | −13.36 % | 1/15 | 1/15 | −31.71 % |
| 1 | 0 | 25 376 | −12.33 % | 1/15 | 1/15 | −31.53 % |
| 2 | 1 | 27 567 | −4.76 % | 1/15 | 5/15 | −10.00 % |
| 4 | 2 | 25 080 | −13.36 % | 1/15 | 1/15 | −31.71 % |
| 3 | 0+1 | 28 348 | −2.07 % | 5/15 | 11/15 | −4.98 % |
| 16 | 4 | 25 462 | −12.04 % | 1/15 | 2/15 | −30.93 % |
| 18 | 1+4 | 28 254 | −2.39 % | 2/15 | 9/15 | −5.41 % |
| 11 | 0+1+3 | 28 346 | −2.07 % | 5/15 | 11/15 | −4.98 % |
| **19** | **0+1+4 (chosen)** | **28 950** | **+0.01 %** | **15/15** | **15/15** | **−0.31 %** |
| 27 | 0+1+3+4 | 28 952 | +0.02 % | 15/15 | 15/15 | +0.20 % |

### Findings

1. **The dominant defect is `minSfMaxQuant` (bit 1), not the contribution chains.** Forcing that one
   site onto C's table moves the corpus from −13.36 % to −4.76 % on its own. It is a scalefactor
   *floor*: `CalcLdData(maxSpec)` feeds `((c1Const + tmpLd) >> 23) + 1`, so the table's coarseness is
   amplified ×256 into an integer quantiser-gain gate. The exact law silently removes that grain.
2. **The `invLd >> DIST_SHIFT` chains are not implicated.** Mask 2 (bits 2 only) is *identical* to
   mask 0 on all 15 materials — the region-sum comparisons never flip. The hypothesis recorded on
   PR #111 for those chains is therefore **refuted**, and they keep the exact law.
3. **`fMult` truncation is immaterial** (mask 11 ≈ mask 3), so the products stay exact.
4. **`>>` must truncate.** On its own it is minor (−12.04 %), but it is the last piece: with the two
   tables in place, moving `>>` onto the Q31 view takes −2.07 % → +0.01 %. This is not a hybrid but
   the faithful transcription: in the reference `>>` *extracts an integer* from a Q31 fraction, so it
   truncates; an exact divide on the lane does not.

### The chosen hybrid (mask 19)

Three deviations from the exact law, each where the reference consumes an **integer-valued** Ld
quantity rather than a continuous energy:

- `calcSfbRelevantLines`: both `CalcLdData(width)` and `CalcInvLdData(accu)` produce a *clamped line
  count* — the same class of site OD-39 resolved for `prepareSfbPe`.
- `minSfMaxQuant`: `CalcLdData(maxSpec)` produces a *scalefactor floor*.
- `>>`: truncation, as the reference defines it.

`fMult` stays exact, and the `invLd >> DIST_SHIFT` chains keep the exact inverse-Ld law.

## 3. Result — back inside the pre-registered band

| material | OD-39 | OD-40 | Δ |
|---|---:|---:|---:|
| sine-stereo | 2729 | 2729 | +0.00 % |
| onset-stereo | 2060 | 2061 | +0.05 % |
| stepdown-stereo | 1963 | 1967 | +0.20 % |
| multitone-stereo | 2140 | 2140 | +0.00 % |
| tonal-noise-stereo | 10150 | 10150 | +0.00 % |
| quiet-sine-stereo | 2514 | 2515 | +0.04 % |
| sine-stereo-44100 | 1496 | 1496 | +0.00 % |
| onset-stereo-44100 | 978 | 975 | −0.31 % |
| silence-stereo | 120 | 120 | +0.00 % |
| probe-panned-48k | 658 | 658 | +0.00 % |
| probe-outphase-48k | 651 | 652 | +0.15 % |
| probe-centred-48k | 619 | 619 | +0.00 % |
| probe-narrow-48k | 1167 | 1167 | +0.00 % |
| probe-quiet-48k | 1036 | 1036 | +0.00 % |
| probe-panned-44100 | 665 | 665 | +0.00 % |
| **corpus** | **28 946** | **28 950** | **+0.01 %** |

Against the pre-registered band: corpus **+0.01 %** (bound `≤ +0.5 %`), **15/15** within ±1.0 %
(floor 11/15), **15/15** inside the per-material `|Δ| ≤ 3.0 %` bound, worst **−0.31 %**.

The movement is now so small that **9 of the 15 FPE streams are byte-identical to OD-39** and only
six `f_len` values change, by at most four bytes.

## 4. Pin re-records (superseded literals retained verbatim)

**`r21b_p0b_byte_baseline_is_pinned`** — 6 of 15 rows move; the other 9 are byte-identical:

| material | OD-39 | OD-40 |
|---|---|---|
| sine-stereo | 2729/`0x95b4_50da_eadc_a478` | 2729/`0xafe3_9ec8_7a14_2dcd` |
| onset-stereo | 2060/`0x97f4_d9c4_949d_08b6` | 2061/`0x14cc_089f_4e2a_d38a` |
| stepdown-stereo | 1963/`0xdf82_b75c_b1c9_5339` | 1967/`0xc632_87ff_005e_1865` |
| quiet-sine-stereo | 2514/`0xc722_f722_4207_aa19` | 2515/`0x6b6e_4924_75cb_8527` |
| onset-stereo-44100 | 978/`0x6aaa_2390_bfca_7057` | 975/`0x9406_cbe2_c023_fe29` |
| probe-outphase-48k | 651/`0xf942_f100_4339_86e6` | 652/`0x3e2b_645a_5830_9e5e` |

Unchanged: `multitone-stereo`, `tonal-noise-stereo`, `silence-stereo`, `sine-stereo-44100`,
`probe-panned-48k`, `probe-centred-48k`, `probe-narrow-48k`, `probe-quiet-48k`,
`probe-panned-44100`.

**`r21b_p0b_od38_opt_out_reproduces_the_pre_od38_stream`** — restated a third time; 11 of 15 rows
move, 4 are byte-identical (`tonal-noise-stereo`, `silence-stereo`, `probe-narrow-48k`,
`probe-quiet-48k`):

| material | OD-39 | OD-40 |
|---|---|---|
| sine-stereo | 3209 | 3212 |
| onset-stereo | 2471 | 2475 |
| stepdown-stereo | 2323 | 2326 |
| multitone-stereo | 2337 | 2312 |
| quiet-sine-stereo | 2543/`0xe9d6_a158_f3a5_1c8d` | 2543/`0x726c_1f49_4738_200c` |
| sine-stereo-44100 | 1694 | 1697 |
| onset-stereo-44100 | 1116 | 1120 |
| probe-panned-48k | 720 | 726 |
| probe-outphase-48k | 711 | 714 |
| probe-centred-48k | 678 | 681 |
| probe-panned-44100 | 705 | 706 |

`quiet-sine-stereo` changes hash only (length held at 2543). As before, the opt-out hash is enforced
only on macOS-aarch64, so the Linux record is the byte length plus the observed hash.

**`convert/tests/batch.rs`** — 2 rows move, and both return to their pre-OD-39 value:

| lane | OD-39 | OD-40 |
|---|---|---|
| perceptual-default | 1827 | **1829** |
| verbose | 1827 | **1829** |

The opt-out lane (`--no-perceptual`, 1884) does **not** move and keeps its OD-39 pin.

## 5. Verification

| gate | result |
|---|---|
| Q31 reference lane | **15/15 byte-identical** (no `q_len`/`q_hash` literal changed) |
| lib suite | **872 passed / 10 failed** — exactly the standing `ci.yml` environment-gated set |
| `aac-convert` | **342 passed / 0 failed / 4 ignored** |
| `production_baseline` | 2/2 |
| allocations / frame | Q31 191.333, FPE 179.694, **Δ −11.639** (ceiling +0.001) |
| independent FDK `aac-dec` | FPE stereo 4 419 B, FPE mono 3 749 B, Q31 5 617 B — all decode cleanly |
| licensing / `git diff --check` | clean |

**ViSQOL MOS-LQO is not available in this environment and no SNR or other surrogate is
substituted.** The quality evidence is the pre-registered bitrate band plus independent FDK decode
validity.

## 6. What this record does and does not do

- **Does:** records the A/B method and its refutation of the contribution-chain hypothesis, the
  chosen three-lever hybrid, the measured return inside the band, and every re-recorded pin with its
  superseded literal.
- **Does not:** accept P2.5b as a milestone, close ADR-0005's Stage-2 work, or change any
  authorization. Q31, TNS, M/S, short-block grouping and the perceptual defaults are untouched, and
  `intensity_stereo` stays Q31 per OD-39 ruling 1.

---

## 7. ViSQOL MOS-LQO annex: `v0.6.0` vs post-P2.5b `main`

**Status:** **EVIDENCE — REPORT-ONLY. NOT ACCEPTANCE, NOT A GATE, NO AUTHORIZATION CHANGED.**
**Measured:** 2026-12-09 (host clock; macOS 27.0.1, arm64, Docker 29.8.2 via OrbStack).
**Supersession note:** §5 records that "ViSQOL MOS-LQO is not available in this environment and no
SNR or other surrogate is substituted". That statement described the state at the time of writing and
is **retained verbatim above**; this section supplies the perceptual measurement it recorded as
missing. No earlier claim in this record is rewritten, and §4's pin re-records are unaffected.

### 7.1 Arms

| arm | commit | `aac-convert` binary SHA-256 |
|---|---|---|
| `v0.6.0` | tag `v0.6.0` (`9720c5a`) → `b0ebe83` | `6696c00e5b9a587d6e56964638573f251dd40955621ee8db0b3a35c7ea25ffd8` |
| `main` (post-P2.5b) | `586c02d` (PR [#111](https://github.com/whepper/ferrite/pull/111)) | `89ffb50b0b6fd964db682fde4f7b8a633e0a61dc2e3a8beb7fe844c950b94d78` |

Both arms were built with `cargo build --release -p aac-convert` and invoked as
`--format adts --vbr 6 --engine fpe`. The lane identity is taken from `aac-convert`'s own summary
line, not assumed: both report **`FPE+tonality=1+ath@96`**, 471 ADTS frames per item. Fixtures were
converted WAV → 16-bit FLAC and **verified bit-exact back to the fixture PCM (4/4)** before encoding,
so the reference scored against is exactly the in-repo fixture.

### 7.2 Metric provenance — this is not the Phase-3 build

**ViSQOL binary differs from the Phase-3 matrix build, and this is disclosed rather than glossed.**

| | Phase-3 matrix ([evidence](../evidence/Phase3-perceptual-visqol-matrix-2026-12-08.md)) | this annex |
|---|---|---|
| source | `google/visqol` @ `aeb3559` (Bazel, built from source) | `jonashaag/visqol:v3` (only tag published by that repository) |
| image digest | — | `sha256:693652aa4c919538ecfdd2759a813493e34f01216d20c4b6dcae2104f40658d1` |
| binary path | `/tmp/visqol/bazel-bin/visqol` | `/visqol/visqol` |
| binary SHA-256 | `f778e9e043b3ddd0b7cee63ef395aedab7ebde013bcd0dedcf1be7ed9c3fdacf` | `568b4d8f26a74ad2d971e2d4d83bf752955b3958c6fe3c3e4bbf2537a89b3198` |
| conformance version | 333 | **300** |
| SVR model SHA-256 | — | `1e8246ed33bf36dc5c859351f7110f2cd31f98661989715c0fcf974ec48d3e2e` |
| decode | FDK reference `aac-dec` @ `026568c` | **`ffmpeg 9.0.2`** (Apple clang 21.0.0) |

The binary was resolved as `docker.io/jonashaag/visqol:v3` (amd64, run under emulation); the
repository publishes no `latest` tag. Both arms were scored by this one binary, so the **ΔMOS-LQO
comparison is internally consistent**; the **absolute conformance-300 scores are not cross-comparable
to the Phase-3 matrix's conformance-333 cells** and must not be substituted into it.

### 7.3 Alignment: measured, not assumed

Decoded streams are `471 × 1024 = 482 304` frames against `480 000` reference frames, so an excess
of **2 304** samples is present. (`aac-dec` leaves 1 744; `ffmpeg` performs no priming trim. The
content lag is the same.) The constant **1 600-sample** codec delay was applied per the Phase-3
protocol, and the result was checked rather than presumed:

| check | result |
|---|---|
| global waveform NCC over ±8192 | **lag = 1 600 on 8/8** streams (NCC 0.999587–0.999920) |
| residual search ±4096 on the first 2 s after trimming | **argmax = 0 on 8/8** — not off by one sample |
| full batch re-run | **byte-identical** `results.csv` |

### 7.4 Results

MOS-LQO on the ViSQOL 0–4.7321 scale, audio mode + SVR. Gate is **ΔMOS-LQO ≥ −0.01** with
Δ = `main` − `v0.6.0`, i.e. regression of post-P2.5b `main` against the shipped release.

| fixture | `v0.6.0` | `main` | ΔMOS-LQO | gate ≥ −0.01 | bytes v0.6.0 / main | Δ bytes |
|---|---:|---:|---:|:--:|---:|---:|
| `m7-music` | 4.715755 | 4.715776 | **+0.00002077** | PASS | 236 939 / 236 950 | +11 |
| `m7-speech-clean` | 4.718595 | 4.718569 | **−0.00002623** | PASS | 98 072 / 98 038 | −34 |
| `m7-speech-pauses` | 4.720756 | 4.720719 | **−0.00003692** | PASS | 100 250 / 100 217 | −33 |
| `eroica` | 4.683940 | 4.683981 | **+0.00004155** | PASS | 211 920 / 211 923 | +3 |
| **corpus** | | | | **4/4 PASS** | 647 181 / 647 128 | **−53 (−0.0082 %)** |

Bitrate (bytes × 8 / 10 s): 189.551/189.560, 78.458/78.430, 80.200/80.174 and 169.536/169.538 kbps.
**Worst cell is −0.000037, i.e. ~270× inside the −0.01 threshold.** As in the Phase-3 matrix, the
defensible reading of movement this small is "no perceptually resolvable difference" — not
improvement and not regression. Four items, no listening test, no confidence intervals.

**Sanity check on the scale:** an identical pair (`m7-music` reference against itself) scores
**4.73210125**, reproducing the Phase-3 documented ceiling **4.7321**. The scale therefore anchors
correctly at the top even though the binary's conformance version differs; it does not follow that
intermediate conformance-300 values are interchangeable with conformance-333 values.

### 7.5 Reproducible command

Run per fixture and per arm; `$NAME` is the fixture stem, `$ARM` is `v060` or `main`.

```bash
# 1. lossless intermediate, verified bit-exact to the fixture PCM before encoding
ffmpeg -y -v error -i "$FIXTURE.wav" -c:a flac "$NAME.flac"
aac-convert --format adts --vbr 6 --engine fpe "$NAME.flac" "$NAME.$ARM.adts"

# 2. decode (ffmpeg performs no priming trim: 482304 frames vs 480000 reference)
ffmpeg -y -v error -i "$NAME.$ARM.adts" -f s16le -acodec pcm_s16le "$NAME.$ARM.dec.raw"

# 3. apply the constant 1600-sample delay, truncate to 480000, assert residual lag 0 over ±4096
ffmpeg -y -v error -f s16le -ar 48000 -ac 2 \
  -i "$NAME.$ARM.aligned.raw" -acodec pcm_s16le "$NAME.$ARM.deg.wav"

# 4. score (batch.csv header: reference,degraded; one row per pair, paths inside the mount)
docker run --rm --platform linux/amd64 \
  -v "$PWD/aligned:/work" --user "$(id -u):$(id -g)" -w /visqol \
  jonashaag/visqol:v3 \
  --batch_input_csv /work/batch.csv \
  --results_csv /work/results.csv \
  --similarity_to_quality_model /visqol/model/libsvm_nu_svr_model.txt
```

The batch CSV is `reference,degraded`; `results.csv` returns `reference,degraded,moslqo`. An
identical-pair row (`reference == degraded`) should be included in any re-run to re-confirm the
4.7321 ceiling.

### 7.6 What this annex does and does not do

- **Does:** supplies the perceptual measurement §5 recorded as unavailable, for the exact pair the
  0.6.0 release decision turns on, with its alignment, determinism and binary provenance disclosed.
- **Does not:** accept P2.5b, close ADR-0005's Stage-2 work, change any governed pin, or change any
  authorization. Four fixtures at one VBR is not a perceptual validation of the encoder, and the
  conformance-version difference above is a real limitation on comparability, not a formality.
