# Ferrite — Rust production workspace

This directory is the production Cargo workspace. Product identity,
provenance, and the production-vs-reference boundary are defined in the
root `../README.md`.

Production dependency licenses are inventoried in
[`THIRD-PARTY-NOTICES.md`](THIRD-PARTY-NOTICES.md); codec licensing and
distribution guidance is in the root `../README.md` and `../NOTICE`.

## Folder Structure

### `src`

This directory contains the Rust source files for the `ferrite-aac`
(`ferrite_aac`) encoder library, covering the AAC-LC encoder (the `aac_enc`
module) plus shared DSP/transport modules.

### `convert`

This directory contains the `aac-convert` converter library and
application, supporting single-file and directory-batch conversion of
FLAC, WAV, AIFF, or ALAC-in-M4A input to audio-only M4A or ADTS around
the existing encoder. It accepts 1–8 channels: M4A supports all layouts
including 6.1 and ADTS supports channel configurations 1–7 only;
>2-channel output is audio-only (no loudness/ReplayGain, metadata tags,
cover art, gapless signalling or album preparation, with a per-file
notice), while mono/stereo behavior and output bytes are unchanged. Batch
progress is written live to stderr while machine-readable per-file results
and the final summary stay on stdout; for mono/stereo output cover art can
be embedded, extracted as `cover.jpg`/`cover.png`, or both. The desktop GUI
remains mono/stereo. See `convert/README.md` for the detailed behavior
reference and `docs/user-manual.md` for the end-user guide.

## Using the encoder

Applications use the `ferrite-aac` library directly. See
[`docs/encoder-integration.md`](docs/encoder-integration.md) for the supported
sample rates and channel layouts, PCM requirements, VBR profiles (default
VBR-6, see [`docs/vbr-profiles.md`](docs/vbr-profiles.md)), streaming and
finalization rules, error handling, memory behavior, and known limitations.

A runnable minimal integration is
[`examples/aac_encode_adts.rs`](examples/aac_encode_adts.rs):

```sh
cargo run --release --example aac_encode_adts > example.aac
```

`aac-convert` in `convert/` is the reference production consumer.

## Testing and build

All commands run from this directory (the Cargo workspace root).

See the root `../README.md` (“Build and test”),
[`../docs/validation-lanes.md`](../docs/validation-lanes.md) (the
self-contained contributor command and the oracle-backed release lane),
and `../.github/workflows/ci.yml` for the normal validation workflow, and
`convert/README.md` for the detailed `aac-convert` reference and
`docs/user-manual.md` for the end-user walkthrough. Note: a plain
`cargo test --locked --lib` passes on a fresh checkout — the
external-artifact tests carry `#[ignore]` reasons naming their required
env var/dir and run in the Tier-B/decode-validation lanes with
`--include-ignored`, while the shared Lane A script
(`.github/scripts/run-self-contained-lib-tests.sh`) runs the batch
skipping only the six `r21b_p0b` baseline-monitor tests, which
`ci-baseline-monitor.sh` gates individually.

### Prerequisites

* Install Cargo:
  * `curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh`
* Minimum supported Rust version: 1.99.1
  * `rustup install 1.99.1`
  * `rustup default 1.99.1`

### Example: conversion application

Build the package: `cargo build --package aac-convert`

To run the converter, use: `target/debug/aac-convert --help`

### How to Build the Documentation

* Generate documentation with: `cargo doc`

The C reference/oracle workflow is separate, manual-only, and never part
of normal Rust builds or CI; see the root `../README.md`
(“Production vs reference tooling”) and `../tools/enc-oracle/README.md`
for that workflow.
