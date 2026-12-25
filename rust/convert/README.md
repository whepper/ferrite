# aac-convert — FLAC, WAV, AIFF, or ALAC to AAC (M4A or ADTS), single file or directory batch

`aac-convert` is a separate application crate around the existing `ferrite-aac` encoder.
It converts FLAC, WAV, AIFF, and ALAC-in-M4A files (44.1 kHz or 48 kHz, 1–8 channels:
mono, stereo, 3.0, 4.0, 5.0, 5.1, 6.1, 7.1; higher sample rates on request, see
[Hi-Res resampling](#hi-res-resampling---resample)) to AAC-LC;
16-bit input is used as-is, and 24-bit integer, 32-bit integer, and 32-bit float
input is reduced to 16-bit PCM with deterministic TPDF dither under a per-file
warning:

- **M4A** — audio-only MP4 container, the intended user-facing output.
- **ADTS** — engineering/test output, retained for encoder validation.

The native Rust encoder runs in VBR ADTS mode by default (VBR-6; select
VBR-1 through VBR-7 with `--vbr`), or in constrained CBR target-bitrate
mode with `--bitrate <kbps>` (mutually exclusive with `--vbr`). For M4A, each
frame's validated raw access-unit payload (`AdtsFrame::raw_payload`) and the
configuration's AudioSpecificConfig (`EncoderConfig::audio_specific_config`)
are handed to the muxer. The encoded audio is identical for both containers.
See the [VBR profiles reference](https://github.com/whepper/ferrite/blob/main/rust/docs/vbr-profiles.md) for the authoritative
profile reference.

The application-facing contract (input precision, metadata, errors, atomic
publication, gapless signaling) is documented in the
[aac-convert integration contract](https://github.com/whepper/ferrite/blob/main/rust/docs/aac-convert-integration-contract.md).

For an end-user walkthrough covering installation, single-file conversion,
batch jobs, metadata, safe reruns, exit codes and troubleshooting, see the
[Ferrite User Manual](https://github.com/whepper/ferrite/blob/main/rust/docs/user-manual.md).

## Supported input

- FLAC (`.flac`), WAV (`.wav`), AIFF (`.aiff`, `.aif`), and ALAC in an
  MP4 container (`.m4a`, `.alac`) files: one file, or a directory tree of
  files (batch mode). MP4 files are admitted only when their audio track
  is ALAC; an AAC `.m4a` input is rejected (`UnsupportedInput`), never
  decoded.
- 44.1 kHz or 48 kHz, or a higher rate (88.2, 96, 176.4, 192 kHz, ...) when
  `--resample` is set (see [Hi-Res resampling](#hi-res-resampling---resample)).
- 1–8 channels: mono (1), stereo (2), 3.0 (3), 4.0 (4), 5.0 (5), 5.1 (6),
  6.1 (7), 7.1 (8). The layout is selected **by channel count only**; 0
  channels and 9+ channels fail typed with `UnsupportedChannels`. Input
  channels are interpreted in canonical WAV channel order and passed through
  unchanged (no remapping or mask validation); see
  [Multichannel](#multichannel-38-channels-audio-only).
- 16-bit integer samples (used as-is), or 24-bit integer, 32-bit integer, or
  32-bit IEEE float samples (reduced to 16-bit PCM with a warning; see below).

Sources wider than 16 bits are accepted with an explicit per-file warning and
reduced to the encoder's `i16` interface before AAC encoding. The default
reduction adds deterministic triangular-PDF (TPDF) dither, so the quantization
error is decorrelated from the signal instead of correlated with it; exact-zero
samples stay `0` (no dither noise is added) while the generator still advances
so nonzero samples keep their sequence; `--dither none` restores the
pre-dither truncation. The reduction is described under
[16-bit reduction](#16-bit-reduction-of-24-bit-and-32-bit-input). Sample rates,
channel counts, and other bit depths — 8-bit integer, 64-bit float, and
exotic widths — are rejected with `UnsupportedBitDepth`. Downmixing is out of
scope. Sample-rate conversion defaults to `auto`, which engages only
above 48 kHz: rates above 48 kHz are resampled to 44.1/48 kHz, while
44.1/48 kHz input passes through untouched (byte-identical to the
pre-resampling converter). `--resample off` restores the historical
rejection of any rate other than 44.1/48 kHz.

Out-of-range float samples are clamped to full scale (`[-1.0, 1.0]`), and
non-finite values (NaN, ±Inf) resolve to silence (`0.0`), so a malformed
float stream can never wrap into a full-scale artefact. Clamping is not
silent: each converted file with clamped samples emits one warning naming
the clamped sample count and the maximum overshoot in dB (see
[16-bit reduction](#16-bit-reduction-of-24-bit-and-32-bit-input)).

Integrity verification uses the FLAC StreamInfo MD5 when one is present. A
present-but-mismatched checksum fails the conversion without publishing output.
FLAC permits an absent or zero MD5; such files are accepted after successful
decoding, and the application does not claim that their audio checksum was
verified. WAV and AIFF carry no equivalent whole-stream checksum, so no
integrity verification is claimed for them.

### Multichannel (3–8 channels; audio-only)

Multichannel conversion targets **HandBrake/video-pipeline use cases**, not
music-library conversion. There is no MKV/video muxing, HandBrake integration,
upmix/downmix, arbitrary channel remapping, layout selector, or new sample
rate/bit depth.

| Layout | Channels | Channel config | ADTS output | M4A output |
|---|---:|---:|---|---|
| mono | 1 | 1 | supported | supported |
| stereo | 2 | 2 | supported | supported |
| 3.0 | 3 | 3 | supported | supported |
| 4.0 | 4 | 4 | supported | supported |
| 5.0 | 5 | 5 | supported | supported |
| 5.1 | 6 | 6 | supported | supported |
| 6.1 | 7 | 11 | **rejected** (`UnsupportedChannelsForFormat`) | supported (M4A-only) |
| 7.1 | 8 | 7 | supported | supported |

- **M4A transport (all layouts, including 6.1).** The encoder is configured
  with Raw access units for every M4A output; M4A carries `mp4a.channelcount =
  channels` and the 2-byte AudioSpecificConfig in `esds` with the 4-bit channel
  configuration (for example 6.1 48 kHz `11 D8`, 6.1 44.1 kHz `12 58`, 7.1
  48 kHz `11 B8`). No `chan`/layout box is written; `mp4a.channelcount` plus
  the ASC is validated locally with CoreAudio and FFmpeg 9.1 (use
  `-strict strict` for spec-strict config-7 WAV order) and in CI with FFmpeg
  (see `docs/evidence/aac-convert-multichannel-implementation-2026-12-25.md`
  for the historical implementation evidence and
  `docs/evidence/mc7-element-instance-tag-remediation-2026-12-25.md` for
  the post-remediation local FFmpeg 9.1 validation).
- **ADTS (configs 1–7 only).** ADTS carries a 3-bit `channel_configuration`
  (7.1 is configuration 7 with 8 channels). 6.1 is configuration 11 and cannot
  be written as ADTS without a Program Config Element (out of scope):
  `--format adts` for a 7-channel input fails with
  `ConvertError::UnsupportedChannelsForFormat(7, OutputFormat::Adts)` before any
  temporary output or encoder is created, with the actionable message
  `6.1 (7 channels, channel configuration 11) cannot be written as ADTS; use
  M4A output (--format m4a)`. Batch runs report the stable category
  `UnsupportedChannelsForFormat`; batch dry-run uses the additive
  format-aware planner helper `probe_planned_input_for_format(path, format,
  resample)` and reports the same planned failure (the existing
  `probe_planned_input(path, resample)` and `PlannedInput` API for the GUI are
  preserved unchanged).
- **Channel-order contract.** Input channels are interpreted as the canonical
  WAV channel order for the layout selected by channel count (for example 5.1
  is FL, FR, FC, LFE, RL, RR; 6.1 is FL, FR, FC, LFE, RL, RR, RC; 7.1 is FL,
  FR, FC, LFE, RL, RR, SL, SR) and passed through unchanged; the encoder applies
  the fixed FDK `mapCfg` WAV→coder routing internally. The converter does not
  validate or remap masks. Caveats: FLAC 4-channel files use the quad order
  (FL, FR, RL, RR) rather than 4.0's WAV order; FLAC 7-channel (6.1) order
  differs from the encoder's 6.1 WAV order; noncanonical WAV extensible
  channel masks and AIFF layout metadata are interpreted by channel count
  only. No layout warning is emitted in this milestone.
- **Audio-only for more than two channels.** For >2-channel inputs the
  converter deliberately skips music-library extras:
  - no loudness analysis, no ReplayGain/`iTunNORM` atoms, no album loudness
    prepass for multichannel members, and no generic "analysis failed"
    warning;
  - no source/user metadata tags are read or written (no source/user `ilst`
    atoms);
  - no cover art embedding and no external cover-art extraction or album
    artwork preparation for multichannel members;
  - no gapless signalling (`iTunSMPB` and `edts`/`elst` omitted); M4A keeps
    fast-start layout, `mp4a.channelcount`, `esds` ASC, the 1024-sample frame
    timeline, and `mvhd`/`tkhd`/`mdhd` on the encoded media duration
    (`N * 1024`);
  - M4A `ilst` retains only the technical encoder identity `©too` =
    `Ferrite <version> (<engine>)`; ADTS carries no tags;
  - every multichannel file emits one intentional warning:
    `multichannel audio-only: loudness/ReplayGain, metadata tags, cover art,
    and gapless signalling are omitted for multichannel inputs`.
  Batch planning, dry-run, parallel workers, skip-existing, progress/verbose,
  atomic publication and stdio still work for multichannel files; mixed
  albums keep the full existing behavior for their mono/stereo members while
  multichannel members are excluded from album aggregation/preparation.
  Mono/stereo (1–2 channels) behavior, metadata, cover art, loudness, gapless
  signalling, album handling, and output bytes are unchanged (SHA-256 GOLDENS
  unchanged).

## Usage

```sh
# M4A by extension (default VBR-6)
cargo run -p aac-convert -- input.flac output.m4a

# ADTS by extension
cargo run -p aac-convert -- input.flac output.aac

# Explicit override (wins over the extension)
cargo run -p aac-convert -- --format m4a input.flac output.aac
cargo run -p aac-convert -- --format adts input.flac output.m4a

# Explicit VBR profile (default 6)
cargo run -p aac-convert -- --vbr 5 input.flac output.m4a
cargo run -p aac-convert -- --vbr 1 input.flac output.aac

# CBR target bitrate (total kbit/s, all channels; mutually exclusive with --vbr)
cargo run -p aac-convert -- --bitrate 128 input.flac output.m4a
cargo run -p aac-convert -- --bitrate=96k input.flac output.aac

# M4A without user metadata
cargo run -p aac-convert -- --no-tags input.flac output.m4a

# Write cover.jpg/cover.png beside the output instead of embedding it
cargo run -p aac-convert -- --cover-art external input.flac output.m4a

# Embed the artwork and also write the external file
cargo run -p aac-convert -- --cover-art both input.flac output.m4a

# 32-bit float or 24-bit input: TPDF dither by default, or legacy truncation
cargo run -p aac-convert -- --dither tpdf input-float.wav out.m4a
cargo run -p aac-convert -- --dither none input-24bit.flac legacy.aac

# Hi-Res input: resampling is on by default (auto); --resample off rejects it
cargo run -p aac-convert -- --resample auto input-96k.wav out.m4a
cargo run -p aac-convert -- --resample 44100 input-88k2.flac out-44k.m4a
cargo run -p aac-convert -- --resample=48000 input-44k.flac out-48k.m4a
```

`--format` accepts `m4a` or `adts`. Without it, `.m4a` and `.mp4` select M4A;
every other extension, including `.aac`, `.adts`, unknown extensions, and no
extension, keeps the historical ADTS default. M4A accepts all eight layouts
(including 6.1); ADTS accepts channel configurations 1–7 only and rejects
6.1 with `UnsupportedChannelsForFormat` before output creation. The success
message names the selected format and VBR profile:

```text
converted input.flac -> output.m4a (14 AAC frames, 1920 bytes, M4A, VBR-6, nominal 192000 bit/s, delivered 51429 bit/s, 20000 Hz bandwidth, encoder Ferrite 2.1.0 (FPE))
```

The summary reports both the nominal profile/reference rate and the delivered
bitrate computed from the produced file size over the encoded frame duration.

### Piping: stdin (`-`) and stdout (`-o -`)

Single-stream piping composes with every conversion flag (`--format`, `--vbr`,
`--bitrate`, `--engine`, `--dither`, `--resample`, `--no-tags`, cover art):

```sh
# stdin -> file (format probed from the stream bytes, no filename needed)
cat song.wav | aac-convert - -o song.aac
cat song.flac | aac-convert - -o song.m4a

# file -> stdout (ADTS by default)
aac-convert song.wav -o - > song.aac

# stdin -> stdout, and explicit M4A to stdout
cat song.wav | aac-convert - -o - > song.aac
aac-convert song.wav -o - --format m4a > song.m4a
```

- `-` as the input reads source audio from stdin; `-o -` (also `--output -`,
  or `-` as the positional output) writes encoded audio to stdout. `-o` and
  `--output` accept a separate value, an `=`-joined value, and the glued
  path-like `-o<path>` short form (for example `-oout.aac` or `-o/tmp/out`),
  and may replace the positional output in both single-file and batch mode
  (`aac-convert -o outdir indir/`). Unknown single-dash option-like tokens
  such as `-overwrite` are usage errors and never create a file. A literal
  file named `-` is reached as `./-`.
- **Format rules.** Input is probed from the stream bytes (WAV, FLAC, AIFF,
  and ALAC-in-M4A are supported), so a piped stream needs no extension.
  Without `--format`, stdout output defaults to ADTS — the natively streamable
  container — while file outputs keep the historical extension inference
  (`- -o out.m4a` still selects M4A). `--format m4a` with `-o -` writes a
  complete fast-start M4A container to stdout.
- **Stdout hygiene.** When stdout carries audio it carries *only* audio: the
  startup banner, warnings, cover-art reports, and the `converted ...` summary
  all go to stderr, and usage errors never write to stdout either. Piped bytes
  are byte-identical to the equivalent file-to-file conversion (the test suite
  pins this for ADTS and M4A).
- **Buffering.** stdin is buffered through a temporary file, and stdout output
  is rendered to a temporary file before being streamed out. The decoders,
  tag/loudness readers, and the M4A muxer's fast-start relocation all require
  a seekable source/destination, staging files provide it without holding the
  stream in memory, and a late decode failure never emits partial audio to
  stdout. Staging files live in a private directory under the system temp dir
  and are removed afterwards.
- **Rejections (exit 2, message on stderr).** Input `-` without an output;
  multiple inputs combined with `-o -`; directory/batch conversion to stdout;
  batch-only flags (`--recursive`, `--dry-run`, `--skip-existing`, `--jobs`,
  `--verbose`/`--quiet`) with `-`; and `--cover-art external`/`both` for M4A to
  stdout (there is no file beside stdout for `cover.jpg`; embedded and
  `--no-tags` still work). Empty or unrecognizable stdin fails as a conversion
  error (exit 1) naming `stdin`, with no output written.

`--vbr` accepts `1` through `7` (also `VBR-1`..`VBR-7`, `vbr1`..). Default is
`6`. VBR-1..VBR-5 are the upstream FDK AAC profiles; VBR-6 is the Ferrite
default (VBR-5 with 20 kHz bandwidth) and VBR-7 is an opt-in Ferrite top tier
(VBR-6 with quality factor 0.035 tuned to ~256 kbit/s music average,
spending substantially more bits than VBR-6). Invalid
values fail with exit 2.
See the [VBR profiles reference](https://github.com/whepper/ferrite/blob/main/rust/docs/vbr-profiles.md) for the full table.

`--bitrate <kbps>` selects constrained CBR mode at a total target bitrate
(`128`, `128k`, and `--bitrate=128` are all accepted; the success message
then reports `CBR <bps> bit/s` instead of a VBR profile). It is mutually
exclusive with `--vbr`: passing both is a usage error (exit 2). The
generic CLI range is 16..=1120 kbit/s, validated per file by the encoder
against the layout's effective channels: mono 16..=256 kbit/s; multichannel
16..=160 kbit/s per effective channel (stereo 32..=320, 5.1 80..=800, 6.1
96..=960, 7.1 112..=1120); an out-of-range per-file target fails that
conversion with the encoder's descriptive range error and publishes no
output. Delivered average
bitrate tracks the target within a few percent: the target includes the
56-bit ADTS header, so M4A audio payload runs the ~2.6 kbit/s header
rate below it, and a bounded bit reservoir lets quiet frames save bits
for loud ones — that bound is also the worst-case average-rate residue
on very short clips. On the FPE engine CBR uses a 6,144-bit/effective-
channel reservoir capped at the element-buffer bound (6,144 bits mono,
12,288 bits stereo) and spends spare frame budget on finer quantization
before fill padding; the Q31 engine keeps the baseline 1,024-bit/
effective-channel reservoir and fill-only padding.

`--engine` selects the psychoacoustic engine: `fpe` (the floating-point engine
and the production default since the OD-12 promotion, 2 December 2026) or
`q31` (the Q31 fixed-point engine, kept as the selectable numerical reference).
Both engines are production-supported and the flag also accepts `--engine=fpe`.
Invalid values fail with exit 2. See
[default engine](../docs/default-engine.md) for the promotion record and the
deferred listening-test limitation.

### 16-bit reduction of 24-bit and 32-bit input

The encoder's public PCM interface is `i16`, so input wider than 16 bits is
reduced before encoding. `--dither` selects the reduction policy (both values
also accept the `--dither=<value>` form); 16-bit input is never dithered, so
the flag has no effect on it.

| Flag | Effect |
|---|---|
| `--dither tpdf` | Triangular-PDF dither (the default). The noise is the difference of two uniform `[-0.5, 0.5)` draws per sample: a triangular distribution over `(-1, 1)` 16-bit LSB, zero mean, variance `1/6` LSB², flat spectrum (no noise shaping). The reduced sample is rounded to the 16-bit grid after the noise is added. Exact-zero input samples (`+0.0`/`-0.0`) output `0` without dither noise; the generator still advances once per sample, so nonzero samples keep the identical sequence and output. |
| `--dither none` | Plain truncation to the 16-bit grid (arithmetic floor), with no dither. This is the pre-dither reduction of earlier releases, kept for debugging and legacy parity. |

Determinism is a contract, not a side effect:

- The generator is a self-contained `splitmix64` (no new dependency) seeded
  with a fixed per-track constant, so converting the same file twice produces
  byte-identical ADTS or M4A output.
- The seed does not depend on the input path, so the output bytes do not depend
  on where the file lives or on batch worker order.
- The generator advances once per sample in stream order, never per packet, so
  the same audio yields the same PCM regardless of container (FLAC, WAV, AIFF,
  or ALAC) or decoder block size. Exact-zero samples advance the generator the
  same way but emit `0`, so nonzero samples keep their pre-change dither values
  and output; 24-bit exact digital silence therefore encodes at the 16-bit
  silence rate (4.90 kbit/s mono 48 kHz VBR-6) and decodes to digital zero.
- `--dither none` reproduces the previous truncation exactly: the 32-bit
  fixtures carry the same PCM as `stereo-48k-16.flac`, and converting them with
  `--dither none` gives byte-identical output to the 16-bit source.

Both policies emit one per-file notice naming the source width and the policy
actually used, for ADTS and M4A alike, and `--no-tags` does not suppress it.
Hot float input beyond full scale is clamped by the reduction; exactly one
further per-file warning then reports how many samples were clamped and the
maximum overshoot in dB (for example `input clipping: 96000 sample(s)
exceeded full scale (0 dBFS) and were clamped to full scale (maximum
overshoot +2.80 dB)`). The accounting never changes encoded bytes.
Loudness analysis always uses the undithered reduction, so `--dither` never
changes `iTunNORM` or ReplayGain values.

### Hi-Res resampling (`--resample`)

`--resample` is the sample-rate policy for sources above the encoder's
44.1/48 kHz envelope (both the separate and the `--resample=<value>` forms are
accepted):

| Value | Effect |
|---|---|
| `off` | Never resample: any rate other than 44.1/48 kHz fails with `UnsupportedSampleRate`. Output is byte-identical to previous releases. |
| `auto` | **Default.** Keep 44.1/48 kHz untouched; map 88.2/176.4 kHz to 44.1 kHz and every other rate above 48 kHz (96, 192 kHz, …) to 48 kHz. Rates below 44.1 kHz are rejected under `auto` — pass an explicit `44100`/`48000` to upsample those. Because `auto` engages only above 48 kHz — rates `off` rejected outright — no previously succeeding conversion changes a byte. |
| `48000` | Resample anything not already at 48 kHz to 48 kHz. |
| `44100` | Resample anything not already at 44.1 kHz to 44.1 kHz. |

Any other value (including `96000`) fails with exit 2; the encoder writes only
44.1 or 48 kHz.

Resampling supports 1–8 channels (planar per-channel rubato buffers; channel
separation and exact length are tested for 3–8 channels). For >2 channels the
resample notice is followed by the multichannel audio-only notice.

The converter is a streaming windowed-sinc resampler (`rubato`, MIT: 256-tap
Blackman-Harris window, 0.95 relative cutoff, linear interpolation between 256
oversampled sinc points). Fixed properties, not implementation details:

- **Zero-touch invariant.** Nothing is resampled when the source is already at
  the target rate — under `off`, and under `auto`/`48000` on a 44.1/48 kHz
  source. Those conversions run exactly the pre-resampling pipeline and stay
  byte-identical (`tests/resample.rs` pins SHA-256 goldens; the ADTS goldens
  are recorded from the pre-resampling converter, and the M4A goldens were
  re-recorded for the 2026-12-16 edit-list output).
- **Exact length.** The resampled stream is exactly
  `round(source_frames × target_rate / source_rate)` frames: the last
  resampler chunk is held back while streaming, the filter history is drained
  with silence at end of stream, and the emitted count is clamped to the exact
  length. No end-of-track audio is truncated, and the encoder delay plus the
  `iTunSMPB` `source_frames` field, the `edts`/`elst` presentation duration,
  and the M4A `mdhd` timescale all describe the **target** rate and the
  resampled frame count.
- **Full source precision.** Resampled input is decoded as normalized `f64`
  straight from the source samples — never quantized to 16 bits at the source
  rate — and is reduced to the encoder's `i16` interface **once**, at the
  target rate, under the `--dither` policy. `--dither none` truncates there
  instead of dithering.
- **Time-aligned and deterministic.** The sinc resampler's start index
  compensates the filter delay, so no leading frames are dropped (an impulse at
  source frame *p* lands at output frame *p × ratio*); the same input always
  produces the same bytes, independent of decode block boundaries, file path,
  or batch worker order.
- **Per-file notice.** A resampled conversion emits one notice naming both
  rates, e.g. `96000 Hz → 48000 Hz (resampled)`, ahead of the precision notice
  for wide sources. `--no-tags` does not suppress it. Batch runs add
  `resample <value>` to the header line (batch mode only, and only when the
  policy differs from the default `auto`).

Loudness analysis measures the signal actually fed to the encoder: when a
resample target applies, the analysis stream runs through the same sinc
resampler (with the undithered reduction) and `ebur128` runs at the target
rate, so energy the anti-aliasing filter removes — for example an
ultrasonic tone in a 96 kHz source — is excluded from the tags exactly as
it is excluded from the encoded audio. The native 44.1/48 kHz path is
untouched. Only Hi-Res members of a mixed batch are resampled.

### Perceptual models removed in 2.0.0

The former Phase 3 perceptual models — per-band tonality and the ISO 226
absolute threshold of hearing (ATH) — and their CLI options (`--tonality`,
`--ath`, `--no-ath`, `--ath-lref`, and `--no-perceptual`) were removed
entirely in Ferrite 2.0.0 (owner decision, 18 December 2026, on the SQAM
matrix evidence: ATH-only at VBR-5 spent 51.5% fewer bits while scoring worse
on 16/16 tracks on both metrics, and tonality showed no measurable effect).
The models had been off by default since OD-42 (18 December 2026), so the
default FPE output is the both-off baseline; Q31 was already both-off. The
corresponding `ferrite-aac` configuration builders/getters and `aac-convert`
perceptual-settings types and validators were removed with them. The removed
CLI flags are rejected as unknown options (exit 2). Engine identification is
always the bare lane label: `Ferrite <version> (FPE)` or
`Ferrite <version> (Q31)`.

The historical decisions and measurements remain recorded in
[OD-38](../../docs/fpe/assessment/Phase2-OD38-library-perceptual-default-2026-12-16.md),
[OD-42](../../docs/fpe/assessment/ADR0006-OD42-perceptual-defaults-off-2026-12-18.md),
[ADR-0006](../../docs/fpe/adr/0006-fpe-perceptual-upgrades.md), and
`docs/fpe/STATUS.md`.

`--no-tags` omits user metadata from M4A output (see Metadata); it is accepted
for ADTS output as a no-op.

`--no-loudness` skips loudness analysis and writes no ReplayGain/iTunNORM
atoms while keeping all other tags (see Loudness); it is accepted for ADTS
output and with `--no-tags` as a no-op.

`--cover-art` accepts `embedded` (the default), `external`, or `both`:
`embedded` writes the selected image into the M4A `covr` atom, `external` does
not embed it and writes `cover.jpg` or `cover.png` beside the audio, and `both`
does both. External files are never overwritten. Cover-art modes have no effect
on ADTS output or when `--no-tags` is active; see Cover art.

`--jobs <N>` converts independent batch inputs using up to `N` worker threads.
`--jobs 1` disables parallel execution. The default is the number of available
logical CPUs and is reported in the batch header line. It is a batch-only
option: a single input file always converts sequentially, and `--jobs` with a
file input is a usage error. Worker count never changes result lines, summary
order, metadata, or output bytes; only completion order and wall-clock time
change. See `docs/aac-convert-m9.2-parallel-batch-design.md`.

`--resample` applies to single-file and batch runs alike, per file: a mixed
batch resamples only the members that are not already at the target rate, and
the batch header names the policy when it differs from the default `auto` (see
[Hi-Res resampling](#hi-res-resampling---resample)).

`--help`, `--version`, and `--` are supported. `--help` prints the
application name and version in its header. `--version` prints
`aac-convert <version>` to stdout, and normal execution prints the same
application/version banner to stderr (`--quiet` and `--dry-run` suppress it).
Stdout stays reserved for script-friendly conversion results. Both identities
use the Cargo package version (`CARGO_PKG_VERSION`) as their only source.
Exit codes: `0` success, `1` conversion failure, `2` command-line usage error.
Directory batch mode adds exit code `3` for fatal setup errors (see below).

## Batch conversion (directory input)

A directory input converts every discovered FLAC file into an output root,
mirroring the input structure. Independent files are processed by a bounded
worker pool (`--jobs`, default: available logical CPUs):

```sh
# Whole tree, M4A by default
cargo run -p aac-convert -- album/ /tmp/out/

# Explicit ADTS output
cargo run -p aac-convert -- --format adts album/ /tmp/adts-out/

# Top level only (no recursion)
cargo run -p aac-convert -- --format adts --no-recursive album/ /tmp/adts-out/

# Preview the plan without writing anything
cargo run -p aac-convert -- --dry-run album/ /tmp/out/

# Use eight workers (default: available logical CPUs; 1 is sequential)
cargo run -p aac-convert -- --jobs 8 album/ /tmp/out/

# Convert a mixed 44.1/48 kHz and Hi-Res tree, resampling only the Hi-Res files
cargo run -p aac-convert -- --resample auto album/ /tmp/out/

# Rerun a completed or partial batch, skipping finished files
cargo run -p aac-convert -- --skip-existing album/ /tmp/out/

# Preview what a rerun would convert or skip
cargo run -p aac-convert -- --skip-existing --dry-run album/ /tmp/out/

# Batch M4A output without user metadata
cargo run -p aac-convert -- --no-tags album/ /tmp/out/

# Extract each album's cover art as cover.jpg/cover.png beside the audio
cargo run -p aac-convert -- --cover-art external album/ /tmp/out/

# Embed and extract the same selected artwork
cargo run -p aac-convert -- --cover-art both album/ /tmp/out/
```

- **Mode dispatch.** A regular file input converts one file (behavior above);
  a directory input activates batch mode. The input's file type selects the
  mode, never the output's.
- **Traversal.** Recursive by default. `--no-recursive` converts only
  top-level files (nested supported files are then tallied as ignored); if both
  flags are given, the last one wins. Directory symlinks are never followed.
  Symlinks to regular supported files are converted at the link's path. Hidden
  files and directories are traversed like any other entry.
- **Discovery.** File names with a `.flac`, `.wav`, `.aiff`, `.aif`, `.m4a`,
  or `.alac` extension match case-insensitively (`.flac`, `.WAV`, `.AIF`, …).
  `.m4a`/`.alac` candidates are additionally codec-sniffed while planning:
  only ALAC audio tracks are admitted; a probed non-ALAC (e.g. AAC) track
  is tallied as ignored with reason `non-ALAC MP4, not converted`. An
  unprobeable `.m4a` is admitted and fails per-file on conversion, like a
  broken FLAC. All other entries — other extensions, extensionless
  files, FIFOs, sockets, devices — are tallied as ignored, never failures.
  Discovery and reporting order is deterministic: byte-sorted relative paths.
  `--verbose` appends the planner's reason when it can establish one:
  `ignore <path> (unsupported extension)`, `(not a regular file)`,
  `(excluded by --no-recursive)`, or `(symlinked dir, not followed)`.
- **Output mapping.** The input-relative directory structure is preserved,
  the source stem is kept byte-for-byte (including case), and the extension
  is replaced with lowercase `.m4a` (M4A, the batch default) or `.aac`
  (explicit `--format adts`). Batch mode never emits `.mp4` or `.adts`.
- **Preflight.** All destinations are mapped and checked before anything is
  converted. Two inputs mapping to the same destination — including ASCII
  case-fold collisions such as `A.flac`/`a.flac` and same-stem cross-format
  collisions such as `track.flac` + `track.wav` — abort the run with nothing
  converted. Identical input and output directories are refused. An output
  root inside the input tree is permitted: AAC `.m4a` outputs are
  codec-sniffed as non-ALAC at discovery and tallied as ignored, so they
  are never rediscovered as inputs on a rerun. `--dry-run` performs this planning and
  the destination-collision checks while creating no files or directories and
  decoding no audio. It also probes each input's header (still without
  decoding): a file that would be resampled is reported as
  `plan <in> -> <out> (<source> Hz → <target> Hz, resampled)`, and a file the
  conversion would reject (for example an unsupported sample rate under the
  selected policy) is reported as a failure in the plan — with the summary's
  failed count, and a non-zero exit — instead of failing mid-batch.
- **Existing outputs and safe reruns.** Existing destinations are never
  overwritten, truncated, or replaced. Without `--skip-existing` they are
  reported as failures (and tallied separately as `existing`), so rerunning a
  batch after fixing real errors exits non-zero until every file is converted.
  With `--skip-existing`, destinations that already exist are skipped instead:
  the source is not encoded, no temporary file is created, the destination
  is left byte-for-byte unchanged, and the file counts as `skipped` — neither
  a conversion nor a failure. Missing destinations convert normally. An
  album whose destinations all exist is not re-analyzed for loudness
  either, so rerunning a completed library is a fast no-op; a skipped track
  in a partly converted album may still be read once by the loudness
  pre-pass so album gains stay album-wide. A batch
  in which every file is skipped (and nothing fails) exits `0`. The flag never
  enables overwriting: a destination appearing after planning is still refused
  by the atomic publication, and surfaces as a skip (flag on) or a failure
  (flag off). Duplicate destination collisions remain fatal preflight errors
  either way. `--skip-existing` applies to directory batch mode only; with a
  single-file input it is a usage error. There are no overwrite or force
  options in this release.
- **Parallel workers.** `--jobs N` is one global limit reused by two
  barrier-separated stages: preparation (album artwork discovery and album
  loudness) completes before encoding starts, and each stage uses at most `N`
  workers, so at most `N` files are ever in flight. Each stage runs its work
  items on a private `rayon` thread pool built for that stage and dropped when
  it ends (never `rayon`'s global pool, so no threads exist at load time).
  Parallelism is file-level only: no frame, band, channel, or other
  intra-file work is parallelized, and no encoder state is shared. Every
  worker owns its decoder, encoder, metadata state, and temporary file.
  Loudness analysis parallelises across albums (members of one album remain
  sequential because they share ordered album state). Artwork discovery and
  embedded fallback reads are parallel across albums, but conflict resolution
  and external cover publication stay sequential after encoding. Dry runs
  start no workers. Report lines stay in plan order and each file's output
  bytes are identical at every `--jobs` value.
- **Progress and summary.** Batch progress is live on stderr and reports both
  preparation and encoding. M4A runs with tags print
  `Preparing <n> files across <m> albums`, then counters for loudness analysis
  (`Loudness analysis <done>/<total> <pct>%`) and per-album artwork discovery
  (`Artwork discovery <done>/<total> <pct>%`), followed by reused/extracted
  album tallies (`Artwork reused` counts albums with an existing image file;
  `Artwork extracted` counts albums whose embedded pictures were selected
  for external publication, not per-track embedding) and prepared, failed
  and skipped file counts. Encoding then
  reports its own live counter. On a terminal the status line updates in place
  and includes the current file or album plus an ETA once enough work has
  completed. Redirected output or a non-interactive terminal receives the same
  information as plain newline-delimited milestone lines (ten-percent steps and
  completion), never carriage-return updates, so logs stay readable and
  machine-friendly. `--verbose` adds one `encoding`/`done`/`skipped`/`failed`
  line per file. Errors and warnings always print, including under `--quiet`.
  The batch header reports the effective worker count. The final
  machine-readable result lines remain on stdout in plan
  order, regardless of completion order
  (`ok <in> -> <out> (<frames> frames, <bytes> bytes)`,
  `skip <in> -> <out> (exists)` with `--skip-existing`, or
  `fail <in>: <category>`), and failures add `error: <in>: <message>` on
  stderr. A final summary line is always printed:
  `summary: <converted> converted, <failed> failed, <existing> existing, <ignored> ignored (<elapsed>s)`
  (`dry-run: …` for dry runs). With `--skip-existing` the summary gains a
  trailing skipped count (`…, <ignored> ignored, <skipped> skipped (…)`).
  `--verbose` adds per-file audio detail,
  per-file `tags <in>: <n> mapped, <m> unmapped` lines,
  `unmapped <in>: <key>` lines, `freeform <in>: <name>` lines (see Metadata),
  and `ignore <path> (<reason>)` lines. `--quiet` suppresses live progress and
  per-file result lines, leaving the final summary on stdout; failures and
  warnings remain on stderr. Dry runs print the stdout plan only and emit no
  fake `encoding...` progress. The same preparation and encoding information is
  available to library callers as structured `ProgressEvent` values through
  `batch::execute_plan_with_options_and_events`; terminal rendering lives only
  in the CLI, so a future GUI can consume the event stream without duplicating
  conversion logic.
- **Failure detail.** Single-file failures use the same
  `error: <input>: <message>` form as batch failures; underlying I/O errors
  keep their cause in the message, not only in the `source()` chain. Encoder
  failures include the failing frame index, the underlying failure
  category/reason, and an explicit statement that the temporary output was
  discarded and no output file was published.
- **Exit codes.** `0`: at least one file converted (or a clean dry-run plan),
  zero failures — including a valid batch in which every file was skipped via
  `--skip-existing`. `1`: batch completed with one or more per-file failures
  (existing destinations count as failures unless `--skip-existing` skips
  them; skips never hide unrelated failures). `2`: CLI usage error. `3`:
  fatal setup — missing input, input that is neither file nor directory,
  unreadable input root, empty directory, no eligible FLAC files, duplicate
  destinations, or output-root creation failure.
- **Bounded memory.** Each worker streams one file at a time through the same
  per-file pipeline as single-file conversion (8,000-frame encoder pushes,
  streaming muxer). Peak batch memory scales with `--jobs` (one in-flight
  file per worker), not with the size of the library. Artwork follows the
  same bound: no per-album image bytes are retained in RAM. Existing-file
  albums retain only paths and formats; embedded fallback covers are spilled
  to a temp staging directory inside the output root (one file per album, up
  to the 16 MiB cover limit each, on disk) and reloaded on demand — one album
  at a time for sequential publication, one image per in-flight worker for
  embedding. The staging directory (`.aac-convert-artwork-*.tmp.d`) is
  removed on completion; abrupt termination can leave an orphan, which is
  never a valid output, never blocks reruns, and is safe to delete manually
  once no conversion is running. Remaining batch overhead is the sorted path
  list plus small per-album metadata and per-member warning strings.
- **Temporary files.** Each file converts through a hidden
  `.aac-convert-<pid>-<seq>.tmp` file in its destination directory, removed
  on ordinary error paths and atomically hard-linked to the destination on
  success. No partial output remains after an ordinary (returned) error.
  Abrupt termination — fatal signals, forced process kills, machine shutdown,
  or power loss — runs no cleanup, since there is no signal handler: it can
  leave an orphan temporary file behind. Orphans keep the recognizable
  `.aac-convert-*.tmp` prefix, are never valid outputs (discovery only
  collects `.flac` inputs; outputs are `.m4a`/`.aac`), never block or corrupt
  a later run, and are safe to delete manually once no conversion is running.
  They are deliberately never deleted automatically. Destination filesystems
  must support hard links (FAT/exFAT fail safely per file; there is no rename
  fallback).

## M4A structure and timing

The muxer writes one audio track in fast-start layout (`moov` before
`mdat`), optimized for progressive download and streaming: players can read
the container metadata without downloading the entire file first. (ADTS
output is a raw AAC stream with no container and no fast-start concept.)

- `ftyp`/`moov`/`mdat` with a single `trak` (`soun`), `mp4a` sample entry and
  `esds` descriptor carrying the two-byte AAC-LC AudioSpecificConfig
  (`11 90` for 48 kHz stereo, `12 08` for 44.1 kHz mono).
- Media timescale equals the sample rate; every sample has a duration of 1024.
  Sample sizes, offsets, `stts`, `stsz`, `stsc`, and `stco` are written from the
  actual encoded frames.
- `mdhd` duration is `frame_count * 1024` (the encoded media timeline; `stts`
  sums to the same value). Rewriting `mdhd` to the source duration would break
  FFmpeg's `iTunSMPB` tail trimming, so it stays on the encoded timeline.
  `mvhd` and `tkhd` durations are the trimmed source presentation duration in
  the movie timescale (`source_frames`, since the single-track movie timescale
  equals the media timescale), so container duration displays match the source
  audio.
- `trak.edts.elst` carries one standard ISO-BMFF edit entry:
  `segment_duration = source_frames` in the movie timescale, `media_time =
  1600` (skip the encoder delay), media rate 1.0. It is written whenever the
  stream has at least three encoded frames. Two-frame streams (source frames
  <= 448 for the 1600-sample delay and 1024-sample frame length) omit the edit
  list: FFmpeg 9.0.2's MOV edit-list indexer decodes two-frame edit lists as
  zero samples, so those streams keep `iTunSMPB`-only signalling. Their
  `mvhd`/`tkhd` presentation durations are still trimmed.
- `moov.udta.meta.ilst` carries Apple `iTunSMPB` gapless metadata with the
  encoder delay (1600), the tail padding, and the source-frame count, and
  `ftyp` uses the Apple-style `M4A` brands that CoreAudio requires before it
  honors that metadata.

For **multichannel (>2 channel) audio-only output**, the `ftyp`/`moov`/`mdat`
fast-start layout, `mp4a` sample entry (`channelcount = channels`), `esds`
2-byte ASC (4-bit configuration, including 11 for 6.1), 1024-sample frame
timeline, and `stco` offsets are written as above, but `iTunSMPB` and
`edts`/`elst` are omitted and `mvhd`/`tkhd`/`mdhd` all describe the encoded
media duration `N * 1024`. `moov.udta.meta.ilst` carries only `©too`. No
`chan` box is written. CoreAudio (local) and FFmpeg 9.1 (local, with
`-strict strict` for spec-strict config 7, and CI) decoders accept the
actual converter outputs for all eight layouts including 6.1; decoder
conventions and validation details are recorded in the implementation
evidence report and the MC.7 remediation evidence report
(`docs/evidence/mc7-element-instance-tag-remediation-2026-12-25.md`).

Decoders that honor the edit list (for streams of three or more frames) or
`iTunSMPB` therefore present exactly the source audio: no leading encoder
delay, no trailing padding. On the verified decode paths (FFmpeg 9.0.2, macOS
CoreAudio on macOS 27.0.1), FFmpeg honors both the edit list and `iTunSMPB`
(an edit-list-only probe is also exact for three or more frames), while
CoreAudio trims from `iTunSMPB` and ignores the edit list under the tested
brand set; with both present each outputs the exact source frame count.
FFmpeg 8.x trims the leading 1600-sample delay but still emits the tail
padding (for example 12,736 frames for the stereo fixture). When the edit
list is present, `ffprobe` reports the presentation duration
(`source_frames / sample_rate`) and `start_time=0.000000`.

Measured behavior on the committed fixtures (default output):

| Fixture | Frames | Presentation duration (`mvhd`/`tkhd`/`elst`) | Encoded media duration (`mdhd`) | FFmpeg decoded | CoreAudio decoded |
|---|---|---|---|---|---|
| stereo 48 kHz, 12,000 source frames | 14 | 0.250000 s (12,000 samples) | 0.298667 s (14,336 samples) | 12,000 samples | 12,000 samples |
| mono 44.1 kHz, 3,000 source frames | 5 | 0.068027 s (3,000 samples) | 0.116100 s (5,120 samples) | 3,000 samples | 3,000 samples |

Both containers decode successfully. They do **not** demonstrate universal
gapless playback: VLC 3.0.20 command-line transcoding skipped one whole frame
in earlier `iTunSMPB`-only probes, no GUI player playback (Apple Music,
QuickTime, Safari, VLC interface) has been verified, and the edit-list
behaviour of those players is unverified. The edit list is also omitted for
two-frame streams because of the FFmpeg 9.0.2 limitation above. Do not claim
universal gapless playback.

## Metadata

M4A output carries a standard `©too` (Tool) atom identifying the generating
encoder, plus the source tags: the core Vorbis-comment text tags, a set of
extended native atoms, and a freeform atom for every other text tag. For
multichannel (>2 channel) output, source/user metadata is not read or written
and only `©too` is present in `ilst`; `TagDiagnostics` reports zero mapped,
freeform and unmapped entries (plus the audio-only notice and any
resample/precision/clipping notices).

| Encoder metadata | M4A atom | Value |
|---|---|---|
| Application and engine identity | `©too` | `Ferrite <version> (<engine>)` |

`<version>` comes from Cargo package metadata (`CARGO_PKG_VERSION`); there is
no separately maintained version constant. `<engine>` is the lane the file was
actually encoded with — `FPE` or `Q31` — so the atom reads e.g.
`Ferrite 2.0.0 (FPE)` and never changes when the default does but the flag
does. The engine field is always the bare lane label; there is no model
suffix (the former Phase 3 perceptual models were removed in 2.0.0, see
above). This atom is technical output metadata, not a copy of source tags: it
is written for every M4A file, including with `--no-tags`, and no source
Vorbis comment is mapped to `©too`, so a source `encoder` or `tool` tag can
never overwrite or duplicate it. **ADTS has no metadata container and never
carries it**: for `--format adts` the identity appears only in the tool's
summary line.

The source Vorbis-comment mapping is:

| Vorbis key | M4A atom |
|---|---|
| `title` | `©nam` |
| `artist` | `©ART` |
| `album` | `©alb` |
| `tracknumber` | `trkn` (track number and total) |
| `discnumber` | `disk` (disc number and total) |
| `albumartist` | `aART` |
| `date`, then `year` | `©day` |
| `genre` | `©gen` |
| `composer` | `©wrt` |
| `comment`, `description` | `©cmt` (both keys share the atom) |
| `grouping` | `©grp` |
| `lyrics`, `unsyncedlyrics`, `lyrics-<language>` | `©lyr` |
| `copyright` | `cprt` |
| `compilation`, `tcmp` | `cpil` (written as `1` when true; `1`/`true`/`yes`, `0`/`false`/`no`) |
| `bpm` | `tmpo` (16-bit integer) |
| `titlesort`, `artistsort`, `albumartistsort`, `albumsort`, `composersort` | `sonm`, `soar`, `soaa`, `soal`, `soco` |
| any other text key | `----` freeform atom, mean `com.apple.iTunes` (see below) |

`description` is listed because it is what ffmpeg and `oggenc` write as the
comment of a FLAC/Vorbis file; both spellings are read. For the sort-order
keys, `-`, `_` and spaces between the words are ignored (`TITLE-SORT`,
`artist_sort` and `Artistsort` are the same key).

Rules (revised metadata policy):

- Keys match ASCII case-insensitively; values are trimmed; the stored value is
  the trimmed value. Empty or whitespace-only values are treated as absent.
- **Missing optional fields are silent.** None of the mapped text slots is
  required, so an untagged file, a missing `COMMENT`, or absent artwork
  produces no metadata warning. Warnings are reserved for malformed, invalid,
  unsupported, or genuinely lossy metadata.
- **Multiple values in one text atom.** Vorbis comments may repeat a key. For
  fields mapped to one M4A text atom (`©nam`, `©ART`, `©alb`, `aART`, `©day`,
  `©gen`, `©wrt`, `©cmt`, `©grp`, `cprt` and the sort-order atoms), distinct
  non-empty values are preserved in source
  order and joined with `; ` (semicolon and one space). Exact duplicate values
  are removed while retaining their first occurrence; empty values are
  ignored. Example: `ARTIST=Artist A` plus `ARTIST=Artist B` becomes
  `Artist A; Artist B`. This is a pragmatic, readable single-atom mapping, not
  a lossless representation of the original Vorbis comment list. Lyrics are
  the one exception: they are multi-line text, so distinct `lyrics` values
  (for example two languages) are separated by a blank line.
- `date` still wins over `year` for `©day`; the two keys are never joined with
  each other. Multiple values of the selected key follow the same `; ` rule,
  and the atom is stored verbatim (no reformatting).
- **Numeric fields are not joined.** `tracknumber`/`discnumber` map to numeric
  tuples; multiple distinct values keep the first and emit a warning because
  the numeric destination cannot represent the rest. They accept `N` or `N/M`
  (whitespace around `/` is tolerated); totals fall back to
  `tracktotal`/`totaltracks` and `disctotal`/`totaldiscs`, else `0` (unknown).
  Unparseable numbers skip the atom with a warning, never a failure. A
  multi-valued numeric total likewise keeps the first parseable value and
  warns. `bpm` follows the same rules (fractional values round to the nearest
  integer; an integer up to 65535; anything else skips `tmpo` with a warning),
  and so does `compilation`.
- Unsupported opaque values warn. If a recognized text key has both usable
  text and an opaque value, the text is kept and the opaque value warns.
- Text atoms use the M4A UTF-8 data type; `tmpo` and `cpil` use the integer
  data type with a 2-byte (`tmpo`) or 1-byte (`cpil`) big-endian value, the
  layout iTunes and mutagen write.
- **Freeform fallback.** Every text key that has no atom in the table above is
  written as a `----` freeform atom with the mean `com.apple.iTunes` (the
  layout mutagen, Picard, beets and FFmpeg read). The freeform name is the
  uppercased key (`ISRC`, `LABEL`, `BARCODE`, `CATALOGNUMBER`, `LANGUAGE` …),
  except for the MusicBrainz and friends family, which uses the spelling
  Picard and TagLib read: `MusicBrainz Track Id`, `MusicBrainz Album Id`,
  `MusicBrainz Artist Id`, `MusicBrainz Album Artist Id`,
  `MusicBrainz Release Track Id`, `MusicBrainz Release Group Id`,
  `MusicBrainz Disc Id`, `MusicBrainz Work Id`, `MusicBrainz TRM Id`,
  `MusicBrainz Album Status`, `MusicBrainz Album Release Country`,
  `MusicBrainz Album Type`, `Acoustid Id`, `Acoustid Fingerprint`,
  `MusicIP PUID`, and lowercase `initialkey`. Repeated values are kept, each
  in its own `data` box. A freeform value larger than 1 MiB is skipped with a
  warning, and the key is reported as not copied when it has no other value.
- **Keys that are never copied.** The output owns two names and never copies
  them from the source: `encoder` (every M4A carries the Ferrite `©too`
  identification) and `replaygain_track_gain`, `replaygain_track_peak`,
  `replaygain_album_gain`, `replaygain_album_peak`, `iTunNORM` and `iTunSMPB`
  (written only from the converter's own loudness analysis). Source loudness
  tags are therefore replaced by fresh values instead of being copied, which
  matters when the source was tagged against the old ReplayGain 1.0
  reference. They stay in the `unmapped` diagnostic, and under
  `--no-loudness` (when nothing replaces them) they are reported like any
  other key that is not copied.
- **Keys that cannot be copied are reported.** A key is left out only when it
  has no text form: binary values, a key that cannot name an atom (for
  example one that is not printable ASCII), or an oversized freeform value.
  Every mode that writes tags (single-file, batch, the GUI) then prints one
  `tags not copied: <keys> (<reason>)` warning per file, so a lost tag is
  never silent. `--verbose` in batch mode additionally lists
  `tags <in>: <n> mapped, <m> unmapped`, each `unmapped <in>: <key>` and each
  `freeform <in>: <name>`.
- The always-present `©too` encoder identification is generated
  independently and is never derived from a source tag.

**WAV and AIFF tag sources.** The same G0 atom set is filled from each
format's native metadata, with format-specific limits:

- **WAV:** the RIFF `LIST`/`INFO` chunk (`INAM`→title, `IART`→artist,
  `IPRD`→album, `IPRT`/`ITRK`→tracknumber, `ICRD`→date, `IGNR`→genre,
  `IMUS`→composer, `ICMT`→comment, `ICOP`→copyright; `ISFT` is the encoder
  string and is never copied, like FLAC's `encoder`). Any other `INFO`
  id becomes a freeform atom named after the id. Symphonia 0.6.1's WAV reader
  parses INFO but does not expose it through its metadata log, so
  `aac-convert` reads `LIST`/`INFO` directly with a bounded reader. An ID3
  chunk inside a WAV file is not read. WAV has no standard embedded-picture
  source in this release; external album artwork discovery still applies.
- **AIFF:** native chunks `NAME`→title and `ANNO`→comment enter the core
  set; `(c) ` (copyright) maps to `cprt`, and `AUTH` (author), which has no
  native atom, is kept as the freeform atom `AUTHOR`. An AIFF `ID3 ` chunk,
  when present and
  readable by Symphonia, is merged with the native chunks into the same
  pair stream (repeat text values then follow the multi-value join rules
  above; numeric fields keep the first value).
- **ALAC (`.m4a`):** MP4 `ilst` atoms map back into the same set
  (`©nam`→title, `©ART`→artist, `©alb`→album, `aART`→albumartist,
  `©day`→date, `©gen`→genre, `©wrt`→composer, `©cmt`/`desc`→comment,
  `©grp`→grouping, `©lyr`→lyrics, `cprt`/`©cpy`→copyright, `cpil`→compilation,
  `tmpo`→bpm, `sonm`/`soar`/`soaa`/`soal`/`soco`→the sort-order keys,
  `trkn`/`disk` number+total; the source `©too` is the `encoder` key and is
  never copied).
  Embedded `covr` JPEG/PNG art is selected and re-embedded exactly like
  FLAC pictures, and external album artwork discovery applies unchanged.
  (ALAC bit depth is read from the ALAC magic cookie, which Symphonia's
  isomp4 reader does not surface in codec parameters, so the 24-bit
  precision notice fires correctly for 24-bit ALAC.)

`--no-tags` omits user metadata from M4A output (gapless `iTunSMPB` and
`edts`/`elst` signalling, the trimmed presentation durations, and the `©too`
encoder identification stay); it is accepted for ADTS output as a no-op. ADTS
output never carries tags or the encoder atom. Tags never alter the AAC
audio: M4A payloads are byte-identical with or without tags, and gapless
signalling is unchanged.

## Cover art

M4A output can embed at most one JPEG or PNG image as a `covr` atom (appended
after the text atoms). A conventional album image file and the source file's
embedded pictures are compared by resolution: when both yield a parseable
JPEG/PNG header, the higher pixel count (`width * height`) wins; equal
resolution or an unparseable header is a deterministic tie resolved in favor
of the source-folder file. Within embedded pictures the selection order is
unchanged:

1. Front-cover pictures first.
2. Other typed pictures (e.g. back cover, including `Other`) second.
3. Untyped pictures (legacy `COVERART` comments, unknown picture types) last.
4. Encounter order within each tier.

Only JPEG (MP4 data type 13) and PNG (type 14) are accepted, detected by magic
bytes; the declared MIME type is never trusted and images are never decoded.
Resolution comes from a bounded, dependency-free header parse (JPEG SOF
dimensions or the PNG first-chunk `IHDR` width/height) over bytes already in
memory and within the 16 MiB per-image cap.
The per-image limit is 16 MiB. Empty, invalid, unsupported, or oversized
candidates are skipped with a per-file `warning:` line and never fail an
otherwise valid conversion; oversized or invalid candidates fall through to
the next eligible picture. Absent artwork is silent. Cover outcomes use the
same warning mechanism as text tags, ordered after text-tag warnings (and
after the precision notice, if present).

### Existing album artwork

The converter looks for a conventional image file in each source album
directory (the parent directory of the FLAC files; for a single-file
conversion, the input file's parent is its one-member album directory):

1. `cover.jpg`, `folder.jpg`, `front.jpg`, `album.jpg`
2. the same four stems with `.jpeg`
3. the same four stems with `.png`
4. the same four stems with `.webp`

Matching is ASCII case-insensitive. The first readable, supported, in-limit
file in that order wins, regardless of directory enumeration order. Missing,
unreadable, empty, invalid, or oversized candidates are skipped gracefully and
the search continues; if no suitable file exists, embedded artwork is used as
before. JPEG and PNG files are embeddable and publishable; WebP is supported
for external reuse only and is written as `cover.webp` (the M4A `covr` atom
supports JPEG and PNG only). A WebP-only album therefore falls back to
embedded artwork for `embedded`/`both` while `external` still reuses the WebP
file; WebP reuse remains authoritative for external publication as before.

A conventional JPEG/PNG album file is compared with each member's selected
embedded picture using the parsed pixel counts:

- Strictly higher embedded resolution wins for that member. In a batch album
  each member makes this comparison, so a member with a higher-resolution
  embedded cover uses it while other members with lower/equal embedded covers
  keep the album file. With external publication, if any member's embedded
  cover outranks the album file, the album-level embedded selection (and its
  existing conflict veto) governs `cover.jpg`/`cover.png`; otherwise the album
  file stays authoritative and differing embedded images no longer veto
  publication.
- Equal resolution, or a source/embedded header whose dimensions cannot be
  parsed, is a tie resolved in favor of the source-folder file. When the
  source-folder image wins, ignored embedded diagnostics stay suppressed.
  When an embedded cover wins, its selection warnings surface with the normal
  precision/tag/cover ordering.
- Embedded tier order and encounter order are never reordered by resolution:
  resolution compares only a member's selected embedded cover against the
  source-folder file.

The selected image is resolved once per album directory (single-file input:
its parent directory is its one-member album) and its original bytes are never
modified. Without a suitable album file, embedded selection and conflict
detection retain the behavior described below.

`--cover-art` selects the handling:

| Mode | Embed in M4A | Write external file |
|---|---:|---:|
| `embedded` (default) | Yes | No |
| `external` | No | Yes |
| `both` | Yes | Yes |

External files are written beside the audio output using the converter's
normal output-directory mapping (the output root plus the mirrored relative
directory), named `cover.jpg` for JPEG, `cover.png` for PNG, and `cover.webp`
for reused WebP album files. The original image bytes are written unchanged;
there is no recompression or transformation. Publication uses the same
temporary-file, flush/sync, atomic-hard-link path as audio output, so an
existing `cover.jpg`/`cover.png`/`cover.webp` is never replaced. A cover file is
written once per output directory, never once per track. Directories with no
eligible artwork get no file. With `--skip-existing`, retained existing audio
outputs still participate: an album whose tracks are all skipped can receive
its external cover if no cover file exists yet.

Before writing, the converter resolves artwork once per source album directory.
When the source-folder image wins (including equal and unparseable dimensions),
that file is published; otherwise — no source image, or an embedded cover
outranks it — it groups planned tracks by output directory and compares the
actual selected image content (format, length, and a content hash over the
complete bytes). If every eligible embedded image in a directory is identical,
one file is published. If different images are found, it prints a warning
naming the output directory and skips external artwork publication for that
directory; audio conversion continues normally. All
planned tracks take part in this comparison, including tracks that are skipped
under `--skip-existing` and tracks that later fail conversion, so a failed track
with different artwork can veto external publication for its output directory.
No arbitrary first-seen image is published, and no partially written cover
remains. Dry runs read no artwork and create no files.

`--no-tags` omits embedding and external extraction entirely, and suppresses
cover warnings. ADTS output never carries cover art and never writes external
cover files, regardless of `--cover-art`. Multichannel (>2 channel) output
skips cover-art selection, embedding, and external extraction entirely
(including album artwork preparation for multichannel members); mixed albums
keep cover behavior for their mono/stereo members. M4A audio payloads are
byte-identical with or without cover art, and gapless signalling is unchanged.

## Loudness

M4A output carries native ReplayGain 2.0 and iTunes Sound Check loudness
metadata, analyzed from the PCM actually fed to the encoder — the
post-resample stream at the target rate when `--resample` applies (see
[Hi-Res resampling](#hi-res-resampling---resample)) — with the `ebur128`
R128 implementation (HISTOGRAM mode) at a fixed **−18.0 LUFS** reference:

- `REPLAYGAIN_TRACK_GAIN` / `REPLAYGAIN_TRACK_PEAK` (`"±X.XX dB"`, `"%.6f"`),
  `REPLAYGAIN_ALBUM_GAIN` / `REPLAYGAIN_ALBUM_PEAK`, and `iTunNORM`,
  all as UTF-8 freeform (`----`) atoms with `mean com.apple.iTunes`.
- The `iTunNORM` value derives from the clipping-adjusted track gain with
  round-half-even integer conversion, matching the original workflow.
- Albums are source-parent directories. Track and album gains use
  Easy-mode-equivalent positive-only clipping protection, applied
  independently and never below `+0.00 dB`; measured peaks are written
  verbatim and AAC samples are never modified.
- Peaks are **true peaks**: 4×-oversampled inter-sample peaks measured with
  `ebur128`'s TRUE_PEAK mode at the encoder rate (2× between 96 and
  192 kHz; the analysis stream is at the target rate after resampling, so
  4× in practice). Clipping protection caps the predicted **true peak at
  −1 dBTP**, retaining the Easy-mode `+0.00 dB` floor (when the floor
  binds, the written gain is `+0.00 dB` and the predicted true peak can
  remain above −1 dBTP). The 1 dB of headroom absorbs the overshoot decoded
  AAC can add beyond the source true peak. The tags only advise the
  player; the samples themselves are never gained.
- Silence (or otherwise unmeasurable input) omits loudness atoms with a
  warning; an album with any unanalyzable member omits album-level atoms
  with an album-level warning, never a subset result presented as complete.
- Loudness atoms are appended after text tags and cover art; loudness
  warnings follow tag and cover warnings (after the resample notice and the
  precision notice, if present). `--no-tags`, `--no-loudness`, ADTS,
  dry-run, and multichannel (>2 channel, audio-only) conversions skip
  analysis entirely; analysis failures warn and the audio conversion still
  succeeds. Measurement always uses the undithered (truncating) reduction, so
  loudness atoms do not depend on `--dither`; when resampling applies,
  measurement runs through the same resampler as the encode path at the
  target rate. Multichannel members are excluded from the album loudness
  prepass and emit no "analysis failed" warning; mixed albums aggregate only
  their mono/stereo members.

## Edit lists

M4A output writes a standard ISO-BMFF `edts`/`elst` edit list alongside
`iTunSMPB` for every stream with at least three encoded frames. The single
entry has `segment_duration = source_frames` in the movie timescale,
`media_time = 1600` (skip the encoder delay), and media rate 1.0; it selects
the media range `[1600, 1600 + source_frames)`, trimming the leading priming
and the trailing padding. `mvhd` and `tkhd` durations are set to
`source_frames`; `mdhd` keeps the encoded media duration `frame_count * 1024`
so FFmpeg's `iTunSMPB` tail trimming still applies.

Two-frame streams (source frames <= 448 for the 1600-sample encoder delay
and 1024-sample AAC frames) omit the edit list because FFmpeg 9.0.2 decodes
such two-frame edit lists to zero samples; they keep `iTunSMPB`-only
signalling. The earlier experimental library switch removed in 1.0 is
superseded by this default output. Multichannel (>2 channel) M4A output omits
both the edit list and `iTunSMPB` entirely (audio-only D1) and presents the
full encoded media timeline (`N * 1024`).

## Dependencies

- [`rubato`](https://github.com/HEnquist/rubato) 0.16.2 with default features
  disabled (the FFT path is not compiled, so no `realfft`/`rustfft` enters the
  graph): MIT, pure Rust, streaming windowed-sinc resampling for `--resample`.
  Deterministic for a fixed rate pair and sample stream.
- [Symphonia](https://github.com/pdeljanov/Symphonia) 0.6.1 with only the
  `flac`, `wav`, `aiff`, `pcm`, `alac`, and `isomp4` features (pulling in
  `symphonia-format-riff`, `symphonia-codec-pcm`,
  `symphonia-format-isomp4`, and `symphonia-codec-alac`): pure-Rust
  FLAC/WAV/AIFF/ALAC decode, MPL-2.0, no C or FFmpeg. The `aac` decoder
  feature is deliberately not enabled: MP4 audio tracks are admitted
  only when they are ALAC.
- [`shiguredo_mp4`](https://github.com/shiguredo/mp4-rs) 2026.5.0, pinned with
  `=`: Apache-2.0, zero dependencies, MSRV 1.93. Its `Mp4FileMuxer` is a real
  streaming muxer — sample bytes are written to the file as they are produced
  and only per-sample metadata is retained. It was selected in the M7.5 spike
  after comparing `mp4`, `muxide`, `mp4e`, and parser-only crates; `muxide`
  buffers every sample in memory, and `mp4` is stale and exposes no edit-list
  writer.

FFmpeg is not a build or runtime dependency. It is used only for out-of-tree
verification.

## Output safety

Existing output files are never replaced. Conversion writes to a hidden
temporary file in the destination directory, flushes and syncs it, then
publishes it by hard-linking the temporary name to the destination. The link
atomically fails if the destination was created meanwhile, including between
two concurrent conversions. This requires a destination filesystem with
hard-link support; FAT/exFAT and some network filesystems fail safely with a
`Publish` error, and there is no check-then-rename fallback. On failure the
temporary file is removed and an existing destination is left untouched.

## Memory

Audio is decoded one FLAC packet at a time. Encoder pushes are capped at 8,000
sample frames per channel; the intermediate interleaved packet buffer is
separate and bounded by the decoder's FLAC block size, which may be larger.
Sources wider than 16 bits stage one packet of normalized `f64` samples in the
same bound before the dithered 16-bit reduction. The M4A muxer stores only
per-sample metadata, so neither the complete input nor the complete AAC output
is buffered.

## Tests

```sh
cargo test -p aac-convert
```

The app tests use committed synthetic FLAC/WAV/AIFF/ALAC fixtures; no external encoder is
needed. They verify ADTS output, M4A box structure and sample tables, payload
equivalence between the two containers, integrity failures, output collisions,
concurrent publication, metadata mapping and missing/multi-value policy,
embedded and external cover-art modes (including reusable album artwork,
case-insensitive name priority, WebP external reuse, conflicts and
no-overwrite), structured preparation/encoding progress events, live batch
progress output (interactive and redirected), verbose ignored-entry reasons,
and parallel directory batch conversion (worker limits, concurrent preparation
and encoding, progress accounting under concurrent completion, byte-identical
sequential/parallel output, traversal, mapping, preflight, dry-run, exit
codes, and cleanup). The 16-bit reduction is covered by unit tests for the
TPDF distribution (bounded support, zero mean, `1/6` LSB² variance), the
truncation parity of `--dither none`, float clamping and NaN handling, and
32-bit integer/float acceptance, plus integration tests for bit-identical
repeat conversions of 24-bit and 32-bit input and for `--dither none` versus
`--dither tpdf`. `--resample` is covered by unit tests for the mode mapping,
the exact resampled frame count, tone-frequency preservation, impulse
alignment, tail retention, channel separation, non-finite input clamping, and
chunk-independent determinism, plus integration tests for `off` rejection,
`auto` and fixed-rate conversion of 96/88.2 kHz fixtures to ADTS and M4A
(timescale, `stts`, `iTunSMPB`, edit-list/presentation durations, and ADTS sample-rate/decode
configuration), mixed-rate batch behaviour, and a zero-touch SHA-256 golden
comparison for 44.1/48 kHz sources under both `off` and `auto`. Ignored
independent-decoder tests for ADTS and M4A (including an ffprobe/ffmpeg tag,
cover-art SHA-256, gapless decoded-sample counts for full-length and
two-frame streams, and the edit-list `start_time=0` check) can be run when
`ffmpeg` is available; CI runs them in the `independent-m4a-verify` job.
The multichannel FFmpeg-gated converter tests also passed locally with
FFmpeg 9.1 (all 8 layouts including 7.1, using `-strict strict`) after the
encoder MC.7 `element_instance_tag` remediation; see
`docs/evidence/mc7-element-instance-tag-remediation-2026-12-25.md`.
Multichannel coverage (`tests/multichannel.rs`, plus unit tests in the
converter modules) pins the 1–8 layout/transport matrix, 3.0 positive
fixture, 9+ rejection, 6.1+ADTS preflight/planning/dry-run/CLI behavior, M4A
`mp4a.channelcount`/ASC/faststart/timing, audio-only behavior (no loudness,
tags, cover art, gapless or album preparation; `©too` only; deliberate
notice; mixed and multichannel-only albums), noncanonical WAV-mask
pass-through, width/dither/resampling/clipping, batch parallel/skip/progress,
stdio, CBR range, CLI labels, and GUI settings parity. FFmpeg-gated
`#[ignore]` tests in `tests/independent_decode.rs` validate actual converter
ADTS (configs 1–7) and M4A (all 8 layouts incl. 6.1) outputs plus LFE
isolation; a macOS CoreAudio-gated `#[ignore]` test validates the same actual
converter outputs locally. The FFmpeg-gated converter tests passed locally
with FFmpeg 9.1 after MC.7 (see
`docs/evidence/mc7-element-instance-tag-remediation-2026-12-25.md`).
The malformed-input fuzz regression suite (`tests/input_fuzz.rs`) runs in the
normal converter suite and mirrors the libFuzzer target
`rust/fuzz/fuzz_targets/convert_input.rs`: 96 deterministic mutations across
FLAC, WAV, AIFF, and ALAC-M4A inputs must return typed errors or convert
without panicking.

```sh
cargo test -p aac-convert --test independent_decode -- --ignored --nocapture
```

## Scope limits

- Core and extended text tags (from FLAC Vorbis comments, WAV RIFF `INFO`,
  AIFF native chunks, or ALAC `ilst` atoms — see Metadata for per-format
  limits) and single JPEG/PNG cover art are supported for M4A. Text fields
  are single M4A atoms: multiple distinct source values are joined with `; `
  in source order (lyrics are separated by a blank line instead), while the
  numeric track/disc fields, `tmpo` and `cpil` keep the first value and warn
  about the reduction. Every other text key (ISRC, barcode, label, catalogue
  number, MusicBrainz IDs, …) is written as a `----` freeform atom with the
  mean `com.apple.iTunes`, so it is no longer dropped; see Metadata for the
  name rule and the keys that are deliberately never copied. Loudness
  tagging (ReplayGain 2.0 and
  `iTunNORM`) is implemented and shipped for M4A (see Loudness). Still out
  of scope: preserving the original multi-entry Vorbis structure for native
  atoms, multi-image
  galleries, downmixing/upmixing, arbitrary channel remapping or layout
  selectors, and intra-file or frame-level parallelism (only independent
  files are processed concurrently). Multichannel (>2 channel) output is
  audio-only and 6.1 is M4A-only. Sample-rate conversion is limited to the
  opt-in `--resample` targets above; there is no rate change to anything
  other than 44.1/48 kHz.
- No universal gapless-playback claim. Mono/stereo M4A carries `iTunSMPB` plus a
  standard `edts`/`elst` edit list (omitted only for two-frame streams), with
  trimmed `mvhd`/`tkhd` presentation durations; exact on the verified FFmpeg
  9.0.2 and CoreAudio decode paths. Multichannel (>2 channel) M4A deliberately
  omits gapless signalling. VLC and GUI players are unverified or approximate
  (see above).
- ADTS remains the engineering/test format.

## Distribution

`aac-convert` is published to crates.io. Install a released version with
Cargo (Rust **1.99.1** or newer; the crate enforces this MSRV):

```sh
cargo install aac-convert
```

This compiles from the published source with the Ferrite encoder linked as
the published `ferrite-aac` dependency — no FDK checkout, C toolchain, or
FFmpeg is involved. Released versions are listed at
`https://crates.io/crates/aac-convert`; each release's exact source is the
corresponding `v*` tag in this repository.

Building from a workspace source bundle remains supported and is what the
CI suite exercises:

```sh
cd rust
cargo build --locked --release -p aac-convert   # binary: target/release/aac-convert
cargo test --locked -p aac-convert              # app suite incl. M4A/ADTS checks
```

Requirements: Rust 1.99.1 (`rustup install 1.99.1`), dependency sources
resolved from crates.io against the committed `rust/Cargo.lock`. No
vendoring is needed. Releases are published to crates.io from the
tag-triggered GitHub Actions workflow (`.github/workflows/publish.yml`)
using crates.io Trusted Publishing; there are no long-lived registry
tokens in the repository.

Before distributing a binary, include the complete source bundle,
`rust/NOTICE` (including the prominent modified-version notice dated
2026-10-26), the converter's `LICENSE-MIT` and `LICENSE-APACHE`, retain all
dependency notices, and complete the review in
`THIRD-PARTY-NOTICES.md` (converter MIT/Apache-2.0 texts, FDK-AAC conditions
for the encoder dependency, MPL-2.0 source availability,
Apache/MIT/BSD attributions, and separate AAC patent authorization). Do not
charge a copyright license fee for the FDK-derived codec, and do not imply
Fraunhofer endorsement.

## Release follow-ups

- Released versions are published to crates.io by the tag-triggered
  `.github/workflows/publish.yml` (Trusted Publishing; `ferrite-aac`
  first, then `aac-convert` against the published `ferrite-aac` version),
  as described under Distribution above. Building from a workspace
  checkout remains supported and is what CI exercises.
- The `THIRD-PARTY-NOTICES.md` inventory still needs human/legal sign-off
  before distributing binaries.
- FDK AAC patent/licensing considerations remain as documented by the codec
  license.
