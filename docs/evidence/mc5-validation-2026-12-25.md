# MC.5 — Validation and Testing Evidence

**Status:** IMPLEMENTATION EVIDENCE (test-only additions; no production code changed)
**Date:** 2026-12-25
**Milestone:** MC.5 of [Multichannel AAC Spec](../aac-enc-multichannel-spec.md) (Rev 2)
**Authorization:** [OD-MC-5 GRANTED as written](../aac-enc-mc5-od5-request.md) (2026-12-25)
**Baseline:** `main @ 613ecd8` (`docs(aac_enc): mark OD-MC-5 GRANTED`)
**Scope:** `ferrite-aac` multichannel encoder validation only; `aac-convert`, GUI, release/docs, and oracle capture remain out of scope.

---

## 1. Summary

MC.5 added test-only validation infrastructure and executed:

- **Local independent decode validation** with macOS CoreAudio (`afconvert`/`afinfo`) for all ADTS layouts (configs 1–7, both engines, 48 kHz and 44.1 kHz) and, through a test-only minimal M4A wrapper carrying the encoder's `AudioSpecificConfig`, for **all Raw layouts including 6.1 (config 11)**, both engines.
- **FFmpeg-gated decoder tests** in the existing `independent-m4a-verify` lane (local FFmpeg remains broken — missing `libx265.217.dylib`; environment not modified).
- **Reference `aac-dec` ADTS decoder tests** in the existing `decode-validation` lane (local reference checkout/binary not provisioned; CI-only).
- **Channel-order verification** using deterministic per-channel distinct-frequency tones: the decoded tone routing matched WAV→`mapCfg`→AAC element→decoded channel for every tested layout/engine/transport.
- **LFE verification** with an 80 Hz LFE tone and 1.2–3.8 kHz non-LFE tones: low-frequency energy retained on LFE, no detectable leak to/from other channels locally, and structural early-outs (Long/SINE, active LFE bands, lowpass line 12, no TNS/pre-echo) verified for 5.1, 6.1, 7.1 and the two internal 8-channel aliases.
- **Transport / ASC / determinism / regression** coverage: ADTS/Raw matrix, D2 6.1+ADTS rejection, exact ASC vectors, Raw byte-identity with ADTS payloads, multichannel determinism/chunking, and all existing mono/stereo byte-identity gates.
- **Report-only release benchmark**: 10 s fixtures at 48 kHz and 44.1 kHz, all 8 public layouts × both engines × VBR-6/CBR, median of 3 runs; no superlinear scaling observed (per-channel cost 0.833–1.030× stereo baseline).

**No production defect was found and no production code was modified.** No stop condition in OD-MC-5 was triggered.

---

## 2. Environment

| Item | Value |
|---|---|
| Host | `Darwin MacBook-Pro.local 27.0.0 … arm64` (Apple Silicon) |
| OS | macOS 27.0.1 (build 26A434) |
| Rust | `rustc 1.99.1 (58cf8f9c3 2026-10-13)`, `cargo 1.99.1 (5f94df478 2026-08-27)` |
| Baseline | `613ecd8a8efbf278c2cbc9d026a3bba659d5d665` |
| Local ADTS decoder | macOS CoreAudio `afconvert`/`afinfo` present and working |
| Local FFmpeg/FFprobe | Present but **broken**: Homebrew FFmpeg 9.0.2 fails to load `/opt/homebrew/opt/x265/lib/libx265.217.dylib` (installed x265 provides `libx265.224.dylib`); not modified per OD-MC-5 |
| Local reference `aac-dec` / `AAC_DEC_BIN` | Not provisioned / unset |
| CI decoder lanes | `independent-m4a-verify` (FFmpeg/FFprobe); `decode-validation` (reference `aac-dec` built from trusted decoder revision) |

No credential/secret files were read or inspected.

---

## 3. Test-only additions and workflow wiring

### 3.1 Files added/modified (all allowlisted)

| Path | Purpose |
|---|---|
| `rust/tests/mc5_common/mod.rs` | Deterministic in-memory tone fixtures, WAV parser, Goertzel analysis, CoreAudio/FFmpeg/reference decoder helpers, minimal ISO BMFF/M4A wrapper for Raw access units + ASC |
| `rust/tests/multichannel_validation.rs` | FFmpeg-gated and macOS-CoreAudio-gated decode/channel-order/LFE tests (ADTS + Raw via M4A) |
| `rust/tests/multichannel_reference_decode.rs` | `AAC_DEC_BIN`-gated reference `aac-dec` ADTS decode/channel-order/LFE tests |
| `rust/tests/multichannel_bench.rs` | Ignored report-only release benchmark (`MC5_BENCH_SECONDS`, `MC5_BENCH_REPS`, `MC5_BENCH_RATES` configurable) |
| `rust/src/aac_enc/stream_driver.rs` | Test-only `#[cfg(test)] mod multichannel_mc5_tests` appended at end of file (no production lines changed) |
| `.github/workflows/ci.yml` | Added `multichannel_validation --ignored` step to `independent-m4a-verify`; added `multichannel_reference_decode --ignored` step to `decode-validation` |
| `docs/evidence/mc5-validation-2026-12-25.md` | This report |

No production code in `rust/src/aac_enc/**` was changed; the only edit to `stream_driver.rs` is an appended test module (`git diff` adds lines only at the end of the file).

### 3.2 Fixtures and checks

- **Channel-order fixture**: 40 frames (~0.85 s) at 48 kHz (and 44.1 kHz for CoreAudio ADTS), 9 000-amplitude sine per WAV channel; non-LFE channels use distinct mid tones `{420, 620, 860, 1120, 1420, 1760, 2140, 2540} Hz`; the LFE WAV input (index 3 in 5.1/6.1/7.1) carries 80 Hz. Goertzel analysis on interior samples (skip 8192 / tail 4096) verifies every output channel RMS > 500, expected tone power > 25 000, and expected/strongest-other tone power ratio > 10×; decoded mapping must match the layout's expected order.
- **LFE fixture**: LFE WAV input at 80 Hz; all non-LFE channels at distinct 1.2–3.8 kHz tones. Checks LFE low-frequency power > 20 000, every non-LFE tone in the LFE output < 5 % of LFE low tone, LFE 80 Hz in every non-LFE output < 5 % of that channel's own tone, and each non-LFE channel's own tone > 10× other mid tones.
- **Raw + ASC decode**: Raw access units are wrapped in-memory in a minimal single-track M4A (`mp4a`/`esds` carrying the encoder's two-byte ASC, one sample per access unit, 1024-sample duration); no binary fixture files are committed.
- **Decoded length**: expected encoder frame count × 1024 samples/channel with a ±4-frame tolerance for decoder priming trim/tail (macOS CoreAudio trims 2112 samples from the M4A wrapper; FDK `aac-dec` skips decoder output delay). Sample rate and channel count are checked directly from FFprobe/decoded WAV/raw layout.
- **Channel order conventions per decoder**:
  - macOS CoreAudio (`afconvert` WAV export) emits decoded channels in **MPEG/coder element order**, so output channel `c` must carry WAV input `ChannelMode::map_cfg()[c]`. Observed mapping for every layout equals `map_cfg` exactly.
  - FFmpeg native AAC decoder emits standard channel-layout order (WAVE order for these layouts) with `-strict strict` (needed for spec-strict 7.1-wide config 7 instead of FFmpeg's default Nero-style 7.1 remap); expected mapping is WAV input identity `[0,1,…,n-1]`.
  - FDK-lineage reference `aac-dec` defaults to `AAC_PCM_OUTPUT_CHANNEL_MAPPING=1` (WAV file channel order), so expected mapping is WAV input identity.

---

## 4. Local validation results (macOS CoreAudio)

**Command (from `rust/`):**

```text
cargo test --locked --test multichannel_validation coreaudio -- --ignored --nocapture
```

**Result:** `4 passed; 0 failed; 0 ignored; 0 measured; 5 filtered out; finished in 3.81s`

Coverage executed locally (54 stream decodes total):

- ADTS channel-order/decode: 7 ADTS layouts (mono, stereo, 3.0, 4.0, 5.0, 5.1, 7.1) × {FPE, Q31} × {48 kHz, 44.1 kHz} = **28 cases**.
- Raw channel-order/decode via M4A: 8 public layouts (including 6.1 config 11) × {FPE, Q31} = **16 cases**.
- LFE isolation: ADTS 5.1/7.1 × 2 engines = 4 cases; Raw 5.1/6.1/7.1 × 2 engines = 6 cases (**10 cases**).
- ADTS headers/ASC were additionally checked structurally and via `Encoder::audio_specific_config()` in unit tests.

### 4.1 Channel mapping observed locally

| Layout | Ch | `mapCfg` (coder→WAV) | CoreAudio decoded output mapping (WAV tone per output ch) | Result |
|---|---:|---|---|---|
| mono | 1 | `[0]` | `[0]` | match |
| stereo | 2 | `[0,1]` | `[0,1]` | match |
| 3.0 | 3 | `[2,0,1]` | `[2,0,1]` | match |
| 4.0 | 4 | `[2,0,1,3]` | `[2,0,1,3]` | match |
| 5.0 | 5 | `[2,0,1,3,4]` | `[2,0,1,3,4]` | match |
| 5.1 | 6 | `[2,0,1,4,5,3]` | `[2,0,1,4,5,3]` | match |
| 6.1 (Raw) | 7 | `[2,0,1,4,5,6,3]` | `[2,0,1,4,5,6,3]` | match |
| 7.1 | 8 | `[2,6,7,0,1,4,5,3]` | `[2,6,7,0,1,4,5,3]` | match |

All tested ADTS and Raw cases on both engines and both rates passed with minimum dominant/other tone power ratios:

- ADTS 48 kHz: mono effectively infinite (no other tone); stereo/3.0/4.0/5.0/5.1/7.1 ≥ 218 702× (FPE 219 816× / Q31 218 702×).
- ADTS 44.1 kHz: ≥ 195 368×.
- Raw 48 kHz: ≥ 328 926×.
- 6.1 Raw (config 11, ASC `[0x11, 0xD8]`): mapping `[2,0,1,4,5,6,3]`, min ratio 328 926.86× (FPE) / 329 065.32× (Q31).

### 4.2 LFE metrics observed locally

| Cases | `lfe_power` (Goertzel, 80 Hz) | max LFE leak into non-LFE | max non-LFE tone in LFE |
|---|---:|---:|---:|
| ADTS 5.1/7.1 × FPE/Q31 | 20 145 339.9 | 0.00000 | 0.00000 |
| Raw 5.1/6.1/7.1 × FPE/Q31 | 20 146 876.2 | 0.00000 | 0.00000 |

Structural LFE early-outs (all LFE layouts incl. internal aliases, both engines) passed in the unit-test suite: only the LFE coder lane carries energy when only the LFE input is active; LFE is Long/SINE/single-group even with a high-frequency component; active bands = `sfb_active_lfe`; offsets end at `LFE_LOWPASS_LINE` (12); spectrum lines ≥ 12 are zero; low bands are nonzero; TNS remains inactive/zero; pre-echo state and history are unchanged before/after frontend and end-to-end `step_frame`; end-to-end 3-frame encode is byte-deterministic with no notes/crash.

---

## 5. CI-only validation status (not locally executable)

### 5.1 FFmpeg-gated tests — `independent-m4a-verify` lane

Local FFmpeg remains broken (see §2); no local FFmpeg run was possible and the environment was not repaired. The new tests were added under `rust/tests/multichannel_validation.rs` and wired into the existing FFmpeg lane:

```text
cargo test --locked --test multichannel_validation -- --ignored --nocapture
```

CI executes 5 ignored FFmpeg tests (CoreAudio tests are `cfg(target_os = "macos")` and do not compile/run on the Ubuntu lane):

1. `ffmpeg_adts_decode_validation_channel_order_all_layouts_both_engines` — 7 ADTS layouts × 2 engines, ffprobe codec/profile/rate/channels, ADTS header config/framing, decoded length, identity channel order.
2. `ffmpeg_adts_cbr_decode_validation_all_layouts_both_engines` — 7 ADTS layouts × 2 engines at CBR `64 kbit/s × effective_channels`, decode length and per-channel non-silence.
3. `ffmpeg_adts_lfe_content_and_isolation_all_adts_lfe_layouts_both_engines` — 5.1/7.1 × 2 engines.
4. `ffmpeg_raw_m4a_decode_validation_channel_order_all_layouts_both_engines` — all 8 public layouts incl. 6.1 config 11, Raw + ASC wrapped in M4A, ffprobe and decoded channel order for both engines.
5. `ffmpeg_raw_m4a_lfe_content_and_isolation_all_lfe_layouts_both_engines` — 5.1/6.1/7.1 × 2 engines.

The minimal M4A writer used by the Raw tests was independently exercised locally through CoreAudio, which decoded every Raw layout/engine including 6.1 config 11 without error and produced the expected tone mapping.

### 5.2 Reference `aac-dec` tests — `decode-validation` lane

Local `AAC_DEC_BIN` is not provisioned; these tests are `#[ignore]`d and wired into the existing reference-decoder lane:

```text
cargo test --locked --test multichannel_reference_decode -- --ignored --nocapture
```

executed with `AAC_DEC_BIN=$GITHUB_WORKSPACE/.decoder/build/aac-dec`. Tests cover ADTS configs 1–7 × both engines (channel order, decoded sample rate/channels/length) and LFE isolation for 5.1/7.1 × both engines. A missing `AAC_DEC_BIN` fails loudly per repo convention.

---

## 6. Structural, transport, ASC, regression and determinism results

### 6.1 Unit tests added (`aac_enc::stream_driver::multichannel_mc5_tests`)

```text
cargo test --locked --lib multichannel_mc5_tests
```

**Result:** `4 passed; 0 failed; 0 ignored; finished in 4.37s`

1. `mc5_transport_matrix_and_asc_vectors_all_public_layouts_and_aliases`
   - Public `Encoder::new`: Raw accepted for all 1–8 channels at both rates; ADTS accepted for configs 1–7 and rejected for 6.1 (channel count 7, config 11) with `EncodeError::UnsupportedConfiguration` (including CRC-enabled ADTS); ADTS headers carry the layout's `channel_configuration` and tile frames; Raw frames equal `raw_payload()`.
   - Exact ASC vectors verified for both transports and both sample rates:

     | Layout | Ch | Config | 48 kHz ASC | 44.1 kHz ASC |
     |---|---:|---:|---|---|
     | mono | 1 | 1 | `11 88` | `12 08` |
     | stereo | 2 | 2 | `11 90` | `12 10` |
     | 3.0 | 3 | 3 | `11 98` | `12 18` |
     | 4.0 | 4 | 4 | `11 A0` | `12 20` |
     | 5.0 | 5 | 5 | `11 A8` | `12 28` |
     | 5.1 | 6 | 6 | `11 B0` | `12 30` |
     | 6.1 (Raw-only) | 7 | 11 | `11 D8` | `12 58` |
     | 7.1 | 8 | 7 | `11 B8` | `12 38` |
     | alias 7.1-rear (internal) | 8 | 12 | `11 E0` | `12 60` |
     | alias 7.1-top-front (internal) | 8 | 14 | `11 F0` | `12 70` |

   - Internal aliases 12/14: `channel_config()` verified 12/14; 4-bit ASC field vectors recorded at config/channel-map level (no public `EncoderConfig` mode selector for aliases); `adts::encode_header` rejects both with `InvalidChannelConfig` (D2 Raw-only).
2. `mc5_multichannel_determinism_raw_adts_parity_and_chunking`
   - All 8 public layouts × both engines × both rates × supported transports × VBR-6/CBR (CBR at 44.1 kHz covered for 5.1 as representative; VBR covers every layout at both rates).
   - Repeated encode byte-identical, frame count = `(input + encoder_delay).div_ceil(1024)`, ADTS config/framing correct, chunked push (333-sample chunks) byte-identical to single push, Raw frames byte-identical to ADTS payloads (`adts[7..]`) for every ADTS-supported layout.
3. `mc5_lfe_structural_early_outs_all_lfe_layouts_and_aliases_both_engines`
   - 5.1, 6.1, 7.1, 7.1-rear, 7.1-top-front × both engines; structural early-outs and LFE-only energy isolation verified; 3-frame end-to-end deterministic encode; top-front LFE element index 3 before final CPE verified.
4. `mc5_internal_aliases_elements_routing_and_determinism_both_engines`
   - Configs 12/14 element kind sequences (`SCE, CPE, CPE, CPE, LFE` and `SCE, CPE, CPE, LFE, CPE`), `wav_map` = `map_cfg`, LFE coder indices 7/5, deterministic 3-frame Raw encodes both engines.

### 6.2 Regression gates

All run from `rust/` unless noted:

| Gate | Command | Result |
|---|---|---|
| 1 | `bash ../.github/scripts/run-self-contained-lib-tests.sh -p ferrite-aac` | `802 passed; 0 failed; 39 ignored` (798 baseline + 4 MC.5 tests; ignored count unchanged) |
| 2 | `cargo test --locked -p ferrite-aac --lib production_baseline` | `3 passed; 0 failed` |
| 3 | `cargo test --locked --test production_api` | `7 passed; 0 failed` |
| 4 | `cargo test --locked --test cbr` | `8 passed; 0 failed; 1 ignored` |
| 5 | New MC.5 tests | Unit 4/4; local CoreAudio 4/4; FFmpeg 5 and reference 2 CI-only (documented §5) |
| 6 | From repo root: `bash rust/tools/check-licensing.sh` and `git diff --check` | licensing hygiene OK; diff check clean |

Mono/stereo byte-identical pins (`production_baseline`, VBR-1..6/CBR tables, self-contained lib suite) remain green. All mono/stereo output paths were untouched.

---

## 7. Performance benchmark (report-only)

**Command (from `rust/`):**

```text
cargo test --locked --release --test multichannel_bench -- --ignored --nocapture
```

**Method:** release build, 10 s deterministic per-channel tone+noise fixture, Raw transport (transport-independent rate control; valid for all layouts incl. 6.1), 8 000 samples/channel streaming chunks, one warm-up encode plus 3 timed runs (median). CBR target = 64 kbit/s × effective channels (mono 64 k, stereo 128 k, 3.0 192 k, 4.0 256 k, 5.0 320 k, 5.1 320 k, 6.1 384 k, 7.1 448 k). `throughput_x` = audio seconds / encode seconds; `scaling_vs_stereo` = per-channel encode time relative to same-rate/engine/mode stereo.

No `SUPERLINEAR` flag was emitted (all ratios 0.833–1.030, well below the 2.0× flag threshold). LFE layouts are slightly cheaper per total channel because LFE is excluded from effective-channel rate control and takes LFE structural early-outs. CBR is ~10–35 % slower than VBR-6 depending on engine/layout.

| Rate | Engine | Mode | Ch | Median ms | Throughput × | ms/ch | Scaling vs stereo | Bytes |
|---:|---|---|---:|---:|---:|---:|---:|---:|
| 48000 | fpe | vbr6 | 1 | 15.0 | 666.83 | 15.00 | n/a | 208890 |
| 48000 | fpe | vbr6 | 2 | 30.8 | 324.70 | 15.40 | 1.000 | 381601 |
| 48000 | fpe | vbr6 | 3 | 46.0 | 217.32 | 15.34 | 0.996 | 580499 |
| 48000 | fpe | vbr6 | 4 | 60.8 | 164.57 | 15.19 | 0.987 | 782964 |
| 48000 | fpe | vbr6 | 5 | 77.8 | 128.61 | 15.55 | 1.010 | 958322 |
| 48000 | fpe | vbr6 | 6 | 81.5 | 122.72 | 13.58 | 0.882 | 957274 |
| 48000 | fpe | vbr6 | 7 | 96.2 | 103.96 | 13.74 | 0.892 | 1146136 |
| 48000 | fpe | vbr6 | 8 | 112.3 | 89.03 | 14.04 | 0.912 | 1270370 |
| 48000 | fpe | cbr-64000 | 1 | 18.6 | 536.97 | 18.62 | n/a | 77465 |
| 48000 | fpe | cbr-128000 | 2 | 34.3 | 291.21 | 17.17 | 1.000 | 158211 |
| 48000 | fpe | cbr-192000 | 3 | 51.1 | 195.75 | 17.03 | 0.992 | 238952 |
| 48000 | fpe | cbr-256000 | 4 | 68.2 | 146.60 | 17.05 | 0.993 | 319766 |
| 48000 | fpe | cbr-320000 | 5 | 83.5 | 119.74 | 16.70 | 0.973 | 400483 |
| 48000 | fpe | cbr-320000 | 6 | 87.9 | 113.82 | 14.64 | 0.853 | 400456 |
| 48000 | fpe | cbr-384000 | 7 | 104.4 | 95.78 | 14.92 | 0.869 | 481220 |
| 48000 | fpe | cbr-448000 | 8 | 116.2 | 86.06 | 14.52 | 0.846 | 561999 |
| 48000 | q31 | vbr6 | 1 | 14.9 | 672.91 | 14.86 | n/a | 206755 |
| 48000 | q31 | vbr6 | 2 | 31.4 | 318.42 | 15.70 | 1.000 | 378336 |
| 48000 | q31 | vbr6 | 3 | 46.1 | 216.72 | 15.38 | 0.980 | 575059 |
| 48000 | q31 | vbr6 | 4 | 61.0 | 163.84 | 15.26 | 0.972 | 775151 |
| 48000 | q31 | vbr6 | 5 | 78.0 | 128.13 | 15.61 | 0.994 | 949072 |
| 48000 | q31 | vbr6 | 6 | 81.1 | 123.26 | 13.52 | 0.861 | 948119 |
| 48000 | q31 | vbr6 | 7 | 96.5 | 103.67 | 13.78 | 0.878 | 1135415 |
| 48000 | q31 | vbr6 | 8 | 112.4 | 88.97 | 14.05 | 0.895 | 1260390 |
| 48000 | q31 | cbr-64000 | 1 | 19.1 | 523.66 | 19.10 | n/a | 77137 |
| 48000 | q31 | cbr-128000 | 2 | 40.2 | 248.90 | 20.09 | 1.000 | 157556 |
| 48000 | q31 | cbr-192000 | 3 | 59.3 | 168.50 | 19.78 | 0.985 | 237976 |
| 48000 | q31 | cbr-256000 | 4 | 79.0 | 126.61 | 19.75 | 0.983 | 318453 |
| 48000 | q31 | cbr-320000 | 5 | 100.7 | 99.32 | 20.14 | 1.002 | 398899 |
| 48000 | q31 | cbr-320000 | 6 | 104.8 | 95.46 | 17.46 | 0.869 | 398943 |
| 48000 | q31 | cbr-384000 | 7 | 123.5 | 80.94 | 17.65 | 0.879 | 479352 |
| 48000 | q31 | cbr-448000 | 8 | 142.1 | 70.37 | 17.76 | 0.884 | 559751 |
| 44100 | fpe | vbr6 | 1 | 15.2 | 658.63 | 15.18 | n/a | 219588 |
| 44100 | fpe | vbr6 | 2 | 30.2 | 330.62 | 15.12 | 1.000 | 402585 |
| 44100 | fpe | vbr6 | 3 | 44.9 | 222.89 | 14.96 | 0.989 | 624427 |
| 44100 | fpe | vbr6 | 4 | 59.7 | 167.62 | 14.91 | 0.986 | 842847 |
| 44100 | fpe | vbr6 | 5 | 74.9 | 133.48 | 14.98 | 0.991 | 1023948 |
| 44100 | fpe | vbr6 | 6 | 78.2 | 127.88 | 13.03 | 0.862 | 1015200 |
| 44100 | fpe | vbr6 | 7 | 92.7 | 107.93 | 13.24 | 0.875 | 1224895 |
| 44100 | fpe | vbr6 | 8 | 108.1 | 92.46 | 13.52 | 0.894 | 1375601 |
| 44100 | fpe | cbr-64000 | 1 | 20.0 | 498.96 | 20.04 | n/a | 77779 |
| 44100 | fpe | cbr-128000 | 2 | 36.3 | 275.25 | 18.17 | 1.000 | 158590 |
| 44100 | fpe | cbr-192000 | 3 | 55.6 | 179.71 | 18.55 | 1.021 | 239401 |
| 44100 | fpe | cbr-256000 | 4 | 74.8 | 133.66 | 18.70 | 1.030 | 320187 |
| 44100 | fpe | cbr-320000 | 5 | 90.8 | 110.08 | 18.17 | 1.000 | 401010 |
| 44100 | fpe | cbr-320000 | 6 | 92.2 | 108.49 | 15.36 | 0.846 | 401040 |
| 44100 | fpe | cbr-384000 | 7 | 109.4 | 91.42 | 15.63 | 0.860 | 481758 |
| 44100 | fpe | cbr-448000 | 8 | 121.0 | 82.62 | 15.13 | 0.833 | 562682 |
| 44100 | q31 | vbr6 | 1 | 14.9 | 670.06 | 14.92 | n/a | 216069 |
| 44100 | q31 | vbr6 | 2 | 30.5 | 328.26 | 15.23 | 1.000 | 396713 |
| 44100 | q31 | vbr6 | 3 | 45.3 | 220.54 | 15.11 | 0.992 | 615129 |
| 44100 | q31 | vbr6 | 4 | 60.3 | 165.82 | 15.08 | 0.990 | 830430 |
| 44100 | q31 | vbr6 | 5 | 76.7 | 130.34 | 15.34 | 1.007 | 1008982 |
| 44100 | q31 | vbr6 | 6 | 79.1 | 126.50 | 13.18 | 0.865 | 1001204 |
| 44100 | q31 | vbr6 | 7 | 93.3 | 107.13 | 13.34 | 0.876 | 1208649 |
| 44100 | q31 | vbr6 | 8 | 110.6 | 90.40 | 13.83 | 0.908 | 1357262 |
| 44100 | q31 | cbr-64000 | 1 | 19.1 | 524.11 | 19.08 | n/a | 77454 |
| 44100 | q31 | cbr-128000 | 2 | 39.4 | 253.50 | 19.72 | 1.000 | 157935 |
| 44100 | q31 | cbr-192000 | 3 | 57.7 | 173.22 | 19.24 | 0.976 | 238449 |
| 44100 | q31 | cbr-256000 | 4 | 76.9 | 130.00 | 19.23 | 0.975 | 318946 |
| 44100 | q31 | cbr-320000 | 5 | 96.9 | 103.22 | 19.38 | 0.982 | 399407 |
| 44100 | q31 | cbr-320000 | 6 | 99.4 | 100.58 | 16.57 | 0.840 | 399301 |
| 44100 | q31 | cbr-384000 | 7 | 117.6 | 85.02 | 16.80 | 0.852 | 479861 |
| 44100 | q31 | cbr-448000 | 8 | 134.7 | 74.23 | 16.84 | 0.854 | 560274 |

---

## 8. Exclusions, limitations and notes

- **FDK oracle capture** (`tools/enc-oracle` multichannel extension / reference build) remains deferred per OD-MC-5; no oracle captures were produced.
- **Local FFmpeg** remains broken; FFmpeg/FFprobe decode tests are CI-only in `independent-m4a-verify`. They fail loudly if the decoder is missing or reports errors.
- **Reference `aac-dec`** tests are CI-only in `decode-validation`; `AAC_DEC_BIN` is required and fails loudly when absent.
- **Internal aliases (configs 12/14)** are not public and are Raw-only; they are covered structurally at the channel-map/config/element/encoder level (exact ASC field vectors at config/channel-map level, element order, WAV→coder routing, LFE early-outs, deterministic encode, D2 ADTS rejection), not by an independent decoder. Public 6.1 (config 11) Raw *is* independently decoded locally via CoreAudio and in CI via FFmpeg.
- **CoreAudio local channel-order convention**: `afconvert` writes decoded PCM in MPEG/coder order; validation asserts the observed mapping equals `ChannelMode::map_cfg()` (WAV input routed to coder channel per FDK table). FFmpeg/reference decoder lanes assert standard WAV-order identity. Together these verify the same WAV→`mapCfg`→AAC element→decoder channel mapping from both output conventions.
- **Mono tone ratio** is reported as a large value because there is no other tone to compare against (expected tone present, non-silent check passes).
- **Pre-existing untracked `.DS_Store` files** were present in the working tree during validation and were left untouched.
- **No production code changed**; no decode failure, channel-order defect, or LFE defect was found.
