# FPE Project Status

**Status date:** 2026-11-29  
**Status authority:** Repository records plus explicitly recorded owner decisions in the current project conversation. Local worktree reports are labelled as such until verified and promoted.

## Overall state

- **Production/default engine:** Q31 remains the production default and numerical reference.
- **FPE:** Incremental implementation/migration; no default-engine promotion.
- **Last accepted milestone:** M4.3 — ACCEPT WITH DOCUMENTED LIMITATIONS.
- **Last known M4.3 integration commit:** `8e8ca4941011c06d793f013ac8fd95a74f6cb2a4` (historical M4.3 merge commit).
- **Current repository baseline:** `main @ e838563fb1982789e881a7d1adee9aeba6345380` (after PR #13).
- **M4.4 candidate/evidence registration:** PR #11, merge commit `8c3aaab346ce8dd98963e42e5a858a64dfc1cbd1`.
- **Next task:** execute planning-only WP0 preflight and numerical feasibility planning per [M4.4 evidence work plan](assessment/M4.4-evidence-work-plan.md); no implementation.
- **M4.4 implementation:** **NOT AUTHORIZED.**
- **M4.5 and later:** Not authorized by the M4.3 acceptance or the M4.4 OD-1/OD-2 decisions.

## M4.4 evidence work plan

A proposed planning-only work plan is registered at [assessment/M4.4-evidence-work-plan.md](assessment/M4.4-evidence-work-plan.md). It decomposes the outstanding obligations into WP0–WP9, with dependencies, exact deliverables, and stop conditions. The highest-risk OD-1 obligations (full-domain exact recovery and the separate ≤2 ULP claim) are front-loaded before any implementation authorization request. This plan is not a specification amendment, does not close any gate, and does not authorize implementation. **OD-4 remains withheld; Q31 remains the production default; M4.3 remains the last accepted milestone.**

## Private FPE Workbench

The private companion repository [`whepper/ferrite-fpe-workbench`](https://github.com/whepper/ferrite-fpe-workbench) was initialized with archival commit `c6a90d86a1f589b294e2296dbc83417d3d5ba7f6`.

Its purpose is to preserve historical FPE drafts, original candidate artifacts, independent reviews, remediation reports, decision-support records, and experimental evidence with verifiable provenance. The initial archive contains 12 artifacts plus `README.md`, `MANIFEST.md`, and `SHA256SUMS`; all 14 manifest entries passed SHA-256 verification at archive creation.

The repositories have separate authority:

- **Public Ferrite** is authoritative for accepted project state, tracked specifications and decisions, implementation, milestone status, and explicit implementation authorization.
- **Private FPE Workbench** is authoritative as an archive of the retained historical/working copies and their provenance. It does not supersede public Ferrite records, establish owner acceptance, close validation gates, or authorize implementation.
- Where copies differ, preserve both and use the workbench manifest to establish provenance. Do not silently replace a public registered artifact with an archived original or vice versa.

For future worktree synchronization, inspect full Git status and target-commit path collisions first. Preserve and hash-verify colliding untracked artifacts in the private workbench before checkout; never force, reset, clean, delete, rename, or overwrite them. Retain temporary backups until post-sync verification is complete.

This repository separation does not alter milestone status or authorization. **Q31 remains the production default; M4.3 remains the last accepted milestone; M4.4 implementation remains NOT AUTHORIZED; OD-4 remains withheld.**

## Latest worktree synchronization

The local `shiny-moon` worktree was synchronized to public Ferrite commit `f8bd2a9ecbcfa5d5c58b35da5f39028bf27bbec4` on 29 November 2026.

- Before: detached at `de2632881533c5f631095d33c1d78fa930c1aaef`, with 14 untracked files and no tracked modifications or staged changes.
- After: detached at the exact target commit, with a clean worktree and no tracked modifications or staged changes.
- Preservation: all 14 original untracked files were retained in local `stash@{0}`, stash commit `061dd7e1209a805ff257d4b3bc04fe715f894e19`; it was not applied or dropped.
- Integrity: all 12 FPE documents in the stash matched the private workbench archive's committed SHA256SUMS; all 14 stashed files matched their pre-stash hashes.
- No source, test, CI, manifest, pin, dependency, or production changes were made. No commit or push was made as part of the local synchronization.

This records the local handover report; the stash exists in the user's local clone and is not part of this public repository.

## Accepted milestones

| Milestone | Owner disposition | Authoritative record | Boundary |
|---|---|---|---|
| M4.1 | ACCEPT WITH DOCUMENTED LIMITATIONS | [m4-1-owner-decision.md](assessment/m4-1-owner-decision.md) | Does not authorize M4.2 or later stages by itself. |
| M4.2 | ACCEPT WITH DOCUMENTED LIMITATIONS | [m4-2-owner-acceptance.md](assessment/m4-2-owner-acceptance.md) | Does not authorize later stages by itself. |
| M4.3 | ACCEPT WITH DOCUMENTED LIMITATIONS | [m4-3-owner-acceptance.md](assessment/m4-3-owner-acceptance.md) | Explicitly does not authorize M4.4 or later stages. |

## M4.4 — current state

**Lifecycle:** Reviewed specification candidate; outstanding numerical, test, and configuration evidence gates remain open.  
**Implementation authorization:** **WITHHELD.**

### Owner decisions already made

The owner approved the proposed Rev 2 OD dispositions:

- **OD-1: Option (a), conditionally approved.** Integer-exact Ld comparison in the test/audit path only; numerical rationale and the ≤2 ULP claim must be demonstrated; both affected corpus audits must be rerun; demonstrate that genuine ≥1 stored-LSB divergences cannot be masked; record under D4. No production arithmetic changes, tolerance widening, or unrelated gate changes. If the conditions cannot be demonstrated, retain the blocker and escalate.
- **OD-2: Option (a), approved with preservation conditions.** Apply the documented quarantine approach to the seven identified tests; preserve original assertions and historical expectations verbatim; do not delete tests, rewrite expected values, or silently rebaseline pins; document rationale/provenance and resulting test-count/CI-skip changes; keep `m43_mirror_vs_q31_composite_the_clip_contribution_is_bounded` active.
- These decisions approve only the stated dispositions and conditions. They do **not** accept Rev 3, close the remaining gates, or authorize implementation.

### Registered candidate and review status

- **Current candidate:** Rev 3.3, SHA-256
  `537715aa92a41a8abc60fdb9fb3bf79f487477c40ac95946435195b177ac105a` (public tracked file; archived local original: `1094c34813445537d8f1144660537f14a1e1369c97207d6f1c4bd69498f2d3bf`).
- **Lifecycle:** REVIEWED — focused consistency check completed; PASS with one
  minor editorial note. The check confirms the F-01–F-03 corrections and
  preserves the outstanding evidence obligations. It is not an independent
  Mistral review and is not owner acceptance.
- **Independent review:** Mistral's Rev 3.2 review returned **PASS WITH
  FINDINGS** (no BLOCKER/HIGH/MEDIUM findings). That verdict applies to Rev 3.2
  only; no verdict transfers to Rev 3.3.
- **Rev 3.3 remediation report:** SHA-256
  `c7eba4367232199c526e2410441029ce19b8c9f2ba7008cf3ad073359c7b4873` (public tracked file; archived local original: `82a74be241c963b3a2a1c85990f919cb138197a1bbcd572df3a8a3ad7e0ba6c5`).
- **Owner decisions:** OD-1 and OD-2 are recorded in the preserved owner-decision
  artifact. Their conditions remain binding. OD-4 remains withheld.
- **Registration baseline:** this documentation-only registration is based on
  `main @ 8c3aaab346ce8dd98963e42e5a858a64dfc1cbd1` (PR #11 merge). Historical M4.4 analysis and review
  records correctly retain their earlier `8e8ca49` baseline.

### Registered M4.4 evidence

The index lists the current specification, the completed Rev 3.3 focused
consistency review and its review-status addendum, the editorial remediation
report, the Rev 3.2 predecessor, the Rev 3.2 Mistral review, the OD-1/OD-2
owner decision, and the Rev 3.2 consistency/remediation/closure records. The
focused review is a consistency review only; it does not close numerical or
implementation-validation gates. All four supporting originals newly supplied
for this audit were SHA-256 verified against the values in the Rev 3.3
remediation report before registration.

### Remaining gates and authorization

- **Gate 4 / OD-1:** full-domain recovery-invariant demonstration over
  `D = 0..=2^31−1`; ≤ 2 ULP demonstration under a defined reference; both
  affected corpus-audit reruns; no-masking/boundary probes; D4 record. If any
  condition cannot be demonstrated, retain the blocker and escalate.
- **Gate 8 / OD-2:** apply the seven-test quarantine with original assertions
  and historical expectations preserved verbatim; report exact test-count and
  CI-skip changes; re-verify the failure set at implementation time.
- **OD-3:** complete the all-production-sample-rate and all-production-
  bandwidth K12 sweep and all other implementation-time re-verification.
- **Gate 10:** implementation-time independent numerical review of the actual
  implementation/evidence bundle remains required before owner acceptance.
- **OD-4:** separate explicit owner authorization against the completed M4.3
  evidence remains required before any M4.4 implementation task.

**No implementation work is authorized by this registration.** Q31 remains
the production default. M4.3 remains the last accepted milestone. M4.5 and
later remain unauthorized.

## Rules for the next agent

1. Read [INDEX.md](INDEX.md) and this file before searching.
2. Do not search broadly across unrelated worktrees or session history. Start with the exact `shiny-moon` worktree locator from the local handover; if that locator is unavailable, ask for it.
3. Do not modify source, tests, CI, pins, manifests, dependencies, or production behavior during specification/evidence reconciliation.
4. Do not claim the spec is ready, the gates are passed, or M4.4 is authorized until the corresponding evidence and owner decisions exist.
5. Keep Q31 as the production default.
