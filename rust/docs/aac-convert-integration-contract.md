# Ferrite integration contract

Status: **controlled personal integration**. This document defines what a
consumer application may rely on today. It is not a promise of universal
player compatibility, bitstream equivalence with FDK, or perceptual quality.

## 1. Integration options

- **`ferrite-aac` library:** feed interleaved `i16` PCM, receive ADTS frames.
- **`aac-convert` reference consumer:** feed FLAC files, receive ADTS or M4A.
  It owns FLAC decoding, metadata, cover art, loudness analysis, M4A muxing,
  and atomic publication.

A consumer that already owns a decoder and container layer should use the
library. A consumer that wants the tested file workflow should use or copy the
`aac-convert` pattern. MusicPack integration is not part of this task.

## 2. Input contract

### `ferrite-aac` encoder

| Item | Contract |
|---|---|
| PCM | Interleaved `i16`, native endian in memory |
| Layout | `[L, R, L, R, …]` stereo; `[M, …]` mono |
| Alignment | Every push length must be a multiple of the channel count |
| Sample rates | 44,100 Hz or 48,000 Hz |
| Channels | mono (1) or stereo (2) |
| Frame length | 1024 samples per channel |
| Transport | ADTS only in the production `Encoder` |
| Mode | AAC-LC, VBR-1 through VBR-7 (default VBR-6), afterburner on, PNS off |

Out-of-matrix configurations are rejected at construction. The encoder does
not resample, downmix, normalize, dither, or apply gain.

### `aac-convert` file input

| Item | Contract |
|---|---|
| Container | Native FLAC |
| Sample rates | 44,100 Hz or 48,000 Hz |
| Channels | mono or stereo |
| Bit depth | 16-bit, or 24-bit integer / 32-bit integer / 32-bit float reduced to 16-bit |
| Integrity | FLAC MD5 verified when present and nonzero |
| Traversal | One file, or recursive directory batch |

FLAC MD5 absence is accepted after successful decoding; the converter does not
claim verification when no checksum exists.

## 3. PCM precision policy

The supported input contract is **`i16` PCM**. This is a deliberate boundary,
not an oversight.

- 24-bit integer, 32-bit integer, and 32-bit float input is accepted by
  `aac-convert` and reduced to 16-bit PCM before encoding. The default
  reduction adds deterministic triangular-PDF dither (2 LSB peak-to-peak from
  a fixed per-track seed) and rounds to the 16-bit grid; exact-zero samples
  (`+0.0`/`-0.0`) stay `0` while the generator still advances so nonzero
  samples keep their sequence. `--dither none` selects the pre-dither policy,
  which truncates toward negative infinity by arithmetic right shift (`>> 8`
  for 24-bit input). Both results are always within the `i16` range, including
  negative full scale.
- Float sources are clamped to `[-1.0, 1.0]` before scaling, and NaN/±Inf
  samples become silence, so out-of-range floats never wrap.
- The reduction happens before the encoder sees the samples. Ferrite’s
  internal MDCT, quantization, and rate control are unchanged and continue to
  operate on the existing `i16`-derived Q31 spectrum.
- A per-file warning discloses the reduction and names the active policy. The
  warning is emitted for ADTS and M4A, and is not suppressed by `--no-tags`.
- Applications that need a different wide→16 policy (another dither
  distribution, noise shaping, or an explicit 24-bit pipeline) must implement
  it before calling the encoder. They must not assume `aac-convert` applies
  their policy; only `tpdf` and `none` are implemented.

### Encoder-side `i32`/`f32` input

The converter admits wider input, but the **encoder** contract is unchanged: it
still takes `i16` PCM, and its validated matrix is 16-bit. The converter owns
the decode, clamping, and dither policy, so the encoder's internal MDCT,
quantization, rate control, and byte-identity pins are untouched. A future
encoder-side wide-PCM API should be designed and validated separately; it must
not silently change the existing `i16` contract.

## 4. Metadata preservation policy

`aac-convert` M4A output preserves the source tags listed in
[`convert/README.md`](../convert/README.md#metadata):

- title, artist, album, track number/total, disc number/total,
  album artist, date/year, genre, composer, comment (`COMMENT` or
  `DESCRIPTION`);
- lyrics, grouping, copyright, the compilation flag, BPM and the sort-order
  fields, in their widely read native atoms;
- every other text key as a `----` freeform atom with the mean
  `com.apple.iTunes` (for example `ISRC`, `LABEL`, `MusicBrainz Track Id`);
- one embedded JPEG or PNG cover image;
- generated ReplayGain 2.0 and `iTunNORM` atoms;
- `iTunSMPB` gapless signalling plus a standard `edts`/`elst` edit list for
  streams with at least three encoded frames;
- a `©too` encoder identification with the value `Ferrite <version>
  (<engine>)` — the crate version from Cargo package metadata plus the lane
  actually used (`FPE` or `Q31`) — written to every M4A output; ADTS has no
  metadata container and reports the identity only in the tool's output.

Behavior:

- Keys match ASCII case-insensitively; values are trimmed.
- Native atoms are single-valued and written once. If a recognized text key
  has multiple distinct values, they are joined with `; ` in source order
  (lyrics with a blank line); numeric and flag fields keep the first value
  and a per-file warning names the reduction.
- Keys the output owns are never copied from the source: `encoder` (the
  `©too` atom stands in) and the ReplayGain/iTunNORM names (written only from
  the converter's own loudness analysis).
- Missing optional tags are silent. Invalid tag values warn; they never fail
  an otherwise valid conversion.
- A key is not copied only when it has no text form (binary values, a key
  that cannot name an atom, an oversized freeform value) or when it is a
  source loudness tag under `--no-loudness`. Each such key is reported once
  per file in a `tags not copied` warning. `TagDiagnostics` also counts the
  native atoms (`mapped`), lists the freeform names (`freeform`), and lists
  the keys that were not written in any form (`unmapped`, which includes the
  superseded `encoder` and loudness keys); the CLI prints them in verbose
  mode.
- Artwork selection is deterministic: a conventional image in the source album
  directory (`cover`/`folder`/`front`/`album` with `.jpg`, `.jpeg`, `.png` or
  `.webp`, case-insensitive, in that priority order) is reused before embedded
  pictures are considered; otherwise front cover, then other typed pictures,
  then untyped pictures, in source order. JPEG/PNG only for embedding (WebP
  is external-publication only), maximum 16 MiB.
- `--no-tags` omits user tags, cover art, and loudness atoms; it does not
  change audio payloads, gapless signalling (`iTunSMPB` and `edts`/`elst`),
  presentation durations, or the `©too` encoder identification.
- `--no-loudness` skips loudness analysis and writes no loudness atoms while
  keeping all other tags; it is a no-op for ADTS output and `--no-tags`.
- Tags never alter the AAC payload. The encoded AAC access units are
  byte-identical with and without tags.

Still not preserved: binary (non-text) tag values, keys that cannot name an
atom, the exact multi-entry structure of the source comment list for native
atoms (freeform atoms do keep repeated values), and more than one image.

## 5. Error handling and recovery

- `EncodeError::UnalignedInput` is recoverable: no state changes; retry with
  aligned PCM.
- `EncodeError::FrameFailed` is terminal: the encoder is poisoned. The error
  carries the failing frame index, how many frames completed earlier in the
  call, and the underlying failure category/reason.
- `aac-convert::ConvertError::Encoder` displays the encoder error, including
  frame index and cause, and states that the temporary output was discarded
  and no output file was published. Its `source()` chain is preserved.
- Batch mode continues after per-file failures, reports each affected input
  file and failure, and exits nonzero if any file failed.
- Batch preparation and encoding use a bounded worker pool
  (`BatchOptions::jobs`, default `aac_convert::batch::default_jobs()`). Each
  worker owns its decoder, encoder, metadata state, and temporary file; no
  mutable encoder state is shared. Preparation and encoding are
  barrier-separated stages that reuse the same limit, so concurrency never
  exceeds `jobs`. Per-file results remain in plan order; progress callbacks
  may arrive in completion order.
- `--skip-existing` skips known destinations before decode/encode work and
  still enforces no-overwrite publication.

## 6. Temporary output and atomic publication

Every file is written to a hidden temporary file in the destination
directory, flushed, synced, and published by a hard link only after decoding,
encoding, container finalization, and validation succeed. The hard link fails
if the destination exists, so an existing file is never replaced. On failure
the temporary file is removed. There is no check-then-rename fallback; a
filesystem without hard-link support fails safely with a publication error.

A consumer must treat the destination as all-or-nothing and must not publish
partial output from a failed conversion.

## 7. M4A gapless signalling

M4A output carries `iTunSMPB` with:

- encoder priming = 1600 samples;
- original source sample count;
- remaining/tail padding from the encoded frame count.

For streams with at least three encoded frames, output also carries a single
standard ISO-BMFF `edts`/`elst` edit entry (`segment_duration` = source sample
count in the movie timescale, `media_time` = 1600, media rate 1.0). `mvhd` and
`tkhd` durations are set to the source presentation duration; `mdhd` retains
the encoded media duration `N * 1024`. Two-frame streams (source frames
<= 448) omit the edit list because FFmpeg 9.0.2 decodes two-frame edit lists
as empty; they rely on `iTunSMPB` only. `--no-tags` leaves both mechanisms
unchanged.

Decoders that honor `iTunSMPB` or the edit list present exactly the source
sample count on the verified paths (FFmpeg 9.0.2 honors both; CoreAudio honors
`iTunSMPB`). No universal gapless playback is claimed. ADTS carries no
gapless metadata; consumers must trim using the known encoder delay.

## 8. Current limitations

- Encoder matrix is 44.1/48 kHz, mono/stereo; no downmixing. `--resample`
  converts Hi-Res sources (`auto`, the default, downsamples rates above
  48 kHz and leaves 44.1/48 kHz untouched; lower rates need an explicit
  `--resample 44100|48000`; `--resample off` rejects non-envelope rates).
- `i16` PCM into the encoder; 24-bit and 32-bit input is reduced to 16-bit
  beforehand with deterministic TPDF dither by default (`--dither none`
  truncates).
- Native atoms for the core and extended text tags (repeated values joined
  with `; `), numeric fields first-value; other text keys as freeform atoms.
- One cover image only; JPEG/PNG only for embedding (WebP external-only); 16 MiB limit.
- Bounded parallel batch conversion; no intra-file or frame-level
  parallelism.
- No perceptual quality, transparency, or ABX claim.
- Published on crates.io (`ferrite-aac` / `aac-convert`, current release
  2.0.x) under semver; pin a version or use a path dependency.
- Licensing is FDK-AAC; patent authorization remains the integrator’s
  responsibility.

## 9. Integration acceptance checklist

- Construct `EncoderConfig` and `Encoder` only for the supported matrix.
- Convert source PCM to interleaved `i16`; apply any dithering/rounding policy
  before the encoder.
- Write frames only through a temporary file and publish atomically.
- Preserve the encoder delay (1600 samples) and honor M4A gapless metadata
  (`iTunSMPB` and `edts`/`elst`).
- Treat `FrameFailed` as terminal and discard that track’s output.
- Accept the joined-text and first-value numeric behavior for native atoms,
  or read the source values that exceed them from the source file.
- Verify decoded sample counts and M4A gapless fields in the host application.
