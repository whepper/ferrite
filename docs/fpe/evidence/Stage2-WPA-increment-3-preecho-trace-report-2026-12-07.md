# Stage 2 WP-A — increment 3: provisioned pre-onset decoded-error trace, first path-(a) diagnostic numbers

**Date:** 2026-12-07
**Lifecycle:** **IMPLEMENTED INCREMENT 3 OF AN AUTHORIZED (OD-28) MEASUREMENT WORK PACKAGE — NOT ACCEPTANCE, NO PERCEPTUAL CLAIM, NO INTEROPERABILITY CLAIM (D3 (b): non-FDK decoder requirement recorded-unmet)**
**Authorization:** [OD-28](../assessment/Stage2-WPA-D1-D3-authorization-request-2026-12-07.md); predecessors: [increment 1](Stage2-WPA-increment-1-harness-readiness-report-2026-12-07.md) (PC-1/PC-2 gate), [increment 2](Stage2-WPA-increment-2-census-preecho-report-2026-12-07.md) (census + opt-in trace).
**Baseline:** `main @ 6f385c1` (PR #65 merge); implementation branch `feat/stage2-wpa-increment3`.
**Scope guard:** measurement-only allowlist; test-gated changes to `rust/src/aac_enc/wp_a.rs` only (the pre-onset trace generalized to mono/stereo and multiple fixtures, error windows aligned to feeder frames); no production-path change, no pins, no tolerances, no CI change; WP-B not authorized and not started.

## 1. Decoder provisioning (M5.a discipline; identity verified first)

- Reference checkout: pinned commit `f14ad40a574a4132df947d15e9fb14bee91cc8a5` in a separate worktree (`/tmp/fdk-ref-pinned`) — the session's local checkout of `whepper/fdk-aac-reference` is one publication-prep commit (`026568c`) ahead of the pin, the exact situation the OD-26 request §3 documented; the worktree checkout **passes `rust/tools/check-reference.sh`** (exit 0). The checkout itself was not modified.
- Build: `cmake -S /tmp/fdk-ref-pinned -B /tmp/m5a-build -DBUILD_PROGRAMS=ON -DCMAKE_BUILD_TYPE=Release` then `cmake --build /tmp/m5a-build --target aac-dec -j 8` — both exit 0. Decoder SHA-256 prefix `725dc48b45a04d73…`; environment compilers via `cc`/`c++`.
- The decode is the **FDK-lineage check** (M5.a discipline: exit 0 **and** empty stderr enforced by `run_decode`). Per D3 (b), the non-FDK decoder requirement remains **unmet**; no interoperability claim is made.

## 2. Trace implementation changes

`wp_a_pre_onset_decoded_error` (renamed from the increment-2 click-only variant):

- generalized to mono/stereo via a `pre_onset_trace(bin, fixture, sr, ch)` helper — channel-aware deinterleave, per-channel alignment;
- the lag search runs on a 48 000-sample/ch prefix for efficiency (full-length error at the found lag);
- **error windows are aligned to feeder frames** (one window per feeder frame, one per attack-log entry; flush-tail windows beyond the source length carry 0.0), so the trace, the attack log, and the access units share one frame index space;
- loud `WP_A_SKIP` retained when `AAC_DEC_BIN` is not provisioned (skip ≠ pass).

## 3. Recorded trace numbers (VBR-5, FPE, both fixtures)

Run: `AAC_DEC_BIN=/tmp/m5a-build/aac-dec cargo test --locked -p ferrite-aac --lib wp_a -- --nocapture` at `main @ 6f385c1` + this increment — **9 passed, 0 failed**.

| Fixture | Feeder frames | Detected attacks | Lag | Pre-onset mean RMS (n) | Other mean RMS (n) | Overall max RMS |
|---|---|---|---|---|---|---|
| click-mono | 25 | 1 | 1600 | — (n=0) | 24.364 (25) | 420.721 |
| music-stereo (10 s, licensed) | 471 | 30 | 1600 | 33.081 (57) | 46.408 (414) | 150.270 |

All decodes were clean (exit 0, empty stderr). The delay-compensating lag is +1600 samples for both fixtures (consistent with the encoder-delay/priming relationship; sign convention of the harness is "decoded index = source index + lag").

## 4. Diagnostic reading (not a judgment, not a claim)

- **click-mono**: the single detected attack sits at the stream head (feeder frame 0), so this fixture has **no pre-onset region** (n=0 windows, recorded honestly). It is a poor carrier for the late-attack/pre-echo hypothesis as traced; the click is present from the first frame.
- **music-stereo**: 30 attacks, 57 pre-onset windows. The pre-onset region's mean decoded error (33.1) is **lower**, not higher, than the rest of the stream (46.4). **No elevated pre-onset error was found on this fixture at VBR-5.**
- Per the plan §5.5 kill rules this is exactly the evidence that must **not** trigger a fix: the baseline problem (audible pre-echo / elevated pre-onset error) is **not reproduced** on the two fixtures traced so far. No candidate is proposed. Discovery continues within the time-box on the remaining screening material (owner confirmation of the split pending; `speech-pauses-stereo` and `music-eroica-stereo` are natural next carriers), and the trace anomaly rule stands: these numbers justify diagnosis only, never an audible-quality claim.

## 5. Validation

- `cargo test --locked -p ferrite-aac --lib wp_a` — 9 passed, 0 failed (without `AAC_DEC_BIN`: loud skip on the decode trace; with it: full pass, numbers above).
- `bash rust/tools/check-licensing.sh` — exit 0; `git diff --check` — clean.
- Full-lib regression state unchanged (18 pre-existing failures documented in increment 1; no new pins; no production path touched).

## 6. Limitations

Two fixtures traced; the screening split and confirmatory corpus are not yet owner-confirmed/locked. The trace measures decoded waveform error against a delay-compensated FDK-lineage decode only; the non-FDK decoder requirement remains unmet and no interoperability claim is made. The absence of elevated pre-onset error on these fixtures is a statement about this workload and this protocol, not a universal result. WP-B remains unauthorized until a separate owner decision (plan §6 D4–D7).
