//! Parity checks for the settings path the desktop GUI uses.
//!
//! The GUI resolves its defaults through `aac_convert::settings` and then calls
//! the same library entry points exercised here. These tests compare that path
//! byte-for-byte with `aac-convert` invoked without options, so the shared
//! defaults cannot drift between the two interfaces.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use aac_convert::batch::{
    execute_plan_with_options, execute_plan_with_options_events_cancel, plan_batch,
    BatchFileOutcome, BatchOptions, CANCELED_CATEGORY,
};
use aac_convert::progress::ProgressEvent;
use aac_convert::settings::{resolve_encoding, EncodingRequest, RateControl};
use aac_convert::{
    convert_file_with_options, ConvertOptions, CoverArtMode, DitherMode, OutputFormat, ResampleMode,
};

mod common;

fn scratch(name: &str) -> PathBuf {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("ferrite-gui-parity-{name}-{nonce}"));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

fn run_cli(args: &[&Path]) -> std::process::Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_aac-convert"));
    for arg in args {
        command.arg(arg);
    }
    let output = command.output().expect("aac-convert should run");
    assert!(
        output.status.success(),
        "aac-convert failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    output
}

#[test]
fn gui_default_single_file_path_matches_cli_defaults_byte_for_byte() {
    let root = scratch("single");
    let input = root.join("track.flac");
    fs::copy(fixture("stereo-48k-16.flac"), &input).unwrap();
    let cli_output = root.join("cli.m4a");
    let library_output = root.join("library.m4a");

    run_cli(&[input.as_path(), cli_output.as_path()]);

    let resolved = resolve_encoding(EncodingRequest::default()).unwrap();
    let (vbr_mode, target_bitrate_bps) = resolved.vbr_selection();
    let options = ConvertOptions {
        format: OutputFormat::M4a,
        write_tags: true,
        cover_art: CoverArtMode::Embedded,
        vbr_mode,
        target_bitrate_bps,
        engine: resolved.engine,
        dither: resolved.dither,
        resample: resolved.resample,
    };
    convert_file_with_options(&input, &library_output, &options).unwrap();

    assert_eq!(
        fs::read(&cli_output).unwrap(),
        fs::read(&library_output).unwrap(),
        "single-file GUI default path must match CLI defaults"
    );
    let _ = fs::remove_dir_all(root);
}

#[test]
fn gui_default_folder_path_matches_cli_defaults_byte_for_byte() {
    let root = scratch("folder");
    let input = root.join("Music");
    let album = input.join("Album");
    fs::create_dir_all(&album).unwrap();
    fs::copy(fixture("stereo-48k-16.flac"), album.join("One.flac")).unwrap();
    fs::copy(fixture("mono-441k-16.flac"), album.join("Two.flac")).unwrap();
    let cli_output = root.join("cli");
    let library_output = root.join("library");

    run_cli(&[input.as_path(), cli_output.as_path()]);

    let resolved = resolve_encoding(EncodingRequest::default()).unwrap();
    let (vbr_mode, target_bitrate_bps) = resolved.vbr_selection();
    assert!(matches!(resolved.rate_control, RateControl::Vbr(_)));
    let options = BatchOptions {
        dry_run: false,
        skip_existing: false,
        write_tags: true,
        cover_art: CoverArtMode::Embedded,
        jobs: 2,
        vbr_mode,
        target_bitrate_bps,
        engine: resolved.engine,
        dither: resolved.dither,
        resample: resolved.resample,
    };
    let plan = plan_batch(&input, &library_output, OutputFormat::M4a, true).unwrap();
    let execution = execute_plan_with_options(&plan, OutputFormat::M4a, &options).unwrap();
    assert_eq!(execution.outcome.summary.failed, 0);

    let relative = Path::new("Album").join("One.m4a");
    assert_eq!(
        fs::read(cli_output.join(&relative)).unwrap(),
        fs::read(library_output.join(&relative)).unwrap(),
        "folder GUI default path must match CLI defaults for {relative:?}"
    );
    let relative = Path::new("Album").join("Two.m4a");
    assert_eq!(
        fs::read(cli_output.join(&relative)).unwrap(),
        fs::read(library_output.join(&relative)).unwrap(),
        "folder GUI default path must match CLI defaults for {relative:?}"
    );
    let _ = fs::remove_dir_all(root);
}

#[test]
fn canceling_a_batch_stops_unstarted_files_and_keeps_completed_outputs() {
    let root = scratch("cancel");
    let input = root.join("Music");
    fs::create_dir_all(&input).unwrap();
    for name in ["a.flac", "b.flac", "c.flac"] {
        fs::copy(fixture("stereo-48k-16.flac"), input.join(name)).unwrap();
    }
    let output = root.join("out");
    let plan = plan_batch(&input, &output, OutputFormat::M4a, true).unwrap();
    assert_eq!(plan.entries.len(), 3);

    let resolved = resolve_encoding(EncodingRequest::default()).unwrap();
    let (vbr_mode, target_bitrate_bps) = resolved.vbr_selection();
    let options = BatchOptions {
        dry_run: false,
        skip_existing: false,
        write_tags: true,
        cover_art: CoverArtMode::Embedded,
        jobs: 1,
        vbr_mode,
        target_bitrate_bps,
        engine: resolved.engine,
        dither: resolved.dither,
        resample: resolved.resample,
    };
    let cancel = Arc::new(AtomicBool::new(false));
    let cancel_on_converted = Arc::clone(&cancel);
    let execution = execute_plan_with_options_events_cancel(
        &plan,
        OutputFormat::M4a,
        &options,
        || cancel.load(Ordering::SeqCst),
        |event| {
            if matches!(event, ProgressEvent::FileConverted { .. }) {
                cancel_on_converted.store(true, Ordering::SeqCst);
            }
        },
    )
    .unwrap();
    assert_eq!(execution.outcome.summary.converted, 1);
    assert_eq!(execution.outcome.summary.failed, 2);
    assert_eq!(execution.outcome.summary.skipped, 0);
    assert!(matches!(
        execution.outcome.results[0].outcome,
        BatchFileOutcome::Converted { .. }
    ));
    for result in &execution.outcome.results[1..] {
        match &result.outcome {
            BatchFileOutcome::Failed { category, .. } => {
                assert_eq!(*category, CANCELED_CATEGORY);
            }
            other => panic!("expected a canceled result, got {other:?}"),
        }
    }
    assert!(output.join("a.m4a").is_file());
    assert!(!output.join("b.m4a").exists());
    assert!(!output.join("c.m4a").exists());
    let _ = fs::remove_dir_all(root);
}

#[test]
fn gui_default_multichannel_path_matches_cli_defaults_byte_for_byte() {
    let root = scratch("multichannel");
    let input = root.join("five-one.wav");
    let layout = common::TEST_LAYOUTS[5];
    let samples = common::tone_pcm16(
        48_000,
        &common::layout_frequencies(layout),
        4_096,
        6_000.0,
    );
    fs::write(
        &input,
        common::wav_pcm16_samples(layout.channels, 48_000, &samples),
    )
    .unwrap();
    let cli_output = root.join("cli.m4a");
    let library_output = root.join("library.m4a");

    run_cli(&[input.as_path(), cli_output.as_path()]);

    let resolved = resolve_encoding(EncodingRequest::default()).unwrap();
    let (vbr_mode, target_bitrate_bps) = resolved.vbr_selection();
    let options = ConvertOptions {
        format: OutputFormat::M4a,
        write_tags: true,
        cover_art: CoverArtMode::Embedded,
        vbr_mode,
        target_bitrate_bps,
        engine: resolved.engine,
        dither: resolved.dither,
        resample: resolved.resample,
    };
    convert_file_with_options(&input, &library_output, &options).unwrap();

    assert_eq!(
        fs::read(&cli_output).unwrap(),
        fs::read(&library_output).unwrap(),
        "multichannel GUI/library default path must match CLI defaults"
    );
    let _ = fs::remove_dir_all(root);
}

#[test]
fn shared_defaults_name_the_expected_conversion_choices() {
    let resolved = resolve_encoding(EncodingRequest::default()).unwrap();
    assert_eq!(
        resolved.engine,
        ferrite_aac::aac_enc::config::PsyEngineKind::Fpe
    );
    assert_eq!(resolved.dither, DitherMode::Tpdf);
    // Intentional default flip (owner decision 2026-12-17): Auto engages
    // only above 48 kHz. Previous expectation: ResampleMode::Off.
    assert_eq!(resolved.resample, ResampleMode::Auto);
    assert!(matches!(
        resolved.rate_control,
        RateControl::Vbr(ferrite_aac::aac_enc::config::VbrMode::Vbr6)
    ));
}
