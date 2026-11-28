# FPE M4.3 — Owner Acceptance Record: Accept with Documented Limitations

**Date:** 28 November 2026.
**Authority:** Project owner — explicit decision recorded here.
**Milestone:** FPE M4, stage M4.3 (FPE-native `f64` clip cap, task FPE-4.1b).
**Branch:** `fpe/m4.3-float-clip-cap`; base `bacbefb`
(accepted M4.2 tree, parent of this stage's commit).
**Preceding acceptance:** M4.2 —
[`m4-2-owner-acceptance.md`](m4-2-owner-acceptance.md)
(ACCEPT WITH DOCUMENTED LIMITATIONS, 28 November 2026).

## 1. Owner decision

The owner **accepts M4.3 with the documented limitations in §4**.

**Disposition: ACCEPT WITH DOCUMENTED LIMITATIONS.**

This is an explicit, conditional owner acceptance. It is **not** unconditional
acceptance, does not close the documented limitations, and does not by itself
authorize M4.4 or any later stage.

## 2. Accepted scope

The owner accepts only the following M4.3 scope:

- FPE-native `f64` clipping kernel `clip_cap_f`.
- Replacement of Q31 clipping delegation in the FPE threshold mirror.
- Existing stored-threshold input lane and `fraction_to_stored` boundary.
- Long/short headroom semantics.
- Documented maximum +1 stored-LSB difference on capped bands (the documented
  M4.3 numerical difference; the Q31 arithmetic-shift floor remains the
  numerical reference).
- Release-active `mdct_scale` invariant guard.
- Remaining threshold-advance stages continue delegating to the unchanged Q31
  kernels.
- Q31 remains the production default and numerical reference.

Nothing outside this scope is accepted.

## 3. Evidence

- Independent M4.3 implementation review verdict: **PASS WITH FINDINGS**; all
  three findings remediated and independently verified (**remediation
  verification: PASS**).
- 16 M4.3 focused tests passing in debug and release
  (`rust/src/aac_enc/fpe/tests/m4_3_clip_cap.rs`).
- 698 passed / 0 failed in the CI self-contained library suite under the
  workflow skip list; the seven known R2.2 baseline failures remain unchanged
  and CI-skipped.
- 19/19 production ADTS fixtures byte-identical.
- Historical M4.2 acceptance record restored from commit `e8b191e` and
  SHA-256 verified:
  `b3ec8cce8670ca734900d21005b4d05f703dff596f31a137049bf7e7efc2aac6`
  ([`m4-2-owner-acceptance.md`](m4-2-owner-acceptance.md)).

**This evidence is M4.3-specific and stage-scoped. It is not a universal
decision-safety, bit-exactness or perceptual-equivalence claim for the encoder
as a whole; the Q31 kernels remain the production default and numerical
reference for every delegated stage.**

## 4. Explicit limitations

- Q31 remains the production default.
- The seven known R2.2 baseline failures remain, unchanged in classification
  and CI disposition.
- Native Linux x86-64 exact-hash validation remains outstanding N-2/M8 work.
- No universal decision-safety or perceptual-equivalence claim is made or
  implied by this acceptance.
- M4.3 successor pins have not been adopted.
- M4.4 and later milestones are **NOT AUTHORIZED** by this decision.

## 5. Authorization boundary

- **M4.3: ACCEPTED WITH DOCUMENTED LIMITATIONS.**
- **M4.4 and all subsequent M4 stages: NOT AUTHORIZED.**
- No default-engine change, no FPE-default promotion, no rebaseline, no ADR
  amendment and no historical pin change is authorized by this decision.

## 6. Recording integrity

- The M4.3 implementation, tests and this record are committed together as one
  focused commit on `fpe/m4.3-float-clip-cap`.
- No push, tag creation/movement, merge, rebase, reset, clean or stash is
  performed by this task.
- No Q31 production file, baseline pin, expected value, evidence bundle,
  manifest or lockfile is changed by this decision.
- The final M4.3 commit hash is recorded in the completion report, not in this
  document (which precedes the commit it records).

## History

- 28 November 2026: independent review recorded PASS WITH FINDINGS; all three
  findings remediated and verified; owner decision issued:
  **ACCEPT WITH DOCUMENTED LIMITATIONS**.
