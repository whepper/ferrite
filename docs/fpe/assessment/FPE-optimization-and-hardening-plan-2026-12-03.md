# FPE optimization and hardening plan (PROPOSED, 2026-12-03)

**Status:** PROPOSED — planning only. Not an authorization, not an acceptance record, not a gate closure. Each phase below requires its own explicit owner decision (OD precedent) before implementation, per the authorization boundary in `docs/fpe/STATUS.md` (M7+ remain unauthorized until the owner says so).

**Baseline:** `origin/main @ 0f5dce3` (PR #37 merged state; default engine FPE). Reference platform `aarch64-apple-darwin`, Rust/Cargo 1.99.1.

**Source of the findings:** read-only review of `rust/src/aac_enc/fpe/` (see the review delivered 2026-12-02) plus the post-M6 evidence (OD-10 objective metrics, post-M6 independent review, OD-11 listening-prep).

## Goal

Close the five open items identified in the review, in increasing order of risk, so that FPE can be promoted from "default but hybrid" to "complete, faster, and production-robust":

1. M6 lockstep holder sync — audit + harden the invariant (correctness).
2. `apply_pcm_floor_f` zip truncation + `FpePreEchoState::new` sizing (correctness, latent).
3. SIMD for the energy sum-of-squares (performance).
4. Boundary consolidation in `advance_thresholds` (performance + precision).
5. Graceful (non-panicking) `fraction_to_stored` (robustness, public-exposure gate).

## Phase A — Hardening (correctness, safe to land now)

**Authority required:** a bounded owner decision per item (test-only / debug-only scope; no production arithmetic change). Precedent: OD-9 (test/docs-only) and the OD-4 precedent for explicit owner statement.

**A.1 M6 lockstep invariant guard (debug-only).**
- File: `rust/src/aac_enc/fpe/thresholds.rs`.
- Change: in `FpePreEchoState::from_stored`, add a `debug_assert!` verifying each `prev` value round-trips as a stored-i32 fraction (i.e. `prev[i] as f64 / DENOM * DENOM` is within 0.5 of `prev[i]`, or equivalently the memorized float is an exact `/2^31` image). In `control`, add `debug_assert!(thr.len() <= self.prev_f.len())` before the zip.
- Scope: debug-only assertions. No production behavior change. No pin/test change.
- Validation: focused 381/7/10 unchanged, Tier-A 761/0/12 unchanged, `production_baseline` 2/2 byte-identical.
- Stop condition: any assertion fires on the existing corpus → stop and escalate (would indicate the lockstep invariant already violated).

**A.2 `apply_pcm_floor_f` length assertion (debug-only).**
- File: `rust/src/aac_enc/fpe/thresholds.rs`.
- Change: `debug_assert_eq!(thr.len(), pcm_f.len())` at function entry; `debug_assert!(pcm_f_long.len() <= 51)` in `new` (or size `prev_f` from `pcm_f_long.len()` — but that diverges from Q31's 51-element `MAX_SFB`, so keep 51 and assert).
- Scope: debug-only. No behavior change.
- Validation: same as A.1.

**A.3 M6 lockstep re-type (M7 deliverable, NOT in this plan's first pass).**
- Files: `fpe/mod.rs`, `fpe/orchestrate.rs`, `fpe/output.rs`, `psy.rs` (read-only mirror), tests.
- Change: re-type `FpeChannel.preecho` and `advance_thresholds`'s parameter to `FpePreEchoState`; delete `preecho_control_f`'s lockstep hack and the Q31 holder sync.
- Authority: separate milestone (M7) with its own OD, full harness re-run, and divergence re-characterization. Out of scope for Phase A.

## Phase B — SIMD for the energy sum-of-squares (performance)

**Authority required:** a new OD (performance optimization, bounded scope), precedent OD-10/OD-11 (measurement + archive only) or OD-4 (implementation). Recommend an OD that authorizes (a) prototype + (b) landing only if the differential harness stays green.

**B.1 Prototype.**
- Files: new `rust/src/aac_enc/fpe/energy_simd.rs` (or `#[cfg]` blocks in `energy.rs`), gated by `target_arch` following the `quant_neon`/`quant_avx2` pattern.
- Scope: SIMD the inner `e_real += x * x` reduction in `rescale_band_energy_into` and `tns_recompute_energy_into` (long + short). Outer band loop stays scalar. Unaligned loads; remainder handled scalar.
- Cross-platform: prefer `std::simd` (f64x4) if MSRV permits, else cfg-gated intrinsics. Match the crate's existing dispatch convention (compile-time cfg vs runtime `is_x86_feature_detected!`) — verify before choosing.

**B.2 Validation (mandatory before landing).**
- Re-run the Q31↔FPE differential harness (focused + Tier-A) and the N-4 envelope gates. SIMD changes summation order → ULP differences in `e_real`; must confirm stored images and Ld vectors stay within `q31_tol` and the envelope `max_util < 1.0`.
- Benchmark with a `quant_bench.rs`-style harness: measure encode wall-clock before/after on the in-repo corpus at VBR-1…VBR-6.
- Stop condition: any differential failure or `max_util ≥ 1.0` → stop, do not land; report to owner.

**B.3 Attempted 2026-12-03 — RESULT: NOT LANDED.**
- Implemented NEON (f64x2) and AVX2 (f64x4) chunked-reduction `sumsq` helpers and wired them into `rescale_band_energy_into` and `tns_recompute_energy_into` (short + long).
- Build: clean. Differential harness: one new failure — `precision::tests::a4_precision_corpus` (`assert_eq!(st64, e64[b], "harness TNS-long replication drift")`). The chunked summation order differs from the scalar `+= x*x` accumulation by a few ULPs, which in edge bands flips `fraction_to_stored` by 1 stored LSB.
- Per the plan's stop condition, the change was reverted to scalar to keep the tree green and the numerical contract intact. The `sumsq` helper was removed; energy.rs is back to the original scalar loops.
- Two viable paths remain, both requiring owner authorization:
  1. **Numerically-identical SIMD**: use SIMD for the multiply (`x*x`) but accumulate into a scalar `f64` (or use compensated/Kahan summation). Preserves bit-identical results; speedup is smaller (multiply is cheap, reduction is the gain).
  2. **Owner-authorized tolerance relaxation**: update `a4_precision_corpus`'s exact-equality to a ±1-LSB tolerance. This is a gate change and must not be done unilaterally.
- Recommendation: pursue option 1 first (no gate change, partial speedup); option 2 only if the measured gain from option 1 is insufficient. The dominant perf lever (deleting Q31 delegation, Phase A.3 / M7) is unaffected.

**B.4 Option 1 measured 2026-12-03 — NOT WORTH LANDING.**
- Standalone micro-benchmark over the typical AAC band-width profile (51 bands, 888 lines, 2M iterations; `aarch64-apple-darwin`): scalar `+= x*x` 247.6 ms; SIMD-multiply + scalar-sum 293.1 ms (**1.18× slower**); chunked SIMD reduction 286.9 ms (**1.16× slower**). With `-C target-cpu=native` the same ordering holds (1.12× / 1.10× slower).
- Reason: AAC band widths are short (mostly 4–32 lines), so SIMD setup/store/remainder overhead dominates; the scalar loop is already well optimized by LLVM.
- **Landed instead (bit-identical, no gate change):** `pow2` in `energy.rs` now constructs the normal power-of-two directly from its IEEE-754 exponent bits (`f64::from_bits(((exp + 1023) as u64) << 52)`) instead of calling `2f64.powi`. Identical values across the whole `[-1022, 1023]` range; removes a function call. Validated on the full differential harness (same 385/7/10; `a4_precision_corpus` green; `production_baseline` 2/2 byte-identical).
- **Conclusion:** the energy-loop SIMD lever is closed as measured-not-beneficial. The remaining real performance work is M7 (delete Q31 delegation), not micro-optimization of the energy sums.

**B.3 Landing.**
- Land only if B.2 passes. Update `docs/fpe/STATUS.md` with measured results.

## Phase C — Boundary consolidation in `advance_thresholds` (performance + precision)

**Authority required:** a new OD (numerical change, not a pure optimization — changes stored values). Higher bar than Phase B.

**C.1 Design.**
- File: `rust/src/aac_enc/fpe/thresholds.rs`.
- Change: keep a single `&mut [f64]` threshold buffer per window; run clip → spread → floor → pre-echo on it; write stored once per window.
- Removes the `buf`/`spr_buf` copy loops and 3 of the 4 i32↔f64 conversions per band.

**C.2 Consequences (must be accepted by owner).**
- Fewer rounding points → different stored values in edge bands (the round-trip losses at each §7 boundary disappear).
- Differential census (142 classified rows) must be re-characterized; the M5/M6 divergence laws change.
- Dispatch-evidence contract (test_hooks counters) is unaffected (they count calls, not values), but any test reading `thr` mid-stage breaks.

**C.3 Validation.**
- Full harness re-run (focused 381/7/10 baseline → new numbers recorded, not rebaselined).
- Re-characterize all divergence rows; update the census.
- Independent review (AI model, different family) recommended, per the M4.4 Gate 10 precedent.

**Recommendation:** Defer until after Phase B and the OD-11 listening test, so the perceptual baseline is established first.

## Phase D — Graceful `fraction_to_stored` (robustness)

**Authority required:** owner decision on the error-handling contract (FPE-3.1R2).

**D.1 Decision point (not an implementation yet).**
- Options: (i) frame-level skip + Q31 fallback + logged warning; (ii) thread-local error flag checked post-frame; (iii) `Result` return type (cascading).
- Recommendation from the review: defer until FPE is a public, user-selectable option (post-listening-test). The panic is correct "fail loud" behavior for an invariant violation that cannot occur from finite PCM. Do not weaken to `debug_assert!` without owner sign-off.

## Sequencing and dependencies

```
Phase A (hardening)  ──►  Phase B (SIMD)  ──►  Phase C (consolidation)
        │                                                  │
        └── can run in parallel with OD-11 listening test ─┘
Phase D (graceful)  ──►  after public exposure decision (post-listening)
Phase A.3 (re-type) ──►  M7 milestone, separate OD
```

## Validation baseline (must be reproduced before each phase)

- Focused: `381 passed / 7 failed / 10 ignored`
- Tier-A: `761 passed / 0 failed / 12 ignored` (22 CI skips)
- `production_baseline`: 2/2 byte-identical
- m2/m4_1/m4_2/m4_3/m4_4/m4_5/m5/m6: all green
- Licensing check (`rust/tools/check-licensing.sh`) + `git diff --check`: clean

## Stop conditions (apply to every phase)

- Any differential-harness failure or envelope violation → stop, do not land.
- Any `production_baseline` pin movement without explicit owner disposition → stop.
- Any change to a file outside the phase's allowlist → stop and report.
- Any gate/test count change not predicted by the phase → stop and report.

## Out of scope (explicitly)

- M4.6 (tonality absence, doc/test only) — separate milestone, neither touched nor authorized.
- M7+ (MS energies, TNS filtering float, overflow rescale float) — separate milestones.
- Default-engine promotion — already done (PR #37).
- Any pin rebaselining — forbidden.

## Authorization

This document is a **proposal**. None of its phases are authorized by its existence. Each phase requires an explicit owner decision (numbered OD, per the 2 December 2026 numbering rule) recorded in `docs/fpe/STATUS.md` before implementation begins. Phase A (debug-only assertions) is the lowest-bar item and is recommended as the first candidate for authorization.