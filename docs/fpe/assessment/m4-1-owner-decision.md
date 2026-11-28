# FPE M4.1 — Owner Decision Record: Accept with Documented Limitations

**Date:** 28 November 2026.
**Authority:** Project owner — explicit decision recorded here.
**Milestone:** FPE M4, stage M4.1 (task FPE-4.1a, float threshold
initialization).
**Branch:** `fpe/m4.1-threshold-init`; base and HEAD at decision time
`0ff6983` (M3 baseline completion commit).
**M3 baseline:** branch `fpe/m3-baseline`; annotated tag `fpe-m3-baseline`
(tag object `7956349`) → commit `26df237` — untouched by this decision.

**Disposition: ACCEPT WITH DOCUMENTED LIMITATIONS.**

This is an explicit, conditional owner acceptance. It is **not** unconditional
acceptance, does not close the documented divergences, and does not authorize
any later M4 stage.

---

## 1. Decision

The owner **accepts M4.1 with the documented limitations in §3**.

Basis:

- Independent M4.1 technical review verdict: **PASS WITH FINDINGS —
  technically ready for owner acceptance**.
- Focused M4.1 implementation and validation evidence
  ([`../M4.1-threshold-init-implementation-report.md`](../M4.1-threshold-init-implementation-report.md)).
- Independent review findings F-1–F-6, including the F-2 and F-3
  documentation corrections completed before this decision.
- Baseline provenance: M3 checkpoint `0ff6983`; M3 branch/tag unchanged.

## 2. Accepted scope

The owner accepts only the following M4.1 scope:

- Floating-point threshold initialization.
- `init_threshold_f(E_f) = E_f * C_RATIO_F` in the FPE fraction domain.
- Both left and right FPE rescale initialization sites.
- The established `fraction_to_stored` boundary conversion.
- The numerical characterization and reproducibility evidence recorded for
  M4.1.
- The independently verified mathematical attribution of the 128-LSB
  pre-echo amplification.

Nothing outside this scope is accepted.

## 3. Explicit limitations

1. **Q31 remains the authoritative default engine.** No Q31 production
   behavior was changed.
2. **FPE initialization differs from Q31 rounding** in the documented sub-LSB
   and half-LSB cases.
3. **Pre-echo scale alignment can amplify a one-LSB state difference.** The
   observed maximum is 128 LSB.
4. **The corpus pre-echo prediction is exact from the second frame onward.**
   First-frame predictions use the documented `nm1` fallback and are
   approximate.
5. **The eight widenings and maximum term of 384 are aggregate values** and are
   not uniformly exact.
6. **Short-window pre-echo state is not independently observable per window**
   in the current audit.
7. **The M3 AC-7 aggregate divergences persist:** 357/365 agreeing frames,
   129/30 evidence population, 36/1 unsupported findings.
8. **M4.1 additionally exhibits 11/15 changed FPE ADTS byte baselines** and
   threshold-Ld movement from 0.015625 to 0.092295166.
9. **The complete downstream behavior remains unclassified and unaccepted.**
   Classification is reserved for the separately authorized M4.8 campaign.
10. **No perceptual equivalence or coding-decision safety claim is made.**
11. **The existing seven baseline assertions remain unchanged and failing
    where documented.**
12. **Existing formatting drift and other previously recorded limitations
    remain documented.**

These limitations are part of the acceptance and are not waivers. Historical
pins are not rebaselined.

## 4. Independent review reference

**Review:** independent M4.1 technical review, 28 November 2026.
**Verdict:** **PASS WITH FINDINGS — technically ready for owner acceptance.**
**Findings:** F-1 through F-6.

| Finding | Disposition in this record |
|---|---|
| **F-1** | Recorded by the independent review; acknowledged. Not blocking per the PASS WITH FINDINGS verdict. This record does not paraphrase it. |
| **F-2** | Documentation corrected before this decision: first-frame pre-echo audit fallback precision qualified (exact from frame 2; first-frame `nm1` fallback approximate; aggregate widenings/384 not uniformly exact). |
| **F-3** | Documentation corrected before this decision: previously characterized M3 AC-7 aggregates distinguished from the M4.1-specific byte-baseline and threshold-Ld movement. |
| **F-4** | Recorded by the independent review; acknowledged. Not blocking per the PASS WITH FINDINGS verdict. This record does not paraphrase it. |
| **F-5** | Recorded by the independent review; acknowledged. Not blocking per the PASS WITH FINDINGS verdict. This record does not paraphrase it. |
| **F-6** | Recorded by the independent review; acknowledged. Not blocking per the PASS WITH FINDINGS verdict. This record does not paraphrase it. |

The independent review remains the authoritative record for F-1 and F-4–F-6.
F-2 and F-3 corrections are recorded in
[`../M4.1-threshold-init-implementation-report.md`](../M4.1-threshold-init-implementation-report.md)
and [`../M4-implementation-progress.md`](../M4-implementation-progress.md).

## 5. Authorization boundary

- **M4.1: ACCEPTED WITH DOCUMENTED LIMITATIONS.**
- **M4.2: NOT AUTHORIZED.**
- **All subsequent M4 stages: NOT AUTHORIZED.**
- **M4.8: NOT AUTHORIZED.**

Acceptance of M4.1 must not be interpreted as authorization to begin another
stage. No default-engine change, no FPE-default promotion, no Stage-2 work, no
tuning/threshold/tolerance change, no rebaseline and no ADR amendment is
authorized by this decision.

## 6. Recording integrity

- The M4.1 implementation, tests and documentation are committed together as
  one focused commit on `fpe/m4.1-threshold-init`.
- No push, tag creation/movement, merge, rebase, reset, clean or stash is
  performed by this task.
- `main` is not modified; `fpe/m3-baseline` and `fpe-m3-baseline` remain at
  their established values.
- No Q31 production file, baseline pin, expected value, evidence bundle,
  manifest or lockfile is changed by this decision.

## History

- 28 November 2026: independent review recorded PASS WITH FINDINGS; F-2/F-3
  documentation corrections completed; owner decision issued:
  **ACCEPT WITH DOCUMENTED LIMITATIONS**; M4.1 committed as one focused change;
  M4.2+ remain unauthorized.
