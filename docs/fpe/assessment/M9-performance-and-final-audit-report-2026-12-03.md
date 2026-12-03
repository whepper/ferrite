# M9 performance evaluation and final audit — report (2026-12-03)

**Status:** MEASUREMENT AND AUDIT EVIDENCE — NOT ACCEPTANCE, NOT A FORMAL G6 PASS. OD-23 granted for the bounded M9 scope; **OD-24** (independent-review remediation, benchmark/docs only) applied.

**Baseline:** `origin/main @ 8d4e6b4` (M8 merged). Reference platform Apple Silicon / `aarch64-apple-darwin`, Rust/Cargo 1.99.1, `--release`.

## 1. A/B performance (OD-24 re-measurement; not the fixed-sample G6 protocol)

Benchmark: `rust/examples/aac_bench_wav.rs` with the `AAC_WAV_ENGINE=fpe|q31` selector; the 4 committed 48 kHz stereo WAVs + one 4× repeated music item (5 rows); `AAC_WAV_REPS=15`, `AAC_WAV_WARMUP=2`; **both arm orders** run on the same machine/toolchain. Raw logs: `m9b_{vbr}_{first}first_{engine}.tsv` (recorded in the private measurement archive; summary below). The committed pins are the Q31 arm; the Q31 run passes them, the FPE arm skips them (`AAC_WAV_SKIP_PINS=1`, pins intentionally differ).

| Arm order | VBR-6 paired median | VBR-5 paired median |
|---|---|---|
| FPE first | −0.73 % | +1.22 % |
| Q31 first | −0.73 % | −1.45 % |
| **range** | **−0.73 % (stable)** | **−1.45 % … +1.22 % (sign flips)** |

- **H-1 finding confirmed:** the VBR-5 result is **not evidence-grade** — the sign flips with arm order, consistent with a cold-first-arm/thermal confound. The earlier report's VBR-5 +2.22 % was not reproduced and is **withdrawn**.
- VBR-6 is stable at −0.73 % in both orders for this sample, but 5 items × 15 reps is still far below the `08` §3.2 fixed-sample design.
- **Formal G6 (OD-25, separate pre-registered run):** see [`M9-G6-formal-result-2026-12-03.md`](M9-G6-formal-result-2026-12-03.md) — n=30 pre-registered pairs, **median −0.0486 %, 95 % CI [−0.5707 %, +0.1365 %] → G6 PASS** (upper bound ≤ +2 %). This supersedes the preliminary probe for the G6 decision.
- **G6 status: PASS on the formal pre-registered run** (VBR-6 workload). The preliminary arm-order probe above is retained as the pilot/variability evidence; its VBR-5 +2.22 % estimate remains withdrawn.
- The FPE output is not bit-identical to the Q31 arm (M4–M7 documented value differences), so encode-time comparisons include different decision paths — a throughput probe, not a like-for-like arithmetic comparison.

### Allocation audit (OD-24/M-2, coarse)

The benchmark example now counts allocator calls/bytes between encoder init and flush (global allocator counter, benchmark-only). Median per full run over the 5 fixtures:

| VBR | FPE alloc calls | Q31 alloc calls | FPE bytes | Q31 bytes |
|---|---|---|---|---|
| VBR-6 | ~179,774 | ~175,207 (+2.6 %) | ~99.5 MB | ~98.2 MB (+1.4 %) |
| VBR-5 | ~179,733 | ~175,166 (+2.6 %) | ~99.1 MB | ~97.8 MB (+1.5 %) |

The FPE arm allocates ~2.6 % more calls and ~1.4–1.5 % more bytes than Q31 in this coarse count; the absolute counts are dominated by the output `Vec` growth and the per-frame encoder buffers, not the psychoaoustic kernels. **Source-line attribution profiling (`08` §3.3) was not executed** (requires an external profiler); it remains an open evidence gap, not a claim.

## 2. Final audit (FPE-9.2)

- **Q31 kernels unchanged (ADR-0005):** compared the full M7–M9 range (`f77aa95..HEAD`) over `rust/src/aac_enc/energy.rs`, `thresholds.rs`, `tns.rs`, `psy.rs`:
  - `energy.rs` and `thresholds.rs`: **zero commits** in the range (the Q31 kernels are untouched);
  - `psy.rs`: 3/3 lines — `pub(crate)` visibility bumps (M7.2, `group_short_channel`/`grouped_ld`/`grouped_ld_clamped`);
  - `tns.rs`: 12/4 — the bit-identical stack-array filter (M7.3) + 4/4 doc/const edits (OD-22).
  The claim was verified by reading the diffs, not just `--stat` line counts. No Q31 arithmetic, comparison, tolerance, or representation change.
- **Default engine:** FPE is the production default (OD-12, merged); Q31 remains selectable via `PsyEngineKind` and is the numerical reference. The roadmap's G9 wording ("default Q31") is **superseded by OD-12**; the supersession is recorded in STATUS/INDEX and the stale `09`/source comments are corrected under OD-24.
- **Downstream/manifest:** no downstream **source** change, no `Cargo.toml`/lock/dependency change. Note: M7.1's float MS energies did move the converter's *observable output* and required a test-pin re-record (`rust/convert/tests/batch.rs` 1892 → 1884 bytes); "no downstream change" is therefore accurate at source level only, as stated.
- **Re-executed:** focused `fpe::` 400/7/10 (the 7 pre-existing pins); Tier-A 780/0/12; `production_baseline` 2/2; R2.2 monitor 7/7 exit 0; `aac-convert` green; licensing + `git diff --check` clean.

## 3. Risk-register update (FPE-9.3)

`docs/fpe/10-risk-register.md` updated with the M9 measured outcomes (see the appended section there). Resolved/retained:
- R-01 (Q31 intact): retained, evidence = the audit above; only visibility/bit-identical edits.
- R-06/R-07/R-09/R-10 (state/pair/grouping): retained, mitigated by the M5/M6/M7 suites and the differential harness.
- R-11/R-12 (reference testing/validation): retained; Tier-B still BLOCKED; the table no longer claims G1–G5 pass.
- R-13 (performance): **G6 PASS** on the OD-25 formal pre-registered run (n=30, median −0.0486 %, 95 % CI [−0.5707 %, +0.1365 %]); attribution profiling remains not executed (residual).
- R-14 (memory/allocation): retained, coarse allocator evidence added (+2.6 % calls, +1.4–1.5 % bytes).
- R-19 (M2 pass-through): closed by M3+ (the value lane is float; the pass-through contract no longer applies).

## 3a. C↔FPE Tier-B attempt (2026-12-03)

Attempted per OD-25: `FDK_REF_DIR` is unset, no reference checkout is present in the documented locations, the repository has no `cpp/` tree, and `AAC_DEC_BIN` is unset. `run-reference-validation.sh` requires `--ref-dir`; without it Tier-B cannot run. **G1/G2 remain BLOCKED** — no pass is claimed. This is an environment/reference-availability limitation, not an implementation finding.

## 4. Boundary

No production change. G6 PASS on the formal pre-registered run. C↔FPE Tier-B remains BLOCKED (reference unavailable). The independent AI review is G8-partial, not acceptance. The OD-11 listening trials and owner acceptance remain outstanding.
