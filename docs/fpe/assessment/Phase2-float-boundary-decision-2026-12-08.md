# Phase 2 — float-native `ChannelOutput` boundary: owner decision and P2.0 scoping record

**Date:** 2026-12-08
**Issue:** [#77](https://github.com/whepper/ferrite/issues/77) — *Phase 2: float-native `ChannelOutput` and downstream quantizer/PE/IS/MS boundary*
**Predecessor:** #75 (Phase 1 shadow-pass removal, merged `8d6721b`), #76 (halfway-rounding pin, merged `edee2de`)
**Status:** **P2.0 (scoping and convention decisions) DELIVERED. M1–M3 implementation NOT STARTED — blocked on the architecture decision in §5.**
**Authority:** the owner's ratified scope is recorded verbatim in §2. This document does not by itself authorize the numeric implementation; §5 asks for the one decision that must precede it.

---

## 1. Purpose

Issue #77 proposed five increments (P2.0–P2.4). This record delivers **P2.0 only**: the consumer inventory, the numeric-convention decisions, the deletion inventory, the test/governance census and the acceptance criteria — grounded in the current tree rather than in estimates. It exists because reconnaissance found two constraints that change the shape of M1–M3 and that must be decided before any numeric code lands.

## 2. Owner decision (ratified scope, recorded verbatim)

> 1. **Stop at the quantizer:** `quant.rs` (including `quant_neon.rs` and `quant_avx2.rs`) stays on its existing Q31 spectrum + `mdctScale` contract. Perform a single clean conversion at the quantizer boundary.
> 2. **Float-native psy → frontend boundary:** `fpe/` emits physical `f64` energies, thresholds, spread energies, MS energies, and `log2` values directly.
> 3. **Q31 reference untouched:** `--engine q31` (`psy.rs`, Q31 kernels, and Q31 output hashes) must remain byte-identical.
> 4. **Governance:** Record the owner decision in the project docs/issue, mark ADR-0005's Stage-2 note as `SUPERSEDED` (do not rewrite history), and gate/replace Q31↔FPE bit-exact differential tests rather than silently rebaselining them.

Constraints carried from the same request: D-022 preconditions and finite-value guards stay; no new crate dependencies; no FFI; small reviewable commits from `main`.

## 3. Consumer inventory (verified against `main @ edee2de`)

### 3.1 The boundary itself

| Anchor | Contents today |
|---|---|
| `stream_driver.rs:832` | `LiveChannel { spec_q31, e_stored, t_stored, spread, e_ld, t_ld, ff, offsets, cnt, per, short, mdct_scale, tns }` — every lane is `i32` except `offsets`/`cnt`/`per`/`short`/`tns` |
| `psy.rs:261` / `:398` | `ChannelOutput` (i32 energies/thresholds/spread/maxscale + `f64` `energy_ld`) and `MsOutput` (i32 mid/side + `f64` Ld) |
| `psy.rs:208` | `GroupedOutput` (i32 energies/thresholds/spread/min_snr/offsets + `calc_ld_data` MS Ld) |
| `fpe/output.rs:76` | `assemble_channel` — `fraction_to_stored`, `psy::group_short_channel`, `psy::grouped_ld*`, `calc_ld_data` |
| `stream_driver.rs:1362` | `energy::map_spectrum_to_q31(&spec_f64, out.mdct_scale)` — **already the single f64→Q31 spectrum conversion**, consumed by IS/MS/quant |

### 3.2 Consumers that read Q31 psy output

| Stage | Anchor | Reads |
|---|---|---|
| Frontend build | `stream_driver.rs:1305-1432` | `ChannelOutput`/`GroupedOutput` fields → `LiveChannel`; `ld_of`, `q31_of_ld_vec`, `threshold_ld_of` |
| IS | `intensity.rs:443` `intensity_stereo` | `e_stored`, `t_stored`, `spread`, `e_ld`, and it **mutates** both channels' stored ints and `spec_q31` |
| MS mirror | `stream_driver.rs:258` `ms_stereo_mirror`, call at `:1506` | grouped MS energies + `calc_ld_data` Ld |
| PE | `pe.rs:306` `form_factor`, `:339` `prepare_sfb_pe`, `:557` `PeChannelInput`, `:584` `pe_calculation` | stored energies / thresholds / `mdct_scale`-derived levels |
| SCF | `scf.rs:1905` `estimate_scale_factors_channel(_reuse)` | stored energies + thresholds per band |
| S2 / VBR | `threshold_vbr.rs:244` `S2ChannelInput`, `:753` `adapt_thresholds_vbr` | **integer** Ld vectors (`energy_ld`, `threshold_ld`) |
| Quantizer seam | `quant.rs` (+ `quant_neon.rs`, `quant_avx2.rs`) | `spec_q31` + `mdct_scale` — **out of scope by decision 1** |

### 3.3 Integer-exact arithmetic in the shared downstream

`shift_int` / `scale_value_saturate` / `calc_ld_data` / `nrg_add_saturate` / `fmult` call sites in the stages that decision 2 would move to `f64`:

| File | Sites |
|---|---|
| `stream_driver.rs` | 22 |
| `intensity.rs` | 32 |
| `pe.rs` | 15 |
| `scf.rs` | 23 |
| `threshold_vbr.rs` | 27 |
| **Total** | **119** |

These are not incidental: IS rewrites stored energies with saturating adds and power-of-two shifts; S2 is an integer adaptation law; PE/SCF compare Ld integers against tabulated floors. Each site is either dual-pathed or re-derived — and a re-derivation changes the Q31 arm unless the Q31 arm keeps its own integer path.

## 4. Numeric-convention decisions (proposed, for ratification with §5)

1. **Energy domain.** FPE emits **fraction-domain physical energies** `E_f = Σ x² · 2^(−2m)` (the value the Phase-1 stored ints approximate as `E_st/2^31`), not raw `Σx²`. Rationale: `E_f` is what every psy-internal constant (`clip_energy`, `pcm_quant`, spreading masks, pre-echo floor) is already expressed in; raw `Σx²` would force a 2^(2m) rescale of every table. `m` remains a psy output (decision 1), so this stays self-consistent per channel.
2. **Log convention.** Ld values are `log2(E_f)/64` as `f64` (today's integer unit, incl. the `−1.0` silent sentinel), so Ld *differences* — the only thing PE/SCF/S2 consume — are unchanged in meaning. A bits-domain `log2(E_f)` is **rejected**: it silently multiplies every downstream floor and gain by 64.
3. **`mdct_scale` survives as the single representation scalar.** It is required by the quantizer contract (decision 1) and by cross-lane Ld consistency. Everything else in the representation lane (`maxScale`, `maxNrg`, `finalShift`, `shiftBits`, `nrgScaling`, `tnsShift`) exists only to normalize stored ints and disappears with them.
4. **`mdct_scale` rule after the lane is deleted.** Float-native: derived from the final (TNS-filtered) window peak — `mdct_scale = max(0, ceil(log2(peak)) ) + margin`, with the TNS pre-halving/overflow folded in as exact exponent steps. This is **not** value-identical to today's `mdct_scale = m_pre − finalShift + tnsShift`; it is the deliberate divergence decision 4 authorizes, and it is the one place where the FPE bitstream may change without any quality-relevant threshold moving.
5. **Thresholds/spread/MS** become `f64` in the same `E_f` domain, converted from the psy's existing float lane (`T_f = E_f·C_RATIO_F`, `thresholds.rs`) instead of being re-quantized through `fraction_to_stored`.

## 5. The decision that must precede M1–M3: one float path or two

Decisions 2 (`f64` downstream) and 3 (`--engine q31` byte-identical) interact:

- The Q31 arm produces integer values whose *downstream arithmetic* is integer-exact (`nrg_add_saturate`, power-of-two shifts, `calc_ld_data`), with 19 pinned stream hashes per profile (`production_baseline.rs:30`) and ~450 differential tests asserting field-for-field parity.
- If `LiveChannel` and the 119 downstream sites become `f64` **shared** by both arms, the Q31 arm's own output changes (float re-derivation of integer laws) → violates decision 3.
- Therefore Phase 2 must pick one:

| Option | Shape | Cost | Risk |
|---|---|---|---|
| **A. Dual numeric path** | `LiveChannelF64` (FPE) alongside today's `LiveChannel` (Q31); each stage implemented twice (IS/MS/PE/SCF/S2) | Highest duplication; the two psy models drift by construction; the duplication is what #77 wanted to *remove* | Low correctness risk per arm; permanent maintenance debt |
| **B. Shared float path + Q31 seam conversion (recommended)** | One `f64` `LiveChannel`; the Q31 arm converts its ints at the seam (`E_st/2^31`, Ld ints as `f64`), and the integer-exact laws are re-expressed in `f64` in a way that is *exactly* representable (adds/mults by powers of two are exact in `f64` for these magnitudes; `calc_ld_data`'s integer `fLog2` is the one non-exact law and needs a round-trip shim for the Q31 arm) | One implementation; 119 sites rewritten once; `calc_ld_data` shim | The Q31 arm's byte-identity must be *proved*, not assumed — it needs the full pinned corpus re-run as the acceptance gate, and any site that cannot round-trip forces a dual path for that site |
| **C. Numeric trait (`Real`) over both** | Generic stages monomorphized for `i32` and `f64` | Moderate duplication in generated code; heavy type churn in every signature | The trait cannot express saturation/shift semantics honestly; converges to A in practice |

**Recommendation: B, with a per-site escape hatch** (a site that cannot be made exactly round-trippable keeps a dual path). B is the only option that actually removes coupling rather than relocating it, and its risk is concentrated in one place (`calc_ld_data` + saturating adds) that is testable.

**This is the decision this record asks for.** Until it is made, M1–M3 cannot be implemented without either violating decision 3 or pre-committing the repository to option A's permanent duplication.

## 6. Deletion inventory (unchanged from #77, now verified)

Deletable once §5 is decided and the boundary is `f64`:

- `fpe/energy.rs`: `headroom_scan_into`, `band_energy_scan`, `max_nrg_for_shift`, `rescale_shift`, `tns_shift_bits`; the `max_scale` parameters of `rescale_band_energy_into` / `tns_recompute_energy_into`.
- `fpe/orchestrate.rs`: the zero-element/maxScale bookkeeping, the representation-shift blocks, the `nrgScaling`/`tnsSpecShift` plumbing that exists only to shift stored ints.
- `fpe/output.rs`: `fraction_to_stored` on the FPE path, the reuse of `psy::group_short_channel` / `psy::grouped_ld*` / `calc_ld_data`.
- `tns.rs`: the Q31 imaging pass inside `detect_f64` — **conditional** (see risk below).

**TNS risk (recorded, not resolved):** `merged_autocorr_fixed` is magnitude-dependent fixed-point arithmetic (per-quarter peak scaling, inverse-sqrt normalization, `−2` merge weights). A float autocorrelation changes filter *decisions*, not just rounding, so it needs its own validation and its own sub-decision. The task's M2 asks for it; this record flags that it is the highest-risk single item in Phase 2 and should be sequenced *last*, behind a float/candidate census (the M7.3 `f6_tns` + `precision` suites already provide a comparison harness).

## 7. Test and governance census (measured)

| Item | Count |
|---|---|
| `fpe/tests/*.rs` | 32 files, ~47 000 lines, ~450 `#[test]` |
| Files referencing `ChannelOutput`/`MsOutput`/`GroupedOutput` | 10 |
| `#[test]` in `stream_driver.rs` | 46 |
| Pinned stream hashes (`production_baseline.rs`) | 19 fixtures × 2 profiles |
| Pinned `r21b_p0b_*` records (OD-31) | 6 |
| Current suite state on `main @ edee2de` | 827 passed / 12 failed (known environment-gated) / 12 ignored |

Disposition rules for the implementation (per decision 4, following the OD-31 precedent):

1. **Keep, gated to the Q31 arm:** `m2_stages` representation-lane equality, the `audit`/`differential`/`decision` field-parity harness, `m7_1/m7_2/m7_4` output-Ld parity. These assert a property that ceases to exist on the FPE arm; they keep their Q31 assertions and gain an explicit `#[cfg]`-style arm gate with a comment naming this record.
2. **Replace with envelope/decoder-backed checks on the FPE arm:** quality and bitrate assertions (OD-10 protocol), decode cleanliness, and the existence/uniqueness invariants (no NaN, non-negative energies, monotone threshold floor).
3. **Re-record only with the decision that re-records it:** every pinned hash changes (see §4.4); old values are retained verbatim in dated comments, as in OD-31.
4. **Never** delete a differential test that has no replacement, and never widen a tolerance without the decision reference in the comment.

## 8. Acceptance criteria (carried from #77, unchanged)

1. `--engine q31` byte-identical against the pre-Phase-2 baseline on the full corpus (hash equality).
2. Decoder-backed validation: every corpus stream decodes cleanly (pinned-reference decoder + the OD-30 C1 FFmpeg-native coverage); no new decode failures.
3. Objective quality/bitrate **envelope** vs `--engine q31` at matched operating points, with limits declared *before* measuring and the worst-case item named.
4. `examples/aac_bench_wav` (OD-25 G6 paired discipline) shows a pre-declared end-to-end FPE improvement with per-stage attribution.
5. Full lib + convert suites green apart from the known environment-gated items; every gated/replaced/re-recorded test enumerated in the implementation PR.

## 9. Increment plan (proposed, pending §5)

| Increment | Content | Output effect | Verification |
|---|---|---|---|
| **P2.1** | `FpeChannelOutput`/`FpeMsOutput`/`FpeGroupedOutput` (f64, `E_f` domain, Ld `f64`); orchestrator emits them; frontend consumes them for the FPE arm; IS/MS/PE/SCF/S2 rewritten once per §5 option | changes (deliberate) | q31 hashes identical; FPE envelope/decoder checks re-baselined |
| **P2.2** | Delete the representation lane (`maxScale`/`maxNrg`/`finalShift`/`shiftBits`) and the float `mdct_scale` rule | changes | as above + quantizer smoke |
| **P2.3** | Float-native short-block grouping + Ld in `fpe/output.rs` | none (pure refactor of P2.1 shapes) | structural equality tests |
| **P2.4** | Optional: float TNS autocorrelation (highest risk, separate decision) | TNS decisions may flip | `f6_tns`/`precision` census + envelope |
| **P2.5** | Docs, pin re-record, benchmark report, ADR-0005 supersession closure | — | full verification list |

## 10. What this increment does and does not do

- **Does:** records the ratified owner scope; replaces estimates with a measured consumer/test inventory; fixes the numeric conventions; names the blocking architecture decision; defines acceptance criteria and the increment plan.
- **Does not:** change any numeric code. No `fpe/`, `psy.rs`, `stream_driver.rs`, `intensity.rs`, `pe.rs`, `scf.rs`, `threshold_vbr.rs` or `quant.rs` line is touched; the encoded bitstream is unchanged on both engines; the test suite is unchanged (827/12/12 on this baseline).
- **Explicitly not authorized by this record:** P2.1–P2.5. Following the OD-4/OD-11/OD-12 precedent, implementation begins when the owner records the §5 decision (and, for P2.4, its own sub-decision).
