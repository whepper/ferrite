//! Deterministic converter input-fuzz regression suite.
//!
//! Stable-toolchain counterpart to `rust/fuzz/fuzz_targets/convert_input.rs`:
//! mutates valid FLAC/WAV/AIFF/ALAC-M4A inputs with a fixed PRNG and drives
//! the same public conversion entry point as the CLI. Every mutated input
//! must either convert or return a typed `ConvertError`; a panic is a test
//! failure. The suite covers all four accepted input containers, truncations,
//! header/size corruption, byte flips, chunk deletion, and trailing garbage.

mod common;

use std::fs;
use std::panic::{catch_unwind, AssertUnwindSafe};

use aac_convert::{convert_file_with_options, ConvertOptions, OutputFormat};
use common::{fixture, temp_output_files, TempDir};

struct XorShift(u64);

impl XorShift {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
}

fn mutate(base: &[u8], rng: &mut XorShift, round: usize) -> Vec<u8> {
    let mut bytes = base.to_vec();
    if bytes.is_empty() {
        return vec![0];
    }
    match round % 6 {
        0 => {
            let cut = (rng.next() as usize) % (bytes.len() + 1);
            bytes.truncate(cut);
        }
        1 => {
            let flips = 1 + (rng.next() as usize % 4);
            for _ in 0..flips {
                let index = (rng.next() as usize) % bytes.len();
                bytes[index] ^= 1 << ((rng.next() as usize) % 8);
            }
        }
        2 => {
            if bytes.len() >= 4 {
                let index = (rng.next() as usize) % (bytes.len() - 3);
                let filler = if rng.next() & 1 == 0 {
                    [0xFF; 4]
                } else {
                    [0x00; 4]
                };
                bytes[index..index + 4].copy_from_slice(&filler);
            }
        }
        3 => {
            let extra = 1 + (rng.next() as usize % 64);
            for _ in 0..extra {
                bytes.push((rng.next() & 0xFF) as u8);
            }
        }
        4 => {
            if bytes.len() > 8 {
                let index = (rng.next() as usize % 32).min(bytes.len() - 4);
                let value = if rng.next() & 1 == 0 {
                    0u32.to_be_bytes()
                } else {
                    u32::MAX.to_be_bytes()
                };
                bytes[index..index + 4].copy_from_slice(&value);
            }
        }
        _ => {
            let index = (rng.next() as usize) % bytes.len();
            let len = (1 + (rng.next() as usize % 16)).min(bytes.len() - index);
            bytes.drain(index..index + len);
        }
    }
    bytes
}

#[test]
fn malformed_input_mutations_never_panic() {
    let cases = [
        ("flac", "boundary-48k-24.flac"),
        ("wav", "mono-441k-16.wav"),
        ("aiff", "mono-441k-16.aiff"),
        ("m4a", "mono-441k-16.m4a"),
    ];
    let directory = TempDir::new("convert-input-fuzz");
    let mut rng = XorShift(0xF00D_BEEF_CAFE_1234);
    let mut total = 0usize;
    for (family, fixture_name) in cases {
        let base = fs::read(fixture(fixture_name)).expect("read committed input fixture");
        for round in 0..24usize {
            let data = mutate(&base, &mut rng, round);
            let input = directory.join(&format!("{family}-{round}.in"));
            let output = directory.join(&format!("{family}-{round}.m4a"));
            fs::write(&input, &data).expect("write mutated input");
            let result = catch_unwind(AssertUnwindSafe(|| {
                convert_file_with_options(
                    &input,
                    &output,
                    &ConvertOptions {
                        format: OutputFormat::M4a,
                        write_tags: true,
                        ..Default::default()
                    },
                )
            }));
            if let Err(payload) = result {
                let message = payload
                    .downcast_ref::<&str>()
                    .map(|s| (*s).to_string())
                    .or_else(|| payload.downcast_ref::<String>().cloned())
                    .unwrap_or_else(|| "non-string panic payload".to_string());
                panic!("{family} mutation {round} panicked: {message}");
            }
            assert!(
                temp_output_files(directory.path()).is_empty(),
                "{family} mutation {round} left a temporary output behind"
            );
            total += 1;
        }
    }
    assert_eq!(total, 96);
}
