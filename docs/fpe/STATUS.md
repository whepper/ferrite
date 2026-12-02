# FPE Project Status

**Status date:** 2026-12-02

**Status authority:** Repository records plus explicitly recorded owner decisions in the current project conversation. Local worktree reports are labelled as such until verified and promoted.

## Overall state

- **Production/default engine:** Q31 remains the production default and numerical reference.
- **FPE:** Incremental implementation/migration; no default-engine promotion.
- **Last accepted milestone:** M4.4 — ACCEPT WITH DOCUMENTED LIMITATIONS (owner decision of 1 December 2026; [owner acceptance record](assessment/M4.4-owner-acceptance-2026-12-01.md)). M4.3 — ACCEPT WITH DOCUMENTED LIMITATIONS — is the preceding accepted milestone.
- **Last known M4.3 integration commit:** `8e8ca4941011c06d793f013ac8fd95a74f6cb2a4` (historical M4.3 merge commit).
- **PR #16 registration:** merged into `main` at `7c705d1796b7530433cde74b94fa513d18b1d9fc`, registering Rev 3.6.
- **M4.4 candidate/evidence registration:** PR #11, merge commit `8c3aaab346ce8dd98963e42e5a858a64dfc1cbd1`.
- **Next task:** the owner's direction on M6 and the post-M6 acceptance bundle. OD-5 was granted 1 December 2026 (bounded by the merged [M4.5 OD-5 authorization request](assessment/M4.5-OD5-authorization-request-2026-12-01.md)) and the bounded M4.5 spread-energy call-site swap has been implemented (see the [M4.5 implementation report](assessment/M4.5-spread-energy-implementation-report.md) and the M4.5 section below); M4.5 acceptance and independent review are deferred to the post-M6 bundle per the owner's direction. **OD-6 was granted 1 December 2026** (explicit owner statement in the project conversation, bounded by the merged [M5 OD-6 authorization request](assessment/M5-OD6-authorization-request-2026-12-01.md), PR #27) and the bounded M5 PCM-floor call-site swap has been implemented (see the [M5 implementation report](assessment/M5-pcm-floor-implementation-report.md) and the M5 section below); M5 acceptance and independent review are likewise deferred to the post-M6 bundle. **A bounded M6 OD-7 authorization request (pre-echo state type / call site) is registered — [assessment/M6-OD7-authorization-request-2026-12-02.md](assessment/M6-OD7-authorization-request-2026-12-02.md), merged by PR #31 at `f9ca4589` — and **OD-7 was GRANTED 2 December 2026 by explicit owner statement in the project conversation (owner: Jeroen Steenvoorde; single-word grant; same authority mechanism as OD-4, OD-5, OD-6 and S1–S5)**, bounded by that merged request; the bounded M6 pre-echo implementation has been executed on `feat/fpe-m6-preecho-state` (see the [M6 implementation report](assessment/M6-preecho-state-implementation-report-2026-12-02.md) and the M6 section below). OD-7 is an implementation authorization only — not acceptance, closing no gate; M6 acceptance and independent review are deferred to the post-M6 bundle. M7+ remain unauthorized until the owner says so.
- **M4.4 implementation:** IMPLEMENTATION COMPLETE and **OWNER ACCEPTED 1 December 2026 — ACCEPT WITH DOCUMENTED LIMITATIONS** (see the [owner acceptance record](assessment/M4.4-owner-acceptance-2026-12-01.md)). OD-4 was granted 1 Dec 2026 (bounded by PR #18 + Rev 3.6); validation executed after the test-only Gate 10 remediation: focused **347/7/10** (the same 7 pre-existing pins; re-executed by the recording agent at the F-C1-cleanup baseline), Tier-A **725/0/12 GREEN** (12 ignored, 22 CI skips), M4.4 suite **34 tests**, m4_3 16/16, production_baseline 2/2. Gate 10 remediation evidence was accepted by the owner (implementation report [Addendum 2](assessment/M4.4-threshold-spreading-implementation-report.md)); WP4b reruns executed green 1 Dec 2026 under the [S1–S5 corpus-identity owner decision](assessment/M4.4-WP4b-corpus-identity-owner-decision-2026-12-01.md) ([completion report](assessment/M4.4-WP4b-completion-report-2026-12-01.md)); the [Gate 10 closing review](assessment/M4.4-Gate10-closing-review-independent-model-2026-12-01.md) (independent AI model review by a different model family) re-verified the bundle. **Gate 4 CLOSED, Gate 5 CLOSED, Gate 10 SATISFIED on the recorded evidence** (both Gate 10 reviews are AI model reviews — not human or organizational approval; the owner consciously accepted that standard). The F-C1 cleanup (correction-record extension per closing-review finding F-C1; corrected census 14 of 19 / five) immediately precedes the acceptance record. Documented limitations are carried in the acceptance record and remain open.
- **M4.5:** implementation authorized by OD-5 only (granted 1 December 2026 by explicit owner statement in the project conversation, bounded by the merged request; the same authority mechanism as OD-4 and S1–S5) and IMPLEMENTATION COMPLETE — see the [M4.5 implementation report](assessment/M4.5-spread-energy-implementation-report.md). **M4.5 acceptance and independent review are deferred to the post-M6 bundle**; no M4.5 gate is closed and no acceptance is claimed. **M5:** authorized by OD-6 only (granted 1 December 2026 by explicit owner statement in the project conversation, bounded by the merged [M5 OD-6 request](assessment/M5-OD6-authorization-request-2026-12-01.md) registered by PR #27) and IMPLEMENTATION COMPLETE — see the M5 section below and the [M5 implementation report](assessment/M5-pcm-floor-implementation-report.md); M5 acceptance and independent review are deferred to the post-M6 bundle. **M6 and later:** not authorized by the M4.3 acceptance, the M4.4 OD-1/OD-2 decisions, OD-4, the M4.4 owner acceptance, OD-5, or OD-6 — each remains outside the authorized scope pending an explicit owner decision.

## M4.4 evidence work plan

A proposed planning-only work plan is registered at [assessment/M4.4-evidence-work-plan.md](assessment/M4.4-evidence-work-plan.md). It decomposes the outstanding obligations into WP0–WP9, with dependencies, exact deliverables, and stop conditions. WP1/WP2 have been reconciled against the accepted full-domain WP2 evidence; no third exhaustive run is required absent a demonstrated evidence defect. **WP0 is complete with verdict PASS WITH FINDINGS.** The owner-approved M4.4 implementation baseline is `8e8ca4941011c06d793f013ac8fd95a74f6cb2a4`, anchored to accepted M4.3 implementation commit `ab3b64471d35322a8340581f8f843b502241bc8a`; both have identical full-tree hash `7da58ed300a79cc4010345ba80a86bae6d5f14a6`. See [the WP0 owner decision](assessment/M4.4-WP0-implementation-baseline-owner-decision-2026-12-01.md). The bounded OD-4 authorization request is at [assessment/M4.4-OD4-authorization-request.md](assessment/M4.4-OD4-authorization-request.md). **OD-4 was granted 1 December 2026 by explicit owner statement in the project conversation (bounded by PR #18 + Rev 3.6); implementation executed from `main @ 95c79de` (docs-only descendant, `rust/` identical to the approved baseline).** WP4a (OD-1 comparison) and WP3 (no-masking/boundary probes) executed; WP4b corpus reruns executed green on 1 Dec 2026 under the [S1–S5 corpus-identity owner decision](assessment/M4.4-WP4b-corpus-identity-owner-decision-2026-12-01.md) ([completion report](assessment/M4.4-WP4b-completion-report-2026-12-01.md); proposal at [assessment/M4.4-WP4b-corpus-identity-proposal.md](assessment/M4.4-WP4b-corpus-identity-proposal.md)); kernel implemented per Rev 3.6 §§4.1–4.2/10.1 with OD-2 quarantine; focused 347/7/10 and Tier-A 725/0/12 GREEN executed (`N_new` = 34 after the test-only Gate 10 remediation). Implementation report: [assessment/M4.4-threshold-spreading-implementation-report.md](assessment/M4.4-threshold-spreading-implementation-report.md). The independent [Gate 10 review](assessment/M4.4-Gate10-independent-review-mistral-vibe-2026-12-01.md) is complete (production kernel PASS WITH FINDINGS; evidence bundle NOT READY FOR ACCEPTANCE as then submitted); its findings were remediated test-only in Addendum 2 and **the owner accepted that remediation evidence**. WP0 findings retained. **Resolution (owner decision, 1 December 2026 — [owner acceptance record](assessment/M4.4-owner-acceptance-2026-12-01.md)): Gate 4 CLOSED, Gate 5 CLOSED, Gate 10 SATISFIED on the recorded evidence; M4.4 ACCEPT WITH DOCUMENTED LIMITATIONS.** The closing-review finding F-C1 (fourth defective printed hash string; corrected census 14 of 19 / five) was remediated documentation-only in the owner-directed F-C1 cleanup immediately preceding the acceptance record. **Q31 remains the production default; M4.4 is now the last accepted milestone; the acceptance closes and authorizes nothing beyond M4.4, and M4.5 and later remain unauthorized.**

## M4.5 — OD-5 bounded authorization and implementation (spread-energy call site)

- **Authorization:** OD-5 **GRANTED 1 December 2026** by explicit owner statement in the project conversation (same authority mechanism as OD-4 and S1–S5), bounded by the merged [M4.5 OD-5 authorization request](assessment/M4.5-OD5-authorization-request-2026-12-01.md) (registered by PR #25, `main @ 59dc95e`): only the spread-energy call-site swap in `fpe::thresholds::advance_thresholds` to the float lane (tabulated `SfbConfig::mask_factors_spr()`, the existing `spreading_max_f` kernel, stored-energy fraction image in, one `fraction_to_stored` boundary out) plus an additive `m4_5_spread_energy.rs` suite. **Not M5+; not acceptance** — acceptance and independent review are deferred to the post-M6 bundle per the owner's direction.
- **Scope extension (test-only, owner disposition, same conversation):** the request's predicted counts ("m4_3 16/16 green and unchanged", Tier-A green) were not simultaneously satisfiable with its §2.4 allowlist — the authorized swap necessarily supersedes two pre-existing active test contracts outside the allowlist. Reported with evidence; the owner delegated both dispositions to the implementing agent: (1) the `m4_3_clip_cap` characterization matrix's spread-lane "bit-exact" contract re-characterized in place to the recorded M4.5 law (FPE ≥ Q31, realized max +3 stored LSB over the 5,760-case matrix; the test stays active, 16/16); (2) the `probe_envelope g1_maximum_rows` corpus maximum-utilisation evidence row documented re-record (pre-swap `probe-quiet-48k` f12 b15 delta 15 util 0.118164 → post-swap `probe-narrow-48k` f11 Spread-kind b44 delta 6 util 0.162162, audit-clean; old values retained verbatim in the test; no tolerance, monitor, pin-count or CI-skip change; PR #23 classification pattern). Full record: [M4.5 implementation report](assessment/M4.5-spread-energy-implementation-report.md) §4.
- **Implementation:** IMPLEMENTATION COMPLETE from `main @ 59dc95e`. Production diff limited to `rust/src/aac_enc/fpe/thresholds.rs` (call-site swap, factor binding, Q31 `spreading_max` import removed from the FPE path, `cfg(test)` hook lane split — recording at the two call sites, preserving the M4.4 threshold-lane counter semantics — module docs per the M4.4 pattern). Validation (reference platform): focused **357/7/10** (347 + `N_new`=10, the same 7 pre-existing pins), Tier-A **735/0/12 GREEN** (725 + 10), M4.4 suite **34/34**, m4_3 **16/16**, production_baseline **2/2**, CI skips unchanged at 22, `#[ignore]` unchanged at 10, baseline monitor all 7 tests classified as expected. New suite: 10 tests (within the predicted 8–12).
- **Boundary:** Q31 remains the production default and numerical reference; M4.4 remains the last accepted milestone; no M4.5 gate is closed; this authorization covers nothing beyond the request scope plus the recorded test dispositions.

## M5 — OD-6 bounded authorization and implementation (PCM-floor call site)

- **Authorization:** OD-6 **GRANTED 1 December 2026** by explicit owner statement in the project conversation (owner: Jeroen Steenvoorde; single-word grant; same authority mechanism as OD-4, OD-5 and S1–S5), bounded by the merged [M5 OD-6 authorization request](assessment/M5-OD6-authorization-request-2026-12-01.md) (registered by PR #27, `main @ dbf516c`): only the PCM-floor call-site swap in `fpe::thresholds::advance_thresholds` to the float lane (fraction restart of the stored post-spreading thresholds, the exact integer `energyShift` semantics inside the new `apply_pcm_floor_f` kernel, the tabulated `SfbConfig::pcm_quant()` floor fractions with exact `2f64.powi` scaling, `T_f = max(T_f/16, pcm_f·2^(∓es))`, one `fraction_to_stored` boundary per band, full-window zip) plus an additive `m5_pcm_floor.rs` suite. **Not M6+; not acceptance** — acceptance and independent review are deferred to the post-M6 bundle per the owner's direction.
- **Implementation:** IMPLEMENTATION COMPLETE from `main @ dbf516c` (branch `feat/fpe-m5-pcm-floor`). Production diff limited to `rust/src/aac_enc/fpe/thresholds.rs` (kernel, call-site swap, `pcm_quant()` binding, `apply_pcm_floor` import removed from the FPE path only, `cfg(test)` floor-lane counter recorded at the call site, module docs). New suite: **10 tests** (`N_new` = 10, within the predicted 10–14). Validation (reference platform aarch64-apple-darwin, Rust/Cargo 1.99.1): new suite 10/10; focused **354/20/10**, Tier-A **732/13/12** (22 CI skips), M4.4 suite 31/3/0, m4_3 12/4/0, m4_2 2/2/5, m4_5 10/10, production_baseline 2/2, `#[ignore]` unchanged at 10, monitor 6 unclassified rows (the moved `r21b_p0b_*` signatures). **The request §4.1 count predictions and the §4.2 "stays green" predictions are not met**: 13 pre-existing active tests moved and the six is_ms R2.2 monitor signatures moved — all recorded as stop-condition findings with old and new values in the [M5 implementation report](assessment/M5-pcm-floor-implementation-report.md) §5, with **no test, pin, monitor, signature, or tolerance edits**; disposition is the owner's. Notably the request's `m42_pcm_floor_energy_shift_accumulates_per_window` "stays green" prediction is falsified (w0 b0 m=0 es=16: 337 → 338, round-vs-shift at the §7 boundary), and the m4_4 mask-direction band moved exactly as predicted (52010 → 3250 vs 3251; realized matrix max 1 → 2 LSB).
- **Remediation (owner movement disposition, 1 December 2026):** the owner **granted the movement disposition by explicit owner statement in the project conversation on 1 December 2026** (same authority mechanism as OD-4, OD-5, OD-6 and S1–S5; recorded per the OD-4 precedent), covering exactly the recorded §5 movement surfaces with the M4.4-Addendum-2/M4.5/PR-#23 routes. Executed on `feat/fpe-m5-pcm-floor` (report §9): the 13 moved tests re-recorded with old values/assertions retained verbatim and the M5 law (Q31 truncation vs FPE round at the §7 boundary) stated at each site — m4_1 all-zero per-band law (FPE≡Q31 equality replaced), m4_2 floor + preecho, the m4_3 matrix below-cap contract re-characterized in place (recorded max +2) and the two integration cap laws, m4_4 Case C / mask-direction array / non-LFE realized maxima 1→2 LSB, s4_step3 region counts; the six `r21b_p0b_*` monitor signatures re-recorded (old signatures retained in an adjacent comment block and the table's git history, PR #23 pattern; pinned right values untouched); the 12 corpus-audit rows (6 value + 6 Ld, 3 frames × 2 ch) added as an exact-match known-divergence classification in the audit's test-only surface (`q31_tol` untouched, gate active for all other rows). The OD-6 request §4.2 falsification is recorded in the dated [addendum](assessment/M5-OD6-request-falsification-addendum-2026-12-01.md) (request preserved byte-for-byte). Mutation checks: 14/14 pins caught under ±1 perturbation. Post-remediation validation: focused **367/7/10** (same 7 pins), Tier-A **745/0/12** (22 skips), m4_4 34/34, m4_5 10/10 (`N_new` = 10), m4_3 16/16, m4_2 4/5, production_baseline 2/2, `#[ignore]` 10, monitor all 7 classified. Test/monitor/docs-only: no production, quarantine, pin-right, tolerance, or CI change.
- **Boundary:** Q31 remains the production default and numerical reference; M4.4 remains the last accepted milestone; no M5 gate is closed; this authorization covers nothing beyond the request scope. M5 acceptance and independent review are deferred to the post-M6 bundle; M6 and later remain unauthorized.

## M6 — OD-7 bounded authorization and implementation (pre-echo float state / call site)

- **Authorization:** OD-7 **GRANTED 2 December 2026** by explicit owner statement in the project conversation (owner: Jeroen Steenvoorde; single-word grant; same authority mechanism as OD-4, OD-5, OD-6 and S1–S5, recorded per the OD-4 precedent), bounded by the merged [M6 OD-7 authorization request](assessment/M6-OD7-authorization-request-2026-12-02.md) (registered by PR #31, `main @ f9ca4589`): only the pre-echo call-site swap in `fpe::thresholds::advance_thresholds` — the last Q31 value delegation in the composite mirror — to the float lane per `05` §6.5, including the float `FpePreEchoState` in `fpe/thresholds.rs`, with the STOP-before/START-after discipline, `set_enabled(true)`, LFE handling, and window iteration order unchanged; production allowlist `rust/src/aac_enc/fpe/thresholds.rs` only, test-only a new `m6_preecho_state.rs` suite plus `tests/mod.rs` registration. **Not M4.6/M7+; not acceptance** — acceptance and independent review are deferred to the post-M6 bundle per the owner's direction.
- **Implementation:** IMPLEMENTATION COMPLETE from `main @ f9ca4589` (branch `feat/fpe-m6-preecho-state`). Production diff limited to `rust/src/aac_enc/fpe/thresholds.rs` (the `FpePreEchoState` type + float `control` kernel per `05` §6.5 with the single §7 `fraction_to_stored` boundary per band at the stored write, `preecho_control_f` call-site swap, additive `cfg(test)` pre-echo-lane counter, module docs; the Q31 `PreEchoState` parameter remains the persistent nm1-readout holder advanced in lockstep — the request's parameter re-type is outside the one-file allowlist, evidence in report §2.1). New suite: **14 tests** (`N_new` = 14, within the predicted 12–16). Validation (reference platform aarch64-apple-darwin, Rust/Cargo 1.99.1): new suite 14/14; focused **366/22/10**, Tier-A **744/15/12** (22 skips), m4_4 34/34, m4_5 10/10, m5 10/10, m4_3 15/1/0, m4_2 3/1/5, production_baseline 2/2, `#[ignore]` unchanged at 10. **The request §4.1 count predictions and §4.2 "stays green" predictions are not met**: 15 pre-existing active tests moved (11 differential corpus audits, m2_stages, m4_1, m4_2 multi-frame, m4_3 multi-frame) and the six `r21b_p0b_*` monitor signatures moved again — all recorded as stop-condition findings with old and new values in the [M6 implementation report](assessment/M6-preecho-state-implementation-report-2026-12-02.md) §5, with **no test, pin, monitor, signature, or tolerance edits**; disposition is the owner's. m4_4/m4_5/m5 suites, the m4_2 discipline test and preecho matrix, s4_step3, and production_baseline stayed green as predicted.
- **Boundary:** Q31 remains the production default and numerical reference; M4.4 remains the last accepted milestone; no M6 gate is closed; OD-7 covers nothing beyond the request scope. M6 acceptance and independent review are deferred to the post-M6 bundle; M4.6 (doc/test only) and M7+ are neither touched nor authorized.

## Private FPE Workbench

The private companion repository [`whepper/ferrite-fpe-workbench`](https://github.com/whepper/ferrite-fpe-workbench) was initialized with archival commit `c6a90d86a1f589b294e2296dbc83417d3d5ba7f6`.

Its purpose is to preserve historical FPE drafts, original candidate artifacts, independent reviews, remediation reports, decision-support records, and experimental evidence with verifiable provenance. The initial archive contains 12 artifacts plus `README.md`, `MANIFEST.md`, and `SHA256SUMS`; all 14 manifest entries passed SHA-256 verification at archive creation.

The repositories have separate authority:

- **Public Ferrite** is authoritative for accepted project state, tracked specifications and decisions, implementation, milestone status, and explicit implementation authorization.
- **Private FPE Workbench** is authoritative as an archive of the retained historical/working copies and their provenance. It does not supersede public Ferrite records, establish owner acceptance, close validation gates, or authorize implementation.
- Where copies differ, preserve both and use the workbench manifest to establish provenance. Do not silently replace a public registered artifact with an archived original or vice versa.

For future worktree synchronization, inspect full Git status and target-commit path collisions first. Preserve and hash-verify colliding untracked artifacts in the private workbench before checkout; never force, reset, clean, delete, rename, or overwrite them. Retain temporary backups until post-sync verification is complete.

This repository separation does not alter milestone status or authorization. **Q31 remains the production default. OD-4 implementation authorization was granted 1 December 2026 (bounded by PR #18 + Rev 3.6) and the M4.4 implementation has been executed; M4.4 was subsequently OWNER ACCEPTED 1 December 2026 — ACCEPT WITH DOCUMENTED LIMITATIONS ([owner acceptance record](assessment/M4.4-owner-acceptance-2026-12-01.md); Gate 4 CLOSED, Gate 5 CLOSED, Gate 10 SATISFIED on the recorded evidence). M4.4 is the last accepted milestone; the acceptance closes and authorizes nothing beyond M4.4.**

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
| M4.4 | ACCEPT WITH DOCUMENTED LIMITATIONS | [M4.4-owner-acceptance-2026-12-01.md](assessment/M4.4-owner-acceptance-2026-12-01.md) | Explicitly does not authorize M4.5 or later stages; Q31 remains the production default; closes and authorizes nothing beyond M4.4. |

## M4.4 — current state (Rev 3.6 registered by PR #16, 1 December 2026)

**Registration:** Rev 3.6 is the registered M4.4 specification following the merge of PR #16 at `7c705d1796b7530433cde74b94fa513d18b1d9fc`. Rev 3.4 remains preserved byte-for-byte as its predecessor. The outstanding numerical, test, and configuration evidence gates remain open. *(Registration-time wording, preserved: those gates were subsequently resolved by the owner acceptance of 1 December 2026 — see the [owner acceptance record](assessment/M4.4-owner-acceptance-2026-12-01.md) and the resolution note under "Remaining gates and authorization".)*

**Implementation authorization:** **GRANTED 1 December 2026** — OD-4 was granted by explicit owner statement in the project conversation, bounded by PR #18 + Rev 3.6, and the authorized implementation was executed from `main @ 95c79de` (see [the implementation report](assessment/M4.4-threshold-spreading-implementation-report.md)). Registration itself does not authorize implementation; the separate OD-4 owner decision did. **Owner acceptance was subsequently GRANTED 1 December 2026 — ACCEPT WITH DOCUMENTED LIMITATIONS** ([owner acceptance record](assessment/M4.4-owner-acceptance-2026-12-01.md)).

### Owner decisions already made

The owner approved the proposed Rev 2 OD dispositions:

- **OD-1: Option (a), conditionally approved.** Integer-exact Ld comparison in the test/audit path only; numerical rationale and the ≤2 ULP claim must be demonstrated; both affected corpus audits must be rerun; demonstrate that genuine ≥1 stored-LSB divergences cannot be masked; record under D4. No production arithmetic changes, tolerance widening, or unrelated gate changes. If the conditions cannot be demonstrated, retain the blocker and escalate.
- **OD-2: Option (a), approved with preservation conditions.** Apply the documented quarantine approach to the seven identified tests; preserve original assertions and historical expectations verbatim; do not delete tests, rewrite expected values, or silently rebaseline pins; document rationale/provenance and resulting test-count/CI-skip changes; keep `m43_mirror_vs_q31_composite_the_clip_contribution_is_bounded` active.
- These decisions approve only the stated dispositions and conditions. They do **not** accept Rev 3, close the remaining gates, or authorize implementation.

### Owner decisions of 30 November 2026 (D1/D2/D3/provenance gap)

- **D1 — numerical reference: ACCEPTED.** End-to-end absolute error `|ld_to_e(ld(st)) − st|`; exact stored integer `st` reference; stored-LSB unit.
- **D2 — error cap: ACCEPTED.** `st ≥ 1`: `≤ 2^−16` stored LSB; `st = 0`: exactly `0.25`; recovery invariant separate; analytical bound conditional on A1–A6; measurement valid for the recorded reference platform only.
- **D3 — WP2 exhaustive evidence: EVIDENCE ACCEPTED; PRIOR AUTHORIZATION NOT ESTABLISHED.** Completed evidence accepted for continued use with documented limitations; no prior execution authorization established; subsequent acceptance is not retroactive authorization; historical D3 authorization claim corrected by addendum.
- **Missing proposal (SHA-256 `167029f3f135d2333d93c30f072dc35be3e5c74ce027fd6d2306d650942366f3`): PROVENANCE GAP ACCEPTED.** Unavailable; do not reconstruct. *(1 December 2026: the proposal was located untracked in the public working tree and its SHA-256 verified byte-for-byte against this recorded value; it is archived in private workbench batch 3 (branch `archive/wp1-wp2-located-2026-12-01`, commit `9c5ef52`) together with three WP1 working reports. The gap-acceptance element is **SUPERSEDED on this single point** by the [located-artifact addendum](assessment/M4.4-WP2-proposal-located-addendum-2026-12-01.md); no other element of the 30 November 2026 decision is reopened; the original decision file is unchanged.)*
- Acceptance of evidence is not implementation authorization. See the standalone owner-decision record and the completion-report addendum of the same date.

### Registered candidate and review status

- **Registered specification:** Rev 3.6, registered by PR #16 merge commit `7c705d1796b7530433cde74b94fa513d18b1d9fc`, SHA-256
  `f61d3de38b9af692258bfffe70f3a923a7e815405feeaebbaddcd1a4287bc7fc` — an
  owner-decision archival based on Rev 3.5 registering the 30 November 2026 dispositions
  (D1 ACCEPTED, D2 ACCEPTED; D3 EVIDENCE ACCEPTED without prior authorization; missing-proposal gap ACCEPTED).
  Rev 3.5 (SHA-256
  `94eb82d04e6c30e31eba2b98bcba03da9f168e760d3308c911e0cf3b5d3eaab5`)
  is preserved byte-for-byte as the amendment base; Rev 3.4 (SHA-256
  `98e5b85cad071bbb88dfb96703b0eaad03e28da11daef7aa783e91d37da3b897`)
  is preserved byte-for-byte. See the Rev 3.6
  provenance block and change log (Appendix E). The WP2 mathematical review
  of the clarification proposal is complete (**PASS WITH FINDINGS** — F1
  LOW, F2 LOW, F3 LOW editorial, F4 INFO; no material defect); F3 is
  incorporated in Rev 3.6 §7.5.3(b). D1/D2 numerical definitions preserved; A1–A6 and platform
  limitations retained; scope restrictions and stop rules retained. PR #16 registered Rev 3.6. Registration does not grant implementation authorization.
- **Lifecycle:** REGISTERED — Rev 3.6 was registered by the merge of PR #16; the independent
  Mistral Large 4 review of Rev 3.4 is complete (**PASS WITH FINDINGS** — six
  findings, all LOW; no BLOCKER, HIGH, or MEDIUM findings), and the focused
  Rev 3.4 consistency check is complete (**PASS** — a consistency check, not
  an independent review); the findings of both are dispositioned under the
  owner-accepted documentation cleanup. The WP2 mathematical review (proposal
  Rev 2) is complete as recorded above. No
  owner acceptance or
  implementation authorization is claimed for Rev 3.5. WP2 exhaustive
  validation is recorded in the WP2 completion report (retained in the [private workbench archive](https://github.com/whepper/ferrite-fpe-workbench/blob/f1d43a892daee0448ea116f6b487ad9ba3a36aa1/artifacts/docs/fpe/assessment/M4.4-WP2-completion-report.md); not part of the public tree)
  (two complete runs, deterministic; 0 failures, 0 violations); it is
  evidence only and does not close OD-1, grant OD-4, or authorize M4.4.
- **Predecessor:** Rev 3.3, SHA-256
  `537715aa92a41a8abc60fdb9fb3bf79f487477c40ac95946435195b177ac105a`
  (public tracked file; archived local original: `1094c34813445537d8f1144660537f14a1e1369c97207d6f1c4bd69498f2d3bf`).
  Its focused consistency check is complete (**PASS**, one minor editorial
  note); that verdict concerns Rev 3.3 only and does not transfer to
  Rev 3.4. Rev 3.3 is preserved byte-for-byte.
- **Independent review:** Mistral's Rev 3.2 review returned **PASS WITH
  FINDINGS** (no BLOCKER/HIGH/MEDIUM findings). The independent Mistral
  Large 4 review of Rev 3.4 returned **PASS WITH FINDINGS** (six findings,
  all LOW; no BLOCKER/HIGH/MEDIUM findings). Each verdict applies to its own
  revision only; no verdict transfers to another revision. The focused
  Rev 3.4 consistency check (**PASS**) is a separate, distinct consistency
  check — not another independent review; it must not be described as one.
- **Rev 3.3 remediation report:** SHA-256
  `c7eba4367232199c526e2410441029ce19b8c9f2ba7008cf3ad073359c7b4873` (public tracked file; archived local original: `82a74be241c963b3a2a1c85990f919cb138197a1bbcd572df3a8a3ad7e0ba6c5`).
- **Owner decisions:** OD-1 and OD-2 are recorded in the preserved owner-decision
  artifact. Their conditions remain binding. OD-4 was subsequently granted
  1 December 2026 (bounded by PR #18 + Rev 3.6); the authorized implementation
  was executed. The owner accepted M4.4 with documented limitations on
  1 December 2026 ([owner acceptance record](assessment/M4.4-owner-acceptance-2026-12-01.md)).
- **Registration baseline:** the Rev 3.2/3.3 candidate/evidence registration
  was based on
  `main @ 8c3aaab346ce8dd98963e42e5a858a64dfc1cbd1` (PR #11 merge). Rev 3.4
  was registered from `main @ 3e0c0d06eb19b020c19e0f708c5c7084154b6182`
  (PR #15 merge); PR #16 was based on that commit and merged as
  `7c705d1796b7530433cde74b94fa513d18b1d9fc`, registering Rev 3.6. Historical M4.4
  analysis and review records correctly retain their earlier `8e8ca49` baseline.

### M4.4 registration and supporting evidence

- **Registered specification:** Rev 3.6 is the public registered baseline following PR #16. Rev 3.4 is retained byte-for-byte as its predecessor.
- **Records submitted by PR #16:** Rev 3.6, the 30 November owner-decision record, and the WP2 completion-report addendum. The addendum corrects the historical D3 authorization claim while preserving the original WP2 completion report byte-for-byte.
- **WP2 mathematical review:** retained in the [private workbench archive](https://github.com/whepper/ferrite-fpe-workbench/blob/f1d43a892daee0448ea116f6b487ad9ba3a36aa1/artifacts/docs/fpe/reviews/M4.4-WP2-independent-mathematical-review.md), not included in the public Ferrite tree. Its PASS WITH FINDINGS verdict applies to the Rev 2 D1/D2 clarification proposal only.
- **WP2 exhaustive completion report:** retained in the [private workbench archive](https://github.com/whepper/ferrite-fpe-workbench/blob/f1d43a892daee0448ea116f6b487ad9ba3a36aa1/artifacts/docs/fpe/assessment/M4.4-WP2-completion-report.md), not included in the public Ferrite tree. Its evidence is accepted for continued use with the limitations recorded in the owner-decision record and public addendum.
- **WP1 evidence reconciliation:** [assessment/M4.4-WP1-evidence-reconciliation.md](assessment/M4.4-WP1-evidence-reconciliation.md) reconciles the accepted WP2 full-domain exhaustive evidence against Rev 3.6 §7.5.2/§7.5.3 and the evidence work plan (documentation-only; no gate closed, no authorization granted).
- **OD-4 authorization request:** [assessment/M4.4-OD4-authorization-request.md](assessment/M4.4-OD4-authorization-request.md) is a draft owner-decision package proposing a bounded WP3–WP7 scope, exclusions, and stop rules. WP0 is complete with PASS WITH FINDINGS, and the owner has approved implementation baseline `8e8ca4941011c06d793f013ac8fd95a74f6cb2a4` (see the WP0 owner-decision record). The request remains a request only and did not itself authorize implementation; OD-4 was subsequently granted 1 December 2026 by explicit owner statement in the project conversation (bounded by PR #18 + Rev 3.6) and the bounded implementation was executed (see the implementation report).
- Existing Rev 3.4 remediation and earlier review records remain historical records. Review verdicts and evidence acceptance do not close numerical or implementation-validation gates.

### Remaining gates and authorization

**RESOLVED 1 December 2026 by the [owner acceptance decision](assessment/M4.4-owner-acceptance-2026-12-01.md): Gate 4 CLOSED on the recorded evidence (OD-1 conditions 4–7 demonstrated), Gate 5 CLOSED (D4 value-discriminating post-remediation, verified independently in both Gate 10 reviews), Gate 10 SATISFIED by two independent AI model reviews dated 1 December 2026 (first review Mistral-family, closing review a different model family; both are AI model reviews — not human or organizational approval; the owner consciously accepted that standard). M4.4: ACCEPT WITH DOCUMENTED LIMITATIONS, with the limitations listed in the acceptance record carried verbatim from the evidence records. The bullets below are preserved as the historical record of each gate's state at acceptance time.**

- **Gate 4 / OD-1:** the full-domain recovery invariant and Rev 3.6 D1/D2 numerical-accuracy criterion are supported by the accepted WP2 exhaustive evidence, with the limitations recorded in the WP1 reconciliation report (reference-platform-only validity; re-implementation rather than production instrumentation; A1–A6 analytical assumptions). These computations are not outstanding for lack of execution. **Gate 4 remains unpassed** pending the owner's disposition: OD-1 condition 4 — both affected corpus-audit reruns (WP4b) — is **satisfied on executed evidence**. The corpus-identity prerequisite was specified in [assessment/M4.4-WP4b-corpus-identity-proposal.md](assessment/M4.4-WP4b-corpus-identity-proposal.md) (SHA-256 `8efb68f0f2de0ee2338f7558251d3fcc1ada22368c6b15880de3aa170c61624e`) and signed off (S1–S5, 1 December 2026; [owner decision](assessment/M4.4-WP4b-corpus-identity-owner-decision-2026-12-01.md)); both reruns then executed green on 1 December 2026 — zero threshold-Ld failures, widening counters pre-echo 17 / propagated-bound 48 / outside `q31_tol` 17, max delta 512 LSB, max utilisation 1.000000 — as recorded in the [completion report](assessment/M4.4-WP4b-completion-report-2026-12-01.md). Manifest findings F-WP4b-1 (three defective hash strings in the proposal; the files are byte-identical by git blob, so a documentation defect rather than corpus drift) and F-WP4b-2 (`audit.rs` hash superseded by the test-only `9dd9e034` change) are disclosed there; neither alters the audited inputs. **OD-1 conditions 5 (no-masking/boundary probes against the authorized OD-1 diff) and 6 (D4 record) are now demonstrated post-remediation.** The independent [Gate 10 review](assessment/M4.4-Gate10-independent-review-mistral-vibe-2026-12-01.md) showed the originally executed condition-5 probes did not constrain `EnergyAudit::compare_ld` (finding H-4: green with the OD-1 diff reverted or the boundary operator flipped) and that the condition-6/D4 dispatch assertion was vacuous (finding B-1); after the test-only remediation recorded in **Addendum 2** of the [implementation report](assessment/M4.4-threshold-spreading-implementation-report.md) (§§A2.1–A2.2), re-running the review's four mutations M1–M4 shows the condition-5 probes failing under both the operator flip (`>` → `>=`) and the revert to the pre-OD f64 form (3 tests each, previously 0), and the condition-6/D4 dispatch assertions failing **on values, not call counters**, under the Q31-delegation mutation (M1: `Case B … left: 2, right: 3`, `Case C … left: 62, right: 63`). The fourth probe is mutation-immune by arithmetic for a non-integer tolerance, asserted in-test and recorded as a residual limitation (A2.5). OD-1 condition 7 (no-widening proof) remains demonstrated in the executed bundle. Demonstrating conditions 5 and 6 does not close Gate 4, and neither does the completed condition-4 rerun evidence: closure is the owner's disposition on that evidence. If any condition cannot be demonstrated, retain the blocker and escalate.

- **Gate 8 / OD-2:** apply the seven-test quarantine with original assertions
  and historical expectations preserved verbatim; report exact test-count and
  CI-skip changes; re-verify the failure set at implementation time. OD-2 condition 6 remains open.
- **OD-3:** complete the all-production-sample-rate and all-production-
  bandwidth K12 sweep and all other implementation-time re-verification. OD-3 remains open.
- **Gate 5:** after the test-only remediation in Addendum 2 the dispatch
  evidence executes in the M4.4 suite — D1 window multipliers (mono/stereo,
  long/short), D2 (Q31 path never enters the float kernel), D4 (case B/C
  post-floor values), D5 (spread lane bit-exact with threshold-window counters
  only) and the executable part of D6 (Q31 kernels carry no FPE
  instrumentation). A2.1 records exactly what each test asserts. Gate 5
  closure remained an owner disposition; **Gate 5 was CLOSED by the owner
  acceptance of 1 December 2026** on this evidence.
- **Gate 10:** the independent numerical review of the implementation/evidence
  bundle has been executed — [Gate 10 review, 1 Dec 2026](assessment/M4.4-Gate10-independent-review-mistral-vibe-2026-12-01.md),
  verdict production kernel PASS WITH FINDINGS, evidence bundle NOT READY FOR
  ACCEPTANCE as then submitted (B-1 BLOCKER, H-1–H-7 HIGH). The findings were
  remediated test-only and recorded in Addendum 2 of the implementation report
  (7 tests added, 5 rewritten; suite 27 → 34 tests; focused 340/7/10 →
  347/7/10; Tier-A 718/0/12 → 725/0/12; M1–M4 mutation re-test). **The owner
  has accepted the Gate 10 remediation evidence.** A closing independent review by a different model family
  than the implementer and first reviewer — [Gate 10 closing review, 1 Dec
  2026](assessment/M4.4-Gate10-closing-review-independent-model-2026-12-01.md)
  (independent AI model review; not human or organizational approval; not
  owner acceptance) — re-verified the bundle adversarially at `f3d3e18`:
  production kernel PASS; all four first-review mutations re-run and caught
  (M1 29/5 with value-level failures, M2 29/5, M3 31/3, M4 31/3); all count
  identities and both WP4b audits reproduced (347/7/10, 725/0/12, 16/16, 2/2;
  17/48/17, max |Δ|=512, utilisation 1.000000); Gate 4 and Gate 5 conditions
  demonstrably satisfied on the recorded evidence (Gate 4 subject to owner
  disposition of the accepted-WP2-evidence limitations). Its findings: no
  BLOCKER/HIGH; one new MEDIUM documentation finding (a fourth defective
  printed hash string in the corpus-identity proposal, not consumed by either
  audit) plus carried LOW/INFO residuals. It closes no gate and changes no
  status. **Gate 10 was SATISFIED by these two independent AI model reviews
  under the owner acceptance of 1 December 2026; both reviews are AI model
  reviews, and the owner consciously accepted that standard.**
- **OD-4:** GRANTED 1 December 2026 by explicit owner statement in the project
  conversation, bounded by PR #18 + Rev 3.6; the authorized M4.4
  implementation was executed from `main @ 95c79de`. OD-4 was an
  implementation authorization only — not owner acceptance, and it closes no gate.

**The PR #16 registration did not itself authorize implementation work; registration does not grant implementation authorization. The separate OD-4 owner decision of 1 December 2026 did, and that bounded implementation has been executed.** Q31 remains
the production default and numerical reference. **M4.4 is the last accepted milestone: the owner acceptance (WP9) was GRANTED 1 December 2026 — ACCEPT WITH DOCUMENTED LIMITATIONS** ([owner acceptance record](assessment/M4.4-owner-acceptance-2026-12-01.md)): Gate 4 CLOSED, Gate 5 CLOSED, Gate 10 SATISFIED on the recorded evidence, with the documented limitations carried in that record. **The acceptance does not close or authorize anything beyond M4.4: M4.5 and later remain NOT authorized; it does not promote the FPE engine and changes no default.** WP2 evidence acceptance does not close gates and is not implementation authorization.

## Rules for the next agent

1. Read [INDEX.md](INDEX.md) and this file before searching.
2. Do not search broadly across unrelated worktrees or session history. Start with the exact `shiny-moon` worktree locator from the local handover; if that locator is unavailable, ask for it.
3. Do not modify source, tests, CI, pins, manifests, dependencies, or production behavior during specification/evidence reconciliation.
4. Do not claim the spec is ready, the gates are passed, or M4.4 is authorized until the corresponding evidence and owner decisions exist.
5. Keep Q31 as the production default.
