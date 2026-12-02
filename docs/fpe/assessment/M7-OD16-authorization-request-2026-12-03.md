# M7 OD-16 authorization request — full-orchestration float lane (DRAFT)

**Status:** DRAFT — OWNER DECISION REQUESTED; NOT AUTHORIZED. This document proposes a bounded M7 scope, a decomposition into four sub-milestones, and the first executable step (M7.1). It does not close a gate, accept anything, or authorize implementation. OD-16 would be granted only by an explicit owner statement in the project conversation, recorded per the OD-4 precedent.

**Baseline:** `main @ 7304b1a` (PR #38 merged; FPE is the production default, Q31 remains the selectable numerical reference). Reference platform `aarch64-apple-darwin`, Rust/Cargo 1.99.1.

**Predecessor:** `docs/fpe/assessment/FPE-optimization-and-hardening-plan-2026-12-03.md` (OD-14/OD-15). M7 is the full-orchestration milestone from `docs/fpe/09-implementation-roadmap.md` §M7.

## 1. Why M7

The engine is hybrid: the float lane owns the energy and threshold chain (M3–M6), but the following stages still delegate to Q31:

| Stage | Current call | Roadmap task |
|---|---|---|
| MS energies + MS-Ld | `energy::calc_ms_energies` (`orchestrate.rs:694`) | FPE-7.1 |
| Grouping (short) + grouped MS-Ld | `psy::finish_channel` (`output.rs:100`) | FPE-7.2 |
| TNS detect/encode/sync/overflow | `psy::tns_encode_channel`, `psy::overflow_rescale` | FPE-7.3 |
| Long/short output assembly | `psy::finish_channel` | FPE-7.4 |

M7 floats/owns these stages, which (a) makes the engine genuinely "full FPE", (b) removes the mirror-then-replace double work that currently costs ~+1.6% encode time, and (c) is the last value-arithmetic migration before M8 differential validation.

## 2. Proposed decomposition (four bounded ODs, one-call-site precedent)

M7 as a single change is too large to bound safely. Following the M4.5/M5/M6 precedent (one call site per OD), propose four sub-milestones, each with its own authorization and stop conditions:

| Sub-milestone | Task | Primary call site | Dependency |
|---|---|---|---|
| **M7.1** | Float MS energies + MS-Ld | `orchestrate.rs` MS block | none (M6 done) |
| **M7.2** | Grouped output assembly (short) + grouped MS-Ld | `output.rs::assemble_channel` → `finish_channel` | M7.1 |
| **M7.3** | TNS orchestration integration (detect on repr Q31, encode on f64, sync, active OR, overflow) | `orchestrate.rs` TNS block | M7.1 (MS sink) |
| **M7.4** | Long/short output assembly (maxSfb floor, threshold Ld floor) | `output.rs` | M7.2 |

The owner may authorize them individually or as a bundle; the recommendation is **M7.1 first**, then re-evaluate.

## 3. M7.1 design (the first executable step)

**Objective:** replace the Q31 `energy::calc_ms_energies` call in `fpe/orchestrate.rs` with a native-f64 kernel in `fpe/energy.rs`, preserving the `/4` convention, the cap, the calc_ld long-fresh/short-stale discipline, and the MS-Ld history semantics.

**Translation (`05` §6.6):**
```
M_real[b] = Σ_j ((spec_l[j] + spec_r[j]) / 2)²
S_real[b] = Σ_j ((spec_l[j] − spec_r[j]) / 2)²
mid_f[b]  = M_real[b] · 2^(−2m)        // m = joint element exponent (m_l/m_r)
side_f[b] = S_real[b] · 2^(−2m)
mid_st[b] = fraction_to_stored(min(mid_f[b], MAXVAL_F))
side_st[b] = fraction_to_stored(min(side_f[b], MAXVAL_F))
```
- `calc_ld = (seq != Short)`; long writes fresh `mid_ld`/`side_ld` into `FpeChannel.ms_ld`; short leaves the history stale and reads it out (C parity, unchanged).
- MS-Ld (`05` §6.8): `log2(mid_f)/64`, `≤0 → −1`, guard `≠−1 ? −scale/64 : −1` (no sentinel lift). The `scale` term mirrors the Q31 `2·(min0−4)` correction.
- The stored ints remain the only thing consumed downstream; the float values are internal.

**Files (production allowlist):**
- `rust/src/aac_enc/fpe/energy.rs` (new `calc_ms_energies_f` kernel).
- `rust/src/aac_enc/fpe/orchestrate.rs` (call-site swap, `ms_ld` history write, `MsOutput` assembly).
- Test-only: `rust/src/aac_enc/fpe/tests/` (new `m7_1_ms_energies.rs` suite + `tests/mod.rs` registration).

**Inventory (verified at baseline):**
- The Q31 kernel and its accessors exist (`energy::calc_ms_energies`, `energy::map_spectrum_to_q31`).
- The float spectra (`spec_l`/`spec_r`) and `m_l`/`m_r` are already in scope at the call site.
- The `FpeChannel.ms_ld: [[f64; 64]; 8]` history exists (M2) and is written/read in the MS block.
- `fraction_to_stored` and the `MAXVAL_F` constant exist.

**Expected numerical difference:** the documented M5/M6 boundary law — the float MS energy and Ld are computed in f64 and rounded once at the §7 boundary, where Q31 truncates. Expect the same ±1 stored-LSB class on the stored MS lane, plus possible Ld deltas within the `05` §6.8 envelope. No representation change (`maxScale` stays Q31).

**Predicted movement surfaces (stated up front, no pre-authorization):** the `is_ms` R2.2 monitor signatures, the differential-corpus MS fields, `m4_2`/`s4_step3`/`ac9` MS comparisons, and any pin that reads `MsOutput`. Per the M5/M6 precedent, each movement is recorded with old values retained verbatim and dispositioned by the owner at the stop condition; nothing is rebaselined in the implementation change.

## 4. Validation plan (M7.1)

- New suite `m7_1_ms_energies.rs`: hand-computed `/4` cases, silence/sentinel, long-fresh vs short-stale Ld, cap saturation, history write/read, Q31↔FPE differential with the N-4-style envelope.
- Focused `cargo test --lib fpe::` — predicted `(381 + N_new)/7/10`; the 7 pre-existing pins are the baseline red set.
- Tier-A `cargo test --lib` with the ci.yml skip list — predicted `(761 + N_new)/0/12`.
- `production_baseline` 2/2 (default FPE pins; any movement is a stop condition).
- `bash rust/tools/check-licensing.sh`, `git diff --check` (scoped).
- Stop conditions: any movement outside the declared surfaces, any `production_baseline` movement, any differential-envelope violation, any file outside the allowlist.

## 5. Out of scope (OD-16)

- M7.2–M7.4 (separate ODs).
- M4.6 (tonality absence), M8, and later.
- Any change to Q31 kernels, representation decisions, `sfb.rs`, constants, tolerances, pins, CI, or monitor files.
- Any pin rebaselining.

## 6. Recommendation

1. Authorize **M7.1 only** first (bounded, one call site, test-additive).
2. Run it to a stop condition, then decide M7.2–M7.4 with the measured movement.
3. After M7.4, re-run the full differential and the OD-11 listening phase before any "full FPE" acceptance claim.

**This request does not authorize implementation.** A separate explicit owner statement (OD-16) is required, bounded by this document (or by the owner's chosen sub-scope).