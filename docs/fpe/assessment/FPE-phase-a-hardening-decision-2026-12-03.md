# OD-14 — Phase A hardening (debug-only assertions) — OWNER DECISION

**Granted:** 3 December 2026 by explicit owner statement in the project conversation ("I authorize your full plan and I follow your recommendations to improve this encoder engine"), recorded per the OD-4 precedent.

**Scope (bounded):** Phase A.1 and A.2 of `docs/fpe/assessment/FPE-optimization-and-hardening-plan-2026-12-03.md` only:
- A.1: `debug_assert!` round-trip check in `FpePreEchoState::from_stored` and `debug_assert!` length check in `FpePreEchoState::control` (`rust/src/aac_enc/fpe/thresholds.rs`).
- A.2: `debug_assert!` length check in `apply_pcm_floor_f` and `debug_assert!` size check in `FpePreEchoState::new` (same file).

**Explicitly NOT included (deferred):** A.3 (M6 holder re-type → M7), Phase B (SIMD), Phase C (boundary consolidation), Phase D (graceful `fraction_to_stored`). Those remain unauthorized and require their own numbered ODs.

**Constraints:** debug-only assertions; no production arithmetic, tolerance, pin, monitor, CI, or test change; no behavior change in release builds.

**Validation:** focused 381/7/10, Tier-A 761/0/12, `production_baseline` 2/2 byte-identical, licensing check + `git diff --check` clean.