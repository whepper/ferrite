# OD-22 — M8 independent-review remediation (test/docs only) — OWNER DECISION

**Granted:** 3 December 2026 by explicit owner statement in the project conversation ("Yes please. I follow your recommendations."), recorded per the OD-4 precedent.

**Bounding record:** [M8 independent review](M8-independent-review-2026-12-03.md) findings H-1, H-2, M-1–M-6, and the cheap L-2/L-3/L-6/L-7 items.

**Scope (test/docs only):**
- H-1: test-only MS-lane dispatch counter (`fpe/energy.rs` `test_hooks`) asserted by the differential harness (`fpe/tests/mod.rs`) so a Q31 call-site revert fails.
- H-2/M-2/M-3: qualify the M8 gate table (G3 = Tier-A/production-baseline subset with Tier-B BLOCKED; G4 = kernel-level property subset); register the independent review artifact; cite the G5 CI decode job.
- M-1: non-vacuity assertions in `m8_numerical_safety.rs` (positive/resolved energy, mid/side, spread propagation, pre-echo change).
- M-4: dated correction to the M7.1 report header.
- M-5: refresh stale FPE module docs (`fpe/mod.rs`, `fpe/orchestrate.rs`, `fpe/output.rs`).
- M-6: dated M7.3 scope amendment citing the existing `m2_stages` D-022 coverage.
- L-2: exact-floor case in `m7_4_output_ld.rs`; L-3: true subnormal in the M8 suite; L-6: kernel/TNS doc fixes; L-7: STATUS refresh.

**Explicitly NOT included:** any production arithmetic, Q31 kernel, representation, tolerance, pin, CI, monitor change; Tier-B execution; M9; the OD-11 listening trials.

**Validation:** focused `400/7/10`, Tier-A `780/0/12`, monitor `7/7 exit 0`, `production_baseline` 2/2, licensing + diff-check clean.