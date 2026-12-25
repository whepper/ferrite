# Multichannel AAC Encoder — Milestone Specification

**Status: OWNER ACCEPTED (2026-12-25) — REV 2 (MC.0 findings incorporated) — MC.0–MC.6 COMPLETE (release preparation 2.1.0; no tag/publish performed)**

**Post-completion status (2026-12-25):** OD-MC-7 repaired per-element-type `element_instance_tag` assignment and local FFmpeg 9.1 validation passed; see [`aac-enc-mc7-od7-request.md`](aac-enc-mc7-od7-request.md) and [`evidence/mc7-element-instance-tag-remediation-2026-12-25.md`](evidence/mc7-element-instance-tag-remediation-2026-12-25.md). Separate OD-AAC-CONVERT-MC-1 extended the `aac-convert` library/CLI to 1–8 channels with >2-channel audio-only output; the desktop GUI remains mono/stereo (see [`aac-convert-multichannel-spec.md`](aac-convert-multichannel-spec.md)). The MC.6 record below is preserved as recorded.

**Post-release-prep CI remediation (PR #195, 2026-12-25):** MC.2's element-aware driver had reintroduced per-frame heap allocations on `push_into`; restored zero-allocation steady state on Q31 and FPE with byte-identical outputs, and corrected the pinned FDK reference `aac-dec` 7.1 test for its default 6-channel PCM downmix while retaining full 8-channel 7.1 layout/LFE coverage via FFmpeg 9.1 + CoreAudio. See [`evidence/mc8-release-validation-remediation-2026-12-25.md`](evidence/mc8-release-validation-remediation-2026-12-25.md).

**Date:** 2026-12-25 (Rev 2: 2026-12-25)
**Owner decision:** Spec accepted and MC.0 authorized via digest decision 2026-12-25. Rev 2 incorporates MC.0 discovery findings and three owner design decisions (see §9 Decision Log).
**Baseline:** `main @ da6b227` (Ferrite 2.0.3)
**Scope:** `ferrite-aac` encoder library only. `aac-convert` and GUI are explicitly out of scope for this milestone.

---

## 1. Objective

Extend the `ferrite-aac` encoder library to support multichannel AAC-LC encoding up to 7.1 (8 channels), covering all channel configurations already defined in `ChannelMode`:

| Layout | Channels | ChannelMode | ADTS Config | Elements |
|--------|---------:|-------------|------------:|---------:|
| Mono | 1 | `Mono` | 1 | 1× SCE |
| Stereo | 2 | `Stereo` | 2 | 1× CPE |
| 3.0 | 3 | `ThreeChannels` | 3 | 1× SCE + 1× CPE |
| 4.0 | 4 | `FourChannels` | 4 | 1× SCE + 1× CPE + 1× SCE |
| 5.0 | 5 | `FiveChannels` | 5 | 1× SCE + 2× CPE |
| 5.1 | 6 | `SixChannels51` | 6 | 1× SCE + 2× CPE + 1× LFE |
| 6.1 | 7 | `SevenChannels61` | 11 | 1× SCE + 2× CPE + 1× SCE + 1× LFE |
| 7.1 | 8 | `EightChannels71` | 7 | 1× SCE + 3× CPE + 1× LFE |
| 7.1 rear | 8 | `EightChannels71Back` | 12 | 1× SCE + 3× CPE + 1× LFE |
| 7.1 top | 8 | `EightChannels71TopFront` | 14 | 1× SCE + 2× CPE + 1× LFE + 1× CPE |

Sample rates remain 44.1 kHz and 48 kHz. Transports: ADTS (with optional CRC) for channel configurations 1–7; **Raw (+ASC) only** for configurations 11, 12, 14 (6.1, 7.1-rear, 7.1-top-front) — see §4.6.

## 2. Current State Analysis

### 2.1 What Already Exists

- **Channel mode table** (`channel_map.rs`): Complete `ChannelMode` enum with all 10 layouts, effective channel counts (LFE excluded), element counts, and ADTS channel configuration mapping. Unit-tested against the C++ source.
- **CBR bitrate validation** (`config.rs`): `cbr_bitrate_range()` already computes per-effective-channel ranges for any channel count.
- **VBR profile channel bitrate** (`config.rs`): `VbrProfile::channel_bitrate()` already handles mono vs. non-mono distinction.
- **Element ID constants** (`frame.rs`): `ID_SCE`, `ID_CPE`, `ID_LFE`, `ID_FIL`, `ID_END` are defined.
- **LFE structural early-outs** (`psy.rs`): LFE channels already skip TNS and pre-echo processing structurally.

### 2.2 What Blocks Multichannel Today

| Location | Blocker |
|----------|---------|
| `encoder.rs:629-631` | `Encoder::new` rejects `ch != 1 && ch != 2` with `UnsupportedConfiguration` |
| `stream_driver.rs:1741-1744` | `StreamEncoder::with_config` asserts `channels == 1 \|\| channels == 2` |
| `frame.rs:176-179` | Bitstream writer explicitly refuses multi-element frames: *"Multi-element, CCE/DSE/PCE, ER/scalable/ELD... are refused explicitly"* |
| `frame.rs:1081` | `build_raw_block` writes single-element frames only (element + fill + ID_END) |
| `psy.rs:116` | *"Multichannel elements beyond mono/stereo pairs are deferred to M4/M6"* |
| `stream_driver.rs:4031` | Element type hardcoded: `if self.channels == 2 { ID_CPE } else { ID_SCE }` |

### 2.3 Architecture Impact

The encoder is currently architected around a **single element per frame** model:
- Mono = one SCE element
- Stereo = one CPE element (two channels coupled via M/S)

Multichannel requires a **multi-element model** where each frame contains multiple elements (SCEs, CPEs, LFEs) written in sequence before the final `ID_END`. This affects:
1. Psychoacoustic processing (per-element, not per-frame-pair)
2. Rate control (bit reservoir shared across elements)
3. Bitstream writing (multiple element headers + payloads)
4. Block switching (window synchronization across coupled channels)

## 3. Proposed Milestone Breakdown

This milestone is decomposed into sub-milestones, each requiring its own owner decision (OD) before implementation, following the project's established governance model.

### MC.0 — Discovery and Oracle Baseline ✅ COMPLETE

**Status:** COMPLETE (2026-12-25). Report: [`docs/evidence/mc0-discovery-2026-12-25.md`](evidence/mc0-discovery-2026-12-25.md)

**Findings:**
- Single-element assumptions mapped across `encoder.rs`, `stream_driver.rs`, `frame.rs`, `rate.rs`, `psy.rs`, `fpe/*`, `config.rs`, `pcm.rs`, `adts.rs`
- Element ordering table produced for all 10 layouts from upstream FDK source
- Per-element relative-bits table identified
- LFE structural early-outs confirmed present but unwired
- Reference checkout unavailable (blocks oracle capture); ffmpeg broken (blocks decode validation)
- Three owner decisions required (resolved as D1–D3 in §9)

---

### MC.1 — Element Infrastructure & Multi-Element Bitstream Writer ✅ COMPLETE

**Status:** IMPLEMENTATION COMPLETE (2026-12-25) — uncommitted in working tree, all regression gates green (780/0 self-contained lib tests, production_baseline 3/3, licensing OK).

**Goal:** Establish the element descriptor table and extend `frame.rs` to write multi-element raw data blocks. Contained and testable in isolation.

**Scope:**
- Add `ElementDesc` table in `channel_map.rs`: per-`ChannelMode` ordered element list with channel indices, element types (SCE/CPE/LFE), `is_lfe` flags, and FDK `mapCfg` WAV→coder channel mapping
- Split `MAX_CHANNELS` (total, = 8) from `MAX_ELEMENT_CHANNELS` (per-element, = 2) in `stream_driver.rs`
- Generalize `write_raw_block` in `frame.rs` to accept a slice of elements, writing each in order before global fill + `ID_END`
- Handle per-element `common_window` for CPEs; support LFE at any position in the sequence (7.1-top-front has LFE before the final CPE)
- Unit tests against upstream `mapCfg` tables and element ordering

**Files:** `channel_map.rs`, `frame.rs`, `stream_driver.rs` (constants only)

**Acceptance:**
- Mono/stereo output remains byte-identical (regression gate)
- Element descriptor table matches upstream FDK `channel_map.cpp` / `syslib_channelMapDescr.cpp`
- Multi-element frames written in correct order per §4.1
- `write_raw_block` handles 1–5 elements correctly

**Authorization:** **OD-MC-1 GRANTED 2026-12-25** ([request](aac-enc-mc1-od1-request.md)) — bounded to scope, allowlist, regression gates, and stop conditions in request document.

---

### MC.2 — Stream Driver & Psychoacoustic Element-Aware Refactor ✅ COMPLETE

**Status:** IMPLEMENTATION COMPLETE (2026-12-25) — `stream_driver.rs` element-aware pipeline + `psy.rs` doc update; 786/0 self-contained lib tests (incl. 6 new MC.2 tests), production_baseline 3/3, licensing OK.

**Goal:** Refactor the stream driver and psychoacoustic engine to process multiple elements per frame. **This is the largest sub-milestone** — most of `stream_driver.rs`'s ~11k lines assume single-element frames. May be decomposed into work packages (WP1, WP2, ...) within its OD, following the M4.4 precedent.

**Scope:**
- Per-element frontend processing: block switching, transform, window synchronization (CPE pair-sync, SCE/LFE mono-sync)
- Wire LFE flags: `ChannelInput.is_lfe`, `BlockSwitch::process(..., is_lfe=true)` for LFE channels
- Per-element psy processing (each SCE/CPE/LFE processed independently via existing `process_pair_reuse`)
- Per-element state: `AtsElement`, `DistributeState`, `PsyChannel`/`FpeChannel` indexing
- Per-element M/S and intensity stereo within each CPE
- Size all per-channel arrays to 8 (total channels); partition per-element vs per-channel state
- Both FPE and Q31 engines updated in lockstep

**Files:** `stream_driver.rs`, `psy.rs`, `fpe/` modules, `block_switch.rs`

**Acceptance:**
- Each element type (SCE, CPE, LFE) processes correctly
- LFE channels produce valid output with structural early-outs (no TNS, no pre-echo, restricted bandwidth)
- CPE pairs maintain M/S coupling and window synchronization
- Mono/stereo output remains byte-identical
- Q31/FPE differential tests pass for each element type

**Authorization:** **OD-MC-2 GRANTED 2026-12-25** ([request](aac-enc-mc2-od2-request.md)) — bounded to scope, allowlist, work packages, regression gates, and stop conditions in request document.

---

### MC.3 — Multichannel Rate Control ✅ COMPLETE

**Status:** IMPLEMENTATION COMPLETE (2026-12-25) — `rate.rs` per-element QC init/redistribution/grant/frame-level QC + `stream_driver.rs` orchestration; 794/0 self-contained lib tests (incl. 7 new MC.3 tests), production_baseline 3/3, CBR integration 8/0, licensing OK.

**Authorization:** **OD-MC-3 GRANTED 2026-12-25** ([request](aac-enc-mc3-od3-request.md)) — bounded to scope, allowlist, work packages, VBR FDK-parity / Ferrite CBR policy clarification, regression gates, and stop conditions in request document.

**Goal:** Adapt rate control for multichannel bit budgets with per-element grants.

**Scope:**
- Implement FDK `InitElementBits` per-element relative-bits table (see §4.7)
- Generalize `derive_qc_init`/`derive_qc_init_cbr` for all channel modes
- Implement multi-element `bit_res_redistribution` and `distribute_element_dyn_bits` matching C iteration order
- Fix effective-vs-total channel math (LFE excluded from `n_eff`)
- Split frame-level vs element-level QC loop; hoist fill/finalize/reservoir to frame level
- Set `bit_distribution_mode = 0` for multichannel modes per `aacenc.cpp:667-670`
- CBR target validation for all channel counts

**Files:** `rate.rs`, `stream_driver.rs` (QC orchestration), `config.rs` (minor)

**Acceptance:**
- CBR targets validated correctly for 1–8 channels
- Per-element bit grants match FDK `InitElementBits` derivations
- Bit reservoir redistribution matches C iteration order
- Mono/stereo output remains byte-identical
- VBR profiles produce reasonable bitrates for each configuration

---

### MC.4 — Encoder API Extension ✅ COMPLETE

**Status:** IMPLEMENTATION COMPLETE (2026-12-25) — `Encoder::new` accepts 1–8 channels (44.1/48 kHz, ADTS configs 1–7 / Raw all), D2 Raw-only enforced for 6.1; 798/0 self-contained lib tests (incl. 4 new MC.4 tests), production_api 7/0, production_baseline 3/3, CBR integration 8/0, licensing OK. 8-channel aliases remain crate-internal per granted resolution.

**Goal:** Remove the channel count restriction and expose multichannel via the public API.

**Scope:**
- Remove `ch == 1 || ch == 2` check in `Encoder::new`
- Remove assert in `StreamEncoder::with_config`
- Update `EncodeError::UnsupportedConfiguration` message
- Add channel layout validation
- Update `audio_specific_config()` for all channel configs

**Files:** `encoder.rs`, `stream_driver.rs`, `config.rs`

**Acceptance:**
- All 10 channel configurations construct successfully
- Invalid channel counts (0, 9+) still rejected
- Existing mono/stereo API unchanged (semver-compatible)

**Authorization:** **OD-MC-4 GRANTED 2026-12-25 as written** ([request](aac-enc-mc4-od4-request.md)) — bounded to scope, allowlist, regression gates, stop conditions, and the 8-channel alias resolution (aliases remain crate-internal; public API exposes the 8 channel-count layouts 1–8 ch). Allowlist amended 2026-12-25 (owner-approved) to permit the test-only update of `rust/tests/production_api.rs`.

---

### MC.5 — Validation and Testing ✅ COMPLETE

**Status:** IMPLEMENTATION COMPLETE (2026-12-25) — test-only validation infrastructure + evidence delivered ([report](evidence/mc5-validation-2026-12-25.md)): local CoreAudio decode/channel-order/LFE validation for all layouts/engines/transports, FFmpeg + reference `aac-dec` tests wired into CI decoder lanes, ASC/transport/determinism coverage, report-only release benchmark; 802/0 self-contained lib tests, production_api 7/0, production_baseline 3/3, CBR 8/0; no production code changed; no defect found.

**Goal:** Comprehensive validation of multichannel encoding.

**Scope:**
- Decode validation with independent decoder (FFmpeg, FDK AAC reference)
- Channel mapping verification (correct channel order in output)
- LFE channel content verification
- Regression testing (mono/stereo byte-identical)
- Performance benchmarking
- AudioSpecificConfig validation for all layouts

**Acceptance:**
- All configurations decode without errors
- Channel order matches input layout
- Mono/stereo regression suite passes byte-identical
- ADTS and Raw transports both validated

**Authorization:** **OD-MC-5 GRANTED 2026-12-25 as written** ([request](aac-enc-mc5-od5-request.md)) — bounded to scope, test-only/evidence allowlist, regression gates, stop conditions, and the decoder/tooling approach (local CoreAudio + existing CI FFmpeg lanes; reference oracle deferred).

---

### MC.6 — Documentation and Release ✅ COMPLETE

**Status:** IMPLEMENTATION COMPLETE (2026-12-25) — docs matrix + API docs updated (`encoder-integration.md`, `README.md`, `encoder-pipeline.md`, `vbr-profiles.md`, `user-manual.md`, `default-engine.md`, `lib.rs` docs), `CHANGELOG.md` + `rust/docs/releases/v2.1.0.md` added, version bumped 2.0.3 → 2.1.0 for `ferrite-aac`/`aac-convert` + lockfiles (incl. GUI), M4A goldens re-recorded version-string-only (2.0.3 hashes retained); converter tests 12/12 + 177/177, lib suite 802/0, baseline 3/3, doc tests 16/0, GUI metadata OK, licensing OK. Release preparation only — no tag/publish, no production code changes; `aac-convert`/GUI remain mono/stereo.

**Goal:** Update documentation and prepare for release.

**Scope:**
- Update `encoder-integration.md` with multichannel matrix
- Update `README.md` supported formats table
- Update API documentation
- Changelog entry
- Version bump (minor: new feature, backward compatible)

**Authorization:** **OD-MC-6 GRANTED 2026-12-25 as written** ([request](aac-enc-mc6-od6-request.md)) — bounded to scope, allowlist, regression gates, stop conditions, minor version bump 2.0.3 → 2.1.0, and no-tag/no-publish constraint.

## 4. Technical Design Decisions

### 4.1 Element Ordering

AAC raw data blocks write elements in a specific order defined by upstream FDK AAC `FDKaacEnc_InitChannelMapping` (`channel_map.cpp:260-350`). The element sequences below are **owner-confirmed** to follow upstream FDK exactly (Decision D1, 2026-12-25):

| Layout | Element sequence (before `ID_END`) | FDK mode |
|--------|-----------------------------------|----------|
| Mono | SCE | `MODE_1` |
| Stereo | CPE | `MODE_2` |
| 3.0 | SCE, CPE | `MODE_1_2` |
| 4.0 | SCE, CPE, SCE | `MODE_1_2_1` |
| 5.0 | SCE, CPE, CPE | `MODE_1_2_2` |
| 5.1 | SCE, CPE, CPE, LFE | `MODE_1_2_2_1` |
| 6.1 | SCE, CPE, CPE, SCE, LFE | `MODE_6_1` |
| 7.1 | SCE, CPE, CPE, CPE, LFE | `MODE_1_2_2_2_1` |
| 7.1 rear | SCE, CPE, CPE, CPE, LFE | `MODE_7_1_BACK` |
| 7.1 top | SCE, CPE, CPE, LFE, CPE | `MODE_7_1_TOP_FRONT` |

**Note:** 7.1 top-front places LFE before the final CPE — the element writer must support LFE at any position. The semantic channel descriptions per `FDK_audio.h` and the WAV→coder `mapCfg` tables are recorded in the [MC.0 discovery report](evidence/mc0-discovery-2026-12-25.md §3.2).

### 4.2 LFE Channel Handling

LFE (Low Frequency Effects) channels have special handling:
- Excluded from effective channel count for bitrate math
- No TNS processing
- No pre-echo control
- Restricted bandwidth (typically ≤ 120 Hz)
- Written as `ID_LFE` element (shares SCE syntax)

The `psy.rs` module already has structural early-outs for LFE; these need to be wired into the multichannel path.

### 4.3 Input Channel Order

**Owner decision D3 (2026-12-25):** Input PCM remains in **WAV channel order**, consistent with the existing mono/stereo contract (`pcm.rs:107-108`, M6 API contract). The encoder applies the FDK `mapCfg` WAV→coder channel mapping tables internally (`syslib_channelMapDescr.cpp:119-156`). This matches FDK behavior with `AACENC_CHANNELORDER=1`.

Mono/stereo mappings are identity — zero impact on existing behavior. The `mapCfg` tables are recorded in the [MC.0 discovery report](evidence/mc0-discovery-2026-12-25.md §3.2) and will be ported to `channel_map.rs` in MC.1.

### 4.4 Channel Coupling

Within each CPE (channel pair element), M/S (mid/side) stereo coupling applies as it does for stereo today. Cross-element coupling (e.g., intensity stereo between front and surround) is **out of scope** for this milestone — each element is processed independently.

### 4.6 ADTS Limitation for Configs 11/12/14

**Owner decision D2 (2026-12-25):** ADTS `channel_configuration` is a 3-bit field (0–7). Configurations 11 (6.1), 12 (7.1-rear), and 14 (7.1-top-front) **cannot be signalled in ADTS** without a Program Config Element (PCE), which remains out of scope. These three layouts are therefore **Raw transport only** (paired with `audio_specific_config()`, which uses a 4-bit field and supports all configs). ADTS remains available for configs 1–7. `adts.rs` already rejects `channel_config > 7` — this is intended behavior, not a bug.

### 4.7 Per-Element Relative Bits

The FDK `InitElementBits` relative-bits table (from `channel_map.cpp:260-350`, Q31 fractions) governs per-element bit budget distribution. To be ported in MC.3:

| Mode | Elements | relativeBits per element |
|------|----------|------------------------|
| Mono | SCE | 1.0 |
| Stereo | CPE | 1.0 |
| 3.0 | SCE, CPE | 0.40, 0.60 |
| 4.0 | SCE, CPE, SCE | 0.30, 0.40, 0.30 |
| 5.0 | SCE, CPE, CPE | 0.26, 0.37, 0.37 |
| 5.1 | SCE, CPE, CPE, LFE | 0.24, 0.35, 0.35, 0.06 |
| 6.1 | SCE, CPE, CPE, SCE, LFE | 0.20, 0.275, 0.275, 0.20, 0.05 |
| 7.1 | SCE, CPE, CPE, CPE, LFE | 0.18, 0.26, 0.26, 0.26, 0.04 |
| 7.1 rear | SCE, CPE, CPE, CPE, LFE | 0.18, 0.26, 0.26, 0.26, 0.04 |
| 7.1 top | SCE, CPE, CPE, LFE, CPE | 0.18, 0.26, 0.26, 0.04, 0.26 |

Full derivation details in [MC.0 discovery report](evidence/mc0-discovery-2026-12-25.md §4.3–4.4).

### 4.8 Backward Compatibility

- Existing mono/stereo API signatures unchanged
- Existing mono/stereo output byte-identical
- New channel configurations are purely additive
- Semver: minor version bump (new feature, no breaking changes)

### 4.9 Psychoacoustic Engine Support

Both FPE (default) and Q31 (reference) engines must support multichannel. The FPE engine is the primary target; Q31 support follows the same structural changes. Both engines are updated in lockstep within each sub-milestone.

## 5. Out of Scope

The following are explicitly **out of scope** for this milestone:

- `aac-convert` CLI support for multichannel input files
- GUI support for multichannel
- Channel layout metadata in M4A output
- Downmixing or upmixing
- User-defined or arbitrary channel remapping (the fixed FDK `mapCfg` layout mapping is infrastructure, not a feature — see §4.3)
- Intensity stereo / coupling channel (CCE)
- Program Config Element (PCE) for non-standard layouts — consequently, ADTS is unavailable for configs 11/12/14 (see §4.6)
- HE-AAC / HE-AAC v2 (SBR/PS) multichannel
- Sample rates other than 44.1/48 kHz
- Dynamic channel configuration changes mid-stream

## 6. Risks and Mitigations

| Risk | Impact | Mitigation |
|------|--------|-----------|
| Element ordering incorrect | Undecodable output | Oracle verification in MC.0; decode validation in MC.5 |
| LFE handling incorrect | Artifacts in LFE channel | Structural early-outs already present; dedicated LFE tests |
| Bit reservoir overflow | Frame failures | Per-effective-channel scaling; oracle comparison |
| Performance regression | Slower encoding | Benchmark in MC.5; SIMD paths already channel-agnostic |
| Mono/stereo regression | Broken existing output | Byte-identical regression gate at every sub-milestone |
| FPE/Q31 divergence | Inconsistent output | Both engines updated in lockstep; differential testing |

## 7. Success Criteria

The milestone is complete when:

1. All 10 channel configurations (1–8 channels) encode successfully via the public `Encoder` API
2. Output decodes correctly with independent decoders (FFmpeg, FDK AAC reference)
3. Channel ordering in the encoded stream matches the FDK `mapCfg` WAV→coder mapping
4. LFE channels are correctly identified and processed
5. Existing mono/stereo output is byte-identical (regression gate)
6. ADTS transport works for configs 1–7; Raw transport works for all 10 configs
7. `audio_specific_config()` returns correct values for all layouts
8. Documentation is updated

## 8. Authorization

**Spec ACCEPTED by owner 2026-12-25.** **MC.0–MC.6 COMPLETE** (MC.1 `00cc827`; MC.2 `6d4ef23`; MC.3 `f259962`; MC.4 `9e4711c`; MC.5 `a312971`; MC.6 via OD-MC-6, documentation and 2.1.0 release preparation complete with owner-approved allowlist amendment; no tag or publish performed). The milestone is complete as documentation/release preparation; publication/tagging remains a separate owner action.

## 9. Decision Log

| ID | Date | Decision | Rationale |
|----|------|----------|-----------|
| D1 | 2026-12-25 | Element ordering follows upstream FDK `FDKaacEnc_InitChannelMapping` exactly for all 10 layouts. Spec's original 7.1 example corrected. | Ferrite is a port of FDK AAC; deviating from upstream ordering risks decoder misinterpretation. MC.0 finding R3. |
| D2 | 2026-12-25 | Configs 11/12/14 (6.1, 7.1-rear, 7.1-top-front) are Raw-transport-only. ADTS supported for configs 1–7. PCE remains out of scope. | ADTS `channel_configuration` is 3 bits (0–7); cannot represent 11/12/14. PCE would be significant scope expansion. MC.0 finding R4. |
| D3 | 2026-12-25 | Input PCM remains WAV channel order; FDK `mapCfg` tables applied internally. | Consistent with existing mono/stereo contract; matches FDK `AACENC_CHANNELORDER=1`; identity for mono/stereo. MC.0 finding R5. |
| D4 | 2026-12-25 | Sub-milestone scope restructured: MC.1 = element infrastructure + bitstream writer; MC.2 = stream driver + psy refactor (largest); MC.3 = rate control. | MC.0 discovery showed original MC.1 scope was far larger than estimated; restructuring aligns sub-milestones with actual code structure. MC.0 finding R6. |

---

## Appendix A: File Impact Summary

| File | Changes Required |
|------|-----------------|
| `rust/src/aac_enc/encoder.rs` | Remove channel restriction; update error messages (MC.4) |
| `rust/src/aac_enc/stream_driver.rs` | Split `MAX_CHANNELS`/`MAX_ELEMENT_CHANNELS` (MC.1); per-element processing loop, LFE wiring, state partitioning (MC.2); QC orchestration (MC.3); remove assert (MC.4) |
| `rust/src/aac_enc/frame.rs` | Multi-element raw block writer (MC.1) |
| `rust/src/aac_enc/psy.rs` | Per-element psy processing, LFE wiring (MC.2) |
| `rust/src/aac_enc/rate.rs` | Per-element relative-bits, multi-element reservoir redistribution (MC.3) |
| `rust/src/aac_enc/config.rs` | Minor: validation updates |
| `rust/src/aac_enc/channel_map.rs` | Add `ElementDesc` table, FDK `mapCfg` WAV→coder mapping, element ordering (MC.1) |
| `rust/src/aac_enc/fpe/*` | Per-element FPE processing |
| `rust/src/aac_enc/bitenc.rs` | Possible: multi-element bit writing helpers |
| `rust/docs/encoder-integration.md` | Documentation update |
| `README.md` | Supported formats table update |

## Appendix B: Reference Documents

- ISO/IEC 14496-3 (MPEG-4 Audio) — AAC bitstream syntax
- FDK AAC `channel_map.cpp` — Channel mode definitions
- FDK AAC `tpenc_asc.cpp` — AudioSpecificConfig generation
- `docs/aac-enc-m6-api-contract.md` — Current API contract
- `docs/fpe/INDEX.md` — Governance model reference
