# Stage 2 WP-A — increment 2: Q31↔FPE contextual census, path-(a) pre-onset decoded-error trace, corpus registration

**Date:** 2026-12-07
**Lifecycle:** **IMPLEMENTED INCREMENT 2 OF AN AUTHORIZED (OD-28) MEASUREMENT WORK PACKAGE — NOT ACCEPTANCE, NO PERCEPTUAL CLAIM, NO INTEROPERABILITY CLAIM (D3 (b): non-FDK decoder requirement recorded-unmet)**
**Authorization:** [OD-28](../assessment/Stage2-WPA-D1-D3-authorization-request-2026-12-07.md); predecessor: [increment-1 report](Stage2-WPA-increment-1-harness-readiness-report-2026-12-07.md) (harness-readiness gate PC-1/PC-2 PASS).
**Baseline:** `main @ 8f0fa5c` (PR #64 merge); implementation branch `feat/stage2-wpa-increment2`.
**Scope guard:** measurement-only allowlist; test-gated additions to `rust/src/aac_enc/wp_a.rs` only; no production-path change, no pins, no tolerances, no CI change, no OD-11 change; WP-B not authorized and not started.

## 1. What was implemented

Two additions to the test-only WP-A harness (`rust/src/aac_enc/wp_a.rs`):

1. **Q31↔FPE contextual comparison census** (`wp_a_q31_fpe_contextual_census`): for each development fixture plus one committed licensed R2.2 fixture (10 s, 471 frames), both engines encode the same PCM under identical pinned settings and the increment-1 comparator classifies every access-unit difference. Q31 is exercised strictly as the **contextual control** (Stage 2 plan §1): these differences are pre-existing Q31↔FPE differences (OD-10 lineage), **not attributed to any candidate**. Structural invariants only are asserted (identical access-unit counts — framing depends only on the shared PCM/feeder path); **no value pins are created**; the per-fixture results are printed diagnostics for this report.
2. **Path-(a) pre-onset decoded-error trace** (`wp_a_pre_onset_decoded_error_click`): encodes `click-mono` (FPE, VBR-5, 48 kHz), decodes with the prebuilt `aac-dec` (FDK-lineage check) via the M5.a opt-in discipline (`AAC_DEC_BIN`; **loud skip** with `WP_A_SKIP` when the decoder is not provisioned — a skip is never a pass), brute-forces the delay-compensating integer lag over ±2048 samples by minimum squared error, computes per-1024-sample-frame decoded RMS error, and correlates the error of pre-attack frames (the frames preceding a detected attack — the late-detection/pre-echo region) against the rest. Structural assertions only (one error window per frame; the fixture contains attacks); **no perceptual threshold is asserted** — a trace anomaly justifies diagnosis, never an audible-quality claim.

## 2. Results

### 2.1 Q31↔FPE contextual census (`cargo test --locked -p ferrite-aac --lib wp_a -- --nocapture`, run at `main @ 8f0fa5c` + this increment)

| Fixture | Access units | Differing units | Equal-length payload changes | Length changes | Transport-only | Totals match |
|---|---|---|---|---|---|---|
| click-mono | 25 | 9 | 1 | 8 | 0 | no |
| onset-stereo | 49 | 43 | 30 | 13 | 0 | no |
| sine-stereo-44100 | 45 | 45 | 5 | 40 | 0 | no |
| onset-mono-44100 | 45 | 10 | 2 | 8 | 0 | no |
| music-stereo (R2.2, 10 s) | 471 | 252 | 42 | 210 | 0 | no |

Observations (diagnostic, not judgments):

- The Q31↔FPE streams differ substantially and pre-existing-ly; this is consistent with the OD-10 recorded bitrate difference (median −0.07 %) and the known divergence classes. It is **not** evidence about any Stage-2 candidate.
- **The census validates PC-1's purpose on real data:** 42 differing `music-stereo` access units and 30 `onset-stereo` units carry **equal-length payload changes** — differences a bit-count or side-information-only comparator would miss entirely.
- Zero transport-only differences across all five fixtures (expected: ADTS headers depend on frame length only, and length changes co-occur with payload changes).

### 2.2 Pre-onset decoded-error trace

Skipped in the recording environment (`WP_A_SKIP wp_a_pre_onset_decoded_error_click missing_env=AAC_DEC_BIN`): the FDK-lineage decoder binary was not provisioned in this run, so **no decoded-error numbers exist**. The trace executes end-to-end when `AAC_DEC_BIN` is provisioned (structural assertions cover alignment completeness and attack presence). Per D3 (b), the non-FDK decoder requirement remains **unmet** and no interoperability claim is made; the `aac-dec` FDK-lineage check also did not run here.

## 3. Corpus registration (development / screening / confirmatory, Stage 2 plan §4)

**Development set (diagnosis), hash-pinned:**

- Deterministic in-repo resynthesis (`testdata.rs`): `click-mono`, `onset-stereo`, `sine-stereo-44100`, `onset-mono-44100`.
- Committed licensed R2.2 fixtures (48 kHz stereo, 10 s, 471 frames; SHA-256 pins in `rust/src/aac_enc/testdata.rs::R22_WAV_FIXTURES`, provenance `testdata/m55-PROVENANCE.txt` / `m8-PROVENANCE.txt`):
  - `m7-music-stereo-48k` (`b49e10a1…3f3086`), `m7-speech-pauses-stereo-48k` (`67d69a64…a4d3`), `m7-speech-clean-stereo-48k` (`3dfb7dcb…6ff`), `m8-music-eroica-stereo-48k` (`4413c8a4…868b`).

**Recommended screening split (owner confirmation requested, not assumed):** development/diagnosis primarily on `speech-clean-stereo` + `music-stereo` (used by the census above); screening replication on `speech-pauses-stereo` + `music-eroica-stereo` — satisfying the plan §4 rule (reproduce on ≥2 screening items) without re-using diagnosis material as confirmation.

**Confirmatory set:** not yet locked; must be registered (hashes) before any candidate work begins and not inspected until the candidate and analysis plan are frozen (plan §4). This registration makes no selection and locks nothing.

## 4. Validation

- `cargo test --locked -p ferrite-aac --lib wp_a` — **8 passed, 0 failed** (6 increment-1 tests + census + pre-onset trace; the latter reported its loud skip in this environment).
- Full-lib regression state is unchanged from the increment-1 report: 18 pre-existing failures on clean `main @ 5c49ce3`/`8f0fa5c`, all reference/oracle-gated or stale pins (`r21b_p0b_*` pin-vs-OD-27-movement mismatch awaiting owner disposition); this increment adds no pins and touches no production path.
- `bash rust/tools/check-licensing.sh` — exit 0 (module notice in place since increment 1).

## 5. Remaining work to complete the D1 first deliverable

1. Provision `AAC_DEC_BIN` and record the pre-onset decoded-error numbers for the traced fixture (then extend the trace to the screening fixtures).
2. Owner disposition on the `r21b_p0b_*` pre-existing pin mismatch (reported in increment 1; not re-recorded here).
3. Owner confirmation of the recommended screening split (§3) and any additional material for the confirmatory set.

## 6. Limitations

This increment produces diagnostic comparisons and an executable trace, not candidate evidence: no FPE arithmetic change exists to compare against the frozen post-OD-27 FPE reference yet. No audible-artifact claim, no bitrate-saving claim, no conformance claim, no interoperability claim (D3 (b) recorded-unmet; the FDK-lineage decode did not run in this environment). WP-B remains unauthorized until a separate owner decision (plan §6 D4–D7).
