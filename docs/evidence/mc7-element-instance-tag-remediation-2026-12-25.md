# MC.7 — `element_instance_tag` Remediation Evidence

**Status:** IMPLEMENTATION EVIDENCE — remediation complete, lead-verified and committed (no tag/publish)
**Date:** 2026-12-25
**Milestone:** MC.7 remediation under [Multichannel AAC Spec](../aac-enc-multichannel-spec.md) (Rev 2)
**Authorization:** [OD-MC-7](../aac-enc-mc7-od7-request.md), GRANTED 2026-12-25 as scoped via decision card `od-mc-7-71-tags`
**Baseline:** `main @ cb265edc7d3144eb16d6306eef65b64da174b4ff` (`feat(aac-convert): multichannel library and CLI support (OD-AAC-CONVERT-MC-1)`)
**Scope:** Minimal encoder production fix in `rust/src/aac_enc/stream_driver.rs`, test coverage in that file, one test-only assertion correction in `rust/tests/multichannel_validation.rs`, and documentation/governance records.

---

## 1. Summary

Fixed the encoder `element_instance_tag` defect that caused FFmpeg 9.1 to reject valid 7.1 AAC-LC output with `channel element 1.0 duplicate`.

- **Production change:** `rust/src/aac_enc/stream_driver.rs` now computes `element_instance_tag` values with per-element-type zero-based counters (SCE type 0, CPE type 1, LFE type 3), mirroring upstream FDK `FDKaacEnc_initElement` (`channel_map.cpp:186-211`). The same computed tag array is used by both the probe `ElementFrameInput` and the final `ElementFrameInput` in `frame_write_stage`.
- **Tag result:** 7.1 now emits `SCE(0), CPE(0), CPE(1), CPE(2), LFE(0)`; 6.1 emits `SCE(0), CPE(0), CPE(1), SCE(1), LFE(0)`; 4.0/5.0/5.1 and internal aliases receive their per-type counters as listed in §3.
- **Before/after validation:** Before the fix, local FFmpeg 9.1 converter tests were `7 passed / 2 failed` (both at 7.1) and encoder FFmpeg tests were `4 passed / 5 failed` (four at 7.1 duplicate; one aborted on a pre-existing test-only frame-count formula). After the fix plus the test-only assertion correction, both local suites are **9 passed / 0 failed**.
- **Byte impact:** Mono, stereo, and 3.0 converter outputs (M4A and ADTS) are **byte-identical** before/after, and `tests/resample.rs` SHA-256 GOLDENS remain green. 4.0/5.0/5.1/6.1/7.1 and internal aliases 12/14 change only their 4-bit instance-tag values; output sizes, frame counts, rate-control decisions, and container layout remain unchanged.
- **No stop condition triggered** and no other production file was modified.

---

## 2. Root Cause

### 2.1 Defective code

`rust/src/aac_enc/stream_driver.rs` at baseline `cb265ed`:

- `:4384` (`el_probe` in `frame_write_stage`): `instance_tag: 0`
- `:4417` (`elements_input` in `frame_write_stage`): `instance_tag: 0`

Both construction sites wrote tag 0 for every element, regardless of element type or position. `frame.rs:893-910`, `:931` already writes `el.instance_tag` into the 4-bit `element_instance_tag` field and validates `0..16`.

### 2.2 Upstream FDK expectation

Read-only historical reference at `git show 99356b5:...`:

- `cpp/libAACenc/src/channel_map.cpp:186-211` (`FDKaacEnc_initElement`):
  `elInfo->instanceTag = it_cnt[elType]++` for SCE/LFE/CCE and CPE.
- `cpp/libAACenc/src/channel_map.cpp:230-235`: `it_cnt` is initialized to zero for each element type (`ID_SCE`, `ID_CPE`, `ID_LFE`, etc.).
- `cpp/libAACenc/src/channel_map.cpp:139-155`: config 7 (`MODE_1_2_2_2_1`) element sequence `SCE, CPE, CPE, CPE, LFE`; `MODE_7_1_BACK`/`MODE_7_1_TOP_FRONT` analogous.
- `cpp/libAACenc/src/bitenc.cpp:998-1003`: writes `pElInfo->instanceTag` in 4 bits.
- `MODE_7_1_REAR_SURROUND` (33) uses `mapIdx = MODE_7_1_BACK`; `MODE_7_1_FRONT_CENTER` (34) uses `mapIdx = MODE_1_2_2_2_1`; both share the same element type order/tag counters as their base modes.

### 2.3 FFmpeg failure mechanism and evidence

Cached local FFmpeg 9.1 source (`ffmpeg-9.1/libavcodec/aac/aacdec.c`):

- `decode_frame_ga` (`:2370-2394`) tracks `che_presence[element_type][element_id]`.
  - Second occurrence of the same `(type, tag)`: logged at `AV_LOG_DEBUG` only.
  - Third occurrence (`che_presence > 1`): logged at `AV_LOG_ERROR` (`channel element %d.%d duplicate`) and returns `AVERROR_INVALIDDATA`.
- For indexed channel configurations, `ff_aac_get_che` (`:624-770`) maps output channels by position; tags do not alter layout for 4.0/5.0/5.1/6.1.
- 7.1 has three CPEs; all three were tagged `0`, so the third CPE triggered the fatal duplicate check.

Actual pre-fix converter ADTS 7.1 first-frame payload started:

```text
header:  ff f1 4d c0 06 1f fc
payload: 01 40 42 80 a0 84 85 54 00 51 40 05 04 24 2a a0 02 8a 00 28 21 21 55 00
first 7 bits: 000 0000 = ID_SCE(0), tag 0
```

Pre-fix FFmpeg diagnostics:

```text
converter-ffmpeg-adts-7.1: ... sample_rate=0, channels=8
[aac @ ...] channel element 1.0 duplicate
[aac @ ...] Error submitting packet to decoder: Invalid data found
```

FFmpeg debug trace (`-debug 256`) observed pre-fix 7.1 element headers as `SCE(0), CPE(0), CPE(0), CPE(0)` (aborting at the third CPE, before LFE); 5.1/6.1 similarly emitted debug-only duplicate diagnostics but decoded because they contain at most two same-type elements.

Post-fix FFmpeg debug trace on actual converter outputs confirms:

```text
4ch.aac (4.0):  Elem tags 0:0, 1:0, 0:1
6ch.aac (5.1):  Elem tags 0:0, 1:0, 1:1, 3:0
7ch.m4a (6.1):  Elem tags 0:0, 1:0, 1:1, 0:1, 3:0
8ch.aac (7.1):  Elem tags 0:0, 1:0, 1:1, 1:2, 3:0
8ch.m4a (7.1):  Elem tags 0:0, 1:0, 1:1, 1:2, 3:0
```

All post-fix debug traces have `duplicate` count 0. Strict ffprobe on post-fix 7.1 ADTS and M4A reports `codec_name=aac`, `profile=LC`, `sample_rate=48000`, `channels=8`, `channel_layout=7.1(wide)`.

---

## 3. Tag Matrix (Before → After)

Element order is the existing `ChannelMode::elements()` order (`channel_map.rs`). Tags are listed in element order; each type uses its own zero-based counter (SCE type 0, CPE type 1, LFE type 3).

| Mode | Channels | Element sequence | Before tags | After tags |
|---|---:|---|---|---|
| `Mono` | 1 | SCE | `[0]` | `[0]` |
| `Stereo` | 2 | CPE | `[0]` | `[0]` |
| `ThreeChannels` (3.0) | 3 | SCE, CPE | `[0, 0]` | `[0, 0]` |
| `FourChannels` (4.0) | 4 | SCE, CPE, SCE | `[0, 0, 0]` | `[0, 0, 1]` |
| `FiveChannels` (5.0) | 5 | SCE, CPE, CPE | `[0, 0, 0]` | `[0, 0, 1]` |
| `SixChannels51` (5.1) | 6 | SCE, CPE, CPE, LFE | `[0, 0, 0, 0]` | `[0, 0, 1, 0]` |
| `SevenChannels61` (6.1) | 7 | SCE, CPE, CPE, SCE, LFE | `[0, 0, 0, 0, 0]` | `[0, 0, 1, 1, 0]` |
| `EightChannels71` (7.1, config 7) | 8 | SCE, CPE, CPE, CPE, LFE | `[0, 0, 0, 0, 0]` | `[0, 0, 1, 2, 0]` |
| `EightChannels71Back` (config 12) | 8 | SCE, CPE, CPE, CPE, LFE | `[0, 0, 0, 0, 0]` | `[0, 0, 1, 2, 0]` |
| `EightChannels71TopFront` (config 14) | 8 | SCE, CPE, CPE, LFE, CPE | `[0, 0, 0, 0, 0]` | `[0, 0, 1, 0, 2]` |

Unit test `multichannel_mc7_tests::mc7_element_instance_tags_match_upstream_per_type_counters` pins every row and asserts every tag is in `0..16`. In `frame_write_stage`, `instance_tags` is computed once and passed to both probe and final `ElementFrameInput`; no separate probe/final tag path exists.

---

## 4. Implementation Details

Modified files:

- `rust/src/aac_enc/stream_driver.rs`
  - Added private `element_instance_tags(elements: &[ElementDesc]) -> [i32; MAX_ELEMENTS_PER_FRAME]` using `next[desc.kind.id() as usize]++`.
  - `frame_write_stage` computes `let instance_tags = element_instance_tags(elements);` once.
  - Probe site uses `instance_tag: instance_tags[ei]`.
  - Final site uses `instance_tag: instance_tags[ei]`.
  - Added `#[cfg(test)] mod multichannel_mc7_tests` with the all-modes tag test.
- `rust/tests/multichannel_validation.rs` (test-only deviation)
  - Corrected the pre-existing raw-M4A frame-count assertion from `(FIXTURE_FRAMES + cfg.encoder_delay()).div_ceil(1024)` to `(FIXTURE_FRAMES * FRAME_LENGTH + cfg.encoder_delay()).div_ceil(FRAME_LENGTH)` and imported `FRAME_LENGTH`.
  - Reason: `tone_pcm` multiplies `FIXTURE_FRAMES` by `FRAME_LENGTH` when generating samples, so the old expected value was `2` while the encoder legitimately emitted `42` frames. This test-only assertion prevented `ffmpeg_raw_m4a_decode_validation_channel_order_all_layouts_both_engines` from reaching FFmpeg; no production code was changed for it.
- Docs/governance:
  - `docs/aac-enc-mc7-od7-request.md` (new)
  - `docs/evidence/mc7-element-instance-tag-remediation-2026-12-25.md` (this report)
  - `docs/README.md` entries
  - `rust/convert/README.md` addendum pointer.

No changes were made to `rust/convert/src/**`, `frame.rs`, `channel_map.rs`, `config.rs`, `encoder.rs`, `adts.rs`, rate control, psychoacoustic modules, manifests, lockfiles, GUI, tools, workflows, changelog/release notes, or version numbers.

---

## 5. Byte-Identity and Tag-Only Change Evidence

Scratch captured under `/private/var/folders/6h/83xm7ljx4sz5njxdhkjsq53h0000gn/T/opencode/mc7-20261225/` using the baseline converter CLI before editing and a rebuilt CLI after editing, with identical generated 48 kHz 16-bit WAV inputs (tone per channel; LFE 80 Hz for layouts with LFE).

### 5.1 Pre-fix SHA-256 manifest

```text
e0be3f20b993833a78b056b8541b7143ffedb65a378ab81801d711f845ce83bb  1ch.m4a
c3f9fa019c809db3aaf6776d6fb6a668dbead7e5d9f7668898d1c151b73eb5a9  2ch.m4a
3a569832994f3da388d19402e35b2c16f333802f232bf506ef2d36550ed22669  3ch.m4a
fc1fc036d7fa8efcf9d51199299a11c01a57aa70fffdbdc3f7e508366a203a48  4ch.m4a
a13b655b60b8aead51e4f076ea7c18b02193036e37d37d613c20a15214368fcb  5ch.m4a
8484f2b6e767a0340a716edaec438b9f3e38409801aed03096c3811d40dce448  6ch.m4a
a45415c8b834aa09f19c289becb535de1aa71ac2f8c9fcd64e9d88d37c1a5fc2  7ch.m4a
31ae6ec1920d86a441cbb7f28fdbc94eec0eec831b852c527c2cb76d3801a4bb  8ch.m4a
b395a9d4c731d657b5df31d97bb658fa87fa0e9a1a2659fe132db136c1e47459  1ch.aac
f2a132a3a1bde1ec65f57dee98d0dd5693afe73dff02627d578e9b831f5b61a6  2ch.aac
ba0787abaf4f4fb1c624e8984c790a1bfc15f1ee6682a13a3b6421f95d93ae12  3ch.aac
1135db7401a3ca4a6922b612c144f39fc9b4acbf528d1e98f98897d36e1e2b7f  4ch.aac
e5817bef9a40de05747635ec193b1b5c69ef2e68a0bdbc3d6b8bf0b249eb1fb4  5ch.aac
cbfd4dea1d85865a2391d5220e0b71825f325434071b83e75aa128dd065cb1ae  6ch.aac
b1881f65168c2ab41c999c61766fd4f2d5287c2c99c14cc486871a49896e36c4  8ch.aac
```

### 5.2 Post-fix SHA-256 manifest

```text
e0be3f20b993833a78b056b8541b7143ffedb65a378ab81801d711f845ce83bb  1ch.m4a
c3f9fa019c809db3aaf6776d6fb6a668dbead7e5d9f7668898d1c151b73eb5a9  2ch.m4a
3a569832994f3da388d19402e35b2c16f333802f232bf506ef2d36550ed22669  3ch.m4a
ce9c16de18e40fa33bf0c232ef1e5593a26991a6591ca319b099c094bfa0b0c1  4ch.m4a
e35832f69e58fad48f84cdf9487e50af039b03274553ff502326484793fdf9d8  5ch.m4a
7eb52dd1f78240944324d14b19ebd0a94cfd2651e14bc2eb5313be9815403185  6ch.m4a
bd9a3dbbd8b6e8978f38f9bd61ee362cfa22d60e5ff58f61f7824e90041546a3  7ch.m4a
dd9e7b0ec18f510a3723e2c7209a88f411521e76925dda19f9df5b68a775e130  8ch.m4a
b395a9d4c731d657b5df31d97bb658fa87fa0e9a1a2659fe132db136c1e47459  1ch.aac
f2a132a3a1bde1ec65f57dee98d0dd5693afe73dff02627d578e9b831f5b61a6  2ch.aac
ba0787abaf4f4fb1c624e8984c790a1bfc15f1ee6682a13a3b6421f95d93ae12  3ch.aac
9297867007fad15e7bc0259d62f2e42476e5259c7d3d57ee70ef472d147385c0  4ch.aac
377d84e94ea258e1a8feaaa859781cea7e3ba65674efbd8f6530b4ce68239be6  5ch.aac
4c7c2d6db57135e4480f9fa6558d2daad2f748bc45ce3c952281f792dd50bc07  6ch.aac
9055d3e5d72903dfbcb5287f6a76524ce1569b891ebfa838cacde60b29c1a269  8ch.aac
```

`7ch` (6.1) ADTS rejected before and after with the expected `UnsupportedChannelsForFormat` / M4A guidance; only `7ch.m4a` exists.

### 5.3 Comparison summary

| Layout | Channels | M4A | ADTS | Size before→after |
|---|---:|---|---|---|
| Mono | 1 | identical | identical | unchanged |
| Stereo | 2 | identical | identical | unchanged |
| 3.0 | 3 | identical | identical | unchanged |
| 4.0 | 4 | changed | changed | unchanged (3760→3760 / 3113→3113) |
| 5.0 | 5 | changed | changed | unchanged (4319→4319 / 3672→3672) |
| 5.1 | 6 | changed | changed | unchanged (4500→4500 / 3853→3853) |
| 6.1 | 7 | changed | rejected (expected) | M4A unchanged (5550→5550) |
| 7.1 | 8 | changed | changed | unchanged (6366→6366 / 5719→5719) |

Changed-byte audit on the 14 encoded frames:

- 4.0: 14 changed byte positions in `.aac` and `.m4a` (one tag transition per frame), first frame pair `0x28→0x68` / `0x20` region.
- 5.0 / 5.1: 14 changed byte positions each (second CPE tag `0→1` per frame).
- 6.1 M4A: 28 changed positions (second CPE tag `0→1`, second SCE tag `0→1`).
- 7.1: 28 changed positions (CPE tag `0→1` and `0→2`); total length unchanged.
- No other byte positions changed; no frame/header length changed. This matches 4-bit tag-only edits.

---

## 6. Verification Commands and Results

All commands run from `/Users/jeroen/Code/ferrite/rust` unless noted. Environment: macOS 27.0.1 arm64, Rust 1.99.1, **FFmpeg/ffprobe 9.1** (owner repaired after the earlier broken FFmpeg 9.0.2 state); `AAC_DEC_BIN` reference decoder remains unavailable/unset.

### 6.1 Ignored encoder validation

```text
cargo test --locked --test multichannel_validation -- --ignored --nocapture
```

**Result:** `9 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out` — 4 CoreAudio + 5 FFmpeg tests. Includes FFmpeg 9.1 decode/channel-order/LFE for all public layouts, both engines, ADTS configs 1–7 and Raw all 8 layouts including 7.1. Representative 7.1 post-fix output:

```text
MC5_LFE ffmpeg-adts-lfe-7.1-fpe: lfe_power=20145336.0 max_leak_ratio=0.00000 max_mid_in_lfe=0.00000 min_tone_ratio=5475759.78
MC5_LFE ffmpeg-raw-lfe-7.1-q31: lfe_power=20145336.0 max_leak_ratio=0.00000 max_mid_in_lfe=0.00000 min_tone_ratio=5475759.78
MC5_DECODE ffmpeg-adts-7.1-fpe-7: transport=adts decoder=ffmpeg frames=42 min_tone_ratio=219862.06
MC5_DECODE ffmpeg-raw-7.1-q31: transport=raw decoder=ffmpeg frames=42 asc=[11, b8] min_tone_ratio=218655.69
```

Before-fix baseline (same FFmpeg 9.1, `cb265ed`): `4 passed; 5 failed` (4 FFmpeg failures at 7.1 with `channel element 1.0 duplicate`; the fifth `ffmpeg_raw_m4a...` aborted on the pre-existing test-only frame-count assertion described in §4 before reaching FFmpeg).

### 6.2 Ignored converter validation

```text
cargo test --locked -p aac-convert --test independent_decode -- --ignored --nocapture
```

**Result:** `9 passed; 0 failed; 0 ignored` — includes all 8 layouts incl. 7.1 ADTS/M4A, channel order, LFE and M4A metadata/audio-only checks. Representative 7.1 lines:

```text
CONVERTER_DECODE converter-ffmpeg-adts-7.1: transport=adts decoder=ffmpeg frames=42 asc_config=7 min_tone_ratio=219862.06
CONVERTER_LFE converter-ffmpeg-adts-lfe-7.1: lfe_power=20145336.0 max_leak_ratio=0.00000 max_mid_in_lfe=0.00000
CONVERTER_DECODE converter-ffmpeg-m4a-7.1-48000: transport=m4a decoder=ffmpeg frames=42 min_tone_ratio=219862.06
CONVERTER_LFE converter-ffmpeg-m4a-lfe-7.1-48000: lfe_power=20145336.0 max_leak_ratio=0.00000 max_mid_in_lfe=0.00000
CONVERTER_DECODE converter-ffmpeg-m4a-7.1-44100: transport=m4a decoder=ffmpeg frames=42 min_tone_ratio=195447.42
CONVERTER_LFE converter-coreaudio-m4a-lfe-7.1: lfe_power=20146874.1 max_leak_ratio=0.00000 max_mid_in_lfe=0.00000
```

Before-fix baseline: `7 passed; 2 failed` (both 7.1 ADTS/M4A failing with `channel element 1.0 duplicate`).

### 6.3 Regression gate table

| Gate command | Result |
|---|---|
| `cargo test --locked -p ferrite-aac --lib production_baseline` | `3 passed; 0 failed; 0 ignored` (845 filtered) |
| `cargo test --locked --test production_api` | `7 passed; 0 failed` |
| `cargo test --locked --test cbr` | `8 passed; 0 failed; 1 ignored` |
| `cargo test --locked --test multichannel_validation -- --ignored --nocapture` | `9 passed; 0 failed` |
| `cargo test --locked -p aac-convert --test independent_decode -- --ignored --nocapture` | `9 passed; 0 failed` |
| `cargo test --locked -p aac-convert --test resample` | `12 passed; 0 failed; 0 ignored`; `zero_touch_goldens_match_origin_main` ok |
| `cargo test --locked -p aac-convert` | `496 passed; 0 failed; 12 ignored` (20 targets, unchanged counts) |
| `bash ../.github/scripts/run-self-contained-lib-tests.sh -p ferrite-aac` | `803 passed; 0 failed; 39 ignored` (802 + new MC.7 unit test; 6 filtered) |
| `cargo test --locked -p ferrite-aac --lib` | `809 passed; 0 failed; 39 ignored` |
| `cargo metadata --locked --manifest-path gui/src-tauri/Cargo.toml --format-version 1 >/dev/null` (from repo root) | OK (exit 0) |
| `cargo test --locked --manifest-path gui/src-tauri/Cargo.toml --lib` (from repo root) | `19 passed; 0 failed` |
| `bash rust/tools/check-licensing.sh` (from repo root) | licensing hygiene OK; converter licensing OK |
| `git diff --check` (from repo root) | clean/no output |
| `git diff -- docs/evidence/mc5-validation-2026-12-25.md docs/evidence/aac-convert-multichannel-implementation-2026-12-25.md` | empty diff (historical evidence preserved) |

### 6.4 FFmpeg channel-order flag note

FFmpeg 9.1 still requires `-strict strict` for spec-strict config-7 `7.1(wide)` interpretation and WAV-order identity validation; default FFmpeg assumes the Nero-style 7.1 remap. This is a decoder interpretation flag, not part of the encoder defect. All local FFmpeg decode tests use `-strict strict`.

---

## 7. Limitations, Deviations, and Handover

- **Test-only deviation:** corrected `rust/tests/multichannel_validation.rs`'s raw-M4A frame-count assertion (`FIXTURE_FRAMES * FRAME_LENGTH + encoder_delay`) so the pre-existing FFmpeg-gated test can run locally; no production code change there.
- **Reference decoder:** `AAC_DEC_BIN`/`aac-dec` remains unavailable/unset; no reference-decoder run was performed or claimed.
- **Local FFmpeg:** now FFmpeg 9.1 and operational after owner repair; this evidence supersedes the earlier “local FFmpeg broken / CI-only” limitation for validation status without rewriting the historical MC.5 or converter implementation reports.
- **Historical evidence:** `docs/evidence/mc5-validation-2026-12-25.md` and `docs/evidence/aac-convert-multichannel-implementation-2026-12-25.md` were not modified; see `docs/README.md` and `rust/convert/README.md` for the addendum pointers.
- **Commit status:** all code/test/doc changes were committed on top of baseline `cb265ed` after lead verification; no tag, push, or publish was performed.
- **No stop conditions triggered**; no production file outside `rust/src/aac_enc/stream_driver.rs` was changed.

---

## 8. References

- [Multichannel AAC specification](../aac-enc-multichannel-spec.md) (Rev 2, owner accepted)
- [OD-MC-7 authorization request](../aac-enc-mc7-od7-request.md) (GRANTED 2026-12-25)
- Historical baseline validation: [MC.5 validation evidence](mc5-validation-2026-12-25.md) (preserved verbatim)
- Converter implementation evidence: [`aac-convert` multichannel implementation evidence](aac-convert-multichannel-implementation-2026-12-25.md) (preserved verbatim)
- Failing root-cause diagnosis: `rust/src/aac_enc/stream_driver.rs` vs `git show 99356b5:cpp/libAACenc/src/channel_map.cpp:186-211`; local FFmpeg 9.1 `aacdec.c` duplicate checks (`:2370-2394`) and config-7 strict layout (`:597-618`).
