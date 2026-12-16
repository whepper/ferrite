#![no_main]

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use aac_convert::{convert_file_with_options, ConvertOptions, OutputFormat};
use libfuzzer_sys::fuzz_target;

static SEQUENCE: AtomicU64 = AtomicU64::new(0);

// Fuzz the converter's input side with arbitrary bytes: the input is
// sniffed/parsed as FLAC, WAV, AIFF, or ALAC-in-M4A, then decoded and
// converted. Any panic/abort is a finding; typed `ConvertError`s are the
// expected outcome for malformed data. A stable-toolchain deterministic
// version of this property lives in
// `rust/convert/tests/input_fuzz.rs` and runs in CI.
fuzz_target!(|data: &[u8]| {
    let sequence = SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "ferrite-fuzz-convert-{}-{sequence}",
        std::process::id()
    ));
    if fs::create_dir_all(&dir).is_err() {
        return;
    }
    let input: PathBuf = dir.join("input.bin");
    let output: PathBuf = dir.join("output.m4a");
    if fs::write(&input, data).is_err() {
        let _ = fs::remove_dir_all(&dir);
        return;
    }
    let _ = convert_file_with_options(
        &input,
        &output,
        &ConvertOptions {
            format: OutputFormat::M4a,
            write_tags: true,
            ..Default::default()
        },
    );
    let _ = fs::remove_dir_all(&dir);
});
