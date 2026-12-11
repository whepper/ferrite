mod common;

use std::fs;
use std::io::Write;
use std::process::{Command, Output, Stdio};

use common::{fixture, parse_adts, parse_mp4, TempDir};

fn binary() -> &'static str {
    env!("CARGO_BIN_EXE_aac-convert")
}

/// Run the binary with piped stdin/stdout/stderr, feeding `stdin_bytes`
/// (possibly empty) and capturing everything. The writer runs on its own
/// thread so a child that rejects its arguments before reading stdin can
/// never deadlock the test on a full pipe buffer.
fn run_piped(args: &[&str], stdin_bytes: &[u8]) -> Output {
    let mut child = Command::new(binary())
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("aac-convert must spawn");
    let mut child_stdin = child.stdin.take().expect("piped stdin");
    let owned = stdin_bytes.to_vec();
    let writer = std::thread::spawn(move || {
        // A child that exits on a usage error without reading stdin makes
        // this write fail with EPIPE; that is the expected outcome there.
        let _ = child_stdin.write_all(&owned);
        let _ = child_stdin.flush();
    });
    let output = child.wait_with_output().expect("aac-convert must finish");
    let _ = writer.join();
    output
}

/// Convert one fixture file to a fresh file-to-file output and return its
/// bytes: the reference every piped form must match byte-for-byte.
fn file_conversion(label: &str, extra: &[&str], fixture_name: &str, output_name: &str) -> Vec<u8> {
    let directory = TempDir::new(label);
    let output = directory.join(output_name);
    let result = Command::new(binary())
        .args(extra)
        .arg(fixture(fixture_name))
        .arg(&output)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "reference conversion must succeed: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    fs::read(&output).unwrap()
}

fn fixture_bytes(name: &str) -> Vec<u8> {
    fs::read(fixture(name)).unwrap()
}

#[test]
fn stdin_wav_to_adts_file_matches_file_conversion() {
    let reference = file_conversion("stdio-stdin-ref", &[], "stereo-48k-16.wav", "ref.aac");
    let directory = TempDir::new("stdio-stdin-adts");
    let output = directory.join("out.aac");
    let result = run_piped(
        &["-", "-o", output.to_str().unwrap()],
        &fixture_bytes("stereo-48k-16.wav"),
    );
    assert!(
        result.status.success(),
        "stdin -> file must succeed: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    let bytes = fs::read(&output).unwrap();
    assert_eq!(bytes, reference, "stdin ADTS must match file-to-file bytes");
    assert!(!parse_adts(&bytes).is_empty());
    let stdout = String::from_utf8_lossy(&result.stdout);
    assert!(
        stdout.contains("converted stdin ->"),
        "file output keeps the summary on stdout: {stdout}"
    );
}

#[test]
fn stdin_wav_to_m4a_file_matches_file_conversion() {
    let reference = file_conversion("stdio-stdin-m4a-ref", &[], "stereo-48k-16.wav", "ref.m4a");
    let directory = TempDir::new("stdio-stdin-m4a");
    let output = directory.join("out.m4a");
    let result = run_piped(
        &["-", "-o", output.to_str().unwrap()],
        &fixture_bytes("stereo-48k-16.wav"),
    );
    assert!(
        result.status.success(),
        "stdin -> M4A file must succeed: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    let bytes = fs::read(&output).unwrap();
    assert_eq!(bytes, reference, "stdin M4A must match file-to-file bytes");
    assert_eq!(&bytes[4..8], b"ftyp");
    let root = parse_mp4(&bytes);
    assert!(root.find("moov").is_some() && root.find("mdat").is_some());
}

#[test]
fn stdin_probes_flac_aiff_and_alac_from_stream_bytes() {
    // No filename reaches the converter: the bytes alone must identify the
    // format for every supported container, ALAC-in-M4A included.
    for name in [
        "stereo-48k-16.flac",
        "stereo-48k-16.aiff",
        "stereo-48k-16.m4a",
    ] {
        let reference = file_conversion("stdio-probe-ref", &[], name, "ref.aac");
        let directory = TempDir::new("stdio-probe");
        let output = directory.join("out.aac");
        let result = run_piped(&["-o", output.to_str().unwrap(), "-"], &fixture_bytes(name));
        assert!(
            result.status.success(),
            "{name} via stdin must succeed: {}",
            String::from_utf8_lossy(&result.stderr)
        );
        let bytes = fs::read(&output).unwrap();
        assert_eq!(bytes, reference, "{name} via stdin must be byte-identical");
        assert!(!parse_adts(&bytes).is_empty(), "{name}");
    }
}

#[test]
fn file_to_stdout_defaults_to_adts_and_matches_file() {
    let reference = file_conversion("stdio-out-ref", &[], "stereo-48k-16.wav", "ref.aac");
    let input = fixture("stereo-48k-16.wav");
    let result = run_piped(&[input.to_str().unwrap(), "-o", "-"], &[]);
    assert!(
        result.status.success(),
        "file -> stdout must succeed: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert_eq!(
        result.stdout, reference,
        "stdout audio must be byte-identical to file output (no stray text)"
    );
    assert!(!parse_adts(&result.stdout).is_empty());
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert!(
        stderr.contains("converted ") && stderr.contains("-> stdout"),
        "the summary belongs on stderr when stdout carries audio: {stderr}"
    );
    assert!(
        stderr.contains(&format!("aac-convert {}\n", env!("CARGO_PKG_VERSION"))),
        "the banner also stays on stderr: {stderr}"
    );
}

#[test]
fn file_to_stdout_m4a_with_explicit_format_matches_file() {
    let reference = file_conversion(
        "stdio-out-m4a-ref",
        &["--format", "m4a"],
        "stereo-48k-16.wav",
        "ref.m4a",
    );
    let input = fixture("stereo-48k-16.wav");
    let result = run_piped(
        &["--format", "m4a", input.to_str().unwrap(), "-o", "-"],
        &[],
    );
    assert!(
        result.status.success(),
        "--format m4a to stdout must succeed: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert_eq!(result.stdout, reference, "stdout M4A must match file bytes");
    assert_eq!(&result.stdout[4..8], b"ftyp");
    let root = parse_mp4(&result.stdout);
    let moov = root.require("moov");
    let mdat = root.require("mdat");
    assert!(
        moov.start < mdat.start,
        "piped M4A must keep the fast-start (moov before mdat) layout"
    );
}

#[test]
fn stdin_to_stdout_matches_file_conversion_for_both_formats() {
    let wav = fixture_bytes("stereo-48k-16.wav");
    for (extra, output_name) in [
        (Vec::<&str>::new(), "ref.aac"),
        (vec!["--format", "m4a"], "ref.m4a"),
    ] {
        let reference = file_conversion("stdio-pipe-ref", &extra, "stereo-48k-16.wav", output_name);
        let mut args: Vec<&str> = extra.clone();
        args.extend(["-", "-o", "-"]);
        let result = run_piped(&args, &wav);
        assert!(
            result.status.success(),
            "stdin -> stdout must succeed: {}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert_eq!(
            result.stdout, reference,
            "piped bytes must be byte-identical to file-to-file (zero stray text)"
        );
        let stderr = String::from_utf8_lossy(&result.stderr);
        assert!(
            stderr.contains("converted stdin -> stdout"),
            "the pipe summary belongs on stderr: {stderr}"
        );
    }
}

#[test]
fn positional_dash_forms_match_the_flag_forms() {
    let reference = file_conversion("stdio-pos-ref", &[], "stereo-48k-16.wav", "ref.aac");
    let input = fixture("stereo-48k-16.wav");
    let wav = fixture_bytes("stereo-48k-16.wav");

    // Positional stdout: `input.wav -`.
    let result = run_piped(&[input.to_str().unwrap(), "-"], &[]);
    assert!(result.status.success(), "positional stdout must succeed");
    assert_eq!(result.stdout, reference);

    // Positional stdin: `- out.aac`.
    let directory = TempDir::new("stdio-pos-stdin");
    let output = directory.join("out.aac");
    let result = run_piped(&["-", output.to_str().unwrap()], &wav);
    assert!(result.status.success(), "positional stdin must succeed");
    assert_eq!(fs::read(&output).unwrap(), reference);

    // --output= glued-with-equals-value and -o<path> glued short forms.
    for flag in ["--output=-", "-o-"] {
        let result = run_piped(&[input.to_str().unwrap(), flag], &[]);
        assert!(result.status.success(), "{flag} must succeed");
        assert_eq!(result.stdout, reference, "{flag}");
    }
}

#[test]
fn stdio_respects_encoding_flags() {
    let wav = fixture_bytes("stereo-48k-16.wav");
    // VBR selection reaches the pipe unchanged.
    let reference = file_conversion(
        "stdio-flags-vbr-ref",
        &["--vbr", "2"],
        "stereo-48k-16.wav",
        "ref.aac",
    );
    let result = run_piped(&["--vbr", "2", "-", "-o", "-"], &wav);
    assert!(result.status.success(), "piped --vbr must succeed");
    assert_eq!(result.stdout, reference);

    // CBR selection through stdin -> file.
    let reference = file_conversion(
        "stdio-flags-cbr-ref",
        &["--bitrate", "128"],
        "stereo-48k-16.wav",
        "ref.aac",
    );
    let directory = TempDir::new("stdio-flags-cbr");
    let output = directory.join("out.aac");
    let result = run_piped(
        &["--bitrate", "128", "-", "-o", output.to_str().unwrap()],
        &wav,
    );
    assert!(result.status.success(), "piped --bitrate must succeed");
    assert_eq!(fs::read(&output).unwrap(), reference);
}

#[test]
fn incompatible_stdio_combinations_are_usage_errors_with_empty_stdout() {
    let wav = fixture_bytes("stereo-48k-16.wav");
    let input = fixture("stereo-48k-16.wav");
    let directory = TempDir::new("stdio-bad-combos");
    let input_dir = directory.join("indir");
    fs::create_dir(&input_dir).unwrap();
    let out_aac = directory.join("out.aac");
    let stray = directory.join("stray.aac");

    // (args, stdin bytes, stderr needle)
    let cases: Vec<(Vec<String>, Vec<u8>, &str)> = vec![
        // Bare `-`: stdin without any output.
        (vec!["-".into()], wav.clone(), "requires an output"),
        // Batch-only flags with stdin.
        (
            vec!["--recursive".into(), "-".into(), "-o".into(), "-".into()],
            wav.clone(),
            "--recursive/--no-recursive requires a directory input",
        ),
        (
            vec![
                "--dry-run".into(),
                "-".into(),
                "-o".into(),
                out_aac.to_str().unwrap().into(),
            ],
            wav.clone(),
            "--dry-run requires a directory input",
        ),
        (
            vec![
                "--jobs".into(),
                "2".into(),
                "-".into(),
                "-o".into(),
                "-".into(),
            ],
            wav.clone(),
            "--jobs requires a directory input",
        ),
        // Directory input to stdout.
        (
            vec![input_dir.to_str().unwrap().into(), "-o".into(), "-".into()],
            Vec::new(),
            "requires a single-file input",
        ),
        // Multiple inputs with stdout.
        (
            vec![
                input.to_str().unwrap().into(),
                input.to_str().unwrap().into(),
                "-o".into(),
                "-".into(),
            ],
            Vec::new(),
            "multiple input paths cannot be combined with -o -",
        ),
        // External cover art has no file beside stdout.
        (
            vec![
                "--format".into(),
                "m4a".into(),
                "--cover-art".into(),
                "external".into(),
                input.to_str().unwrap().into(),
                "-o".into(),
                "-".into(),
            ],
            Vec::new(),
            "cannot write an external cover file",
        ),
        // Missing -o value.
        (vec!["--output".into()], Vec::new(), "-o/--output requires"),
        // Positional output plus -o: ambiguous destination.
        (
            vec![
                input.to_str().unwrap().into(),
                stray.to_str().unwrap().into(),
                "-o".into(),
                out_aac.to_str().unwrap().into(),
            ],
            Vec::new(),
            "expected exactly one input path and one output path",
        ),
    ];

    for (args, stdin, needle) in &cases {
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        let result = run_piped(&refs, stdin);
        assert_eq!(
            result.status.code(),
            Some(2),
            "args {args:?} must be a usage error, got {:?}; stderr: {}",
            result.status,
            String::from_utf8_lossy(&result.stderr)
        );
        assert!(
            result.stdout.is_empty(),
            "args {args:?} must not write anything to stdout: {:?}",
            String::from_utf8_lossy(&result.stdout)
        );
        let stderr = String::from_utf8_lossy(&result.stderr);
        assert!(
            stderr.contains(needle),
            "args {args:?} must explain itself ({needle}): {stderr}"
        );
    }
    assert!(
        !out_aac.exists(),
        "a refused combination must not write output"
    );
    assert!(
        !stray.exists(),
        "a refused combination must not write output"
    );
}

#[test]
fn empty_stdin_is_a_clean_conversion_failure() {
    let directory = TempDir::new("stdio-empty");
    let output = directory.join("out.aac");
    let result = run_piped(&["-", "-o", output.to_str().unwrap()], &[]);
    assert_eq!(result.status.code(), Some(1));
    assert!(
        result.stdout.is_empty(),
        "nothing may reach stdout on failure"
    );
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert!(
        stderr.contains("error: stdin:") && stderr.contains("not a supported"),
        "the failure must name stdin, not a staging path: {stderr}"
    );
    assert!(!output.exists());
}

#[test]
fn output_flag_works_for_batch_directory_conversion() {
    let directory = TempDir::new("stdio-batch-flag");
    let input = directory.join("in");
    let output = directory.join("out");
    fs::create_dir(&input).unwrap();
    fs::copy(fixture("stereo-48k-16.flac"), input.join("track.flac")).unwrap();

    let result = Command::new(binary())
        .arg("-o")
        .arg(&output)
        .arg(&input)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "batch with -o must succeed: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert!(output.join("track.m4a").is_file());
}

#[test]
fn help_documents_stdio_piping() {
    let output = Command::new(binary()).arg("--help").output().unwrap();
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    for needle in [
        "-o <output>",
        "--output",
        "stdin",
        "stdout",
        "Standard streams",
        "-o -",
    ] {
        assert!(
            stdout.contains(needle),
            "help must document {needle}: {stdout}"
        );
    }
}
