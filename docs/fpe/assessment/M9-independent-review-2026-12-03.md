# Independent AI model review — FPE M9 (2026-12-03)

**Status:** INDEPENDENT AI MODEL REVIEW — NOT HUMAN OR ORGANIZATIONAL APPROVAL; NOT OWNER ACCEPTANCE; NOT PERCEPTUAL EVIDENCE; CLOSES NO GATE.

**Reviewer:** a fresh-context read-only AI subagent (not the implementing session). **This is an AI model review, not perceptual evidence.**

**Baseline:** `feat/fpe-m9-performance` @ `5838a4a` (based on `origin/main` @ `8d4e6b4`). Reference platform Apple M5 / `aarch64-apple-darwin`, Rust 1.99.1.

**Verdicts:** performance framing PASS WITH FINDINGS; reproducibility **FAIL (HIGH)**; benchmark scope PASS WITH FINDINGS; Q31 audit PASS; default-engine behaviour PASS (docs findings); downstream/manifest PASS at source level; risk register PASS WITH FINDINGS; provenance PASS WITH FINDINGS; validation reproduction PASS. **Overall: PASS WITH FINDINGS — no BLOCKER; 1 HIGH, 3 MEDIUM, 4 LOW, INFO.**

## Findings (as raised)

**HIGH**
- **H-1** — the A/B point estimates were not reproducible: same commit/platform reruns gave different signs (report VBR-6 −0.47 % / VBR-5 +2.22 %; reviewer +0.45 %/−1.34 %, −0.25 %/+0.73 %, −0.87 %/−0.26 %). The VBR-5 +2.22 % was not reproduced; the sign flips with arm order (thermal/cold-first confounding). The report's conservative "not a G6 pass" conclusion stands, but the point estimates are not evidence-grade. *Remediated under OD-24 with an arm-order re-measurement; the +2.22 % estimate was withdrawn and G6 marked NOT EVALUATED.*

**MEDIUM**
- **M-1** — benchmark pin logic inverted: the committed pins are the Q31 arm, but the example asserted them only for FPE (default run failed; Q31 never pin-checked). *Fixed: assert Q31, skip FPE; env vars documented; `skip_pins` printed.*
- **M-2** — FPE-9.1 attribution/allocation audit missing; R-13/R-14 not dispositioned. *Partially remediated: coarse allocator counter added; attribution profiling recorded as not executed; R-13/R-14 disposed.*
- **M-3** — risk-register table retained stale/contradictory wording (R-11 "G1–G5 pass", R-01 "Q31-default output", "no Q31 refactor"). *Reconciled.*

**LOW** — Q31 audit range/method imprecision (fixed); "no downstream change" broadened beyond source level (qualified); stale "default Q31" in `09`/source comments (amendment + comments); INDEX/request annotation (corrected).

## What the reviewer did not verify

The owner's external statements/authority chain; raw M9 logs/arm order/thermal state (none in the repo at review time); private-workbench artifacts; the OD-11 listening trials; C↔FPE Tier-B; the full pre-M7 Q31 history; GitHub CI; allocation profiling/attribution; other platforms/thermal states; the workbench manifest.

## Explicit statement

This is an AI model review, not human or organizational approval, not owner acceptance, and not perceptual evidence. A review verdict is not acceptance; owner acceptance is a separate act. The reviewer was read-only and modified nothing.
