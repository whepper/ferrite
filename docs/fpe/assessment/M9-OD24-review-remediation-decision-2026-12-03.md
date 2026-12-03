# OD-24 — M9 independent-review remediation (benchmark/docs only) — OWNER DECISION

**Granted:** 3 December 2026 by explicit owner statement in the project conversation ("Yes please."), recorded per the OD-4 precedent.

**Bounding record:** [M9 independent review](M9-independent-review-2026-12-03.md) findings H-1, M-1–M-3, L-1–L-4.

**Scope (benchmark/docs only):**
- M-1: fix the benchmark pin logic (committed pins are the Q31 arm; assert Q31, skip FPE), document `AAC_WAV_ENGINE`/`AAC_WAV_SKIP_PINS`, print `skip_pins`.
- H-1: re-measure with alternating arm order, record raw logs/arm order, and replace the report's point estimates with the observed range; mark G6 **not evaluated**.
- M-2: add a coarse allocation audit (global allocator counter in the benchmark example); record attribution as not executed; disposition R-13/R-14.
- M-3: reconcile the risk-register table wording (R-01, R-11, "no Q31 refactor") and add R-13/R-14.
- L-1/L-2/L-3/L-4: audit-range precision, "downstream **source**" wording, stale "default Q31" docs/comments, INDEX/request annotation.

**Explicitly NOT included:** any production arithmetic/Q31/representation/tolerance/pin/CI/monitor change; a formal G6 pass; the OD-11 listening trials; owner acceptance.

**Boundary:** benchmark-only code and docs. The independent review remains an AI review, not acceptance.