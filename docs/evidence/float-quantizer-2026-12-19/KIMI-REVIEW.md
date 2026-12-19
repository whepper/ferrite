# Independent review — Variant B follow-up (Kimi K3.1 Pro)

**Reviewer:** Kimi K3.1 Pro (`opencode-go/kimi-k3.1-pro`, variant `high`), session `ses_d718cc8d8ffetPuO5ATj6FNKVx`.
**Date:** 2026-12-19.
**Scope:** Owner-requested review-only pass on `REPORT-B-FOLLOWUP.md`, its patches and logs; read-only, no re-run, no repository or scratch edits. Reviewed against baseline `main @ d307e71` (Ferrite 2.0.1).

**Reviewer summary:** PASS WITH FINDINGS; reject-and-stop recommendation unchanged. Medium: synthetic boundary floor-flip probe does not prove the Q31 boundary is not the cap. Low: extreme-gain q=0 can produce 0*inf NaN in optimized inverse path; production SIMD estimate is optimistic. Fast-path guard, byte-equality evidence, CPU direction, and matched-CBR conclusion otherwise check out; 43 exactly rate-matched SQAM pairs remain negative on both metrics.

## Verdict: **PASS WITH FINDINGS**

The evidence supports the report’s **reject-and-stop** recommendation. I found no decision-changing flaw in the fast path, CPU measurements, or matched-bitrate experiment.

1. **Medium — “Q31 boundary is not the cap” is stronger than the probe proves.**  
   The 0.291%/0.072% calculations are implemented as described (`scripts/fu_probe_boundary.py:75-90`), but they measure **floor changes on synthetic inputs**, not distortion, rate-control, or objective-quality sensitivity. Comparing that frequency with the 6.666% table-versus-exact mismatch is not an apples-to-apples quality bound. The probe uses synthetic gains/magnitudes, not actual spectra or an end-to-end native-f64 encoder. Thus `REPORT-B-FOLLOWUP.md:208-215` supports “the boundary introduces a much smaller numerical perturbation and is not an evidenced explanation for B’s loss,” but not categorically “removing it would not rescue the result.”  
   **Recommendation impact:** none for Variant B as tested; only avoid using this as a definitive argument against a separately motivated native-f64 experiment.

2. **Low — an extreme-gain zero-quantizer edge contradicts unconditional exactness.**  
   Naive inverse quantization returns immediately for `q == 0` (`variant-b-quant-f64.patch:44-49`). Optimized code instead evaluates `table[0] * inverse_scale` (`variant-b-opt-quant-f64.patch:130-137`). For sufficiently large gain—approximately `gain >= 3977`—`inverse_scale` overflows to infinity while nonzero input can quantize to zero; optimized distortion then computes `0 * inf = NaN`, unlike naive B. This is outside the realistic/tested gain range and does not undermine the observed stream equality, but a production helper should retain the explicit `q == 0` return.  
   **Recommendation impact:** none.

3. **Low — production SIMD effort is optimistic; profiling is coarse.**  
   A 1–2-day NEON prototype is plausible, but 3–5 days for production scalar + NEON/AVX2 paths, cross-platform determinism, differential tests, and pin migration is optimistic, especially versus the original study’s 5–10-day estimate (`REPORT.md:313`). The one-second, roughly 800-leaf profiles are suitable for coarse attribution, not precise cycle accounting. CPU timing also uses only three short, fixed-order runs (`scripts/fu_encode.py:97-100`), so exact percentages are host-specific. Nevertheless, the consistent paired medians convincingly support “much faster than naive B, still slower than integer NEON.”  
   **Recommendation impact:** none; productionization is not recommended anyway.

### What checks out

- **Fast-path reasoning:** `sqrt(x*sqrt(x))` is algebraically correct. For `mag < 16384`, the `1e-8` guard is thousands of f64 ULPs wide, comfortably covering plausible few-ULP sqrt/pow/product disagreement; near-integer, large, and non-finite cases use naive `powf`. Sign removal, normal zero handling, table construction, and `MAX_QUANT` early-outs otherwise preserve naive semantics. The 80/80 VBR and 100/100 CBR byte matches are strong corpus evidence, though not an exhaustive proof. Cross-platform libm risk is correctly acknowledged at `REPORT-B-FOLLOWUP.md:232`; `log2` should be included alongside `powf`/`exp2`.
- **Matched-bitrate conclusion:** no material statistical or rate-control confounder changes it. Both variants use the same CBR policy, and Q31 parity isolates the FPE change. Pooling and small fixture sample size limit inference, but all target medians are negative and track-level results agree. My read-only reanalysis of the **43 SQAM pairs with exactly equal delivered byte rates** still gives ViSQOL median **−0.00222** (11/43 up) and Zimtohrli **−0.00412** (6/43 up). Sparse VBR interpolation is appropriately secondary.

**Bottom line:** rejecting optimized B on quality-per-bit grounds and retaining OD-40 hybrid SCF + Q31 is well supported: optimized B costs more CPU while producing small, consistent objective regressions at matched rate. No missing check is likely to reverse that adoption decision. Code modernization alone does not justify the added libm, SIMD, determinism, and pin-maintenance burden absent a separate architectural goal.
