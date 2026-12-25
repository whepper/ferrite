# `aac-convert` Multichannel Implementation Evidence

**Status:** IMPLEMENTATION EVIDENCE — lead-verified and committed (no tag/publish)
**Date:** 2026-12-25
**Milestone:** OD-AAC-CONVERT-MC-1 implementation (WP1–WP6) of the
[`aac-convert` multichannel tooling specification](../aac-convert-multichannel-spec.md) (Rev 2)
**Authorization:** [OD-AAC-CONVERT-MC-1](../aac-convert-multichannel-od1-request.md), GRANTED 2026-12-25 as written
**Baseline:** `main @ 35486a6e444ccb8cc0eb95ae0c5fe5064aaf7d9c` (`docs(aac-convert): mark OD-AAC-CONVERT-MC-1 GRANTED`)
**Scope:** Converter library + CLI only (`rust/convert`); encoder, GUI behavior, tools, manifests/lockfiles, workflows, encoder docs, changelog/release notes/version bump remain unchanged.

---

## 1. Summary

Implemented the authorized `aac-convert` library + CLI multichannel extension (1–8 channels in canonical WAV order: mono, stereo, 3.0, 4.0, 5.0, 5.1, 6.1, 7.1) with decisions D1–D7:

- **Layouts/transport matrix:** M4A supports all eight layouts including Raw-only 6.1 (channel configuration 11); ADTS supports channel configurations 1–7 only. 6.1 + ADTS fails before any temporary output or encoder is created with the authorized `UnsupportedChannelsForFormat` error and M4A guidance.
- **Multichannel audio-only (D1):** >2-channel conversion intentionally skips loudness/ReplayGain/`iTunNORM`, source/user metadata tags, cover art (embedding, extraction, album preparation), gapless signalling (`iTunSMPB`/`edts`/`elst`), and album preparation. M4A `ilst` keeps only `©too`; every multichannel file emits the exact intentional notice. Mono/stereo behavior and output bytes are unchanged.
- **Resampling/bit-depth:** 1–8 channel resampling (0/9+ rejected); existing width reduction, TPDF dither/truncation, and clipping policy extended and tested for 3–8 channels.
- **CLI/settings:** generic CBR upper bound raised to 1120 kbit/s with per-effective-channel guidance; VBR nominal reports the effective-channel total via `EncoderConfig::nominal_bitrate()`; verbose layout labels are `mono`, `stereo`, `3.0`, `4.0`, `5.0`, `5.1`, `6.1`, `7.1`.
- **Documentation (WP5):** converter README, user manual, integration contract, root README converter scope, fixture docs/generator, and `docs/README.md` index updated; no mono/stereo-only converter claims remain.
- **Validation:** full converter suite, resample GOLDENS, encoder regression gates, GUI metadata/tests, licensing, and `git diff --check` all pass. Local CoreAudio validation of **actual converter outputs** passed for all eight M4A layouts (including 6.1 at 48 kHz and 44.1 kHz, and 7.1 at 44.1 kHz), ADTS configurations 1–7, expected channel-order mappings, and LFE isolation. FFmpeg-gated converter tests were added for CI, but local FFmpeg cannot start because of a missing Homebrew x265 library; the environment was not repaired and no local FFmpeg pass is claimed.

No stop condition in OD-AAC-CONVERT-MC-1 was triggered: no out-of-allowlist files were modified, public struct fields/existing public signatures were unchanged, no `chan` box was written, no channel remapping or mask validation was added, and the environment was not modified.

---

## 2. Environment

| Item | Value |
|---|---|
| Host | `Darwin MacBook-Pro.local 27.0.0 … arm64` (Apple Silicon) |
| OS | macOS 27.0.1 (build 26A434) |
| Rust | `rustc 1.99.1 (58cf8f9c3 2026-10-13)`, `cargo 1.99.1 (5f94df478 2026-08-27)` |
| Baseline | `35486a6e444ccb8cc0eb95ae0c5fe5064aaf7d9c` |
| Local M4A/ADTS decoder | macOS CoreAudio `afconvert` present and working |
| Local FFmpeg/FFprobe | Present but **broken**: Homebrew FFmpeg 9.0.2 fails to load `/opt/homebrew/opt/x265/lib/libx265.217.dylib` (installed x265 provides a newer dylib); not modified per OD |
| Local reference decoder (`AAC_DEC_BIN`) | Unset / not provisioned; reference-decoder validation remains unavailable |
| CI decoder lane | Existing `independent-m4a-verify` FFmpeg job executes the new ignored converter decode tests |

No credential/secret files were read or inspected.

---

## 3. Implementation summary by work package

### WP1 — 1–8 channel input, resampling, width/dither

- Input validation accepts 1–8 channels by channel count and rejects 0 and 9+ with typed `ConvertError::UnsupportedChannels`.
- Resampler handles 1–8 channels with planar per-channel rubato buffers, preserving exact length, channel separation, and deterministic output; 9+ channels fail typed.
- Existing 24/32-bit reduction, deterministic TPDF dither/truncation, and clipping behavior verified for 3–8 channels and resampling.
- `three-channel-48k-16.flac` reclassified as a positive 3.0 fixture in `rust/convert/tests/fixtures/{README.md,generate.py}`; existing negative tests now use a generated 9-channel WAV rejection fixture.

### WP2 — Format matrix, 6.1 rejection, M4A/ADTS signalling

- **D2:** M4A output uses `TransportType::Raw` for all layouts; ADTS uses `TransportType::Adts`. The M4A `Sink` validates non-empty raw payloads without parsing ADTS headers. Mono/stereo M4A output remains byte-identical (`tests/resample.rs` GOLDENS unchanged and passing).
- **M4A structure:** `mp4a.channelcount = channels`; 2-byte AudioSpecificConfig with 4-bit channel configuration in `esds` (verified vectors include 6.1 48 kHz `11 D8`, 6.1 44.1 kHz `12 58`, 7.1 48 kHz `11 B8`); 1024-sample frame timeline; fast-start layout preserved; no `chan` box.
- **D1 timing:** multichannel M4A omits `iTunSMPB` and `edts`/`elst`; `mvhd`/`tkhd`/`mdhd` all describe the encoded media duration `N * 1024` (implemented with `m4a::udta_box_without_gapless`, leaving `gapless.rs` untouched).
- **D4 error/preflight:** additive `ConvertError::UnsupportedChannelsForFormat(u32, OutputFormat)` on the non-exhaustive enum; preflight in `convert_inner` before temp-output/encoder creation; exact 6.1 message:
  `6.1 (7 channels, channel configuration 11) cannot be written as ADTS; use M4A output (--format m4a)`.
  Batch maps the category to `UnsupportedChannelsForFormat`; additive `batch::probe_planned_input_for_format(path, format, resample)` lets dry-run report format-dependent rejection while preserving existing `probe_planned_input` and `PlannedInput` unchanged.
- **ADTS validation:** `adts::validate` derives the expected channel configuration with `ChannelMode::from_channel_count(channels).channel_config()` and accepts configurations 1–7 only (7.1 is configuration 7 with 8 channels; 6.1/configuration 11 and 0/9+ are rejected).

### WP3 — Multichannel audio-only policy (D1)

- Early header probe in `convert_file_with_artwork` gates >2-channel conversions away from loudness analysis, metadata reads/writes, cover art, external cover extraction, album preparation, and gapless signalling.
- M4A `ilst` for multichannel contains only `©too` (`Ferrite <version> (<engine>)`); ADTS carries no tags. Generic loudness "analysis failed" warnings are not emitted for multichannel.
- Every multichannel file emits one intentional notice:
  `multichannel audio-only: loudness/ReplayGain, metadata tags, cover art, and gapless signalling are omitted for multichannel inputs`.
- Batch prepass excludes multichannel members from album loudness/artwork preparation; mixed albums retain full mono/stereo behavior, and multichannel-only albums skip staging/artwork preparation. Batch planning, dry-run, parallel workers, skip-existing, progress, atomic publication, and stdio still work for multichannel files.
- Exact notice text and absence of loudness/ReplayGain/`iTunNORM`/source/user tags/cover/gapless atoms are pinned by tests.

### WP4 — CLI/settings/bitrate/summary

- **D3:** `settings::BITRATE_MAX_KBPS = 1120`; CLI/settings error text and help/usage describe per-effective-channel validation (mono 16–256; multichannel 16–160 per effective channel: stereo 32–320, 5.1 80–800, 6.1 96–960, 7.1 112–1120; generic 16–1120). Encoder per-file validation remains authoritative.
- VBR nominal uses `EncoderConfig::nominal_bitrate()`; multichannel totals reflect effective (non-LFE) channels; mono/stereo summary text unchanged.
- `channel_word` maps 1–8 to `mono`, `stereo`, `3.0`, `4.0`, `5.0`, `5.1`, `6.1`, `7.1`.
- Added GUI settings parity coverage for the raised bitrate bound; GUI public compatibility unchanged.

### WP5 — Documentation

Updated allowlisted documentation:

- `rust/convert/README.md` — supported 1–8 input matrix, multichannel section (HandBrake/video-pipeline intent, output matrix, channel-order contract/caveats, exact audio-only skipped features/notice/`©too`, batch/mixed album behavior, mono/stereo unchanged), `--format`/`--bitrate` updates, resampling 1–8, M4A multichannel timing/structure, metadata/cover/loudness/gapless notes, tests, scope limits.
- `rust/docs/user-manual.md` — audience/overview, format table, multichannel section with HandBrake intent and audio-only policy, CLI option/batch tables, `--bitrate` range, discovery extensions, metadata/cover/loudness/gapless/verbose/warnings/troubleshooting/limits.
- `rust/docs/aac-convert-integration-contract.md` — library/converter channel matrix, transport/error/planning contract, audio-only policy, M4A timing exception, current limitations and consumer guidance.
- `README.md` — converter/CLI scope updated to library + converter 1–8 channels vs GUI mono/stereo, converter audio-only and 6.1 M4A-only facts, output transports, no downmix/remap statement.
- `docs/README.md` — converter spec status, OD status, and this implementation evidence entry added.
- `rust/convert/tests/fixtures/README.md` and `generate.py` — 3.0 fixture reclassification and 9-channel rejection fixture note.

No changelog, release notes, version bump, encoder docs, or GUI docs were modified; changelog/release preparation remains a separate later step.

---

## 4. Modified and added files (working tree)

All modified/new tracked paths are within the authorized implementation allowlist:

- Production: `rust/convert/src/{lib,audio,adts,m4a,resample,loudness,main,settings,batch}.rs`.
- Tests: `rust/convert/tests/{batch,cbr,cli,conversion,gui_settings_parity,independent_decode}.rs`, `rust/convert/tests/common/mod.rs`, new `rust/convert/tests/multichannel.rs`.
- Fixtures: `rust/convert/tests/fixtures/{README.md,generate.py}`.
- Docs: `README.md`, `rust/convert/README.md`, `rust/docs/user-manual.md`, `rust/docs/aac-convert-integration-contract.md`, `docs/README.md`, and this report.

No manifests, lockfiles, `rust/src/aac_enc/**`, `rust/tests/**`, `gui/**`, `tools/**`, workflows, encoder docs, changelog/release notes, or version numbers were modified. Pre-existing untracked `.DS_Store` files were present and left untouched. Changes were committed on top of baseline `35486a6` after lead verification; no tag or publish was performed.

---

## 5. Validation commands and results

All commands run from `rust/` unless noted. `cargo test --locked -p aac-convert` was run after the final test additions.

### 5.1 Converter suite and GOLDENS

```text
cargo test --locked -p aac-convert
```

**Result:** `496 passed; 0 failed; 12 ignored` across 20 test binaries/doctests:

| Target | Passed | Ignored |
|---|---:|---:|
| lib unit tests | 187 | 0 |
| `src/main.rs` | 1 | 0 |
| `artwork` | 19 | 0 |
| `batch` | 72 | 0 |
| `cbr` | 8 | 0 |
| `cli` | 34 | 0 |
| `conversion` | 37 | 0 |
| `coverart` | 34 | 1 |
| `faststart` | 6 | 0 |
| `gui_settings_parity` | 5 | 0 |
| `independent_decode` | 0 | 9 |
| `input_fuzz` | 1 | 0 |
| `loudness` | 18 | 0 |
| `malformed_corpus` | 1 | 0 |
| `metadata` | 27 | 2 |
| `multichannel` (new) | 14 | 0 |
| `progress` | 6 | 0 |
| `resample` | 12 | 0 |
| `stdio` | 12 | 0 |
| doctests | 2 | 0 |

The ignored tests are pre-existing external-tool/tag tests plus the new FFmpeg/CoreAudio independent-decode tests. `tests/resample.rs` was not modified and all 12 tests (including the zero-touch SHA-256 GOLDENS) pass.

### 5.2 Encoder regression gates (unchanged encoder)

```text
cargo test --locked -p ferrite-aac --lib production_baseline   # 3 passed; 0 failed; 844 filtered
cargo test --locked --test production_api                      # 7 passed; 0 failed
cargo test --locked --test cbr                                 # 8 passed; 0 failed; 1 ignored
bash ../.github/scripts/run-self-contained-lib-tests.sh -p ferrite-aac
# 802 passed; 0 failed; 39 ignored; 6 filtered
```

These match the expected baseline counts in the specification.

### 5.3 GUI compatibility

From repo root:

```text
cargo metadata --locked --manifest-path gui/src-tauri/Cargo.toml --format-version 1
```

**Result:** exit 0; 416 packages resolved; `ferrite-gui 1.0.0`, `aac-convert 2.1.0`, `ferrite-aac 2.1.0`; GUI lockfile unchanged.

```text
cargo test --locked --manifest-path gui/src-tauri/Cargo.toml --lib
```

**Result:** `19 passed; 0 failed; 0 ignored` (GUI compiles and remains mono/stereo-compatible against the unchanged shared settings/planner APIs).

### 5.4 Licensing and hygiene

From repo root:

```text
bash rust/tools/check-licensing.sh
```

**Result:**

```text
licensing hygiene OK: NOTICE + LICENSE-FDK-AAC present, manifest declares FDK-AAC, 96 rust/src file(s) carry the modified-version notice
converter licensing OK: MIT OR Apache-2.0 declared, both texts present, no FDK-derived notices under rust/convert/src
```

`git diff --check` produced no output (clean).

### 5.5 Documentation verification

- Searched `README.md`, `rust/convert/README.md`, `rust/docs/user-manual.md`, `rust/docs/aac-convert-integration-contract.md`, and `docs/README.md` for stale mono/stereo-only converter claims. The only remaining mono/stereo-only statement is the root README desktop GUI row, which intentionally remains mono/stereo.
- All five WP5 files agree on layouts, output matrix, channel-order contract/caveats, exact audio-only skipped features/notice/`©too`, mono/stereo unchanged, CLI ranges/6.1 error, and resampling.
- `docs/README.md` now carries the revised spec/OD status and links this implementation evidence.
- No changelog/release-notes/version bump files changed.

---

## 6. Independent decode validation

### 6.1 Local CoreAudio validation of actual converter outputs (PASS)

Command:

```text
cargo test --locked -p aac-convert --test independent_decode \
  coreaudio_converter_multichannel_outputs_channel_order_and_lfe -- --ignored --nocapture
```

**Result:** `1 passed; 0 failed; 0 ignored; 0 measured; 8 filtered out; finished in 3.64s` (22 `CONVERTER_DECODE`/`CONVERTER_LFE` records: 17 decode rows and 5 LFE rows). The test invokes the public converter (`convert_file_with_options`) to write real M4A/ADTS outputs, decodes them with macOS `afconvert`, and checks sample rate, channel count, decoded length within the 4-frame priming/tail tolerance, per-channel tone routing, and LFE isolation.

CoreAudio emits decoded channels in MPEG/coder element order; the expected mapping is `ChannelMode::map_cfg()` (`[2,0,1]` for 3.0, `[2,0,1,3]` for 4.0, `[2,0,1,3,4]` for 5.0, `[2,0,1,4,5,3]` for 5.1, `[2,0,1,4,5,6,3]` for 6.1, `[2,6,7,0,1,4,5,3]` for 7.1). Observed results:

| Output | Rate | Decoded mapping | Min tone ratio |
|---|---|---:|---:|
| M4A mono | 48 kHz | `[0]` | large (single tone) |
| M4A stereo | 48 kHz | `[0, 1]` | 145 054.28 |
| M4A 3.0 | 48 kHz | `[2, 0, 1]` | 328 926.86 |
| M4A 4.0 | 48 kHz | `[2, 0, 1, 3]` | 328 926.86 |
| M4A 5.0 | 48 kHz | `[2, 0, 1, 3, 4]` | 328 926.86 |
| M4A 5.1 | 48 kHz | `[2, 0, 1, 4, 5, 3]` | 328 926.86 |
| M4A 6.1 (config 11) | 48 kHz | `[2, 0, 1, 4, 5, 6, 3]` | 328 926.86 |
| M4A 7.1 (config 7) | 48 kHz | `[2, 6, 7, 0, 1, 4, 5, 3]` | 328 926.86 |
| M4A 6.1 (config 11) | 44.1 kHz | `[2, 0, 1, 4, 5, 6, 3]` | 187 737.15 |
| M4A 7.1 (config 7) | 44.1 kHz | `[2, 6, 7, 0, 1, 4, 5, 3]` | 187 737.15 |
| ADTS mono | 48 kHz | `[0]` | large (single tone) |
| ADTS stereo | 48 kHz | `[0, 1]` | 4 765 937.33 |
| ADTS 3.0 | 48 kHz | `[2, 0, 1]` | 219 821.52 |
| ADTS 4.0 | 48 kHz | `[2, 0, 1, 3]` | 219 821.52 |
| ADTS 5.0 | 48 kHz | `[2, 0, 1, 3, 4]` | 219 821.52 |
| ADTS 5.1 | 48 kHz | `[2, 0, 1, 4, 5, 3]` | 219 821.52 |
| ADTS 7.1 (config 7) | 48 kHz | `[2, 6, 7, 0, 1, 4, 5, 3]` | 219 821.52 |

LFE isolation (80 Hz LFE tone vs 1.2–3.8 kHz other-channel tones) passed for actual M4A 5.1/6.1/7.1 and ADTS 5.1/7.1 outputs: `lfe_power` 20 146 874.1 (M4A) / 20 145 337.6 (ADTS), `max_leak_ratio=0.00000`, `max_mid_in_lfe=0.00000`. The raw temporary log is outside the repository; the normalized summary above is the preserved evidence.

### 6.2 CI FFmpeg-gated tests (added; not locally executable)

Local FFmpeg failure recorded verbatim:

```text
dyld[...]: Library not loaded: /opt/homebrew/opt/x265/lib/libx265.217.dylib
  Referenced from: ... /opt/homebrew/Cellar/ffmpeg/9.0.2/bin/ffmpeg
  Reason: tried: '/opt/homebrew/opt/x265/lib/libx265.217.dylib' (no such file), ...
```

Per the OD, the environment was not repaired and no local FFmpeg run is claimed. Two FFmpeg-gated `#[ignore]` tests were added to `rust/convert/tests/independent_decode.rs` for the existing `independent-m4a-verify` lane:

1. `ffmpeg_multichannel_adts_decode_channel_order_and_lfe` — actual converter ADTS outputs for configurations 1–7 at 48 kHz; ffprobe rate/channels, decoded length, identity WAV-order tone routing, and LFE isolation for 5.1/7.1.
2. `ffmpeg_multichannel_m4a_decode_channel_order_lfe_and_audio_only_metadata` — actual converter M4A outputs for all 8 layouts (6.1 and 7.1 at both 48 kHz and 44.1 kHz); ffprobe, decoded length, identity tone routing, LFE isolation for 5.1/6.1/7.1, `©too` presence, absence of source/user tags/loudness/gapless atoms, and structural checks (no `chan` box, audio-only timing).

Both tests compile in the normal suite and appear in the `independent_decode` 9-ignored count. Passing CI FFmpeg execution remains the CI lane's responsibility and was not locally verifiable.

### 6.3 Reference decoder

Reference `aac-dec`/`AAC_DEC_BIN` is unavailable in this environment (unset) and remains out of scope for this converter implementation OD; no reference-decoder run is claimed.

---

## 7. Limitations, risks, and handover notes

- **Local FFmpeg broken:** all FFmpeg converter decode tests are CI-only until the host environment is repaired separately; no environment changes were made.
- **CI verdict pending:** this report records local gates plus compilation of the new CI-gated decode tests; the CI FFmpeg lane must pass before release acceptance.
- **No `chan` box:** M4A relies on `mp4a.channelcount` + ASC; local CoreAudio accepted all actual converter outputs. FFmpeg CI validation is the second independent check.
- **Channel-order contract:** canonical WAV order by channel count; no remapping or mask validation (D5). FLAC 4-channel quad order, FLAC 7-channel (6.1) order, noncanonical WAV masks, and AIFF layout metadata caveats are documented; no optional layout warning was implemented (optional per spec).
- **Audio-only behavior is deliberate:** multichannel outputs omit loudness, tags, cover art, gapless signalling, and album preparation; the notice is emitted per file. Mono/stereo behavior/outputs are unchanged.
- **Release step separate:** no changelog, release notes, or version bump was included; release preparation is a separate later step.
- **Uncommitted worktree:** all implementation/docs/test/evidence changes are left uncommitted at baseline `35486a6` for lead review; no commit, tag, or publish was performed.
