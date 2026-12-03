# Formal G6 result — total encoder throughput (2026-12-03)

**Status:** FORMAL G6 EVIDENCE — measurement result. Not owner acceptance. Analysis executed once at the pre-registered N (OD-25).

**Pre-registration:** [M9 OD-25 formal G6 pre-registration](M9-OD25-formal-G6-preregistration-2026-12-03.md) (written before the confirmatory run).

## Result

- Workload: VBR-6, 5 committed 48 kHz fixtures (incl. the 40 s `m7-music-stereo-48k-x4`), interleaved balanced arms, warmup 2.
- Confirmatory sample: **n = 30 pairs** (6 reps × 5 fixtures), exactly the pre-registered N.
- Paired encode-time difference (`FPE/Q31 − 1`, positive = FPE slower):
  - **median = −0.0486 %**
  - **exact distribution-free 95 % CI (10th/21st of 30) = [−0.5707 %, +0.1365 %]**
  - mean −0.2345 %, sd 0.5563 %, min −1.250 %, max +0.843 %
  - lag-1 autocorrelation ρ = +0.076 (within the pre-registered |ρ| ≤ 0.3; no serial-dependence remedy)
  - arm-order split: FPE-first median +0.007 %, Q31-first median −0.077 % (balanced, consistent)

## G6 decision (pre-registered rule)

**G6 PASS** — the 95 % CI upper bound **+0.1365 % ≤ +2 %**. The interval is narrow and essentially centred on zero; FPE is statistically indistinguishable from Q31 on total encoder throughput at this workload. No optional stopping, no re-analysis.

## Notes / limits

- One workload family (VBR-6, 48 kHz stereo); the pre-M7 OD-10 baseline covered VBR-1…6. This formal run does not claim across all VBR points.
- The FPE output differs from Q31 by the documented M4–M7 value differences, so this is a throughput comparison, not a like-for-like arithmetic comparison.
- Attribution profiling remains not executed (separate evidence gap, R-13 residual).
- The raw pair log is `g6_confirm_vbr6.tsv` (private measurement archive); the summary above is the single pre-registered analysis.

**This is measurement evidence, not acceptance and not perceptual evidence.**