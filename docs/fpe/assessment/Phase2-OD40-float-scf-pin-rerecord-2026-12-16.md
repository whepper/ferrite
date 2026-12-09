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
