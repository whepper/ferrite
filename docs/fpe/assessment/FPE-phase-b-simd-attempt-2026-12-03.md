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

**Option 1 measured (same date) — NOT WORTH LANDING.** Standalone micro-benchmark over the typical AAC band-width profile (51 bands, 888 lines, 2M iterations, `aarch64-apple-darwin`): scalar 247.6 ms; SIMD-multiply + scalar-sum 293.1 ms (1.18× slower); chunked SIMD reduction 286.9 ms (1.16× slower). `-C target-cpu=native` preserves the ordering (1.12× / 1.10× slower). Short band widths (4–32 lines) make SIMD overhead dominate; the scalar loop is already well optimized.

**Landed instead (bit-identical, no gate change):** `pow2` in `energy.rs` now builds the normal power-of-two from its IEEE-754 exponent bits (`f64::from_bits(((exp + 1023) as u64) << 52)`) instead of `2f64.powi`. Identical values for `[-1022, 1023]`; removes a function call. Validated on the full differential harness (same 385/7/10; `a4_precision_corpus` green; `production_baseline` 2/2 byte-identical).

**Conclusion:** the energy-loop SIMD lever is closed as measured-not-beneficial. The remaining real performance work is M7 (delete Q31 delegation).

**Constraints honored:** no production_baseline pin movement; no harness/test weakening; no tolerance change; licensing check + `git diff --check` clean.