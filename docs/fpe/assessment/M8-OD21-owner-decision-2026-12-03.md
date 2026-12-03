# OD-21 — M8 full differential validation (bounded) — OWNER DECISION

**Granted:** 3 December 2026 by explicit owner statement in the project conversation ("Let's do M8. Maybe not do listening tests but let an independent model do a review on the M7/M8 work."), recorded per the OD-4 precedent.

**Bounding record:** [M8 OD-21 authorization request](M8-OD21-authorization-request-2026-12-03.md).

**Scope (bounded):**
- Test-only `fpe/tests/m8_numerical_safety.rs` + `tests/mod.rs`: deterministic numerical-safety property test (G4) over random/edge spectra.
- An M8 validation report recording G3/G4/G5/G7, the Tier-B BLOCKED status, and the G9 supersession by OD-12.
- Independent model review of the M7/M8 work (read-only), recorded as a review artifact.

**Explicitly NOT included:** claiming G1/G2 (C↔FPE Tier-B) pass; any production/Q31/tolerance/pin/CI/monitor change; M9; the OD-11 listening trials; any default-engine change.

**Boundary:** the independent review is an AI model review, not human/organizational approval and not perceptual evidence. A review verdict is not acceptance and closes no gate.

**Validation:** new M8 suite green; focused `(397+N_new)/7/10`, Tier-A `(777+N_new)/0/12`, `production_baseline` 2/2, monitor 7/7 exit 0, licensing + diff-check clean.