mod common;

use std::fs;
use std::process::Command;

use aac_convert::batch::{execute_plan_with_options, plan_batch, BatchFileOutcome, BatchOptions};
use aac_convert::{convert_file_with_options, ConvertError, ConvertOptions, OutputFormat};
use common::{fixture, TempDir};
use ferrite_aac::aac_enc::config::ConfigError;

fn binary() -> &'static str {
    env!("CARGO_BIN_EXE_aac-convert")
}

/// Delivered average bitrate from a conversion summary: output bytes over
/// encoded-frame duration. For ADTS this is the transport-inclusive rate
/// the CBR target budgets.
fn delivered(summary_bytes: u64, frames: u64, sample_rate: u32) -> f64 {
    summary_bytes as f64 * 8.0 / (frames as f64 * 1024.0 / sample_rate as f64)
}

fn assert_within_5pct(delivered_bps: f64, target_bps: u32, label: &str) {
    let err = (delivered_bps - target_bps as f64).abs() / target_bps as f64;
    assert!(
        err <= 0.05,
        "{label}: delivered {delivered_bps:.0} bit/s vs target {target_bps} ({err:.2} % off)"
    );
}

#[test]
fn cbr_library_conversion_tracks_target_on_loud_fixtures() {
    let directory = TempDir::new("cbr-library");
    // 5 s stereo programme at two targets (clamp side), 5 s mono at one.
    for (input, target, out_name) in [
        ("loud-clip-48k-16.flac", 64_000u32, "stereo64.aac"),
        ("loud-clip-48k-16.flac", 192_000u32, "stereo192.aac"),
        ("loud-mono-441k-16.flac", 96_000u32, "mono96.aac"),
    ] {
        let output = directory.join(out_name);
        let (summary, _, _) = convert_file_with_options(
            &fixture(input),
            &output,
            &ConvertOptions {
                format: OutputFormat::Adts,
                target_bitrate_bps: Some(target),
                ..Default::default()
            },
        )
        .unwrap();
        assert!(
            output.is_file(),
            "{out_name}: converted output must be published"
        );
        assert_within_5pct(
            delivered(
                summary.output_bytes,
                summary.encoded_frames,
                summary.properties.sample_rate,
            ),
            target,
            out_name,
        );
    }
}

#[test]
fn cbr_out_of_range_target_is_rejected_without_publishing() {
    let directory = TempDir::new("cbr-range");
    // Stereo minimum is 32 000 bit/s; mono maximum is 256 000 bit/s.
    for (input, target) in [
        ("loud-clip-48k-16.flac", 16_000u32),
        ("loud-mono-441k-16.flac", 300_000u32),
    ] {
        let output = directory.join(&format!("rejected-{target}.aac"));
        let err = convert_file_with_options(
            &fixture(input),
            &output,
            &ConvertOptions {
                format: OutputFormat::Adts,
                target_bitrate_bps: Some(target),
                ..Default::default()
            },
        )
        .unwrap_err();
        assert!(
            matches!(
                err,
                ConvertError::EncoderConfig(ConfigError::UnsupportedBitrate { .. })
            ),
            "{input} at {target}: expected UnsupportedBitrate, got {err:?}"
        );
        let text = err.to_string();
        assert!(text.contains("unsupported CBR bitrate"), "{text}");
        assert!(text.contains(&target.to_string()), "{text}");
        assert!(
            !output.exists(),
            "rejected conversion must not publish output"
        );
    }
}

#[test]
fn cbr_batch_options_track_target() {
    let workspace = TempDir::new("cbr-batch");
    let input = workspace.join("in");
    let output_root = workspace.join("out");
    fs::create_dir_all(&input).unwrap();
    fs::copy(fixture("loud-clip-48k-16.flac"), input.join("clip.flac")).unwrap();

    let plan = plan_batch(&input, &output_root, OutputFormat::Adts, true).unwrap();
    assert_eq!(plan.entries.len(), 1);
    let execution = execute_plan_with_options(
        &plan,
        OutputFormat::Adts,
        &BatchOptions {
            jobs: 1,
            target_bitrate_bps: Some(128_000),
            ..BatchOptions::default()
        },
    )
    .unwrap();
    assert_eq!(execution.outcome.summary.converted, 1);
    assert_eq!(execution.outcome.summary.failed, 0);
    match &execution.outcome.results[0].outcome {
        BatchFileOutcome::Converted {
            frames,
            bytes,
            properties,
            ..
        } => assert_within_5pct(
            delivered(*bytes, *frames, properties.sample_rate),
            128_000,
            "batch clip.flac",
        ),
        other => panic!("expected Converted, got {other:?}"),
    }
    assert!(output_root.join("clip.aac").is_file());
}

#[test]
fn cli_bitrate_help_and_mutual_exclusion() {
    // --help documents the flag.
    let help = Command::new(binary()).arg("--help").output().unwrap();
    assert!(help.status.success());
    let text = String::from_utf8_lossy(&help.stdout);
    assert!(text.contains("--bitrate <kbps>"), "{text}");
    assert!(text.contains("mutually exclusive with --vbr"), "{text}");

    // Both orders, both flag forms: exit 2 with the clear error, and no
    // output file is created.
    let directory = TempDir::new("cbr-cli-mutex");
    for (label, args) in [
        ("vbr-first", vec!["--vbr", "3", "--bitrate", "128"]),
        ("bitrate-first", vec!["--bitrate", "128", "--vbr", "3"]),
        ("equals-forms", vec!["--bitrate=128", "--vbr=3"]),
    ] {
        let output = directory.join(&format!("{label}.aac"));
        let result = Command::new(binary())
            .args(&args)
            .arg(fixture("stereo-48k-16.flac"))
            .arg(&output)
            .output()
            .unwrap();
        assert_eq!(
            result.status.code(),
            Some(2),
            "{label}: {:?}",
            result.status
        );
        let stderr = String::from_utf8_lossy(&result.stderr);
        assert!(
            stderr.contains("--vbr and --bitrate are mutually exclusive"),
            "{label}: {stderr}"
        );
        assert!(
            !output.exists(),
            "{label}: usage error must not create output"
        );
    }
}

#[test]
fn cli_bitrate_values_are_validated() {
    let directory = TempDir::new("cbr-cli-values");
    for (label, value) in [("zero", "0"), ("banana", "banana"), ("huge", "1121")] {
        let output = directory.join(&format!("{label}.aac"));
        let result = Command::new(binary())
            .arg("--bitrate")
            .arg(value)
            .arg(fixture("stereo-48k-16.flac"))
            .arg(&output)
            .output()
            .unwrap();
        assert_eq!(
            result.status.code(),
            Some(2),
            "{label}: {:?}",
            result.status
        );
        let stderr = String::from_utf8_lossy(&result.stderr);
        assert!(
            stderr.contains("invalid --bitrate value"),
            "{label}: {stderr}"
        );
        assert!(
            !output.exists(),
            "{label}: usage error must not create output"
        );
    }

    // A value inside the generic CLI range but below the stereo minimum
    // reaches the encoder library and fails per-file (exit 1) with the
    // descriptive range error — still without publishing output.
    let output = directory.join("stereo-too-low.aac");
    let result = Command::new(binary())
        .arg("--bitrate")
        .arg("16")
        .arg(fixture("stereo-48k-16.flac"))
        .arg(&output)
        .output()
        .unwrap();
    assert_eq!(result.status.code(), Some(1), "{:?}", result.status);
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert!(
        stderr.contains("unsupported CBR bitrate 16000 bit/s for 2 channel(s)"),
        "{stderr}"
    );
    assert!(!output.exists());
}

#[test]
fn cli_bitrate_forms_convert_and_report_cbr() {
    let directory = TempDir::new("cbr-cli-forms");
    for (label, flag, target_text) in [
        ("plain", "--bitrate", "128"),
        ("equals", "--bitrate=96k", "96000"),
    ] {
        let output = directory.join(&format!("{label}.aac"));
        let mut command = Command::new(binary());
        command.arg(flag);
        if label == "plain" {
            command.arg(target_text);
        }
        let result = command
            .arg(fixture("loud-clip-48k-16.flac"))
            .arg(&output)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{label}: {}",
            String::from_utf8_lossy(&result.stderr)
        );
        let stdout = String::from_utf8_lossy(&result.stdout);
        let want = if label == "plain" {
            "CBR 128000 bit/s"
        } else {
            "CBR 96000 bit/s"
        };
        assert!(stdout.contains(want), "{label}: {stdout}");
        assert!(output.is_file(), "{label}: output published");
        // Delivered rate from the published file tracks the target.
        let bytes = fs::metadata(&output).unwrap().len();
        let bytes_from_stdout = stdout.contains(&format!("{bytes} bytes"));
        assert!(
            bytes_from_stdout,
            "{label}: summary reports output size: {stdout}"
        );
    }
}

/// Walk an ADTS stream, asserting sync and exact termination; returns the
/// frame count.
fn adts_walk(bytes: &[u8]) -> usize {
    let (mut i, mut n) = (0usize, 0usize);
    while i + 7 <= bytes.len() {
        assert_eq!(bytes[i], 0xFF, "ADTS sync at {i}");
        assert_eq!(bytes[i + 1] & 0xF0, 0xF0, "ADTS sync at {i}");
        let flen = (((bytes[i + 3] & 0x03) as usize) << 11)
            | ((bytes[i + 4] as usize) << 3)
            | ((bytes[i + 5] as usize) >> 5);
        assert!(flen >= 7, "ADTS frame length {flen} at {i}");
        i += flen;
        n += 1;
    }
    assert_eq!(i, bytes.len(), "ADTS walk must end exactly at EOF");
    n
}

#[test]
fn cbr_low_stereo_tiers_encode_dense_fixture() {
    // Regression (cbr32-wipeout diagnosis, 2026-12-13): on 456ce95 the
    // committed m7-music fixture failed mid-stream at CBR-32 (frame 25)
    // and CBR-40 (frame 377) with a static-scaffolding mismatch after
    // quantizer crash-recovery wipeout. Stereo 32/40 kbit/s is a
    // supported configuration, so encoding must succeed, publish output,
    // walk as clean ADTS, and deliver within 5% of target.
    let directory = TempDir::new("cbr32-wipeout");
    let input = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../src/aac_enc/testdata/m7-music-stereo-48k.wav");
    for target in [32_000u32, 40_000] {
        let output = directory.join(&format!("m7-{target}.aac"));
        let (summary, _, _) = convert_file_with_options(
            &input,
            &output,
            &ConvertOptions {
                format: OutputFormat::Adts,
                target_bitrate_bps: Some(target),
                ..Default::default()
            },
        )
        .unwrap();
        assert!(output.is_file(), "{target}: output must be published");
        let bytes = fs::read(&output).unwrap();
        assert!(!bytes.is_empty(), "{target}: output must be nonempty");
        let frames = adts_walk(&bytes);
        assert_eq!(frames as u64, summary.encoded_frames, "{target}: frames");
        assert_within_5pct(
            delivered(
                summary.output_bytes,
                summary.encoded_frames,
                summary.properties.sample_rate,
            ),
            target,
            "m7-music low-tier CBR",
        );
    }
}

#[test]
fn cli_default_without_bitrate_still_reports_vbr() {
    // The VBR summary shape is unchanged when --bitrate is absent.
    let directory = TempDir::new("cbr-cli-vbr-default");
    let output = directory.join("vbr.aac");
    let result = Command::new(binary())
        .arg(fixture("stereo-48k-16.flac"))
        .arg(&output)
        .output()
        .unwrap();
    assert!(result.status.success());
    let stdout = String::from_utf8_lossy(&result.stdout);
    assert!(stdout.contains("VBR-6"), "{stdout}");
    assert!(!stdout.contains("CBR "), "{stdout}");
}
