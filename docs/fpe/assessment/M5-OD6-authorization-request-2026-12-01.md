# FPE M5 — OD-6 Bounded Authorization Request (PCM-floor call site)

**Date:** 2026-12-01
**Lifecycle:** **DRAFT — OWNER DECISION REQUESTED; NOT AUTHORIZED**
**Public documentation baseline:** `main @ 9012740` (PR #26 merge; `rust/` identical to the executed M4.5 implementation commit)
**Last accepted milestone:** M4.4 — ACCEPT WITH DOCUMENTED LIMITATIONS (owner decision 2026-12-01, [owner acceptance record](M4.4-owner-acceptance-2026-12-01.md))
**Implemented, unaccepted milestones:** M4.5 (OD-5, bounded; acceptance deferred to the post-M6 bundle)
**Production/default engine:** Q31 (unchanged by this request)
**Precedent:** [M4.5 OD-5 authorization request](M4.5-OD5-authorization-request-2026-12-01.md), granted 1 Dec 2026, and the [M4.5 implementation report](M4.5-spread-energy-implementation-report.md) — proportionate: one call-site swap, no work packages, no gates, no acceptance record.

**Naming note:** the PCM-floor stage is **M5 (FPE-5.1)** in the M4 plan §6 stage list, the module docs (`fpe/thresholds.rs`), and the M4.5 request §2.1 ("M5 scope"). **M4.6 is a different roadmap item** (FPE-4.3 — tonality absence + module docs, doc/test only) and is neither touched nor authorized by this request.

---

## 1. Decision requested

The owner is asked to decide **OD-6: a bounded authorization to swap only the PCM-floor call site** in the FPE advance-thresholds composite mirror (`fpe::thresholds::advance_thresholds`) from Q31 delegation (`thresholds::apply_pcm_floor`) to the float lane, per §2. This is an authorization request, not an authorization record: until a separate explicit owner decision is recorded, **M5 implementation remains NOT AUTHORIZED**.

## 2. Scope — the PCM-floor call site and the exact file allowlist

### 2.1 The call site

The PCM-floor stage is the third stage of the per-window loop in
`fpe::thresholds::advance_thresholds` (after M4.4 threshold spreading, before
the pre-echo control), currently:

```rust
apply_pcm_floor(&mut thr[w], conf.pcm_quant_q31(), &mut energy_shift);
```

with the per-channel `energy_shift` accumulation owned by the mirror
(`let mut energy_shift = 2 * mdct_scale;` before the window loop, exactly as
in the Q31 composite). Under OD-6 this stage becomes the FPE-native float
floor per `docs/fpe/05` §6.4:

- **Fraction restart:** each stored post-spreading threshold is read as its
  exact Q31 fraction image (`05` §1.3; every `i32` is exact in f64 and the
  `/2^31` exponent shift rounds nowhere) — not a re-derived float value.
- **Floor law:** `T_f[b] = max(T_f[b]/16.0, pcm_f[b]·2^(∓shift))` — the
  fraction `/16.0` keeps the sub-LSB bits the C `>> THR_SHIFTBITS` truncates
  (documented ≤ +1 stored LSB difference at the single `05` §7 boundary:
  round-to-nearest of `st/16` vs the Q31 `st >> 4` differ exactly where the
  stored threshold's value mod 16 is ≥ 8, e.g. 52010 → 3250.625 → FPE 3251
  vs Q31 3250).
- **energyShift accumulation in the float domain:** the accumulator keeps
  its exact integer semantics — starts at `2·m`, `+= PCM_QUANT_THR_SCALE
  (16)` per window, with the C `min(31, …)` caps at the same points and the
  same sign branches (`05` §6.4: `es ≥ 0` → `es = min(31, es)`, `floor_f =
  pcm_f·2^(−es)`; `es < 0` → `es = min(31, −es)`, `floor_f = pcm_f·2^(+es)`)
  — but the floor **value** is computed in f64 from the tabulated fraction
  accessor, with the single `fraction_to_stored` boundary per band. The
  exact power-of-two scaling (`2f64.powi`) is bit-exact for every reachable
  integer shift, as in `clip_cap_f`.
- **Full-window iteration preserved:** the Q31 floor runs over the whole
  window slice (inactive tail included, zipped against the pcm table);
  the float kernel must do the same — the inactive tail stays floor-driven
  exactly as in Q31.

### 2.2 Inventory — what exists; nothing must be added

- **`SfbConfig::pcm_quant()` already exists** (`rust/src/aac_enc/sfb.rs:432`)
  as the tabulated f64 per-band floor — constructed (`sfb.rs:301-303`) as the
  exact `/2^31` image of `pcm_quant_q31()` (itself `width ·
  PCM_QUANT_NOISE_Q31`), and already byte-match gated against the stored
  table in the `fpe/constants.rs` tests (`pcm_noise_constant_reproduces_per_band_floors_exactly`,
  48 kHz) — exactly the position `mask_factors_spr()` held for M4.5. **No
  accessor must be added; `sfb.rs` is not touched.** The float lane consumes
  the tabulated accessor and never recomputes the floor in float.
- **`PCM_NOISE_F` exists** (`fpe/constants.rs:54`) for the constants tests;
  the kernel itself consumes only `pcm_quant()`.
- What M5 actually adds is therefore only the **FPE-native kernel
  `apply_pcm_floor_f`** (in `fpe/thresholds.rs`), the call-site swap, and the
  test suite.

### 2.3 Exact file allowlist

**Production — exactly one file:**

- `rust/src/aac_enc/fpe/thresholds.rs` — the new `apply_pcm_floor_f` kernel;
  the PCM-floor call-site swap in `advance_thresholds` (§2.1); the
  `conf.pcm_quant()` binding; removal of the `apply_pcm_floor` delegation
  from the FPE path only; an additive `cfg(test)` hook (a floor-lane call
  counter in the existing `test_hooks` style) if dispatch counts need
  separating; the module-doc update.

**Test-only — additive changes only:**

- `rust/src/aac_enc/fpe/tests/m5_pcm_floor.rs` — new focused M5 suite.
- `rust/src/aac_enc/fpe/tests/mod.rs` — module registration only.

No other production, test, CI, workflow, monitor, manifest, dependency,
pin, tolerance, or documentation path is in scope. The exact diff must be
checked against this allowlist before any commit.

## 3. What stays untouched

- The **Q31 kernel** `thresholds::apply_pcm_floor` (`rust/src/aac_enc/thresholds.rs:167-181`),
  `shift_int`, `PCM_QUANT_THR_SCALE`, `THR_SHIFTBITS` — read-only; Q31 stays
  the production default and numerical reference. The Q31 composite
  (`psy.rs`) and `sfb.rs` are untouched.
- All other FPE stages: threshold init (M4.1), the mirror orchestration
  (M4.2), the clip cap (M4.3), threshold spreading (M4.4), spread energy
  (M4.5), and the **pre-echo delegation** (`PreEchoState`, M6 scope) — the
  STOP-before/START-after discipline, `set_enabled(true)`, LFE handling and
  window iteration order are unchanged.
- **M4.6 (FPE-4.3 tonality absence, doc/test only) and M6+** — neither
  touched nor authorized by this request.
- The OD-2 quarantine (seven approved tests, `#[ignore]` count 10, original
  assertions verbatim), the seven R2.2 baseline pins, the baseline monitor
  (`.github/scripts/ci-baseline-monitor.sh`, its signature list and the
  22-rule CI skip list), CI workflows, tolerances (`q31_tol`, `tol_ld`, all
  `LdClass` comparisons), and any default-engine promotion.

## 4. Test and validation plan

### 4.1 Predicted counts, anchored to the executed baseline

Executed M4.5 baseline at `main @ 9012740` (`rust/` identical to the
implementation commit; reference platform): focused **357/7/10** (the same
7 pre-existing pins), Tier-A **735/0/12** with 22 CI skips, M4.4 suite
**34/34**, M4.5 suite **10/10**, m4_3 **16/16**, m4_2 **4 passed / 5
ignored**, production_baseline **2/2**.

- Focused predicted **(357 + N_new)/7/10**; Tier-A predicted
  **(735 + N_new)/0/12**; the 7 focused failures remain the same
  pre-existing pins; `#[ignore]` unchanged at 10; CI skips unchanged at
  22; M4.4 34/34, M4.5 10/10, m4_3 16/16, production_baseline 2/2 must stay
  green and unchanged in count. **Any count discrepancy is a stop
  condition** (escalated to the owner with evidence, per the M4.5 §4
  precedent — not silently dispositioned).
- **`N_new` estimate: 10–14** (fixed at implementation). Reasoning: the M4.5
  suite landed at 10 (predicted 8–12) covering dispatch accounting,
  value-level delegation discriminability, Q31-path isolation, all-rates
  factor byte-match, copy/fixpoint/boundary cases, table chains,
  determinism and a realized-maxima matrix. M5 carries the same categories
  plus a dimension M4.5 lacked — the **shift law** (negative-branch
  normalization with its `es → min(31, −es)` mutation, the 31 cap, and
  accumulation across windows) and the **`/16` vs `>>4` boundary** — which
  need roughly two to four additional tests over the M4.5 shape.
- Suite content (modelled on `m4_4`/`m4_5`): two-lane dispatch accounting;
  a **value-level** Q31-delegation discriminability test (Gate 10 B-1
  lesson: exact stored values of both engines on identical state — a
  `st mod 16 ≥ 8` input where `round(st/16) = (st>>4) + 1`); Q31-path
  isolation; `pcm_quant()` all-rates byte-match (F3-style, extending the
  48 kHz `constants.rs` gate, as M4.5 did for `mask_factors_spr`); the
  shift-branch/cap/accumulation law against the Q31 kernel on identical
  accumulator trajectories; the exact-half-fraction boundary case;
  full-window/inactive-tail handling; determinism double-run; a
  mirror-characterization matrix with **recorded realized maxima and a
  non-vacuity assertion** (H-1 lesson) over an `m` sweep covering both
  sign branches and the cap.

### 4.2 Expected pin-movement surfaces — stated up front

The floor touches **every band of every window**, so downstream movement
is more likely than at M4.5 (which touched one lane of one stage). The
known surfaces, with the disposition route for each — **documented
re-record with old values retained, or in-place re-characterization to
the recorded M5 law, per the M4.4-Addendum-2/M4.5 precedent, in every case
subject to owner disposition at the stop condition** (this request
pre-authorizes nothing):

| Surface | Status today | Expected under the swap | Disposition route |
|---|---|---|---|
| `m4_3_clip_cap` characterization matrix (active, 16/16) | below-cap thresholds bit-exact; LFE deltas 0/+1; non-LFE ±4 tripwire | plausibly moves (`T_f/16` vs `>>4` adds ≤ +1 at `st mod 16 ≥ 8`; the ±4 tripwire may see the extra term) | in-place re-characterization to the recorded M5 law, owner disposition at the stop condition (exact M4.5 §4.1 precedent; test stays active) |
| `m4_4` exact-value mirror cases (active, 34/34) | §5.7 A/B/C and the mask-direction case assert exact post-floor stored values | A/B/C expected to survive (their seeds are exact multiples of 16 post-floor, e.g. 1008/16 = 63); the mask-direction bands plausibly move (52010 → 3250 vs 3251); the realized-maxima matrix's recorded threshold-lane 1 LSB plausibly grows to 2 | documented re-record of the affected pinned values with old values retained; owner disposition at the stop condition |
| `m42_pcm_floor_energy_shift_accumulates_per_window` (active) | asserts the accumulated-shift floor with zero thresholds | **expected to stay green** (zero thresholds → the floor term is an exact power-of-two scaling of the stored pcm table — bit-exact); verified at implementation | none expected; any failure is a stop condition |
| `probe_envelope::g1_maximum_rows` (Tier-A, re-recorded at M4.5) | overall max = `probe-narrow-48k` f11 Spread-kind b44, util 0.162162 | threshold-row deltas grow ≤ +1 → the max-utilisation row plausibly moves again | documented re-record with old values retained (PR #23 classification pattern; the M4.5 re-record is itself the precedent); owner disposition at the stop condition |
| `is_ms` R2.2 monitor pins + sentinel signatures (already failing; skipped in Tier-A; informational monitor) | 7 known pins; M4.4 moved five `is_ms` signatures, M4.5 moved the sentinel counts | plausibly move again (floor → thresholds → S4 → IS/MS decisions) | **monitor, pins and skip list untouched**; movement recorded as a finding for the established review path; never a silent rebaseline |
| corpus/audit value rows | within the retained `q31_tol` gate for thresholds; widenings 0 | expected to stay green within tolerance; utilisation maxima move | record realized values in the suite/report; widenings target 0 |

`SPREAD`/`FLOOR`-chain tolerance work (M4.7 envelope) is not part of this
request; the retained `q31_tol` gate continues to bound the threshold lane.

## 5. Acceptance boundary

- Implementation is authorized **only on an explicit owner grant of OD-6**
  recorded as a separate decision; this request authorizes nothing by
  itself. OD-6 would be an implementation authorization only — not
  acceptance, closing no gate.
- **Acceptance and independent review of M5 are deferred to the post-M6
  bundle** per the owner's standing direction (M4.5 precedent): no
  standalone M5 acceptance record and no M5 independent review is created
  at implementation time; M5 evidence is registered and rolled into the
  post-M6 bundle.
- Q31 remains the production default throughout; an OD-6 grant does not
  authorize M4.6 (a separate doc/test-only milestone), M6 (pre-echo), or
  any default-engine promotion.

## 6. Proposed owner decision record

Do not treat a draft, PR approval, merge, or review verdict as
authorization; the owner replaces this section only through a separate
explicit decision record.

**Decision:** OD-6 DECISION PENDING
**OD-6:** WITHHELD
**Authorized scope:** NONE
**Conditions:** a separate explicit OD-6 owner decision is required before
any M5 implementation begins; the allowlist in §2.3 bounds that scope if
granted; the §4.2 movement surfaces are dispositioned only through owner
decisions at the stop condition.

## 7. Governing records

- Translation spec: `docs/fpe/05-floating-point-translation-spec.md` §6.4
  (spreading + PCM floor + spread energy; the float floor law and the
  `T_f/16.0` note), §7 (output boundary).
- M4 plan: `docs/fpe/M4-architecture-and-implementation-plan.md` §6 stage
  table (M5 = PCM-floor call site; M4.6 = FPE-4.3 tonality absence), §9
  stage-9 row (`apply_pcm_floor` delegated inside the mirror; M5 floats it;
  the `energyShift` accumulation lives in the mirror).
- M4.5 OD-5 request (direct precedent):
  [M4.5-OD5-authorization-request-2026-12-01.md](M4.5-OD5-authorization-request-2026-12-01.md).
- M4.5 implementation report (stop-condition and movement-disposition
  precedent): [M4.5-spread-energy-implementation-report.md](M4.5-spread-energy-implementation-report.md).
- M4.4 owner acceptance (boundary):
  [M4.4-owner-acceptance-2026-12-01.md](M4.4-owner-acceptance-2026-12-01.md).
- Current status and authority boundary: `docs/fpe/STATUS.md`,
  `docs/fpe/INDEX.md`.

**Current authority statement:** Q31 remains the production default; M4.4
is the last accepted milestone; M4.5 is implemented (OD-5) with acceptance
deferred; **M5 remains NOT AUTHORIZED and OD-6 remains WITHHELD pending a
separate explicit owner decision.**
