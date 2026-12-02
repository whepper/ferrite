# OD-15 — Phase B SIMD attempt — OWNER DECISION / OUTCOME

**Granted:** 3 December 2026 by explicit owner statement in the project conversation ("I authorize your full plan and I follow your recommendations to improve this encoder engine"), recorded per the OD-4 precedent.

**Scope:** Phase B of `docs/fpe/assessment/FPE-optimization-and-hardening-plan-2026-12-03.md` (SIMD for the energy sum-of-squares).

**Outcome: NOT LANDED — stop condition triggered.**
- Implemented NEON (f64x2) and AVX2 (f64x4) chunked-reduction `sumsq` helpers in `rust/src/aac_enc/fpe/energy.rs`, wired into `rescale_band_energy_into` and `tns_recompute_energy_into` (short + long).
- Build clean. Differential harness: one new failure — `precision::tests::a4_precision_corpus` (`assert_eq!(st64, e64[b])`). Chunked summation order differs from scalar `+= x*x` by a few ULPs, flipping `fraction_to_stored` by 1 stored LSB in edge bands.
- Per the plan's stop condition, reverted to scalar to keep the tree green. energy.rs is back to the original scalar loops; no helper remains.

**Follow-ups (require separate authorization):**
1. Numerically-identical SIMD (SIMD multiply + scalar accumulation) — no gate change, partial speedup.
2. Owner-authorized tolerance relaxation in `a4_precision_corpus` — gate change.

**Constraints honored:** no production_baseline pin movement; no harness/test weakening; no tolerance change; licensing check + `git diff --check` clean.