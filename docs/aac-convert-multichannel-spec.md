# `aac-convert` Multichannel Extension — Tooling Specification

**Status: OWNER ACCEPTED — REV 2 (2026-12-25). IMPLEMENTATION COMPLETE via OD-AAC-CONVERT-MC-1 (WP1–WP6; no tag/publish or release-version changes).**
**Date:** 2026-12-25
**Baseline:** `main @ 8a37d68` (`docs(aac_enc): mark MC.6 complete and close multichannel milestone`; Ferrite 2.1.0 release preparation; no tag/publish)
**Revision note:** Rev 2 incorporates owner clarifications received 2026-12-25: HandBrake/video-pipeline use-case priority, a **multichannel audio-only** policy for >2-channel inputs (explicit skip of loudness/ReplayGain, source/user metadata, cover art, gapless signalling and album preparation, with a deliberate per-file notice), and a defined documentation work package. Lead-proposed resolutions of D1–D7 are recorded as the grantable decision set (owner may amend).
**Scope:** `aac-convert` converter library and CLI (`rust/convert`). `ferrite-aac` encoder library is a dependency (multichannel MC.0–MC.6 complete); desktop GUI (`gui/`) and `tools/` are out of scope.
**Discovery evidence:** [`docs/evidence/aac-convert-multichannel-discovery-2026-12-25.md`](evidence/aac-convert-multichannel-discovery-2026-12-25.md) (includes dated owner clarification/disposition section)
**Authorization request:** [`docs/aac-convert-multichannel-od1-request.md`](aac-convert-multichannel-od1-request.md) — **GRANTED 2026-12-25 as written** (bounded implementation; decision set D1–D7; no tag/publish or release-version changes)
**Implementation evidence:** [`docs/evidence/aac-convert-multichannel-implementation-2026-12-25.md`](evidence/aac-convert-multichannel-implementation-2026-12-25.md) — WP1–WP6 complete; converter 496/0 (12 ignored), encoder gates green, local CoreAudio validation passed, GUI tests 19/0; FFmpeg CI lane tests added.
**Post-completion local validation (2026-12-25):** after OD-MC-7 repaired encoder element tags, local FFmpeg 9.1 validation passed for the encoder and actual converter outputs (including 7.1 ADTS/M4A; use `-strict strict` for spec-strict config-7 WAV order); see [`evidence/mc7-element-instance-tag-remediation-2026-12-25.md`](evidence/mc7-element-instance-tag-remediation-2026-12-25.md). This supersedes only the local-FFmpeg-broken environment limit recorded below; the historical implementation evidence is preserved verbatim. The desktop GUI remains mono/stereo.

---

## 1. Objective

Extend the shared converter library and `aac-convert` CLI to encode multichannel inputs (1–8 interleaved channels, up to 7.1) with the updated `ferrite-aac` encoder, while preserving every mono/stereo conversion path **byte-for-byte** and keeping the desktop GUI compiling and working for mono/stereo.

**Use-case priority (owner clarification 2026-12-25):** multichannel conversion is aimed primarily at applications such as **HandBrake and video pipelines**, not music-library conversion. Priority is therefore:

- multichannel input decoding for WAV/AIFF/FLAC/ALAC;
- correct WAV-channel-order → FDK `mapCfg` routing (layouts selected by channel count);
- standard 5.1/7.1 (and canonical 1–8-channel) streams;
- container/channel-layout signalling suitable for HandBrake/FFmpeg/CoreAudio: M4A `mp4a.channelcount` + 4-bit ASC, ADTS channel configurations 6/7, and 6.1 (config 11) as M4A-only per encoder D2;
- multichannel outputs are **audio-only** for >2 channels (D1 below), deliberately skipping music-library extras.

No MKV/video muxing, container remuxing, or HandBrake integration/plugin work is in scope.

The encoder's approved multichannel contract is authoritative:

- Layouts are selected **by channel count only** (1–8): mono (1), stereo (2), 3.0 (3), 4.0 (4), 5.0 (5), 5.1 (6), 6.1 (7), 7.1 (8).
- Encoder accepts 44.1/48 kHz only, AAC-LC, 1024-sample frames, 1600-sample encoder delay; WAV channel order input with internal FDK `mapCfg` WAV→coder mapping.
- ADTS supports channel configurations 1–7 (mono, stereo, 3.0, 4.0, 5.0, 5.1, 7.1); **6.1 (channel configuration 11) is Raw-only (encoder D2) and must be rejected for ADTS**.
- 7.1-rear (config 12) and 7.1-top-front (config 14) remain crate-internal aliases and are not exposed by the converter.
- Two-byte `AudioSpecificConfig` carries the 4-bit channel configuration, including 11 for 6.1.

## 2. Scope and non-goals

### 2.1 In scope

- `rust/convert` library: input validation for 1–8 channels; resampling and dither/reduction for multichannel; encoder configuration/transport selection; ADTS/M4A writing and validation; **multichannel audio-only behavior** for >2 channels (D1); batch/planning/dry-run/publication flow; summary/reporting.
- `aac-convert` CLI: input conversion for 1–8 channels, format/transport matrix (M4A all layouts incl. 6.1; ADTS configs 1–7 only), clear 6.1+ADTS rejection, CBR bitrate messaging/range (D3), help/usage text, summary reporting.
- Tests, fixtures, evidence, and the documentation work package (WP5): `rust/convert/README.md`, `rust/docs/user-manual.md`, `rust/docs/aac-convert-integration-contract.md`, root `README.md` converter/CLI scope claims, `docs/README.md` index entries, and implementation evidence under `docs/evidence/`.

### 2.2 Explicit non-goals

- Desktop GUI changes (multichannel UI, layout controls, new GUI validation UX); GUI must only continue compiling and working mono/stereo using unchanged public APIs.
- MKV/video muxing, video containers, HandBrake integration/plugin work, or any non-audio pipeline work.
- Music-library extras for multichannel (>2 channels): loudness/ReplayGain/`iTunNORM`, source/user metadata tags, cover art embedding or extraction, gapless signalling, album metadata/loudness preparation — intentionally skipped by D1; no weighted ebur128 multichannel loudness implementation.
- `tools/`, oracle/reference provisioning, external validation tooling.
- Upmixing, downmixing, arbitrary channel remapping/reordering, user layout selector, user channel-order option.
- New sample rates (44.1/48 kHz remain the encoder envelope; existing `--resample` policy unchanged), new bit depths (16/24/32-bit integer/32-bit float remain as today), HE-AAC/SBR/PS, PCE, coupling channels, ADTS for configs 11/12/14.
- 7.1-rear / 7.1-top-front aliases (remain crate-internal).
- `ferrite-aac` encoder production/test changes, encoder algorithm changes, mono/stereo output changes, golden re-recording, dependency additions.
- Tag/publish/release operations; changelog, release notes, or version bumps (separate later release step); manifest/version bumps unless separately approved (fixture packaging only if needed and approved).
- `chan`/channel-layout boxes in M4A beyond validating the existing `mp4a.channelcount` + ASC path (unless D6 validation shows a decoder failure and owner approves an additive follow-up).

## 3. Supported layout and transport matrix

| Layout | Channels | Encoder `ChannelMode` | Channel config | ADTS output | M4A output (Raw + 2-byte ASC) | Converter layout selector |
|---|---:|---|---:|---|---|---|
| Mono | 1 | `Mono` | 1 | supported | supported | channel count |
| Stereo | 2 | `Stereo` | 2 | supported | supported | channel count |
| 3.0 | 3 | `ThreeChannels` | 3 | supported | supported | channel count |
| 4.0 | 4 | `FourChannels` | 4 | supported | supported | channel count |
| 5.0 | 5 | `FiveChannels` | 5 | supported | supported | channel count |
| 5.1 | 6 | `SixChannels51` | 6 | supported | supported | channel count |
| 6.1 | 7 | `SevenChannels61` | 11 | **rejected (clear error)** | supported (M4A-only) | channel count |
| 7.1 | 8 | `EightChannels71` | 7 | supported | supported | channel count |
| 7.1-rear | 8 | `EightChannels71Back` (12) | 12 | not exposed | not exposed | crate-internal only |
| 7.1-top-front | 8 | `EightChannels71TopFront` (14) | 14 | not exposed | not exposed | crate-internal only |

- Input channel order: **canonical WAV channel order for the layout selected by channel count** (encoder applies FDK `mapCfg` internally). Converter passes decoded channels through without remap; see D5 for the source-container caveat (FLAC 4-ch quad / FLAC 7-ch 6.1 / noncanonical WAV masks).
- 0 channels / 9+ channels remain rejected with `UnsupportedChannels` (typed error, no panic).
- Transports (D2):
  - `--format m4a` / `.m4a` / `.mp4` / batch default M4A: all 8 layouts; encoder `TransportType::Raw` for all M4A output with 2-byte ASC in `esds`; `mp4a.channelcount = channels`.
  - `--format adts` / other extensions: channel configs 1–7 only; encoder `TransportType::Adts`; 6.1 (config 11) rejected pre-encode with a clear typed error (D4). No PCE.
- Mono/stereo (1–2 channels) retain full converter behavior, including loudness/ReplayGain, source/user metadata tags, cover art, gapless signalling, album preparation and byte-identical output. **>2-channel output follows the multichannel audio-only policy in D1.**
- CBR/VBR: VBR profiles VBR-1..7 unchanged; VBR nominal = per-effective-channel table entry × effective (non-LFE) channels (5.1 = 5 effective, 6.1 = 6, 7.1 = 7). Encoder validates CBR per effective channel: min 16 kbit/s/effective channel; max 256 kbit/s mono, 160 kbit/s per effective channel otherwise (5.1 80–800, 6.1 96–960, 7.1 112–1120 kbit/s). Converter generic CLI/settings upper bound is 1120 kbit/s (D3), with encoder per-file validation authoritative.

## 4. Technical design decisions (D1–D7)

Each decision below is resolved or lead-proposed for implementation as part of the OD grant; the owner may amend any item when granting. This spec records the decision set; **no implementation is authorized until the OD is granted**. Discovery findings supporting these decisions remain in the evidence report.

### D1 — Multichannel audio-only behavior (owner decision; resolved)

**Owner decision (2026-12-25): multichannel audio-only — loudness and other music-library extras are not needed for multichannel.** For **>2 channels**:

- **Skip loudness/ReplayGain entirely:** do not run ebur128/loudness analysis for single files and do not run the album loudness prepass for multichannel members; write no loudness/ReplayGain/`iTunNORM` atoms; emit no "analysis failed" warning (loudness analysis is not invoked rather than failed). No weighted multichannel ebur128 channel-map implementation is added in this milestone.
- **Skip music-library extras:** do not read or write source metadata/user tags (no source/user `ilst` atoms), do not embed cover art and do not extract external cover art, omit gapless signalling (`iTunSMPB`, `edts`/`elst`), and skip album compilation/metadata preparation for multichannel members.
- **Keep technical encoder identity:** M4A `ilst` carries only `©too` = `Ferrite <version> (<engine>)` (no other `ilst` atoms) for multichannel outputs; ADTS carries no tags/identity atoms. Mono/stereo tag behavior is unchanged.
- **Deliberate notice/warning:** emit a clear, intentional per-file notice/warning for >2-channel conversions explaining the multichannel audio-only behavior — no loudness/ReplayGain, no metadata/user tags, no cover art, and no gapless signalling — so users are not surprised. Example text: `multichannel audio-only: loudness/ReplayGain, metadata tags, cover art, and gapless signalling are omitted for multichannel inputs`. Exact final wording is fixed in WP3 and documented in WP5. The generic loudness "analysis failed" warning must not be retained as the multichannel policy.
- **Batch still works:** planning, dry-run, parallel workers, skip-existing, progress/verbose output, atomic publish and stdio behavior work for multichannel files; album-level metadata/cover/loudness features are skipped for multichannel members. Mixed albums keep existing behavior for mono/stereo members; multichannel members are excluded from album aggregation/preparation.
- **Mono/stereo unchanged:** 1–2 channels keep full metadata/cover/loudness/gapless/album behavior and byte-identical output (GOLDENS).
- **Implementation scope:** gate single-file and batch loudness/album prepass/artwork/metadata/cover preparation on channel count >2 within the authorized allowlist; M4A tag builder writes only `©too` for >2ch; M4A finish omits `iTunSMPB`/`edts`/`elst` for >2ch while retaining timing/faststart; add explicit notice. Stop and report if a change strictly requires a module outside the allowlist.
- **Tests:** for every multichannel layout/transport: no loudness atoms/`iTunNORM`/ReplayGain, no source/user tags, only `©too` identity in M4A `ilst`, no cover art embedding/extraction, no `iTunSMPB`/`edts`/`elst`, deliberate audio-only notice emitted (not "analysis failed"), batch/skip/dry-run/stdio work, album prepass skipped for multichannel members; mono/stereo tags/loudness/cover/gapless and GOLDENS unchanged.

### D2 — M4A transport strategy (lead-proposed; Option A included in OD grant)

- **Option A (selected):** M4A output uses `TransportType::Raw` for all layouts; ADTS output uses `TransportType::Adts`. M4A writer already consumes raw payloads (`lib.rs:1369-1375`, `m4a.rs:139-157`); raw frames are byte-identical to ADTS payloads for all layouts (MC.5 evidence), including 6.1. `Sink` validates raw access units are non-empty instead of parsing ADTS headers; `adts::validate` remains the ADTS-output validator (with the D4 fix). Mono/stereo M4A output bytes must remain pinned by unchanged `tests/resample.rs` GOLDENS.
- Trade-off accepted: touches the mono/stereo M4A internal transport path, proven byte-identical by goldens and full regression gates; one canonical path avoiding ADTS config/length limits.

### D3 — CBR bitrate range and CLI/settings/GUI behavior (lead-proposed; Option A included in OD grant)

- **Option A (selected):** raise `settings::BITRATE_MAX_KBPS` from 320 to **1120** kbit/s (7 effective channels × 160 kbit/s maximum; covers 7.1) and update CLI/settings/help messages to describe per-effective-channel ranges (mono 16–256 kbit/s; multichannel 16–160 kbit/s per effective channel: stereo 32–320, 5.1 80–800, 6.1 96–960, 7.1 112–1120; generic accepted range 16–1120). Encoder per-file validation remains authoritative (a generic value above a layout's maximum still fails with the encoder range error). Update parity/CBR tests (`gui_settings_parity`, CBR tests); GUI shares the constant, compiles and remains mono/stereo-compatible.
- Trade-off accepted: public constant and help/message text change; GUI generic max increases (consistent with existing generic-vs-mono behavior).

### D4 — 6.1 + ADTS rejection, validation, and format-aware preflight (lead-proposed; Option A included in OD grant)

- **Option A (selected):** add a non-exhaustive `ConvertError::UnsupportedChannelsForFormat` variant with an actionable message (e.g. naming layout/config 11 and suggesting M4A output / `--format m4a`); pre-validate in `convert_inner` after source properties are known and before creating any temporary output or encoder; map it to a stable batch category in `batch::category_for` and CLI error message.
- Add an additive format-aware planning helper (e.g. `probe_planned_input_for_format(path, format, resample)`) used by batch dry-run and CLI so 6.1+ADTS is reported as a planned failure; preserve existing `probe_planned_input(path, resample)` signature and `PlannedInput` variants for GUI compatibility.
- Fix `adts::validate` (`adts.rs:35-40`) to compare the 3-bit header channel configuration with `ChannelMode::from_channel_count(channels).channel_config()` (public `ferrite_aac::aac_enc::channel_map::ChannelMode`) instead of `properties.channels`; e.g. 7.1 = config 7 with 8 channels. Add tests for configs 1–7 and 6.1 rejection at library/CLI/batch/dry-run levels.
- M4A for 6.1 uses 4-bit ASC in `esds` (verified encoder vectors e.g. 48 kHz `[0x11, 0xD8]`, 44.1 kHz `[0x12, 0x58]`); no PCE.

### D5 — Channel-order / layout convention contract (lead-proposed; Option A included in OD grant)

- **Option A (selected):** contract is **canonical WAV channel order for the layout selected by channel count**; decoded channels are passed through unchanged (no remap, no mask validation/rejection). Document and test the contract, including the known caveats: FLAC 4-channel is quad (`FL,FR,RL,RR`) vs encoder 4.0 WAV layout; FLAC 7-channel (6.1) differs from encoder 6.1 WAV order; noncanonical WAV extensible masks and AIFF have ambiguous layout metadata. Add tone/fixture tests for all layouts; document caveats in user docs. Optionally emit a non-fatal warning where ambiguous layout metadata is detectable if straightforward. No mask validation/rejection or remapping in this milestone.

### D6 — M4A `chan` box (retained recommendation; included in OD grant)

- Write **no `chan` box**; rely on `mp4a.channelcount = properties.channels` and 2-byte 4-bit ASC from `EncoderConfig::audio_specific_config()` (supported for 6.1 config 11). Validate **actual converter M4A outputs** (with M4A brands, faststart moov, `©too` atom and multichannel payloads) using local CoreAudio (`afconvert`/`afinfo`) and CI FFmpeg-gated tests for all 8 layouts incl. 6.1; also validate ADTS outputs for configs 1–7. If a decoder fails channel/layout handling, **stop and request separate owner approval** for an additive `chan`/`UnknownBox` change (affects moov/faststart sizing).
- Validation caveat (retained from D2/D6): validation must exercise actual converter output, not only minimal MC.5 wrappers; local FFmpeg is currently broken and no reference decoder is available — document these limitations honestly in evidence and rely on local CoreAudio plus CI FFmpeg lane.

### D7 — Reporting/API boundary (owner-confirmed; included in OD grant)

- Keep `ConvertOptions` and `BatchOptions` fields and all existing public function signatures unchanged (both are non-`#[non_exhaustive]` and constructed exhaustively in tests/GUI; 98 `ConvertOptions` and 30 `BatchOptions` literals). No new CLI flags.
- Single-file VBR nominal bitrate uses `EncoderConfig::nominal_bitrate()` (effective-channel total; equal to current values for mono/stereo, so mono/stereo summary text stays byte-identical); 7.1 at VBR-6 reports 672000 bit/s.
- Batch verbose `channel_word` maps 1–8 channels to layout labels: `mono`, `stereo`, `3.0`, `4.0`, `5.0`, `5.1`, `6.1`, `7.1` (update batch verbose expectations).
- Error/batch categories updated for D4; skip-existing/parallel/progress/stdio behavior unchanged; add multichannel tests.
- Documentation updated per WP5 including these behaviors, CLI usage/limits, and audio-only policy. Changelog/release notes/version bump remain a separate later release step, not part of this implementation OD.

## 5. Work packages / milestones

Implementation is decomposed into bounded work packages; each keeps the regression gates green and stops if an out-of-allowlist change or departure from the D1–D7 decision set is needed.

| WP | Title | Scope | Depends on |
|---|---|---|---|
| WP0 | Discovery / spec / OD request | This report, discovery, draft spec/OD; read-only. | — (complete as draft; Rev 2 incorporates owner clarifications) |
| WP1 | Input envelope, resampling, dither, chunking | `AudioProperties::validate` 1–8; `StreamResampler` 1–8; update tests/rejection fixture strategy (>8ch fixture; 3-channel fixture positive 3.0); multichannel width/dither/resample/chunk/gapless accounting tests. | D5 |
| WP2 | Container transport and ADTS/M4A signalling | D2 Raw-for-M4A transport; D4 `adts::validate` config fix + 6.1+ADTS pre-validation/error + format-aware planning + batch category; verify M4A `mp4a.channelcount`/ASC/faststart for all layouts incl. 6.1; tests. | D2, D4 |
| WP3 | Multichannel audio-only behavior | D1: skip loudness analysis/album prepass, source/user tags, cover art embedding/extraction, gapless signalling and album preparation for >2ch; retain only `©too` identity in M4A `ilst`; emit deliberate per-file audio-only notice; batch flows continue; mono/stereo unchanged; tests. | D1 |
| WP4 | CLI/settings/batch/reporting | D3 CBR range 16–1120/messages; D7 nominal bitrate/channel word labels; batch categories; USAGE/help text; GUI compatibility verification. | D3, D4, D7 |
| WP5 | Documentation work package | Update `rust/convert/README.md`, `rust/docs/user-manual.md`, `rust/docs/aac-convert-integration-contract.md`, root `README.md` converter/CLI scope claims, `docs/README.md` index entries; implementation evidence under `docs/evidence/`. See §5.1 for required content and acceptance criteria. | WP1–WP4 (can draft alongside; complete before close-out) |
| WP6 | Validation, evidence, close-out | CoreAudio local validation of actual converter output; FFmpeg-gated CI tests; full regression gates; implementation evidence report; stop/no-commit rules per OD. | WP1–WP5 |

### 5.1 Documentation work package (WP5) — required content and acceptance criteria

The owner requires: "Be sure to document this properly later." WP5 is a distinct work package and its acceptance criteria are part of close-out (changelog/release notes/version bump are a **separate later release step**, not part of this implementation OD). Files to update in the authorized implementation change:

1. `rust/convert/README.md`
2. `rust/docs/user-manual.md`
3. `rust/docs/aac-convert-integration-contract.md`
4. root `README.md` (converter/CLI scope claims only; distinguish library + converter 1–8 channels vs GUI mono/stereo)
5. `docs/README.md` (index/status entries for the revised spec, OD, and implementation evidence)
6. Implementation evidence report under `docs/evidence/` (filename pattern: `docs/evidence/aac-convert-multichannel-implementation-<YYYY-MM-DD>.md`, date = completion date)
7. Fixture documentation as needed: `rust/convert/tests/fixtures/README.md` and `rust/convert/tests/fixtures/generate.py` for 3-channel fixture reclassification / any added small WAV fixtures.

Required documentation coverage (all applicable files must agree; no mono/stereo-only claims remain for converter/CLI):

- **Multichannel converter support:** supported input containers/codecs (WAV/AIFF/FLAC/ALAC-in-M4A), input layouts 1–8 ch selected by channel count, output formats M4A (all 8 layouts incl. 6.1) and ADTS (channel configs 1–7; 6.1 M4A-only with clear error), WAV channel-order contract and FLAC 4-ch quad / FLAC 7-ch 6.1 / noncanonical WAV-mask caveat, optional layout warning behavior if implemented.
- **Use-case intent:** HandBrake/video-pipeline focus; no MKV/video muxing or HandBrake integration; audio-only focus for multichannel (not a music-library feature).
- **Exact skipped-features behavior and warnings for >2 ch:** no loudness/ReplayGain/`iTunNORM` or album loudness prepass, no source/user metadata tags, no cover art embedding/extraction, no gapless signalling (`iTunSMPB`/`edts`/`elst`), no album compilation/metadata preparation; only technical `©too` encoder identity in M4A `ilst`; exact per-file notice/warning text; batch conversion (planning, dry-run, parallel, skip-existing, progress, atomic publish) still works; mono/stereo unchanged.
- **Mono/stereo unchanged statement:** behavior/output byte-identical, tags/cover/loudness/gapless/album preserved, GOLDENS unchanged.
- **CLI usage/limits:** `--format` matrix, `--bitrate` generic range 16–1120 with per-effective-channel encoder validation and messages, `--resample` output 44.1/48 kHz envelope, `1–8 channel` acceptance, 0/9+ rejection, 6.1+ADTS error guidance toward M4A.
- **Evidence/index:** `docs/README.md` entries for revised spec/OD/evidence; implementation evidence report records baseline, commands, gates, CoreAudio/FFmpeg results, limitations, no tag/publish. No changelog/release-notes/version bump in this change.

## 6. Acceptance criteria

1. Inputs with 1–8 channels in supported containers (FLAC/WAV/AIFF/ALAC-in-M4A; 44.1/48 kHz or Hi-Res under existing `--resample` policy) convert to M4A for all 8 layouts incl. 6.1, and to ADTS for configs 1–7; 0/9+ channels fail typed without panic; existing 3-channel fixture converts as a positive 3.0 input.
2. 6.1 + `--format adts` fails with a clear, actionable error (`UnsupportedChannelsForFormat` or chosen variant) suggesting M4A before temp output/encoder creation; no temp/output file remains; batch dry-run reports the format-dependent rejection via the additive format-aware helper; existing `probe_planned_input`/`PlannedInput` API preserved.
3. Mono/stereo (1–2 channels) converter behavior and outputs remain **byte-identical**: `rust/convert/tests/resample.rs` SHA-256 GOLDENS unchanged and passing; all existing converter tests pass (with only documented 3-channel rejection-test fixture updates); mono/stereo metadata/cover/loudness/gapless/album behavior unchanged.
4. Encoder library gates unchanged and passing: self-contained lib tests 802 passed/0 failed (39 ignored) baseline, `production_baseline` 3/3, `production_api` 7/0, `cbr` 8/0 (1 ignored), doctests 16/0 (as applicable); no `rust/src/aac_enc/**` or `ferrite-aac` production/test changes.
5. M4A multichannel outputs carry correct `mp4a.channelcount` and 2-byte ASC with 4-bit channel config (e.g. 6.1 48 kHz `11 D8`, 7.1 48 kHz `11 B8`), 1024-sample frame timeline, correct durations and fast-start layout preserved. Per D1, multichannel (>2 ch) M4A carries only `©too` in `ilst` and omits `iTunSMPB`/`edts`/`elst`; mono/stereo gapless signalling remains pinned.
6. ADTS output for configs 1–7 carries the correct 3-bit `channel_configuration` validated against `ChannelMode::channel_config()` (7.1 = config 7 with 8 channels); no 6.1 ADTS stream is produced.
7. Multichannel audio-only behavior (D1) is implemented and tested: for >2 channels, no loudness analysis/album prepass, no loudness/ReplayGain/`iTunNORM` atoms, no generic "analysis failed" warning; no source/user tags, no cover art embedding/extraction, no gapless signalling, no album metadata/compilation preparation; M4A `ilst` contains only `©too` encoder identity; a clear intentional per-file notice/warning names the omitted features; batch planning/dry-run/parallel/skip-existing/progress/atomic publish work; mixed-album mono/stereo members unchanged.
8. CLI/settings/summary: `settings::BITRATE_MAX_KBPS = 1120` and messages/help describe per-effective-channel ranges (D3); encoder per-file validation remains authoritative; VBR nominal bitrate reports effective-channel total for multichannel and unchanged mono/stereo summary text; `channel_word` labels map to `mono`, `stereo`, `3.0`, `4.0`, `5.0`, `5.1`, `6.1`, `7.1`; GUI compiles/tests and remains mono/stereo; `ConvertOptions`/`BatchOptions` and public signatures unchanged.
9. Documentation work package WP5 acceptance (§5.1) satisfied: all listed files updated consistently with no remaining mono/stereo-only converter claims; coverage of layouts/outputs/channel order/6.1 M4A-only, HandBrake/video-pipeline intent and audio-only focus, exact skipped-features/warning behavior and `©too` identity, mono/stereo unchanged, CLI usage/limits; `docs/README.md` index entries and implementation evidence report present (matching filename pattern); changelog/release notes/version bump not included (separate later release step).
10. Independent decode: local CoreAudio validates actual converter ADTS (configs 1–7) and M4A (all layouts incl. 6.1) decode, channel count, tone routing and LFE isolation; CI FFmpeg-gated tests pass for all layouts/transports; evidence report records commands, baseline, results, environment limits (local FFmpeg broken; reference decoder unavailable).
11. Licensing/hygiene: `bash rust/tools/check-licensing.sh` passes; `git diff --check` clean; no changes outside the authorized allowlist; no commit/tag/publish without explicit request.

## 7. Validation plan summary

- **Fast gates every WP:** converter library + CLI tests (`cargo test --locked -p aac-convert`), converter resample goldens (`--test resample`), `production_baseline`, `production_api`, licensing, `git diff --check`.
- **Multichannel tests:** layout/transport matrix, 9+ rejection, 3.0 positive conversion, width/dither/resample, audio-only behavior (loudness skip/no atoms/tags/cover/gapless/notice/`©too`/batch/mixed album/mono-stereo unchanged), format-aware dry-run, batch/skip-existing/stdio/progress, summary/CBR/bitrate, GUI parity.
- **Independent decoders:** CoreAudio local (`afconvert`/`afinfo`) for actual converter outputs; FFmpeg-gated `#[ignore]` tests in `independent_decode.rs` for CI `independent-m4a-verify`; reference decoder out of scope/unavailable (document limitation).
- **Documentation verification:** WP5 checklist (§5.1) reviewed; `docs/README.md` entries; evidence report records docs updates and no changelog/version changes.
- **Evidence:** new `docs/evidence/aac-convert-multichannel-implementation-<YYYY-MM-DD>.md` with baseline, commands, test counts, local/CI results, known limitations, docs verification, and no tag/publish statement.

## 8. Risks and mitigations

| Risk | Mitigation |
|---|---|
| Channel-order convention mismatch (FLAC 4/7-channel, noncanonical WAV masks, AIFF) | D5 decision: canonical WAV-order contract, document caveat, tone fixtures, optional non-fatal warning; no remap/validation in this milestone; follow-up decision if needed |
| 6.1 + ADTS / ADTS config 7 vs 8ch validation | D4 pre-validation + `UnsupportedChannelsForFormat`; fix `adts::validate` via `ChannelMode::channel_config()`; tests library/CLI/dry-run/batch |
| M4A path transport change affects mono/stereo | D2 goldens + full suite; raw payload validation; keep mono/stereo byte identity gate |
| Multichannel expectations: lost loudness/tags/cover/gapless surprise users | D1 audio-only policy; deliberate per-file notice with exact wording; WP5 docs state exact skipped features and HandBrake/video-pipeline audio-only intent; mono/stereo unchanged; tests assert absence/presence |
| Accidental generic "analysis failed" warning or partial music-library behavior for >2ch | D1 gates single-file loudness/analysis, album prepass, metadata/cover, gapless; tests assert deliberate notice only and no loudness atoms/tags/cover/gapless |
| CBR cap blocks multichannel targets | D3 raise `BITRATE_MAX_KBPS` to 1120, per-effective-channel messages; encoder per-file validation authority |
| M4A decoder compatibility (`channelcount`/ASC, no `chan` box) | D6 validate actual converter outputs CoreAudio+FFmpeg; stop and request separate approval for additive `chan` only if proven needed |
| GUI/API break from exhaustive structs | D7 no new `ConvertOptions`/`BatchOptions` fields; keep signatures; GUI compile/metadata/parity checks |
| Test fixture churn / golden drift | Replace 3-channel rejection fixtures with >8-channel fixture; 3-channel fixture positive 3.0; never edit GOLDENS; fixture README/generate updates allowed |
| Local FFmpeg broken / no reference decoder | CoreAudio local + CI FFmpeg lane; document limitations in evidence; do not modify environment |
| Performance/memory scaling with 8 channels | Streaming chunk target `8000 * channels`; resampler planar per channel; add 7.1 conversion/resample test; encoder MC.5 benchmark shows linear scaling |
| Documentation drift / scope creep into release step | WP5 explicit checklist and acceptance criterion; changelog/release notes/version bump deferred to separate later release step |

---

## Appendix A — Current blocker references (from discovery)

- Converter channel gate: `rust/convert/src/lib.rs:611-613`, `507-510`; resampler gate: `rust/convert/src/resample.rs:205-219`; loudness map: `rust/convert/src/loudness.rs:114-144`, `346-351`.
- M4A/ADTS: `rust/convert/src/lib.rs:952-970`, `1354-1378`; `rust/convert/src/adts.rs:35-40`; `rust/convert/src/m4a.rs:80-90`, `962-997`; encoder D2 `rust/src/aac_enc/encoder.rs:650-670`; ASC `rust/src/aac_enc/config.rs:1209-1222`.
- CLI/settings: `rust/convert/src/settings.rs:17-20`, `124-145`; `rust/convert/src/main.rs:298-324`, `1051-1067`, `1245-1251`.
- API compatibility: `rust/convert/src/lib.rs:362-395`, `837-842`; `rust/convert/src/batch.rs:530-565`; GUI `gui/src-tauri/src/model.rs:298-328`, `planner.rs:13-15`.
- Tests/fixtures: `rust/convert/tests/resample.rs:584-594`; 3-channel rejection references listed in discovery §5.1; `rust/convert/tests/fixtures/README.md:19`; `rust/convert/Cargo.toml:34`.
- Validation evidence available: `docs/evidence/mc5-validation-2026-12-25.md`; encoder spec `docs/aac-enc-multichannel-spec.md`; local CoreAudio available, local FFmpeg broken (x265 dylib), reference decoder unavailable.

## Appendix B — Reference documents

- [`docs/aac-enc-multichannel-spec.md`](aac-enc-multichannel-spec.md) (OWNER ACCEPTED Rev 2; MC.0–MC.6 complete)
- [`docs/evidence/mc0-discovery-2026-12-25.md`](evidence/mc0-discovery-2026-12-25.md) (channel maps, element ordering, D2/D3)
- [`docs/evidence/mc5-validation-2026-12-25.md`](evidence/mc5-validation-2026-12-25.md) (ASC vectors, transport matrix, CoreAudio/FFmpeg conventions)
- [`docs/evidence/aac-convert-multichannel-discovery-2026-12-25.md`](evidence/aac-convert-multichannel-discovery-2026-12-25.md) (this milestone's discovery + owner disposition)
- [`docs/aac-convert-l0-loudness-decisions.md`](aac-convert-l0-loudness-decisions.md), [`docs/aac-convert-l2-loudness-integration-design.md`](aac-convert-l2-loudness-integration-design.md) (mono/stereo loudness behavior retained unchanged)
- [`rust/docs/encoder-integration.md`](../rust/docs/encoder-integration.md), [`rust/docs/aac-convert-integration-contract.md`](../rust/docs/aac-convert-integration-contract.md), [`rust/convert/README.md`](../rust/convert/README.md)
