# FPE M4 — Implementation Progress

**Date:** 28 November 2026.
**Branch:** `fpe/m4.1-threshold-init` (created from the verified baseline
completion commit `0ff6983`; baseline branch `fpe/m3-baseline` and annotated
tag `fpe-m3-baseline` untouched).
**M4.1 owner disposition:** **ACCEPT WITH DOCUMENTED LIMITATIONS**
(28 November 2026).
**Scope:** governance/progress record only. This document makes no production
change and authorizes no later stage.

---

## 1. Stage status

| Stage | Task | Status | Evidence |
|---|---|---|---|
| **M4.0** | Governance entry (D1–D4, baseline checkpoint) | **Complete** | [`assessment/M4.0-owner-decision.md`](assessment/M4.0-owner-decision.md); [`M4-baseline-checkpoint-plan.md`](M4-baseline-checkpoint-plan.md) |
| **M4.1** | FPE-4.1a — float threshold initialization | **ACCEPTED WITH DOCUMENTED LIMITATIONS (28 November 2026)** | [`assessment/m4-1-owner-decision.md`](assessment/m4-1-owner-decision.md); [`M4.1-threshold-init-implementation-report.md`](M4.1-threshold-init-implementation-report.md) |
| **M4.2** | A-13 seam — FPE advance-stage mirror | **NOT AUTHORIZED** | — |
| **M4.3** | FPE-4.1b — float clip cap | **NOT AUTHORIZED** | — |
| **M4.4** | FPE-4.2a — float threshold spreading | **NOT AUTHORIZED** | — |
| **M4.5** | FPE-4.2b — float spread energy | **NOT AUTHORIZED** | — |
| **M4.6** | FPE-4.3 — tonality absence + module docs | **NOT AUTHORIZED** | — |
| **M4.7** | N-4/N-5 derived envelope + owner approval | **NOT AUTHORIZED** | — |
| **M4.8** | R2.2-style downstream decision safety | **NOT AUTHORIZED** | — |
| **M4.9** | Multi-frame, boundary, determinism, perf | **NOT AUTHORIZED** | — |
| **M4.10** | Numerical review + owner acceptance | **NOT AUTHORIZED** | — |

M4.1 is the only implementation stage performed. No later stage was started.
M4.1 is **complete and accepted with documented limitations**; M4 as a
milestone is **not** complete.

## 2. M4.1 production change (summary)

- `rust/src/aac_enc/fpe/thresholds.rs`: new
  `init_threshold_f(energy_f) -> f64` returning `E_f · C_RATIO_F`.
- `rust/src/aac_enc/fpe/orchestrate.rs`: the two rescale-site initialization
  calls (left and right) now evaluate the float product on `ws.ef_l/ef_r` and
  call `output::fraction_to_stored` at the established `05` §7 boundary.
- Q31 production files (`psy.rs`, `thresholds.rs`, PE/ATS/S2/S4/S6, driver)
  are unchanged. `PsyEngineKind::default()` remains Q31.

Test-only additions: focused M4.1 suite, N-5 pre-echo propagation extension in
the differential audit, and the corpus coverage assertion. Exact files and
line counts are in the implementation report.

## 3. M4.1 owner acceptance

- **Date:** 28 November 2026.
- **Owner disposition:** **ACCEPT WITH DOCUMENTED LIMITATIONS.**
- **Independent review verdict:** **PASS WITH FINDINGS** — technically ready
  for owner acceptance (findings F-1–F-6).
- **Formal record:**
  [`assessment/m4-1-owner-decision.md`](assessment/m4-1-owner-decision.md).
- **Documentation corrections F-2 and F-3:** completed before acceptance.
  F-2 qualifies the first-frame pre-echo prediction fallback; F-3 distinguishes
  the previously characterized M3 AC-7 aggregates from the M4.1-specific
  byte-baseline and threshold-Ld movement.
- **Status:** M4.1 implementation is complete and accepted with the documented
  limitations. The complete downstream behavior remains **unclassified and
  unaccepted**; classification is reserved for the separately authorized M4.8
  campaign.
- **Authorization:** acceptance of M4.1 does **not** authorize M4.2, any later
  M4 stage, or M4.8.

## 4. Validation snapshot

Commands run from `rust/` unless noted.

| Check | Result |
|---|---|
| `cargo test -p ferrite-aac --lib fpe::tests::m4_1_threshold_init` | **8/8 passed** |
| `cargo test -p ferrite-aac --lib fpe::tests::audit::tests::preecho_reference_matches_q31_control` | **1/1 passed** |
| `cargo test -p ferrite-aac --lib fpe::` | **298 passed / 7 failed** — the seven preserved pins only |
| `cargo test -p ferrite-aac --lib` | **680 passed / 18 failed / 2 ignored** — the documented M3 set (7 pins + 11 Tier-B/environmental blockers) |
| `cargo test -p ferrite-aac --lib production_baseline` | **2/2 passed** |
| Full differential corpus (`fpe31r1_full_corpus_energy_audit`) | 2,662 frames; energy/value/Ld/identity/unsupported failures **all 0** |
| `bash rust/tools/check-licensing.sh` | OK (95 `rust/src` notices; converter clean) |
| `git diff --check` | clean |
| `cargo fmt --check` | documented pre-existing drift only: 98 hunks in the same 8 files as the M3 checkpoint; M4.1-touched files are clean except the pre-existing `tests/mod.rs` hunk |

The seven failing `fpe::` tests are the preserved M3 pins; they were **not**
rebaselined (D4). The aggregate values they observe (357/365 agreeing frames,
129/30 evidence population, 36/1 unsupported findings) were already present in
the M3 AC-7 characterization. M4.1 adds the 11/15 ADTS byte-baseline
differences and the threshold-Ld movement (0.015625 → 0.092295166); the
complete downstream behavior remains unclassified and unaccepted. The eleven
Tier-B/environmental blockers remain the same documented names and are not
waived.

## 5. Open findings carried forward

These findings are carried into the accepted limitations recorded in
[`assessment/m4-1-owner-decision.md`](assessment/m4-1-owner-decision.md);
acceptance does not close or waive them.
1. **Downstream divergence persists, and M4.1 adds movement; unclassified and
   unaccepted.** The aggregate divergences already characterized at the M3
   boundary (M3 AC-7) persist: agreeing frames 357 versus pinned 365, evidence
   population 129 versus pinned 30, unsupported findings 36 versus pinned 1.
   Those are not new M4.1 findings. M4.1 adds 11/15 FPE ADTS byte-baseline
   differences and moves the threshold-Ld maximum from 0.015625 (M3) to
   0.092295166. None of this is resolved, accepted or rebaselined; complete
   downstream behavior remains unclassified, and classification is reserved
   for the separately authorized M4.8 campaign. See the report §6.
2. **Pre-echo amplification.** A ≤1-LSB init difference can be amplified by
   the delegated Q31 pre-echo scale alignment (observed maximum 128 LSB in the
   corpus at `2^(2|Δm|+1)`). The audit predicts the post-pre-echo difference
   from measured state: the prediction is exact from the second frame of a
   fixture onward, while a fixture's first frame uses that frame's own `nm1` as
   a fallback for the missing `prev` cache entry and is not claimed as exact.
   The widenings are counted (8 corpus rows, max term 384, aggregate including
   any first-frame rows), every other tolerance is unchanged, and the observed
   128-LSB maximum remains reproduced.
3. **Short-window pre-echo state is not externally observable per window**
   (only the last window's `nm1` is exported), so the pre-echo propagation
   term is applied to long windows only. The retained `q31_tol` gate covers
   short windows; no short-window threshold failure was observed in the corpus.
4. **The audit's `+1` propagated term can be exceeded by up to 0.5 LSB** at
   exact round-half alignments; the effective gate is
   `max(q31_tol, prop)`, and the corpus required no such row. The kernel stays
   within the plan's derived `C_RATIO·ΔE + 1.5` envelope (measured max raw
   excess 0.496).
5. All M3 limitations (pins, Tier-B blockers, 187 unjudged S4 flips,
   FpeError/A-20, packaging/formatting) remain in force.

## 6. Authorization boundary

M4.1 is complete and **accepted with documented limitations**
([`assessment/m4-1-owner-decision.md`](assessment/m4-1-owner-decision.md)).
**M4.2 and every later M4 stage remain unauthorized**, including M4.8. No
rebaseline, schema/manifest/evidence change, ADR amendment or default-engine
change was made. Acceptance of M4.1 is not authorization to begin another
stage.

## History

- 28 November 2026: M4.1 implemented on `fpe/m4.1-threshold-init`; focused
  tests and N-5 audit extension added; validation snapshot recorded; downstream
  divergence observations escalated; no later stage started.
- 28 November 2026: independent-review documentation corrections F-2
  (first-frame pre-echo fallback qualification) and F-3 (M3 AC-7 aggregates
  versus M4.1-specific downstream movement). Documentation only; no source,
  test, baseline or expected-value change.
- 28 November 2026: independent review recorded **PASS WITH FINDINGS**;
  owner issued **ACCEPT WITH DOCUMENTED LIMITATIONS**; M4.1 implementation,
  tests and documentation committed as one focused change; M4.2+ and M4.8
  remain unauthorized.
