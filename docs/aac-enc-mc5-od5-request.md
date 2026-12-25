# OD-MC-5 — Authorization Request: Validation and Testing

**Status: DRAFT — OWNER DECISION REQUESTED — NOT AUTHORIZED**

**Date:** 2026-12-25
**Request ID:** OD-MC-5
**Milestone:** MC.5 of [Multichannel AAC Spec](aac-enc-multichannel-spec.md) (Rev 2)
**Baseline:** `main @ 2e58f79` (MC.4 committed)
**Prior authorization:** OD-MC-1/OD-MC-2/OD-MC-3/OD-MC-4 granted and complete (MC.1–MC.4)

---

## 1. Purpose

Request bounded owner authorization to implement **MC.5**: comprehensive validation of the now-public multichannel encoder — independent decode validation, channel-order verification, LFE content verification, mono/stereo byte-identical regression, ADTS/Raw transport matrix validation, AudioSpecificConfig validation, and performance benchmarking — plus any test-only infrastructure needed to run these checks in local/CI decoder lanes.

No production code changes are authorized. If validation uncovers a production defect, stop and report it for a separate decision/OD.

## 2. Scope

### 2.1 In scope

**A. Independent decode validation (all reachable layouts)**
- Layouts via public `Encoder` API: 1–8 channels (`Mono`, `Stereo`, `3.0`, `4.0`, `5.0`, `5.1`, `6.1`, `7.1`), on both Q31 and FPE engines.
- Transports: ADTS for channel configurations 1–7 (1–6 and 8 channels); Raw for all reachable layouts including 6.1 (config 11).
- Decode streams with an independent decoder and verify: no decode errors, expected sample rate/channel count, expected frame/sample length, and non-silent/plausible waveform energy per channel.
- Local decoder available: **macOS CoreAudio** (`afconvert`/`afinfo`, present) for ADTS streams. **FFmpeg/ffprobe are present but broken** in this environment (Homebrew ffmpeg 9.0.2 requires `libx265.217.dylib`; installed x265 provides `libx265.224.dylib`). Reference `aac-dec` binary / pinned reference checkout is still not provisioned locally (MC.0 §2).
- Proposed approach: add decoder-backed tests following the existing `rust/tests/decoded_fidelity.rs` convention (`#[ignore = "requires ffmpeg on PATH"]` or equivalent, run in CI's existing ffmpeg decoder lanes where FFmpeg works) and run local validation with CoreAudio `afconvert` where possible. Raw access units decode validation uses FFmpeg/CI or documented structural checks locally if no Raw decoder is available; report clearly what was locally vs CI-verified.

**B. Channel mapping / ordering verification**
- Deterministic per-channel tone fixtures (each WAV-ordered input channel carries a distinct frequency). Encode, decode with an independent decoder, and verify each decoded output channel contains the expected tone (Goertzel/DFT energy), confirming the end-to-end WAV→`mapCfg`→AAC element→decoded channel order for every reachable layout and both transports where decoding is available.
- Include the crate-internal 8-channel aliases (`EightChannels71Back`, `EightChannels71TopFront`) in unit/structural coverage where public decode is not applicable.

**C. LFE content verification**
- Fixtures with a distinct low-frequency tone (≤120 Hz) on the LFE input channel and distinct mid/high tones on other channels; verify decoded LFE channel retains low-frequency energy and that LFE structural early-outs (restricted bandwidth, no TNS/pre-echo artifacts) behave; verify other channels do not receive the LFE signal and LFE does not leak into other channels.
- Cover layouts with LFE: 5.1 (6.1 in Raw), 6.1, 7.1, plus internal aliases 7.1-rear/7.1-top-front.

**D. Regression and transport/ASC validation**
- Mono/stereo byte-identical pins remain green (`production_baseline`, self-contained lib suite, CBR/VBR pins).
- ADTS/Raw matrix: ADTS accepted for configs 1–7; 6.1 + ADTS rejected per D2; Raw accepted for all reachable layouts; ADTS header channel_configuration matches layout.
- `audio_specific_config()` exact vectors/fields for all reachable layouts including 6.1 (config 11) and internal aliases 12/14 tested at config/channel-map level.
- Determinism sanity for multichannel streams (same input → identical bytes across runs) where practical.

**E. Performance benchmarking (report-only)**
- Measure encode time/throughput for all reachable layouts × both engines × VBR/CBR (e.g., 10 s 44.1/48 kHz fixtures, multiple runs) and compare against mono/stereo baseline; record in the MC.5 evidence report. No hard CI performance gate; flag anomalous scaling (e.g., superlinear blowups) for follow-up.

**F. Test-only infrastructure**
- Add deterministic in-memory PCM/WAV fixture generators (no committed binary fixtures required) and decoder helpers; place tests in `rust/tests/` (new file and/or existing `decoded_fidelity.rs`/`cbr.rs`) and/or `#[cfg(test)]` modules in `rust/src/aac_enc/**`.
- Reuse existing CI decoder lanes where possible. If a CI workflow/script edit is required to run the new decoder-backed multichannel tests, it is allowed (see allowlist) and must be reported.

### 2.2 Out of scope

- Production code changes in `rust/src/aac_enc/**` (any defect found → stop and report; fixes require separate owner approval/allowlist)
- Fixing the local FFmpeg/Homebrew/x265 installation or provisioning the private reference checkout (environment change — owner decision if required; CoreAudio + CI FFmpeg lanes are the proposed path)
- Oracle capture against the FDK reference (`tools/enc-oracle` multichannel extension, reference build) — reference checkout unavailable per MC.0; explicitly deferred/waived for MC.5 unless owner amends
- `aac-convert`, GUI, release/docs updates (MC.6)
- Changing mono/stereo bitstream output or public API shape

## 3. Allowed Files

- `rust/tests/**` (test-only additions/updates; e.g. new `multichannel` integration test and/or `decoded_fidelity.rs`)
- `#[cfg(test)]` modules in `rust/src/aac_enc/**` (test-only changes; no production-code behavior changes)
- `.github/workflows/ci.yml` and `.github/scripts/**` (only if needed to run the new decoder-backed tests in existing decoder lanes)
- `docs/evidence/mc5-validation-2026-12-25.md` (new evidence report: exact commands, environment, fixtures, measured results, local-vs-CI verification status, exclusions)

**No production code may be modified.** If a required production change or other file is discovered, stop and report.

## 4. Suggested Work Packages

1. **WP1** — test fixtures/helpers + multichannel channel-order and LFE tests (CoreAudio/FFmpeg decoder-gated)
2. **WP2** — decode validation for all reachable layouts/transports (ADTS + Raw) and both engines; CI wiring if needed
3. **WP3** — regression/transport/ASC/determinism validation
4. **WP4** — performance benchmark + evidence report
5. **WP5** — run all gates and report; no commits

## 5. Regression Gates

Run from `rust/` unless noted:

1. `bash ../.github/scripts/run-self-contained-lib-tests.sh -p ferrite-aac` (expect 798+ passed / 0 failed / 39 ignored)
2. `cargo test --locked -p ferrite-aac --lib production_baseline` (3/3)
3. `cargo test --locked --test production_api` (7/0)
4. `cargo test --locked --test cbr` (8 passed / 0 failed / 1 ignored)
5. New MC.5 tests pass locally to the extent the available decoder supports (CoreAudio/FFmpeg-gated behavior documented; decoder-missing skips fail loudly or are `#[ignore]` consistent with repo convention)
6. From repo root: `bash rust/tools/check-licensing.sh` and `git diff --check`

## 6. Acceptance Criteria

1. Independent decode validation performed and documented for all reachable layouts/transports/engines (with local/CI verification status explicit; no silent skips)
2. Channel order verified against WAV→FDK `mapCfg` mapping via distinct per-channel tones for every layout decodable with an independent decoder (and structural/unit coverage for aliases)
3. LFE content verified (low-frequency energy present in LFE output; no leak to other channels; structural early-outs intact)
4. ADTS/Raw matrix and D2 6.1 ADTS rejection verified; ASC values correct for all layouts
5. Mono/stereo byte-identical pins and all existing gates green
6. Performance benchmark results recorded per layout/engine with anomalous scaling flagged if present
7. Evidence report present with exact commands, environment, inputs, results, and exclusions
8. No production code changes

## 7. Stop Conditions

Stop and report if:
- Any production code change becomes necessary (bug found in encoder/psy/rate/frame/ADTS/config/ASC) — do not patch production code
- A decode failure or channel-order/LFE defect is found
- A required change outside the allowlist is needed
- Local decoder availability makes a required acceptance item unverifiable without environment changes or reference provisioning

## 8. Subagent Execution

If authorized, implementation will be delegated to an agreed subagent model (`opencode-go/deepseek-v4.1-flash` or `opencode-go/muse-ember-1.1`) with the scope, allowlist, stop conditions, and no-commit-without-request rule in the prompt.

## 9. Decision

**Owner decision requested:** Grant OD-MC-5 bounded to the scope, allowlist, regression gates, stop conditions, and the decoder/tooling approach above (CoreAudio local + existing CI FFmpeg lanes; reference oracle deferred)?

- **Grant** → MC.5 validation begins immediately.
- **Amend** → specify amendments (e.g. provision/fix FFmpeg or reference decoder first, include oracle capture).
- **Withhold** → MC.5 remains unauthorized.
