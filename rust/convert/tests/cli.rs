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
        stdout.contains("Usage: aac-convert [--format adts|m4a] [--vbr 1|2|3|4|5|6]"),
        "{stdout}"
    );
    assert!(stdout.contains("--no-tags"));
    assert!(stdout.contains("--jobs N"));
    assert!(stdout.contains("--vbr"));
    assert!(stdout.contains("VBR-6"));
    assert!(stdout.contains("16-bit"));
    assert!(stdout.contains("--format m4a"));
    assert!(stdout.contains("--cover-art embedded"));
    assert!(stdout.contains("--cover-art external"));
    assert!(stdout.contains("--cover-art both"));
}

#[test]
fn version_reports_package_version_on_stderr() {
    for flag in ["--version", "-V"] {
        let output = Command::new(binary()).arg(flag).output().unwrap();
        assert!(output.status.success(), "{flag} must succeed");
        assert_eq!(
            String::from_utf8_lossy(&output.stderr),
            format!("aac-convert {}\n", env!("CARGO_PKG_VERSION")),
            "{flag}"
        );
        assert!(
            output.stdout.is_empty(),
            "version output must never pollute stdout: {}",
            String::from_utf8_lossy(&output.stdout)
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
            "24-bit FLAC input is truncated to 16-bit PCM (arithmetic right shift, no dithering) \
             before AAC encoding; low-order source precision is discarded"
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
    for bad in ["0", "7", "vbr", "high"] {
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
// Phase 3 perceptual flags (--tonality / --ath / --ath-lref)
//
// Both models are FPE-only, opt-in and default-off. These tests pin the three
// properties the flags must have: they are inert when omitted, they reach the
// encoder when given, and the invalid combinations are refused rather than
// silently ignored (the silent-no-op failure mode is exactly what makes a
// default-off feature untestable).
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

#[test]
fn help_documents_the_perceptual_flags() {
    let output = Command::new(binary()).arg("--help").output().unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    for needle in [
        "--tonality",
        "--ath-lref",
        "--ath",
        "Perceptual models",
        "FPE only",
        "default off",
    ] {
        assert!(
            stdout.contains(needle),
            "help must document {needle}: {stdout}"
        );
    }
}

/// Omitted flags (and explicitly-default ones) are byte-identical to the
/// historical tool: the models are off unless asked for.
#[test]
fn perceptual_flags_default_off_is_byte_identical() {
    let (_, _, _, off) = convert_with("cli-perceptual-off", &[]);
    let off = off.expect("default conversion writes output");
    let (_, _, _, explicit_zero) = convert_with("cli-perceptual-zero", &["--tonality", "0"]);
    assert_eq!(
        off,
        explicit_zero.expect("--tonality 0 writes output"),
        "--tonality 0 must be the documented default, not merely similar"
    );
    // The Q31 arm is untouched by the feature's existence.
    let (_, _, _, q31) = convert_with("cli-perceptual-q31", &["--engine", "q31"]);
    let (_, _, _, q31_zero) = convert_with(
        "cli-perceptual-q31-zero",
        &["--engine", "q31", "--tonality", "0"],
    );
    assert_eq!(
        q31.expect("q31 writes output"),
        q31_zero.expect("q31 with an inactive model writes output"),
        "--tonality 0 must leave the Q31 reference arm untouched"
    );
}

/// Each flag must actually reach the encoder: a flag that parses but does
/// nothing is the one failure this feature class cannot afford.
#[test]
fn perceptual_flags_change_the_stream_and_are_reported() {
    let (off_out, _, _, off) = convert_with("cli-perceptual-ref", &[]);
    let off = off.expect("default conversion writes output");
    assert!(
        off_out.contains("(FPE)"),
        "the inactive summary must not claim a model: {off_out}"
    );

    let (ton_out, _, code, ton) = convert_with("cli-perceptual-ton", &["--tonality", "0.5"]);
    assert_eq!(code, Some(0), "tonality conversion must succeed: {ton_out}");
    assert!(
        ton_out.contains("FPE+tonality=0.5"),
        "the summary must name the active model: {ton_out}"
    );
    assert_ne!(off, ton.expect("tonality conversion writes output"));

    let (ath_out, _, code, ath) = convert_with("cli-perceptual-ath", &["--ath"]);
    assert_eq!(code, Some(0), "ATH conversion must succeed: {ath_out}");
    assert!(
        ath_out.contains("FPE+ath@96"),
        "the summary must name the model and its level reference: {ath_out}"
    );
    let ath = ath.expect("ATH conversion writes output");
    assert_ne!(off, ath);

    // The level reference is a real knob, not decoration.
    let (lref_out, _, code, lref80) =
        convert_with("cli-perceptual-ath80", &["--ath", "--ath-lref", "80"]);
    assert_eq!(code, Some(0));
    assert!(lref_out.contains("FPE+ath@80"), "{lref_out}");
    assert_ne!(ath, lref80.expect("ATH@80 conversion writes output"));

    // Both models together compose and are both named.
    let (both_out, _, code, _) = convert_with(
        "cli-perceptual-both",
        &["--tonality=0.25", "--ath", "--ath-lref=100"],
    );
    assert_eq!(code, Some(0));
    assert!(
        both_out.contains("FPE+tonality=0.25+ath@100"),
        "both models must be named together: {both_out}"
    );
}

/// Q31 is the numerical reference: it ignores both models, so asking for them
/// is a usage error rather than a silently inert flag.
#[test]
fn perceptual_flags_are_rejected_on_the_q31_engine() {
    for extra in [
        vec!["--engine", "q31", "--ath"],
        vec!["--engine", "q31", "--tonality", "0.25"],
        vec!["--tonality=1", "--engine=q31"],
        vec!["--engine", "q31", "--ath", "--ath-lref", "80"],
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

#[test]
fn ath_lref_requires_ath() {
    for extra in [vec!["--ath-lref", "80"], vec!["--ath-lref=80"]] {
        let (_, stderr, code, bytes) = convert_with("cli-perceptual-lref", &extra);
        assert_eq!(code, Some(2), "args {extra:?} must be a usage error");
        assert!(
            stderr.contains("--ath-lref requires --ath"),
            "args {extra:?} must explain the requirement: {stderr}"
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
        (
            vec!["--ath", "--ath-lref", "nan"],
            "invalid --ath-lref value",
        ),
        (
            vec!["--ath", "--ath-lref", "inf"],
            "invalid --ath-lref value",
        ),
        (
            vec!["--ath", "--ath-lref", "eighty"],
            "invalid --ath-lref value",
        ),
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
        // The off case pins the exact bare label: no model is claimed.
        (vec!["--dry-run"], ", FPE, ".to_string()),
        (vec!["--dry-run", "--ath"], "FPE+ath@96".to_string()),
        (
            vec!["--dry-run", "--tonality", "0.5"],
            "FPE+tonality=0.5".to_string(),
        ),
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
