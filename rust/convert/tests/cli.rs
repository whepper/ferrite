mod common;

use std::fs;
use std::process::Command;

use common::{fixture, TempDir};

fn binary() -> &'static str {
    env!("CARGO_BIN_EXE_aac-convert")
}

#[test]
fn help_succeeds() {
    let output = Command::new(binary()).arg("--help").output().unwrap();
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.starts_with(&format!("aac-convert {}\n", env!("CARGO_PKG_VERSION"))),
        "help header must carry the application name and version: {stdout}"
    );
    assert!(output.stderr.is_empty(), "help is requested output");
    assert!(
        stdout.contains(
            "Usage: aac-convert [--format adts|m4a] [--vbr 1|2|3|4|5|6|7 | --bitrate <kbps>]"
        ),
        "{stdout}"
    );
    assert!(
        stdout.contains("mutually exclusive with --vbr"),
        "help must document --bitrate/--vbr mutual exclusion: {stdout}"
    );
    assert!(stdout.contains("--no-tags"));
    assert!(stdout.contains("--jobs N"));
    assert!(
        stdout.contains("--jobs <N>"),
        "help must document the batch worker-count flag: {stdout}"
    );
    assert!(
        stdout.contains("1 disables parallel execution"),
        "help must state that one worker means sequential: {stdout}"
    );
    assert!(
        stdout.contains("Batch use only; a single input"),
        "help must state that the flag is batch-only: {stdout}"
    );
    assert!(stdout.contains("--vbr"));
    assert!(stdout.contains("VBR-6"));
    assert!(stdout.contains("16-bit"));
    assert!(stdout.contains("--format m4a"));
    assert!(stdout.contains("--cover-art embedded"));
    assert!(stdout.contains("--cover-art external"));
    assert!(stdout.contains("--cover-art both"));
    assert!(
        stdout.contains("--dither tpdf|none"),
        "help must document the 16-bit reduction policy: {stdout}"
    );
}

#[test]
fn help_documents_32_bit_input_and_dither() {
    let output = Command::new(binary()).arg("--help").output().unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    for needle in [
        "32-bit integer",
        "32-bit float",
        "--dither tpdf",
        "--dither none",
        "Triangular-PDF dither",
        "fixed per-track seed",
    ] {
        assert!(
            stdout.contains(needle),
            "help must document {needle}: {stdout}"
        );
    }
}

#[test]
fn dither_none_is_accepted_and_reported_in_the_notice() {
    let directory = TempDir::new("cli-dither-none");
    let output = directory.join("out.aac");
    let result = Command::new(binary())
        .arg("--dither")
        .arg("none")
        .arg(fixture("float-stereo-48k.wav"))
        .arg(&output)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert!(
        stderr.contains(
            "32-bit float → 16-bit (truncation, no dither) before AAC encoding; low-order \
             source precision is discarded"
        ),
        "{stderr}"
    );
    assert!(output.is_file());
}

#[test]
fn dither_mode_accepts_the_equals_form_and_defaults_to_tpdf() {
    let directory = TempDir::new("cli-dither-default");
    let output = directory.join("out.aac");
    let result = Command::new(binary())
        .arg("--dither=tpdf")
        .arg(fixture("int32-stereo-48k.wav"))
        .arg(&output)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert!(
        stderr.contains("32-bit integer → 16-bit (TPDF dither)"),
        "{stderr}"
    );

    // Omitting the flag selects TPDF, so the two runs are byte-identical.
    let default_output = directory.join("default.aac");
    let result = Command::new(binary())
        .arg(fixture("int32-stereo-48k.wav"))
        .arg(&default_output)
        .output()
        .unwrap();
    assert!(result.status.success());
    assert_eq!(
        fs::read(&output).unwrap(),
        fs::read(&default_output).unwrap(),
        "the default reduction must be TPDF"
    );
}

#[test]
fn missing_and_invalid_dither_values_are_usage_errors() {
    let result = Command::new(binary()).arg("--dither").output().unwrap();
    assert_eq!(result.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&result.stderr).contains("--dither requires"));

    let directory = TempDir::new("cli-bad-dither");
    let output = directory.join("out.aac");
    let result = Command::new(binary())
        .arg("--dither")
        .arg("rectangular")
        .arg(fixture("stereo-48k-16.flac"))
        .arg(&output)
        .output()
        .unwrap();
    assert_eq!(result.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert!(stderr.contains("invalid dither mode"), "{stderr}");
    assert!(!output.exists());
}

#[test]
fn missing_and_invalid_resample_values_are_usage_errors() {
    let result = Command::new(binary()).arg("--resample").output().unwrap();
    assert_eq!(result.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&result.stderr).contains("--resample requires"));

    let directory = TempDir::new("cli-bad-resample");
    let output = directory.join("out.aac");
    for value in ["96000", "AUTO", "auto ", ""] {
        let result = Command::new(binary())
            .arg(format!("--resample={value}"))
            .arg(fixture("stereo-48k-16.flac"))
            .arg(&output)
            .output()
            .unwrap();
        assert_eq!(result.status.code(), Some(2), "{value:?}");
        let stderr = String::from_utf8_lossy(&result.stderr);
        assert!(
            stderr.contains("invalid resample mode"),
            "{value:?}: {stderr}"
        );
        assert!(!output.exists(), "{value:?}");
    }
}

#[test]
fn resample_flag_accepts_both_forms_and_reaches_the_conversion() {
    let directory = TempDir::new("cli-resample-forms");
    let hires = fixture("hires-stereo-96k-24.wav");
    for (index, flag) in [
        vec!["--resample", "auto"],
        vec!["--resample=auto"],
        vec!["--resample", "48000"],
    ]
    .into_iter()
    .enumerate()
    {
        let output = directory.join(&format!("out-{index}.aac"));
        let mut command = Command::new(binary());
        command
            .args(&flag)
            .arg("--format")
            .arg("adts")
            .arg(&hires)
            .arg(&output);
        let result = command.output().unwrap();
        assert!(result.status.success(), "{flag:?}: {result:?}");
        let stderr = String::from_utf8_lossy(&result.stderr);
        assert!(
            stderr.contains("96000 Hz \u{2192} 48000 Hz (resampled)"),
            "{flag:?}: {stderr}"
        );
    }
}

#[test]
fn version_reports_package_version_on_stdout() {
    for flag in ["--version", "-V"] {
        let output = Command::new(binary()).arg(flag).output().unwrap();
        assert!(output.status.success(), "{flag} must succeed");
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            format!("aac-convert {}\n", env!("CARGO_PKG_VERSION")),
            "{flag}"
        );
        assert!(
            output.stderr.is_empty(),
            "version output must not go to stderr: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

#[test]
fn missing_paths_is_a_usage_error() {
    let output = Command::new(binary()).output().unwrap();
    assert_eq!(output.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("expected exactly one input path and one output path"));
}

#[test]
fn converts_one_file() {
    let directory = TempDir::new("cli");
    let output = directory.join("out.aac");
    let result = Command::new(binary())
        .arg(fixture("stereo-48k-16.flac"))
        .arg(&output)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    let stdout = String::from_utf8_lossy(&result.stdout);
    assert!(stdout.contains("converted"));
    assert!(
        !stdout.contains(&format!("aac-convert {}", env!("CARGO_PKG_VERSION"))),
        "the version banner must stay off stdout: {stdout}"
    );
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert_eq!(
        stderr,
        format!("aac-convert {}\n", env!("CARGO_PKG_VERSION")),
        "normal execution identifies itself on stderr"
    );
    assert!(output.is_file());
}

#[test]
fn conversion_failure_is_nonzero_and_actionable() {
    let directory = TempDir::new("cli-failure");
    let output = directory.join("out.aac");
    let input = fixture("three-channel-48k-16.flac");
    let result = Command::new(binary())
        .arg(&input)
        .arg(&output)
        .output()
        .unwrap();
    assert_eq!(result.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert!(
        stderr.contains(&format!("error: {}:", input.display())),
        "stderr must identify the input: {stderr}"
    );
    assert!(stderr.contains("unsupported channel count 3"));
    assert!(!output.exists());
}

#[test]
fn accepts_24_bit_with_single_precision_warning() {
    let directory = TempDir::new("cli-24bit");
    let output = directory.join("out.aac");
    let result = Command::new(binary())
        .arg(fixture("stereo-48k-24.flac"))
        .arg(&output)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    // ADTS carries no tags: just the startup banner and the precision notice
    // (`warning: <input>: <message>` per CLI convention).
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert!(
        stderr.starts_with(&format!("aac-convert {}\n", env!("CARGO_PKG_VERSION"))),
        "{stderr}"
    );
    let warnings: Vec<&str> = stderr
        .lines()
        .filter(|line| line.starts_with("warning: "))
        .collect();
    assert_eq!(warnings.len(), 1, "{stderr}");
    assert!(
        stderr.contains(
            "24-bit → 16-bit (TPDF dither) before AAC encoding; low-order source precision is \
             replaced by deterministic dither noise"
        ),
        "{stderr}"
    );
    assert!(output.is_file());
}

#[test]
fn m4a_extension_selects_m4a_output() {
    let directory = TempDir::new("cli-m4a-extension");
    let output = directory.join("out.m4a");
    let result = Command::new(binary())
        .arg(fixture("stereo-48k-16.flac"))
        .arg(&output)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    let stdout = String::from_utf8_lossy(&result.stdout);
    assert!(stdout.contains("M4A"));
    let bytes = std::fs::read(&output).unwrap();
    assert_eq!(&bytes[4..8], b"ftyp");
}

#[test]
fn explicit_format_overrides_extension() {
    let directory = TempDir::new("cli-format-override");
    let output = directory.join("out.m4a");
    let result = Command::new(binary())
        .arg("--format")
        .arg("adts")
        .arg(fixture("stereo-48k-16.flac"))
        .arg(&output)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    let bytes = std::fs::read(&output).unwrap();
    assert_eq!(bytes[0], 0xFF);
    assert_eq!(bytes[1] & 0xF0, 0xF0);
}

#[test]
fn explicit_m4a_format_can_use_any_extension() {
    let directory = TempDir::new("cli-format-m4a");
    let output = directory.join("out.aac");
    let result = Command::new(binary())
        .arg("--format=m4a")
        .arg(fixture("stereo-48k-16.flac"))
        .arg(&output)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    let bytes = std::fs::read(&output).unwrap();
    assert_eq!(&bytes[4..8], b"ftyp");
}

#[test]
fn invalid_format_is_a_usage_error() {
    let directory = TempDir::new("cli-bad-format");
    let output = directory.join("out.m4a");
    let result = Command::new(binary())
        .arg("--format")
        .arg("wav")
        .arg(fixture("stereo-48k-16.flac"))
        .arg(&output)
        .output()
        .unwrap();
    assert_eq!(result.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&result.stderr).contains("invalid output format"));
    assert!(!output.exists());
}

#[test]
fn missing_format_value_is_a_usage_error() {
    let result = Command::new(binary()).arg("--format").output().unwrap();
    assert_eq!(result.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&result.stderr).contains("--format requires"));
}

#[test]
fn missing_cover_art_value_is_a_usage_error() {
    let result = Command::new(binary()).arg("--cover-art").output().unwrap();
    assert_eq!(result.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&result.stderr).contains("--cover-art requires"));
}

#[test]
fn invalid_cover_art_value_is_a_usage_error() {
    let directory = TempDir::new("cli-bad-cover-art");
    let output = directory.join("out.m4a");
    let result = Command::new(binary())
        .arg("--cover-art")
        .arg("sidecar")
        .arg(fixture("stereo-48k-16.flac"))
        .arg(&output)
        .output()
        .unwrap();
    assert_eq!(result.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&result.stderr).contains("invalid cover-art mode"));
    assert!(!output.exists());
}

#[test]
fn default_vbr_is_six_and_reported() {
    let directory = TempDir::new("cli-vbr-default");
    let output = directory.join("out.aac");
    let result = Command::new(binary())
        .arg(fixture("stereo-48k-16.flac"))
        .arg(&output)
        .output()
        .unwrap();
    assert!(result.status.success());
    let stdout = String::from_utf8_lossy(&result.stdout);
    assert!(stdout.contains("VBR-6"), "{stdout}");
    assert!(stdout.contains("20000 Hz"), "{stdout}");
    assert!(output.is_file());
}

#[test]
fn explicit_vbr_selection_works_for_all_profiles() {
    for vbr in ["1", "2", "3", "4", "5", "6"] {
        for (fixture_name, mono) in [("stereo-48k-16.flac", false), ("mono-441k-16.flac", false)] {
            let _ = mono;
            let directory = TempDir::new(&format!("cli-vbr-{vbr}"));
            let output = directory.join("out.aac");
            let result = Command::new(binary())
                .arg("--vbr")
                .arg(vbr)
                .arg(fixture(fixture_name))
                .arg(&output)
                .output()
                .unwrap();
            assert!(
                result.status.success(),
                "vbr {vbr} {fixture_name}: {}",
                String::from_utf8_lossy(&result.stderr)
            );
            let stdout = String::from_utf8_lossy(&result.stdout);
            assert!(stdout.contains(&format!("VBR-{vbr}")), "{stdout}");
            assert!(output.is_file());
        }
    }
}

#[test]
fn explicit_vbr_equals_form_reports_profile() {
    let directory = TempDir::new("cli-vbr-eq");
    let output = directory.join("out.aac");
    let result = Command::new(binary())
        .arg("--vbr=5")
        .arg(fixture("stereo-48k-16.flac"))
        .arg(&output)
        .output()
        .unwrap();
    assert!(result.status.success());
    assert!(String::from_utf8_lossy(&result.stdout).contains("VBR-5"));
}

#[test]
fn invalid_vbr_is_a_usage_error() {
    for bad in ["0", "8", "vbr", "high"] {
        let directory = TempDir::new("cli-bad-vbr");
        let output = directory.join("out.aac");
        let result = Command::new(binary())
            .arg("--vbr")
            .arg(bad)
            .arg(fixture("stereo-48k-16.flac"))
            .arg(&output)
            .output()
            .unwrap();
        assert_eq!(result.status.code(), Some(2), "vbr {bad}");
        assert!(
            String::from_utf8_lossy(&result.stderr).contains("invalid --vbr value"),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert!(!output.exists());
    }
    // Missing value is also a usage error.
    let result = Command::new(binary()).arg("--vbr").output().unwrap();
    assert_eq!(result.status.code(), Some(2));
}

#[test]
fn vbr_mono_and_stereo_report_nominal_bitrates() {
    // Mono VBR-1 nominal 32 kbit/s; stereo VBR-1 nominal 40 kbit/s.
    let directory = TempDir::new("cli-vbr-mono");
    let output = directory.join("out.aac");
    let result = Command::new(binary())
        .arg("--vbr")
        .arg("1")
        .arg(fixture("mono-441k-16.flac"))
        .arg(&output)
        .output()
        .unwrap();
    assert!(result.status.success());
    let stdout = String::from_utf8_lossy(&result.stdout);
    assert!(stdout.contains("VBR-1"), "{stdout}");
    assert!(stdout.contains("32000 bit/s"), "{stdout}");

    let directory = TempDir::new("cli-vbr-stereo");
    let output = directory.join("out.aac");
    let result = Command::new(binary())
        .arg("--vbr")
        .arg("1")
        .arg(fixture("stereo-48k-16.flac"))
        .arg(&output)
        .output()
        .unwrap();
    assert!(result.status.success());
    let stdout = String::from_utf8_lossy(&result.stdout);
    assert!(stdout.contains("40000 bit/s"), "{stdout}");
}

// ---------------------------------------------------------------------------
// Phase 3 perceptual models: engine-aware defaults and opt-outs
//
// FPE — the production lane — runs both models **by default** since the
// perceptual-default decision of 2026-12-09 (`tonality = 1`, `ath@96`). Q31 stays
// exactly as the reference engine always did, and an explicit request for either
// model on Q31 is refused. These tests pin the default per engine, every opt-out
// spelling, the conflicts between them, and the fact that an opt-out restores
// the pre-decision bytes.
// ---------------------------------------------------------------------------

/// Run one conversion and return (stdout, stderr, exit code, output bytes).
fn convert_with(label: &str, extra: &[&str]) -> (String, String, Option<i32>, Option<Vec<u8>>) {
    let directory = TempDir::new(label);
    let output = directory.join("out.aac");
    let mut command = Command::new(binary());
    for argument in extra {
        command.arg(argument);
    }
    let result = command
        .arg(fixture("stereo-48k-16.flac"))
        .arg(&output)
        .output()
        .unwrap();
    (
        String::from_utf8_lossy(&result.stdout).into_owned(),
        String::from_utf8_lossy(&result.stderr).into_owned(),
        result.status.code(),
        fs::read(&output).ok(),
    )
}

/// The success summary of a conversion that must have succeeded.
fn successful(label: &str, extra: &[&str]) -> (String, Vec<u8>) {
    let (stdout, stderr, code, bytes) = convert_with(label, extra);
    assert_eq!(
        code,
        Some(0),
        "args {extra:?} must succeed; stderr: {stderr}"
    );
    (
        stdout,
        bytes.expect("a successful conversion writes its output"),
    )
}

#[test]
fn help_documents_the_perceptual_flags() {
    let output = Command::new(binary()).arg("--help").output().unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    for needle in [
        "--tonality",
        "--ath",
        "--no-ath",
        "--ath-lref",
        "--no-perceptual",
        "Perceptual models",
        "FPE only",
        "OFF by default",
    ] {
        assert!(
            stdout.contains(needle),
            "help must document {needle}: {stdout}"
        );
    }
}

/// The defaults are a function of the engine: since OD-42 (2026-12-18)
/// both engines default both models off (under OD-38 the FPE default named
/// both models — superseded expectation retained in git history).
#[test]
fn perceptual_defaults_are_engine_aware() {
    let (fpe_out, fpe) = successful("cli-perceptual-default-fpe", &[]);
    assert!(
        fpe_out.contains("(FPE)"),
        "the FPE default must claim no model since OD-42: {fpe_out}"
    );

    let (q31_out, q31) = successful("cli-perceptual-default-q31", &["--engine", "q31"]);
    assert!(
        q31_out.contains("(Q31)"),
        "the Q31 default must claim no model: {q31_out}"
    );

    // The explicit spelling of the Q31 default must agree byte for byte.
    let (_, q31_explicit) = successful(
        "cli-perceptual-default-q31-explicit",
        &["--engine", "q31", "--tonality", "0", "--no-ath"],
    );
    assert_eq!(
        q31, q31_explicit,
        "--engine q31 must ignore the explicit no-op opt-outs"
    );
    assert_ne!(
        fpe, q31,
        "the two engines must produce different streams by default"
    );
}

/// `--no-perceptual` is the one-flag opt-out to baseline FPE, and it is exactly
/// equivalent to spelling the opt-out flag by flag.
#[test]
fn no_perceptual_reproduces_baseline_fpe() {
    let (no_perceptual_out, no_perceptual) =
        successful("cli-perceptual-optout", &["--no-perceptual"]);
    let (spelled_out_out, spelled_out) = successful(
        "cli-perceptual-optout-spelled",
        &["--tonality", "0", "--no-ath"],
    );
    assert_eq!(
        no_perceptual, spelled_out,
        "--no-perceptual and --tonality 0 --no-ath must be the same output"
    );
    for out in [&no_perceptual_out, &spelled_out_out] {
        assert!(
            out.contains("(FPE)"),
            "the full opt-out must not claim a model: {out}"
        );
    }
    // Since OD-42 the opt-out *is* the default, so the two encodings are
    // byte-identical (superseded OD-38 expectation retained verbatim:
    // `assert_ne!(no_perceptual, default)` with the comment "it is genuinely
    // different from the default, which is what makes the opt-out meaningful").
    let (_, default) = successful("cli-perceptual-optout-ref", &[]);
    assert_eq!(no_perceptual, default);
}

/// `--ath --tonality 0` disables the tonality model only; the explicit ATH
/// opt-in stays on. This is the behaviour that keeps the flag's historical
/// meaning intact. (Under OD-38 the ATH was on by default and `--tonality 0`
/// alone sufficed; since OD-42 it is off unless opted in.)
#[test]
fn tonality_zero_disables_only_tonality() {
    let (out, bytes) = successful("cli-perceptual-ton0", &["--ath", "--tonality", "0"]);
    assert!(
        out.contains("(FPE+ath@96)"),
        "disabling tonality must leave the ATH active and named: {out}"
    );
    let (_, default) = successful("cli-perceptual-ton0-ref", &[]);
    assert_ne!(bytes, default, "tonality 0 must change the default stream");
}

/// `--tonality 1 --no-ath` disables the ATH only (tonality explicitly on),
/// and it is a distinct state from the full opt-out. (Under OD-38 tonality
/// was on by default and `--no-ath` alone sufficed; since OD-42 it is off
/// unless opted in.)
#[test]
fn no_ath_disables_only_the_ath() {
    let (out, bytes) = successful("cli-perceptual-noath", &["--tonality", "1", "--no-ath"]);
    assert!(
        out.contains("(FPE+tonality=1)"),
        "the ATH must be gone and tonality kept: {out}"
    );
    let (_, default) = successful("cli-perceptual-noath-ref", &[]);
    assert_ne!(bytes, default);
    let (_, no_perceptual) = successful("cli-perceptual-noath-ref2", &["--no-perceptual"]);
    assert_ne!(bytes, no_perceptual);
}

/// The level reference is a real knob: with ATH opted in, its default is 96,
/// an explicit 96 is the identity, and any other value changes both the label
/// and the stream. (Since OD-42 the ATH is off unless `--ath` is given, and
/// `--ath-lref` alone is a usage error.)
#[test]
fn level_reference_is_reported_and_applied() {
    let (_, default) = successful("cli-perceptual-lref-ref", &["--ath"]);
    let (_, explicit_default) =
        successful("cli-perceptual-lref-96", &["--ath", "--ath-lref", "96"]);
    assert_eq!(
        default, explicit_default,
        "--ath-lref 96 is the ATH default level and must be the identity"
    );

    let (out, custom) = successful("cli-perceptual-lref-108", &["--ath", "--ath-lref", "108"]);
    assert!(
        out.contains("(FPE+ath@108)"),
        "a custom level reference must be named: {out}"
    );
    assert_ne!(default, custom);
    assert_eq!(
        custom,
        successful("cli-perceptual-lref-108-eq", &["--ath", "--ath-lref=108"]).1,
        "the =value form must behave identically"
    );
}

/// `--ath` is the FPE opt-in since OD-42 (superseded OD-38 premise retained
/// verbatim: "`--ath` is already the FPE default, so asking for it changes
/// nothing"). Asking for it must change the stream vs the both-off default,
/// be *accepted*, and be idempotent against spelling its companion defaults
/// out (`--tonality 0`, `--ath-lref 96`).
#[test]
fn explicit_ath_is_idempotent_on_fpe() {
    let (_, default) = successful("cli-perceptual-ath-ref", &[]);
    let (out, explicit) = successful("cli-perceptual-ath", &["--ath"]);
    assert_ne!(
        default, explicit,
        "--ath opt-in must differ from the both-off default"
    );
    assert!(out.contains("(FPE+ath@96)"), "{out}");
    assert_eq!(
        explicit,
        successful("cli-perceptual-ath-spelled", &["--ath", "--tonality", "0"]).1,
        "explicit tonality 0 must not change the --ath arm"
    );
    assert_eq!(
        explicit,
        successful("cli-perceptual-ath-lref96", &["--ath", "--ath-lref", "96"]).1,
        "explicit --ath-lref 96 must not change the --ath arm"
    );
}

/// Q31 is the numerical reference: it ignores both models, so an explicit
/// request is a usage error rather than a silently inert flag.
#[test]
fn perceptual_flags_are_rejected_on_the_q31_engine() {
    for extra in [
        vec!["--engine", "q31", "--ath"],
        vec!["--engine", "q31", "--tonality", "0.25"],
        vec!["--tonality=1", "--engine=q31"],
        vec!["--engine", "q31", "--ath-lref", "80"],
    ] {
        let (_, stderr, code, bytes) = convert_with("cli-perceptual-q31-reject", &extra);
        assert_eq!(code, Some(2), "args {extra:?} must be a usage error");
        assert!(
            stderr.contains("FPE-only") && stderr.contains("--engine q31"),
            "args {extra:?} must explain the constraint: {stderr}"
        );
        assert!(
            bytes.is_none(),
            "args {extra:?} must not write output: a refused combination produced a file"
        );
    }
}

/// The opt-out flags contradict each other and the full opt-out contradicts
/// every explicit perceptual flag; all of it is refused instead of resolved by
/// silent precedence.
#[test]
fn opt_out_conflicts_are_usage_errors() {
    for (extra, needle) in [
        (vec!["--ath", "--no-ath"], "--ath and --no-ath conflict"),
        (
            vec!["--ath-lref", "108", "--no-ath"],
            "--ath-lref requires the ATH to be on",
        ),
        (
            vec!["--ath-lref=108", "--no-perceptual"],
            "--no-perceptual conflicts",
        ),
        (
            vec!["--no-perceptual", "--ath"],
            "--no-perceptual conflicts",
        ),
        (
            vec!["--no-perceptual", "--tonality", "1"],
            "--no-perceptual conflicts",
        ),
        (
            vec!["--no-perceptual", "--no-ath"],
            "--no-perceptual conflicts",
        ),
        (
            vec!["--no-perceptual", "--ath-lref", "96"],
            "--no-perceptual conflicts",
        ),
    ] {
        let (_, stderr, code, bytes) = convert_with("cli-perceptual-conflict", &extra);
        assert_eq!(code, Some(2), "args {extra:?} must be a usage error");
        assert!(
            stderr.contains(needle),
            "args {extra:?} must report {needle}: {stderr}"
        );
        assert!(bytes.is_none(), "args {extra:?} must not write output");
    }
}

#[test]
fn invalid_perceptual_values_are_usage_errors() {
    for (extra, needle) in [
        (vec!["--tonality", "1.5"], "invalid --tonality value"),
        (vec!["--tonality", "-0.1"], "invalid --tonality value"),
        (vec!["--tonality", "nan"], "invalid --tonality value"),
        (vec!["--tonality", "loud"], "invalid --tonality value"),
        (vec!["--ath-lref", "nan"], "invalid --ath-lref value"),
        (vec!["--ath-lref", "inf"], "invalid --ath-lref value"),
        (vec!["--ath-lref", "eighty"], "invalid --ath-lref value"),
    ] {
        let (_, stderr, code, bytes) = convert_with("cli-perceptual-bad", &extra);
        assert_eq!(code, Some(2), "args {extra:?} must be a usage error");
        assert!(
            stderr.contains(needle),
            "args {extra:?} must report {needle}: {stderr}"
        );
        assert!(bytes.is_none(), "args {extra:?} must not write output");
    }
    // A separated option missing its value is also a usage error.
    for flag in ["--tonality", "--ath-lref"] {
        let result = Command::new(binary()).arg(flag).output().unwrap();
        assert_eq!(result.status.code(), Some(2), "{flag} without a value");
    }
}

/// The batch header (and therefore `--dry-run`) names the active models, so a
/// planned A/B run is identifiable before anything is encoded.
#[test]
fn batch_header_names_the_active_models() {
    let directory = TempDir::new("cli-perceptual-batch");
    let input = directory.join("in");
    let output = directory.join("out");
    fs::create_dir(&input).unwrap();
    fs::copy(fixture("stereo-48k-16.flac"), input.join("track.flac")).unwrap();

    for (extra, needle) in [
        // Since OD-42 the default names neither model (bare label), exactly
        // like the explicit full opt-out; superseded OD-38 expectation:
        // plain `--dry-run` printed ", FPE+tonality=1+ath@96, ".
        (vec!["--dry-run"], ", FPE, ".to_string()),
        (vec!["--dry-run", "--no-perceptual"], ", FPE, ".to_string()),
        (
            vec!["--dry-run", "--tonality", "1", "--no-ath"],
            ", FPE+tonality=1, ".to_string(),
        ),
        (
            vec!["--dry-run", "--ath", "--tonality", "0.5"],
            "FPE+tonality=0.5+ath@96".to_string(),
        ),
        (vec!["--dry-run", "--engine", "q31"], ", Q31, ".to_string()),
    ] {
        let mut command = Command::new(binary());
        for argument in &extra {
            command.arg(argument);
        }
        let result = command.arg(&input).arg(&output).output().unwrap();
        assert!(
            result.status.success(),
            "args {extra:?}: {}",
            String::from_utf8_lossy(&result.stderr)
        );
        let stdout = String::from_utf8_lossy(&result.stdout);
        assert!(
            stdout.contains(&needle),
            "args {extra:?} must print {needle} in the header: {stdout}"
        );
        assert!(
            stdout.contains("dry-run"),
            "args {extra:?} must stay a dry run: {stdout}"
        );
    }
    assert!(
        !output.exists(),
        "a dry run must not create the output root"
    );
}

#[test]
fn no_loudness_flag_is_documented_in_help() {
    let output = Command::new(binary()).arg("--help").output().unwrap();
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("--no-loudness"), "{stdout}");
}

#[test]
fn no_loudness_flag_omits_loudness_atoms_but_keeps_tags() {
    let directory = TempDir::new("cli-no-loudness");
    let output = directory.join("out.m4a");
    let result = Command::new(binary())
        .arg("--format")
        .arg("m4a")
        .arg("--no-loudness")
        .arg(fixture("loud-tone-48k-16.flac"))
        .arg(&output)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let bytes = fs::read(&output).unwrap();
    assert!(
        !bytes.windows(b"REPLAYGAIN_".len()).any(|w| w == b"REPLAYGAIN_"),
        "no ReplayGain atoms expected"
    );
    assert!(
        !bytes.windows(b"iTunNORM".len()).any(|w| w == b"iTunNORM"),
        "no iTunNORM atom expected"
    );
    assert!(
        bytes.windows(b"iTunSMPB".len()).any(|w| w == b"iTunSMPB"),
        "gapless signalling must remain"
    );
}

#[test]
fn no_loudness_flag_in_batch_mode_omits_loudness_atoms() {
    let directory = TempDir::new("cli-no-loudness-batch");
    let input = directory.join("in");
    fs::create_dir(&input).unwrap();
    fs::copy(fixture("loud-tone-48k-16.flac"), input.join("a.flac")).unwrap();
    fs::copy(fixture("loud-quiet-48k-16.flac"), input.join("b.flac")).unwrap();
    let output = directory.join("out");
    let result = Command::new(binary())
        .arg("--no-loudness")
        .arg(&input)
        .arg(&output)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    for name in ["a.m4a", "b.m4a"] {
        let bytes = fs::read(output.join(name)).unwrap();
        assert!(
            !bytes.windows(b"REPLAYGAIN_".len()).any(|w| w == b"REPLAYGAIN_"),
            "{name}: no ReplayGain atoms expected"
        );
        assert!(
            !bytes.windows(b"iTunNORM".len()).any(|w| w == b"iTunNORM"),
            "{name}: no iTunNORM atom expected"
        );
        assert!(
            bytes.windows(b"iTunSMPB".len()).any(|w| w == b"iTunSMPB"),
            "{name}: gapless signalling must remain"
        );
    }
}
