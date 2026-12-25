//! Multichannel converter library/CLI behavior (OD-AAC-CONVERT-MC-1, D1-D7).
//!
//! Covers layouts 1-8 (M4A all, ADTS configs 1-7), 6.1+ADTS preflight and
//! format-aware planning, M4A `mp4a.channelcount`/`asc`/faststart/timing,
//! multichannel audio-only behavior (>2ch skips loudness, tags, cover art and
//! gapless signalling; only `©too` remains), mixed-album batch behavior,
//! width/dither/resampling/clipping, CBR/summary reporting, and CLI/stdio.

mod common;

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use aac_convert::batch::{
    execute_plan_with_options, execute_plan_with_options_and_events, plan_batch,
    probe_planned_input, probe_planned_input_for_format, BatchFileOutcome, BatchOptions,
    PlannedInput,
};
use aac_convert::progress::ProgressEvent;
use aac_convert::{
    convert_file, convert_file_with_options, ConvertError, ConvertOptions, CoverArtMode,
    DitherMode, OutputFormat, ResampleMode,
};
use common::{
    append_wav_list_info, fixture, layout_frequencies, mp4_audio_specific_config,
    mp4_chunk_offsets, mp4_ilst_children, mp4_ilst_cover, mp4_ilst_freeform, mp4_ilst_text,
    mp4_itunsmpb, mp4_mdhd, mp4_mvhd, mp4_sample_sizes, mp4_stts, mp4_tkhd, parse_adts, parse_mp4,
    seed_unsupported_channels_wav, temp_output_files, tone_pcm16, wav_float32_samples,
    wav_pcm16_samples, wav_pcm24_samples, wav_pcm32_samples, TempDir, TEST_LAYOUTS,
};

const AUDIO_ONLY_NOTICE: &str = "multichannel audio-only: loudness/ReplayGain, metadata tags, \
    cover art, and gapless signalling are omitted for multichannel inputs";

fn binary() -> &'static str {
    env!("CARGO_BIN_EXE_aac-convert")
}

fn encoder_identification() -> String {
    format!("Ferrite {} (FPE)", env!("CARGO_PKG_VERSION"))
}

fn expected_asc(rate: u32, layout: common::TestLayout) -> [u8; 2] {
    match (rate, layout.channels) {
        (48_000, 1) => [0x11, 0x88],
        (48_000, 2) => [0x11, 0x90],
        (48_000, 3) => [0x11, 0x98],
        (48_000, 4) => [0x11, 0xA0],
        (48_000, 5) => [0x11, 0xA8],
        (48_000, 6) => [0x11, 0xB0],
        (48_000, 7) => [0x11, 0xD8],
        (48_000, 8) => [0x11, 0xB8],
        (44_100, 1) => [0x12, 0x08],
        (44_100, 2) => [0x12, 0x10],
        (44_100, 3) => [0x12, 0x18],
        (44_100, 4) => [0x12, 0x20],
        (44_100, 5) => [0x12, 0x28],
        (44_100, 6) => [0x12, 0x30],
        (44_100, 7) => [0x12, 0x58],
        (44_100, 8) => [0x12, 0x38],
        other => panic!("no ASC vector for {other:?}"),
    }
}

fn write_tone_wav(
    path: &Path,
    layout: common::TestLayout,
    sample_rate: u32,
    frames: usize,
) -> PathBuf {
    let frequencies = layout_frequencies(layout);
    let samples = tone_pcm16(sample_rate, &frequencies, frames, 6_000.0);
    let bytes = wav_pcm16_samples(layout.channels, sample_rate, &samples);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, bytes).unwrap();
    path.to_path_buf()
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

fn mp4a_channels(bytes: &[u8], root: &common::Mp4BoxInfo) -> (u16, u32) {
    let mp4a = root.require("mp4a");
    let entry = &bytes[mp4a.payload_start()..];
    let channels = u16::from_be_bytes(entry[16..18].try_into().unwrap());
    let sample_rate = u32::from_be_bytes(entry[24..28].try_into().unwrap()) >> 16;
    (channels, sample_rate)
}

fn assert_audio_only_m4a(
    bytes: &[u8],
    channels: u16,
    sample_rate: u32,
    layout: common::TestLayout,
    expected_frames: u64,
) {
    let root = parse_mp4(bytes);
    let top_kinds: Vec<&str> = root
        .children
        .iter()
        .map(|box_| box_.kind.as_str())
        .collect();
    assert_eq!(&bytes[8..12], b"M4A ", "M4A brand");
    let moov_pos = top_kinds.iter().position(|&kind| kind == "moov").unwrap();
    let mdat_pos = top_kinds.iter().position(|&kind| kind == "mdat").unwrap();
    assert!(moov_pos < mdat_pos, "fast-start layout: {top_kinds:?}");
    assert!(top_kinds.contains(&"ftyp"), "ftyp present: {top_kinds:?}");

    assert!(
        root.require("mp4a").find("chan").is_none(),
        "no chan box (D6: rely on mp4a.channelcount + ASC)"
    );
    let (got_channels, got_rate) = mp4a_channels(bytes, &root);
    assert_eq!(got_channels, channels, "mp4a.channelcount");
    assert_eq!(got_rate, sample_rate, "mp4a samplerate");
    let asc = mp4_audio_specific_config(bytes, root.require("esds"));
    assert_eq!(asc, expected_asc(sample_rate, layout).to_vec(), "esds ASC");

    let moov = root.require("moov");
    let trak = moov.require("trak");
    let media_duration = expected_frames * 1024;
    assert_eq!(
        mp4_mdhd(bytes, moov.require("mdhd")),
        (sample_rate, media_duration)
    );
    assert_eq!(
        mp4_stts(bytes, moov.require("stts")),
        vec![(expected_frames as u32, 1024)]
    );
    assert_eq!(
        mp4_sample_sizes(bytes, moov.require("stsz")).len() as u64,
        expected_frames
    );
    let mdat = root.require("mdat");
    let stco = moov.find("stco").or_else(|| moov.find("co64")).unwrap();
    for offset in mp4_chunk_offsets(bytes, stco) {
        assert!(
            offset >= mdat.payload_start() as u64 && offset <= mdat.end as u64,
            "chunk offset {offset} outside mdat"
        );
    }

    // Audio-only multichannel timeline/durations without gapless boxes.
    assert!(
        trak.find("edts").is_none(),
        "no edts for audio-only masthead"
    );
    assert!(
        trak.find("elst").is_none(),
        "no elst for audio-only masthead"
    );
    assert_eq!(
        mp4_mvhd(bytes, moov.require("mvhd")),
        (sample_rate, media_duration)
    );
    assert_eq!(mp4_tkhd(bytes, trak.require("tkhd")), (1, media_duration));

    let ilst = root.require("udta").require("meta").require("ilst");
    let children: Vec<[u8; 4]> = mp4_ilst_children(bytes, ilst)
        .into_iter()
        .map(|(kind, _)| kind)
        .collect();
    assert_eq!(
        children,
        vec![*b"\xa9too"],
        "only ©too in multichannel ilst"
    );
    assert_eq!(
        mp4_ilst_text(bytes, ilst, b"\xa9too"),
        vec![encoder_identification()]
    );
    assert!(mp4_ilst_cover(bytes, ilst).is_none(), "no cover art");
    assert!(
        mp4_ilst_freeform(bytes, ilst).is_empty(),
        "no freeform/loudness/iTunSMPB atoms"
    );
    let text = String::from_utf8_lossy(bytes);
    for absent in [
        "iTunSMPB",
        "iTunNORM",
        "REPLAYGAIN_TRACK_GAIN",
        "REPLAYGAIN_ALBUM_GAIN",
    ] {
        assert!(
            !bytes.windows(absent.len()).any(|w| w == absent.as_bytes()),
            "{absent} absent"
        );
    }
    let _ = text;
}

#[test]
fn three_channel_fixture_converts_as_3_0_and_unsupported_counts_fail_typed() {
    let directory = TempDir::new("mc-three-channel");
    let m4a = directory.join("three.m4a");
    let (summary, diagnostics) = convert_file_with_options(
        &fixture("three-channel-48k-16.flac"),
        &m4a,
        &ConvertOptions {
            format: OutputFormat::M4a,
            ..Default::default()
        },
    )
    .map(|(summary, diagnostics, _)| (summary, diagnostics))
    .unwrap();
    assert_eq!(summary.properties.channels, 3);
    assert_eq!(summary.encoded_frames, 3);
    assert_eq!(diagnostics.warnings, vec![AUDIO_ONLY_NOTICE.to_string()]);
    assert_eq!(diagnostics.mapped, 0);
    assert!(diagnostics.freeform.is_empty());
    assert!(diagnostics.unmapped.is_empty());
    let bytes = fs::read(&m4a).unwrap();
    assert_audio_only_m4a(&bytes, 3, 48_000, TEST_LAYOUTS[2], 3);

    let adts = directory.join("three.aac");
    let summary = convert_file(&fixture("three-channel-48k-16.flac"), &adts).unwrap();
    assert_eq!(summary.properties.channels, 3);
    let frames = parse_adts(&fs::read(&adts).unwrap());
    assert!(!frames.is_empty());
    assert!(frames.iter().all(|frame| frame.channel_configuration == 3));

    let unsupported = seed_unsupported_channels_wav(directory.path(), "nine.wav");
    let err = convert_file(&unsupported, &directory.join("nine.aac")).unwrap_err();
    assert!(
        matches!(err, ConvertError::UnsupportedChannels(9)),
        "{err:?}"
    );
    assert!(!directory.join("nine.aac").exists());
    assert!(temp_output_files(directory.path()).is_empty());
}

#[test]
fn m4a_all_layouts_all_rates_channelcount_asc_faststart_timing_and_audio_only() {
    for sample_rate in [48_000u32, 44_100] {
        for layout in TEST_LAYOUTS {
            let directory = TempDir::new("mc-m4a-matrix");
            let input = write_tone_wav(&directory.join("input.wav"), layout, sample_rate, 4_096);
            let output = directory.join("out.m4a");
            let (summary, diagnostics) = convert_file_with_options(
                &input,
                &output,
                &ConvertOptions {
                    format: OutputFormat::M4a,
                    ..Default::default()
                },
            )
            .map(|(summary, diagnostics, _)| (summary, diagnostics))
            .unwrap();
            let expected_frames = (4_096u64 + 1_600).div_ceil(1024);
            assert_eq!(summary.properties.channels, u32::from(layout.channels));
            assert_eq!(summary.properties.sample_rate, sample_rate);
            assert_eq!(summary.encoded_frames, expected_frames);
            let bytes = fs::read(&output).unwrap();
            assert_eq!(summary.output_bytes, bytes.len() as u64);
            if layout.channels > 2 {
                assert_eq!(
                    diagnostics.warnings,
                    vec![AUDIO_ONLY_NOTICE.to_string()],
                    "{}",
                    layout.label
                );
                assert_eq!(diagnostics.mapped, 0);
                assert!(diagnostics.freeform.is_empty());
                assert!(diagnostics.unmapped.is_empty());
                assert_audio_only_m4a(
                    &bytes,
                    layout.channels,
                    sample_rate,
                    layout,
                    expected_frames,
                );
            } else {
                assert!(
                    !diagnostics
                        .warnings
                        .iter()
                        .any(|warning| warning == AUDIO_ONLY_NOTICE),
                    "{} must not emit the multichannel notice",
                    layout.label
                );
                let root = parse_mp4(&bytes);
                let moov = root.require("moov");
                let trak = moov.require("trak");
                let (got_channels, got_rate) = mp4a_channels(&bytes, &root);
                assert_eq!(got_channels, layout.channels);
                assert_eq!(got_rate, sample_rate);
                let asc = mp4_audio_specific_config(&bytes, moov.require("esds"));
                assert_eq!(asc, expected_asc(sample_rate, layout).to_vec());
                assert_eq!(
                    mp4_mdhd(&bytes, moov.require("mdhd")),
                    (sample_rate, expected_frames * 1024)
                );
                assert_eq!(
                    mp4_mvhd(&bytes, moov.require("mvhd")),
                    (sample_rate, 4_096),
                    "{} keeps trimmed source presentation duration",
                    layout.label
                );
                assert_eq!(
                    mp4_tkhd(&bytes, trak.require("tkhd")),
                    (1, 4_096),
                    "{} keeps trimmed track duration",
                    layout.label
                );
                assert!(trak.find("edts").is_some(), "{} keeps edts", layout.label);
                assert!(
                    !mp4_itunsmpb(&bytes, &root).is_empty(),
                    "{} keeps iTunSMPB",
                    layout.label
                );
            }
            assert!(temp_output_files(directory.path()).is_empty());
        }
    }
}

#[test]
fn adts_output_supports_configs_one_through_seven_and_rejects_61_before_output() {
    for layout in TEST_LAYOUTS {
        let directory = TempDir::new("mc-adts-matrix");
        let input = write_tone_wav(&directory.join("input.wav"), layout, 48_000, 4_096);
        let output = directory.join("out.aac");
        if layout.channels == 7 {
            let err = convert_file_with_options(
                &input,
                &output,
                &ConvertOptions {
                    format: OutputFormat::Adts,
                    ..Default::default()
                },
            )
            .unwrap_err();
            match &err {
                ConvertError::UnsupportedChannelsForFormat(7, OutputFormat::Adts) => {}
                other => panic!("unexpected error: {other:?}"),
            }
            assert_eq!(
                err.to_string(),
                "6.1 (7 channels, channel configuration 11) cannot be written as ADTS; \
                 use M4A output (--format m4a)"
            );
            assert!(!output.exists(), "6.1 ADTS must not create output");
            assert!(
                temp_output_files(directory.path()).is_empty(),
                "6.1 ADTS must fail before creating a temp output"
            );
        } else {
            let (summary, diagnostics) = convert_file_with_options(
                &input,
                &output,
                &ConvertOptions {
                    format: OutputFormat::Adts,
                    ..Default::default()
                },
            )
            .map(|(summary, diagnostics, _)| (summary, diagnostics))
            .unwrap();
            let frames = parse_adts(&fs::read(&output).unwrap());
            assert_eq!(frames.len() as u64, summary.encoded_frames);
            assert!(!frames.is_empty());
            for frame in &frames {
                assert_eq!(
                    frame.channel_configuration, layout.channel_config,
                    "{}",
                    layout.label
                );
                assert_eq!(frame.sample_rate_index, 3, "48 kHz index");
                assert_eq!(frame.profile, 1, "AAC-LC");
            }
            if layout.channels > 2 {
                assert_eq!(diagnostics.warnings, vec![AUDIO_ONLY_NOTICE.to_string()]);
                assert_eq!(diagnostics.mapped, 0);
                assert!(diagnostics.freeform.is_empty());
                assert!(diagnostics.unmapped.is_empty());
            } else {
                assert!(!diagnostics.warnings.iter().any(|w| w == AUDIO_ONLY_NOTICE));
            }
            assert!(temp_output_files(directory.path()).is_empty());
        }
    }
}

#[test]
fn format_aware_planning_preserves_public_api_and_reports_61_adts() {
    let workspace = TempDir::new("mc-planning");
    let input = workspace.join("in");
    let six_one = write_tone_wav(&input.join("a-61.wav"), TEST_LAYOUTS[6], 48_000, 4_096);
    let _five_one = write_tone_wav(&input.join("b-51.wav"), TEST_LAYOUTS[5], 48_000, 4_096);
    let seven_one = write_tone_wav(&input.join("c-71.wav"), TEST_LAYOUTS[7], 48_000, 4_096);

    assert_eq!(
        probe_planned_input(&six_one, ResampleMode::Auto),
        PlannedInput::Passthrough {
            sample_rate: 48_000
        },
        "format-agnostic helper keeps the GUI contract"
    );
    assert_eq!(
        probe_planned_input_for_format(&six_one, OutputFormat::M4a, ResampleMode::Auto),
        PlannedInput::Passthrough {
            sample_rate: 48_000
        }
    );
    let PlannedInput::Unsupported { category, message } =
        probe_planned_input_for_format(&six_one, OutputFormat::Adts, ResampleMode::Auto)
    else {
        panic!("6.1 + ADTS must be reported as unsupported");
    };
    assert_eq!(category, "UnsupportedChannelsForFormat");
    assert!(
        message.contains("use M4A output (--format m4a)"),
        "{message}"
    );
    assert_eq!(
        probe_planned_input_for_format(&seven_one, OutputFormat::Adts, ResampleMode::Auto),
        PlannedInput::Passthrough {
            sample_rate: 48_000
        }
    );

    let output = workspace.join("out-adts");
    let plan = plan_batch(&input, &output, OutputFormat::Adts, true).unwrap();
    let dry = execute_plan_with_options(
        &plan,
        OutputFormat::Adts,
        &BatchOptions {
            dry_run: true,
            jobs: 1,
            ..BatchOptions::default()
        },
    )
    .unwrap();
    assert!(!output.exists(), "dry run creates nothing");
    assert_eq!(dry.outcome.summary.converted, 2);
    assert_eq!(dry.outcome.summary.failed, 1);
    assert!(dry.outcome.results.iter().any(|result| {
        result.relative_input == Path::new("a-61.wav")
            && matches!(
                &result.outcome,
                BatchFileOutcome::Failed { category, message }
                    if *category == "UnsupportedChannelsForFormat"
                        && message.contains("use M4A output (--format m4a)")
            )
    }));

    let output_m4a = workspace.join("out-m4a-dry");
    let plan_m4a = plan_batch(&input, &output_m4a, OutputFormat::M4a, true).unwrap();
    let dry_m4a = execute_plan_with_options(
        &plan_m4a,
        OutputFormat::M4a,
        &BatchOptions {
            dry_run: true,
            jobs: 1,
            ..BatchOptions::default()
        },
    )
    .unwrap();
    assert_eq!(dry_m4a.outcome.summary.converted, 3);
    assert_eq!(dry_m4a.outcome.summary.failed, 0);

    // Real ADTS batch: 6.1 fails with the stable category and no output.
    let real = execute_plan_with_options(
        &plan,
        OutputFormat::Adts,
        &BatchOptions {
            jobs: 1,
            ..BatchOptions::default()
        },
    )
    .unwrap();
    assert_eq!(real.outcome.summary.converted, 2);
    assert_eq!(real.outcome.summary.failed, 1);
    assert!(!output.join("a-61.aac").exists());
    assert!(!output.join("a-61.m4a").exists());
    assert!(output.join("b-51.aac").is_file());
    assert!(output.join("c-71.aac").is_file());

    // CLI dry run and single-file error messaging.
    let cli_dry = run_cli(&[
        "--dry-run",
        "--format",
        "adts",
        input.to_str().unwrap(),
        workspace.join("cli-dry").to_str().unwrap(),
    ]);
    assert_eq!(cli_dry.status.code(), Some(1));
    let lines = stdout_lines(&cli_dry);
    assert!(
        lines
            .iter()
            .any(|line| line == "fail a-61.wav: UnsupportedChannelsForFormat"),
        "{lines:?}"
    );
    assert!(String::from_utf8_lossy(&cli_dry.stderr).contains("use M4A output (--format m4a)"));

    let cli_single = run_cli(&[
        "--format",
        "adts",
        six_one.to_str().unwrap(),
        workspace.join("single.aac").to_str().unwrap(),
    ]);
    assert_eq!(cli_single.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&cli_single.stderr);
    assert!(
        stderr.contains(
            "6.1 (7 channels, channel configuration 11) cannot be written as ADTS; \
                         use M4A output (--format m4a)"
        ),
        "{stderr}"
    );
    assert!(!workspace.join("single.aac").exists());
}

#[test]
fn single_file_multichannel_skips_tags_cover_loudness_and_gapless() {
    let workspace = TempDir::new("mc-audio-only");
    let input_dir = workspace.join("in");
    fs::create_dir_all(&input_dir).unwrap();
    // Multichannel WAV with RIFF INFO tags and a sibling cover.jpg.
    let layout = TEST_LAYOUTS[5]; // 5.1
    let samples = tone_pcm16(48_000, &layout_frequencies(layout), 12_000, 6_000.0);
    let wav = wav_pcm16_samples(layout.channels, 48_000, &samples);
    let wav = append_wav_list_info(
        wav,
        &[
            ("INAM", "Should Not Copy"),
            ("IART", "Hidden Artist"),
            ("IPRD", "Hidden Album"),
        ],
    );
    let input = input_dir.join("track.wav");
    fs::write(&input, wav).unwrap();
    fs::write(
        input_dir.join("cover.jpg"),
        [
            0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, b'J', b'F', b'I', b'F', 0x00, 0xFF, 0xD9,
        ],
    )
    .unwrap();
    let output_dir = workspace.join("out");
    fs::create_dir_all(&output_dir).unwrap();
    let output = output_dir.join("track.m4a");

    let (summary, diagnostics, reports) = convert_file_with_options(
        &input,
        &output,
        &ConvertOptions {
            format: OutputFormat::M4a,
            write_tags: true,
            cover_art: CoverArtMode::Both,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(summary.properties.channels, 6);
    assert_eq!(diagnostics.mapped, 0);
    assert!(diagnostics.freeform.is_empty());
    assert!(diagnostics.unmapped.is_empty());
    assert_eq!(diagnostics.warnings, vec![AUDIO_ONLY_NOTICE.to_string()]);
    assert!(reports.is_empty(), "no external cover reports: {reports:?}");
    assert!(!output_dir.join("cover.jpg").exists());
    assert!(!output_dir.join("cover.png").exists());
    let bytes = fs::read(&output).unwrap();
    assert_audio_only_m4a(&bytes, 6, 48_000, layout, summary.encoded_frames);
    for hidden in ["Should Not Copy", "Hidden Artist", "Hidden Album"] {
        assert!(
            !bytes
                .windows(hidden.len())
                .any(|window| window == hidden.as_bytes()),
            "source tag {hidden:?} must not be written"
        );
    }
    assert!(
        !String::from_utf8_lossy(&bytes).contains("analysis failed"),
        "no generic loudness analysis failure"
    );
    assert!(temp_output_files(&output_dir).is_empty());
}

#[test]
fn stereo_retains_loudness_tags_cover_and_gapless() {
    let directory = TempDir::new("mc-stereo-unchanged");
    let output = directory.join("loud.m4a");
    let (_, diagnostics) = convert_file_with_options(
        &fixture("loud-tagged-48k-16.flac"),
        &output,
        &ConvertOptions {
            format: OutputFormat::M4a,
            ..Default::default()
        },
    )
    .map(|(summary, diagnostics, _)| (summary, diagnostics))
    .unwrap();
    assert!(
        !diagnostics
            .warnings
            .iter()
            .any(|warning| warning == AUDIO_ONLY_NOTICE),
        "stereo never emits the audio-only notice: {:?}",
        diagnostics.warnings
    );
    assert!(diagnostics.mapped > 0);
    let bytes = fs::read(&output).unwrap();
    let root = parse_mp4(&bytes);
    let ilst = root.require("udta").require("meta").require("ilst");
    let freeforms = mp4_ilst_freeform(&bytes, ilst);
    assert!(freeforms
        .iter()
        .any(|(name, _)| name == "REPLAYGAIN_TRACK_GAIN"));
    assert!(freeforms.iter().any(|(name, _)| name == "iTunNORM"));
    assert!(
        mp4_ilst_cover(&bytes, ilst).is_some(),
        "stereo keeps cover art"
    );
    assert!(mp4_ilst_text(&bytes, ilst, b"\xa9nam").contains(&"Loud Title".to_string()));
    let trak = root.require("trak");
    assert!(trak.find("edts").is_some(), "stereo keeps edts");
    assert!(
        !mp4_itunsmpb(&bytes, &root).is_empty(),
        "stereo keeps iTunSMPB"
    );
}

#[test]
fn batch_mixed_album_skips_multichannel_prepass_and_keeps_stereo_behavior() {
    let workspace = TempDir::new("mc-mixed-album");
    let input = workspace.join("in");
    let album = input.join("album");
    fs::create_dir_all(&album).unwrap();
    // Stereo (measurable loudness + tags + cover) and multichannel member.
    fs::copy(
        fixture("loud-tagged-48k-16.flac"),
        album.join("z-stereo.flac"),
    )
    .unwrap();
    let layout = TEST_LAYOUTS[5];
    let samples = tone_pcm16(48_000, &layout_frequencies(layout), 12_000, 6_000.0);
    let wav = append_wav_list_info(
        wav_pcm16_samples(layout.channels, 48_000, &samples),
        &[("INAM", "Multichannel Title")],
    );
    fs::write(album.join("a-51.wav"), wav).unwrap();

    let output = workspace.join("out");
    let plan = plan_batch(&input, &output, OutputFormat::M4a, true).unwrap();
    let mut events = Vec::new();
    let execution = execute_plan_with_options_and_events(
        &plan,
        OutputFormat::M4a,
        &BatchOptions {
            jobs: 1,
            ..BatchOptions::default()
        },
        |event| events.push(event),
    )
    .unwrap();
    assert_eq!(execution.outcome.summary.converted, 2);
    assert_eq!(execution.outcome.summary.failed, 0);

    // Loudness prepass analyzed only the stereo member.
    let loudness_inputs: Vec<PathBuf> = events
        .iter()
        .filter_map(|event| match event {
            ProgressEvent::LoudnessFinished { relative_input, .. } => Some(relative_input.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(loudness_inputs, vec![PathBuf::from("album/z-stereo.flac")]);
    let (prepared, failed, skipped, loudness_completed, loudness_total) = events
        .iter()
        .find_map(|event| match event {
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
        })
        .expect("preparation finished event");
    assert_eq!(
        (
            prepared,
            failed,
            skipped,
            loudness_completed,
            loudness_total
        ),
        (1, 0, 1, 1, 1),
        "multichannel member is excluded from album loudness preparation"
    );

    let stereo_bytes = fs::read(output.join("album/z-stereo.m4a")).unwrap();
    let stereo_root = parse_mp4(&stereo_bytes);
    let stereo_ilst = stereo_root.require("udta").require("meta").require("ilst");
    assert!(mp4_ilst_cover(&stereo_bytes, stereo_ilst).is_some());
    let stereo_freeforms = mp4_ilst_freeform(&stereo_bytes, stereo_ilst);
    assert!(
        stereo_freeforms
            .iter()
            .any(|(name, _)| name == "REPLAYGAIN_TRACK_GAIN"),
        "stereo member keeps track loudness: {stereo_freeforms:?}"
    );
    assert!(
        stereo_freeforms
            .iter()
            .any(|(name, _)| name == "REPLAYGAIN_ALBUM_GAIN"),
        "stereo member keeps album loudness: {stereo_freeforms:?}"
    );
    let stereo_trak = stereo_root.require("trak");
    assert!(stereo_trak.find("edts").is_some());
    assert!(!mp4_itunsmpb(&stereo_bytes, &stereo_root).is_empty());

    let multi_bytes = fs::read(output.join("album/a-51.m4a")).unwrap();
    assert_audio_only_m4a(&multi_bytes, 6, 48_000, layout, 14);
    let multi_result = execution
        .outcome
        .results
        .iter()
        .find(|result| result.relative_input == Path::new("album/a-51.wav"))
        .unwrap();
    match &multi_result.outcome {
        BatchFileOutcome::Converted { tags, .. } => {
            assert_eq!(tags.warnings, vec![AUDIO_ONLY_NOTICE.to_string()]);
            assert_eq!(tags.mapped, 0);
            assert!(tags.freeform.is_empty());
            assert!(tags.unmapped.is_empty());
        }
        other => panic!("expected converted multichannel member, got {other:?}"),
    }
    assert!(temp_output_files(&output).is_empty());
}

#[test]
fn multichannel_only_album_skips_cover_extraction_and_embedded_reads() {
    let workspace = TempDir::new("mc-only-album");
    let input = workspace.join("in").join("album");
    fs::create_dir_all(&input).unwrap();
    fs::write(
        input.join("cover.jpg"),
        [
            0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, b'J', b'F', b'I', b'F', 0x00, 0xFF, 0xD9,
        ],
    )
    .unwrap();
    let layout = TEST_LAYOUTS[5];
    let samples = tone_pcm16(48_000, &layout_frequencies(layout), 8_000, 6_000.0);
    let wav = append_wav_list_info(
        wav_pcm16_samples(layout.channels, 48_000, &samples),
        &[("INAM", "Hidden Title"), ("IART", "Hidden Artist")],
    );
    fs::write(input.join("track.wav"), wav).unwrap();

    let output = workspace.join("out");
    let plan = plan_batch(&workspace.join("in"), &output, OutputFormat::M4a, true).unwrap();
    let execution = execute_plan_with_options(
        &plan,
        OutputFormat::M4a,
        &BatchOptions {
            jobs: 1,
            cover_art: CoverArtMode::Both,
            ..BatchOptions::default()
        },
    )
    .unwrap();
    assert_eq!(execution.outcome.summary.converted, 1);
    assert_eq!(execution.outcome.summary.failed, 0);
    assert!(execution.cover_art.is_empty(), "no external cover reports");
    assert!(output.join("album/track.m4a").is_file());
    assert!(!output.join("album/cover.jpg").exists());
    assert!(!output.join("album/cover.png").exists());
    let bytes = fs::read(output.join("album/track.m4a")).unwrap();
    assert_audio_only_m4a(&bytes, 6, 48_000, layout, 10);
    let root = parse_mp4(&bytes);
    let ilst = root.require("udta").require("meta").require("ilst");
    assert_eq!(
        mp4_ilst_children(&bytes, ilst).len(),
        1,
        "only ©too is present"
    );
    for hidden in ["Hidden Title", "Hidden Artist"] {
        assert!(
            !bytes
                .windows(hidden.len())
                .any(|window| window == hidden.as_bytes()),
            "{hidden} must not be embedded"
        );
    }
    assert!(temp_output_files(&output).is_empty());
}

#[test]
fn multichannel_resampling_width_dither_and_clipping() {
    // Hi-Res 5.1 and 7.1 resample under auto and stay audio-only.
    for layout in [TEST_LAYOUTS[5], TEST_LAYOUTS[7]] {
        let directory = TempDir::new("mc-resample");
        let frequencies = layout_frequencies(layout);
        let samples = tone_pcm16(96_000, &frequencies, 4_800, 6_000.0);
        let input = directory.join("hires.wav");
        fs::write(&input, wav_pcm16_samples(layout.channels, 96_000, &samples)).unwrap();
        let output = directory.join("out.m4a");
        let (summary, diagnostics) = convert_file_with_options(
            &input,
            &output,
            &ConvertOptions {
                format: OutputFormat::M4a,
                ..Default::default()
            },
        )
        .map(|(summary, diagnostics, _)| (summary, diagnostics))
        .unwrap();
        assert_eq!(summary.properties.sample_rate, 48_000);
        assert_eq!(summary.properties.channels, u32::from(layout.channels));
        assert_eq!(
            diagnostics.warnings,
            vec![
                "96000 Hz → 48000 Hz (resampled)".to_string(),
                AUDIO_ONLY_NOTICE.to_string(),
            ]
        );
        let bytes = fs::read(&output).unwrap();
        // 4800 source frames -> 2400 resampled frames -> 4 encoded frames.
        assert_audio_only_m4a(&bytes, layout.channels, 48_000, layout, 4);

        let err = convert_file_with_options(
            &input,
            &directory.join("off.aac"),
            &ConvertOptions {
                format: OutputFormat::Adts,
                resample: ResampleMode::Off,
                ..Default::default()
            },
        )
        .unwrap_err();
        assert!(
            matches!(err, ConvertError::UnsupportedSampleRate(96_000)),
            "{err:?}"
        );
    }

    // Width handling: 24-bit, 32-bit integer, and 32-bit float 5.1 inputs.
    let layout = TEST_LAYOUTS[5];
    let channels = layout.channels;
    let mono_frames = 2_048usize;
    let tone: Vec<f64> = (0..mono_frames)
        .map(|frame| (std::f64::consts::TAU * 440.0 * frame as f64 / 48_000.0).sin() * 0.35)
        .collect();
    let mut pcm24 = Vec::with_capacity(mono_frames * usize::from(channels));
    let mut pcm32 = Vec::with_capacity(mono_frames * usize::from(channels));
    let mut float32 = Vec::with_capacity(mono_frames * usize::from(channels));
    for frame in 0..mono_frames {
        for channel in 0..usize::from(channels) {
            let value = tone[frame] * (1.0 + channel as f64 * 0.01);
            pcm24.push((value * 8_388_607.0).round() as i32);
            pcm32.push((value * 2_147_483_647.0).round() as i32);
            float32.push(value as f32);
        }
    }
    // Inject an out-of-range float sample for the clipping notice.
    float32[0] = 1.5;

    for (label, wav) in [
        ("pcm24", wav_pcm24_samples(channels, 48_000, &pcm24)),
        ("pcm32", wav_pcm32_samples(channels, 48_000, &pcm32)),
        (
            "float32",
            wav_float32_samples(channels, 48_000, mono_frames, &float32),
        ),
    ] {
        let directory = TempDir::new(&format!("mc-width-{label}"));
        let input = directory.join("in.wav");
        fs::write(&input, wav).unwrap();

        let convert = |name: &str, dither: DitherMode| {
            let output = directory.join(name);
            let (_, diagnostics) = convert_file_with_options(
                &input,
                &output,
                &ConvertOptions {
                    format: OutputFormat::M4a,
                    dither,
                    ..Default::default()
                },
            )
            .map(|(summary, diagnostics, _)| (summary, diagnostics))
            .unwrap();
            (fs::read(&output).unwrap(), diagnostics)
        };

        let (first, diagnostics) = convert("tpdf1.m4a", DitherMode::Tpdf);
        let (second, _) = convert("tpdf2.m4a", DitherMode::Tpdf);
        let (truncated, _) = convert("none.m4a", DitherMode::None);
        assert_eq!(first, second, "{label}: TPDF must be deterministic");
        assert_ne!(
            first, truncated,
            "{label}: TPDF must differ from truncation"
        );
        let root = parse_mp4(&first);
        let ilst = root.require("udta").require("meta").require("ilst");
        assert_eq!(
            mp4_ilst_children(&first, ilst)
                .into_iter()
                .map(|(kind, _)| kind)
                .collect::<Vec<_>>(),
            vec![*b"\xa9too"]
        );

        let width = match label {
            "pcm24" => "24-bit",
            "pcm32" => "32-bit integer",
            _ => "32-bit float",
        };
        let precision = format!(
            "{width} → 16-bit (TPDF dither) before AAC encoding; low-order source \
             precision is replaced by deterministic dither noise"
        );
        assert_eq!(diagnostics.warnings.first().unwrap(), AUDIO_ONLY_NOTICE);
        assert!(
            diagnostics.warnings.contains(&precision),
            "{:?}",
            diagnostics.warnings
        );
        if label == "float32" {
            assert!(
                diagnostics
                    .warnings
                    .iter()
                    .any(|warning| warning.starts_with("input clipping: 1 sample(s)")),
                "{:?}",
                diagnostics.warnings
            );
        }
    }
}

#[test]
fn batch_parallel_skip_progress_and_cli_channel_labels() {
    let workspace = TempDir::new("mc-batch-parallel");
    let input = workspace.join("in");
    for layout in [
        TEST_LAYOUTS[2],
        TEST_LAYOUTS[5],
        TEST_LAYOUTS[6],
        TEST_LAYOUTS[7],
    ] {
        write_tone_wav(
            &input.join(format!("{}.wav", layout.label)),
            layout,
            48_000,
            4_096,
        );
    }
    let plan = plan_batch(&input, &workspace.join("seq"), OutputFormat::M4a, true).unwrap();
    let seq = execute_plan_with_options(
        &plan,
        OutputFormat::M4a,
        &BatchOptions {
            jobs: 1,
            ..BatchOptions::default()
        },
    )
    .unwrap();
    assert_eq!(seq.outcome.summary.converted, 4);
    let par_plan = plan_batch(&input, &workspace.join("par"), OutputFormat::M4a, true).unwrap();
    let mut events = Vec::new();
    let par = execute_plan_with_options_and_events(
        &par_plan,
        OutputFormat::M4a,
        &BatchOptions {
            jobs: 4,
            ..BatchOptions::default()
        },
        |event| events.push(event),
    )
    .unwrap();
    assert_eq!(par.outcome.summary.converted, 4);
    for layout in [
        TEST_LAYOUTS[2],
        TEST_LAYOUTS[5],
        TEST_LAYOUTS[6],
        TEST_LAYOUTS[7],
    ] {
        let name = format!("{}.m4a", layout.label);
        assert_eq!(
            fs::read(workspace.join("seq").join(&name)).unwrap(),
            fs::read(workspace.join("par").join(&name)).unwrap(),
            "{name}: sequential and parallel bytes must match"
        );
    }
    let converted_events: Vec<_> = events
        .iter()
        .filter_map(|event| match event {
            ProgressEvent::FileConverted { item, tags } => Some((item.clone(), tags.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(converted_events.len(), 4);
    for (_, tags) in &converted_events {
        assert_eq!(tags.warnings, vec![AUDIO_ONLY_NOTICE.to_string()]);
    }

    // Skip-existing rerun skips every multichannel member without warning.
    let skip_plan = plan_batch(&input, &workspace.join("par"), OutputFormat::M4a, true).unwrap();
    let skip = execute_plan_with_options(
        &skip_plan,
        OutputFormat::M4a,
        &BatchOptions {
            skip_existing: true,
            jobs: 4,
            ..BatchOptions::default()
        },
    )
    .unwrap();
    assert_eq!(skip.outcome.summary.converted, 0);
    assert_eq!(skip.outcome.summary.skipped, 4);
    assert_eq!(skip.outcome.summary.failed, 0);

    // CLI verbose batch reports layout labels for every channel count.
    let all_input = workspace.join("all");
    for layout in TEST_LAYOUTS {
        write_tone_wav(
            &all_input.join(format!("{}.wav", layout.label)),
            layout,
            48_000,
            4_096,
        );
    }
    let cli = run_cli(&[
        "--verbose",
        "--jobs",
        "1",
        all_input.to_str().unwrap(),
        workspace.join("cli-out").to_str().unwrap(),
    ]);
    assert_eq!(
        cli.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&cli.stderr)
    );
    let lines = stdout_lines(&cli);
    for layout in TEST_LAYOUTS {
        let prefix = format!("ok {}.wav -> {}.m4a ", layout.label, layout.label);
        let label = format!(", {}, 16-bit)", layout.label);
        assert!(
            lines
                .iter()
                .any(|line| line.starts_with(&prefix) && line.contains(&label)),
            "missing verbose line for {} in {lines:?}",
            layout.label
        );
    }
    let stderr = String::from_utf8_lossy(&cli.stderr);
    let notice_lines = stderr
        .lines()
        .filter(|line| line.contains(AUDIO_ONLY_NOTICE))
        .count();
    assert_eq!(notice_lines, 6, "six >2ch layouts warn once each: {stderr}");
}

#[test]
fn stdio_and_cli_multichannel_behavior() {
    let workspace = TempDir::new("mc-stdio");
    let layout = TEST_LAYOUTS[5];
    let samples = tone_pcm16(48_000, &layout_frequencies(layout), 4_096, 6_000.0);
    let wav = wav_pcm16_samples(layout.channels, 48_000, &samples);
    let input = workspace.join("in.wav");
    fs::write(&input, &wav).unwrap();

    // File conversion reference, default VBR-6 5.1 -> nominal 5 effective * 96000.
    let file_out = workspace.join("ref.m4a");
    let result = run_cli(&[input.to_str().unwrap(), file_out.to_str().unwrap()]);
    assert_eq!(
        result.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    let stdout = String::from_utf8_lossy(&result.stdout);
    assert!(stdout.contains("nominal 480000 bit/s"), "{stdout}");
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert!(stderr.contains(AUDIO_ONLY_NOTICE), "{stderr}");

    // stdin -> stdout M4A matches file output byte-for-byte; audio only on stdout.
    let mut child = Command::new(binary())
        .args(["-", "-o", "-", "--format", "m4a"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.as_mut().unwrap().write_all(&wav).unwrap();
    let piped = child.wait_with_output().unwrap();
    assert_eq!(piped.status.code(), Some(0));
    assert_eq!(piped.stdout, fs::read(&file_out).unwrap());
    let piped_stderr = String::from_utf8_lossy(&piped.stderr);
    assert!(piped_stderr.contains(AUDIO_ONLY_NOTICE), "{piped_stderr}");
    assert!(piped_stderr.contains("-> stdout"), "{piped_stderr}");
    let root = parse_mp4(&piped.stdout);
    let ilst = root.require("udta").require("meta").require("ilst");
    assert_eq!(mp4_ilst_children(&piped.stdout, ilst).len(), 1);

    // 6.1 + ADTS via stdin fails with the actionable message and empty stdout.
    let six_one = TEST_LAYOUTS[6];
    let wav61 = wav_pcm16_samples(
        six_one.channels,
        48_000,
        &tone_pcm16(48_000, &layout_frequencies(six_one), 4_096, 6_000.0),
    );
    let mut child = Command::new(binary())
        .args(["-", "-o", "-", "--format", "adts"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.as_mut().unwrap().write_all(&wav61).unwrap();
    let failed = child.wait_with_output().unwrap();
    assert_eq!(failed.status.code(), Some(1));
    assert!(failed.stdout.is_empty(), "no audio bytes on failure");
    let stderr = String::from_utf8_lossy(&failed.stderr);
    assert!(stderr.contains("use M4A output (--format m4a)"), "{stderr}");

    // 7.1 default VBR-6 summary nominal is 7 effective * 96000 = 672000 bit/s.
    let seven_one = TEST_LAYOUTS[7];
    let wav71 = wav_pcm16_samples(
        seven_one.channels,
        48_000,
        &tone_pcm16(48_000, &layout_frequencies(seven_one), 4_096, 6_000.0),
    );
    let input71 = workspace.join("seven.wav");
    fs::write(&input71, wav71).unwrap();
    let out71 = workspace.join("seven.m4a");
    let result = run_cli(&[input71.to_str().unwrap(), out71.to_str().unwrap()]);
    assert_eq!(result.status.code(), Some(0));
    let stdout = String::from_utf8_lossy(&result.stdout);
    assert!(stdout.contains("nominal 672000 bit/s"), "{stdout}");
    assert!(stdout.contains("20000 Hz bandwidth"), "{stdout}");
    assert_audio_only_m4a(&fs::read(&out71).unwrap(), 8, 48_000, seven_one, 6);
}

#[test]
fn multichannel_cli_cbr_range_and_encoder_validation() {
    let workspace = TempDir::new("mc-cbr");
    let layout = TEST_LAYOUTS[5]; // 5.1 effective 5, max 800 kbit/s
    let input = write_tone_wav(&workspace.join("five-one.wav"), layout, 48_000, 12_000);

    // 800 kbit/s is valid for 5.1 and accepted by the generic CLI range.
    let ok = workspace.join("ok.aac");
    let result = run_cli(&[
        "--format",
        "adts",
        "--bitrate",
        "800",
        input.to_str().unwrap(),
        ok.to_str().unwrap(),
    ]);
    assert_eq!(
        result.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    let stdout = String::from_utf8_lossy(&result.stdout);
    assert!(stdout.contains("CBR 800000 bit/s"), "{stdout}");

    // 801 passes the generic range but the encoder rejects it for 5.1.
    let out = workspace.join("too-high.aac");
    let result = run_cli(&[
        "--format",
        "adts",
        "--bitrate",
        "801",
        input.to_str().unwrap(),
        out.to_str().unwrap(),
    ]);
    assert_eq!(result.status.code(), Some(1), "{:?}", result.status);
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert!(
        stderr.contains("unsupported CBR bitrate 801000 bit/s for 6 channel(s)"),
        "{stderr}"
    );
    assert!(!out.exists());

    // 1121 is outside the generic CLI range: usage error exit 2.
    let result = run_cli(&[
        "--bitrate",
        "1121",
        input.to_str().unwrap(),
        workspace.join("usage.aac").to_str().unwrap(),
    ]);
    assert_eq!(result.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert!(stderr.contains("invalid --bitrate value"), "{stderr}");
    assert!(stderr.contains("7.1 112..=1120"), "{stderr}");

    // 7.1 at its maximum 1120 kbit/s is within both generic and per-file range.
    let seven = TEST_LAYOUTS[7];
    let input71 = write_tone_wav(&workspace.join("seven.wav"), seven, 48_000, 4_096);
    let out71 = workspace.join("seven-1120.aac");
    let result = run_cli(&[
        "--format",
        "adts",
        "--bitrate",
        "1120",
        input71.to_str().unwrap(),
        out71.to_str().unwrap(),
    ]);
    assert_eq!(
        result.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    let frames = parse_adts(&fs::read(&out71).unwrap());
    assert!(frames.iter().all(|frame| frame.channel_configuration == 7));
}

#[test]
fn help_documents_multichannel_support_and_audio_only_behavior() {
    let help = run_cli(&["--help"]);
    assert!(help.status.success());
    let text = String::from_utf8_lossy(&help.stdout);
    for needle in [
        "1-8",
        "3.0",
        "7.1",
        "6.1",
        "16..=1120",
        "multichannel 16..=160",
        "5.1 80..=800",
        "6.1 96..=960",
        "7.1 112..=1120",
        "UnsupportedChannelsForFormat",
        "multichannel audio-only: loudness/ReplayGain, metadata tags, cover art,",
        "Mono/stereo behavior and output bytes are unchanged.",
    ] {
        assert!(
            text.contains(needle),
            "help must document {needle:?}: {text}"
        );
    }
}

#[test]
fn noncanonical_wav_channel_mask_is_passed_through_by_channel_count() {
    // D5: the converter selects the layout by channel count and passes
    // decoded channels through unchanged; a noncanonical WAV channel mask
    // (quad 0x33 instead of canonical 4.0 0x107) is not rejected or remapped.
    let directory = TempDir::new("mc-mask-caveat");
    let layout = TEST_LAYOUTS[3];
    let samples16 = tone_pcm16(48_000, &layout_frequencies(layout), 2_048, 6_000.0);
    let samples24: Vec<i32> = samples16.iter().map(|&s| i32::from(s) << 8).collect();
    let canonical = wav_pcm24_samples(4, 48_000, &samples24);
    assert_eq!(
        u32::from_le_bytes(canonical[40..44].try_into().unwrap()),
        0x107,
        "canonical 4.0 WAVE_FORMAT_EXTENSIBLE mask"
    );
    let mut quad = canonical.clone();
    quad[40..44].copy_from_slice(&0x33u32.to_le_bytes());
    let canonical_path = directory.join("canonical.wav");
    let quad_path = directory.join("quad.wav");
    fs::write(&canonical_path, canonical).unwrap();
    fs::write(&quad_path, quad).unwrap();
    let canonical_out = directory.join("canonical.m4a");
    let quad_out = directory.join("quad.m4a");
    for (input, output) in [(&canonical_path, &canonical_out), (&quad_path, &quad_out)] {
        let (summary, diagnostics) = convert_file_with_options(
            input,
            output,
            &ConvertOptions {
                format: OutputFormat::M4a,
                dither: DitherMode::None,
                ..Default::default()
            },
        )
        .map(|(summary, diagnostics, _)| (summary, diagnostics))
        .unwrap();
        assert_eq!(summary.properties.channels, 4);
        assert_eq!(diagnostics.warnings.first().unwrap(), AUDIO_ONLY_NOTICE);
        assert!(diagnostics.warnings[1].contains("24-bit → 16-bit (truncation"));
    }
    assert_eq!(
        fs::read(&canonical_out).unwrap(),
        fs::read(&quad_out).unwrap(),
        "noncanonical WAV mask is passed through unchanged (no remap/validation)"
    );
}
