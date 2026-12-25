# Using Ferrite from an application

This guide is for an application developer who wants to encode PCM to AAC-LC
with `ferrite-aac`. It covers the supported production matrix, the public API,
streaming and finalization rules, error handling, and the known limits. It does
not describe the psychoacoustic or quantization internals.

## Dependency

The crate is `ferrite-aac` (library name `ferrite_aac`), published on
crates.io; the current release line is 2.1.x and the public API follows
semver (compatibility is checked in CI). Pin a version, or use a path
dependency against a checkout of this repository:

```toml
[dependencies]
ferrite-aac = "2.1.0"
# or: ferrite-aac = { path = "path/to/ferrite/rust" }
```

MSRV is pinned by `rust-version` in `rust/Cargo.toml` (currently Rust
1.99.1) and tracks the current stable toolchain. No C toolchain, FFmpeg, or
external library is needed at build time or at run time. Licensing is
FDK-AAC — see [Known limitations](#known-limitations) before publishing.

## Supported production matrix

| Item | Supported |
|---|---|
| Container | ADTS (MPEG-4; 7-byte header per frame, 9-byte with optional CRC protection via `.with_adts_crc(true)`) for channel configurations 1–7, or Raw access units (`TransportType::Raw`, paired with `audio_specific_config()`) for every reachable layout including 6.1 (configuration 11) |
| Profile | AAC-LC (AOT 2) |
| Sample rates | 44,100 Hz and 48,000 Hz |
| Channels | 1–8 interleaved, layout selected by channel count (`ChannelMode::from_channel_count`): mono (1), stereo (2), 3.0 (3), 4.0 (4), 5.0 (5), 5.1 (6), 6.1 (7), 7.1 (8) |
| Input samples | `i16` native endian, or `f32` via the `push_f32*` family (clamped and quantized to the 16-bit grid internally; byte-identical to the equivalent `i16` input) |
| Frame length | 1024 samples per channel |
| Rate control | VBR-1 through VBR-7 (default VBR-6; VBR-7 opt-in top tier; nominal 112 kbit/s mono, 192 kbit/s stereo total, multichannel = profile per-channel entry × effective non-LFE channels — 96 kbit/s per channel at VBR-5/6/7; afterburner on) or CBR target bitrate (`BitrateMode::Cbr(bps)`, a total-stream target validated per effective channel). See [VBR profiles](vbr-profiles.md) |
| Encoder delay | 1600 samples per channel |
| Threading | one owned encoder per stream; no internal synchronization |

### Channel layouts and transports

| Layout | Channels | ADTS channel configuration | Transport | Elements |
|---|---:|---:|---|---|
| Mono | 1 | 1 | ADTS or Raw | 1× SCE |
| Stereo | 2 | 2 | ADTS or Raw | 1× CPE |
| 3.0 | 3 | 3 | ADTS or Raw | 1× SCE + 1× CPE |
| 4.0 | 4 | 4 | ADTS or Raw | 1× SCE + 1× CPE + 1× SCE |
| 5.0 | 5 | 5 | ADTS or Raw | 1× SCE + 2× CPE |
| 5.1 | 6 | 6 | ADTS or Raw | 1× SCE + 2× CPE + 1× LFE |
| 6.1 | 7 | 11 | Raw only | 1× SCE + 2× CPE + 1× SCE + 1× LFE |
| 7.1 | 8 | 7 | ADTS or Raw | 1× SCE + 3× CPE + 1× LFE |

- **Layout by channel count.** The public API has no separate layout selector:
  `EncoderConfig::new` / `Encoder::new` derive the layout from the channel
  count via `ChannelMode::from_channel_count`. Two additional 8-channel
  variants (7.1-rear, configuration 12; 7.1-top-front, configuration 14)
  remain crate-internal and are not selectable through the public
  channel-count API.
- **6.1 is Raw-only (D2).** ADTS `channel_configuration` is a 3-bit field
  (0–7), so configuration 11 (6.1) cannot be signalled in ADTS without a
  Program Config Element (out of scope). `Encoder::new` rejects 6.1 with
  ADTS (including CRC-enabled ADTS) with
  `EncodeError::UnsupportedConfiguration`. Raw access units paired with
  `audio_specific_config()` (4-bit channel-configuration field) cover every
  reachable layout, including 6.1.
- **Input channel order (D3).** PCM is interleaved in WAV channel order; the
  encoder applies the fixed FDK `mapCfg` WAV→coder channel mapping internally
  and does not resample, downmix, or otherwise remap channels. Mono/stereo
  mappings are identity, so existing mono/stereo output is unchanged.
- **Rate control.** VBR nominal bitrate is the stereo per-channel entry
  (96 kbit/s at VBR-5/6/7) times the effective (non-LFE) channel count, e.g.
  5.1 = 480 kbit/s, 6.1 = 576 kbit/s. CBR targets are total-stream bitrates
  validated per effective channel (16 kbit/s minimum; mono up to 256 kbit/s,
  otherwise 160 kbit/s per effective channel, e.g. 5.1 = 80–800 kbit/s);
  existing mono/stereo CBR semantics are unchanged.

`EncoderConfig::new` validates the wider FDK parameter plane (12 sample rates,
channel counts 1–8, Raw or ADTS transport), but the production `Encoder`
accepts only the cells above: 44.1/48 kHz × 1–8 channels × the transports
each layout supports. A configuration outside that matrix passes
`EncoderConfig::new` (for example another sample rate, or 6.1 with ADTS) and
is then rejected by `Encoder::new` with `EncodeError::UnsupportedConfiguration`;
channel counts outside 1–8 fail earlier with
`ConfigError::UnsupportedChannelCount`. Check that result at startup; it is
not a mid-stream error.

Sample rates other than 44.1/48 kHz are not accepted: the application must
resample first. 24-bit PCM is not accepted either (convert to 16-bit, with
dithering if desired). `f32` samples are accepted via
`push_f32`/`push_f32_into`/`push_f32_into_buffer` and quantized to the same
16-bit grid internally.

## Minimal production path

```rust
use std::io::Write;

use ferrite_aac::aac_enc::config::{EncoderConfig, TransportType, FRAME_LENGTH};
use ferrite_aac::aac_enc::encoder::Encoder;

fn encode<W: Write>(pcm: &[i16], channels: u32, out: &mut W) -> Result<(), Box<dyn std::error::Error>> {
    let config = EncoderConfig::new(48_000, channels, FRAME_LENGTH, TransportType::Adts)?;
    let mut encoder = Encoder::new(config)?;

    // Feed bounded, channel-aligned chunks; write frames as they arrive.
    let samples_per_chunk = 8_000 * channels as usize;
    for chunk in pcm.chunks(samples_per_chunk) {
        for frame in encoder.push(chunk)? {
            out.write_all(&frame.bytes)?;
        }
    }

    // Flush exactly once and write the delayed tail.
    for frame in encoder.flush()? {
        out.write_all(&frame.bytes)?;
    }
    assert!(encoder.is_finished());
    Ok(())
}
```

`EncoderConfig::stereo_48k_adts()` is a shortcut for the common 48 kHz stereo
cell (VBR-6 default). The full constructor is used above to keep the rate and
channel count explicit; it also defaults to VBR-6. Use
`EncoderConfig::new_with_mode(..., VbrMode::Vbr5)` or
`.with_vbr_mode(VbrMode::Vbr1)` for explicit VBR profiles, and
`EncoderConfig::new_cbr(48_000, 2, FRAME_LENGTH, TransportType::Adts, 128_000)`
or `.with_bitrate_mode(BitrateMode::Cbr(128_000))` for a CBR target. See
[VBR profiles](vbr-profiles.md) for the full table and examples.

A runnable version that writes ADTS to stdout is
[`examples/aac_encode_adts.rs`](../examples/aac_encode_adts.rs):

```sh
cargo run --release --example aac_encode_adts > example.aac
```

## PCM input

- Samples are interleaved per frame in WAV channel order: stereo is
  `[L, R, L, R, ...]`, mono is `[M, M, ...]`, and multichannel input carries
  `channels` interleaved samples per frame (the encoder applies the fixed FDK
  `mapCfg` WAV→coder order internally).
- Every `push` slice must contain a whole number of multi-channel samples.
  A slice whose length is not a multiple of the channel count is rejected with
  `EncodeError::UnalignedInput`; nothing is buffered and the call can be
  retried with aligned data.
- An empty slice is a successful no-op. It is still rejected after the encoder
  has finished.
- An encoder that receives no PCM at all still flushes to a short silent
  stream (two 1024-sample frames at the 1024 frame length). Reject empty source
  files at the application level if a silent stream is not the desired result.
- Chunk sizes are otherwise arbitrary. A target of about 8,000 sample frames
  per channel is a good default; it matches the reference `aac-convert`
  application.
- Bounded chunks are still recommended for peak memory. The feeder copies
  each push into per-channel buffers; a whole-track push therefore holds the
  source, the pending copy, and every returned frame at once. Buffer work is
  linear for any push size. In a local release-mode check, a 5-minute stereo
  48 kHz buffer took about 0.70 s as one push and about 0.70 s in
  8,000-frame chunks, with identical bytes; peak RSS (including the 57.6 MB
  source buffer) was about 178 MB for the whole push versus about 61 MB for
  8,000-frame chunks.
- The encoder does not resample, downmix, normalize, apply gain, or accept
  arbitrary layout remapping. It accepts 1–8 channels at 44.1/48 kHz in the
  layout's WAV channel order; convert any other sample rate or channel layout
  first, then feed `i16` via `push*` or `f32` via `push_f32*`.

## Output

Each completed frame is returned as an `AdtsFrame` (the frame type for both
transports):

- `frame.bytes` is the complete frame, ready to write: the ADTS header +
  payload under `TransportType::Adts`, or the bare AAC access unit under
  `TransportType::Raw`.
- `frame.frame_index` is the 0-based stream position and is contiguous across
  `push` and `flush`.
- `frame.raw_payload()` borrows the AAC access unit without the ADTS header,
  for an MP4/M4A muxer (under Raw transport it returns the frame bytes
  themselves).
- `EncoderConfig::audio_specific_config()` returns the two-byte AAC-LC
  AudioSpecificConfig needed by an out-of-band (RAW) container.

The encoder does not retain completed frames. Write or drop each returned
frame before the next call; do not accumulate the whole stream in memory unless
the application actually needs it.

## Finalization

Call `flush` exactly once after the last `push`:

- It emits the zero-padded partial frame plus the encoder-delay frames. The
  total frame count is `ceil((samples_per_channel + 1600) / 1024)`.
- When `flush` returns `Ok`, all output has been produced. Write the returned
  frames, then the stream is complete.
- After a successful `flush`, `is_finished()` is true and further `push` or
  `flush` calls return `EncodeError::AlreadyFinished`.
- A second `flush` is never a way to obtain more output.
- `is_finished()` is also true after a terminal error. Treat `flush`
  returning `Ok` as the success condition, not `is_finished()` alone.
- ADTS carries no gapless metadata. The first 1600 decoded samples are
  filterbank/look-ahead priming. For gapless playback, use a container with
  delay/padding signalling (for mono/stereo output the reference `aac-convert`
  writes M4A `iTunSMPB` plus a standard `edts`/`elst` edit list; multichannel
  output omits gapless signalling by design) or trim on playback using
  `EncoderConfig::encoder_delay()`.

## Error handling

The VBR gain loop may need more than one outer pass to fit a frame into the
bit budget (FDK's normal retry path). That is handled internally: the converged
final pass is emitted, so a successful multi-pass frame does not surface as an
error. `FrameFailed` is reserved for genuinely unrecoverable frame conditions.

| Error | Meaning | Recovery |
|---|---|---|
| `UnalignedInput` | Slice length is not a multiple of the channel count | Recoverable; no state changed |
| `UnsupportedConfiguration` | Outside the validated matrix: sample rate other than 44.1/48 kHz, or 6.1 (configuration 11) with ADTS (Raw-only per D2) | Fix the configuration before encoding |
| `Config` | Constructor-level validation failure (sample rate, channel count 1–8, frame length, CBR target range) | Fix the configuration |
| `AlreadyFinished` | `push`/`flush` after completion | Lifecycle bug; no state change |
| `FrameFailed { .. }` | A frame failed to encode | Terminal; encoder is poisoned |
| `Poisoned` | Any use after a terminal error | Terminal; create a new encoder |

Only `UnalignedInput` is recoverable within an open encoder. `AlreadyFinished`
is a lifecycle error with no state change. A `FrameFailed` result, or any use
of a poisoned encoder, is terminal: the encoder cannot resume. Frames
completed earlier in the same `push`/`flush` call are discarded (the error
reports how many via `completed_before`), so an application that has already
written a partial file should discard that output and re-encode from the start
rather than publish a truncated stream.

The reference application writes to a temporary file in the destination
directory, validates each ADTS frame, and publishes atomically only after a
successful `flush`; see `convert/src/lib.rs`. That is the recommended pattern
for file output.

## Memory and long streams

The encoder owns a fixed amount of per-stream state plus at most one partial
input frame and the delay padding. It does not accumulate the encoded stream.
Memory use is therefore flat across a long stream as long as the caller writes
or drops each returned frame and does not keep the whole input buffer alive.

The `frame_index` is a `u32` (about 25,000 hours, or 2.9 years, of 48 kHz audio
at 1024 samples per frame); the internal emitted-frame counter is `u64`. A
single encoder is intended for one stream on one thread. Create independent
encoders for independent streams.

## Known limitations

- Only 44.1/48 kHz, 1–8 channels (mono, stereo, 3.0, 4.0, 5.0, 5.1, 6.1,
  and 7.1), AAC-LC. Rate control is VBR-1 through VBR-7 (default VBR-6) or
  CBR target bitrate; no other object types. The 8-channel 7.1-rear and
  7.1-top-front variants remain crate-internal.
- Transports are ADTS (with optional CRC protection; channel configurations
  1–7 only) and Raw access units (pair with `audio_specific_config()`; all
  reachable layouts, including 6.1 configuration 11); no LATM/LOAS/ADIF
  output.
- Input is interleaved `i16`, or `f32` via `push_f32*` (quantized to the
  16-bit grid) in WAV channel order. No 24-bit input, resampling, downmix,
  or user-defined channel-layout conversion.
- `aac-convert` (library and CLI) supports 1–8 channels: M4A covers every
  layout including 6.1, ADTS covers channel configurations 1–7 only, and
  >2-channel output is audio-only (no loudness/ReplayGain, metadata tags,
  cover art, gapless signalling or album preparation; only `©too` in M4A
  `ilst`, with a per-file notice). The desktop GUI remains mono/stereo.
- No metadata, ID3, or gapless container in the library; applications must
  handle delay/padding.
- Whole-buffer pushes are linear in buffer work but hold the input, feeder
  copy, and all returned frames at once; use bounded chunks to keep peak
  memory low.
- Published on crates.io (current release 2.1.x) under semver; MSRV tracks
  the current stable Rust (see `rust-version` in `rust/Cargo.toml`).
- Licensing is the FDK-AAC license (see `rust/NOTICE` and
  `rust/LICENSE-FDK-AAC`); it is not a general-purpose permissive license, and
  patent authorization is the integrator's responsibility.
- Validation is structural and decoder-based. It is not a perceptual
  equivalence claim; listening review remains a separate step.

## Reference consumer

`rust/convert` (`aac-convert`) is the reference production consumer. The
converter library and CLI support 1–8 channels (M4A for all layouts including
6.1, ADTS for channel configurations 1–7 only; >2-channel output is
audio-only), while the desktop GUI remains mono/stereo. It shows the complete
pattern:

- construct `EncoderConfig` and `Encoder`,
- feed decoded input PCM (FLAC/WAV/AIFF/ALAC-in-M4A) in 8,000-frame chunks
  (`encode_chunks`),
- validate every frame (`adts::validate`),
- write ADTS or mux the raw payload into M4A,
- flush once and write the tail,
- publish through a temporary file only after success,
- map `EncodeError` into application errors.

See `convert/src/lib.rs` and [`convert/README.md`](../convert/README.md). The
application-facing contract, including PCM precision, metadata preservation,
error reporting, atomic publication, and gapless signalling, is in
[`aac-convert-integration-contract.md`](aac-convert-integration-contract.md).
