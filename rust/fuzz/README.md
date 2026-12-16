# Fuzz targets for ferrite-aac

libFuzzer targets for the public encoder API. Not part of the Cargo
workspace; requires a nightly toolchain.

## Setup

```sh
cargo install cargo-fuzz
rustup toolchain install nightly --profile minimal
rustup component add rust-src --toolchain nightly
```

## Run

```sh
cd rust/fuzz
cargo +nightly fuzz run encode_api -- -max_total_time=900
cargo +nightly fuzz run convert_input -- -max_total_time=900
```

`encode_api` drives `Encoder::new` / `push` / `push_f32` / `flush` with
fuzzed configuration bytes and fuzzed PCM payloads across both transports,
both psychoacoustic engines, all VBR profiles and CBR targets, asserting
well-formed ADTS headers (syncword + frame_length) or Raw payload identity,
and that unaligned input is rejected without poisoning the encoder.

`convert_input` feeds arbitrary bytes through the public `aac-convert` input
path (format sniffing, FLAC/WAV/AIFF/ALAC-M4A parsing, decoding, tag/cover
metadata, and conversion) so malformed inputs must yield typed errors rather
than panics, hangs, or silent successes.

Stable-toolchain deterministic counterparts run in CI:
`tests/stress_api.rs` (`cargo test --locked --test stress_api`) and
`rust/convert/tests/input_fuzz.rs` (`cargo test --locked -p aac-convert --test input_fuzz`).
The decoder-in-the-loop waveform property matrix is
`rust/tests/decoded_fidelity.rs::decoder_in_the_loop_property_matrix`
(requires `ffmpeg`; run in CI's `independent-m4a-verify` job).
