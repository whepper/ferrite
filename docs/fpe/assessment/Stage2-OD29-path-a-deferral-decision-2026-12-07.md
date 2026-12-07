# Stage 2 — OD-29 owner decision: path-(a) artifact-fix track deferred; WP-A tooling retained

**Date:** 2026-12-07
**Lifecycle:** **OWNER DECIDED (OD-29) — DISPOSITION RECORDED**
**Authority:** explicit owner statement in the project conversation — "Merged. I follow your recommendation here." — in response to the increment-4 report's §3 recommendation ([increment-4 report](../evidence/Stage2-WPA-increment-4-full-corpus-preecho-report-2026-12-07.md)). Same authority mechanism as OD-4…OD-28 (recorded per the OD-4 precedent). Bounded by the recommendation it adopts.

## 1. Decision

The owner adopts the Stage 2 plan §5.5 kill-rule outcome for the path-(a) artifact-fix track:

1. **The path-(a) artifact-fix track (late attack detection / audible pre-echo) is DEFERRED.** The baseline problem was not reproduced on the registered corpus at VBR-5 (five fixtures traced; no elevated pre-onset error on any fixture; under the recommended screening split the artifact did not reproduce on the screening items either — the plan §5.5 kill condition is met). No candidate is or will be proposed for path (a).
2. **All WP-A tooling is RETAINED** — the access-unit comparator with PC-1/PC-2 readiness controls, payload accounting, the attack log, and the pre-onset decoded-error trace — for robustness, interoperability, and measured-performance work, per the plan §5.5 "on kill, retain the measurement tooling" outcome.
3. **Hypotheses (b) (stereo-image collapse) and (c) (rate-control recovery) are NOT probed at this time.** The increment-4 recommendation framed them as requiring separate owner direction; none was given. The OD-28 discovery time-box therefore closes with this disposition. A future probe of (b)/(c) would start from its own plan §4 diagnosis phase and is **not** pre-authorized by this record.

## 2. What this decision is not

- OD-29 is **not acceptance** of any milestone and **closes no gate**.
- It makes **no perceptual claim** — in particular, "no elevated pre-onset error on the registered corpus at VBR-5" is a statement about that workload and that protocol, not a universal result, and the deferral is not evidence that pre-echo is impossible elsewhere.
- It does **not modify OD-11** (the listening-test preparation remains registered exactly as it was) and makes no interoperability or conformance claim (the non-FDK decoder requirement remains unmet per D3 (b)).
- It does **not authorize WP-B or any encoder-decision change**; WP-B remains gated behind plan §6 D4–D7 after WP-A evidence review — and the present evidence supports deferral, not entry.

## 3. OD-28 work-package state after this decision

The OD-28 D1 first deliverable is complete in substance: frozen comparison baseline, complete payload accounting (transport/payload split), the harness-readiness gate (PC-1/PC-2 PASS), the Q31↔FPE contextual census, the full-corpus path-(a) trace with the provisioned pinned-reference decode, corpus registration, and the deferral evidence this disposition adopts (increments 1–4, [INDEX](../INDEX.md)). The D3 (b) non-FDK decoder requirement remains recorded-unmet. The discovery time-box opened by the OD-28 grant closes with this disposition.

## 4. Recommended next work (not authorized by this record)

With the quality track deferred and the tooling retained, the natural next candidates are the non-quality tracks the Stage 2 plan always kept open: independent decoder coverage (subject to D3 provisioning), explicit error handling/robustness work, and measured end-to-end performance work (OD-25-style interleaved benchmark against frozen post-OD-27 FPE). Any such work package needs its own owner direction.
