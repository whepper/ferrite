# Owner acceptance — M7/M8/M9 engineering evidence bundle (2026-12-03)

**Status:** OWNER ACCEPTED — ACCEPT WITH DOCUMENTED LIMITATIONS.

**Decision:** the owner stated "I accept" in the project conversation on 3 December 2026, following the M9 merge (PR #46) and the formal G6 PASS. Recorded per the OD-4 precedent (explicit owner statement in the project conversation).

## What is accepted

- **M7 orchestration migration** — M7.1 float MS energies, M7.2 FPE-owned grouping/output assembly, M7.3 TNS integration, M7.4 output Ld/assembly verification.
- **M8 bounded validation** — G3 (Tier-A/production-baseline subset), G4 (kernel-level numerical-safety property subset), G5 (CI decode), G7 (licensing); the M8 independent AI review and OD-22 remediation.
- **M9 final audit** — Q31 history audit (no arithmetic/representation change), default-engine record (FPE per OD-12; Q31 selectable reference), risk-register reconciliation, allocation audit, and the M9 independent AI review / OD-24 remediation.
- **Formal G6** — OD-25 pre-registered run: n=30, median −0.0486 %, 95 % CI [−0.5707 %, +0.1365 %], **G6 PASS** (upper ≤ +2 %), VBR-6 workload.

## Documented limitations (carried verbatim)

1. **G1/G2 C↔FPE Tier-B: BLOCKED** — no pinned C reference checkout, oracle dumps, or decoder in the environment; **no Tier-B pass is claimed**. See the Tier-B provisioning proposal.
2. **Perceptual evidence: NONE** — the OD-11 controlled listening trials were not run and remain outstanding; nothing in this acceptance is a perceptual-equivalence claim.
3. **G6 scope:** the formal PASS covers the VBR-6 workload (5 fixtures incl. the 40 s row); it does not cover every VBR point. Attribution profiling was not executed (residual).
4. **G8:** the independent reviews are **AI model reviews**, not human/organizational approval; the owner consciously accepted that standard for this bundle.
5. **G9 superseded:** FPE is the production default (OD-12); Q31 remains the selectable numerical reference. The roadmap's "default Q31" wording is historical.
6. **Reference platform:** measurements are `aarch64-apple-darwin`, Rust 1.99.1; cross-platform behavior is covered only by the supplementary AVX2/x86 CI runs, not by a full Tier-B.
7. **Representation lane:** Q31 by design (ADR-0005); the float value lane is what M7 migrated.

## Boundary

This acceptance accepts the **M7/M8/M9 engineering evidence bundle with the limitations above**. It does not:
- close G1/G2 or claim C↔FPE equivalence;
- establish perceptual equivalence;
- authorize M4.6, M8+ (beyond the bounded M8 already executed), or any new production change;
- rebaseline any Q31 pin.

**Next actions (separate owner decisions):** Tier-B provisioning per the proposal; the OD-11 listening trials; optional attribution profiling; a formal G6 across additional VBR points if desired.