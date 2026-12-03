# OD-25 — Formal G6 performance evaluation (pre-registration) — OWNER DECISION

**Granted:** 3 December 2026 by explicit owner statement in the project conversation ("let's do the outstanding stuff except listening trials"), recorded per the OD-4 precedent.

**Bounding record:** `docs/fpe/08-performance-strategy.md` §3.2/§3.4/§4; the M9 report; this pre-registration.

**Purpose:** run the **formal fixed-sample G6** evaluation of total encoder throughput (FPE vs Q31) on the reference platform, with the analysis pre-registered **before** the confirmatory data are collected.

## Pre-registration (written before the confirmatory run)

- **Workload:** `AAC_WAV_VBR=6`, the 5 committed fixtures including the 40 s `m7-music-stereo-48k-x4` row; `AAC_WAV_INTERLEAVE=1`, `AAC_WAV_SKIP_PINS=1`; warmup 2.
- **Paired difference:** per pair, `pct = (fpe_encode_ns / q31_encode_ns − 1) × 100` (positive = FPE slower), computed from the benchmark's per-run `encode_ns` (init excluded, push+flush included).
- **Arm order:** balanced deterministic alternation `(rep + fixture_index) % 2` (both orders equally represented).
- **Pilot (variability only, no decision):** n = 60 pairs (12 reps × 5 fixtures), VBR-6, same controls. Results: sd = 0.859 %, median = −0.062 %, IQR = 0.666 %, lag-1 autocorrelation ρ = −0.152 (no material serial dependence, no remedy applied).
- **Target CI half-width:** h = 1 % (strictly below the +2 % budget).
- **Confirmatory N:** **30 pairs** (6 reps × 5 fixtures), predeclared. The planning formula gives N ≈ 5; the order-statistic CI simulation from the pilot distribution gives a mean half-width of 0.238 % (p95 0.360 %) at N = 30, comfortably below h = 1 %.
- **CI method:** exact distribution-free order-statistic 95 % CI for the median: for n = 30, the lower/upper order statistics are the 10th and 21st of 30 (binomial, P(Bin(30,0.5) ≤ 9) ≤ 0.025).
- **Test / decision:** single analysis at N. **G6 PASS iff the 95 % CI upper bound ≤ +2 %**; an interval entirely below −2 % is a measured improvement and also passes; a CI straddling +2 % is **INCONCLUSIVE** (not a pass). No optional stopping, no top-up, no re-analysis.
- **Outlier rule:** none predeclared; all 30 pairs are analyzed and reported. If a run fails (panic/missing row), the run is void and the planned N is not silently changed — report the failure.
- **Serial dependence check at analysis:** lag-1 autocorrelation of the paired differences in collection order is reported; if |ρ| > 0.3, the result is reported as INCONCLUSIVE (the fixed-sample CI assumes approximate independence).

## Scope

Benchmark/evidence only; no production change. The result is recorded in the M9/G6 evidence, not as owner acceptance.

**Out of scope:** the OD-11 listening trials; C↔FPE Tier-B (separate, blocked on the C reference); owner acceptance.