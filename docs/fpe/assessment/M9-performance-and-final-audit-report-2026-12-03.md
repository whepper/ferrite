# M9 performance evaluation and final audit — report (2026-12-03)

**Status:** MEASUREMENT AND AUDIT EVIDENCE — NOT ACCEPTANCE, NOT A FORMAL G6 PASS. OD-23 granted for the bounded M9 scope.

**Baseline:** `origin/main @ 8d4e6b4` (M8 merged). Reference platform Apple Silicon / `aarch64-apple-darwin`, Rust/Cargo 1.99.1, `--release`.

## 1. A/B performance (preliminary; not the fixed-sample G6 protocol)

Benchmark: `rust/examples/aac_bench_wav.rs` with the new `AAC_WAV_ENGINE=fpe|q31` selector; the 4 committed 48 kHz stereo WAVs + one 4× repeated music item (5 rows); `AAC_WAV_REPS=15`, `AAC_WAV_WARMUP=2`; paired per fixture. Committed pins are the Q31 arm; the FPE arm ran with `AAC_WAV_SKIP_PINS=1` because the example's pins predate the OD-12 default flip (a documentation gap in the benchmark example, not a production issue).

| Fixture | VBR-6 encode Δ | VBR-5 encode Δ |
|---|---|---|
| m7-music-stereo-48k | −0.47 % | +3.61 % |
| m7-speech-clean-stereo-48k | −1.20 % | +0.25 % |
| m7-speech-pauses-stereo-48k | +1.22 % | +1.96 % |
| m8-music-eroica-stereo-48k | +0.97 % | +2.69 % |
| m7-music-stereo-48k-x4 | −1.94 % | +2.22 % |
| **paired median** | **−0.47 %** | **+2.22 %** |

- The two VBR points disagree in sign; the per-fixture spread is ±2–4 %, consistent with measurement noise at 15 repetitions and a 5-item sample. The pre-M7 OD-10 baseline was **+1.60 %** median across 162 operating points.
- **No formal G6 claim:** `08` §3.2 requires a fixed-sample paired design with a predeclared N and a 95 % CI of the median. This run is a preliminary probe only; the formal protocol was not executed at the predeclared N. Treat G6 as **PRELIMINARY / INCONCLUSIVE**.
- The FPE output is not bit-identical to the Q31 arm (M4–M7 documented value differences), so encode-time comparisons include different decision paths — the benchmark is a throughput probe, not a like-for-like arithmetic comparison.

## 2. Final audit (FPE-9.2)

- **Q31 kernels unchanged (ADR-0005):** `git log --stat` over the M7 commits on `energy.rs`/`thresholds.rs`/`tns.rs`/`psy.rs` shows only:
  - `psy.rs` 3/3 lines — `pub(crate)` visibility bumps (M7.2);
  - `tns.rs` 12/4 — the bit-identical stack-array filter (M7.3) + 4/4 doc/const (OD-22).
  No Q31 arithmetic, comparison, tolerance, or representation change.
- **Default engine:** FPE is the production default (OD-12, merged); Q31 remains selectable via `PsyEngineKind` and is the numerical reference. The roadmap's G9 wording ("default Q31") is **superseded by OD-12** and is recorded as such.
- **Downstream/manifest:** no change to the encoder frontend, rate control, quantization, bitstream assembly, or `Cargo.toml`/dependencies in the M7/M8/M9 work.
- **Re-executed:** focused `fpe::` 400/7/10 (the 7 pre-existing pins); Tier-A 780/0/12; `production_baseline` 2/2; R2.2 monitor 7/7 exit 0; `aac-convert` green; licensing + `git diff --check` clean.

## 3. Risk-register update (FPE-9.3)

`docs/fpe/10-risk-register.md` updated with the M9 measured outcomes (see the appended section there). Resolved/retained:
- R-01 (Q31 intact): retained, evidence = the audit above.
- R-06/R-07/R-09/R-10 (state/pair/grouping): retained, mitigated by the M5/M6/M7 suites and the differential harness.
- R-11/R-12 (reference testing/validation): retained; Tier-B still BLOCKED.
- R-19 (M2 pass-through): closed by M3+ (the value lane is float; the pass-through contract no longer applies).

## 4. Boundary

No production change. G6 is preliminary/inconclusive, not a pass. The independent AI review (separate artifact) is G8-partial, not acceptance. The OD-11 listening trials and owner acceptance remain outstanding.
