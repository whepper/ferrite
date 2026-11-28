# FPE M4.2 — Owner Acceptance Record: Accept with Documented Limitations

**Date:** 28 November 2026.
**Authority:** Project owner — explicit decision recorded here.
**Milestone:** FPE M4, stage M4.2 — A-13 composite orchestration mirror.
**Branch:** `fpe/m4.2-orchestration-mirror`; HEAD at decision time
`3cc8ccfc52b156d4d266ce036758d770af22d817` (parent `45f955793b76904a187f134b6471aca620fd3eab`,
the accepted M4.1 tree).
**Preceding acceptance:** M4.1 —
[`m4-1-owner-decision.md`](m4-1-owner-decision.md)
(ACCEPT WITH DOCUMENTED LIMITATIONS, 28 November 2026).

**Disposition: ACCEPT WITH DOCUMENTED LIMITATIONS.**

This is an explicit, conditional owner acceptance. It is **not** unconditional
acceptance, does not close the documented limitations, and does not by itself
start M4.3. M4.3 is separately approved in principle in §7, subject to
preservation of this record.

**Provenance.** The M4.2 milestone was independently reviewed and accepted by
the owner with documented limitations before this record existed. The M4.3
planning specification identified that the acceptance record was not present
in the committed baseline tree; this document remedies that documentation
gap. It preserves an already-made owner decision; it does not create a new
one. (At the time of this record the M4.3 planning specification is a
task-level planning record, not a committed repository file; the committed
M4.3 scope definition is
[`../M4-architecture-and-implementation-plan.md`](../M4-architecture-and-implementation-plan.md)
§6, stage table row M4.3.)

---

## 1. Owner decision

The owner **accepts M4.2 with the documented limitations in §4 and §5**.

Basis:

- Original independent review verdict: **PASS WITH FINDINGS** (findings
  F-01–F-04, §4).
- Subsequent F-01 re-review: **RESOLVED**.
- Final owner recommendation: **ACCEPT WITH DOCUMENTED LIMITATIONS**.
- Implementation evidence at reference commit
  `3cc8ccfc52b156d4d266ce036758d770af22d817` (§2).

## 2. Accepted implementation scope

Accepted as implemented at reference commit
`3cc8ccfc52b156d4d266ce036758d770af22d817`:

- FPE owns `fpe::thresholds::advance_thresholds` — the FPE-owned composite
  orchestration mirror.
- Both intended FPE channel call sites use the FPE-owned orchestration
  mirror (the left and right advance sites in `fpe/orchestrate.rs`).
- Numerical stages remain delegated to the unchanged Q31 kernels; the mirror
  owns only the loop/branch sequencing.
- Q31 remains the reference implementation and the production default.
- No M4.3 or later numerical migration is included in M4.2.

Nothing outside this scope is accepted.

## 3. Independent review

- **Original review verdict: PASS WITH FINDINGS.**
- **F-01 re-review: RESOLVED.**
- **Final owner recommendation: ACCEPT WITH DOCUMENTED LIMITATIONS.**

The review verdict and the F-01 re-review are technical recommendations and
recorded evidence. The acceptance itself is the owner's decision (§1).

## 4. Findings F-01–F-04

Severities and dispositions are recorded exactly as established by the
independent review and the F-01 re-review. This record does not upgrade or
downgrade any severity.

| Finding | Disposition | Record |
|---|---|---|
| **F-01** | **RESOLVED** | Platform-sensitive exact digest assertions are gated to the reference platform (macOS/aarch64, `aarch64-apple-darwin`). Portable assertions remain active on all platforms. Expected digest constants were not changed. |
| **F-02** | **INFO** | The differential matrix compares textually identical orchestration bodies. Hand-derived tests and corpus pins provide additional evidence. |
| **F-03** | **LOW** | No explicit `active = 0` matrix case; fully inactive behavior is covered by corpus pins. |
| **F-04** | **INFO** | Test-only thread-local dispatch instrumentation (`cfg(test)` call counter; no production observability). |

## 5. Remaining limitations

These limitations are part of the acceptance and are not waivers:

1. **Native Linux x86-64 exact-hash validation remains outstanding N-2/M8
   work.** Linux amd64 emulation was exercised, but it is not native hardware
   validation and is not claimed to be.
2. **Seven preserved FPE pin failures remain unchanged** (six `r21b_p0b_*`
   plus `probe_envelope::g1_probe_corpus_aggregate`), handled per D4.
3. **Eleven Tier-B/environmental blockers remain unchanged** — blocked, not
   waived.
4. **Outstanding M3, AC-9, decision-safety and perceptual evidence remains
   outstanding.**
5. **M4.2 does not establish decision safety or perceptual equivalence.**

Historical pins are not rebaselined by this acceptance.

## 6. Owner decision — adopted M4.3 D4 pin-successor policy

This is the adopted **M4.3 D4 pin-successor policy**: the application of M4.0
decision D4
([`M4.0-owner-decision.md`](M4.0-owner-decision.md) §4, historical pins
immutable; successor baselines require explicit approval) to the
M4.2 → M4.3 transition. It is recorded here as an owner decision; no new ADR
or decision number is created for it.

1. M4.2 historical pins are immutable evidence of the accepted M4.2 state.
2. M4.3 must not overwrite, regenerate, or silently update M4.2 pins.
3. M4.3 may introduce separately identified successor evidence after its
   numerical differences have been characterized.
4. Successor pins require explicit owner approval before adoption.
5. Q31 production baseline pins remain unchanged.
6. All comparisons must distinguish:
   - the M4.1 baseline;
   - accepted M4.2 orchestration-mirror behavior;
   - M4.3 float-clipping behavior;
   - Q31 reference behavior.
7. A changed digest is evidence of a changed result, not permission to
   rebaseline.
8. Reproducibility and traceability are preserved across milestones.

## 7. Owner decision — M4.3 authorization boundary

The owner **approves M4.3 in principle**, subject to preservation of this
M4.2 acceptance record.

**Authorized scope:**

- FPE-native f64 clipping kernel (FPE-4.1b, float clip cap).
- Replacement of Q31 clipping delegation only.
- The existing stored threshold lane and the established
  fraction-to-stored boundary.
- Dedicated kernel and integration tests.
- Execution-proof instrumentation.
- Numerical differential and downstream impact characterization.

**Explicitly not authorized:**

- Threshold spreading migration (M4.4).
- Spread-energy migration (M4.5).
- PCM floor migration (M5).
- Pre-echo migration (M6).
- Q31 numerical changes.
- Changes to production default.
- M4.4 or later work.
- Tolerance widening or historical pin replacement.

**Q31 remains the production default.** M4.3 authorization is limited to
clipping; acceptance of M4.3 remains a separate future owner decision.

## 8. Recorded owner decisions vs. technical recommendations

- **Owner decisions:** §1 (M4.2 acceptance), §6 (M4.3 D4 pin-successor
  policy), §7 (M4.3 authorization boundary).
- **Technical recommendations and evidence, not owner decisions:** §3
  (review verdicts), §4 (findings F-01–F-04), §5 (remaining limitations).

## 9. Recording integrity

- This record is documentation only. No source, test, manifest, dependency,
  lockfile, CI configuration, pin, or evidence bundle is changed by it.
- The M4.1 and M4.2 implementations are untouched; no historical roadmap
  document is rewritten. [`../M4-implementation-progress.md`](../M4-implementation-progress.md)
  predates this record and its stage table reflects the pre-M4.2
  authorization state.
- The seven preserved pins, the eleven Tier-B/environmental blockers, the
  M4.2 corpus pins, and the expected digest constants are all unchanged.
- No commit, push, tag, merge, rebase, reset, clean or stash is performed by
  this task; no branch is changed; no M4.3 implementation is started.

## History

- 28 November 2026: M4.2 committed as
  `3cc8ccfc52b156d4d266ce036758d770af22d817` on
  `fpe/m4.2-orchestration-mirror`; independent review recorded
  **PASS WITH FINDINGS** (F-01–F-04); F-01 re-reviewed and **RESOLVED**;
  final owner recommendation **ACCEPT WITH DOCUMENTED LIMITATIONS**; owner
  acceptance preserved in this record; M4.3 D4 pin-successor policy adopted;
  M4.3 approved in principle, limited to clipping, subject to preservation of
  this record.
