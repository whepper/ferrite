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
```

`encode_api` drives `Encoder::new` / `push` / `push_f32` / `flush` with
fuzzed configuration bytes and fuzzed PCM payloads across both transports,
both psychoacoustic engines, all VBR profiles and CBR targets, asserting
well-formed ADTS headers (syncword + frame_length) or Raw payload identity,
and that unaligned input is rejected without poisoning the encoder.

A stable-toolchain deterministic equivalent runs in CI as
`tests/stress_api.rs` (`cargo test --locked --test stress_api`).
