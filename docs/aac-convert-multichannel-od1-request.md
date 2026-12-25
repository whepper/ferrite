# OD-AAC-CONVERT-MC-1 — Authorization Request: Multichannel `aac-convert` Library + CLI

**Status: GRANTED 2026-12-25 as written — IMPLEMENTATION AUTHORIZED (bounded by this request)**
**Date:** 2026-12-25
**Request ID:** OD-AAC-CONVERT-MC-1
**Milestone:** `aac-convert` multichannel extension, Rev 2 of [`docs/aac-convert-multichannel-spec.md`](aac-convert-multichannel-spec.md) (incorporates owner clarifications of 2026-12-25)
**Baseline:** `main @ 8507a04` (discovery, spec Rev 2, and OD request committed; encoder MC.0–MC.6 complete at `8a37d68`; Ferrite 2.1.0 release preparation; no tag/publish)
**Prior evidence:** [`docs/evidence/aac-convert-multichannel-discovery-2026-12-25.md`](evidence/aac-convert-multichannel-discovery-2026-12-25.md) (discovery report plus dated owner clarification/disposition section)
**Related accepted contract:** [`docs/aac-enc-multichannel-spec.md`](aac-enc-multichannel-spec.md) (encoder MC.0–MC.6 complete; D1 element ordering, D2 Raw-only configs 11/12/14, D3 WAV channel order)

---

## 1. Purpose

Request bounded owner authorization to implement the `aac-convert` converter library + CLI multichannel extension: encode 1–8 channel inputs (mono, stereo, 3.0, 4.0, 5.0, 5.1, 6.1, 7.1) with the existing `ferrite-aac` multichannel encoder, targeting **HandBrake/video-pipeline use cases**, with M4A output for all 8 layouts (including 6.1 channel configuration 11 via Raw + 4-bit ASC), ADTS output for channel configurations 1–7, clear rejection of 6.1 + ADTS, and **multichannel audio-only** behavior for >2 channels (no loudness/ReplayGain, source/user tags, cover art, gapless signalling or album preparation) — while keeping mono/stereo converter output **byte-identical**, the encoder library untouched, and the GUI compiling/working mono/stereo.

**Owner clarifications received 2026-12-25 are incorporated:** (1) primary use case is apps like HandBrake/video pipelines, not music-library conversion, prioritizing WAV/AIFF/FLAC/ALAC multichannel decoding, WAV-order→FDK `mapCfg` routing, canonical 5.1/7.1 and 1–8 ch streams, and container/channel-layout signalling suitable for HandBrake/FFmpeg/CoreAudio; (2) >2-channel output is deliberately **multichannel audio-only**; (3) a defined documentation work package is required. The resolved/proposed decision set D1–D7 below is **part of the grant**; the owner may amend any item when granting. Implementation must not begin until the owner grants the OD.

The request does not authorize tag/publish, GUI changes, `tools/` changes, encoder-library changes, MKV/video muxing or HandBrake integration, up/downmix, remapping, new sample rates/bit depths, layout selectors, 7.1 aliases, changelog/release notes/version bumps, or golden re-recording.

## 2. Scope

### 2.1 In scope

**A. Input envelope and audio pipeline (WP1)**
- `AudioProperties::validate` accepts channels 1–8; 0 and 9+ remain `UnsupportedChannels` with updated message.
- `StreamResampler` accepts channels 1–8 (rubato planar buffers are already channel-parameterized); update gate/error text; preserve exact length/alignment/determinism.
- Keep dither/wide reduction/chunking/gapless accounting channel-generic; add multichannel tests (16/24/32-bit/float, 24-bit TPDF determinism, resampling 3–8 channels, chunk independence, clipping notice).
- Replace 3-channel rejection tests with >8-channel rejection fixture (in-memory/test-generated WAV where possible; committed fixture only if needed with owner-approved manifest change); treat `three-channel-48k-16.flac` as a positive 3.0 fixture and update fixture README/generator description.

**B. Transport, containers and format validation (WP2)**
- Implement D2: `TransportType::Raw` for all M4A output (all 8 layouts incl. 6.1), `TransportType::Adts` for ADTS output; `Sink` validates raw payloads are non-empty instead of parsing ADTS headers; keep mono/stereo M4A bytes identical to pinned goldens.
- Fix `adts::validate` to derive expected channel configuration from layout (`ChannelMode::from_channel_count(channels).channel_config()`) instead of comparing to channel count; tests for configs 1–7 including 8-channel 7.1/config 7.
- Implement D4: pre-validate 6.1 (7 channels, config 11) + ADTS and return `ConvertError::UnsupportedChannelsForFormat` (non-exhaustive; clear actionable message suggesting M4A) before temp output/encoder creation; add stable batch category mapping; add additive format-aware planning helper for batch dry-run/CLI while preserving `probe_planned_input(path, resample)` and `PlannedInput` variants for GUI.
- Verify actual converter M4A outputs for `mp4a.channelcount` + 2-byte ASC (`esds`) for all layouts incl. 6.1 (`11 D8` 48 kHz / `12 58` 44.1 kHz), faststart reservation and timing; no `chan` box unless D6 validation fails and owner separately approves.

**C. Multichannel audio-only behavior (WP3, D1)**
- For >2 channels: skip loudness/ReplayGain analysis entirely (single-file analysis and album loudness prepass not invoked; no loudness/ReplayGain/`iTunNORM` atoms; no generic "analysis failed" warning); skip source metadata/user tags (no source/user `ilst` atoms), cover art embedding and external cover extraction, gapless signalling (`iTunSMPB`, `edts`/`elst`) and album compilation/metadata preparation for multichannel members.
- Retain technical encoder identity in M4A `ilst`: only `©too` = `Ferrite <version> (<engine>)`; no other `ilst` atoms. ADTS carries no tags. Exact chosen behavior is stated in spec D1.
- Emit a clear, intentional per-file notice/warning explaining the multichannel audio-only behavior (no loudness/ReplayGain, metadata/user tags, cover art, gapless signalling); final text fixed in implementation and documented in WP5. Do not retain the generic loudness "analysis failed" warning as policy.
- Batch conversion (planning, dry-run, parallel workers, skip-existing, progress/verbose, atomic publish, stdio) still works for multichannel files; album-level metadata/cover/loudness features skipped for multichannel members while mono/stereo members keep existing behavior.
- Mono/stereo (1–2 channels) metadata/cover/loudness/gapless/album behavior and outputs remain completely unchanged.

**D. CLI, settings, batch, reporting (WP4)**
- Implement D3: raise `settings::BITRATE_MAX_KBPS` to 1120 kbit/s (7 effective × 160) and update CLI/settings/help messages to describe per-effective-channel ranges (mono 16–256; multichannel 16–160 per effective channel; generic range 16–1120); encoder per-file validation remains authoritative; update parity/CBR tests; GUI compiles and remains mono/stereo-compatible.
- Implement D7: keep `ConvertOptions`/`BatchOptions` fields and all public signatures unchanged; fix VBR nominal reporting via `EncoderConfig::nominal_bitrate()`; map batch verbose `channel_word` to `mono`, `stereo`, `3.0`, `4.0`, `5.0`, `5.1`, `6.1`, `7.1`; update `category_for` for `UnsupportedChannelsForFormat`; update USAGE/help to 1–8 channels and transport matrix.

**E. Documentation work package (WP5)**
- Update: `rust/convert/README.md`, `rust/docs/user-manual.md`, `rust/docs/aac-convert-integration-contract.md`, root `README.md` converter/CLI scope claims (distinguish library+converter 1–8 ch vs GUI mono/stereo), `docs/README.md` index/status entries, and implementation evidence under `docs/evidence/` (filename pattern `docs/evidence/aac-convert-multichannel-implementation-<YYYY-MM-DD>.md`). Update `rust/convert/tests/fixtures/README.md` / `generate.py` as needed for 3-channel fixture reclassification.
- Documentation must cover: multichannel converter support (input containers/layouts, outputs, WAV channel order contract and FLAC 4-ch quad / FLAC 7-ch 6.1 / noncanonical WAV-mask caveat, 6.1 M4A-only/ADTS restriction), HandBrake/video-pipeline intent and audio-only focus, exact skipped-features behavior/warnings and retained `©too` identity for >2ch, mono/stereo unchanged, CLI usage/limits. See spec §5.1 for the full checklist.
- Changelog, release notes and version bump are a separate later release step, not part of this implementation OD.

**F. Tests, validation, evidence (WP6)**
- Add multichannel converter unit/integration tests: layout/transport matrix, 6.1+ADTS rejection, 9+ rejection, 3.0 positive, M4A ASC/channelcount/faststart, ADTS headers, width/dither/resample, audio-only behavior (no loudness/tags/cover/gapless, `©too` only, notice, batch/mixed album, mono/stereo unchanged), determinism, summary/CBR, GUI parity/compile.
- Local macOS CoreAudio (`afconvert`/`afinfo`) decode/channel-order/LFE validation of **actual converter outputs** — ADTS (configs 1–7) and M4A (all 8 incl. 6.1) — recording commands/environment/results.
- Add FFmpeg-gated `#[ignore]` tests in existing `rust/convert/tests/independent_decode.rs` (run by existing CI `independent-m4a-verify` lane; no workflow change needed) covering ffprobe channel/codec/rate, decode success, WAVE-order tone routing (`-strict strict` as needed per MC.5), LFE isolation for 5.1/6.1/7.1, M4A metadata/`©too` expectations for multichannel audio-only; document local FFmpeg breakage (`libx265.217.dylib` missing; installed x265 has `.224`) and reference-decoder unavailability.
- Produce implementation evidence report at the completion date with baseline, commands, gate counts, local CoreAudio results, CI FFmpeg status, limitations, docs verification, no tag/publish statement.

### 2.2 Out of scope

- Desktop GUI (`gui/**`) multichannel UI/behavior changes; GUI must keep compiling and working mono/stereo with unchanged API/struct construction.
- MKV/video muxing, video containers, HandBrake integration/plugin work or non-audio pipeline work.
- Music-library extras for >2 channels (loudness/ReplayGain/`iTunNORM`, source/user tags, cover art, gapless signalling, album preparation) — intentionally skipped by D1; no weighted multichannel ebur128 implementation.
- `tools/**`, oracle/reference provisioning.
- Upmix/downmix, arbitrary channel remapping/reordering, user layout/channel-order options, new sample rates/bit depths, HE-AAC/SBR/PS, PCE/coupling, ADTS configs 11/12/14.
- 7.1-rear / 7.1-top-front aliases (crate-internal only).
- `rust/src/aac_enc/**` production/tests, encoder algorithm changes, mono/stereo byte changes, golden re-recording, new dependencies, tag/publish/release, changelog/release notes/version bump (separate later release step).
- `chan`/channel-layout box addition to M4A (only if validation proves necessary and owner separately approves).
- Changes to existing encoder spec/OD/evidence docs, tracked docs/indexes outside the documentation allowlist, or historical artifacts.

## 3. Decision set included in the grant (D1–D7; owner may amend)

Granting OD-AAC-CONVERT-MC-1 authorizes implementation using the decision set below. These are **not blocking questions**; the owner grants the OD with these decisions (amending any item explicitly if desired, e.g. `D3=B`). The lead-proposed resolutions are included in the grant request.

### D1 — Multichannel audio-only behavior for >2 channels (owner decision; resolved)

Owner decision 2026-12-25: loudness and other music-library extras are not needed for multichannel; >2-channel conversion is **multichannel audio-only**:

- Skip loudness analysis and album loudness prepass entirely for >2 ch; no loudness/ReplayGain/`iTunNORM` atoms; no generic "analysis failed" warning. No weighted ebur128 multichannel mapping.
- Skip source/user metadata tags, cover art embedding/extraction, gapless signalling (`iTunSMPB`, `edts`/`elst`), and album compilation/metadata preparation for multichannel members.
- M4A `ilst` retains only technical encoder identity `©too` = `Ferrite <version> (<engine>)`; no other `ilst` atoms. ADTS carries none.
- Emit a clear intentional per-file notice/warning explaining the multichannel audio-only behavior (no loudness/ReplayGain, metadata tags, cover art, gapless signalling).
- Batch conversion features (planning, dry-run, parallel, skip-existing, progress, atomic publish) still work; album-level features skipped for multichannel members.
- Mono/stereo (1–2 ch) behavior, tags, loudness, cover, gapless, album handling and bytes are completely unchanged.

### D2 — M4A encoder transport (lead-proposed; Option A)

- **Option A (selected):** M4A output uses `TransportType::Raw` for all layouts; ADTS output uses `TransportType::Adts`; M4A `Sink` validates raw access units are non-empty instead of parsing ADTS headers; `adts::validate` remains the ADTS validator (fixed per D4). Raw payloads are byte-identical to ADTS payloads for all layouts (MC.5); mono/stereo M4A bytes remain pinned by unchanged `tests/resample.rs` GOLDENS.
- Validation caveat (D2/D6): must validate actual converter outputs (not only minimal MC.5 wrappers) with local CoreAudio and CI FFmpeg; local FFmpeg is broken and no reference decoder is available — record limitations honestly.

### D3 — CBR target range and settings/CLI/GUI cap (lead-proposed; Option A)

- **Option A (selected):** raise `settings::BITRATE_MAX_KBPS` from 320 to **1120** kbit/s (7 effective × 160 kbit/s max; covers 7.1) and update CLI/settings/help messages to describe per-effective-channel ranges (mono 16–256; multichannel 16–160 kbit/s per effective channel: stereo 32–320, 5.1 80–800, 6.1 96–960, 7.1 112–1120; generic range 16–1120). Encoder per-file validation remains authoritative (generic values above a layout's max still fail with encoder range error); update `gui_settings_parity`/CBR tests; GUI shares constant, compiles and remains mono/stereo-compatible.

### D4 — 6.1 + ADTS rejection, validation, and format-aware dry-run (lead-proposed; Option A)

- **Option A (selected):** add non-exhaustive `ConvertError::UnsupportedChannelsForFormat` with clear actionable message suggesting M4A / `--format m4a`; validate in `convert_inner` after source properties are known and before temp output/encoder creation; add stable batch category in `batch::category_for` and CLI messaging; add additive format-aware planning helper (e.g. `probe_planned_input_for_format`) used by batch dry-run/CLI while preserving existing `probe_planned_input(path, resample)` and `PlannedInput` variants for GUI. Dry-run reports 6.1+ADTS as a planned failure.
- Fix `adts::validate` to compare the 3-bit header channel configuration with `ChannelMode::from_channel_count(channels).channel_config()` (7.1 = config 7 with 8 channels); tests for configs 1–7 and 6.1 rejection.
- M4A for 6.1 uses 4-bit ASC in `esds` (e.g. 48 kHz `[0x11, 0xD8]`, 44.1 kHz `[0x12, 0x58]`); no PCE.

### D5 — Channel-order / layout convention contract (lead-proposed; Option A)

- **Option A (selected bounded scope):** define/document/test contract as **canonical WAV channel order for the layout selected by channel count**; pass decoded channels through unchanged without mask validation or remapping in this milestone; document FLAC 4-channel quad / FLAC 7-channel 6.1 / noncanonical WAV-mask caveat in converter docs and user manual; add tone fixtures/tests for all layouts; optionally emit a non-fatal warning where ambiguous layout metadata is detectable if straightforward. Follow-up decision required if validation/mask/remap beyond this is needed.

### D6 — M4A channel layout box (retained recommendation)

- **No `chan` box**; rely on `mp4a.channelcount = channels` + 2-byte 4-bit ASC (`EncoderConfig::audio_specific_config()`, supports config 11). Validate actual converter M4A outputs with CoreAudio locally and FFmpeg in CI for all layouts incl. 6.1; if a decoder fails, **stop and request separate owner approval** for an additive `chan`/`UnknownBox` change (affects moov/faststart sizing). Validation caveat per D2: local FFmpeg broken; no reference decoder.

### D7 — Reporting/API boundary (owner-confirmed)

- Keep `ConvertOptions` and `BatchOptions` fields and all existing public function signatures unchanged (non-`#[non_exhaustive]`; exhaustive literals in tests/GUI); no new CLI flags.
- Single-file VBR nominal uses `EncoderConfig::nominal_bitrate()` (effective-channel total; mono/stereo values/text unchanged).
- Batch verbose `channel_word` maps 1–8 channels to layout labels: `mono`, `stereo`, `3.0`, `4.0`, `5.0`, `5.1`, `6.1`, `7.1` (update batch expectations).
- Batch categories updated for D4; skip-existing/parallel/progress/stdio unchanged; add multichannel tests.
- Update docs per WP5; changelog/release notes/version bump separate later release step.

## 4. Allowed files

Production code changes allowed only in:
- `rust/convert/src/lib.rs`
- `rust/convert/src/audio.rs`
- `rust/convert/src/adts.rs`
- `rust/convert/src/m4a.rs`
- `rust/convert/src/resample.rs`
- `rust/convert/src/loudness.rs`
- `rust/convert/src/main.rs`
- `rust/convert/src/settings.rs`
- `rust/convert/src/batch.rs`

If a discovered defect strictly requires touching another existing converter module (e.g. `rust/convert/src/dither.rs` comment/error text, `progress.rs` reporting), stop and report before editing — do not silently expand.

Test/fixture changes allowed in:
- `rust/convert/tests/*.rs` and `rust/convert/tests/common/` (including updating 3-channel rejection tests to a >8-channel fixture; **do not edit `GOLDENS` hash values**)
- `#[cfg(test)]` modules inside allowed production files
- `rust/convert/tests/fixtures/generate.py` and `rust/convert/tests/fixtures/README.md` (3-channel fixture reclassification and any added small WAV fixtures; prefer in-test-generated WAV fixtures; `rust/convert/Cargo.toml` fixture packaging allowlist is **not** authorized here without separate approval)
- `rust/convert/tests/fixtures/three-channel-48k-16.flac` stays (reclassified as supported 3.0 fixture; may add small WAV fixture(s) only if needed/approved)

Documentation changes (in authorized implementation change only):
- `rust/convert/README.md`
- `rust/docs/user-manual.md`
- `rust/docs/aac-convert-integration-contract.md`
- `README.md` (converter/CLI scope lines only; keep root encoder/library statements accurate and distinguish GUI scope)
- `docs/README.md` (index/status entries for revised spec/OD/evidence)
- new implementation evidence under `docs/evidence/` at WP6 with filename pattern `docs/evidence/aac-convert-multichannel-implementation-<YYYY-MM-DD>.md`

**No other files may be modified.** Explicitly excluded: `rust/src/**`, `rust/Cargo.toml`, `rust/convert/Cargo.toml`, lockfiles, `gui/**`, `tools/**`, `docs/aac-enc-multichannel-spec.md`, existing encoder decisions/evidence/tracked docs/indexes, `.github/workflows/ci.yml` (prefer existing `independent_decode` CI lane; if new test binary/workflow change needed, stop and report), `docs/aac-convert-multichannel-spec.md` / OD request drafts as implementation inputs (do not treat them as production files), and any release/tag/publish/changelog artifacts.

## 5. Work packages

May be adjusted with report; each WP must keep the mono/stereo regression gate green:

1. **WP1** — input envelope/validation 1–8ch, resampler 1–8ch, rejection fixture migration (>8ch; 3-channel fixture positive 3.0), width/dither/resample/chunking/gapless tests.
2. **WP2** — transport strategy D2 (Raw all M4A), `adts::validate` config fix, 6.1+ADTS pre-validation/error/planning D4, batch category, M4A 6.1/7.1 ASC/channelcount/faststart validation.
3. **WP3** — multichannel audio-only D1: skip loudness/album prepass/tags/cover/gapless/album prep for >2ch, retain `©too` only, deliberate per-file notice, batch compatibility tests, mono/stereo unchanged.
4. **WP4** — CLI/settings CBR range 16–1120/messages D3, summary/reporting D7 (nominal bitrate, channel labels), batch categories, USAGE/help, GUI compatibility verification.
5. **WP5** — documentation work package per spec §5.1: README, user manual, integration contract, root README scope claims, `docs/README.md` index entries, fixture README/generate updates; implementation evidence at WP6.
6. **WP6** — CoreAudio local validation of actual converter outputs, FFmpeg-gated CI tests in `independent_decode.rs`, full regression gates, implementation evidence report and close-out.

## 6. Regression gates

1. **Mono/stereo byte-identical:** `cargo test --locked -p aac-convert --test resample` (GOLDENS unchanged, 12/12 baseline) and full `cargo test --locked -p aac-convert` (incl. converter lib 177/177 baseline) pass; no golden re-recording.
2. **Encoder library untouched gates:** `bash ../.github/scripts/run-self-contained-lib-tests.sh -p ferrite-aac` (802 passed/0 failed/39 ignored baseline), `cargo test --locked -p ferrite-aac --lib production_baseline` (3/3), `cargo test --locked --test production_api` (7/7), `cargo test --locked --test cbr` (8/0/1) and doctests where run; no `rust/src/aac_enc/**` changes.
3. **GUI compatibility:** GUI builds/metadata/tests pass (`cargo metadata --locked --manifest-path gui/src-tauri/Cargo.toml --format-version 1`; GUI compile/tests if available); `rust/convert/tests/gui_settings_parity.rs` passes.
4. **Licensing/hygiene:** from repo root `bash rust/tools/check-licensing.sh` passes; `git diff --check` clean.
5. **Multichannel + audio-only validation:** new converter tests (layout/transport matrix, audio-only behavior, format-aware dry-run, batch/stdio/progress), local CoreAudio validation of actual outputs, CI FFmpeg-gated tests.

## 7. Acceptance criteria

1. 1–8 channel inputs convert to M4A for all 8 layouts (incl. 6.1) and ADTS for configs 1–7; 0/9+ fail typed without panic; existing 3-channel fixture converts as 3.0.
2. 6.1 + `--format adts` fails with `UnsupportedChannelsForFormat` (or chosen name) and clear actionable error suggesting M4A before output/temp creation; batch dry-run reports it via the additive format-aware helper; `probe_planned_input`/`PlannedInput` API preserved for GUI; no PCE/truncated header.
3. ADTS headers carry correct configs validated against `ChannelMode::channel_config()` (7.1 = config 7 with 8 channels); M4A `mp4a.channelcount`/ASC/faststart/timing correct for all layouts.
4. Multichannel audio-only D1 implemented and tested for >2ch: no loudness analysis/album prepass, no loudness/ReplayGain/`iTunNORM` atoms, no generic "analysis failed" warning; no source/user `ilst` tags; only `©too` encoder identity in M4A `ilst`; no cover art embedding/extraction; no `iTunSMPB`/`edts`/`elst`; no album metadata/compilation prep for multichannel members; deliberate per-file audio-only notice emitted naming omitted features; batch planning/dry-run/parallel/skip-existing/progress/atomic publish work; mono/stereo tags/loudness/cover/gapless/album behavior and bytes unchanged.
5. D3 CBR range/messages implemented (`settings::BITRATE_MAX_KBPS = 1120`, per-effective-channel help/messages, encoder validation authority); D7 summary nominal correct for multichannel (e.g. 7.1 VBR-6 672000 bit/s) and unchanged mono/stereo text; batch `channel_word` labels correct; `ConvertOptions`/`BatchOptions` fields and public signatures unchanged; GUI compiles/works mono/stereo; parity tests pass.
6. Documentation work package WP5 completed per spec §5.1: `rust/convert/README.md`, `rust/docs/user-manual.md`, `rust/docs/aac-convert-integration-contract.md`, root `README.md` converter/CLI scope claims, `docs/README.md` index entries, fixture README/generate updates; documents layouts/inputs/outputs/WAV channel order + FLAC-4/7 caveat/6.1 M4A-only, HandBrake/video-pipeline intent + audio-only focus, exact skipped-features behavior/warnings/`©too` identity for >2ch, mono/stereo unchanged, CLI usage/limits; no remaining contradictory mono/stereo-only converter claims; implementation evidence report present with filename pattern; changelog/release notes/version bump not included.
7. Local CoreAudio and CI FFmpeg validation of actual converter outputs recorded; evidence report honestly records local FFmpeg breakage and absence of reference decoder.
8. All regression gates green; no changes outside allowlist; no commit/tag/publish unless explicitly requested.

## 8. Stop conditions

Stop and report if:
- Any change outside the allowed files becomes necessary (especially `rust/src/aac_enc/**`, `gui/**`, `tools/**`, manifest/lockfile, workflow, or existing tracked docs outside the documentation allowlist).
- Mono/stereo converter output changes by even one byte or any GOLDENS value would need changing.
- Encoder library regression gates fail or encoder byte-change is observed/required.
- Implementation would need to depart from the D1–D7 decision set or would require an owner amendment not covered by a grant.
- A required converter change would alter `ConvertOptions`/`BatchOptions` fields or public signatures (GUI/API incompatibility).
- M4A validation reveals a decoder compatibility failure requiring a `chan`/layout box or container change beyond D6.
- Channel-order convention mismatch (D5) requires remapping/validation beyond the approved option.
- A decoder/input panic, malformed multichannel panic, or untestable local/CI validation result is discovered.
- Local environment (e.g. broken FFmpeg/x265) would need modification; do not repair silently — report and use CoreAudio/CI as approved.
- Release work (changelog, release notes, version bump) appears needed; it is a separate later release step, not part of this OD.

## 9. Subagent execution

If authorized, implementation will be delegated to an agreed subagent model (`opencode-go/deepseek-v4.1-flash` or `opencode-go/muse-ember-1.1`) with this request's scope, allowlist, decision set, regression gates, stop conditions, and the no-commit-without-request rule in the prompt. Implementation must not commit until the owner explicitly requests commit/review packaging.

## 10. Decision

**GRANTED 2026-12-25 as written** — owner selected "Grant OD-AAC-CONVERT-MC-1 as written" via digest decision on 2026-12-25. Bounded by the scope, decision set D1–D7, allowlist, regression gates, and stop conditions in this request, including the owner clarifications (HandBrake/video-pipeline focus; multichannel audio-only skipping loudness/ReplayGain, user tags, cover art, and gapless signalling; documentation work package WP5). No tag/publish or release-notes/version changes are authorized by this OD.
