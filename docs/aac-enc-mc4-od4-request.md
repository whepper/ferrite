# OD-MC-4 — Authorization Request: Encoder API Extension

**Status: GRANTED 2026-12-25 — IMPLEMENTATION AUTHORIZED (bounded by this request)**

**Date:** 2026-12-25
**Request ID:** OD-MC-4
**Milestone:** MC.4 of [Multichannel AAC Spec](aac-enc-multichannel-spec.md) (Rev 2)
**Baseline:** `main @ 6abd5e9` (MC.3 committed)
**Prior authorization:** OD-MC-1/OD-MC-2/OD-MC-3 granted and complete (MC.1, MC.2, MC.3)

---

## 1. Purpose

Request bounded owner authorization to implement **MC.4**: remove the public mono/stereo restriction in `Encoder::new`, expose multichannel AAC-LC encoding (1–8 channels) through the public API on both engines, enforce the D2 Raw-only rule for channel configurations 11/12/14, update the `UnsupportedConfiguration` message/docs, and validate the public API surface for all reachable layouts.

MC.2/MC.3 already made the internal `StreamEncoder` element-aware for all 10 `ChannelMode` layouts; the public API remains the only gate.

## 2. Scope

### 2.1 In scope

**A. Public API gate (`encoder.rs`)**
- Remove the hardcoded `ch == 1 || ch == 2` condition in `Encoder::new`; accept every channel count validated by `EncoderConfig` (1–8 via `ChannelMode::from_channel_count`), keeping the 44.1/48 kHz and ADTS/Raw screening and `ConfigError` mapping.
- Enforce **D2 (Raw-only for configs 11/12/14)** at construction: an ADTS configuration whose `ChannelMode::channel_config() > 7` (publicly: 7-channel 6.1 → config 11; crate-internal aliases 7.1-rear/top-front if ever exposed) must be rejected by `Encoder::new` with `EncodeError::UnsupportedConfiguration`. Existing `adts.rs` rejection stays as defense-in-depth (`adts.rs` is NOT modified).
- Update `EncodeError::UnsupportedConfiguration` doc comment and `Display` text: the validated matrix becomes 1–8 channels (configs 1–7 over ADTS; all configs over Raw) × 44.1/48 kHz.
- Update `Encoder::new` rustdoc, module-level docs, and any tests pinning the old "mono/stereo" error wording. Error variant shape and mono/stereo behavior remain unchanged.

**B. Driver and layout validation (`stream_driver.rs`, `config.rs`)**
- Confirm `StreamEncoder::with_config` has no remaining single-element/mono-stereo-only restriction; remove/update any stale assert or doc comment identified in the MC.0 findings (`StreamEncoder::with_config` assert, `mode` derivation already uses `cfg.channel_mode()`).
- `config.rs`: no production behavior change expected — channel validation (1–8), effective-channel CBR ranges, ASC for all channel configs, and `audio_specific_config()` are already in place from MC.0/MC.1/MC.3. Only minor doc updates or constructor-level D2 validation if required by the stop-condition review; report any deviation.

**C. Tests (additive, in the allowed files' `#[cfg(test)]` modules)**
- Public `Encoder` construction + encode + `audio_specific_config()` for channel counts 1–8 on Q31 and FPE, covering ADTS (1–6, 8) and Raw (1–8, including 7-channel 6.1).
- Rejections: channel counts 0 and 9+ still fail at `EncoderConfig` (`UnsupportedChannelCount`); 7-channel (`SevenChannels61`, config 11) + ADTS fails at `Encoder::new` (`UnsupportedConfiguration`); 7-channel + Raw succeeds.
- Public API ASC values match `EncoderConfig::audio_specific_config()` for all reachable layouts; 6.1 ASC carries channel configuration 11.
- Existing mono/stereo API matrix and byte-identical pins remain green; updated error-message tests only where they asserted the old "mono/stereo" text.

### 2.2 Open design point — 8-channel layout selection (proposed resolution)

The public API selects layout by channel count only (`EncoderConfig::channel_mode()` → `ChannelMode::from_channel_count`). That maps:

- 1→Mono, 2→Stereo, 3→ThreeChannels, 4→FourChannels, 5→FiveChannels, 6→SixChannels51, 7→SevenChannels61 (config 11, Raw-only), 8→EightChannels71 (config 7, ADTS-supported).

The two additional 8-channel variants (`EightChannels71Back`, config 12; `EightChannels71TopFront`, config 14) share 8 channels and are already constructible/encode-tested internally via `StreamEncoder::with_config_for_mode`, but cannot be selected through the existing public API. Adding a public layout selector would be a **new public API surface** not described in the spec.

**Proposal (granted by default if OD-MC-4 is granted as written):** MC.4 exposes the 8 channel-count layouts (1–8 channels) through the existing public API; the two 8-channel aliases stay crate-internal for now, with their ASC values (12/14) already unit-tested in `channel_map.rs`/`config.rs`. Public alias selection is deferred to a separate owner decision if desired. **Amend OD-MC-4** if you want a public layout selector included in MC.4.

### 2.3 Out of scope

- `channel_map.rs`, `frame.rs` (MC.1 complete — report defects instead)
- `adts.rs`, `pcm.rs`, `bitenc.rs`
- `rate.rs` (MC.3 complete), `psy.rs`, `block_switch.rs`, `fpe/*`
- `aac-convert`, GUI, oracle/reference provisioning
- Changing mono/stereo output behavior or bitstream bytes
- PCE for configs 11/12/14
- Adding a public layout selector unless the owner amends this request
- MC.5 decode validation and benchmarking

## 3. Allowed Files

Production code changes allowed only in:
- `rust/src/aac_enc/encoder.rs`
- `rust/src/aac_enc/stream_driver.rs` (constructor assert/doc cleanup only)
- `rust/src/aac_enc/config.rs` (minor doc/validation only if needed)

Test-only changes allowed in the same files' `#[cfg(test)]` modules.

**Allowlist amendment 2026-12-25 (owner-approved):** `rust/tests/production_api.rs` may receive a test-only update to replace the stale 6-channel ADTS rejection with the MC.4 matrix (6-channel ADTS accepted; 7-channel ADTS rejected per D2). No production code changes.

**No other files may be modified.** If a required change outside this allowlist is discovered, stop and report.

## 4. Suggested Work Packages

1. **WP1** — `Encoder::new` gate removal, D2 ADTS rejection, message/doc updates (mono/stereo byte-identical)
2. **WP2** — `StreamEncoder::with_config` cleanup + public multichannel construction/encode smoke path
3. **WP3** — tests: all reachable layouts public API (both engines), rejections, ASC, updated error-message pins
4. **WP4** — validation gates

## 5. Regression Gates

Run from `rust/` unless noted:

1. `cargo test --locked -p ferrite-aac --lib production_baseline` (mono/stereo byte-identical)
2. `cargo test --locked -p ferrite-aac --lib multichannel_mc2_tests`
3. `cargo test --locked -p ferrite-aac --lib multichannel_mc3_tests`
4. `bash ../.github/scripts/run-self-contained-lib-tests.sh -p ferrite-aac` (expect 794+ passed / 0 failed / 39 ignored)
5. `cargo test --locked --test cbr`
6. From repo root: `bash rust/tools/check-licensing.sh`
7. `git diff --check`

## 6. Acceptance Criteria

1. `Encoder::new` accepts channel counts 1–8 for 44.1/48 kHz, ADTS (configs 1–7) and Raw (all layouts reachable by channel count)
2. 7-channel 6.1 + ADTS is rejected at construction per D2; 7-channel + Raw encodes; 8-channel + ADTS encodes (config 7)
3. Invalid channel counts (0, 9+) remain rejected via `ConfigError::UnsupportedChannelCount`
4. `EncodeError::UnsupportedConfiguration` message/docs reflect the multichannel matrix
5. Public `Encoder::audio_specific_config()` returns correct values for all reachable layouts (including 6.1 → config 11)
6. Mono/stereo API and output remain byte-identical; existing tests pass
7. No changes outside allowlist

## 7. Stop Conditions

Stop and report if:
- Any change outside the allowed files becomes necessary (especially `adts.rs`, `channel_map.rs`, `frame.rs`)
- Mono/stereo output changes by even one byte, or an existing public API/error variant changes shape
- D2 ADTS rejection cannot be enforced cleanly in `Encoder::new` without touching `adts.rs` or `config.rs` beyond minor validation
- Any conflict appears between `ChannelMode::from_channel_count` and the spec layout table
- A public layout selector turns out to be required for acceptance (report and request owner amendment)

## 8. Subagent Execution

If authorized, implementation will be delegated to an agreed subagent model (`opencode-go/deepseek-v4.1-flash` or `opencode-go/muse-ember-1.1`) with the scope, allowlist, stop conditions, and no-commit-without-request rule in the prompt.

## 9. Decision

**GRANTED 2026-12-25 as written** — owner selected "Grant OD-MC-4 as written" via digest decision on 2026-12-25, including the proposed 8-channel alias resolution (aliases remain crate-internal via `with_config_for_mode`; public API exposes the 8 channel-count layouts 1–8 ch). Bounded by the scope, allowlist, regression gates, and stop conditions in this request.
