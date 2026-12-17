//! M1 core-9 M4A text metadata tests (G0 decision record).
//!
//! Covers the agreed mapping and edge rules end to end: every approved atom,
//! missing/empty/duplicate/multi-value handling, track/disc tuples and
//! fallbacks, date/year precedence, UTF-8 behavior, unknown/deferred keys,
//! `--no-tags` semantics on M4A and ADTS, and regression that ADTS output,
//! gapless signalling, batch behavior, and no-overwrite publication are
//! unchanged.

mod common;

use std::fs;
use std::process::Command;

use aac_convert::batch::{execute_plan_with_tags, plan_batch, BatchFileOutcome};
use aac_convert::{
    convert_file, convert_file_with_options, ConvertOptions, CoverArtMode, OutputFormat,
    PerceptualOptions,
};
use common::{
    fixture, mp4_elst, mp4_ilst_children, mp4_ilst_cover, mp4_ilst_freeform_text, mp4_ilst_int,
    mp4_ilst_pair, mp4_ilst_text, mp4_itunsmpb, mp4_mdhd, mp4_mvhd, mp4_tkhd, parse_adts,
    parse_mp4, temp_output_files, TempDir,
};
use ferrite_aac::aac_enc::config::{PsyEngineKind, VbrMode};

fn binary() -> &'static str {
    env!("CARGO_BIN_EXE_aac-convert")
}

/// The encoder identification written to every M4A output by the **library
/// default**.
///
/// `<crate version> (<engine>)`: the lane is named because the encoder and its
/// psychoacoustic engine both identify the file. The conversions below take the
/// library default, which is FPE since the OD-12 promotion and, since
/// **OD-42 (2026-12-18, reversing OD-38)**, again runs neither Phase 3
/// perceptual model. Superseded OD-38 value, retained verbatim:
/// `format!("Ferrite {} (FPE+tonality=1+ath@96)", env!("CARGO_PKG_VERSION"))`.
fn encoder_identification() -> String {
    format!("Ferrite {} (FPE)", env!("CARGO_PKG_VERSION"))
}

/// The **pre-OD-38 FPE default** identification.
///
/// Reachable through the explicit opt-out — `--no-perceptual` on the CLI, or
/// [`perceptual_off`] at the library boundary — and asserted as its own
/// expectation rather than folded into [`encoder_identification`], so the
/// opt-out label stays pinned. (Since OD-42 the opt-out is also the default,
/// so the two labels coincide again.)
fn encoder_identification_opt_out() -> String {
    format!("Ferrite {} (FPE)", env!("CARGO_PKG_VERSION"))
}

/// [`PerceptualOptions`] with both Phase 3 models off: the pre-OD-38 FPE
/// default, the explicit opt-out (what `--no-perceptual` resolves to), and
/// since OD-42 also the library default.
fn perceptual_off() -> PerceptualOptions {
    PerceptualOptions {
        tonality_strength: 0.0,
        absolute_threshold: false,
        ath_level_reference: PerceptualOptions::DEFAULT_ATH_LEVEL_REFERENCE,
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

/// Copy a committed fixture into a tree, creating parent directories.
fn seed_file(root: &std::path::Path, name: &str, fixture_name: &str) -> std::path::PathBuf {
    let destination = root.join(name);
    if let Some(parent) = destination.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::copy(fixture(fixture_name), &destination).unwrap();
    destination
}

/// Children of `moov/udta/meta/ilst` as raw 4-byte types, in file order.
fn ilst_types(bytes: &[u8]) -> Vec<[u8; 4]> {
    let root = parse_mp4(bytes);
    let ilst = root.require("udta").require("meta").require("ilst");
    mp4_ilst_children(bytes, ilst)
        .into_iter()
        .map(|(kind, _)| kind)
        .collect()
}

#[test]
fn core_tags_round_trip_stereo() {
    let directory = TempDir::new("meta-core");
    let output = directory.join("tagged.m4a");
    let (summary, diagnostics) = convert_file_with_options(
        &fixture("tagged-core-48k-16.flac"),
        &output,
        &ConvertOptions {
            format: OutputFormat::M4a,
            write_tags: true,
            ..Default::default()
        },
    )
    .map(|(summary, diagnostics, _)| (summary, diagnostics))
    .unwrap();
    assert_eq!(summary.encoded_frames, 14);
    assert_eq!(diagnostics.mapped, 10);
    assert!(
        diagnostics.unmapped.is_empty(),
        "{:?}",
        diagnostics.unmapped
    );
    // Fully tagged but imageless: absent artwork is silent, leaving only the
    // L3 loudness warnings (the 0.25 s fixture is unmeasurable).
    assert_eq!(
        diagnostics.warnings,
        [
            "loudness: no measurable signal: omitting loudness tags for this track",
            "loudness: album is incomplete (unanalyzable: tagged-core-48k-16.flac): \
             omitting album-level loudness tags",
        ]
    );

    let bytes = fs::read(&output).unwrap();
    assert_eq!(summary.output_bytes, bytes.len() as u64);
    let root = parse_mp4(&bytes);
    let list = root.require("udta").require("meta").require("ilst");

    assert_eq!(
        ilst_types(&bytes),
        vec![
            *b"----",
            *b"\xa9too",
            *b"\xa9nam",
            *b"\xa9ART",
            *b"\xa9alb",
            *b"trkn",
            *b"disk",
            *b"aART",
            *b"\xa9day",
            *b"\xa9gen",
            *b"\xa9wrt",
            *b"\xa9cmt",
        ]
    );
    assert_eq!(
        mp4_ilst_text(&bytes, list, b"\xa9too"),
        vec![encoder_identification()],
        "every M4A identifies the generating encoder"
    );
    assert_eq!(mp4_ilst_text(&bytes, list, b"\xa9nam"), vec!["Core Title"]);
    assert_eq!(mp4_ilst_text(&bytes, list, b"\xa9ART"), vec!["Core Artist"]);
    assert_eq!(mp4_ilst_text(&bytes, list, b"\xa9alb"), vec!["Core Album"]);
    assert_eq!(mp4_ilst_pair(&bytes, list, b"trkn"), Some((5, 12)));
    assert_eq!(mp4_ilst_pair(&bytes, list, b"disk"), Some((1, 2)));
    assert_eq!(
        mp4_ilst_text(&bytes, list, b"aART"),
        vec!["Core Album Artist"]
    );
    // `date` wins over `year`; the atom is written once.
    assert_eq!(mp4_ilst_text(&bytes, list, b"\xa9day"), vec!["2024-03-07"]);
    assert_eq!(mp4_ilst_text(&bytes, list, b"\xa9gen"), vec!["Test Genre"]);
    assert_eq!(
        mp4_ilst_text(&bytes, list, b"\xa9wrt"),
        vec!["Core Composer"]
    );
    assert_eq!(
        mp4_ilst_text(&bytes, list, b"\xa9cmt"),
        vec!["Core Comment"]
    );

    // Container contract: brands, trimmed presentation timeline in
    // mvhd/tkhd/elst, encoded media timeline in mdhd.
    assert_eq!(&bytes[8..12], b"M4A ");
    let moov = root.require("moov");
    let trak = moov.require("trak");
    assert_eq!(mp4_mvhd(&bytes, moov.require("mvhd")), (48_000, 12_000));
    assert_eq!(mp4_tkhd(&bytes, trak.require("tkhd")), (1, 12_000));
    assert_eq!(
        mp4_elst(&bytes, trak.require("edts").require("elst")),
        vec![(12_000, 1600, 0x0001_0000)]
    );
    assert_eq!(mp4_mdhd(&bytes, root.require("mdhd")), (48_000, 14 * 1024));

    // Gapless signalling identical to the untagged conversion of same audio.
    let plain_dir = TempDir::new("meta-core-plain");
    let plain_out = plain_dir.join("plain.m4a");
    convert_file_with_options(
        &fixture("stereo-48k-16.flac"),
        &plain_out,
        &ConvertOptions {
            format: OutputFormat::M4a,
            ..Default::default()
        },
    )
    .map(|(summary, _, _)| summary)
    .unwrap();
    let plain = fs::read(&plain_out).unwrap();
    assert_eq!(
        mp4_itunsmpb(&bytes, &root),
        mp4_itunsmpb(&plain, &parse_mp4(&plain))
    );

    // AAC payloads identical to the ADTS access units for the same audio.
    let adts_dir = TempDir::new("meta-core-adts");
    let adts_out = adts_dir.join("tagged.aac");
    convert_file_with_options(
        &fixture("tagged-core-48k-16.flac"),
        &adts_out,
        &ConvertOptions {
            format: OutputFormat::Adts,
            ..Default::default()
        },
    )
    .map(|(summary, _, _)| summary)
    .unwrap();
    let adts = fs::read(&adts_out).unwrap();
    let mut expected_payload = Vec::new();
    for frame in parse_adts(&adts) {
        expected_payload.extend_from_slice(&adts[frame.start + 7..frame.end]);
    }
    let mdat = root.require("mdat");
    assert_eq!(
        &bytes[mdat.payload_start()..mdat.end],
        expected_payload.as_slice()
    );
    assert!(temp_output_files(directory.path()).is_empty());
}

#[test]
fn core_tags_round_trip_mono_441() {
    let directory = TempDir::new("meta-mono");
    let output = directory.join("mono.m4a");
    let (summary, diagnostics) = convert_file_with_options(
        &fixture("tagged-core-441k-16.flac"),
        &output,
        &ConvertOptions {
            format: OutputFormat::M4a,
            write_tags: true,
            ..Default::default()
        },
    )
    .map(|(summary, diagnostics, _)| (summary, diagnostics))
    .unwrap();
    assert_eq!(summary.encoded_frames, 5);
    assert_eq!(diagnostics.mapped, 5);

    let bytes = fs::read(&output).unwrap();
    let root = parse_mp4(&bytes);
    let list = root.require("udta").require("meta").require("ilst");
    assert_eq!(mp4_ilst_text(&bytes, list, b"\xa9nam"), vec!["Mono Title"]);
    assert_eq!(mp4_ilst_pair(&bytes, list, b"trkn"), Some((3, 9)));
    assert_eq!(mp4_ilst_text(&bytes, list, b"\xa9day"), vec!["2023"]);
    assert_eq!(mp4_mdhd(&bytes, root.require("mdhd")), (44_100, 5 * 1024));
    assert!(temp_output_files(directory.path()).is_empty());
}

#[test]
fn wav_riff_info_tags_round_trip() {
    let directory = TempDir::new("meta-wav");
    let output = directory.join("tagged.m4a");
    let (summary, diagnostics) = convert_file_with_options(
        &fixture("tagged-wav-48k-16.wav"),
        &output,
        &ConvertOptions {
            format: OutputFormat::M4a,
            write_tags: true,
            ..Default::default()
        },
    )
    .map(|(summary, diagnostics, _)| (summary, diagnostics))
    .unwrap();
    assert_eq!(summary.encoded_frames, 14);
    // INAM/IART/IPRD/IPRT/ICRD/IGNR/IMUS/ICMT map into the G0 set; the
    // ISFT encoder string stays deferred.
    assert_eq!(diagnostics.mapped, 8, "{diagnostics:?}");
    assert_eq!(diagnostics.unmapped, vec!["encoder"], "{diagnostics:?}");

    let bytes = fs::read(&output).unwrap();
    let root = parse_mp4(&bytes);
    let list = root.require("udta").require("meta").require("ilst");
    assert_eq!(mp4_ilst_text(&bytes, list, b"\xa9nam"), vec!["WAV Title"]);
    assert_eq!(mp4_ilst_text(&bytes, list, b"\xa9ART"), vec!["WAV Artist"]);
    assert_eq!(mp4_ilst_text(&bytes, list, b"\xa9alb"), vec!["WAV Album"]);
    assert_eq!(mp4_ilst_pair(&bytes, list, b"trkn"), Some((5, 12)));
    assert_eq!(mp4_ilst_text(&bytes, list, b"\xa9day"), vec!["2024-03-07"]);
    assert_eq!(mp4_ilst_text(&bytes, list, b"\xa9gen"), vec!["WAV Genre"]);
    assert_eq!(
        mp4_ilst_text(&bytes, list, b"\xa9wrt"),
        vec!["WAV Composer"]
    );
    assert_eq!(mp4_ilst_text(&bytes, list, b"\xa9cmt"), vec!["WAV Comment"]);
    assert!(temp_output_files(directory.path()).is_empty());
}

#[test]
fn aiff_native_chunk_tags_round_trip() {
    let directory = TempDir::new("meta-aiff");
    let output = directory.join("tagged.m4a");
    let (summary, diagnostics) = convert_file_with_options(
        &fixture("tagged-aiff-48k-16.aiff"),
        &output,
        &ConvertOptions {
            format: OutputFormat::M4a,
            write_tags: true,
            ..Default::default()
        },
    )
    .map(|(summary, diagnostics, _)| (summary, diagnostics))
    .unwrap();
    assert_eq!(summary.encoded_frames, 14);
    // NAME→title and ANNO→comment enter the core set; `(c)` (copyright) has
    // the `cprt` atom, and AUTH (author) has no native atom, so it is kept
    // as a freeform atom instead of being dropped.
    assert_eq!(diagnostics.mapped, 3, "{diagnostics:?}");
    assert!(
        diagnostics.unmapped.is_empty(),
        "{:?}",
        diagnostics.unmapped
    );
    assert_eq!(diagnostics.freeform, vec!["AUTHOR"], "{diagnostics:?}");

    let bytes = fs::read(&output).unwrap();
    let root = parse_mp4(&bytes);
    let list = root.require("udta").require("meta").require("ilst");
    assert_eq!(mp4_ilst_text(&bytes, list, b"\xa9nam"), vec!["AIFF Title"]);
    assert_eq!(
        mp4_ilst_text(&bytes, list, b"\xa9cmt"),
        vec!["AIFF Comment"]
    );
    assert_eq!(mp4_ilst_text(&bytes, list, b"cprt"), vec!["AIFF Copyright"]);
    assert_eq!(
        mp4_ilst_freeform_text(&bytes, list, "AUTHOR"),
        vec!["WAV Artist"]
    );
    assert!(temp_output_files(directory.path()).is_empty());
}

#[test]
fn alac_m4a_tags_and_cover_round_trip() {
    let directory = TempDir::new("meta-alac");
    let output = directory.join("tagged.m4a");
    let (summary, diagnostics) = convert_file_with_options(
        &fixture("tagged-alac-48k-16.m4a"),
        &output,
        &ConvertOptions {
            format: OutputFormat::M4a,
            write_tags: true,
            ..Default::default()
        },
    )
    .map(|(summary, diagnostics, _)| (summary, diagnostics))
    .unwrap();
    assert_eq!(summary.encoded_frames, 14);
    // All ten G0 tags from the MP4 `ilst`; the source `©too` encoder
    // string stays deferred under its normalized `encoder` name.
    assert_eq!(diagnostics.mapped, 10, "{diagnostics:?}");
    assert_eq!(diagnostics.unmapped, vec!["encoder"], "{diagnostics:?}");

    let bytes = fs::read(&output).unwrap();
    let root = parse_mp4(&bytes);
    let list = root.require("udta").require("meta").require("ilst");
    assert_eq!(mp4_ilst_text(&bytes, list, b"\xa9nam"), vec!["ALAC Title"]);
    assert_eq!(mp4_ilst_text(&bytes, list, b"\xa9ART"), vec!["ALAC Artist"]);
    assert_eq!(mp4_ilst_text(&bytes, list, b"\xa9alb"), vec!["ALAC Album"]);
    assert_eq!(mp4_ilst_pair(&bytes, list, b"trkn"), Some((6, 11)));
    assert_eq!(mp4_ilst_pair(&bytes, list, b"disk"), Some((1, 2)));
    assert_eq!(
        mp4_ilst_text(&bytes, list, b"aART"),
        vec!["ALAC Album Artist"]
    );
    assert_eq!(mp4_ilst_text(&bytes, list, b"\xa9day"), vec!["2024-06-01"]);
    assert_eq!(mp4_ilst_text(&bytes, list, b"\xa9gen"), vec!["ALAC Genre"]);
    assert_eq!(
        mp4_ilst_text(&bytes, list, b"\xa9wrt"),
        vec!["ALAC Composer"]
    );
    assert_eq!(
        mp4_ilst_text(&bytes, list, b"\xa9cmt"),
        vec!["ALAC Comment"]
    );

    // The embedded JPEG survives ALAC→AAC byte-for-byte: compare
    // against the `covr` payload produced from the FLAC fixture that
    // carries the same source image.
    let (cover_type, cover_bytes) = mp4_ilst_cover(&bytes, list).expect("ALAC cover must embed");
    assert_eq!(cover_type, 13, "JPEG covr data type");
    let flac_dir = TempDir::new("meta-alac-flac-cover");
    let flac_out = flac_dir.join("cover.m4a");
    convert_file_with_options(
        &fixture("tagged-cover-jpeg-48k-16.flac"),
        &flac_out,
        &ConvertOptions {
            format: OutputFormat::M4a,
            write_tags: true,
            ..Default::default()
        },
    )
    .map(|(summary, diagnostics, _)| (summary, diagnostics))
    .unwrap();
    let flac_bytes = fs::read(&flac_out).unwrap();
    let flac_root = parse_mp4(&flac_bytes);
    let flac_list = flac_root.require("udta").require("meta").require("ilst");
    let (_, flac_cover) = mp4_ilst_cover(&flac_bytes, flac_list).expect("FLAC cover must embed");
    assert_eq!(cover_bytes, flac_cover);
    assert!(temp_output_files(directory.path()).is_empty());
}

#[test]
fn edge_year_fallback_tracktotal_and_unmapped() {
    let directory = TempDir::new("meta-edge");
    let output = directory.join("edge.m4a");
    let (_, diagnostics) = convert_file_with_options(
        &fixture("tagged-edge-48k-16.flac"),
        &output,
        &ConvertOptions {
            format: OutputFormat::M4a,
            write_tags: true,
            ..Default::default()
        },
    )
    .map(|(summary, diagnostics, _)| (summary, diagnostics))
    .unwrap();

    // title trimmed, artist values joined in source order, year used, totals
    // from fallbacks.
    assert_eq!(diagnostics.mapped, 10, "{diagnostics:?}");
    // Nothing is dropped: `bpm`, `compilation` and `grouping` now have native
    // atoms, and `label` / `musicbrainz_trackid` are written as freeform
    // atoms.
    assert!(
        diagnostics.unmapped.is_empty(),
        "{:?}",
        diagnostics.unmapped
    );
    assert_eq!(
        diagnostics.freeform,
        vec!["LABEL", "MusicBrainz Track Id"],
        "{diagnostics:?}"
    );
    // Missing optional fields (albumartist, composer, comment) are silent;
    // preserving multiple artist values is not a lossy reduction.
    assert!(
        !diagnostics
            .warnings
            .iter()
            .any(|w| w.contains("albumartist")
                || w.contains("composer")
                || w.contains("comment")
                || w.contains("multi-valued tags reduced")
                || w.contains("tags not copied")),
        "{:?}",
        diagnostics.warnings
    );

    let bytes = fs::read(&output).unwrap();
    let root = parse_mp4(&bytes);
    let list = root.require("udta").require("meta").require("ilst");
    assert_eq!(
        mp4_ilst_text(&bytes, list, b"\xa9nam"),
        vec!["Padded Title"]
    );
    assert_eq!(
        mp4_ilst_text(&bytes, list, b"\xa9ART"),
        vec!["First Artist; Second Artist"]
    );
    assert_eq!(mp4_ilst_text(&bytes, list, b"\xa9day"), vec!["2001"]);
    assert_eq!(mp4_ilst_pair(&bytes, list, b"trkn"), Some((7, 9)));
    assert_eq!(mp4_ilst_pair(&bytes, list, b"disk"), Some((2, 3)));
    // Extended native atoms.
    assert_eq!(mp4_ilst_int(&bytes, list, b"tmpo"), vec![120]);
    assert_eq!(mp4_ilst_int(&bytes, list, b"cpil"), vec![1]);
    assert_eq!(mp4_ilst_text(&bytes, list, b"\xa9grp"), vec!["Some Group"]);
    // Freeform atoms keep the values under their Picard/uppercased names.
    assert_eq!(
        mp4_ilst_freeform_text(&bytes, list, "LABEL"),
        vec!["Edge Label"]
    );
    assert_eq!(
        mp4_ilst_freeform_text(&bytes, list, "MusicBrainz Track Id"),
        vec!["mbid-123"]
    );
    // The freeform atoms follow the cover-art position, ahead of the
    // loudness atoms, which this unmeasurable fixture does not carry.
    assert_eq!(
        ilst_types(&bytes),
        vec![
            *b"----",
            *b"\xa9too",
            *b"\xa9nam",
            *b"\xa9ART",
            *b"\xa9alb",
            *b"trkn",
            *b"disk",
            *b"\xa9day",
            *b"\xa9gen",
            *b"\xa9grp",
            *b"cpil",
            *b"tmpo",
            *b"----",
            *b"----",
        ]
    );
    assert!(temp_output_files(directory.path()).is_empty());
}

#[test]
fn multi_value_tags_are_preserved_in_single_text_atoms() {
    let directory = TempDir::new("meta-multi-value");
    let output = directory.join("multi.m4a");
    let (_, diagnostics) = convert_file_with_options(
        &fixture("tagged-multivalue-48k-16.flac"),
        &output,
        &ConvertOptions {
            format: OutputFormat::M4a,
            write_tags: true,
            ..Default::default()
        },
    )
    .map(|(summary, diagnostics, _)| (summary, diagnostics))
    .unwrap();

    assert_eq!(diagnostics.mapped, 10);
    assert_eq!(
        diagnostics.unmapped,
        vec!["encoder"],
        "only the ffmpeg encoder comment is deferred"
    );
    assert!(
        !diagnostics
            .warnings
            .iter()
            .any(|w| w.contains("missing") || w.contains("reduced to first value")),
        "absent fields and normal multi-value preservation must not warn: {:?}",
        diagnostics.warnings
    );
    assert!(
        diagnostics
            .warnings
            .iter()
            .any(|w| w.contains("multi-valued tracknumber")),
        "numeric track reduction is genuinely lossy and must warn: {:?}",
        diagnostics.warnings
    );
    assert!(
        diagnostics
            .warnings
            .iter()
            .any(|w| w.contains("multi-valued discnumber")),
        "numeric disc reduction is genuinely lossy and must warn: {:?}",
        diagnostics.warnings
    );

    let bytes = fs::read(&output).unwrap();
    let root = parse_mp4(&bytes);
    let list = root.require("udta").require("meta").require("ilst");
    // Source order retained, exact duplicates removed, empty values ignored.
    assert_eq!(mp4_ilst_text(&bytes, list, b"\xa9nam"), vec!["Multi Title"]);
    assert_eq!(
        mp4_ilst_text(&bytes, list, b"\xa9ART"),
        vec!["Artist B; Artist A"]
    );
    assert_eq!(mp4_ilst_text(&bytes, list, b"\xa9alb"), vec!["Multi Album"]);
    assert_eq!(
        mp4_ilst_text(&bytes, list, b"aART"),
        vec!["Album Artist One; Album Artist Two"]
    );
    assert_eq!(
        mp4_ilst_text(&bytes, list, b"\xa9day"),
        vec!["2020-01-01; 2019-01-01"]
    );
    assert_eq!(
        mp4_ilst_text(&bytes, list, b"\xa9gen"),
        vec!["Genre One; Genre Two"]
    );
    assert_eq!(
        mp4_ilst_text(&bytes, list, b"\xa9wrt"),
        vec!["Composer One; Composer Two"]
    );
    assert_eq!(
        mp4_ilst_text(&bytes, list, b"\xa9cmt"),
        vec!["Comment One; Comment Two"]
    );
    // Numeric fields are not joined: first value wins.
    assert_eq!(mp4_ilst_pair(&bytes, list, b"trkn"), Some((7, 9)));
    assert_eq!(mp4_ilst_pair(&bytes, list, b"disk"), Some((1, 3)));
    assert!(temp_output_files(directory.path()).is_empty());
}

#[test]
fn invalid_numbers_skip_atom_with_warning() {
    let directory = TempDir::new("meta-invalid");
    let output = directory.join("invalid.m4a");
    let (summary, diagnostics) = convert_file_with_options(
        &fixture("tagged-invalid-48k-16.flac"),
        &output,
        &ConvertOptions {
            format: OutputFormat::M4a,
            write_tags: true,
            ..Default::default()
        },
    )
    .map(|(summary, diagnostics, _)| (summary, diagnostics))
    .unwrap();
    assert_eq!(summary.encoded_frames, 14);
    assert_eq!(diagnostics.mapped, 3);

    assert!(
        diagnostics
            .warnings
            .iter()
            .any(|w| w.contains("tracknumber")),
        "{:?}",
        diagnostics.warnings
    );
    assert!(
        diagnostics
            .warnings
            .iter()
            .any(|w| w.contains("discnumber")),
        "{:?}",
        diagnostics.warnings
    );
    assert!(
        !diagnostics.warnings.iter().any(|w| w.contains("comment")),
        "whitespace-only comment is absent, not invalid: {:?}",
        diagnostics.warnings
    );

    let bytes = fs::read(&output).unwrap();
    let root = parse_mp4(&bytes);
    let list = root.require("udta").require("meta").require("ilst");
    assert_eq!(mp4_ilst_pair(&bytes, list, b"trkn"), None);
    assert_eq!(mp4_ilst_pair(&bytes, list, b"disk"), None);
    assert_eq!(
        mp4_ilst_text(&bytes, list, b"\xa9nam"),
        vec!["Invalid Title"]
    );
    assert!(temp_output_files(directory.path()).is_empty());
}

#[test]
fn unicode_tags_round_trip_trimmed() {
    let directory = TempDir::new("meta-unicode");
    let output = directory.join("unicode.m4a");
    let (_, diagnostics) = convert_file_with_options(
        &fixture("tagged-unicode-48k-16.flac"),
        &output,
        &ConvertOptions {
            format: OutputFormat::M4a,
            write_tags: true,
            ..Default::default()
        },
    )
    .map(|(summary, diagnostics, _)| (summary, diagnostics))
    .unwrap();
    assert_eq!(diagnostics.mapped, 2);
    assert!(
        diagnostics.unmapped.is_empty(),
        "{:?}",
        diagnostics.unmapped
    );
    // Only the two written slots are silent; absent optional fields no longer
    // warn. Check that no tag warning mentions an absent field.
    assert!(
        !diagnostics
            .warnings
            .iter()
            .any(|w| w.contains("missing") || w.contains("artist")),
        "{:?}",
        diagnostics.warnings
    );

    let bytes = fs::read(&output).unwrap();
    let root = parse_mp4(&bytes);
    let list = root.require("udta").require("meta").require("ilst");
    assert_eq!(mp4_ilst_text(&bytes, list, b"\xa9nam"), vec!["café 🎵"]);
    assert_eq!(
        mp4_ilst_text(&bytes, list, b"\xa9cmt"),
        vec!["crème brûlée"]
    );
    assert!(temp_output_files(directory.path()).is_empty());
}

#[test]
fn untagged_input_writes_gapless_and_encoder_only() {
    let directory = TempDir::new("meta-untagged");
    let output = directory.join("plain.m4a");
    let (_, diagnostics) = convert_file_with_options(
        &fixture("stereo-48k-16.flac"),
        &output,
        &ConvertOptions {
            format: OutputFormat::M4a,
            write_tags: true,
            ..Default::default()
        },
    )
    .map(|(summary, diagnostics, _)| (summary, diagnostics))
    .unwrap();
    assert_eq!(diagnostics.mapped, 0);
    // Committed fixtures carry only an `encoder` comment (written by ffmpeg
    // at generation time); it is deferred, hence unmapped, never an error.
    assert_eq!(diagnostics.unmapped, vec!["encoder"]);
    assert!(
        !diagnostics.warnings.iter().any(|w| w.contains("missing")),
        "absence of optional tags must be silent: {:?}",
        diagnostics.warnings
    );

    let bytes = fs::read(&output).unwrap();
    assert_eq!(ilst_types(&bytes), vec![*b"----", *b"\xa9too"]);
    let root = parse_mp4(&bytes);
    let list = root.require("udta").require("meta").require("ilst");
    assert_eq!(
        mp4_ilst_text(&bytes, list, b"\xa9too"),
        vec![encoder_identification()],
        "encoder identification is present without any source tags"
    );
    assert!(temp_output_files(directory.path()).is_empty());
}

#[test]
fn source_encoder_tag_cannot_overwrite_encoder_identification() {
    // The committed fixture's only source tag is `encoder` (ffmpeg's
    // generator string). It is unmapped and must never replace or duplicate
    // the generated `©too` atom.
    let directory = TempDir::new("meta-source-encoder");
    let output = directory.join("out.m4a");
    let (_, diagnostics) = convert_file_with_options(
        &fixture("stereo-48k-16.flac"),
        &output,
        &ConvertOptions {
            format: OutputFormat::M4a,
            write_tags: true,
            ..Default::default()
        },
    )
    .map(|(summary, diagnostics, _)| (summary, diagnostics))
    .unwrap();
    assert_eq!(diagnostics.unmapped, vec!["encoder"]);

    let bytes = fs::read(&output).unwrap();
    let root = parse_mp4(&bytes);
    let list = root.require("udta").require("meta").require("ilst");
    assert_eq!(
        mp4_ilst_text(&bytes, list, b"\xa9too"),
        vec![encoder_identification()],
        "exactly one ©too atom, carrying the Ferrite value"
    );
    assert_eq!(
        ilst_types(&bytes)
            .iter()
            .filter(|kind| *kind == b"\xa9too")
            .count(),
        1,
        "source metadata must not add a second ©too atom"
    );
    assert!(temp_output_files(directory.path()).is_empty());
}

#[test]
fn no_tags_flag_omits_atoms_but_counts_unmapped() {
    let directory = TempDir::new("meta-notags");
    let output = directory.join("notags.m4a");
    let (_, diagnostics) = convert_file_with_options(
        &fixture("tagged-core-48k-16.flac"),
        &output,
        &ConvertOptions {
            format: OutputFormat::M4a,
            write_tags: false,
            ..Default::default()
        },
    )
    .map(|(summary, diagnostics, _)| (summary, diagnostics))
    .unwrap();
    assert_eq!(diagnostics.mapped, 0);
    // Tagged-core has no unmapped keys; diagnostics still report zero mapped
    // and no warnings under the flag.
    assert!(
        diagnostics.unmapped.is_empty(),
        "{:?}",
        diagnostics.unmapped
    );
    assert!(
        diagnostics.warnings.is_empty(),
        "{:?}",
        diagnostics.warnings
    );

    let bytes = fs::read(&output).unwrap();
    assert_eq!(ilst_types(&bytes), vec![*b"----", *b"\xa9too"]);
    let root = parse_mp4(&bytes);
    let list = root.require("udta").require("meta").require("ilst");
    assert_eq!(
        mp4_ilst_text(&bytes, list, b"\xa9too"),
        vec![encoder_identification()],
        "--no-tags omits user metadata but keeps encoder identification"
    );

    // Keys that would not be copied even with tags on are still counted
    // under the flag. The edge fixture has none since the tag-mapping
    // completion: every one of its keys now has a native or freeform atom.
    let edge_out = directory.join("edge-notags.m4a");
    let (_, edge) = convert_file_with_options(
        &fixture("tagged-edge-48k-16.flac"),
        &edge_out,
        &ConvertOptions {
            format: OutputFormat::M4a,
            write_tags: false,
            ..Default::default()
        },
    )
    .map(|(summary, diagnostics, _)| (summary, diagnostics))
    .unwrap();
    assert_eq!(edge.mapped, 0);
    assert!(edge.freeform.is_empty(), "{edge:?}");
    assert!(edge.unmapped.is_empty(), "{edge:?}");
    assert!(edge.warnings.is_empty());
    // An `encoder` comment is the one key the output never copies (its own
    // `©too` atom stands in), so it is still counted under the flag.
    let plain_out = directory.join("plain-notags.m4a");
    let (_, plain) = convert_file_with_options(
        &fixture("stereo-48k-16.flac"),
        &plain_out,
        &ConvertOptions {
            format: OutputFormat::M4a,
            write_tags: false,
            ..Default::default()
        },
    )
    .map(|(summary, diagnostics, _)| (summary, diagnostics))
    .unwrap();
    assert_eq!(plain.unmapped, vec!["encoder"]);
    assert!(plain.warnings.is_empty());
    assert!(temp_output_files(directory.path()).is_empty());
}

#[test]
fn adts_never_carries_tags() {
    let directory = TempDir::new("meta-adts");
    let tagged = directory.join("tagged.aac");
    let plain = directory.join("plain.aac");
    let (tagged_summary, tagged_diagnostics) = convert_file_with_options(
        &fixture("tagged-core-48k-16.flac"),
        &tagged,
        &ConvertOptions {
            format: OutputFormat::Adts,
            write_tags: true,
            ..Default::default()
        },
    )
    .map(|(summary, diagnostics, _)| (summary, diagnostics))
    .unwrap();
    convert_file(&fixture("stereo-48k-16.flac"), &plain).unwrap();

    // Byte-identical to the untagged ADTS conversion; no tags read or written.
    let bytes = fs::read(&tagged).unwrap();
    assert_eq!(bytes, fs::read(&plain).unwrap());
    assert!(
        !bytes.windows(4).any(|window| window == b"ilst"),
        "ADTS has no MP4 metadata container"
    );
    assert!(
        !bytes.windows(4).any(|window| window == b"\xa9too"),
        "ADTS must not attempt to write the MP4 encoder atom"
    );
    assert_eq!(tagged_diagnostics.mapped, 0);
    assert!(tagged_diagnostics.unmapped.is_empty());
    assert!(tagged_diagnostics.warnings.is_empty());
    assert_eq!(tagged_summary.encoded_frames, 14);
    assert!(temp_output_files(directory.path()).is_empty());
}

#[test]
fn tag_error_has_stable_message() {
    // The Metadata variant is only reachable when tag reading itself fails
    // (decode succeeds first); the batch category taxonomy for it is covered
    // by the library's internal unit tests (`category_for` is crate-private
    // since 1.0). An undecodable input still fails earlier with
    // `UnsupportedInput`, never with a metadata error.
    let err = aac_convert::ConvertError::Metadata("could not read tags");
    assert!(err.to_string().contains("could not read tags"), "{err}");

    let directory = TempDir::new("meta-notflac");
    let input = directory.join("input.flac");
    fs::write(&input, b"not a flac stream").unwrap();
    let output = directory.join("out.m4a");
    let err = convert_file_with_options(
        &input,
        &output,
        &ConvertOptions {
            format: OutputFormat::M4a,
            write_tags: true,
            ..Default::default()
        },
    )
    .map(|(summary, diagnostics, _)| (summary, diagnostics))
    .unwrap_err();
    assert!(
        matches!(err, aac_convert::ConvertError::UnsupportedInput(_)),
        "{err:?}"
    );
    assert!(!output.exists());
}

// ---------------------------------------------------------------------------
// CLI behavior
// ---------------------------------------------------------------------------

#[test]
fn cli_single_file_tags_by_default_and_warns() {
    let workspace = TempDir::new("cli-meta-single");
    let output = workspace.join("out.m4a");
    let result = run_cli(&[
        fixture("tagged-invalid-48k-16.flac").to_str().unwrap(),
        output.to_str().unwrap(),
    ]);
    assert!(
        result.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    let stdout = String::from_utf8_lossy(&result.stdout);
    assert!(stdout.contains("converted"), "{stdout}");
    assert!(stdout.contains("M4A"), "{stdout}");
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert!(stderr.contains("warning: "), "{stderr}");
    assert!(stderr.contains("tracknumber"), "{stderr}");

    let bytes = fs::read(&output).unwrap();
    let root = parse_mp4(&bytes);
    let list = root.require("udta").require("meta").require("ilst");
    assert_eq!(
        mp4_ilst_text(&bytes, list, b"\xa9nam"),
        vec!["Invalid Title"]
    );
    assert_eq!(mp4_ilst_pair(&bytes, list, b"trkn"), None);
}

#[test]
fn cli_no_tags_m4a_omits_atoms_and_warnings() {
    let workspace = TempDir::new("cli-meta-notags");
    let output = workspace.join("out.m4a");
    // `--no-perceptual` selects the pre-OD-38 FPE lane, which is what
    // `encoder_identification_opt_out()` pins. Since the OD-38 promotion the
    // CLI's FPE default and the library default are the *same* configuration,
    // so this test now covers the opt-out label explicitly while the default
    // label is covered by `encoder_identification()` elsewhere. The subject
    // here is `--no-tags`.
    let result = run_cli(&[
        "--no-tags",
        "--no-perceptual",
        fixture("tagged-core-48k-16.flac").to_str().unwrap(),
        output.to_str().unwrap(),
    ]);
    assert!(
        result.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert!(
        !stderr.contains("warning:") && !stderr.contains("error:"),
        "no warnings under --no-tags: {stderr}"
    );
    assert!(
        stderr.starts_with(&format!("aac-convert {}\n", env!("CARGO_PKG_VERSION"))),
        "normal execution banner on stderr: {stderr}"
    );
    let bytes = fs::read(&output).unwrap();
    assert_eq!(ilst_types(&bytes), vec![*b"----", *b"\xa9too"]);
    let root = parse_mp4(&bytes);
    let list = root.require("udta").require("meta").require("ilst");
    assert_eq!(
        mp4_ilst_text(&bytes, list, b"\xa9too"),
        vec![encoder_identification_opt_out()]
    );
}

#[test]
fn cli_no_tags_adts_is_a_noop() {
    let workspace = TempDir::new("cli-meta-notags-adts");
    let tagged = fixture("tagged-core-48k-16.flac");
    let untagged = fixture("stereo-48k-16.flac");

    // Arm 1 — the explicit opt-out. The reference is a *library* conversion with
    // the same opt-out: since OD-38 the library default runs the Phase 3 models,
    // so a bare `convert_file` reference would no longer describe this arm.
    let output = workspace.join("out.aac");
    let result = run_cli(&[
        "--no-tags",
        "--no-perceptual",
        "--format",
        "adts",
        tagged.to_str().unwrap(),
        output.to_str().unwrap(),
    ]);
    assert!(
        result.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    // Same bytes as the untagged ADTS conversion: tags never touch ADTS.
    let reference = workspace.join("ref.aac");
    convert_file_with_options(
        &untagged,
        &reference,
        &ConvertOptions {
            format: OutputFormat::Adts,
            write_tags: false,
            cover_art: CoverArtMode::Embedded,
            vbr_mode: VbrMode::Vbr6,
            engine: PsyEngineKind::Fpe,
            perceptual: perceptual_off(),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(
        fs::read(&output).unwrap(),
        fs::read(&reference).unwrap(),
        "--no-perceptual: tags never touch ADTS"
    );

    // Arm 2 — the promoted default (OD-38). The CLI's FPE default and the
    // library default are now the same configuration, so `convert_file` *is* the
    // right reference and the two must agree byte for byte.
    let output_default = workspace.join("out-default.aac");
    let result = run_cli(&[
        "--no-tags",
        "--format",
        "adts",
        tagged.to_str().unwrap(),
        output_default.to_str().unwrap(),
    ]);
    assert!(
        result.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    let reference_default = workspace.join("ref-default.aac");
    convert_file(&untagged, &reference_default).unwrap();
    assert_eq!(
        fs::read(&output_default).unwrap(),
        fs::read(&reference_default).unwrap(),
        "default lane: the CLI FPE default and the library default must agree"
    );

    // OD-42 (2026-12-18): the opt-out and default arms encode identically
    // (both models off), so the equality checks above are no longer
    // vacuity-guarded by their difference. Superseded OD-38 assertion
    // retained verbatim: `assert_ne!(..., "the opt-out and default arms must
    // not encode identically")`.
    assert_eq!(
        fs::read(&output).unwrap(),
        fs::read(&output_default).unwrap(),
        "the opt-out and default arms must now encode identically"
    );
}

#[test]
fn cli_no_tags_invalid_spelling_is_a_usage_error() {
    let workspace = TempDir::new("cli-meta-badflag");
    let output = workspace.join("out.m4a");
    let result = run_cli(&[
        "--no-tag",
        fixture("tagged-core-48k-16.flac").to_str().unwrap(),
        output.to_str().unwrap(),
    ]);
    assert_eq!(result.status.code(), Some(2));
    assert!(
        String::from_utf8_lossy(&result.stderr).contains("unknown option"),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert!(!output.exists());
}

#[test]
fn cli_dry_run_no_tags_plans_identically() {
    for extra in [false, true] {
        let workspace = TempDir::new("cli-meta-dryrun");
        let input = workspace.join("in");
        seed_file(&input, "a.flac", "tagged-core-48k-16.flac");
        let output = workspace.join("out");
        let mut args: Vec<&str> = vec!["--dry-run"];
        if extra {
            args.push("--no-tags");
        }
        let input_str = input.to_str().unwrap().to_string();
        let output_str = output.to_str().unwrap().to_string();
        args.push(&input_str);
        args.push(&output_str);
        let result = run_cli(&args);
        assert_eq!(result.status.code(), Some(0));
        let lines = stdout_lines(&result);
        assert!(
            lines.iter().any(|l| l == "plan a.flac -> a.m4a"),
            "{lines:?}"
        );
        assert!(!output.exists(), "dry run must create nothing");
    }
}

#[test]
fn cli_verbose_reports_tags_and_unmapped() {
    let workspace = TempDir::new("cli-meta-verbose");
    let input = workspace.join("in");
    seed_file(&input, "core.flac", "tagged-core-48k-16.flac");
    seed_file(&input, "edge.flac", "tagged-edge-48k-16.flac");
    let output = workspace.join("out");

    let result = run_cli(&[
        "--verbose",
        input.to_str().unwrap(),
        output.to_str().unwrap(),
    ]);
    assert_eq!(result.status.code(), Some(0));
    let lines = stdout_lines(&result);
    assert!(
        lines
            .iter()
            .any(|l| l == "tags core.flac: 10 mapped, 0 unmapped"),
        "{lines:?}"
    );
    assert!(
        lines
            .iter()
            .any(|l| l == "tags edge.flac: 10 mapped, 0 unmapped"),
        "{lines:?}"
    );
    // Freeform atoms are listed by name, after the `unmapped` keys.
    assert!(
        lines.iter().any(|l| l == "freeform edge.flac: LABEL"),
        "{lines:?}"
    );
    assert!(
        lines
            .iter()
            .any(|l| l == "freeform edge.flac: MusicBrainz Track Id"),
        "{lines:?}"
    );
    assert!(
        !lines.iter().any(|l| l.starts_with("unmapped ")),
        "nothing is left unmapped in these fixtures: {lines:?}"
    );
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert!(stderr.contains("warning: "), "{stderr}");
    assert!(
        !stderr.contains("tags not copied"),
        "superseded keys do not warn: {stderr}"
    );
}

#[test]
fn cli_batch_summary_shape_unchanged_with_tags() {
    let workspace = TempDir::new("cli-meta-summary");
    let input = workspace.join("in");
    seed_file(&input, "core.flac", "tagged-core-48k-16.flac");
    seed_file(&input, "plain.flac", "stereo-48k-16.flac");
    let output = workspace.join("out");

    let result = run_cli(&[input.to_str().unwrap(), output.to_str().unwrap()]);
    assert_eq!(result.status.code(), Some(0));
    let lines = stdout_lines(&result);
    // No new summary counter: the M8.2 four-count shape stands.
    assert!(
        lines
            .last()
            .unwrap()
            .starts_with("summary: 2 converted, 0 failed, 0 existing, 0 ignored ("),
        "{lines:?}"
    );
    assert!(output.join("core.m4a").is_file());
    assert!(output.join("plain.m4a").is_file());
}

#[test]
fn cli_batch_no_tags_real_run_omits_user_atoms() {
    let workspace = TempDir::new("cli-meta-batch-notags");
    let input = workspace.join("in");
    seed_file(&input, "core.flac", "tagged-core-48k-16.flac");
    seed_file(&input, "plain.flac", "stereo-48k-16.flac");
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
    // No per-file warnings under --no-tags; live progress lines are expected
    // on stderr and are not warnings.
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert!(
        !stderr.contains("warning:") && !stderr.contains("error:"),
        "no warnings under --no-tags: {stderr}"
    );

    // Both outputs exist and carry gapless signalling only; brands stay.
    for name in ["core.m4a", "plain.m4a"] {
        let bytes = fs::read(output.join(name)).unwrap();
        assert_eq!(&bytes[8..12], b"M4A ", "{name}");
        assert_eq!(ilst_types(&bytes), vec![*b"----", *b"\xa9too"], "{name}");
        let root = parse_mp4(&bytes);
        assert!(
            !mp4_itunsmpb(&bytes, &root).is_empty(),
            "iTunSMPB must survive --no-tags in {name}"
        );
    }

    // Summary shape unchanged: the M8.2 four-count line stands.
    let lines = stdout_lines(&result);
    assert!(
        lines
            .last()
            .unwrap()
            .starts_with("summary: 2 converted, 0 failed, 0 existing, 0 ignored ("),
        "{lines:?}"
    );
    assert!(temp_output_files(&output).is_empty());
}

// ---------------------------------------------------------------------------
// Batch library behavior
// ---------------------------------------------------------------------------

#[test]
fn batch_tags_flow_through_outcome() {
    let workspace = TempDir::new("batch-meta");
    let input = workspace.join("in");
    seed_file(&input, "core.flac", "tagged-core-48k-16.flac");
    seed_file(&input, "plain.flac", "stereo-48k-16.flac");
    let output = workspace.join("out");

    let plan = plan_batch(&input, &output, OutputFormat::M4a, true).unwrap();
    let outcome = execute_plan_with_tags(&plan, OutputFormat::M4a, false, false, true).unwrap();
    assert_eq!(outcome.summary.converted, 2);
    assert_eq!(outcome.summary.failed, 0);

    for result in &outcome.results {
        match &result.outcome {
            BatchFileOutcome::Converted { tags, .. } => {
                if result.relative_input.ends_with("core.flac") {
                    assert_eq!(tags.mapped, 10, "{:?}", result.relative_input);
                    assert!(tags.unmapped.is_empty());
                    // Absent artwork is silent; only L3 loudness warnings
                    // remain (0.25 s fixtures are unmeasurable).
                    assert_eq!(
                        tags.warnings,
                        [
                            "loudness: no measurable signal: omitting loudness tags for this track",
                            "loudness: album is incomplete (unanalyzable: core.flac, plain.flac): \
                             omitting album-level loudness tags",
                        ]
                    );
                } else {
                    assert_eq!(tags.mapped, 0, "{:?}", result.relative_input);
                    assert!(
                        !tags.warnings.iter().any(|w| w.contains("missing")),
                        "absence of optional tags must be silent: {:?}",
                        tags.warnings
                    );
                }
            }
            other => panic!("unexpected outcome: {other:?}"),
        }
    }
    assert!(temp_output_files(&output).is_empty());
}

#[test]
fn batch_no_tags_skips_writing_but_reports_unmapped() {
    let workspace = TempDir::new("batch-meta-notags");
    let input = workspace.join("in");
    seed_file(&input, "edge.flac", "tagged-edge-48k-16.flac");
    let output = workspace.join("out");

    let plan = plan_batch(&input, &output, OutputFormat::M4a, true).unwrap();
    let outcome = execute_plan_with_tags(&plan, OutputFormat::M4a, false, false, false).unwrap();
    assert_eq!(outcome.summary.converted, 1);
    match &outcome.results[0].outcome {
        BatchFileOutcome::Converted { tags, .. } => {
            assert_eq!(tags.mapped, 0);
            // Nothing is written under the flag and nothing is lost either:
            // every key of the edge fixture would be copied with tags on.
            assert!(tags.unmapped.is_empty(), "{tags:?}");
            assert!(tags.freeform.is_empty(), "{tags:?}");
            assert!(tags.warnings.is_empty());
        }
        other => panic!("unexpected outcome: {other:?}"),
    }
    let bytes = fs::read(output.join("edge.m4a")).unwrap();
    assert_eq!(ilst_types(&bytes), vec![*b"----", *b"\xa9too"]);
    assert!(temp_output_files(&output).is_empty());
}

/// The committed edge fixture now keeps every key: the three former "deferred"
/// keys with native atoms, and the two identifiers as freeform atoms.
#[test]
fn batch_tags_flow_through_outcome_with_extended_and_freeform_atoms() {
    let workspace = TempDir::new("batch-meta-extended");
    let input = workspace.join("in");
    seed_file(&input, "edge.flac", "tagged-edge-48k-16.flac");
    let output = workspace.join("out");

    let plan = plan_batch(&input, &output, OutputFormat::M4a, true).unwrap();
    let outcome = execute_plan_with_tags(&plan, OutputFormat::M4a, false, false, true).unwrap();
    assert_eq!(outcome.summary.converted, 1);
    match &outcome.results[0].outcome {
        BatchFileOutcome::Converted { tags, .. } => {
            assert_eq!(tags.mapped, 10, "{tags:?}");
            assert_eq!(
                tags.freeform,
                vec!["LABEL", "MusicBrainz Track Id"],
                "{tags:?}"
            );
            assert!(tags.unmapped.is_empty(), "{tags:?}");
            assert!(
                !tags.warnings.iter().any(|w| w.contains("tags not copied")),
                "{:?}",
                tags.warnings
            );
        }
        other => panic!("unexpected outcome: {other:?}"),
    }
    let bytes = fs::read(output.join("edge.m4a")).unwrap();
    let root = parse_mp4(&bytes);
    let list = root.require("udta").require("meta").require("ilst");
    assert_eq!(mp4_ilst_int(&bytes, list, b"tmpo"), vec![120]);
    assert_eq!(mp4_ilst_int(&bytes, list, b"cpil"), vec![1]);
    assert_eq!(
        mp4_ilst_freeform_text(&bytes, list, "MusicBrainz Track Id"),
        vec!["mbid-123"]
    );
    assert!(temp_output_files(&output).is_empty());
}

/// A source key with no representable form is reported once, in every mode
/// that writes tags. The fixture is built here: the WAV `LIST`/`INFO` chunk
/// carries a sub-chunk id that is not valid UTF-8, which cannot name an
/// atom.
#[test]
fn keys_that_cannot_be_copied_are_reported_once() {
    fn wav_with_unnameable_info_tag() -> Vec<u8> {
        let source = fs::read(fixture("stereo-48k-16.wav")).unwrap();
        // The fixture opens with a 16-byte `fmt ` chunk (after the 12-byte
        // RIFF header); the extra `LIST` chunk goes in right after it.
        assert_eq!(
            &source[12..16],
            b"fmt ",
            "fixture layout: RIFF header then fmt chunk"
        );
        let mut list = Vec::new();
        list.extend_from_slice(b"LIST");
        let mut info = b"INFO".to_vec();
        info.extend_from_slice(&[0xff, b'F', b'O', b'O']); // id: not UTF-8
        info.extend_from_slice(&5u32.to_le_bytes());
        info.extend_from_slice(b"hello");
        info.push(0); // pad byte for the odd payload
        list.extend_from_slice(&(info.len() as u32).to_le_bytes());
        list.extend_from_slice(&info);
        let mut wav = source[..36].to_vec();
        wav.extend_from_slice(&list);
        wav.extend_from_slice(&source[36..]);
        let riff_len = u32::from_le_bytes(wav[4..8].try_into().unwrap()) + list.len() as u32;
        wav[4..8].copy_from_slice(&riff_len.to_le_bytes());
        wav
    }

    let workspace = TempDir::new("meta-not-copied");
    let input = workspace.join("unnameable.wav");
    fs::write(&input, wav_with_unnameable_info_tag()).unwrap();

    // Library: the key is listed once with its reason. (The base fixture's
    // own `encoder` comment is the other key the output never copies.)
    let unnameable = "\u{FFFD}foo";
    let output = workspace.join("out.m4a");
    let (_, diagnostics) = convert_file_with_options(
        &input,
        &output,
        &ConvertOptions {
            format: OutputFormat::M4a,
            write_tags: true,
            ..Default::default()
        },
    )
    .map(|(summary, diagnostics, _)| (summary, diagnostics))
    .unwrap();
    assert_eq!(
        diagnostics.unmapped,
        vec!["encoder".to_string(), unnameable.to_string()],
        "{diagnostics:?}"
    );
    assert!(
        diagnostics
            .warnings
            .iter()
            .filter(|w| w.starts_with("tags not copied: "))
            .count()
            == 1,
        "reported exactly once: {:?}",
        diagnostics.warnings
    );
    let report = diagnostics
        .warnings
        .iter()
        .find(|w| w.starts_with("tags not copied: "))
        .unwrap();
    assert!(
        report.ends_with("(binary values or a key that cannot name an atom)"),
        "{report}"
    );
    let bytes = fs::read(&output).unwrap();
    assert_eq!(
        ilst_types(&bytes),
        vec![*b"----", *b"\xa9too"],
        "the unnameable key writes no atom"
    );

    // Single-file CLI: the same report on stderr as a warning.
    let cli_out = workspace.join("cli.m4a");
    let result = run_cli(&[input.to_str().unwrap(), cli_out.to_str().unwrap()]);
    assert!(
        result.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert!(
        stderr.contains(": tags not copied: "),
        "single-file mode must surface the dropped key: {stderr}"
    );
    assert_eq!(
        stderr.matches("tags not copied: ").count(),
        1,
        "reported once: {stderr}"
    );

    // Batch CLI: the warning is surfaced per file, and verbose mode still
    // lists the key as unmapped.
    let batch_in = workspace.join("in");
    fs::create_dir_all(&batch_in).unwrap();
    let seed = wav_with_unnameable_info_tag();
    fs::write(batch_in.join("unnameable.wav"), &seed).unwrap();
    let batch_out = workspace.join("batch-out");
    let result = run_cli(&[
        "--verbose",
        batch_in.to_str().unwrap(),
        batch_out.to_str().unwrap(),
    ]);
    assert_eq!(
        result.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert_eq!(
        stderr.matches("tags not copied: ").count(),
        1,
        "batch mode reports the key once: {stderr}"
    );
    let lines = stdout_lines(&result);
    assert!(
        lines
            .iter()
            .any(|l| l.starts_with("unmapped unnameable.wav: ")),
        "{lines:?}"
    );
}

/// Tag-mapping completion against an ffmpeg-generated source: the comment
/// ffmpeg writes for FLAC (`DESCRIPTION`), lyrics, the compilation flag, BPM,
/// grouping, a sort field and an identifier with no native atom.
///
/// The fixture is generated here because it is not committed. Ignored unless
/// `ffmpeg` is on `PATH`; `ffprobe`, when present, independently reads the
/// atoms back.
#[test]
#[ignore = "requires ffmpeg on PATH (generates its own tagged fixture)"]
fn ffmpeg_generated_extended_tags_round_trip() {
    if Command::new("ffmpeg").arg("-version").output().is_err() {
        eprintln!("ffmpeg is not available; generated-fixture check skipped");
        return;
    }
    let workspace = TempDir::new("meta-ffmpeg-tags");
    let input = workspace.join("generated.flac");
    let generation = Command::new("ffmpeg")
        .args([
            "-hide_banner",
            "-v",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:sample_rate=48000:duration=1",
            "-metadata",
            "title=Generated Title",
            "-metadata",
            "comment=Comment stored as DESCRIPTION",
            "-metadata",
            "lyrics=first line\nsecond line",
            "-metadata",
            "compilation=1",
            "-metadata",
            "bpm=120",
            "-metadata",
            "grouping=Generated Group",
            "-metadata",
            "titlesort=Sort Title",
            "-metadata",
            "isrc=ABCDE1234567",
        ])
        .arg(&input)
        .output()
        .unwrap();
    assert!(
        generation.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&generation.stderr)
    );

    let output = workspace.join("generated.m4a");
    let (_, diagnostics) = convert_file_with_options(
        &input,
        &output,
        &ConvertOptions {
            format: OutputFormat::M4a,
            write_tags: true,
            ..Default::default()
        },
    )
    .map(|(summary, diagnostics, _)| (summary, diagnostics))
    .unwrap();
    // ffmpeg stamps its own `encoder` comment into the generated file; the
    // output never copies that key (its `©too` atom stands in), and nothing
    // else is left uncopied.
    assert_eq!(diagnostics.unmapped, vec!["encoder"], "{diagnostics:?}");
    assert_eq!(diagnostics.freeform, vec!["ISRC"], "{diagnostics:?}");
    assert!(
        !diagnostics
            .warnings
            .iter()
            .any(|w| w.contains("tags not copied")),
        "{:?}",
        diagnostics.warnings
    );

    let bytes = fs::read(&output).unwrap();
    let root = parse_mp4(&bytes);
    let list = root.require("udta").require("meta").require("ilst");
    assert_eq!(
        mp4_ilst_text(&bytes, list, b"\xa9nam"),
        vec!["Generated Title"]
    );
    assert_eq!(
        mp4_ilst_text(&bytes, list, b"\xa9cmt"),
        vec!["Comment stored as DESCRIPTION"]
    );
    assert_eq!(
        mp4_ilst_text(&bytes, list, b"\xa9lyr"),
        vec!["first line\nsecond line"]
    );
    assert_eq!(mp4_ilst_int(&bytes, list, b"cpil"), vec![1]);
    assert_eq!(mp4_ilst_int(&bytes, list, b"tmpo"), vec![120]);
    assert_eq!(
        mp4_ilst_text(&bytes, list, b"\xa9grp"),
        vec!["Generated Group"]
    );
    assert_eq!(mp4_ilst_text(&bytes, list, b"sonm"), vec!["Sort Title"]);
    assert_eq!(
        mp4_ilst_freeform_text(&bytes, list, "ISRC"),
        vec!["ABCDE1234567"]
    );

    if Command::new("ffprobe").arg("-version").output().is_err() {
        eprintln!("ffprobe is not available; tag read-back check skipped");
        return;
    }
    let probe = Command::new("ffprobe")
        .args(["-v", "error", "-show_entries", "format_tags"])
        .arg(&output)
        .output()
        .unwrap();
    assert!(probe.status.success());
    assert!(
        String::from_utf8_lossy(&probe.stderr).is_empty(),
        "{}",
        String::from_utf8_lossy(&probe.stderr)
    );
    let text = String::from_utf8_lossy(&probe.stdout);
    for expected in [
        "title=Generated Title",
        "comment=Comment stored as DESCRIPTION",
        "lyrics=first line",
        "second line",
        "compilation=1",
        "grouping=Generated Group",
        // FFmpeg names the `sonm` atom `sort_name`.
        "sort_name=Sort Title",
        "ISRC=ABCDE1234567",
    ] {
        assert!(text.contains(expected), "missing {expected:?} in:\n{text}");
    }
}

#[test]
#[ignore = "requires ffprobe on PATH"]
fn ffprobe_reads_core_tags() {
    if Command::new("ffprobe").arg("-version").output().is_err() {
        eprintln!("ffprobe is not available; tag read-back check skipped");
        return;
    }
    let directory = TempDir::new("meta-ffprobe");
    let output = directory.join("tagged.m4a");
    convert_file_with_options(
        &fixture("tagged-core-48k-16.flac"),
        &output,
        &ConvertOptions {
            format: OutputFormat::M4a,
            ..Default::default()
        },
    )
    .map(|(summary, _, _)| summary)
    .unwrap();

    let probe = Command::new("ffprobe")
        .args(["-v", "error", "-show_entries", "format_tags"])
        .arg(&output)
        .output()
        .unwrap();
    assert!(probe.status.success());
    assert!(
        String::from_utf8_lossy(&probe.stderr).is_empty(),
        "{}",
        String::from_utf8_lossy(&probe.stderr)
    );
    let text = String::from_utf8_lossy(&probe.stdout);
    assert!(text.contains("Core Title"), "{text}");
    assert!(text.contains("Core Album"), "{text}");

    let decode = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-show_entries",
            "stream=codec_name",
            "-of",
            "default=nw=1",
        ])
        .arg(&output)
        .output()
        .unwrap();
    assert!(decode.status.success());
    assert!(
        String::from_utf8_lossy(&decode.stdout).contains("codec_name=aac"),
        "{}",
        String::from_utf8_lossy(&decode.stdout)
    );
}

/// OD-12 promotion (2 December 2026): the written identification names the
/// crate version *and* the lane actually used, for both engines — not just
/// "Ferrite".
///
/// OD-42 (2026-12-18) reversed the OD-38 promotion: the default FPE label is
/// bare again (superseded OD-38 default label retained verbatim:
/// `"FPE+tonality=1+ath@96"`). The bare `(FPE)` label is asserted both as the
/// default and as its own explicit opt-out case, and the Q31 case passes the
/// opt-out too because the library rejects an active perceptual set on the
/// reference lane.
#[test]
fn encoder_identification_names_the_lane_actually_used() {
    let cases = [
        (
            "FPE default",
            PsyEngineKind::Fpe,
            PerceptualOptions::default(),
            "FPE",
        ),
        ("FPE opt-out", PsyEngineKind::Fpe, perceptual_off(), "FPE"),
        ("Q31", PsyEngineKind::Q31, perceptual_off(), "Q31"),
    ];
    for (index, (case, engine, perceptual, label)) in cases.iter().enumerate() {
        let directory = TempDir::new(&format!("meta-engine-{index}"));
        let output = directory.join("out.m4a");
        convert_file_with_options(
            &fixture("stereo-48k-16.flac"),
            &output,
            &ConvertOptions {
                format: OutputFormat::M4a,
                write_tags: true,
                cover_art: CoverArtMode::Embedded,
                vbr_mode: VbrMode::Vbr6,
                engine: *engine,
                perceptual: *perceptual,
                ..Default::default()
            },
        )
        .unwrap();

        let bytes = fs::read(&output).unwrap();
        let root = parse_mp4(&bytes);
        let list = root.require("udta").require("meta").require("ilst");
        let want = format!("Ferrite {} ({label})", env!("CARGO_PKG_VERSION"));
        assert_eq!(
            mp4_ilst_text(&bytes, list, b"\xa9too"),
            vec![want],
            "{case}: the ©too atom must name the engine and the crate version"
        );
    }
}

/// Phase 3 perceptual models are recorded in the `\u00a9too` identification.
///
/// The tag is a property of the *encode*, not a user tag, so an A/B pair is
/// distinguishable from the files alone: the opt-out case is byte-identical to
/// the historical `Ferrite <version> (<engine>)`, and each active model appends
/// its own settings. OD-42 (2026-12-18) moved the *library default* back to
/// the bare `(FPE)` label (under OD-38 it was `(FPE+tonality=1+ath@96)`, the
/// superseded expectation retained verbatim in the case table below); the
/// bare label is both the default and the explicit opt-out.
#[test]
fn encoder_identification_records_the_active_perceptual_models() {
    // The pre-OD-38 default / explicit opt-out, spelt out rather than taken
    // from `Default` (both off since OD-42, on under OD-38).
    let off = PerceptualOptions {
        tonality_strength: 0.0,
        absolute_threshold: false,
        ath_level_reference: PerceptualOptions::DEFAULT_ATH_LEVEL_REFERENCE,
    };
    let cases = [
        (off, "(FPE)"),
        // Superseded OD-38 default case, now spelt out: the promoted pair.
        (
            PerceptualOptions {
                tonality_strength: 1.0,
                absolute_threshold: true,
                ath_level_reference: PerceptualOptions::DEFAULT_ATH_LEVEL_REFERENCE,
            },
            "(FPE+tonality=1+ath@96)",
        ),
        (
            PerceptualOptions {
                tonality_strength: 0.75,
                ..off
            },
            "(FPE+tonality=0.75)",
        ),
        (
            PerceptualOptions {
                absolute_threshold: true,
                ..off
            },
            "(FPE+ath@96)",
        ),
        (
            PerceptualOptions {
                tonality_strength: 1.0,
                absolute_threshold: true,
                ath_level_reference: 80.0,
            },
            "(FPE+tonality=1+ath@80)",
        ),
    ];
    for (index, (perceptual, want_suffix)) in cases.iter().enumerate() {
        let directory = TempDir::new(&format!("meta-perceptual-{index}"));
        let output = directory.join("out.m4a");
        convert_file_with_options(
            &fixture("stereo-48k-16.flac"),
            &output,
            &ConvertOptions {
                format: OutputFormat::M4a,
                write_tags: true,
                cover_art: CoverArtMode::Embedded,
                vbr_mode: VbrMode::Vbr6,
                engine: PsyEngineKind::Fpe,
                perceptual: *perceptual,
                ..Default::default()
            },
        )
        .unwrap();

        let bytes = fs::read(&output).unwrap();
        let root = parse_mp4(&bytes);
        let list = root.require("udta").require("meta").require("ilst");
        let want = format!("Ferrite {} {want_suffix}", env!("CARGO_PKG_VERSION"));
        assert_eq!(
            mp4_ilst_text(&bytes, list, b"\xa9too"),
            vec![want],
            "case {index}: the (c)too atom must name the active models"
        );
    }
}
