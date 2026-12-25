# Ferrite

**A native Rust AAC-LC encoder and audio conversion application.**

Ferrite is an audio encoding project built around a native Rust implementation of an AAC-LC encoder derived from the Fraunhofer FDK AAC codebase. It combines the reusable **`ferrite-aac`** encoder library with **`aac-convert`**, a command-line application for converting FLAC music libraries to AAC in M4A or ADTS format.

The project is designed as a complete encoding pipeline: from PCM input and AAC-LC encoding through metadata, cover-art handling, loudness analysis, and safe single-file or parallel batch conversion.

> **Current interface:** Ferrite is used through its command-line application, its Rust library, and the macOS-first desktop GUI in [`gui/`](gui/README.md), released with Ferrite 2.1.0. The GUI app bundle is not yet signed, and Windows/Linux packaging is untested.

## What Ferrite provides

### AAC-LC encoder

The `ferrite-aac` Rust library provides the AAC-LC encoding engine:

- VBR-1 through VBR-7 encoding profiles, with VBR-6 as the default (VBR-7 is an opt-in top tier).
- Multichannel encoding: 1–8 interleaved channels — mono, stereo, 3.0, 4.0, 5.0, 5.1, 6.1, and 7.1 — at 44.1 kHz and 48 kHz, with ADTS output for channel configurations 1–7 and Raw access units (paired with `audio_specific_config()`) for every layout including 6.1. Multichannel support covers the `ferrite-aac` library and the `aac-convert` converter library/CLI (M4A for all 8 layouts including 6.1, ADTS for configurations 1–7; >2-channel output is audio-only). The desktop GUI remains mono/stereo.
- Streaming PCM input and ADTS or Raw access-unit output through a native Rust API.
- Caller-owned reusable output buffers (`Encoder::push_into`/`flush_into`, or the bundled `AdtsBuffer`) for allocation-sensitive streaming and muxing loops; byte-identical to `push`/`flush`, with no per-frame output allocation in steady state.
- No FFI layer and no production dependency on the upstream C/C++ encoder.
- Reusable as a library by other Rust applications.

See [encoder integration](rust/docs/encoder-integration.md) and the [VBR profile reference](rust/docs/vbr-profiles.md).

### Audio conversion application

`aac-convert` is the user-facing conversion application built on the Ferrite encoder. It converts FLAC files or directory trees to audio-only M4A or ADTS AAC.

Highlights:

- Single-file and recursive directory-batch conversion.
- 1–8 channel inputs (mono, stereo, 3.0, 4.0, 5.0, 5.1, 6.1, 7.1) selected by channel count; M4A for all layouts including 6.1, ADTS for channel configurations 1–7 (6.1 + ADTS fails with actionable `UnsupportedChannelsForFormat` guidance toward M4A).
- Multichannel (>2 channel) output is deliberately audio-only (no loudness/ReplayGain, metadata tags, cover art or gapless signalling; only `©too` encoder identity remains, with a per-file notice); mono/stereo behavior and output bytes are unchanged.
- Parallel processing with a configurable worker limit.
- Live preparation and encoding progress, including album loudness analysis and artwork discovery.
- M4A metadata mapping from FLAC Vorbis comments, preserving repeated text values, with native atoms for lyrics, grouping, copyright, the compilation flag, BPM and sort orders, and a freeform atom for every other text tag.
- Embedded and external album artwork, reusing existing album-folder artwork where available.
- ReplayGain 2.0 and Apple `iTunNORM` loudness metadata.
- Gapless playback signalling through Apple `iTunSMPB` and standard M4A `edts`/`elst` edit lists.
- Safe reruns with `--skip-existing`; existing outputs are never overwritten.
- Dry-run planning, deterministic output mapping, and machine-readable per-file results.

The conversion pipeline is implemented in Rust. FFmpeg is not required to build or run it.

See the [Ferrite user manual](rust/docs/user-manual.md) for installation and usage, and the [aac-convert reference](rust/convert/README.md) for the full CLI and metadata behavior.

## Supported format and encoder scope

| Area | Current support |
|---|---|
| Codec | AAC-LC |
| Profiles | VBR-1 through VBR-7 (VBR-6 default; VBR-7 opt-in top tier), plus CBR target bitrate (`--bitrate`) |
| Psychoacoustic engine | FPE (floating-point, default) and Q31 (fixed-point, selectable numerical reference) |
| Sample rates | 44.1 kHz and 48 kHz (encoder); the converter additionally accepts Hi-Res input rates only with `--resample` |
| Channels | `ferrite-aac` library and `aac-convert` converter library/CLI: 1–8 interleaved (mono, stereo, 3.0, 4.0, 5.0, 5.1, 6.1, 7.1; layout selected by channel count, canonical WAV channel order; >2-channel converter output is audio-only and 6.1 is M4A-only). Desktop GUI: mono and stereo only |
| PCM input | 16-bit signed PCM |
| Conversion input | FLAC, WAV, AIFF, or ALAC-in-M4A file or directory tree; 1–8 channels; 16-bit used as-is, 24-bit integer / 32-bit integer / 32-bit float reduced to 16-bit (deterministic TPDF dither by default; `--dither none` truncates) with a per-file warning |
| Output transports | Library: ADTS AAC for channel configurations 1–7 (optionally CRC-protected via `EncoderConfig::with_adts_crc`) and Raw access units for all layouts including Raw-only 6.1. Converter: audio-only M4A for all 8 layouts (Raw transport + 2-byte ASC, no `chan` box) and ADTS for channel configurations 1–7 only |
| Resampling | None in the encoder; the converter offers `--resample off\|auto\|44100\|48000` (default `auto`, engaging only above 48 kHz so no previously succeeding conversion changes) |

The encoder does not resample, downmix, upmix, or perform user-defined channel remapping: the `ferrite-aac` library accepts 1–8 channels at 44.1/48 kHz in canonical WAV channel order (the fixed FDK `mapCfg` WAV→coder order is applied internally). The `aac-convert` converter library and CLI accept 1–8 channels as well (layout selected by channel count; channels passed through unchanged — see the converter docs for the FLAC 4-channel/7-channel and noncanonical WAV-mask caveats). Multichannel (>2 channel) conversion is deliberately audio-only: loudness/ReplayGain, source/user metadata tags, cover art, gapless signalling and album preparation are omitted, with only `©too` encoder identity remaining in M4A `ilst` and a per-file notice; 6.1 requires M4A because ADTS supports channel configurations 1–7 only. Mono/stereo converter behavior and output bytes are unchanged. The desktop GUI remains mono/stereo. Neither the encoder nor the converter downmixes; `aac-convert` rejects bit depths other than 16/24/32 and — with `--resample off` — sample rates other than 44.1/48 kHz (the default `auto` resamples rates above 48 kHz instead). The encoder uses 1024-sample AAC frames and has an encoder delay of 1600 samples.

VBR-1 through VBR-5 follow the upstream FDK profile parameter plane; VBR-6 and VBR-7 are additional Ferrite profiles (VBR-7: VBR-6 settings with quality factor 0.035, tuned to ~256 kbit/s music average). See the [profile documentation](rust/docs/vbr-profiles.md) for the authoritative settings and distinctions.

The encoder's floating-point psychoacoustic engine (FPE) is the production default since the owner's OD-12 promotion decision of 2 December 2026; the Q31 fixed-point engine remains fully selectable as the numerical reference with `--engine q31`. The FPE arm's former Phase 3 models were **removed entirely on
18 December 2026** (owner direction, on SQAM matrix evidence:
ATH-only at VBR-5 spent 51.5% fewer bits while scoring worse on
16/16 tracks on both metrics, and tonality showed no measurable
effect). They had been off by default since OD-42, so removing the
opt-in flags and library builders changes no default output; Q31 is
unchanged. Every M4A file records the encoder in
`Ferrite <version> (<engine>)` — for example `Ferrite 2.1.0 (FPE)` or
`Ferrite 2.1.0 (Q31)` — in its `©too` atom; ADTS has no metadata
container. See [default engine](rust/docs/default-engine.md) for the
promotion record, the authority, and the post-M6 listening
confirmation deferred under the pre-registered OD-11 protocol.

### Supported platforms

Validated on macOS (ARM64) and Linux (x86_64, via CI). Other platforms, including Windows, are expected to build from source but are not validated.

The `ferrite-aac` library target also compiles for `wasm32-unknown-unknown`
(compile-checked in CI only — no wasm runtime test is run, and encoding
currently overflows a 128 KiB thread stack on arm64 macOS and x86-64); the
`aac-convert` application crate is not a wasm target.
Neither crate currently defines Cargo features, so default and
`--no-default-features` builds have identical public surface. The encoder
API offers VBR-1 through VBR-7 plus CBR target-bitrate mode
(`BitrateMode::Cbr(u32)`, `--bitrate <kbps>` in the converter); there is
no ABR mode.

## Get started

Ferrite ships as source. Released versions of both crates are published to
crates.io; you need Rust and Cargo **1.99.1** — the toolchain declared by
the workspace (`rust-version`) and pinned in `rust-toolchain.toml` (used by CI and
local rustup). The MSRV policy tracks the
current stable toolchain and may rise on minor releases; it is not a
long-term minimum-version guarantee.

Install the converter from crates.io:

```sh
cargo install aac-convert
```

Or use the encoder library directly in another Rust project:

```toml
[dependencies]
ferrite-aac = "2.1.0"
```

Building from a repository checkout gives the same result and is what CI
exercises. Clone the repository and build the converter:

```sh
git clone https://github.com/whepper/ferrite.git
cd ferrite/rust
cargo build --locked --release -p aac-convert
```

The executable is created at `target/release/aac-convert`.

Check the version and available options:

```sh
./target/release/aac-convert --version
./target/release/aac-convert --help
```

### Convert a track

```sh
./target/release/aac-convert "track.flac" "track.m4a"
```

M4A is selected by the `.m4a` extension. To write an ADTS AAC stream:

```sh
./target/release/aac-convert --format adts "track.flac" "track.aac"
```

### Convert a music library

```sh
./target/release/aac-convert "music/" "converted/"
```

Directory mode recursively discovers FLAC files and mirrors their directory structure in the output directory. M4A is the default batch format.

Useful options:

```sh
# Select an encoder profile
aac-convert --vbr 5 "track.flac" "track.m4a"

# Select the Q31 fixed-point engine (FPE is the default)
aac-convert --engine q31 "track.flac" "track.m4a"

# The former Phase 3 model flags were removed in 2026-12-18; the
# default output above is the only FPE behaviour.

# Limit parallel workers
aac-convert --jobs 4 "music/" "converted/"

# Preview the conversion plan without writing output
aac-convert --dry-run "music/" "converted/"

# Safely resume a partially completed batch
aac-convert --skip-existing "music/" "converted/"

# Extract album artwork alongside the converted tracks
aac-convert --cover-art external "music/" "converted/"
```

See `aac-convert --help` and the [user manual](rust/docs/user-manual.md) for all options and behavior.

## Perceptual quality

Current measured evidence is the 2026-12-18 SQAM validation matrix: median actual
bitrate, ViSQOL v3 MOS-LQO and Zimtohrli MOS over 16 local 44.1 kHz stereo excerpts
for the shipped-default FPE VBR ladder (VBR-6 is the default; VBR-7 is the opt-in top
tier tuned to quality factor 0.035). The encodes were measured at shipped defaults
(both perceptual models off) with `aac-convert` 1.3.0 at `d1c99c3`; after the
2026-12-18 removal of ATH/tonality, that default **VBR** arithmetic is identical
to 2.0.0, 2.0.1, 2.0.2 and 2.0.3 (FPE CBR bytes intentionally changed in 2.0.1).

| Profile | Median bitrate (kbps) | ViSQOL v3 MOS-LQO | Zimtohrli MOS |
|---|---:|---:|---:|
| VBR-1 | 87.417 | 4.6237 | 4.8175 |
| VBR-2 | 94.854 | 4.6409 | 4.8501 |
| VBR-3 | 98.096 | 4.6552 | 4.8747 |
| VBR-4 | 109.055 | 4.6682 | 4.9033 |
| VBR-5 | 174.681 | 4.7027 | 4.9758 |
| VBR-6 | 177.969 | 4.7049 | 4.9766 |
| VBR-7 | 219.476 | 4.7082 | 4.9900 |

- **Scope limits:** report-only objective measurement on 16 held-out copyrighted SQAM
  excerpts that are local and not distributed in this repository; 44.1 kHz stereo
  only; no listening test; and no Q31, Opus or Apple AAC matched-rate comparison has
  been measured at current HEAD. ViSQOL v3 audio mode (conformance 300; perfectly
  reconstructed scale ceiling 4.7321) mixes stereo to mono. Zimtohrli MOS is a
  separate scale, so absolute scores are not comparable across the two metrics.
- **Reference:** methods, per-metric caveats and full provenance are in the
  [SQAM validation matrix summary](docs/evidence/sqam-matrix-2026-12-18/SUMMARY.md).

The earlier four-fixture 48 kHz ViSQOL v3 sweep (2026-12-10, `aac-convert` 0.9.0)
was measured with the former `FPE+tonality=1+ath@96` default (tonality and ATH
models enabled) — before VBR-7 tuning (q=0.035), before the 2026-12-18 removal of
ATH/tonality and before the CBR rework.
Those scores are retained only as historical benchmark evidence in
[the VBR ViSQOL benchmark](rust/docs/benchmarks/visqol-vbr-sweep.md) and are not
current encoder output.

## Build and test

Run the following commands from the `rust/` Cargo workspace root:

```sh
cargo build --locked -p aac-convert
cargo test --locked -p aac-convert
cargo build --locked -p ferrite-aac
```

For the full self-contained contributor suite, use the copy-paste procedure
in the [validation lanes document](docs/validation-lanes.md). A plain
`cargo test --locked -p ferrite-aac --lib` passes on a fresh checkout:
the external C-oracle/decoder tests are `#[ignore]`d in source (each
naming its required env var/dir and lane). CI instead runs
`.github/scripts/run-self-contained-lib-tests.sh`, the same suite minus
the six monitor-only `r21b_p0b` tests that the baseline monitor runs
individually. That document also describes the oracle-backed reference-validation lane
(pinned FDK AAC reference, `rust/tools/run-reference-validation.sh`) for
maintainers.

CI runs the default and no-default-feature configurations, the encoder
library suite, integration tests, documentation tests, package validation,
converter tests, independent FFmpeg and decoder-backed validation jobs, and
an arm64 macOS reference-platform job that enforces the platform-specific
exact-output hash pins. The `quality-invariants` CI job (`.github/scripts/quality-invariants.sh`; canonical
description in [validation lanes §7](docs/validation-lanes.md)) blocks on decode, length, and determinism invariants and reports the bitrate ladder. Formatting and Clippy are deliberately
informational, non-gating jobs: the repository has known pre-existing
formatting and lint drift, so `cargo fmt --all -- --check` is not a
required contributor command and is not part of the procedure above.

The desktop GUI is built separately from the `gui/` directory. It uses Tauri, so its build needs Node.js and the Tauri CLI (installed as a local npm dev dependency); the normal Rust workspace does not build it:

```sh
cd gui
npm ci
npm run tauri dev
```

See [`gui/README.md`](gui/README.md) for build, test, default-parity, and scope notes.

See [CI configuration](.github/workflows/ci.yml), the
[validation lanes](docs/validation-lanes.md), and
[workspace documentation](rust/README.md).

## Architecture and relationship to FDK AAC

Ferrite is a **float-native Rust port derived from FDK AAC**, not a 1:1 or bit-exact translation. Encoder control logic, tables, and design concepts are ported and attributed in the relevant source files. DSP is re-implemented in floating point, while the Rust architecture, state representation, streaming interface, and error model are native to this project.

The upstream Fraunhofer FDK AAC C/C++ implementation is **not part of the current source tree** or production Cargo workspace. The historical upstream source import remains in Ferrite's Git history, which is publicly accessible. A separate private reference repository, pinned by revision in `docs/reference/fdk-aac-reference-revision.txt`, remains the source used for ongoing pinned reference validation. The private reference checkout is used solely as a reference oracle; it is not compiled, linked, or executed by production Rust builds.

There is no official affiliation with or endorsement by Fraunhofer.

## Production and reference tooling

- **Production:** the Cargo workspace under `rust/`. Its production dependency closure is Rust; the default build does not require FFmpeg, `rsgain`, or a C compiler.
- **Reference and research tooling:** `tools/enc-oracle/` and selected scripts under `rust/tools/` support offline comparisons and validation against the pinned reference checkout. These workflows are separate from normal builds and are manual-only unless explicitly described otherwise.
- **Independent inspection:** FFmpeg/ffprobe may be useful for examining generated files, but they are not runtime requirements of Ferrite.

## Current limitations and future work

The encoder and converter have a deliberately bounded initial scope:

- AAC-LC only; no HE-AAC, HE-AAC v2, AAC-ELD, or other object types.
- 1–8 channels (mono through 7.1) at 44.1/48 kHz in the `ferrite-aac` library and the `aac-convert` converter library/CLI; the desktop GUI remains mono/stereo. Multichannel converter output is audio-only (no loudness/ReplayGain, metadata tags, cover art, gapless signalling or album preparation; only `©too` identity and a per-file notice), and 6.1 is M4A-only (ADTS supports configurations 1–7). No downmix, upmix or channel remapping in either. Channel order is canonical WAV order selected by channel count. The converter resamples Hi-Res input to 44.1/48 kHz under the default `--resample auto` (or an explicit `44100`/`48000` target); `--resample off` rejects other rates.
- 16-bit PCM at the encoder API; converter input wider than 16 bits (24-bit integer, 32-bit integer/float) is reduced to 16-bit, TPDF-dithered by default.
- No metadata-only retagging mode.
- ReplayGain peaks are true peaks (4×-oversampled inter-sample peaks at the
  encoder rate, measured on the post-resample signal when `--resample`
  applies) and clipping protection caps the predicted true peak at
  −1 dBTP, subject to the Easy-mode `+0.00 dB` floor. Decoded AAC peaks can
  still overshoot the source true peak slightly; the 1 dB headroom is
  meant to absorb that, but marginal clipping at the tagged gain remains
  possible on full-scale material. See the converter's loudness
  documentation.
- SIMD quantization acceleration ships on ARM64 (NEON) and x86-64 (AVX2) with
  runtime feature detection and a scalar fallback; AVX2 is correctness-validated
  only, with its end-to-end performance campaign still outstanding.
- A desktop GUI is released in [`gui/`](gui/README.md). It is macOS-first; the app bundle is not signed/notarized and Windows/Linux packages are unverified.

Perceptual equivalence claims are limited to the evidence documented in the project's quality and divergence reports. Ferrite does not claim bit-exact output equivalence with FDK AAC.

## Project documentation

Start with [`docs/README.md`](docs/README.md) for the maintained documentation index.

| Document | Purpose |
|---|---|
| [Ferrite user manual](rust/docs/user-manual.md) | Build, install, and use `aac-convert` |
| [Converter reference](rust/convert/README.md) | CLI options, conversion pipeline, metadata, artwork, and progress |
| [Desktop GUI](gui/README.md) | Build, options mapping, architecture, and known limits |
| [Encoder integration](rust/docs/encoder-integration.md) | Public Rust encoder API and integration guidance |
| [VBR profiles](rust/docs/vbr-profiles.md) | Authoritative VBR-1 through VBR-7 profile reference |
| [Encoder migration specification](docs/aac-enc-migration-spec.md) | Porting goals and float-native design |
| [Encoder API contract](docs/aac-enc-m6-api-contract.md) | Public encoder contract |
| [Provenance inventory](docs/aac-enc-provenance-inventory.md) | Technical source-comparison and attribution evidence |
| [Loudness design](docs/aac-convert-l2-loudness-integration-design.md) | Loudness analysis and tagging design |
| [Documentation index](docs/README.md) | Maintained documents and historical evidence |

## Licensing and patent notice

Ferrite-derived encoder sources retain the applicable FDK AAC license notices. The project identifies itself as a **“Third-Party Modified Version of the Fraunhofer FDK AAC Codec Library for Android.”** Modifications and Rust implementation are copyright © 2025–2026 Jeroen Steenvoorde. Ferrite is not affiliated with or endorsed by Fraunhofer.

The FDK-AAC license requires preservation of license text and prominent modified-version notices. The license grants **no patent license**. Any patent authorization required for AAC encoding or decoding must be assessed separately before use or distribution.

The repository includes the applicable license and notice materials. Review the root `NOTICE`, `rust/NOTICE`, `rust/LICENSE-FDK-AAC`, `rust/THIRD-PARTY-NOTICES.md`, `rust/convert/LICENSE-MIT`, `rust/convert/LICENSE-APACHE`, `rust/convert/THIRD-PARTY-NOTICES.md`, and (for the desktop GUI) `gui/THIRD-PARTY-NOTICES.md` before redistributing source or binaries. This documentation is not legal advice, and no legal or patent clearance is claimed.

---

**Ferrite is a native Rust AAC-LC encoder and conversion application.** The CLI and the desktop GUI are the released application interfaces; the encoder library is the foundation for integrations, and the GUI builds on the same converting and settings paths.
