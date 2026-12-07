# Stage 2 WP-A — increment 4: full-corpus pre-onset trace; path-(a) baseline problem not reproduced; harness defect found and fixed

**Date:** 2026-12-07
**Lifecycle:** **IMPLEMENTED INCREMENT 4 OF AN AUTHORIZED (OD-28) MEASUREMENT WORK PACKAGE — NOT ACCEPTANCE, NO PERCEPTUAL CLAIM, NO INTEROPERABILITY CLAIM (D3 (b): non-FDK decoder requirement recorded-unmet)**
**Authorization:** [OD-28](../assessment/Stage2-WPA-D1-D3-authorization-request-2026-12-07.md); predecessors: [increment 1](Stage2-WPA-increment-1-harness-readiness-report-2026-12-07.md), [increment 2](Stage2-WPA-increment-2-census-preecho-report-2026-12-07.md), [increment 3](Stage2-WPA-increment-3-preecho-trace-report-2026-12-07.md).
**Baseline:** `main @ 7e0a8c2` (PR #66 merge); implementation branch `feat/stage2-wpa-increment4`.
**Scope guard:** measurement-only allowlist; test-gated changes to `rust/src/aac_enc/wp_a.rs` only; no production-path change, no pins, no tolerances, no CI change; WP-B not authorized and not started.

## 1. Harness defect found and fixed (stop-and-investigate discipline)

Extending the trace to the full fixture list surfaced a **harness defect introduced by the increment-3 edit**: a stacked duplicate `#[test]` attribute on `wp_a_pre_onset_decoded_error` registered the test **twice** in the test binary. The two concurrent copies raced on shared temp files (`wp-a-preecho/{fixture}.aac`, `.dec.wav`), which produced two *different* number sets for the same fixture within one run (e.g. `music-stereo` pre-onset mean 1352.0 vs. 33.1). Per the OD-28 stop-and-investigate rule, the anomaly was investigated **before** being reported as a result: the divergence was a harness file race, **not encoder nondeterminism** (the encoder is deterministic; both copies encode identical bytes). Fixed on this branch:

- the duplicate attribute is removed (single registration; the wp_a suite is back to 8 unique tests);
- `pre_onset_trace` now writes to a **unique per-invocation temp directory** (atomic run counter), so no two runs ever share mutable files — the defect class cannot recur.

The increment-3 report's numbers are unaffected (that run's duplicate copies happened to produce identical output; the recorded values match the fixed single-copy run).

## 2. Full-corpus pre-onset trace (VBR-5, FPE, provisioned pinned-reference `aac-dec`)

Run: `AAC_DEC_BIN=/tmp/m5a-build/aac-dec cargo test --locked -p ferrite-aac --lib wp_a -- --nocapture --test-threads=1` at `main @ 7e0a8c2` + this increment — **8 passed, 0 failed**. Every decode clean (exit 0, empty stderr); lag = +1600 samples on all fixtures.

| Fixture | Feeder frames | Attacks | Pre-onset mean RMS (n) | Other mean RMS (n) | Overall max RMS |
|---|---|---|---|---|---|
| click-mono | 25 | 1 | — (n=0) | 24.364 (25) | 420.721 |
| music-stereo | 471 | 30 | 33.081 (57) | 46.408 (414) | 150.270 |
| speech-clean-stereo | 471 | 22 | 3.831 (41) | 11.522 (430) | 53.712 |
| speech-pauses-stereo | 471 | 19 | 4.027 (34) | 12.901 (437) | 69.359 |
| music-eroica-stereo | 471 | 1 | — (n=0) | 122.568 (471) | 214.816 |

The two n=0 fixtures carry their single attack at/near the stream head, so they have no pre-onset region (recorded honestly, not argued away).

## 3. Diagnostic conclusion and the §5.5 assessment

**No fixture shows elevated pre-onset error.** On every fixture with a pre-onset region, the pre-onset mean error is *lower* than the stream's other-frame mean (quiet-before-onset behaviour, not pre-echo smearing). Under the recommended screening split (speech-pauses-stereo, music-eroica-stereo as screening carriers), **the baseline problem — elevated pre-onset error / audible pre-echo — is not reproduced on the screening items either**.

Per the Stage 2 plan §5.5 kill rules, the artifact-fix track for path (a) has hit its kill condition: *"kill or defer the quality track if the artifact cannot be reproduced on two screening items."* **No candidate is or will be proposed for path (a).** The recommendation to the owner is:

1. **Defer the path-(a) artifact-fix track** (the pre-echo hypothesis is not substantiated on the registered corpus at VBR-5), **retaining all WP-A tooling** (comparator, accounting, attack log, pre-onset trace) for robustness, interoperability and measured-performance work — exactly the §5.5 "on kill, retain the measurement tooling" outcome.
2. The remaining discovery budget may, by separate owner direction, probe the other registered hypotheses (stereo-image collapse; rate-control recovery), each starting from its own §4 diagnosis — nothing here pre-authorizes that.
3. The time-box clock continues to run from the OD-28 grant; the owner decides whether to spend the remainder on hypotheses (b)/(c) or to close discovery.

These numbers justify diagnosis and the deferral recommendation only; **no audible-quality claim of any kind is made** — in particular, "no elevated pre-onset error on this corpus at VBR-5" is a statement about this workload and this protocol, not a universal result.

## 4. Validation

- `cargo test --locked -p ferrite-aac --lib wp_a` — 8 passed, 0 failed (with the decoder provisioned; loud `WP_A_SKIP` without).
- The duplicate-registration defect is fixed; the harness now has exactly 8 unique test registrations.
- `bash rust/tools/check-licensing.sh` — exit 0; `git diff --check` — clean.
- Full-lib regression state unchanged (18 pre-existing failures documented in increment 1; no new pins; no production path touched).

## 5. Limitations

Two fixtures have no pre-onset region (attack at the stream head); their silence is not evidence about pre-echo. The trace measures decoded waveform error against a delay-compensated FDK-lineage decode at one operating point (VBR-5) on the registered corpus; the non-FDK decoder requirement remains unmet (D3 (b)) and no interoperability claim is made. WP-B remains unauthorized until a separate owner decision (plan §6 D4–D7); nothing in this report is a WP-B entry.
