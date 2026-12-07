# Stage 2 WP-A — increment 1: harness-readiness gate (PC-1/PC-2), payload accounting, comparator, path-(a) attack log

**Date:** 2026-12-07
**Lifecycle:** **IMPLEMENTED INCREMENT 1 OF AN AUTHORIZED (OD-28) MEASUREMENT WORK PACKAGE — NOT ACCEPTANCE, NO PERCEPTUAL CLAIM, NO INTEROPERABILITY CLAIM**
**Authorization:** [OD-28](../assessment/Stage2-WPA-D1-D3-authorization-request-2026-12-07.md) (D1–D3 granted 7 December 2026; D2 = path (a) late attack detection / audible pre-echo; D3 = (b) non-FDK decoder requirement recorded-unmet). The two-maintainer-week discovery time-box clock started at the grant.
**Baseline:** `main @ 5c49ce3` (OD-28 grant record merge); implementation branch `feat/stage2-wpa-harness`.
**Scope guard:** measurement-only allowlist (test-gated `#[cfg(test)]` module); no production-path change; no FPE arithmetic, block-switch, threshold, pin, tolerance, CI, or OD-11 change; WP-B not authorized and not started.

## 1. What was implemented

New test-only module `rust/src/aac_enc/wp_a.rs` (registered `#[cfg(test)] pub(crate) mod wp_a;` in `rust/src/aac_enc.rs`), containing:

1. **ADTS access-unit splitting and payload accounting** (`split_adts`, `account`, `AdtsUnit`): complete access units parsed from a concatenated stream; 7-byte transport header split from payload; FNV-1a 64-bit content hashes over the whole unit and over the payload alone; per-unit actual payload bits plus transport totals (M5.b payload/header split). Malformed streams (bad syncword, truncated frame) stop loudly.
2. **Access-unit comparison** (`compare_streams`, `AuComparison`, `AuDiff`, `OutcomeClass`): complete streams through flush compared unit-by-unit byte-for-byte and by content hash; differences classified as `EqualLengthPayloadChange` / `LengthChange` / `TransportOnly`; the three outcome classes (a)/(b)/(c) plus the explicit `AuChangedUnverified` state, with every class statement understood as per-stream, under the pinned protocol, and never a universal proof of safety.
3. **Divergence ordering** (`divergence_ordering`, `DivergenceReport`): the first local value/decision difference is recorded separately from the first changed access unit; the ordering invariant (first local ≤ first changed AU) is asserted; the local-difference-without-AU-change case is distinguished.
4. **Encoding helper** (`encode_fixture`): both arms under identical pinned settings (fixture, engine, VBR mode, `FRAME_LENGTH`, ADTS transport, `PcmFeeder` chunking); skipped frames abort loudly, never silently.
5. **Path-(a) attack log** (`attack_log`, `AttackLogEntry`): per-frame block-switch attack decisions for the traced fixture, driven directly on the fixture frames — the upstream §1.1 choice only, never affected by FPE arithmetic.

## 2. Harness-readiness gate — PC-1 / PC-2 results

The OD-28 §4 gate requires both positive controls to pass **before** any real comparison is evaluated:

- **PC-1 (equal-length payload change) — PASS** (`wp_a_pc1_equal_length_payload_change_detected`): a real encoded middle access unit with one mutated payload byte at constant length is detected at the mutated unit, classified `EqualLengthPayloadChange`, totals deliberately match (exposing a bit-count-only comparator), and the outcome is not class (a); class-(b)/(c) assignment is exercised via the decoded-comparison input.
- **PC-2 (delayed divergence) — PASS** (`wp_a_pc2_delayed_divergence_ordering`): first local difference (frame 2) and first changed access unit (frame 5) are reported as separate, ordered events; the local-only case (divergence that never reached the payload on the stream) and the no-divergence case are both distinguished.

## 3. Validation

Commands (from `rust/`):

- `cargo test --locked -p ferrite-aac --lib wp_a` — **6 passed, 0 failed** (PC-1, PC-2, accounting-covers-whole-stream with `adts_len` cross-check, identical-arms class (a), truncated-stream loud stop, attack-log records decisions).
- `cargo test --locked -p ferrite-aac --lib` — 810 passed, **18 failed, all pre-existing on clean `main @ 5c49ce3`**: the failure sets with and without this change are byte-identical (`diff` of the sorted `FAILED` lists: empty). No regression introduced. Examples: `r21b_p0b_*` pins expect `sine-stereo` FPE ADTS byte length 3147 while the current build emits 3217 (a post-OD-27 pin/movement mismatch); the remaining failures are reference/oracle-gated tests requiring opt-in environment provisioning.
- `bash rust/tools/check-licensing.sh` — exit 0.

**Stop-condition report (not re-recorded, owner disposition requested):** the pre-existing `r21b_p0b_*` pin failures look like pins predating the OD-27 recorded movement (the OD-27 decision record tabulates byte-length movements for these monitors). Per the OD-28 stop conditions, no pin or tolerance is re-recorded by this work package; the mismatch is reported here for an owner disposition.

## 4. Remaining work to complete the D1 first deliverable

1. **Pre-onset decoded error** for path (a): delay-compensated decode of the traced frames (the existing M5.a `AAC_DEC_BIN` opt-in discipline) plus pre-onset window error extraction; env-gated, loud skip.
2. **Q31 contextual comparison run** (contextual control; no attribution of existing Q31↔FPE differences to any candidate) and a candidate-side placeholder honoring the primary causal comparison rule (frozen post-OD-27 FPE vs. candidate FPE).
3. **Corpus/hash registration** for the traced fixtures and the development/screening/confirmatory set separation (plan §4).
4. **D3 (b) marking**: every subsequent WP-A report must mark the non-FDK decoder interoperability requirement **unmet** and make no interoperability claim; the FDK-lineage `aac-dec` check runs only.

## 5. Limitations

This increment implements and validates the harness-readiness gate and measurement plumbing; it evaluates no candidate and produces no comparison evidence beyond the controls and the identical-arms check. No audible-artifact claim, no bitrate-saving claim, no conformance claim, and no interoperability claim is made or implied. WP-B remains unauthorized until a separate owner decision (plan §6 D4–D7).
