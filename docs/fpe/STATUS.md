# FPE Project Status

**Status date:** 2026-11-29  
**Status authority:** Repository records plus explicitly recorded owner decisions in the current project conversation. Local worktree reports are labelled as such until verified and promoted.

## Overall state

- **Production/default engine:** Q31 remains the production default and numerical reference.
- **FPE:** Incremental implementation/migration; no default-engine promotion.
- **Last accepted milestone:** M4.3 — ACCEPT WITH DOCUMENTED LIMITATIONS.
- **Last known M4.3 integration commit:** `8e8ca4941011c06d793f013ac8fd95a74f6cb2a4` (merge commit). This is a historical project checkpoint, not a substitute for checking the current `origin/main` HEAD.
- **Current task:** M4.4 specification/evidence reconciliation only.
- **M4.4 implementation:** **NOT AUTHORIZED.**
- **M4.5 and later:** Not authorized by the M4.3 acceptance or the M4.4 OD-1/OD-2 decisions.

## Accepted milestones

| Milestone | Owner disposition | Authoritative record | Boundary |
|---|---|---|---|
| M4.1 | ACCEPT WITH DOCUMENTED LIMITATIONS | [m4-1-owner-decision.md](assessment/m4-1-owner-decision.md) | Does not authorize M4.2 or later stages by itself. |
| M4.2 | ACCEPT WITH DOCUMENTED LIMITATIONS | [m4-2-owner-acceptance.md](assessment/m4-2-owner-acceptance.md) | Does not authorize later stages by itself. |
| M4.3 | ACCEPT WITH DOCUMENTED LIMITATIONS | [m4-3-owner-acceptance.md](assessment/m4-3-owner-acceptance.md) | Explicitly does not authorize M4.4 or later stages. |

## M4.4 — current state

**Lifecycle:** Specification remediation / independent-review preparation.  
**Implementation authorization:** **WITHHELD.**

### Owner decisions already made

The owner approved the proposed Rev 2 OD dispositions:

- **OD-1: Option (a), conditionally approved.** Integer-exact Ld comparison in the test/audit path only; numerical rationale and the ≤2 ULP claim must be demonstrated; both affected corpus audits must be rerun; demonstrate that genuine ≥1 stored-LSB divergences cannot be masked; record under D4. No production arithmetic changes, tolerance widening, or unrelated gate changes. If the conditions cannot be demonstrated, retain the blocker and escalate.
- **OD-2: Option (a), approved with preservation conditions.** Apply the documented quarantine approach to the seven identified tests; preserve original assertions and historical expectations verbatim; do not delete tests, rewrite expected values, or silently rebaseline pins; document rationale/provenance and resulting test-count/CI-skip changes; keep `m43_mirror_vs_q31_composite_the_clip_contribution_is_bounded` active.
- These decisions approve only the stated dispositions and conditions. They do **not** accept Rev 3, close the remaining gates, or authorize implementation.

### Artifacts still requiring local verification and promotion

A local agent reported finding an M4.4 Rev 2.1 specification in a worktree named `shiny-moon` and reading an Independent Review 2 report. These files are not yet indexed as tracked canonical artifacts.

Before using them as normative inputs:

1. Verify the exact worktree path and Git status.
2. Verify the specification's exact filename, revision/date, file hash, provenance, and baseline.
3. Locate the complete Independent Review 2 report and all cited supporting logs/experiments.
4. Reconcile Rev 2, Rev 2.1, and any later amendments without choosing by timestamp or model identity.
5. Preserve the selected source files and raw evidence; promote the agreed canonical documents into `docs/fpe/specs/m4.4/` and `docs/fpe/evidence/m4.4/` in a documentation-only change.
6. Update this status file and the index with exact paths, hashes, baselines, review verdict, and limitations.

Until this is complete, the reported Rev 2.1 is **discovered local working material**, not a verified canonical repository specification.

### Remaining gates and authorization

- OD-1 conditions and both corpus reruns must be evidenced.
- OD-2 quarantine implementation and exact CI/test accounting must be independently checked.
- OD-3 implementation-time checks remain mandatory, including current accepted baseline, acceptance-chain presence, all production sample rates and bandwidths, corpus/seed requirements, and stop conditions.
- An independent review of the reconciled amended specification is required.
- A separate explicit owner decision is required before any M4.4 implementation task begins.

## Rules for the next agent

1. Read [INDEX.md](INDEX.md) and this file before searching.
2. Do not search broadly across unrelated worktrees or session history. Start with the exact `shiny-moon` worktree locator from the local handover; if that locator is unavailable, ask for it.
3. Do not modify source, tests, CI, pins, manifests, dependencies, or production behavior during specification/evidence reconciliation.
4. Do not claim the spec is ready, the gates are passed, or M4.4 is authorized until the corresponding evidence and owner decisions exist.
5. Keep Q31 as the production default.
