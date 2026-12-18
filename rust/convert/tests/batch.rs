//! Sequential directory batch conversion tests (M8.2).
//!
//! Covers the M8.1 §9 acceptance matrix with deterministic tests: traversal,
//! mapping, preflight, dry-run, exit codes, collisions, cleanup, structure,
//! and platform-gated symlink/permission behavior. Existing single-file
//! suites are left untouched and must keep passing.

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use aac_convert::batch::{
    default_jobs, execute_plan, execute_plan_with_options_and_events, plan_batch, BatchError,
    BatchFileOutcome, BatchOptions, BatchPlan,
};
use aac_convert::progress::{LoudnessOutcome, ProgressEvent};
use aac_convert::{ConvertOptions, OutputFormat};
use common::{
    fixture, mp4_elst, mp4_itunsmpb, mp4_mdhd, mp4_mvhd, mp4_tkhd, parse_adts, parse_mp4, TempDir,
};

fn binary() -> &'static str {
    env!("CARGO_BIN_EXE_aac-convert")
}

/// Copy a committed fixture into a tree, creating parent directories.
fn seed_file(root: &Path, relative: &str, fixture_name: &str) -> PathBuf {
    let destination = root.join(relative);
    if let Some(parent) = destination.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::copy(fixture(fixture_name), &destination).unwrap();
    destination
}

fn write_text(root: &Path, relative: &str, contents: &[u8]) -> PathBuf {
    let destination = root.join(relative);
    if let Some(parent) = destination.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(&destination, contents).unwrap();
    destination
}

/// No `.aac-convert-*.tmp` file anywhere under `directory` (recursive).
fn assert_no_temp_files_anywhere(directory: &Path) {
    let mut stack = vec![directory.to_path_buf()];
    while let Some(current) = stack.pop() {
        for entry in fs::read_dir(&current).unwrap() {
            let entry = entry.unwrap();
            let path = entry.path();
            let name = path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("");
            assert!(
                !name.starts_with(".aac-convert-"),
                "temporary file left behind: {}",
                path.display()
            );
            if path.is_dir() && !path.is_symlink() {
                stack.push(path);
            }
        }
    }
}

fn run_cli(args: &[&str]) -> std::process::Output {
    Command::new(binary()).args(args).output().unwrap()
}

fn stdout_lines(output: &std::process::Output) -> Vec<String> {
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(str::to_string)
        .collect()
}

// ---------------------------------------------------------------------------
// Library: traversal, mapping, ordering (T-flat-1, T-nested-1, T-nonrec-1)
// ---------------------------------------------------------------------------

#[test]
fn flat_directory_converts_flac_and_ignores_the_rest() {
    let workspace = TempDir::new("batch-flat");
    let input = workspace.join("in");
    fs::create_dir(&input).unwrap();
    seed_file(&input, "a.flac", "stereo-48k-16.flac");
    seed_file(&input, "b.flac", "mono-441k-16.flac");
    write_text(&input, "note.txt", b"not audio");
    write_text(&input, "extensionless", b"no extension");

    let output = workspace.join("out");
    let plan = plan_batch(&input, &output, OutputFormat::M4a, true).unwrap();
    assert_eq!(plan.entries.len(), 2);
    assert_eq!(plan.ignored.len(), 2);

    let outcome = execute_plan(&plan, OutputFormat::M4a, false, false).unwrap();
    let summary = &outcome.summary;
    assert_eq!(
        (
            summary.converted,
            summary.failed,
            summary.existing,
            summary.ignored,
            summary.skipped
        ),
        (2, 0, 0, 2, 0)
    );
    assert!(output.join("a.m4a").is_file());
    assert!(output.join("b.m4a").is_file());
    assert_no_temp_files_anywhere(&workspace.path().join("out"));
    assert_no_temp_files_anywhere(&input);
}

#[test]
fn nested_recursive_run_mirrors_structure_in_sorted_order() {
    let workspace = TempDir::new("batch-nested");
    let input = workspace.join("in");
    seed_file(&input, "top.flac", "stereo-48k-16.flac");
    seed_file(&input, "a/sib.FLAC", "mono-441k-16.flac");
    seed_file(&input, "a/b/c.flac", "stereo-48k-16.flac");

    let output = workspace.join("out");
    let plan = plan_batch(&input, &output, OutputFormat::M4a, true).unwrap();
    let relative: Vec<PathBuf> = plan
        .entries
        .iter()
        .map(|entry| entry.relative_input.clone())
        .collect();
    assert_eq!(
        relative,
        vec![
            PathBuf::from("a/b/c.flac"),
            PathBuf::from("a/sib.FLAC"),
            PathBuf::from("top.flac"),
        ],
        "plan must be byte-sorted"
    );
    assert_eq!(
        plan.entries[0].relative_output,
        PathBuf::from("a/b/c.m4a"),
        "structure and stem preserved, extension replaced"
    );

    let outcome = execute_plan(&plan, OutputFormat::M4a, false, false).unwrap();
    assert_eq!(outcome.summary.converted, 3);
    assert_eq!(outcome.summary.failed, 0);
    // Reporting order equals processing order equals plan order.
    let reported: Vec<PathBuf> = outcome
        .results
        .iter()
        .map(|result| result.relative_input.clone())
        .collect();
    assert_eq!(reported, relative);
    assert!(output.join("a/b/c.m4a").is_file());
    assert!(output.join("a/sib.m4a").is_file());
    assert!(output.join("top.m4a").is_file());
    assert_no_temp_files_anywhere(&output);
}

#[test]
fn progress_events_follow_plan_order_with_one_terminal_event_each() {
    let workspace = TempDir::new("batch-progress-order");
    let input = workspace.join("in");
    seed_file(&input, "a.flac", "stereo-48k-16.flac");
    seed_file(&input, "b.flac", "three-channel-48k-16.flac");
    seed_file(&input, "c.flac", "mono-441k-16.flac");
    let output = workspace.join("out");
    fs::create_dir_all(&output).unwrap();
    fs::write(output.join("c.m4a"), b"sentinel").unwrap();

    let plan = plan_batch(&input, &output, OutputFormat::M4a, true).unwrap();
    assert_eq!(plan.entries.len(), 3);
    let mut events = Vec::new();
    let execution = execute_plan_with_options_and_events(
        &plan,
        OutputFormat::M4a,
        &BatchOptions {
            skip_existing: true,
            // This test pins the sequential event contract; concurrency is
            // covered by the jobs-specific tests below.
            jobs: 1,
            ..BatchOptions::default()
        },
        |event| events.push(event),
    )
    .unwrap();

    // The execution opens with plan/preparation events, then the per-file
    // sequence follows plan order (jobs == 1).
    assert!(
        matches!(events.first(), Some(ProgressEvent::BatchStarted { .. })),
        "first event: {events:?}"
    );
    let file_kinds: Vec<&str> = events
        .iter()
        .filter_map(|event| match event {
            ProgressEvent::FileStarted(_) => Some("started"),
            ProgressEvent::FileConverted { .. } => Some("converted"),
            ProgressEvent::FileSkipped(_) => Some("skipped"),
            ProgressEvent::FileFailed { .. } => Some("failed"),
            ProgressEvent::FilePlanned(_) => Some("planned"),
            _ => None,
        })
        .collect();
    assert_eq!(
        file_kinds,
        ["started", "converted", "started", "failed", "skipped"],
        "{events:?}"
    );

    let inputs: Vec<PathBuf> = events
        .iter()
        .filter_map(|event| {
            let item = match event {
                ProgressEvent::FileStarted(item)
                | ProgressEvent::FileSkipped(item)
                | ProgressEvent::FilePlanned(item)
                | ProgressEvent::FileConverted { item, .. }
                | ProgressEvent::FileFailed { item, .. } => item,
                _ => return None,
            };
            assert_eq!(item.total, 3);
            Some(item.relative_input.clone())
        })
        .collect();
    assert_eq!(
        inputs,
        vec![
            PathBuf::from("a.flac"),
            PathBuf::from("a.flac"),
            PathBuf::from("b.flac"),
            PathBuf::from("b.flac"),
            PathBuf::from("c.flac"),
        ]
    );

    for index in 1..=3 {
        let terminal = events
            .iter()
            .filter(|event| {
                let item = match event {
                    ProgressEvent::FileStarted(item)
                    | ProgressEvent::FileSkipped(item)
                    | ProgressEvent::FilePlanned(item)
                    | ProgressEvent::FileConverted { item, .. }
                    | ProgressEvent::FileFailed { item, .. } => item,
                    _ => return false,
                };
                item.index == index && !matches!(event, ProgressEvent::FileStarted(_))
            })
            .count();
        assert_eq!(terminal, 1, "item {index} terminal count: {events:?}");
    }
    assert_eq!(execution.outcome.summary.converted, 1, "a.flac converts");
    assert_eq!(execution.outcome.summary.failed, 1, "b.flac fails");
    assert_eq!(execution.outcome.summary.skipped, 1, "c.m4a is retained");
    assert_eq!(fs::read(output.join("c.m4a")).unwrap(), b"sentinel");
}

#[test]
fn dry_run_progress_never_emits_started_or_encodes() {
    let workspace = TempDir::new("batch-progress-dry");
    let input = workspace.join("in");
    seed_file(&input, "free.flac", "stereo-48k-16.flac");
    seed_file(&input, "taken.flac", "mono-441k-16.flac");
    let output = workspace.join("out");
    fs::create_dir_all(&output).unwrap();
    fs::write(output.join("taken.m4a"), b"sentinel").unwrap();

    let plan = plan_batch(&input, &output, OutputFormat::M4a, true).unwrap();
    let mut events = Vec::new();
    let execution = execute_plan_with_options_and_events(
        &plan,
        OutputFormat::M4a,
        &BatchOptions {
            dry_run: true,
            ..BatchOptions::default()
        },
        |event| events.push(event),
    )
    .unwrap();

    assert!(
        events.iter().all(|event| !matches!(
            event,
            ProgressEvent::FileStarted(_) | ProgressEvent::PreparationStarted { .. }
        )),
        "dry runs must not pretend to encode or analyze: {events:?}"
    );
    assert_eq!(
        events
            .iter()
            .filter(|event| matches!(event, ProgressEvent::FilePlanned(_)))
            .count(),
        1
    );
    assert_eq!(
        events
            .iter()
            .filter(|event| matches!(event, ProgressEvent::FileFailed { .. }))
            .count(),
        1
    );
    assert_eq!(execution.outcome.summary.converted, 1);
    assert_eq!(execution.outcome.summary.existing, 1);
    assert_eq!(fs::read(output.join("taken.m4a")).unwrap(), b"sentinel");
}

#[test]
fn empty_plan_emits_no_events_and_zero_summary() {
    let workspace = TempDir::new("batch-progress-empty");
    let plan = BatchPlan {
        input_root: workspace.join("in"),
        output_root: workspace.join("out"),
        entries: Vec::new(),
        ignored: Vec::new(),
        discovery_failures: Vec::new(),
    };
    let mut events = Vec::new();
    let execution = execute_plan_with_options_and_events(
        &plan,
        OutputFormat::M4a,
        &BatchOptions {
            dry_run: true,
            ..BatchOptions::default()
        },
        |event| events.push(event),
    )
    .unwrap();
    // No work items: no per-file events (plan-level events may still fire).
    assert!(
        events.iter().all(|event| !matches!(
            event,
            ProgressEvent::FileStarted(_)
                | ProgressEvent::FileConverted { .. }
                | ProgressEvent::FileSkipped(_)
                | ProgressEvent::FileFailed { .. }
                | ProgressEvent::FilePlanned(_)
        )),
        "{events:?}"
    );
    assert!(execution.outcome.results.is_empty());
    let summary = &execution.outcome.summary;
    assert_eq!(
        (
            summary.converted,
            summary.failed,
            summary.existing,
            summary.ignored,
            summary.skipped
        ),
        (0, 0, 0, 0, 0)
    );
    assert!(execution.cover_art.is_empty());
    assert!(!workspace.join("out").exists());
}

#[test]
fn no_recursive_converts_only_top_level_but_tallies_nested() {
    let workspace = TempDir::new("batch-nonrec");
    let input = workspace.join("in");
    seed_file(&input, "top.flac", "stereo-48k-16.flac");
    seed_file(&input, "sub/nested.flac", "mono-441k-16.flac");

    let output = workspace.join("out");
    let plan = plan_batch(&input, &output, OutputFormat::M4a, false).unwrap();
    assert_eq!(plan.entries.len(), 1);
    assert_eq!(plan.entries[0].relative_input, PathBuf::from("top.flac"));

    let outcome = execute_plan(&plan, OutputFormat::M4a, false, false).unwrap();
    assert_eq!(outcome.summary.converted, 1);
    assert_eq!(
        outcome.summary.ignored, 1,
        "nested FLAC is ignored, not failed"
    );
    assert!(output.join("top.m4a").is_file());
    assert!(
        !output.join("sub/nested.m4a").exists(),
        "no nested output may be created"
    );
    assert_no_temp_files_anywhere(&output);
}

#[test]
fn extension_case_variants_map_to_lowercase_batch_extensions() {
    let workspace = TempDir::new("batch-ext");
    let input = workspace.join("in");
    seed_file(&input, "UPPER.FLAC", "stereo-48k-16.flac");
    seed_file(&input, "mixed.FlAc", "mono-441k-16.flac");
    seed_file(&input, "double.tar.flac", "stereo-48k-16.flac");
    seed_file(&input, ".hidden.flac", "mono-441k-16.flac");
    write_text(&input, "track.flac.bak", b"decoy");
    write_text(&input, "track.m4a", b"decoy");
    write_text(&input, "trackflac", b"decoy");

    let output = workspace.join("out");
    let plan = plan_batch(&input, &output, OutputFormat::M4a, true).unwrap();
    let mut mapped: Vec<PathBuf> = plan
        .entries
        .iter()
        .map(|entry| entry.relative_output.clone())
        .collect();
    mapped.sort();
    // `track.m4a` is now an admitted *name*: codec sniffing cannot
    // prove the decoy text file is non-ALAC, so it is planned and
    // fails per-file (like a broken FLAC) instead of being ignored.
    assert_eq!(
        mapped,
        vec![
            PathBuf::from(".hidden.m4a"),
            PathBuf::from("UPPER.m4a"),
            PathBuf::from("double.tar.m4a"),
            PathBuf::from("mixed.m4a"),
            PathBuf::from("track.m4a"),
        ]
    );
    assert_eq!(plan.ignored.len(), 2);

    let outcome = execute_plan(&plan, OutputFormat::M4a, false, false).unwrap();
    assert_eq!(outcome.summary.converted, 4);
    assert_eq!(outcome.summary.failed, 1);
    assert!(
        outcome.results.iter().any(|result| {
            result.relative_input == Path::new("track.m4a")
                && matches!(
                    &result.outcome,
                    BatchFileOutcome::Failed {
                        category: "UnsupportedInput",
                        ..
                    }
                )
        }),
        "decoy .m4a must fail as UnsupportedInput: {:?}",
        outcome.results
    );
    assert!(!output.join("track.m4a").exists());
    for expected in &mapped[..4] {
        assert!(output.join(expected).is_file(), "{expected:?} missing");
        let extension = output
            .join(expected)
            .extension()
            .unwrap()
            .to_str()
            .unwrap()
            .to_string();
        assert!(
            matches!(extension.as_str(), "m4a" | "aac"),
            "non-canonical batch extension {extension}"
        );
    }
}

#[test]
fn ignored_entries_report_planner_reasons() {
    let workspace = TempDir::new("batch-ignore-reasons");
    let input = workspace.join("in");
    seed_file(&input, "top.flac", "stereo-48k-16.flac");
    seed_file(&input, "sub/nested.flac", "mono-441k-16.flac");
    write_text(&input, "note.txt", b"not audio");
    write_text(&input, "extensionless", b"no extension");

    let output = workspace.join("out");
    let top_only = plan_batch(&input, &output, OutputFormat::M4a, false).unwrap();
    for (path, reason) in [
        ("note.txt", "unsupported extension"),
        ("extensionless", "unsupported extension"),
        ("sub/nested.flac", "excluded by --no-recursive"),
    ] {
        assert!(
            top_only
                .ignored
                .iter()
                .any(|ignored| ignored.relative == *Path::new(path)
                    && ignored.reason == Some(reason)),
            "missing reason {reason} for {path}: {:?}",
            top_only.ignored
        );
    }

    let recursive = plan_batch(&input, &output, OutputFormat::M4a, true).unwrap();
    assert_eq!(recursive.entries.len(), 2);
    for (path, reason) in [
        ("note.txt", "unsupported extension"),
        ("extensionless", "unsupported extension"),
    ] {
        assert!(
            recursive
                .ignored
                .iter()
                .any(|ignored| ignored.relative == *Path::new(path)
                    && ignored.reason == Some(reason)),
            "missing reason {reason} for {path}: {:?}",
            recursive.ignored
        );
    }
}

#[cfg(unix)]
#[test]
fn non_regular_entries_report_their_reason() {
    let workspace = TempDir::new("batch-ignore-fifo");
    let input = workspace.join("in");
    seed_file(&input, "a.flac", "stereo-48k-16.flac");
    let fifo = input.join("pipe");
    let created = Command::new("mkfifo").arg(&fifo).status();
    if !created.map(|status| status.success()).unwrap_or(false) {
        eprintln!("mkfifo is not available; non-regular entry test skipped");
        return;
    }

    let plan = plan_batch(&input, &workspace.join("out"), OutputFormat::M4a, true).unwrap();
    assert_eq!(plan.entries.len(), 1);
    assert!(
        plan.ignored
            .iter()
            .any(|ignored| ignored.relative == *Path::new("pipe")
                && ignored.reason == Some("not a regular file")),
        "{:?}",
        plan.ignored
    );
}

#[test]
fn hidden_files_and_directories_are_traversed() {
    let workspace = TempDir::new("batch-hidden");
    let input = workspace.join("in");
    seed_file(&input, ".hidden.flac", "stereo-48k-16.flac");
    seed_file(&input, ".hiddendir/nested.flac", "mono-441k-16.flac");

    let output = workspace.join("out");
    let plan = plan_batch(&input, &output, OutputFormat::M4a, true).unwrap();
    assert_eq!(plan.entries.len(), 2);
    let outcome = execute_plan(&plan, OutputFormat::M4a, false, false).unwrap();
    assert_eq!(outcome.summary.converted, 2);
    assert!(output.join(".hidden.m4a").is_file());
    assert!(output.join(".hiddendir/nested.m4a").is_file());
}

// ---------------------------------------------------------------------------
// Library: fatal setup (T-empty-1, T-noflac-1, T-sameroot-1)
// ---------------------------------------------------------------------------

#[test]
fn empty_directory_is_fatal_setup() {
    let workspace = TempDir::new("batch-empty");
    let input = workspace.join("in");
    fs::create_dir(&input).unwrap();
    let output = workspace.join("out");
    let err = plan_batch(&input, &output, OutputFormat::M4a, true).unwrap_err();
    assert!(
        matches!(err, BatchError::NoEligibleFiles { empty: true, .. }),
        "{err:?}"
    );
    assert!(!output.exists(), "planning must not create the output root");
}

#[test]
fn directory_without_flac_is_fatal_setup() {
    let workspace = TempDir::new("batch-noflac");
    let input = workspace.join("in");
    fs::create_dir(&input).unwrap();
    write_text(&input, "a.txt", b"text");
    write_text(&input, "b.mp3", b"fake");
    let output = workspace.join("out");
    let err = plan_batch(&input, &output, OutputFormat::M4a, true).unwrap_err();
    assert!(
        matches!(err, BatchError::NoEligibleFiles { empty: false, .. }),
        "{err:?}"
    );
}

#[test]
fn identical_input_and_output_roots_are_fatal() {
    let workspace = TempDir::new("batch-sameroot");
    let input = workspace.join("in");
    seed_file(&input, "a.flac", "stereo-48k-16.flac");
    let err = plan_batch(&input, &input, OutputFormat::M4a, true).unwrap_err();
    assert!(matches!(err, BatchError::SameRoot(_)), "{err:?}");
}

// ---------------------------------------------------------------------------
// Library: collisions and failure isolation (T-dup-1, T-exist-1, T-cleanup-1)
// ---------------------------------------------------------------------------

#[test]
fn duplicate_destinations_abort_before_any_conversion() {
    let workspace = TempDir::new("batch-dup");
    let input = workspace.join("in");
    fs::create_dir(&input).unwrap();
    seed_file(&input, "A.flac", "stereo-48k-16.flac");
    // On a case-insensitive filesystem both spellings cannot coexist; that
    // platform behavior is covered by T-casefold-1 instead.
    if fs::copy(fixture("mono-441k-16.flac"), input.join("a.flac")).is_err()
        || !input.join("A.flac").exists()
        || !input.join("a.flac").exists()
        || same_file_hard_check(&input.join("A.flac"), &input.join("a.flac"))
    {
        eprintln!("case-insensitive filesystem: duplicate-source test not applicable");
        return;
    }
    let output = workspace.join("out");
    let err = plan_batch(&input, &output, OutputFormat::M4a, true).unwrap_err();
    match err {
        BatchError::DuplicateDestination {
            first,
            second,
            destination,
        } => {
            assert_eq!(destination, PathBuf::from("a.m4a"));
            assert_ne!(first, second);
        }
        other => panic!("expected DuplicateDestination, got {other:?}"),
    }
    assert!(
        !output.exists(),
        "duplicate preflight must convert nothing and create nothing"
    );
}

#[test]
fn mixed_flac_wav_aiff_batch_converts_all() {
    let workspace = TempDir::new("batch-mixed-inputs");
    let input = workspace.join("in");
    seed_file(&input, "a.flac", "stereo-48k-16.flac");
    seed_file(&input, "b.wav", "stereo-48k-16.wav");
    seed_file(&input, "c.aiff", "stereo-48k-16.aiff");
    seed_file(&input, "sub/d.aif", "mono-441k-16.aiff");
    seed_file(&input, "sub/e.WAV", "mono-441k-16.wav");
    let output = workspace.join("out");

    let plan = plan_batch(&input, &output, OutputFormat::M4a, true).unwrap();
    assert_eq!(plan.entries.len(), 5);
    // Deterministic byte-sorted plan order across formats.
    let planned_inputs: Vec<String> = plan
        .entries
        .iter()
        .map(|entry| entry.relative_input.to_string_lossy().into_owned())
        .collect();
    assert_eq!(
        planned_inputs,
        vec!["a.flac", "b.wav", "c.aiff", "sub/d.aif", "sub/e.WAV"]
    );
    let outcome = execute_plan(&plan, OutputFormat::M4a, false, false).unwrap();
    assert_eq!(outcome.summary.converted, 5);
    assert_eq!(outcome.summary.failed, 0);
    for converted in ["a.m4a", "b.m4a", "c.m4a", "sub/d.m4a", "sub/e.m4a"] {
        assert!(output.join(converted).is_file(), "{converted} must exist");
    }
    // Same PCM in three containers encodes to the same samples: the
    // three stereo outputs differ only in container metadata, but their
    // ADTS payloads are proven identical in conversion.rs.
    assert_no_temp_files_anywhere(&output);
}

#[test]
fn same_stem_cross_format_collision_aborts_preflight() {
    let workspace = TempDir::new("batch-dup-cross-format");
    let input = workspace.join("in");
    seed_file(&input, "track.flac", "stereo-48k-16.flac");
    seed_file(&input, "track.wav", "stereo-48k-16.wav");
    let output = workspace.join("out");
    let err = plan_batch(&input, &output, OutputFormat::M4a, true).unwrap_err();
    match err {
        BatchError::DuplicateDestination {
            first,
            second,
            destination,
        } => {
            assert_eq!(destination, PathBuf::from("track.m4a"));
            assert_ne!(first, second);
        }
        other => panic!("expected DuplicateDestination, got {other:?}"),
    }
    assert!(!output.exists(), "collision preflight must create nothing");
}

#[test]
fn wav_aiff_dry_run_plans_without_writing() {
    let workspace = TempDir::new("batch-wav-aiff-dryrun");
    let input = workspace.join("in");
    seed_file(&input, "x.wav", "stereo-48k-16.wav");
    seed_file(&input, "y.aiff", "stereo-48k-16.aiff");
    let output = workspace.join("out");

    let plan = plan_batch(&input, &output, OutputFormat::M4a, true).unwrap();
    assert_eq!(plan.entries.len(), 2);
    assert_eq!(plan.entries[0].relative_output, PathBuf::from("x.m4a"));
    assert_eq!(plan.entries[1].relative_output, PathBuf::from("y.m4a"));
    let outcome = execute_plan(&plan, OutputFormat::M4a, true, false).unwrap();
    assert!(
        outcome
            .results
            .iter()
            .all(|result| matches!(result.outcome, BatchFileOutcome::Planned)),
        "dry run must only plan, never convert"
    );
    assert!(!output.exists(), "dry run must not create the output root");
}

#[test]
fn alac_batch_output_inside_input_tree_is_never_rediscovered() {
    // Regression: `.m4a` is both an input (ALAC) and output (AAC)
    // extension. With the output root inside the input tree, a rerun
    // must admit only the original inputs — never its own AAC outputs.
    let workspace = TempDir::new("batch-alac-rediscovery");
    let input = workspace.join("in");
    seed_file(&input, "song.wav", "stereo-48k-16.wav");
    seed_file(&input, "alac.m4a", "stereo-48k-16.m4a");
    let output = input.join("out");

    let plan = plan_batch(&input, &output, OutputFormat::M4a, true).unwrap();
    assert_eq!(plan.entries.len(), 2);
    let outcome = execute_plan(&plan, OutputFormat::M4a, false, false).unwrap();
    assert_eq!(outcome.summary.converted, 2);
    assert_eq!(outcome.summary.failed, 0);
    assert!(output.join("song.m4a").is_file());
    assert!(output.join("alac.m4a").is_file());

    // Rerun on the same tree: the two AAC outputs are sniffed as
    // non-ALAC and ignored; only the originals are planned (and then
    // skipped via --skip-existing semantics), zero reconversions.
    let plan2 = plan_batch(&input, &output, OutputFormat::M4a, true).unwrap();
    assert_eq!(plan2.entries.len(), 2, "rerun must plan only the originals");
    let mut ignored: Vec<(String, Option<&'static str>)> = plan2
        .ignored
        .iter()
        .map(|entry| (entry.relative.to_string_lossy().into_owned(), entry.reason))
        .collect();
    ignored.sort();
    assert_eq!(
        ignored,
        vec![
            (
                "out/alac.m4a".to_string(),
                Some("non-ALAC MP4, not converted")
            ),
            (
                "out/song.m4a".to_string(),
                Some("non-ALAC MP4, not converted")
            ),
        ]
    );
    let outcome2 = execute_plan(&plan2, OutputFormat::M4a, false, true).unwrap();
    assert_eq!(outcome2.summary.converted, 0);
    assert_eq!(outcome2.summary.skipped, 2);
    assert_eq!(outcome2.summary.failed, 0);
    let mut remaining: Vec<String> = fs::read_dir(&output)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    remaining.sort();
    assert_eq!(remaining, vec!["alac.m4a", "song.m4a"]);
    assert_no_temp_files_anywhere(&output);
}

/// True when both paths address the same file (case-folded filesystem).
fn same_file_hard_check(a: &Path, b: &Path) -> bool {
    match (fs::metadata(a), fs::metadata(b)) {
        (Ok(x), Ok(y)) => {
            use std::os::unix::fs::MetadataExt;
            x.dev() == y.dev() && x.ino() == y.ino()
        }
        _ => false,
    }
}

#[test]
fn existing_destinations_fail_without_touching_sentinels() {
    let workspace = TempDir::new("batch-exist");
    let input = workspace.join("in");
    seed_file(&input, "keep.flac", "stereo-48k-16.flac");
    seed_file(&input, "fresh.flac", "mono-441k-16.flac");
    let output = workspace.join("out");
    fs::create_dir_all(&output).unwrap();
    fs::write(output.join("keep.m4a"), b"sentinel").unwrap();

    let plan = plan_batch(&input, &output, OutputFormat::M4a, true).unwrap();
    let outcome = execute_plan(&plan, OutputFormat::M4a, false, false).unwrap();
    assert_eq!(outcome.summary.converted, 1);
    assert_eq!(outcome.summary.failed, 1);
    assert_eq!(outcome.summary.existing, 1);
    assert_eq!(fs::read(output.join("keep.m4a")).unwrap(), b"sentinel");
    assert!(output.join("fresh.m4a").is_file());
    assert_no_temp_files_anywhere(&output);
}

#[test]
fn mixed_valid_and_broken_inputs_convert_what_can_convert() {
    let workspace = TempDir::new("batch-mixed");
    let input = workspace.join("in");
    // Sorted order: bad-channels, broken, good — failures first exercise
    // isolation before the later valid file converts.
    seed_file(&input, "a-channels.flac", "three-channel-48k-16.flac");
    seed_file(&input, "b-truncated.flac", "truncated-stereo-48k-16.flac");
    seed_file(&input, "c-good.flac", "stereo-48k-16.flac");

    let output = workspace.join("out");
    let plan = plan_batch(&input, &output, OutputFormat::M4a, true).unwrap();
    assert_eq!(plan.entries.len(), 3);
    let outcome = execute_plan(&plan, OutputFormat::M4a, false, false).unwrap();
    assert_eq!(outcome.summary.converted, 1);
    assert_eq!(outcome.summary.failed, 2);
    assert_eq!(outcome.summary.existing, 0);

    let mut categories: Vec<&str> = Vec::new();
    for result in &outcome.results {
        if let BatchFileOutcome::Failed { category, .. } = &result.outcome {
            categories.push(category);
        }
    }
    assert_eq!(categories.len(), 2);
    assert!(
        categories.contains(&"UnsupportedChannels"),
        "{categories:?}"
    );
    assert!(categories.contains(&"DecodeFailed"), "{categories:?}");

    assert!(output.join("c-good.m4a").is_file());
    assert!(!output.join("a-channels.m4a").exists());
    assert!(!output.join("b-truncated.m4a").exists());
    assert_no_temp_files_anywhere(&output);
}

#[test]
fn mixed_16_and_24_bit_batch_converts_both_with_targeted_warning() {
    // The warning routes through per-file diagnostics identically for M4A
    // and ADTS output.
    for format in [OutputFormat::M4a, OutputFormat::Adts] {
        let workspace = TempDir::new("batch-mixed-depth");
        let input = workspace.join("in");
        seed_file(&input, "plain.flac", "stereo-48k-16.flac");
        seed_file(&input, "deep.flac", "stereo-48k-24.flac");
        let output = workspace.join("out");

        let plan = plan_batch(&input, &output, format, true).unwrap();
        assert_eq!(plan.entries.len(), 2);
        let outcome = execute_plan(&plan, format, false, false).unwrap();
        assert_eq!(outcome.summary.converted, 2);
        assert_eq!(outcome.summary.failed, 0);

        for result in &outcome.results {
            match &result.outcome {
                BatchFileOutcome::Converted {
                    properties, tags, ..
                } => {
                    let precision = tags
                        .warnings
                        .iter()
                        .filter(|w| w.contains("24-bit → 16-bit (TPDF dither)"))
                        .count();
                    if properties.bits_per_sample == 24 {
                        assert!(result.relative_input.ends_with("deep.flac"));
                        assert_eq!(precision, 1, "{tags:?}");
                    } else {
                        assert_eq!(precision, 0, "{tags:?}");
                    }
                }
                other => panic!("unexpected outcome: {other:?}"),
            }
        }
        assert_no_temp_files_anywhere(&output);
    }
}

#[test]
fn nested_output_root_is_safe_and_repeat_runs_report_existing() {
    let workspace = TempDir::new("batch-nestedroot");
    let input = workspace.join("in");
    seed_file(&input, "a.flac", "stereo-48k-16.flac");
    seed_file(&input, "sub/b.flac", "mono-441k-16.flac");
    let output = input.join("conv");

    let plan = plan_batch(&input, &output, OutputFormat::M4a, true).unwrap();
    let first = execute_plan(&plan, OutputFormat::M4a, false, false).unwrap();
    assert_eq!(first.summary.converted, 2);
    assert_eq!(first.summary.failed, 0);
    assert!(output.join("a.m4a").is_file());
    assert!(output.join("sub/b.m4a").is_file());
    // Generated outputs are not rediscovered as inputs.
    let replan = plan_batch(&input, &output, OutputFormat::M4a, true).unwrap();
    assert_eq!(replan.entries.len(), 2);
    let second = execute_plan(&replan, OutputFormat::M4a, false, false).unwrap();
    assert_eq!(second.summary.converted, 0);
    assert_eq!(second.summary.failed, 2);
    assert_eq!(second.summary.existing, 2);
    assert_no_temp_files_anywhere(&input);
}

// ---------------------------------------------------------------------------
// Library: dry-run (T-dryrun-1, T-dryrun-2)
// ---------------------------------------------------------------------------

#[test]
fn dry_run_plans_without_creating_decoding_or_publishing() {
    let workspace = TempDir::new("batch-dryrun");
    let input = workspace.join("in");
    seed_file(&input, "good.flac", "stereo-48k-16.flac");
    // Corrupt content is still plannable: dry runs never decode.
    seed_file(&input, "broken.flac", "truncated-stereo-48k-16.flac");
    let output = workspace.join("out");

    let plan = plan_batch(&input, &output, OutputFormat::M4a, true).unwrap();
    assert_eq!(plan.entries.len(), 2);
    let outcome = execute_plan(&plan, OutputFormat::M4a, true, false).unwrap();
    assert_eq!(outcome.summary.converted, 2);
    assert_eq!(outcome.summary.failed, 0);
    assert!(
        outcome
            .results
            .iter()
            .all(|result| matches!(result.outcome, BatchFileOutcome::Planned)),
        "dry run must only plan, never convert"
    );
    assert!(!output.exists(), "dry run must not create the output root");
    assert_no_temp_files_anywhere(&input);

    // The real run then fails on the corrupt file while converting the good one.
    let real = execute_plan(&plan, OutputFormat::M4a, false, false).unwrap();
    assert_eq!(real.summary.converted, 1);
    assert_eq!(real.summary.failed, 1);
}

#[test]
fn dry_run_reports_existing_destinations_without_writing() {
    let workspace = TempDir::new("batch-dryrun-exist");
    let input = workspace.join("in");
    seed_file(&input, "a.flac", "stereo-48k-16.flac");
    let output = workspace.join("out");
    fs::create_dir_all(&output).unwrap();
    fs::write(output.join("a.m4a"), b"sentinel").unwrap();

    let plan = plan_batch(&input, &output, OutputFormat::M4a, true).unwrap();
    let outcome = execute_plan(&plan, OutputFormat::M4a, true, false).unwrap();
    assert_eq!(outcome.summary.converted, 0);
    assert_eq!(outcome.summary.failed, 1);
    assert_eq!(outcome.summary.existing, 1);
    assert_eq!(fs::read(output.join("a.m4a")).unwrap(), b"sentinel");
    assert_eq!(
        fs::read_dir(&output).unwrap().count(),
        1,
        "dry run must write nothing"
    );
}

// ---------------------------------------------------------------------------
// Library: container structure (T-m4a-1, T-adts-1) and pipeline identity
// ---------------------------------------------------------------------------

#[test]
fn batch_m4a_outputs_carry_smpb_and_edit_list() {
    let workspace = TempDir::new("batch-m4a");
    let input = workspace.join("in");
    seed_file(&input, "stereo.flac", "stereo-48k-16.flac");
    seed_file(&input, "mono.flac", "mono-441k-16.flac");
    let output = workspace.join("out");

    let plan = plan_batch(&input, &output, OutputFormat::M4a, true).unwrap();
    let outcome = execute_plan(&plan, OutputFormat::M4a, false, false).unwrap();
    assert_eq!(outcome.summary.converted, 2);

    // D = 1600, P = 736, S = 12000 for the stereo fixture.
    let stereo = fs::read(output.join("stereo.m4a")).unwrap();
    let root = parse_mp4(&stereo);
    let moov = root.require("moov");
    let trak = moov.require("trak");
    assert_eq!(&stereo[8..12], b"M4A ");
    assert_eq!(mp4_mvhd(&stereo, moov.require("mvhd")), (48_000, 12_000));
    assert_eq!(mp4_tkhd(&stereo, trak.require("tkhd")), (1, 12_000));
    assert_eq!(
        mp4_elst(&stereo, trak.require("edts").require("elst")),
        vec![(12_000, 1600, 0x0001_0000)]
    );
    assert_eq!(mp4_mdhd(&stereo, moov.require("mdhd")), (48_000, 14 * 1024));
    assert_eq!(
        mp4_itunsmpb(&stereo, &root),
        " 00000000 00000640 000002E0 0000000000002EE0 \
         00000000 00000000 00000000 00000000 \
         00000000 00000000 00000000 00000000"
    );

    // D = 1600, P = 520, S = 3000 for the mono fixture.
    let mono = fs::read(output.join("mono.m4a")).unwrap();
    let root = parse_mp4(&mono);
    let moov = root.require("moov");
    let trak = moov.require("trak");
    assert_eq!(mp4_mvhd(&mono, moov.require("mvhd")), (44_100, 3_000));
    assert_eq!(mp4_tkhd(&mono, trak.require("tkhd")), (1, 3_000));
    assert_eq!(
        mp4_elst(&mono, trak.require("edts").require("elst")),
        vec![(3_000, 1600, 0x0001_0000)]
    );
    assert_eq!(mp4_mdhd(&mono, moov.require("mdhd")), (44_100, 5 * 1024));
    assert_eq!(
        mp4_itunsmpb(&mono, &root),
        " 00000000 00000640 00000208 0000000000000BB8 \
         00000000 00000000 00000000 00000000 \
         00000000 00000000 00000000 00000000"
    );
}

#[test]
fn batch_adts_outputs_are_structurally_valid() {
    let workspace = TempDir::new("batch-adts");
    let input = workspace.join("in");
    seed_file(&input, "a.flac", "stereo-48k-16.flac");
    let output = workspace.join("out");

    let plan = plan_batch(&input, &output, OutputFormat::Adts, true).unwrap();
    assert_eq!(
        plan.entries[0].relative_output,
        PathBuf::from("a.aac"),
        "ADTS batch extension is canonical .aac"
    );
    let outcome = execute_plan(&plan, OutputFormat::Adts, false, false).unwrap();
    assert_eq!(outcome.summary.converted, 1);

    let bytes = fs::read(output.join("a.aac")).unwrap();
    let frames = parse_adts(&bytes);
    assert_eq!(frames.len(), 14);
    for frame in &frames {
        assert_eq!(frame.profile, 1);
        assert_eq!(frame.sample_rate_index, 3);
        assert_eq!(frame.channel_configuration, 2);
        assert_eq!(frame.raw_blocks, 0);
    }
}

#[test]
fn batch_output_is_byte_identical_to_single_file_output() {
    // Deterministic bounded-memory equivalence check: batch execution must
    // reuse the exact single-file pipeline (same chunking, same publication),
    // so outputs are byte-identical to one-file conversions.
    let workspace = TempDir::new("batch-identity");
    let input = workspace.join("in");
    seed_file(&input, "x.flac", "stereo-48k-16.flac");
    seed_file(&input, "y.flac", "mono-441k-16.flac");

    let batch_out = workspace.join("batch");
    let plan = plan_batch(&input, &batch_out, OutputFormat::M4a, true).unwrap();
    // Convert the same files through one shared output tree. Each item
    // publishes through the same temporary-file path, so the tree converts
    // cleanly with no temp files left behind.
    let outcome = execute_plan(&plan, OutputFormat::M4a, false, false).unwrap();
    assert_eq!(outcome.summary.converted, 2);

    // Direct byte comparison against fresh single-file conversions proves
    // pipeline identity (same chunking, same publication).
    let fresh = TempDir::new("batch-identity-fresh");
    aac_convert::convert_file_with_options(
        &input.join("x.flac"),
        &fresh.join("x.m4a"),
        &ConvertOptions {
            format: OutputFormat::M4a,
            ..Default::default()
        },
    )
    .map(|(summary, _, _)| summary)
    .unwrap();
    assert_eq!(
        fs::read(batch_out.join("x.m4a")).unwrap(),
        fs::read(fresh.join("x.m4a")).unwrap(),
        "batch M4A must equal single-file M4A byte for byte"
    );
    let fresh_adts = TempDir::new("batch-identity-fresh-adts");
    let batch_adts_out = workspace.join("batch-adts");
    let plan = plan_batch(&input, &batch_adts_out, OutputFormat::Adts, true).unwrap();
    execute_plan(&plan, OutputFormat::Adts, false, false).unwrap();
    aac_convert::convert_file_with_options(
        &input.join("y.flac"),
        &fresh_adts.join("y.aac"),
        &ConvertOptions {
            format: OutputFormat::Adts,
            ..Default::default()
        },
    )
    .map(|(summary, _, _)| summary)
    .unwrap();
    assert_eq!(
        fs::read(batch_adts_out.join("y.aac")).unwrap(),
        fs::read(fresh_adts.join("y.aac")).unwrap(),
        "batch ADTS must equal single-file ADTS byte for byte"
    );
    assert_no_temp_files_anywhere(workspace.path());
}

// ---------------------------------------------------------------------------
// Library: concurrent publication race (T-race-1)
// ---------------------------------------------------------------------------

#[test]
fn concurrent_batch_runs_never_replace_the_winner() {
    use std::sync::{Arc, Barrier};
    use std::thread;

    let workspace = TempDir::new("batch-race");
    let input = workspace.join("in");
    seed_file(&input, "a.flac", "stereo-48k-16.flac");
    let output = workspace.join("out");

    let plan = Arc::new(plan_batch(&input, &output, OutputFormat::M4a, true).unwrap());
    let barrier = Arc::new(Barrier::new(3));
    let mut handles = Vec::new();
    for _ in 0..2 {
        let plan = Arc::clone(&plan);
        let barrier = Arc::clone(&barrier);
        handles.push(thread::spawn(move || {
            barrier.wait();
            execute_plan(&plan, OutputFormat::M4a, false, false).unwrap()
        }));
    }
    barrier.wait();
    let outcomes: Vec<_> = handles.into_iter().map(|h| h.join().unwrap()).collect();

    let converted: u64 = outcomes.iter().map(|o| o.summary.converted).sum();
    let failed: u64 = outcomes.iter().map(|o| o.summary.failed).sum();
    assert_eq!(converted, 1, "exactly one racer must win");
    assert_eq!(failed, 1, "exactly one racer must lose");
    assert!(
        outcomes
            .iter()
            .flat_map(|o| &o.results)
            .any(|r| r.is_existing()),
        "the loser must report OutputExists"
    );
    parse_mp4(&fs::read(output.join("a.m4a")).unwrap());
    assert_no_temp_files_anywhere(&output);
}

// ---------------------------------------------------------------------------
// Library: platform-gated symlink and permission tests (T-symlink-1, T-perm-1)
// ---------------------------------------------------------------------------

#[cfg(unix)]
#[test]
fn symlinked_directories_are_not_descended_but_files_are() {
    use std::os::unix::fs::symlink;

    let workspace = TempDir::new("batch-symlink");
    let input = workspace.join("in");
    let real = input.join("real");
    fs::create_dir_all(&real).unwrap();
    seed_file(&real, "inner.flac", "stereo-48k-16.flac");
    seed_file(&input, "top.flac", "mono-441k-16.flac");
    symlink(&real, input.join("linked-dir")).unwrap();
    symlink(real.join("inner.flac"), input.join("linked-file.flac")).unwrap();
    symlink(input.join("missing.flac"), input.join("broken.flac")).unwrap();
    write_text(&input, "linked-dir-decoy-check.txt", b"x");

    let output = workspace.join("out");
    let plan = plan_batch(&input, &output, OutputFormat::M4a, true).unwrap();
    // top.flac + real/inner.flac + linked-file.flac are candidates; the
    // symlinked dir and the broken link are not.
    assert_eq!(plan.entries.len(), 3);
    assert!(
        plan.entries
            .iter()
            .any(|e| e.relative_input == *Path::new("linked-file.flac")),
        "symlinked files are accepted"
    );
    assert!(
        plan.ignored
            .iter()
            .any(|i| i.relative == *Path::new("linked-dir")
                && i.reason == Some("symlinked dir, not followed")),
        "symlinked dirs are ignored with a reason, never descended: {:?}",
        plan.ignored
    );
    assert_eq!(plan.discovery_failures.len(), 1);
    assert_eq!(
        plan.discovery_failures[0].relative,
        PathBuf::from("broken.flac")
    );
    assert_eq!(plan.discovery_failures[0].category, "InputOpen");

    let outcome = execute_plan(&plan, OutputFormat::M4a, false, false).unwrap();
    assert_eq!(outcome.summary.converted, 3);
    assert_eq!(outcome.summary.failed, 1);
    assert!(output.join("linked-file.m4a").is_file());
    assert!(output.join("real/inner.m4a").is_file());
    // The linked tree was converted once, not twice through the symlink.
    assert!(
        !output.join("linked-dir").exists(),
        "symlinked dir must not be mirrored"
    );
    assert_no_temp_files_anywhere(&output);
}

#[cfg(unix)]
#[test]
fn unreadable_subdirectory_fails_only_its_own_entry() {
    use std::os::unix::fs::PermissionsExt;

    let workspace = TempDir::new("batch-perm");
    let input = workspace.join("in");
    seed_file(&input, "good.flac", "stereo-48k-16.flac");
    let locked = input.join("locked");
    fs::create_dir(&locked).unwrap();
    seed_file(&locked, "hidden.flac", "mono-441k-16.flac");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();

    // Running as root (or on filesystems ignoring Unix permissions) makes
    // the directory readable anyway; that platform state cannot test this.
    let applicable = fs::read_dir(&locked).is_err();
    // Restore before any assertion so the TempDir cleanup always succeeds.
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
    if !applicable {
        eprintln!("permissions are not enforced here; permission test not applicable");
        return;
    }
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
    let plan = plan_batch(&input, &workspace.join("out"), OutputFormat::M4a, true).unwrap();
    // Restore immediately; planning is done and conversion only reads files.
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();

    assert!(
        plan.discovery_failures
            .iter()
            .any(|f| f.relative == *Path::new("locked")),
        "unreadable subdir must be a per-file failure: {:?}",
        plan.discovery_failures
    );
    let outcome = execute_plan(&plan, OutputFormat::M4a, false, false).unwrap();
    assert_eq!(outcome.summary.converted, 1);
    assert_eq!(outcome.summary.failed, 1);
}

// ---------------------------------------------------------------------------
// CLI: exit-code matrix and reporting (T-exit-1, T-summary-1, T-multi-1)
// ---------------------------------------------------------------------------

#[test]
fn cli_batch_reports_ok_lines_and_summary_with_exit_zero() {
    let workspace = TempDir::new("cli-batch-ok");
    let input = workspace.join("in");
    seed_file(&input, "b.flac", "mono-441k-16.flac");
    seed_file(&input, "a.flac", "stereo-48k-16.flac");
    let output = workspace.join("out");

    let result = run_cli(&[input.to_str().unwrap(), output.to_str().unwrap()]);
    assert_eq!(
        result.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    let lines = stdout_lines(&result);
    assert_eq!(lines.len(), 4, "{lines:?}");
    assert!(
        lines[0].starts_with("batch: 2 files, format M4A, VBR-6, recursive"),
        "{lines:?}"
    );
    assert_eq!(
        // VBR-6 default: since OD-42 (2026-12-18) both FPE perceptual models
        // are off by default, so this is again the historical 1920-byte
        // baseline pinned through `--no-perceptual` below (under OD-38/OD-41
        // the default ran tonality 1 + ATH@96 and recorded 1824 bytes here).
        // Re-recorded from the 1884-byte baseline;
        // `cli_batch_reports_ok_lines_and_summary_with_exit_zero` also pins
        // that baseline through `--no-perceptual` in
        // `cli_batch_no_perceptual_reproduces_the_baseline`, so the historical
        // number stays verified rather than lost.
        //
        // OD-34 re-record (2026-12-10, owner-granted): the Phase 2 native
        // float M/S energies increment (PR #95) moves this 1839 -> 1837
        // (old value retained verbatim in the two comment lines above).
        // OD-35 re-record (2026-12-13, owner-granted): P2.2 (native float
        // `mdct_scale`) + P2.3 (float short-block regroup) move this
        // 1837 -> 1830; the 1839 and 1837 values are retained verbatim above.
        // OD-36 re-record (2026-12-14, owner-granted): P2.4 (native float TNS
        // autocorrelation and detection) moves this 1830 -> 1829; 1884, 1839
        // and 1837 are retained verbatim above, and 1830 in the line below.
        // OD-39 re-record (owner-granted): P2.5a-4b moves the FPE arm's form
        // factor, PE and S2 to native `f64` (with the `prepareSfbPe` table
        // hybrid), so this 1829 -> 1827.
        // OD-40 re-record (owner-granted): P2.5b moves the FPE arm's S4/SCF Ld
        // lanes to native `f64`; with the OD-40 faithfulness hybrid this
        // returns to 1829. Both superseded values are retained verbatim above
        // -- 1827 in the superseded string below and 1829 in the OD-39 note.
        // M4A edit-list re-record (2026-12-16): the standard 36-byte
        // `edts`/`elst` box (plus trimmed `mvhd`/`tkhd` durations) grows the
        // container by 36 bytes, so this 1829 -> 1865; 1829 is retained
        // verbatim above.
        // ATH (2026-12-17) re-record (absolute-ATH fix, ADR-0006 §3.4 A-2
        // amendment; docs/fpe/BASELINES.md): 1865 -> 1824 (old value
        // retained verbatim above).
        // OD-42 re-record (2026-12-18, owner decision reversing OD-38): both
        // models off by default again, so 1824 -> 1920, landing exactly on
        // the `--no-perceptual` baseline pinned below.
        lines[1],
        "ok a.flac -> a.m4a (14 frames, 1920 bytes)",
        "{lines:?}"
    );
    assert!(
        lines[2].starts_with("ok b.flac -> b.m4a (5 frames, "),
        "{lines:?}"
    );
    assert!(
        lines[3].starts_with("summary: 2 converted, 0 failed, 0 existing, 0 ignored ("),
        "{lines:?}"
    );
}

/// The perceptual models are **off by default since OD-42** (they were on
/// by default under OD-38/OD-41, when this pin was reached only through the
/// opt-out), so the historical baseline output is now both the default and
/// the opt-out. This test pins that baseline (1920 bytes for the stereo
/// fixture after the 36-byte edit-list box; 1884 before it).
#[test]
fn cli_batch_no_perceptual_reproduces_the_baseline() {
    let workspace = TempDir::new("cli-batch-no-perceptual");
    let input = workspace.join("in");
    seed_file(&input, "a.flac", "stereo-48k-16.flac");
    let output = workspace.join("out");

    let result = run_cli(&[
        "--no-perceptual",
        input.to_str().unwrap(),
        output.to_str().unwrap(),
    ]);
    assert_eq!(
        result.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    let lines = stdout_lines(&result);
    assert!(
        // Bare lane label: no model is active, so the header must not claim one.
        lines[0].starts_with("batch: 1 files, format M4A, VBR-6, recursive, FPE, "),
        "{lines:?}"
    );
    // OD-34 re-record (2026-12-10, owner-granted): the historical
    // `--no-perceptual` byte count moves 1884 -> 1886 with the Phase 2 native
    // float M/S energies increment (PR #95). The 1884 value is retained
    // verbatim in this comment as the pre-OD-34 documented baseline; the
    // opt-out still differs from the perceptual-default lane, which is what
    // this assertion exists to prove.
    // OD-35 re-record (2026-12-13, owner-granted): P2.2 (native float
    // `mdct_scale`) + P2.3 (float short-block regroup) move this
    // 1886 -> 1887; 1884 and 1886 are retained verbatim above and it still
    // differs from the perceptual-default lane (1830 bytes).
    // OD-36 re-record (2026-12-14, owner-granted): P2.4 (native float TNS
    // autocorrelation and detection) moves this 1887 -> 1886; 1884 and 1887
    // are retained verbatim above, and the perceptual-default lane is 1829
    // (it also moved, see `cli_batch_reports_ok_lines_and_summary_with_exit_zero`).
    // OD-39 re-record (owner-granted): P2.5a-4b (native `f64` S1/S2 on the FPE
    // arm) moves this 1886 -> 1884, which happens to return to the original
    // pre-OD-34 documented baseline; 1886 is retained verbatim here and the
    // opt-out still differs from the perceptual-default lane (1827 bytes).
    // M4A edit-list re-record (2026-12-16): the standard 36-byte `edts`/`elst`
    // box grows this 1884 -> 1920; 1884 is retained verbatim in the notes
    // above.
    assert!(
        lines
            .iter()
            .any(|l| l == "ok a.flac -> a.m4a (14 frames, 1920 bytes)"),
        "the opt-out must reproduce the pre-perceptual-default byte count: {lines:?}"
    );
}

#[test]
fn cli_batch_writes_live_progress_to_stderr_and_results_to_stdout() {
    let workspace = TempDir::new("cli-batch-progress");
    let input = workspace.join("in");
    seed_file(&input, "a.flac", "stereo-48k-16.flac");
    seed_file(&input, "sub/b.flac", "mono-441k-16.flac");
    let output = workspace.join("out");

    let result = run_cli(&[
        "--jobs",
        "1",
        input.to_str().unwrap(),
        output.to_str().unwrap(),
    ]);
    assert_eq!(
        result.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert!(
        stderr.contains("Preparing 2 files across 2 albums"),
        "preparation header must precede per-file progress: {stderr}"
    );
    assert!(stderr.contains("Preparation"), "{stderr}");
    assert!(
        stderr.contains("Artwork discovery    2/2  100%"),
        "{stderr}"
    );
    assert!(
        stderr.contains("Loudness analysis    2/2  100%"),
        "{stderr}"
    );
    assert!(stderr.contains("Prepared             2 files"), "{stderr}");
    assert!(stderr.contains("Encoding"), "{stderr}");
    assert!(
        stderr.contains("Converted            2 converted, 0 skipped, 0 failed"),
        "{stderr}"
    );
    // Redirected output must be plain newline-delimited text, not a live
    // carriage-return display.
    assert!(
        !stderr.contains('\r'),
        "redirected progress must not use \\r"
    );
    assert!(
        !stderr.contains("encoding..."),
        "normal mode should not emit a line per file: {stderr}"
    );
    // Stdout keeps the scriptable result and summary shapes.
    let lines = stdout_lines(&result);
    assert!(
        lines.iter().any(|l| l.starts_with("ok a.flac -> a.m4a ")),
        "{lines:?}"
    );
    assert!(
        lines
            .iter()
            .any(|l| l.starts_with("ok sub/b.flac -> sub/b.m4a ")),
        "{lines:?}"
    );
    assert!(
        lines
            .last()
            .unwrap()
            .starts_with("summary: 2 converted, 0 failed, 0 existing, 0 ignored ("),
        "{lines:?}"
    );
}

#[test]
fn cli_batch_progress_keeps_long_nested_paths_visible() {
    let workspace = TempDir::new("cli-batch-long-progress");
    let input = workspace.join("in");
    let long_name = format!("{}.flac", "very-long-track-name-".repeat(6));
    seed_file(
        &input,
        &format!("album/disc/{long_name}"),
        "stereo-48k-16.flac",
    );
    let output = workspace.join("out");

    let result = run_cli(&[
        "--verbose",
        input.to_str().unwrap(),
        output.to_str().unwrap(),
    ]);
    assert_eq!(
        result.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert!(
        stderr.contains(&format!("  encoding album/disc/{long_name}")),
        "{stderr}"
    );
    assert!(
        stderr.contains(&format!("  done     album/disc/{long_name}")),
        "{stderr}"
    );
}

#[test]
fn cli_batch_quiet_suppresses_progress_but_keeps_findings() {
    let workspace = TempDir::new("cli-batch-quiet-progress");
    let input = workspace.join("in");
    seed_file(&input, "good.flac", "stereo-48k-16.flac");
    seed_file(&input, "bad.flac", "three-channel-48k-16.flac");
    let output = workspace.join("out");

    let result = run_cli(&["--quiet", input.to_str().unwrap(), output.to_str().unwrap()]);
    assert_eq!(result.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert!(
        !stderr.contains("encoding...") && !stderr.contains("done"),
        "quiet must suppress normal progress: {stderr}"
    );
    assert!(
        stderr.contains("error: bad.flac:"),
        "failures remain visible: {stderr}"
    );
    let lines = stdout_lines(&result);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].starts_with("summary: "), "{lines:?}");
}

#[test]
fn cli_batch_dry_run_prints_plan_without_progress_lines() {
    let workspace = TempDir::new("cli-batch-dry-progress");
    let input = workspace.join("in");
    seed_file(&input, "a.flac", "stereo-48k-16.flac");
    let output = workspace.join("out");

    let result = run_cli(&[
        "--dry-run",
        input.to_str().unwrap(),
        output.to_str().unwrap(),
    ]);
    assert_eq!(result.status.code(), Some(0));
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert!(
        stderr.is_empty(),
        "dry runs must not pretend to encode: {stderr}"
    );
    let lines = stdout_lines(&result);
    assert!(
        lines.iter().any(|l| l == "plan a.flac -> a.m4a"),
        "{lines:?}"
    );
    assert!(!output.exists());
}

#[test]
fn cli_batch_warning_heavy_output_stays_throttled() {
    // Each 24-bit file emits a precision warning; diagnostics must not reset
    // the non-interactive progress throttle and produce a line per file.
    let workspace = TempDir::new("cli-batch-throttled");
    let input = workspace.join("in");
    for index in 0..20 {
        seed_file(
            &input,
            &format!("track-{index:02}.flac"),
            "stereo-48k-24.flac",
        );
    }
    let output = workspace.join("out");

    let result = run_cli(&[
        "--jobs",
        "1",
        input.to_str().unwrap(),
        output.to_str().unwrap(),
    ]);
    assert_eq!(
        result.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert!(!stderr.contains('\r'), "redirected output must not use \\r");
    let file_lines: Vec<&str> = stderr
        .lines()
        .filter(|line| line.contains("Files") && line.contains('%'))
        .collect();
    assert!(
        file_lines.len() <= 12,
        "progress must stay throttled despite per-file warnings ({} lines): {stderr}",
        file_lines.len()
    );
    let warnings = stderr
        .lines()
        .filter(|line| line.starts_with("warning: "))
        .count();
    assert!(
        warnings >= 20,
        "every file must still warn (at least the 24-bit notice): {stderr}"
    );
}

#[test]
fn cli_batch_partial_failure_exits_one_with_fail_lines() {
    let workspace = TempDir::new("cli-batch-partial");
    let input = workspace.join("in");
    seed_file(&input, "good.flac", "stereo-48k-16.flac");
    seed_file(&input, "bad.flac", "three-channel-48k-16.flac");
    let output = workspace.join("out");

    let result = run_cli(&[input.to_str().unwrap(), output.to_str().unwrap()]);
    assert_eq!(result.status.code(), Some(1));
    let lines = stdout_lines(&result);
    assert!(
        lines
            .iter()
            .any(|l| l == "fail bad.flac: UnsupportedChannels"),
        "{lines:?}"
    );
    assert!(
        lines
            .iter()
            .any(|l| l.starts_with("ok good.flac -> good.m4a ")),
        "{lines:?}"
    );
    assert!(
        lines
            .last()
            .unwrap()
            .starts_with("summary: 1 converted, 1 failed, 0 existing, 0 ignored ("),
        "{lines:?}"
    );
    let stderr = String::from_utf8_lossy(&result.stderr).into_owned();
    assert!(stderr.contains("bad.flac"), "{stderr}");
    assert!(stderr.contains("unsupported channel count 3"), "{stderr}");
    assert!(output.join("good.m4a").is_file());
}

#[test]
fn cli_batch_24_bit_warns_once_per_affected_file() {
    let workspace = TempDir::new("cli-batch-24");
    let input = workspace.join("in");
    seed_file(&input, "plain.flac", "stereo-48k-16.flac");
    seed_file(&input, "deep.flac", "stereo-48k-24.flac");
    let output = workspace.join("out");

    let result = run_cli(&[input.to_str().unwrap(), output.to_str().unwrap()]);
    assert_eq!(
        result.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    let stderr = String::from_utf8_lossy(&result.stderr);
    // Exactly one precision notice naming the 24-bit file — not one per PCM
    // chunk, and none for the 16-bit file. (Tag warnings for both files may
    // also be present; they are out of scope for this assertion.)
    let precision: Vec<&str> = stderr
        .lines()
        .filter(|line| line.contains("24-bit → 16-bit (TPDF dither)"))
        .collect();
    assert_eq!(precision.len(), 1, "{stderr}");
    assert!(precision[0].contains("deep.flac"), "{stderr}");
    assert!(output.join("plain.m4a").is_file());
    assert!(output.join("deep.m4a").is_file());
    assert_no_temp_files_anywhere(&output);
}

#[test]
fn cli_batch_24_bit_dry_run_emits_no_warning() {
    let workspace = TempDir::new("cli-batch-24-dryrun");
    let input = workspace.join("in");
    seed_file(&input, "deep.flac", "stereo-48k-24.flac");
    let output = workspace.join("out");

    let result = run_cli(&[
        "--dry-run",
        input.to_str().unwrap(),
        output.to_str().unwrap(),
    ]);
    assert_eq!(result.status.code(), Some(0));
    // Dry runs never decode, so the precision warning must not appear.
    assert!(
        String::from_utf8_lossy(&result.stderr).is_empty(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert!(!output.exists(), "dry run must create nothing");
}

#[test]
fn cli_batch_24_bit_no_tags_still_warns_about_precision() {
    let workspace = TempDir::new("cli-batch-24-notags");
    let input = workspace.join("in");
    seed_file(&input, "deep.flac", "stereo-48k-24.flac");
    let output = workspace.join("out");

    let result = run_cli(&[
        "--no-tags",
        input.to_str().unwrap(),
        output.to_str().unwrap(),
    ]);
    assert_eq!(
        result.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    let stderr = String::from_utf8_lossy(&result.stderr);
    // The precision notice is not a tag warning: `--no-tags` suppresses tag
    // warnings but must preserve it.
    let precision: Vec<&str> = stderr
        .lines()
        .filter(|line| line.contains("24-bit → 16-bit (TPDF dither)"))
        .collect();
    assert_eq!(precision.len(), 1, "{stderr}");
    assert!(
        !stderr.contains("missing title"),
        "tag warnings must stay suppressed: {stderr}"
    );
    assert!(output.join("deep.m4a").is_file());
}

#[test]
fn cli_batch_usage_errors_exit_two() {
    let workspace = TempDir::new("cli-batch-usage");
    let input = workspace.join("in");
    seed_file(&input, "a.flac", "stereo-48k-16.flac");
    let output = workspace.join("out");

    // Unknown flag.
    let result = run_cli(&["--bogus", input.to_str().unwrap(), output.to_str().unwrap()]);
    assert_eq!(result.status.code(), Some(2));
    // Three positionals.
    let result = run_cli(&[input.to_str().unwrap(), output.to_str().unwrap(), "extra"]);
    assert_eq!(result.status.code(), Some(2));
    // Verbose + quiet conflict.
    let result = run_cli(&[
        "-v",
        "-q",
        input.to_str().unwrap(),
        output.to_str().unwrap(),
    ]);
    assert_eq!(result.status.code(), Some(2));
    // Invalid format value.
    let result = run_cli(&[
        "--format",
        "wav",
        input.to_str().unwrap(),
        output.to_str().unwrap(),
    ]);
    assert_eq!(result.status.code(), Some(2));
    // Batch-only flag on a file input.
    let file = fixture("stereo-48k-16.flac");
    let result = run_cli(&[
        "--dry-run",
        file.to_str().unwrap(),
        output.join("x.m4a").to_str().unwrap(),
    ]);
    assert_eq!(result.status.code(), Some(2));
}

#[test]
fn cli_batch_setup_failures_exit_three() {
    let workspace = TempDir::new("cli-batch-setup");
    let input = workspace.join("in");
    seed_file(&input, "a.flac", "stereo-48k-16.flac");

    // Missing input.
    let result = run_cli(&[
        workspace.join("missing").to_str().unwrap(),
        workspace.join("o1").to_str().unwrap(),
    ]);
    assert_eq!(result.status.code(), Some(3), "missing input");
    // Empty directory.
    let empty = workspace.join("empty");
    fs::create_dir(&empty).unwrap();
    let result = run_cli(&[
        empty.to_str().unwrap(),
        workspace.join("o2").to_str().unwrap(),
    ]);
    assert_eq!(result.status.code(), Some(3), "empty dir");
    // No eligible FLAC.
    let noflac = workspace.join("noflac");
    fs::create_dir(&noflac).unwrap();
    write_text(&noflac, "a.txt", b"x");
    let result = run_cli(&[
        noflac.to_str().unwrap(),
        workspace.join("o3").to_str().unwrap(),
    ]);
    assert_eq!(result.status.code(), Some(3), "no FLAC");
    // Same root.
    let result = run_cli(&[input.to_str().unwrap(), input.to_str().unwrap()]);
    assert_eq!(result.status.code(), Some(3), "same root");
    // Output root under a regular file.
    let blocker = workspace.join("blocker");
    fs::write(&blocker, b"x").unwrap();
    let result = run_cli(&[
        input.to_str().unwrap(),
        blocker.join("sub").to_str().unwrap(),
    ]);
    assert_eq!(result.status.code(), Some(3), "uncreatable root");
    assert!(!blocker.join("sub").exists());
}

#[test]
fn cli_batch_quiet_prints_only_the_summary() {
    let workspace = TempDir::new("cli-batch-quiet");
    let input = workspace.join("in");
    seed_file(&input, "a.flac", "stereo-48k-16.flac");
    write_text(&input, "skip.txt", b"x");
    let output = workspace.join("out");

    let result = run_cli(&["-q", input.to_str().unwrap(), output.to_str().unwrap()]);
    assert_eq!(result.status.code(), Some(0));
    let lines = stdout_lines(&result);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(
        lines[0].starts_with("summary: 1 converted, 0 failed, 0 existing, 1 ignored ("),
        "{lines:?}"
    );

    // Quiet mode still reports failures on stderr and exits 1.
    seed_file(&input, "bad.flac", "three-channel-48k-16.flac");
    let output2 = workspace.join("out2");
    let result = run_cli(&[
        "--quiet",
        input.to_str().unwrap(),
        output2.to_str().unwrap(),
    ]);
    assert_eq!(result.status.code(), Some(1));
    let lines = stdout_lines(&result);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(
        lines[0].starts_with("summary: 1 converted, 1 failed, 0 existing, 1 ignored ("),
        "{lines:?}"
    );
    assert!(String::from_utf8_lossy(&result.stderr).contains("bad.flac"));
}

#[test]
fn cli_batch_verbose_reports_ignores_and_details() {
    let workspace = TempDir::new("cli-batch-verbose");
    let input = workspace.join("in");
    seed_file(&input, "a.flac", "stereo-48k-16.flac");
    write_text(&input, "skip.txt", b"x");
    let output = workspace.join("out");

    let result = run_cli(&[
        "--verbose",
        input.to_str().unwrap(),
        output.to_str().unwrap(),
    ]);
    assert_eq!(result.status.code(), Some(0));
    let lines = stdout_lines(&result);
    assert!(
        lines[0].starts_with("batch: 1 files, format M4A, VBR-6, recursive"),
        "{lines:?}"
    );
    assert!(
        lines
            .iter()
            .any(|l| l == "ignore skip.txt (unsupported extension)"),
        "{lines:?}"
    );
    assert!(
        // 1920 bytes: the default FPE lane runs neither model since OD-42
        // (see `cli_batch_reports_ok_lines_and_summary_with_exit_zero`).
        // OD-34 re-record (2026-12-10, owner-granted): 1839 -> 1837 with the
        // Phase 2 native float M/S energies increment (PR #95); old value
        // retained verbatim in the comment line above.
        // OD-35 re-record (2026-12-13, owner-granted): 1837 -> 1830 with P2.2
        // (native float `mdct_scale`) + P2.3 (float short-block regroup).
        // OD-36 re-record (2026-12-14, owner-granted): 1830 -> 1829 with P2.4
        // (native float TNS autocorrelation and detection).
        // OD-39 re-record (owner-granted): 1829 -> 1827 with P2.5a-4b (native
        // `f64` S1/S2 on the FPE arm).
        // OD-40 re-record (owner-granted): back to 1829 with P2.5b (native
        // `f64` S4/SCF Ld lanes + the OD-40 faithfulness hybrid); 1827 is
        // retained verbatim in the OD-39 note above.
        // M4A edit-list re-record (2026-12-16): 1829 -> 1865 with the 36-byte
        // `edts`/`elst` box; 1829 is retained verbatim above.
        // ATH (2026-12-17) re-record (absolute-ATH fix; docs/fpe/BASELINES.md):
        // 1865 -> 1824 (old value retained verbatim above).
        // OD-42 re-record (2026-12-18): 1824 -> 1920 (both models off by
        // default again; old value retained verbatim above).
        lines
            .iter()
            .any(|l| l.starts_with("ok a.flac -> a.m4a (14 frames, 1920 bytes, 48000 Hz, stereo")),
        "{lines:?}"
    );
}

#[test]
fn cli_batch_dry_run_writes_nothing() {
    let workspace = TempDir::new("cli-batch-dryrun");
    let input = workspace.join("in");
    seed_file(&input, "a.flac", "stereo-48k-16.flac");
    seed_file(&input, "sub/b.flac", "mono-441k-16.flac");
    let output = workspace.join("out");

    let result = run_cli(&[
        "--dry-run",
        input.to_str().unwrap(),
        output.to_str().unwrap(),
    ]);
    assert_eq!(result.status.code(), Some(0));
    let lines = stdout_lines(&result);
    assert!(lines[0].contains("dry-run"), "{lines:?}");
    assert!(
        lines.iter().any(|l| l == "plan a.flac -> a.m4a"),
        "{lines:?}"
    );
    assert!(
        lines.iter().any(|l| l == "plan sub/b.flac -> sub/b.m4a"),
        "{lines:?}"
    );
    assert!(
        lines
            .last()
            .unwrap()
            .starts_with("dry-run: 2 converted, 0 failed, 0 existing, 0 ignored ("),
        "{lines:?}"
    );
    assert!(!output.exists(), "dry run must create nothing");
}

#[test]
fn cli_batch_flag_precedence_and_format_forms() {
    let workspace = TempDir::new("cli-batch-flags");
    let input = workspace.join("in");
    seed_file(&input, "top.flac", "stereo-48k-16.flac");
    seed_file(&input, "sub/nested.flac", "mono-441k-16.flac");

    // Last of --recursive/--no-recursive wins: --no-recursive last.
    let out1 = workspace.join("o1");
    let result = run_cli(&[
        "--recursive",
        "--no-recursive",
        input.to_str().unwrap(),
        out1.to_str().unwrap(),
    ]);
    assert_eq!(result.status.code(), Some(0));
    assert!(out1.join("top.m4a").is_file());
    assert!(!out1.join("sub/nested.m4a").exists());

    // Reverse order: recursive wins.
    let out2 = workspace.join("o2");
    let result = run_cli(&[
        "--no-recursive",
        "--recursive",
        input.to_str().unwrap(),
        out2.to_str().unwrap(),
    ]);
    assert_eq!(result.status.code(), Some(0));
    assert!(out2.join("sub/nested.m4a").is_file());

    // --format= form selects ADTS with canonical .aac outputs.
    let out3 = workspace.join("o3");
    let result = run_cli(&[
        "--format=adts",
        "--no-recursive",
        input.to_str().unwrap(),
        out3.to_str().unwrap(),
    ]);
    assert_eq!(result.status.code(), Some(0));
    let bytes = fs::read(out3.join("top.aac")).unwrap();
    assert_eq!(bytes[0], 0xFF);
    assert!(!out3.join("top.adts").exists());
    assert!(!out3.join("top.m4a").exists());
}

#[test]
fn cli_batch_default_format_is_m4a_and_adts_is_explicit() {
    let workspace = TempDir::new("cli-batch-format");
    let input = workspace.join("in");
    seed_file(&input, "a.flac", "stereo-48k-16.flac");

    let out_m4a = workspace.join("default");
    let result = run_cli(&[input.to_str().unwrap(), out_m4a.to_str().unwrap()]);
    assert_eq!(result.status.code(), Some(0));
    assert!(out_m4a.join("a.m4a").is_file());
    assert_eq!(&fs::read(out_m4a.join("a.m4a")).unwrap()[4..8], b"ftyp");

    let out_adts = workspace.join("explicit");
    let result = run_cli(&[
        "--format",
        "adts",
        input.to_str().unwrap(),
        out_adts.to_str().unwrap(),
    ]);
    assert_eq!(result.status.code(), Some(0));
    assert!(out_adts.join("a.aac").is_file());
    assert!(!out_adts.join("a.m4a").exists());
}

// ---------------------------------------------------------------------------
// M8.3: --skip-existing (safe batch reruns)
// ---------------------------------------------------------------------------

#[test]
fn skip_existing_leaves_sentinels_untouched_without_decoding() {
    let workspace = TempDir::new("skip-sentinel");
    let input = workspace.join("in");
    seed_file(&input, "good.flac", "stereo-48k-16.flac");
    // A corrupt source behind a pre-existing destination proves skipped files
    // are never decoded: decoding it would fail the run.
    seed_file(&input, "broken.flac", "truncated-stereo-48k-16.flac");
    let output = workspace.join("out");
    fs::create_dir_all(&output).unwrap();
    fs::write(output.join("good.m4a"), b"sentinel-good").unwrap();
    fs::write(output.join("broken.m4a"), b"sentinel-broken").unwrap();

    let plan = plan_batch(&input, &output, OutputFormat::M4a, true).unwrap();
    let outcome = execute_plan(&plan, OutputFormat::M4a, false, true).unwrap();
    assert_eq!(outcome.summary.converted, 0);
    assert_eq!(outcome.summary.failed, 0);
    assert_eq!(outcome.summary.existing, 0);
    assert_eq!(outcome.summary.skipped, 2);
    assert!(
        outcome.results.iter().all(|result| result.is_skipped()),
        "every item must be a skip: {:?}",
        outcome.results
    );
    assert_eq!(fs::read(output.join("good.m4a")).unwrap(), b"sentinel-good");
    assert_eq!(
        fs::read(output.join("broken.m4a")).unwrap(),
        b"sentinel-broken"
    );
    assert_no_temp_files_anywhere(&output);
}

#[test]
fn skip_existing_mixes_skips_and_conversions() {
    let workspace = TempDir::new("skip-mixed");
    let input = workspace.join("in");
    seed_file(&input, "old.flac", "stereo-48k-16.flac");
    seed_file(&input, "new.flac", "mono-441k-16.flac");
    let output = workspace.join("out");
    fs::create_dir_all(&output).unwrap();
    fs::write(output.join("old.m4a"), b"sentinel").unwrap();

    let plan = plan_batch(&input, &output, OutputFormat::M4a, true).unwrap();
    let outcome = execute_plan(&plan, OutputFormat::M4a, false, true).unwrap();
    assert_eq!(outcome.summary.converted, 1);
    assert_eq!(outcome.summary.failed, 0);
    assert_eq!(outcome.summary.skipped, 1);
    assert_eq!(fs::read(output.join("old.m4a")).unwrap(), b"sentinel");
    parse_mp4(&fs::read(output.join("new.m4a")).unwrap());
    assert_no_temp_files_anywhere(&output);
}

#[test]
fn skip_existing_fully_skipped_album_skips_loudness_analysis() {
    // Both destinations exist: the album is never analyzed, so even a
    // corrupt source behind an existing destination costs no decode and
    // produces no loudness failure. A completed library therefore reruns
    // as a metadata-only no-op.
    let workspace = TempDir::new("skip-fully-skipped-album");
    let input = workspace.join("in");
    seed_file(&input, "broken.flac", "truncated-stereo-48k-16.flac");
    seed_file(&input, "good.flac", "stereo-48k-16.flac");
    let output = workspace.join("out");
    fs::create_dir_all(&output).unwrap();
    fs::write(output.join("broken.m4a"), b"sentinel-broken").unwrap();
    fs::write(output.join("good.m4a"), b"sentinel-good").unwrap();

    let plan = plan_batch(&input, &output, OutputFormat::M4a, true).unwrap();
    let mut events = Vec::new();
    let execution = execute_plan_with_options_and_events(
        &plan,
        OutputFormat::M4a,
        &BatchOptions {
            skip_existing: true,
            jobs: 1,
            ..BatchOptions::default()
        },
        |event| events.push(event),
    )
    .unwrap();
    assert_eq!(execution.outcome.summary.converted, 0);
    assert_eq!(execution.outcome.summary.failed, 0);
    assert_eq!(execution.outcome.summary.skipped, 2);
    assert!(
        events
            .iter()
            .all(|event| !matches!(event, ProgressEvent::LoudnessFinished { .. })),
        "fully skipped album must not be analyzed: {events:?}"
    );
    let preparation = events.iter().find_map(|event| match event {
        ProgressEvent::PreparationFinished {
            prepared,
            failed,
            skipped,
            loudness_completed,
            loudness_total,
            ..
        } => Some((
            *prepared,
            *failed,
            *skipped,
            *loudness_completed,
            *loudness_total,
        )),
        _ => None,
    });
    assert_eq!(
        preparation,
        Some((0, 0, 2, 0, 0)),
        "(prepared, failed, skipped, loudness_completed, loudness_total): {events:?}"
    );
    assert_eq!(
        fs::read(output.join("broken.m4a")).unwrap(),
        b"sentinel-broken"
    );
    assert_eq!(fs::read(output.join("good.m4a")).unwrap(), b"sentinel-good");
    assert_no_temp_files_anywhere(&output);
}

#[test]
fn skip_existing_mixed_album_still_analyzes_skipped_members() {
    // One destination exists, one converts: the album is mixed, so skipped
    // members still participate in loudness analysis (album gains are
    // never subset results). The corrupt skipped source fails analysis —
    // proving it was read — without failing the run or touching the
    // sentinel; the good file converts.
    let workspace = TempDir::new("skip-mixed-album");
    let input = workspace.join("in");
    seed_file(&input, "broken.flac", "truncated-stereo-48k-16.flac");
    seed_file(&input, "good.flac", "stereo-48k-16.flac");
    let output = workspace.join("out");
    fs::create_dir_all(&output).unwrap();
    fs::write(output.join("broken.m4a"), b"sentinel-broken").unwrap();

    let plan = plan_batch(&input, &output, OutputFormat::M4a, true).unwrap();
    let mut events = Vec::new();
    let execution = execute_plan_with_options_and_events(
        &plan,
        OutputFormat::M4a,
        &BatchOptions {
            skip_existing: true,
            jobs: 1,
            ..BatchOptions::default()
        },
        |event| events.push(event),
    )
    .unwrap();
    assert_eq!(execution.outcome.summary.converted, 1);
    assert_eq!(execution.outcome.summary.failed, 0);
    assert_eq!(execution.outcome.summary.skipped, 1);
    let loudness_events: Vec<_> = events
        .iter()
        .filter_map(|event| match event {
            ProgressEvent::LoudnessFinished {
                relative_input,
                outcome,
                ..
            } => Some((relative_input.clone(), *outcome)),
            _ => None,
        })
        .collect();
    assert_eq!(
        loudness_events.len(),
        2,
        "both members analyzed: {events:?}"
    );
    assert!(
        loudness_events.iter().any(|(relative, outcome)| {
            relative == Path::new("broken.flac") && *outcome == LoudnessOutcome::Failed
        }),
        "corrupt skipped member must fail analysis: {loudness_events:?}"
    );
    let preparation = events.iter().find_map(|event| match event {
        ProgressEvent::PreparationFinished {
            prepared,
            failed,
            skipped,
            loudness_completed,
            loudness_total,
            ..
        } => Some((
            *prepared,
            *failed,
            *skipped,
            *loudness_completed,
            *loudness_total,
        )),
        _ => None,
    });
    // `failed` counts only converting files whose analysis failed; the
    // corrupt member is accounted under `skipped` (checked first).
    assert_eq!(
        preparation,
        Some((1, 0, 1, 2, 2)),
        "(prepared, failed, skipped, loudness_completed, loudness_total): {events:?}"
    );
    assert_eq!(
        fs::read(output.join("broken.m4a")).unwrap(),
        b"sentinel-broken"
    );
    parse_mp4(&fs::read(output.join("good.m4a")).unwrap());
    assert_no_temp_files_anywhere(&output);
}

#[test]
fn skip_existing_does_not_hide_unrelated_failures() {
    let workspace = TempDir::new("skip-failure");
    let input = workspace.join("in");
    seed_file(&input, "done.flac", "stereo-48k-16.flac");
    seed_file(&input, "bad.flac", "three-channel-48k-16.flac");
    let output = workspace.join("out");
    fs::create_dir_all(&output).unwrap();
    fs::write(output.join("done.m4a"), b"sentinel").unwrap();

    let plan = plan_batch(&input, &output, OutputFormat::M4a, true).unwrap();
    let outcome = execute_plan(&plan, OutputFormat::M4a, false, true).unwrap();
    assert_eq!(outcome.summary.converted, 0);
    assert_eq!(outcome.summary.failed, 1);
    assert_eq!(outcome.summary.skipped, 1);
    assert!(
        outcome.results.iter().any(|result| matches!(
            &result.outcome,
            BatchFileOutcome::Failed {
                category: "UnsupportedChannels",
                ..
            }
        )),
        "the real failure must still be reported: {:?}",
        outcome.results
    );
}

#[test]
fn without_flag_existing_destinations_still_fail() {
    // Default behavior is unchanged by the flag's existence.
    let workspace = TempDir::new("skip-default");
    let input = workspace.join("in");
    seed_file(&input, "a.flac", "stereo-48k-16.flac");
    let output = workspace.join("out");
    fs::create_dir_all(&output).unwrap();
    fs::write(output.join("a.m4a"), b"sentinel").unwrap();

    let plan = plan_batch(&input, &output, OutputFormat::M4a, true).unwrap();
    let outcome = execute_plan(&plan, OutputFormat::M4a, false, false).unwrap();
    assert_eq!(outcome.summary.converted, 0);
    assert_eq!(outcome.summary.failed, 1);
    assert_eq!(outcome.summary.existing, 1);
    assert_eq!(outcome.summary.skipped, 0);
}

#[test]
fn skip_existing_dry_run_plans_and_skips_without_writing() {
    let workspace = TempDir::new("skip-dryrun");
    let input = workspace.join("in");
    seed_file(&input, "done.flac", "stereo-48k-16.flac");
    seed_file(&input, "todo.flac", "mono-441k-16.flac");
    let output = workspace.join("out");
    fs::create_dir_all(&output).unwrap();
    fs::write(output.join("done.m4a"), b"sentinel").unwrap();

    let plan = plan_batch(&input, &output, OutputFormat::M4a, true).unwrap();
    let outcome = execute_plan(&plan, OutputFormat::M4a, true, true).unwrap();
    assert_eq!(outcome.summary.converted, 1);
    assert_eq!(outcome.summary.failed, 0);
    assert_eq!(outcome.summary.skipped, 1);
    assert!(
        outcome
            .results
            .iter()
            .any(|result| matches!(result.outcome, BatchFileOutcome::Planned)),
        "free destinations must still be planned"
    );
    assert_eq!(fs::read(output.join("done.m4a")).unwrap(), b"sentinel");
    assert!(
        !output.join("todo.m4a").exists(),
        "dry run must write nothing"
    );
    assert_no_temp_files_anywhere(&output);
}

#[test]
fn skip_existing_keeps_duplicate_detection_fatal() {
    let workspace = TempDir::new("skip-dup");
    let input = workspace.join("in");
    fs::create_dir(&input).unwrap();
    seed_file(&input, "A.flac", "stereo-48k-16.flac");
    if fs::copy(fixture("mono-441k-16.flac"), input.join("a.flac")).is_err()
        || same_file_hard_check(&input.join("A.flac"), &input.join("a.flac"))
    {
        eprintln!("case-insensitive filesystem: duplicate-source test not applicable");
        return;
    }
    let output = workspace.join("out");
    // Planning itself refuses the ambiguous plan, flag or not.
    let err = plan_batch(&input, &output, OutputFormat::M4a, true).unwrap_err();
    assert!(
        matches!(err, BatchError::DuplicateDestination { .. }),
        "{err:?}"
    );
    assert!(!output.exists(), "nothing may be converted or created");
}

#[test]
fn skip_existing_turns_publication_races_into_skips() {
    use std::sync::{Arc, Barrier};
    use std::thread;

    let workspace = TempDir::new("skip-race");
    let input = workspace.join("in");
    seed_file(&input, "a.flac", "stereo-48k-16.flac");
    let output = workspace.join("out");

    let plan = Arc::new(plan_batch(&input, &output, OutputFormat::M4a, true).unwrap());
    let barrier = Arc::new(Barrier::new(3));
    let mut handles = Vec::new();
    for _ in 0..2 {
        let plan = Arc::clone(&plan);
        let barrier = Arc::clone(&barrier);
        handles.push(thread::spawn(move || {
            barrier.wait();
            execute_plan(&plan, OutputFormat::M4a, false, true).unwrap()
        }));
    }
    barrier.wait();
    let outcomes: Vec<_> = handles.into_iter().map(|h| h.join().unwrap()).collect();

    let converted: u64 = outcomes.iter().map(|o| o.summary.converted).sum();
    let skipped: u64 = outcomes.iter().map(|o| o.summary.skipped).sum();
    let failed: u64 = outcomes.iter().map(|o| o.summary.failed).sum();
    assert_eq!(converted, 1, "exactly one racer must win");
    assert_eq!(skipped, 1, "the loser must skip, not fail");
    assert_eq!(failed, 0, "no failures in a skip race");
    parse_mp4(&fs::read(output.join("a.m4a")).unwrap());
    assert_no_temp_files_anywhere(&output);
}

#[test]
fn cli_skip_existing_rerun_succeeds_without_modifying_outputs() {
    let workspace = TempDir::new("cli-skip-rerun");
    let input = workspace.join("in");
    seed_file(&input, "b.flac", "mono-441k-16.flac");
    seed_file(&input, "a.flac", "stereo-48k-16.flac");
    let output = workspace.join("out");

    let first = run_cli(&[input.to_str().unwrap(), output.to_str().unwrap()]);
    assert_eq!(first.status.code(), Some(0));
    let before_a = fs::read(output.join("a.m4a")).unwrap();
    let before_b = fs::read(output.join("b.m4a")).unwrap();

    // Default rerun still fails on existing destinations (M8.2 behavior).
    let rerun = run_cli(&[input.to_str().unwrap(), output.to_str().unwrap()]);
    assert_eq!(rerun.status.code(), Some(1));
    assert!(
        !String::from_utf8_lossy(&rerun.stdout).contains("skipped"),
        "default summary shape must not mention skips"
    );

    // Flagged rerun is a successful no-op with byte-identical outputs.
    let skipped = run_cli(&[
        "--skip-existing",
        input.to_str().unwrap(),
        output.to_str().unwrap(),
    ]);
    assert_eq!(
        skipped.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&skipped.stderr)
    );
    let lines = stdout_lines(&skipped);
    assert!(lines[0].contains("skip-existing"), "{lines:?}");
    assert!(
        lines.iter().any(|l| l == "skip a.flac -> a.m4a (exists)"),
        "{lines:?}"
    );
    assert!(
        lines.iter().any(|l| l == "skip b.flac -> b.m4a (exists)"),
        "{lines:?}"
    );
    assert!(
        lines
            .last()
            .unwrap()
            .starts_with("summary: 0 converted, 0 failed, 0 existing, 0 ignored, 2 skipped ("),
        "{lines:?}"
    );
    assert!(
        !String::from_utf8_lossy(&skipped.stderr).contains("warning:"),
        "skip rerun must not warn: {}",
        String::from_utf8_lossy(&skipped.stderr)
    );
    assert_eq!(fs::read(output.join("a.m4a")).unwrap(), before_a);
    assert_eq!(fs::read(output.join("b.m4a")).unwrap(), before_b);
}

#[test]
fn cli_skip_existing_mixed_run_converts_missing_and_reports_failures() {
    let workspace = TempDir::new("cli-skip-mixed");
    let input = workspace.join("in");
    seed_file(&input, "done.flac", "stereo-48k-16.flac");
    seed_file(&input, "todo.flac", "mono-441k-16.flac");
    seed_file(&input, "bad.flac", "three-channel-48k-16.flac");
    let output = workspace.join("out");
    fs::create_dir_all(&output).unwrap();
    fs::write(output.join("done.m4a"), b"sentinel").unwrap();

    let result = run_cli(&[
        "--skip-existing",
        input.to_str().unwrap(),
        output.to_str().unwrap(),
    ]);
    assert_eq!(result.status.code(), Some(1));
    let lines = stdout_lines(&result);
    assert!(
        lines
            .iter()
            .any(|l| l == "skip done.flac -> done.m4a (exists)"),
        "{lines:?}"
    );
    assert!(
        lines
            .iter()
            .any(|l| l.starts_with("ok todo.flac -> todo.m4a ")),
        "{lines:?}"
    );
    assert!(
        lines
            .iter()
            .any(|l| l == "fail bad.flac: UnsupportedChannels"),
        "{lines:?}"
    );
    assert!(
        lines
            .last()
            .unwrap()
            .starts_with("summary: 1 converted, 1 failed, 0 existing, 0 ignored, 1 skipped ("),
        "{lines:?}"
    );
    assert_eq!(fs::read(output.join("done.m4a")).unwrap(), b"sentinel");
}

#[test]
fn cli_skip_existing_dry_run_reports_plans_and_skips() {
    let workspace = TempDir::new("cli-skip-dryrun");
    let input = workspace.join("in");
    seed_file(&input, "done.flac", "stereo-48k-16.flac");
    seed_file(&input, "todo.flac", "mono-441k-16.flac");
    let output = workspace.join("out");
    fs::create_dir_all(&output).unwrap();
    fs::write(output.join("done.m4a"), b"sentinel").unwrap();

    let result = run_cli(&[
        "--skip-existing",
        "--dry-run",
        input.to_str().unwrap(),
        output.to_str().unwrap(),
    ]);
    assert_eq!(result.status.code(), Some(0));
    let lines = stdout_lines(&result);
    assert!(
        lines.iter().any(|l| l == "plan todo.flac -> todo.m4a"),
        "{lines:?}"
    );
    assert!(
        lines
            .iter()
            .any(|l| l == "skip done.flac -> done.m4a (exists)"),
        "{lines:?}"
    );
    assert!(
        lines
            .last()
            .unwrap()
            .starts_with("dry-run: 1 converted, 0 failed, 0 existing, 0 ignored, 1 skipped ("),
        "{lines:?}"
    );
    assert!(
        !output.join("todo.m4a").exists(),
        "dry run must write nothing"
    );
}

#[test]
fn cli_skip_existing_with_single_file_input_is_a_usage_error() {
    let workspace = TempDir::new("cli-skip-single");
    let output = workspace.join("out.m4a");
    let result = run_cli(&[
        "--skip-existing",
        fixture("stereo-48k-16.flac").to_str().unwrap(),
        output.to_str().unwrap(),
    ]);
    assert_eq!(result.status.code(), Some(2));
    assert!(
        String::from_utf8_lossy(&result.stderr)
            .contains("--skip-existing requires a directory input"),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert!(!output.exists());
}

#[test]
fn cli_skip_existing_quiet_prints_only_the_summary() {
    let workspace = TempDir::new("cli-skip-quiet");
    let input = workspace.join("in");
    seed_file(&input, "a.flac", "stereo-48k-16.flac");
    let output = workspace.join("out");

    let first = run_cli(&["-q", input.to_str().unwrap(), output.to_str().unwrap()]);
    assert_eq!(first.status.code(), Some(0));
    let rerun = run_cli(&[
        "--skip-existing",
        "-q",
        input.to_str().unwrap(),
        output.to_str().unwrap(),
    ]);
    assert_eq!(rerun.status.code(), Some(0));
    let lines = stdout_lines(&rerun);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(
        lines[0].starts_with("summary: 0 converted, 0 failed, 0 existing, 0 ignored, 1 skipped ("),
        "{lines:?}"
    );
}

#[test]
fn stale_temporary_files_are_never_confused_with_outputs() {
    // A crash orphan keeps the recognizable prefix but must neither block a
    // later run nor be mistaken for a completed output.
    let workspace = TempDir::new("batch-stale-tmp");
    let input = workspace.join("in");
    seed_file(&input, "a.flac", "stereo-48k-16.flac");
    let output = workspace.join("out");
    fs::create_dir_all(&output).unwrap();
    fs::write(output.join(".aac-convert-99999-0.tmp"), b"partial").unwrap();

    let plan = plan_batch(&input, &output, OutputFormat::M4a, true).unwrap();
    assert_eq!(plan.entries.len(), 1);
    let outcome = execute_plan(&plan, OutputFormat::M4a, false, false).unwrap();
    assert_eq!(outcome.summary.converted, 1);
    assert_eq!(outcome.summary.failed, 0);
    parse_mp4(&fs::read(output.join("a.m4a")).unwrap());
    // Cleanup only removes files the run created itself: the stale file is
    // left alone for manual removal.
    assert_eq!(
        fs::read(output.join(".aac-convert-99999-0.tmp")).unwrap(),
        b"partial"
    );
}

// ---------------------------------------------------------------------------
// Parallel batch execution (--jobs)
// ---------------------------------------------------------------------------

#[test]
fn default_worker_count_is_available_parallelism_and_reported() {
    let workspace = TempDir::new("jobs-default");
    let input = workspace.join("in");
    seed_file(&input, "a.flac", "stereo-48k-16.flac");
    let output = workspace.join("out");

    let result = run_cli(&[input.to_str().unwrap(), output.to_str().unwrap()]);
    assert_eq!(
        result.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    let expected = default_jobs();
    let label = if expected == 1 {
        "1 job".to_string()
    } else {
        format!("{expected} jobs")
    };
    let lines = stdout_lines(&result);
    assert!(
        // The header names the lane (plain FPE: no model is active by
        // default since OD-42; superseded OD-38 text named
        // `FPE+tonality=1+ath@96` here).
        lines[0].starts_with(&format!(
            "batch: 1 files, format M4A, VBR-6, recursive, FPE, {label}"
        )),
        "{lines:?}"
    );
}

#[test]
fn explicit_jobs_one_and_multiworker_outputs_are_byte_identical() {
    // Same plan, sequential and parallel runs: loudness preparation, external
    // artwork scanning, and AAC encoding must all preserve output bytes.
    let workspace = TempDir::new("jobs-identity");
    let input = workspace.join("in");
    seed_file(&input, "album-a/one.flac", "tagged-cover-jpeg-48k-16.flac");
    seed_file(&input, "album-a/two.flac", "tagged-cover-jpeg-48k-16.flac");
    seed_file(&input, "album-b/one.flac", "stereo-48k-16.flac");
    seed_file(&input, "album-b/two.flac", "mono-441k-16.flac");
    seed_file(&input, "root.flac", "stereo-48k-16.flac");

    let sequential = workspace.join("sequential");
    let parallel = workspace.join("parallel");
    for (directory, jobs, label) in [
        (&sequential, "--jobs=1", "1 job"),
        (&parallel, "--jobs=4", "4 jobs"),
    ] {
        let result = run_cli(&[
            jobs,
            "--cover-art",
            "external",
            input.to_str().unwrap(),
            directory.to_str().unwrap(),
        ]);
        assert_eq!(
            result.status.code(),
            Some(0),
            "{jobs}: {}",
            String::from_utf8_lossy(&result.stderr)
        );
        let lines = stdout_lines(&result);
        assert!(lines[0].contains(label), "{lines:?}");
    }

    for relative in [
        "album-a/one.m4a",
        "album-a/two.m4a",
        "album-b/one.m4a",
        "album-b/two.m4a",
        "root.m4a",
    ] {
        let sequential_bytes = fs::read(sequential.join(relative)).unwrap();
        let parallel_bytes = fs::read(parallel.join(relative)).unwrap();
        assert_eq!(sequential_bytes, parallel_bytes, "{relative}");
        parse_mp4(&parallel_bytes);
    }
    assert_eq!(
        fs::read(sequential.join("album-a/cover.jpg")).unwrap(),
        fs::read(parallel.join("album-a/cover.jpg")).unwrap()
    );
    assert!(!parallel.join("album-b/cover.jpg").exists());
    assert!(!parallel.join("album-b/cover.png").exists());
    assert_no_temp_files_anywhere(&parallel);
}

#[test]
fn concurrent_progress_accounts_for_every_item_exactly_once() {
    let workspace = TempDir::new("jobs-progress");
    let input = workspace.join("in");
    seed_file(&input, "a.flac", "stereo-48k-16.flac");
    seed_file(&input, "b.flac", "three-channel-48k-16.flac");
    seed_file(&input, "c.flac", "mono-441k-16.flac");
    seed_file(&input, "d.flac", "truncated-stereo-48k-16.flac");
    seed_file(&input, "e.flac", "stereo-48k-24.flac");
    let output = workspace.join("out");
    fs::create_dir_all(&output).unwrap();
    fs::write(output.join("e.m4a"), b"retained").unwrap();

    let plan = plan_batch(&input, &output, OutputFormat::M4a, true).unwrap();
    let total = plan.entries.len();
    assert_eq!(total, 5);

    let mut events = Vec::new();
    let execution = execute_plan_with_options_and_events(
        &plan,
        OutputFormat::M4a,
        &BatchOptions {
            skip_existing: true,
            jobs: 4,
            ..BatchOptions::default()
        },
        |event| events.push(event),
    )
    .unwrap();

    assert!(
        matches!(
            events.first(),
            Some(ProgressEvent::BatchStarted { files, .. }) if *files == total
        ),
        "{events:?}"
    );
    assert!(
        events
            .iter()
            .any(|event| matches!(event, ProgressEvent::PreparationStarted { .. })),
        "preparation pre-pass must be announced: {events:?}"
    );

    let mut starts = Vec::new();
    let mut terminals = std::collections::BTreeMap::new();
    for event in &events {
        let (index, kind) = match event {
            ProgressEvent::FileStarted(item) => {
                assert_eq!(item.total, total);
                starts.push(item.index);
                continue;
            }
            ProgressEvent::FileConverted { item, .. } => (item.index, "converted"),
            ProgressEvent::FileSkipped(item) => (item.index, "skipped"),
            ProgressEvent::FileFailed { item, .. } => (item.index, "failed"),
            ProgressEvent::FilePlanned(item) => (item.index, "planned"),
            _ => continue,
        };
        assert_eq!(item_total(event), total);
        assert!(
            terminals.insert(index, kind).is_none(),
            "duplicate terminal event for item {index}: {events:?}"
        );
    }
    assert_eq!(terminals.len(), total, "{events:?}");
    assert_eq!(
        terminals.keys().copied().collect::<Vec<_>>(),
        (1..=total).collect::<Vec<_>>()
    );
    assert_eq!(
        starts.len(),
        4,
        "e.flac is a known skip and must not emit a start line"
    );

    for index in &starts {
        let start = events
            .iter()
            .position(
                |event| matches!(event, ProgressEvent::FileStarted(item) if item.index == *index),
            )
            .unwrap();
        let terminal = events
            .iter()
            .position(|event| match event {
                ProgressEvent::FileConverted { item, .. }
                | ProgressEvent::FileSkipped(item)
                | ProgressEvent::FilePlanned(item)
                | ProgressEvent::FileFailed { item, .. } => item.index == *index,
                _ => false,
            })
            .unwrap();
        assert!(
            start < terminal,
            "item {index} started after its terminal event: {events:?}"
        );
    }

    let summary = execution.outcome.summary;
    assert_eq!(summary.converted, 2, "a.flac and c.flac");
    assert_eq!(summary.failed, 2, "b.flac and d.flac");
    assert_eq!(summary.skipped, 1, "e.m4a is retained");
    assert_eq!(summary.existing, 0);
    assert_eq!(fs::read(output.join("e.m4a")).unwrap(), b"retained");

    // Completion order may differ, but the result report keeps plan order.
    let result_order: Vec<PathBuf> = execution
        .outcome
        .results
        .iter()
        .map(|result| result.relative_input.clone())
        .collect();
    let plan_order: Vec<PathBuf> = plan
        .entries
        .iter()
        .map(|entry| entry.relative_input.clone())
        .collect();
    assert_eq!(result_order, plan_order);
    assert_no_temp_files_anywhere(&output);
}

fn item_total(event: &ProgressEvent) -> usize {
    match event {
        ProgressEvent::FileStarted(item)
        | ProgressEvent::FileSkipped(item)
        | ProgressEvent::FilePlanned(item)
        | ProgressEvent::FileConverted { item, .. }
        | ProgressEvent::FileFailed { item, .. } => item.total,
        ProgressEvent::BatchStarted { files, .. }
        | ProgressEvent::PreparationStarted { files, .. } => *files,
        _ => 0,
    }
}

#[test]
fn cli_parallel_batch_propagates_per_file_failures() {
    let workspace = TempDir::new("jobs-failure");
    let input = workspace.join("in");
    seed_file(&input, "good.flac", "stereo-48k-16.flac");
    seed_file(&input, "bad.flac", "three-channel-48k-16.flac");
    let output = workspace.join("out");

    let result = run_cli(&[
        "--jobs",
        "4",
        input.to_str().unwrap(),
        output.to_str().unwrap(),
    ]);
    assert_eq!(result.status.code(), Some(1));
    let lines = stdout_lines(&result);
    assert!(lines[0].contains("4 jobs"), "{lines:?}");
    assert!(
        lines
            .iter()
            .any(|line| line.starts_with("ok good.flac -> good.m4a ")),
        "{lines:?}"
    );
    assert!(
        lines
            .iter()
            .any(|line| line == "fail bad.flac: UnsupportedChannels"),
        "{lines:?}"
    );
    assert!(
        lines
            .last()
            .unwrap()
            .starts_with("summary: 1 converted, 1 failed, 0 existing, 0 ignored ("),
        "{lines:?}"
    );
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert!(stderr.contains("error: bad.flac:"), "{stderr}");
    assert!(output.join("good.m4a").is_file());
    assert!(!output.join("bad.m4a").exists());
    assert_no_temp_files_anywhere(&output);
}

#[test]
fn cli_parallel_adts_batch_converts_all_outputs() {
    let workspace = TempDir::new("jobs-adts");
    let input = workspace.join("in");
    seed_file(&input, "a.flac", "stereo-48k-16.flac");
    seed_file(&input, "b.flac", "mono-441k-16.flac");
    seed_file(&input, "c.flac", "stereo-48k-24.flac");
    let output = workspace.join("out");

    let result = run_cli(&[
        "--format",
        "adts",
        "--jobs",
        "4",
        input.to_str().unwrap(),
        output.to_str().unwrap(),
    ]);
    assert_eq!(
        result.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    let lines = stdout_lines(&result);
    assert!(lines[0].contains("4 jobs"), "{lines:?}");
    for name in ["a.aac", "b.aac", "c.aac"] {
        let bytes = fs::read(output.join(name)).unwrap();
        assert_eq!(bytes[0], 0xFF, "{name}");
        assert!(!parse_adts(&bytes).is_empty(), "{name}");
    }
    assert_no_temp_files_anywhere(&output);
}

#[test]
fn cli_jobs_rejects_zero_and_invalid_values() {
    let workspace = TempDir::new("jobs-invalid");
    let input = workspace.join("in");
    seed_file(&input, "a.flac", "stereo-48k-16.flac");
    let output = workspace.join("out");

    for args in [
        vec!["--jobs", "0"],
        vec!["--jobs=0"],
        vec!["--jobs", "abc"],
        vec!["--jobs", "-1"],
        vec!["--jobs="],
        vec!["--jobs", "1.5"],
    ] {
        let mut command = args.clone();
        command.push(input.to_str().unwrap());
        command.push(output.to_str().unwrap());
        let result = run_cli(&command);
        assert_eq!(result.status.code(), Some(2), "args {args:?}");
        let stderr = String::from_utf8_lossy(&result.stderr);
        assert!(stderr.contains("--jobs"), "args {args:?}: {stderr}");
        assert!(!output.exists(), "args {args:?}");
    }

    // A trailing --jobs has no value at all.
    let result = run_cli(&[input.to_str().unwrap(), output.to_str().unwrap(), "--jobs"]);
    assert_eq!(result.status.code(), Some(2));
    assert!(
        String::from_utf8_lossy(&result.stderr).contains("--jobs requires a positive integer"),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );

    // Batch-only option on a file input.
    let file = fixture("stereo-48k-16.flac");
    let result = run_cli(&[
        "--jobs",
        "2",
        file.to_str().unwrap(),
        output.join("x.m4a").to_str().unwrap(),
    ]);
    assert_eq!(result.status.code(), Some(2));
    assert!(
        String::from_utf8_lossy(&result.stderr).contains("--jobs requires a directory input"),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert!(!output.exists());
}

/// Every file under `root` as (relative path, bytes), sorted by path.
fn tree_bytes(root: &Path) -> Vec<(String, Vec<u8>)> {
    fn walk(root: &Path, directory: &Path, rows: &mut Vec<(String, Vec<u8>)>) {
        let mut entries = std::fs::read_dir(directory)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect::<Vec<_>>();
        entries.sort();
        for path in entries {
            if path.is_dir() {
                walk(root, &path, rows);
            } else {
                let relative = path
                    .strip_prefix(root)
                    .unwrap()
                    .to_string_lossy()
                    .to_string();
                rows.push((relative, fs::read(&path).unwrap()));
            }
        }
    }
    let mut rows = Vec::new();
    walk(root, root, &mut rows);
    rows.sort_by(|left, right| left.0.cmp(&right.0));
    rows
}

#[test]
fn adts_parallel_batch_matches_the_sequential_arm_byte_for_byte() {
    // ADTS has no container metadata, so this isolates encoder output from
    // tag writing: parallel scheduling must not move a single payload byte.
    let workspace = TempDir::new("jobs-adts-identity");
    let input = workspace.join("in");
    seed_file(&input, "album/a.flac", "stereo-48k-16.flac");
    seed_file(&input, "album/b.flac", "mono-441k-16.flac");
    seed_file(&input, "album/c.flac", "stereo-48k-16.flac");
    seed_file(&input, "root.flac", "mono-441k-16.flac");
    let sequential = workspace.join("sequential");
    let parallel = workspace.join("parallel");

    for (directory, jobs) in [(&sequential, "--jobs=1"), (&parallel, "--jobs=4")] {
        let result = run_cli(&[
            "--format",
            "adts",
            jobs,
            input.to_str().unwrap(),
            directory.to_str().unwrap(),
        ]);
        assert_eq!(
            result.status.code(),
            Some(0),
            "{jobs}: {}",
            String::from_utf8_lossy(&result.stderr)
        );
        let lines = stdout_lines(&result);
        assert!(
            lines[0].starts_with("batch: 4 files, format ADTS"),
            "{lines:?}"
        );
    }

    let sequential_tree = tree_bytes(&sequential);
    let parallel_tree = tree_bytes(&parallel);
    assert_eq!(
        sequential_tree, parallel_tree,
        "ADTS output bytes must not depend on the worker count"
    );
    assert_eq!(parallel_tree.len(), 4);
    for (relative, bytes) in &parallel_tree {
        assert!(!parse_adts(bytes).is_empty(), "{relative}");
    }
    assert_no_temp_files_anywhere(&parallel);
}

#[test]
fn repeated_parallel_runs_are_byte_identical() {
    // Completion order varies between runs; the published bytes may not.
    let workspace = TempDir::new("jobs-repeat");
    let input = workspace.join("in");
    for name in ["a", "b", "c", "d", "e"] {
        seed_file(&input, &format!("album/{name}.flac"), "stereo-48k-16.flac");
    }
    let first = workspace.join("first");
    let second = workspace.join("second");

    for directory in [&first, &second] {
        let result = run_cli(&[
            "--jobs=4",
            input.to_str().unwrap(),
            directory.to_str().unwrap(),
        ]);
        assert_eq!(
            result.status.code(),
            Some(0),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
    }

    let first_tree = tree_bytes(&first);
    assert_eq!(
        first_tree,
        tree_bytes(&second),
        "repeated parallel runs must publish identical bytes"
    );
    assert_eq!(first_tree.len(), 5);
    assert_no_temp_files_anywhere(&second);
}

#[test]
fn single_file_conversion_matches_a_batch_of_one_file() {
    // `--jobs` is a batch-only option and stays a usage error for a single
    // file input, so the single-file path cannot be affected by worker count.
    // Both halves of that guarantee are pinned here: the rejection, and byte
    // identity with a one-file batch at either worker count.
    let workspace = TempDir::new("jobs-single-file");
    let input = workspace.join("in");
    let source = seed_file(&input, "track.flac", "stereo-48k-16.flac");
    let direct = workspace.join("direct.m4a");

    let result = run_cli(&[source.to_str().unwrap(), direct.to_str().unwrap()]);
    assert_eq!(
        result.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );

    let rejected = workspace.join("rejected.m4a");
    let result = run_cli(&[
        "--jobs",
        "1",
        source.to_str().unwrap(),
        rejected.to_str().unwrap(),
    ]);
    assert_eq!(result.status.code(), Some(2));
    assert!(
        String::from_utf8_lossy(&result.stderr).contains("--jobs requires a directory input"),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert!(!rejected.exists());

    let direct_bytes = fs::read(&direct).unwrap();
    for jobs in ["--jobs=1", "--jobs=4"] {
        let output = workspace.join(jobs.trim_start_matches("--jobs="));
        let result = run_cli(&[jobs, input.to_str().unwrap(), output.to_str().unwrap()]);
        assert_eq!(
            result.status.code(),
            Some(0),
            "{jobs}: {}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert_eq!(
            fs::read(output.join("track.m4a")).unwrap(),
            direct_bytes,
            "{jobs} must reproduce the single-file bytes"
        );
        assert_no_temp_files_anywhere(&output);
    }
}

#[cfg(unix)]
#[test]
fn read_only_output_subdirectory_fails_only_its_own_files() {
    // Deterministic proxy for temporary-file creation failure: the batch must
    // convert everything else, leave no destination or temp file behind for
    // the failed entry, and report the failure accurately.
    use std::os::unix::fs::PermissionsExt;

    let workspace = TempDir::new("batch-readonly-out");
    let input = workspace.join("in");
    seed_file(&input, "good.flac", "stereo-48k-16.flac");
    seed_file(&input, "sub/locked.flac", "mono-441k-16.flac");
    let output = workspace.join("out");
    let locked_dir = output.join("sub");
    fs::create_dir_all(&locked_dir).unwrap();
    fs::set_permissions(&locked_dir, fs::Permissions::from_mode(0o555)).unwrap();
    let applicable = fs::write(locked_dir.join(".probe"), b"x").is_err();
    fs::set_permissions(&locked_dir, fs::Permissions::from_mode(0o755)).unwrap();
    if !applicable {
        eprintln!("permissions are not enforced here; read-only test not applicable");
        return;
    }
    fs::set_permissions(&locked_dir, fs::Permissions::from_mode(0o555)).unwrap();
    let plan = plan_batch(&input, &output, OutputFormat::M4a, true).unwrap();
    assert_eq!(plan.entries.len(), 2);
    let outcome = execute_plan(&plan, OutputFormat::M4a, false, false).unwrap();
    fs::set_permissions(&locked_dir, fs::Permissions::from_mode(0o755)).unwrap();

    assert_eq!(outcome.summary.converted, 1);
    assert_eq!(outcome.summary.failed, 1);
    assert!(
        outcome.results.iter().any(|result| matches!(
            &result.outcome,
            BatchFileOutcome::Failed {
                category: "TempCreate",
                ..
            }
        )),
        "creation failure must be classified, not masked: {:?}",
        outcome.results
    );
    assert!(output.join("good.m4a").is_file());
    assert!(
        !locked_dir.join("locked.m4a").exists(),
        "no partial destination may appear"
    );
    assert_no_temp_files_anywhere(&output);
}
