mod common;

use std::fs;
use std::sync::{Arc, Barrier};
use std::thread;

use aac_convert::{
    convert_file, convert_file_with_options, ConvertError, ConvertOptions, CoverArtMode,
    DitherMode, OutputFormat,
};
use common::{
    fixture, mp4_audio_specific_config, mp4_chunk_offsets, mp4_elst, mp4_itunsmpb, mp4_mdhd,
    mp4_mvhd, mp4_sample_sizes, mp4_stts, mp4_tkhd, parse_adts, parse_mp4,
    seed_unsupported_channels_wav, temp_output_files, TempDir,
};
use ferrite_aac::aac_enc::config::{PsyEngineKind, VbrMode};

fn assert_supported_summary(
    input: &str,
    output_name: &str,
    properties: (u32, u32, u32),
    sample_rate_index: u8,
    channel_configuration: u8,
    expected_frames: u64,
) {
    let directory = TempDir::new("supported");
    let output = directory.join(output_name);
    let summary = convert_file(&fixture(input), &output).unwrap();
    assert_eq!(
        (
            summary.properties.sample_rate,
            summary.properties.channels,
            summary.properties.bits_per_sample
        ),
        properties
    );
    assert_eq!(summary.encoded_frames, expected_frames);

    let bytes = fs::read(&output).unwrap();
    assert_eq!(summary.output_bytes, bytes.len() as u64);
    let frames = parse_adts(&bytes);
    assert_eq!(frames.len() as u64, summary.encoded_frames);
    assert_eq!(frames.last().unwrap().end, bytes.len());
    for frame in &frames {
        assert_eq!(frame.profile, 1, "AAC-LC profile");
        assert_eq!(frame.sample_rate_index, sample_rate_index);
        assert_eq!(frame.channel_configuration, channel_configuration);
        assert_eq!(frame.raw_blocks, 0);
    }
    assert!(temp_output_files(directory.path()).is_empty());
}

#[test]
fn converts_supported_stereo_48k_fixture() {
    assert_supported_summary(
        "stereo-48k-16.flac",
        "stereo.aac",
        (48_000, 2, 16),
        3,
        2,
        14,
    );
}

#[test]
fn converts_supported_mono_441k_fixture() {
    assert_supported_summary("mono-441k-16.flac", "mono.aac", (44_100, 1, 16), 4, 1, 5);
}

#[test]
fn accepts_24_bit_input_with_truncation_warning() {
    let directory = TempDir::new("accept-24");
    let output = directory.join("out.aac");
    let (summary, diagnostics) = convert_file_with_options(
        &fixture("stereo-48k-24.flac"),
        &output,
        &ConvertOptions {
            format: OutputFormat::Adts,
            write_tags: true,
            ..Default::default()
        },
    )
    .map(|(summary, diagnostics, _)| (summary, diagnostics))
    .unwrap();
    assert_eq!(summary.properties.bits_per_sample, 24);
    assert_eq!(summary.encoded_frames, 3);
    // Exactly one warning, up front: the precision notice, not tag noise
    // (ADTS carries no tags).
    assert_eq!(
        diagnostics.warnings,
        [
            "24-bit → 16-bit (TPDF dither) before AAC encoding; low-order source precision is \
             replaced by deterministic dither noise"
        ]
    );
    assert!(output.is_file());
    assert!(temp_output_files(directory.path()).is_empty());
}

#[test]
fn accepts_24_bit_m4a_with_warning_and_gapless() {
    let directory = TempDir::new("accept-24-m4a");
    let output = directory.join("out.m4a");
    let (summary, diagnostics) = convert_file_with_options(
        &fixture("stereo-48k-24.flac"),
        &output,
        &ConvertOptions {
            format: OutputFormat::M4a,
            write_tags: true,
            ..Default::default()
        },
    )
    .map(|(summary, diagnostics, _)| (summary, diagnostics))
    .unwrap();
    assert_eq!(summary.properties.bits_per_sample, 24);
    assert_eq!(summary.encoded_frames, 3);

    // The precision notice leads; absent optional tags are silent, leaving
    // only loudness warnings for the short fixture.
    assert_eq!(
        diagnostics.warnings[0],
        "24-bit → 16-bit (TPDF dither) before AAC encoding; low-order source precision is \
         replaced by deterministic dither noise"
    );
    assert!(
        !diagnostics.warnings.iter().any(|w| w.contains("missing")),
        "absence of optional tags must be silent: {:?}",
        diagnostics.warnings
    );

    let bytes = fs::read(&output).unwrap();
    let root = parse_mp4(&bytes);
    assert_eq!(&bytes[8..12], b"M4A ");
    assert_eq!(mp4_mdhd(&bytes, root.require("mdhd")), (48_000, 3 * 1024));
    assert!(temp_output_files(directory.path()).is_empty());
}

/// Convert one input to ADTS with an explicit 16-bit reduction policy, using
/// the deepest public entry point (the CLI's own call).
fn convert_adts_with_dither(input: &std::path::Path, output: &std::path::Path, dither: DitherMode) {
    convert_file_with_options(
        input,
        output,
        &ConvertOptions {
            format: OutputFormat::Adts,
            write_tags: true,
            cover_art: CoverArtMode::Embedded,
            vbr_mode: VbrMode::Vbr6,
            engine: PsyEngineKind::default(),
            dither: dither,
            ..Default::default()
        },
    )
    .unwrap();
}

fn dither_notice(width: &str, dither: DitherMode) -> String {
    match dither {
        DitherMode::Tpdf => format!(
            "{width} \u{2192} 16-bit (TPDF dither) before AAC encoding; low-order source \
             precision is replaced by deterministic dither noise"
        ),
        DitherMode::None => format!(
            "{width} \u{2192} 16-bit (truncation, no dither) before AAC encoding; low-order \
             source precision is discarded"
        ),
        _ => unreachable!("test helper only covers the two current modes"),
    }
}

#[test]
fn accepts_32_bit_int_and_float_wav_with_depth_specific_notice() {
    // PR #117 rejected both 32-bit fixtures; they now convert, and the notice
    // names the source width so integer and float input are distinguishable.
    for (name, width) in [
        ("int32-stereo-48k.wav", "32-bit integer"),
        ("float-stereo-48k.wav", "32-bit float"),
    ] {
        for format in [OutputFormat::Adts, OutputFormat::M4a] {
            let directory = TempDir::new("accept-32bit");
            let output = directory.join("out");
            let (summary, diagnostics) = convert_file_with_options(
                &fixture(name),
                &output,
                &ConvertOptions {
                    format: format,
                    write_tags: true,
                    ..Default::default()
                },
            )
            .map(|(summary, diagnostics, _)| (summary, diagnostics))
            .unwrap();
            assert_eq!(
                (
                    summary.properties.sample_rate,
                    summary.properties.channels,
                    summary.properties.bits_per_sample
                ),
                (48_000, 2, 32),
                "{name}"
            );
            assert_eq!(summary.encoded_frames, 14, "{name}");
            assert_eq!(
                diagnostics.warnings[0],
                dither_notice(width, DitherMode::Tpdf),
                "{name} {format}"
            );
            assert!(output.is_file(), "{name} {format}");
            assert!(temp_output_files(directory.path()).is_empty(), "{name}");
        }
    }
}

#[test]
fn wide_input_conversion_is_bit_identical_across_runs() {
    // Determinism is a contract, not an accident of scheduling: the fixed
    // per-track dither seed makes a repeated conversion byte-identical for
    // every container and every >16-bit source width.
    for name in [
        "stereo-48k-24.flac",
        "int32-stereo-48k.wav",
        "float-stereo-48k.wav",
    ] {
        for format in [OutputFormat::Adts, OutputFormat::M4a] {
            let directory = TempDir::new("deterministic-wide");
            let first = directory.join("first");
            let second = directory.join("second");
            convert_file_with_options(
                &fixture(name),
                &first,
                &ConvertOptions {
                    format: format,
                    ..Default::default()
                },
            )
            .map(|(summary, _, _)| summary)
            .unwrap();
            convert_file_with_options(
                &fixture(name),
                &second,
                &ConvertOptions {
                    format: format,
                    ..Default::default()
                },
            )
            .map(|(summary, _, _)| summary)
            .unwrap();
            assert_eq!(
                fs::read(&first).unwrap(),
                fs::read(&second).unwrap(),
                "{name} {format}: repeated conversions must be byte-identical"
            );
        }
    }
}

#[test]
fn dither_none_restores_truncation_and_16_bit_output_is_unchanged() {
    let directory = TempDir::new("dither-modes");
    let reference = directory.join("reference.aac");
    convert_file(&fixture("stereo-48k-16.flac"), &reference).unwrap();
    let reference_bytes = fs::read(&reference).unwrap();

    // The 32-bit fixtures carry the exact PCM of stereo-48k-16.flac, so the
    // legacy truncating reduction reproduces the 16-bit encode exactly, and
    // TPDF dithering moves off that grid.
    for (index, name) in ["int32-stereo-48k.wav", "float-stereo-48k.wav"]
        .into_iter()
        .enumerate()
    {
        let truncated = directory.join(&format!("truncated-{index}.aac"));
        let dithered = directory.join(&format!("dithered-{index}.aac"));
        convert_adts_with_dither(&fixture(name), &truncated, DitherMode::None);
        convert_adts_with_dither(&fixture(name), &dithered, DitherMode::Tpdf);
        assert_eq!(
            fs::read(&truncated).unwrap(),
            reference_bytes,
            "{name}: --dither none must reproduce the 16-bit source encode"
        );
        assert_ne!(
            fs::read(&dithered).unwrap(),
            reference_bytes,
            "{name}: TPDF dither must change the reduction"
        );
    }

    // 16-bit input is never dithered, so both policies agree exactly.
    let sixteen = directory.join("sixteen.aac");
    convert_adts_with_dither(&fixture("stereo-48k-16.flac"), &sixteen, DitherMode::None);
    assert_eq!(
        fs::read(&sixteen).unwrap(),
        reference_bytes,
        "16-bit output must not depend on --dither"
    );

    // The notice follows the active policy.
    let (_, diagnostics) = convert_file_with_options(
        &fixture("stereo-48k-24.flac"),
        &directory.join("notice.aac"),
        &ConvertOptions {
            format: OutputFormat::Adts,
            write_tags: true,
            ..Default::default()
        },
    )
    .map(|(summary, diagnostics, _)| (summary, diagnostics))
    .unwrap();
    assert_eq!(
        diagnostics.warnings,
        [dither_notice("24-bit", DitherMode::Tpdf)]
    );
    let (_, diagnostics, _) = {
        let output = directory.join("notice-none.aac");
        convert_file_with_options(
            &fixture("stereo-48k-24.flac"),
            &output,
            &ConvertOptions {
                format: OutputFormat::Adts,
                write_tags: true,
                cover_art: CoverArtMode::Embedded,
                vbr_mode: VbrMode::Vbr6,
                engine: PsyEngineKind::default(),
                dither: DitherMode::None,
                ..Default::default()
            },
        )
        .unwrap()
    };
    assert_eq!(
        diagnostics.warnings,
        [dither_notice("24-bit", DitherMode::None)]
    );
}

/// Minimal 48 kHz PCM WAV carrying `frames` frames of exact-zero samples.
fn zero_pcm_wav(channels: u16, bits: u16, frames: u32) -> Vec<u8> {
    let rate = 48_000u32;
    let block_align = u32::from(channels) * u32::from(bits / 8);
    let data_len = frames * block_align;
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36 + data_len).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16u32.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&channels.to_le_bytes());
    bytes.extend_from_slice(&rate.to_le_bytes());
    bytes.extend_from_slice(&(rate * block_align).to_le_bytes());
    bytes.extend_from_slice(&(block_align as u16).to_le_bytes());
    bytes.extend_from_slice(&bits.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data_len.to_le_bytes());
    bytes.resize(bytes.len() + data_len as usize, 0);
    bytes
}

#[test]
fn exact_zero_24_bit_input_encodes_identically_to_16_bit_and_no_dither() {
    for (channels, label) in [(1u16, "mono"), (2u16, "stereo")] {
        let directory = TempDir::new("zero-silence");
        let input_24 = directory.join(&format!("silence-24-{label}.wav"));
        let input_16 = directory.join(&format!("silence-16-{label}.wav"));
        fs::write(&input_24, zero_pcm_wav(channels, 24, 4_096)).unwrap();
        fs::write(&input_16, zero_pcm_wav(channels, 16, 4_096)).unwrap();

        let mut outputs = Vec::new();
        for (input, bits, dither) in [
            (&input_24, 24u32, DitherMode::Tpdf),
            (&input_24, 24, DitherMode::None),
            (&input_16, 16, DitherMode::Tpdf),
            (&input_16, 16, DitherMode::None),
        ] {
            let output = directory.join(&format!("out-{}.aac", outputs.len()));
            let (summary, _, _) = convert_file_with_options(
                input,
                &output,
                &ConvertOptions {
                    format: OutputFormat::Adts,
                    dither,
                    ..Default::default()
                },
            )
            .unwrap();
            assert_eq!(
                (
                    summary.properties.channels,
                    summary.properties.bits_per_sample
                ),
                (u32::from(channels), bits),
                "{label}"
            );
            outputs.push(fs::read(&output).unwrap());
        }
        for (index, output) in outputs.iter().enumerate().skip(1) {
            assert_eq!(
                output, &outputs[0],
                "{label}: output {index} must match default 24-bit exact-zero silence"
            );
        }
        assert!(temp_output_files(directory.path()).is_empty());
    }
}

/// Build a minimal AIFF-C file (`FORM/AIFC`) carrying `frames` stereo 48 kHz
/// frames of the same ramp, as 32-bit integer (`in32`) or 32-bit float
/// (`fl32`) samples. Both encodings describe identical PCM at 16-bit values, so
/// their reductions must agree exactly.
fn aifc_32_bit(frames: u32, float: bool) -> Vec<u8> {
    let samples: Vec<i32> = (0..frames as i32 * 2)
        .map(|index| ((index * 37) % 2000) - 1000)
        .collect();
    let mut payload = Vec::new();
    for sample in &samples {
        if float {
            let value = f32::from(*sample as i16) / 32_768.0;
            payload.extend_from_slice(&value.to_bits().to_be_bytes());
        } else {
            payload.extend_from_slice(&(sample << 16).to_be_bytes());
        }
    }

    let compression = if float { *b"fl32" } else { *b"in32" };
    let compression_name = if float {
        *b"\x04fl32\x00"
    } else {
        *b"\x04in32\x00"
    };
    let mut comm = Vec::new();
    comm.extend_from_slice(&2u16.to_be_bytes());
    comm.extend_from_slice(&frames.to_be_bytes());
    comm.extend_from_slice(&32u16.to_be_bytes());
    comm.extend_from_slice(&[0x40, 0x0e, 0xbb, 0x80, 0, 0, 0, 0, 0, 0]);
    comm.extend_from_slice(&compression);
    comm.extend_from_slice(&compression_name);

    let mut ssnd = vec![0u8; 8];
    ssnd.extend_from_slice(&payload);

    let mut body = Vec::new();
    body.extend_from_slice(b"AIFC");
    body.extend_from_slice(b"FVER");
    body.extend_from_slice(&4u32.to_be_bytes());
    body.extend_from_slice(&0xa280_5140u32.to_be_bytes());
    body.extend_from_slice(b"COMM");
    body.extend_from_slice(&(comm.len() as u32).to_be_bytes());
    body.extend_from_slice(&comm);
    body.extend_from_slice(b"SSND");
    body.extend_from_slice(&(ssnd.len() as u32).to_be_bytes());
    body.extend_from_slice(&ssnd);

    let mut file = Vec::new();
    file.extend_from_slice(b"FORM");
    file.extend_from_slice(&(body.len() as u32).to_be_bytes());
    file.extend_from_slice(&body);
    file
}

#[test]
fn accepts_32_bit_int_and_float_aiff() {
    // WAV and AIFF must both admit 32-bit integer and 32-bit float PCM; the
    // two AIFF encodings carry the same PCM, so with dithering off their
    // encodes are byte-identical.
    let directory = TempDir::new("aiff-32bit");
    let mut outputs = Vec::new();
    for (name, float, width) in [
        ("int32.aiff", false, "32-bit integer"),
        ("float.aiff", true, "32-bit float"),
    ] {
        let input = directory.join(name);
        fs::write(&input, aifc_32_bit(1_000, float)).unwrap();
        let output = directory.join(&format!("{name}.aac"));
        let (summary, diagnostics) = {
            let (summary, diagnostics, _) = convert_file_with_options(
                &input,
                &output,
                &ConvertOptions {
                    format: OutputFormat::Adts,
                    write_tags: true,
                    cover_art: CoverArtMode::Embedded,
                    vbr_mode: VbrMode::Vbr6,
                    engine: PsyEngineKind::default(),
                    dither: DitherMode::None,
                    ..Default::default()
                },
            )
            .unwrap();
            (summary, diagnostics)
        };
        assert_eq!(
            (
                summary.properties.sample_rate,
                summary.properties.channels,
                summary.properties.bits_per_sample
            ),
            (48_000, 2, 32),
            "{name}"
        );
        assert_eq!(
            diagnostics.warnings,
            [dither_notice(width, DitherMode::None)],
            "{name}"
        );
        outputs.push(fs::read(&output).unwrap());
    }
    assert_eq!(
        outputs[0], outputs[1],
        "32-bit integer and 32-bit float AIFF carrying the same PCM must encode identically"
    );
}

#[test]
fn rejects_8_bit_wav_with_unsupported_bit_depth() {
    // A canonical 8-bit unsigned PCM WAV (stereo 48 kHz). 8-bit input must be
    // refused at the bit-depth gate: it is neither admitted nor silently
    // reinterpreted as a supported width.
    let data_len = 200u32;
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36 + data_len).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16u32.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&2u16.to_le_bytes());
    bytes.extend_from_slice(&48_000u32.to_le_bytes());
    bytes.extend_from_slice(&96_000u32.to_le_bytes());
    bytes.extend_from_slice(&2u16.to_le_bytes());
    bytes.extend_from_slice(&8u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data_len.to_le_bytes());
    for index in 0..data_len {
        bytes.push(128 + (index % 8) as u8);
    }

    let directory = TempDir::new("reject-8bit");
    let input = directory.join("input.wav");
    fs::write(&input, &bytes).unwrap();
    let output = directory.join("out.aac");
    let err = convert_file(&input, &output).unwrap_err();
    assert!(
        matches!(err, ConvertError::UnsupportedBitDepth(8)),
        "{err:?}"
    );
    assert!(!output.exists());
    assert!(temp_output_files(directory.path()).is_empty());
}

#[test]
fn rejects_corrupt_24_bit_md5_without_publishing_output() {
    // Same STREAMINFO-first layout as the 16-bit MD5 fixtures: `fLaC` magic,
    // 4-byte header, MD5 at byte 26. Flipping one bit must fail verification.
    let directory = TempDir::new("md5-24");
    let input = directory.join("input.flac");
    let mut bytes = fs::read(fixture("stereo-48k-24.flac")).unwrap();
    assert_eq!(&bytes[0..4], b"fLaC");
    bytes[26] ^= 0xFF;
    fs::write(&input, &bytes).unwrap();

    let output = directory.join("out.aac");
    let err = convert_file(&input, &output).unwrap_err();
    assert!(matches!(err, ConvertError::DecodeFailed));
    assert!(!output.exists());
    assert!(
        temp_output_files(directory.path()).is_empty(),
        "temporary output was not cleaned up"
    );
}

#[test]
fn rejects_unsupported_sample_rate() {
    let directory = TempDir::new("reject-rate");
    let output = directory.join("out.aac");
    let err = convert_file(&fixture("mono-32k-16.flac"), &output).unwrap_err();
    assert!(matches!(err, ConvertError::UnsupportedSampleRate(32_000)));
    assert!(!output.exists());
}

#[test]
fn rejects_unsupported_channel_count() {
    let directory = TempDir::new("reject-channels");
    let input = seed_unsupported_channels_wav(directory.path(), "unsupported.wav");
    let output = directory.join("out.aac");
    let err = convert_file(&input, &output).unwrap_err();
    assert!(matches!(err, ConvertError::UnsupportedChannels(9)));
    assert!(!output.exists());
}

#[test]
fn rejects_input_output_collision() {
    let input = fixture("stereo-48k-16.flac");
    let err = convert_file(&input, &input).unwrap_err();
    assert!(matches!(err, ConvertError::SamePath(_)));
}

#[test]
fn rejects_existing_directory_output() {
    let directory = TempDir::new("existing-directory");
    let output = directory.join("out.aac");
    fs::create_dir(&output).unwrap();
    let err = convert_file(&fixture("stereo-48k-16.flac"), &output).unwrap_err();
    assert!(matches!(err, ConvertError::OutputExists(_)));
    assert!(output.is_dir());
    assert!(temp_output_files(directory.path()).is_empty());
}

#[cfg(unix)]
#[test]
fn rejects_symlink_to_input_as_collision() {
    use std::os::unix::fs::symlink;

    let directory = TempDir::new("symlink-input");
    let input = fixture("stereo-48k-16.flac");
    let output = directory.join("out.aac");
    symlink(&input, &output).unwrap();
    let err = convert_file(&input, &output).unwrap_err();
    assert!(matches!(err, ConvertError::SamePath(_)));
    assert!(fs::symlink_metadata(&output)
        .unwrap()
        .file_type()
        .is_symlink());
    assert!(temp_output_files(directory.path()).is_empty());
}

#[test]
fn protects_existing_output() {
    let directory = TempDir::new("existing");
    let output = directory.join("out.aac");
    fs::write(&output, b"sentinel").unwrap();

    let err = convert_file(&fixture("stereo-48k-16.flac"), &output).unwrap_err();
    assert!(matches!(err, ConvertError::OutputExists(_)));
    assert_eq!(fs::read(&output).unwrap(), b"sentinel");
    assert!(temp_output_files(directory.path()).is_empty());
}

#[test]
fn convert_error_display_preserves_underlying_causes() {
    use std::io;
    use std::path::PathBuf;

    let cause = || io::Error::new(io::ErrorKind::PermissionDenied, "simulated cause");
    for err in [
        ConvertError::InputOpen(PathBuf::from("in.flac"), cause()),
        ConvertError::OutputInspect(PathBuf::from("out.aac"), cause()),
        ConvertError::TempCreate(PathBuf::from("out.tmp"), cause()),
        ConvertError::TempWrite(PathBuf::from("out.tmp"), cause()),
        ConvertError::Finalize(PathBuf::from("out.aac"), cause()),
        ConvertError::Publish(PathBuf::from("out.aac"), cause()),
    ] {
        let text = err.to_string();
        assert!(text.contains("simulated cause"), "{text}");
    }
}

#[test]
fn rejects_missing_output_directory() {
    let directory = TempDir::new("missing-dir");
    let output = directory.join("missing").join("out.aac");
    let err = convert_file(&fixture("stereo-48k-16.flac"), &output).unwrap_err();
    assert!(matches!(err, ConvertError::OutputDirectoryMissing(_)));
    assert!(!output.exists());
}

#[test]
fn removes_temporary_file_after_truncated_input() {
    let directory = TempDir::new("truncated");
    let output = directory.join("out.aac");
    let err = convert_file(&fixture("truncated-stereo-48k-16.flac"), &output).unwrap_err();
    assert!(matches!(err, ConvertError::DecodeFailed));
    assert!(!output.exists());
    assert!(
        temp_output_files(directory.path()).is_empty(),
        "temporary output was not cleaned up"
    );
}

#[test]
fn rejects_md5_mismatch_without_publishing_output() {
    let directory = TempDir::new("md5-mismatch");
    let output = directory.join("out.aac");
    let err = convert_file(&fixture("md5-mismatch-stereo-48k-16.flac"), &output).unwrap_err();
    assert!(matches!(err, ConvertError::DecodeFailed));
    assert!(!output.exists());
    assert!(
        temp_output_files(directory.path()).is_empty(),
        "temporary output was not cleaned up"
    );
}

#[test]
fn accepts_valid_flac_with_absent_md5() {
    let directory = TempDir::new("no-md5");
    let no_md5_output = directory.join("no-md5.aac");
    let reference_output = directory.join("reference.aac");

    let summary = convert_file(&fixture("no-md5-stereo-48k-16.flac"), &no_md5_output).unwrap();
    assert_eq!(summary.properties.sample_rate, 48_000);
    assert_eq!(summary.properties.channels, 2);
    assert_eq!(summary.encoded_frames, 14);

    convert_file(&fixture("stereo-48k-16.flac"), &reference_output).unwrap();
    assert_eq!(
        fs::read(&no_md5_output).unwrap(),
        fs::read(&reference_output).unwrap(),
        "absent-MD5 input must not change the encoded audio"
    );
    assert!(temp_output_files(directory.path()).is_empty());
}

#[test]
fn rejects_non_flac_input() {
    let directory = TempDir::new("not-flac");
    let input = directory.join("input.flac");
    let output = directory.join("out.aac");
    fs::write(&input, b"not a flac stream").unwrap();
    let err = convert_file(&input, &output).unwrap_err();
    assert!(matches!(err, ConvertError::UnsupportedInput(_)));
    assert!(!output.exists());
}

#[test]
fn rejects_empty_input() {
    let directory = TempDir::new("empty");
    let input = directory.join("empty.flac");
    let output = directory.join("out.aac");
    fs::write(&input, b"").unwrap();
    let err = convert_file(&input, &output).unwrap_err();
    assert!(matches!(err, ConvertError::UnsupportedInput(_)));
    assert!(!output.exists());
    assert!(temp_output_files(directory.path()).is_empty());
}

#[test]
fn wav_aiff_and_alac_adts_payloads_are_byte_identical_to_flac() {
    // The WAV/AIFF fixtures carry the exact PCM of their FLAC twins, so
    // the encoded ADTS streams must match byte-for-byte (zero encoder
    // churn, bit-exact PCM decoding for 16-bit and truncated 24-bit).
    for (flac_name, other_name) in [
        ("stereo-48k-16.flac", "stereo-48k-16.wav"),
        ("stereo-48k-16.flac", "stereo-48k-16.aiff"),
        ("stereo-48k-24.flac", "stereo-48k-24.wav"),
        ("stereo-48k-24.flac", "stereo-48k-24.aiff"),
        ("mono-441k-16.flac", "mono-441k-16.wav"),
        ("mono-441k-16.flac", "mono-441k-16.aiff"),
        ("stereo-48k-16.flac", "stereo-48k-16.m4a"),
        ("stereo-48k-24.flac", "stereo-48k-24.m4a"),
        ("mono-441k-16.flac", "mono-441k-16.m4a"),
    ] {
        let directory = TempDir::new("pcm-equiv");
        let expected_out = directory.join("expected.aac");
        let actual_out = directory.join("actual.aac");
        convert_file(&fixture(flac_name), &expected_out).unwrap();
        convert_file(&fixture(other_name), &actual_out).unwrap();
        assert_eq!(
            fs::read(&actual_out).unwrap(),
            fs::read(&expected_out).unwrap(),
            "{other_name} ADTS must equal {flac_name} ADTS byte-for-byte"
        );
        assert!(temp_output_files(directory.path()).is_empty());
    }
}

#[test]
fn rejects_aac_m4a_input_as_unsupported() {
    // An AAC-in-M4A file (e.g. this tool's own output) must fail cleanly
    // instead of being decoded as if it were ALAC.
    let directory = TempDir::new("aac-input");
    let aac_m4a = directory.join("song.m4a");
    convert_file_with_options(
        &fixture("stereo-48k-16.flac"),
        &aac_m4a,
        &ConvertOptions {
            format: OutputFormat::M4a,
            ..Default::default()
        },
    )
    .map(|(summary, _, _)| summary)
    .unwrap();
    let output = directory.join("out.aac");
    let err = convert_file(&aac_m4a, &output).unwrap_err();
    assert!(
        matches!(err, aac_convert::ConvertError::UnsupportedInput(_)),
        "{err:?}"
    );
    assert!(!output.exists());
    assert!(temp_output_files(directory.path()).is_empty());
}

#[test]
fn alac_extension_input_converts_like_m4a() {
    // ALAC-in-MP4 content under a `.alac` name converts identically.
    let directory = TempDir::new("alac-ext");
    let input = directory.join("song.alac");
    fs::copy(fixture("stereo-48k-16.m4a"), &input).unwrap();
    let actual_out = directory.join("actual.aac");
    convert_file(&input, &actual_out).unwrap();
    let expected_out = directory.join("expected.aac");
    convert_file(&fixture("stereo-48k-16.flac"), &expected_out).unwrap();
    assert_eq!(
        fs::read(&actual_out).unwrap(),
        fs::read(&expected_out).unwrap(),
        ".alac-named ALAC must encode identically to the FLAC twin"
    );
}

fn assert_m4a_structure(
    input: &str,
    output_name: &str,
    properties: (u32, u32, u32),
    expected_frames: u64,
    expected_source_frames: u64,
    expected_asc: [u8; 2],
    expected_smpb: &str,
) {
    let directory = TempDir::new("m4a-supported");
    let output = directory.join(output_name);
    let summary = convert_file_with_options(
        &fixture(input),
        &output,
        &ConvertOptions {
            format: OutputFormat::M4a,
            ..Default::default()
        },
    )
    .map(|(summary, _, _)| summary)
    .unwrap();
    assert_eq!(
        (
            summary.properties.sample_rate,
            summary.properties.channels,
            summary.properties.bits_per_sample
        ),
        properties
    );
    assert_eq!(summary.encoded_frames, expected_frames);

    let bytes = fs::read(&output).unwrap();
    assert_eq!(summary.output_bytes, bytes.len() as u64);
    let root = parse_mp4(&bytes);
    assert_eq!(root.children.first().unwrap().kind, "ftyp");
    let moov = root.require("moov");

    let (timescale, duration) = mp4_mdhd(&bytes, moov.require("mdhd"));
    assert_eq!(timescale, properties.0);
    assert_eq!(duration, expected_frames * 1024);

    assert_eq!(
        mp4_stts(&bytes, moov.require("stts")),
        vec![(expected_frames as u32, 1024)]
    );

    let sizes = mp4_sample_sizes(&bytes, moov.require("stsz"));
    assert_eq!(sizes.len() as u64, expected_frames);
    let mdat = root.require("mdat");
    let payload_bytes: u64 = sizes.iter().map(|size| u64::from(*size)).sum();
    assert_eq!(
        payload_bytes,
        (mdat.end - mdat.payload_start()) as u64,
        "sample sizes must exactly cover the mdat payload"
    );

    let offset_box = moov
        .find("stco")
        .or_else(|| moov.find("co64"))
        .expect("chunk offset table");
    assert_eq!(
        mp4_chunk_offsets(&bytes, offset_box),
        vec![mdat.payload_start() as u64],
        "one chunk starting at the first sample payload"
    );

    let mp4a = moov.require("mp4a");
    let entry = &bytes[mp4a.payload_start()..];
    let channels = u16::from_be_bytes(entry[16..18].try_into().unwrap());
    let sample_size = u16::from_be_bytes(entry[18..20].try_into().unwrap());
    let sample_rate = u32::from_be_bytes(entry[24..28].try_into().unwrap()) >> 16;
    assert_eq!(u32::from(channels), properties.1);
    assert_eq!(sample_size, 16);
    assert_eq!(sample_rate, properties.0);

    let asc = mp4_audio_specific_config(&bytes, moov.require("esds"));
    assert_eq!(asc, expected_asc);

    // Default M4A carries iTunSMPB plus a standard edts/elst edit list with
    // the Apple-style brand. The movie timescale equals the media timescale
    // for this single-track file.
    assert_eq!(&bytes[8..12], b"M4A ");
    assert_eq!(
        &bytes[16..28],
        b"M4A mp42isom",
        "compatible brands mirror the Apple reference file"
    );
    let trak = moov.require("trak");
    assert_eq!(
        mp4_mvhd(&bytes, moov.require("mvhd")),
        (properties.0, expected_source_frames),
        "mvhd presentation duration is trimmed to the source"
    );
    assert_eq!(
        mp4_mdhd(&bytes, trak.require("mdhd")),
        (properties.0, expected_frames * 1024),
        "mdhd keeps the encoded media timeline"
    );
    assert_eq!(
        mp4_tkhd(&bytes, trak.require("tkhd")),
        (1, expected_source_frames),
        "tkhd presentation duration is trimmed to the source"
    );
    assert_eq!(
        mp4_elst(&bytes, trak.require("edts").require("elst")),
        vec![(expected_source_frames, 1600, 0x0001_0000)],
        "single edit entry trims the 1600-sample priming and tail padding"
    );
    assert_eq!(
        mp4_itunsmpb(&bytes, &root),
        expected_smpb,
        "iTunSMPB must carry (D, P, S) for this fixture"
    );

    assert!(
        temp_output_files(directory.path()).is_empty(),
        "temporary output was not cleaned up"
    );
}

#[test]
fn converts_supported_stereo_48k_fixture_to_m4a() {
    // S = 12000, N = 14, D = 1600, P = 736.
    assert_m4a_structure(
        "stereo-48k-16.flac",
        "stereo.m4a",
        (48_000, 2, 16),
        14,
        12_000,
        [0x11, 0x90],
        " 00000000 00000640 000002E0 0000000000002EE0 \
         00000000 00000000 00000000 00000000 \
         00000000 00000000 00000000 00000000",
    );
}

#[test]
fn converts_supported_mono_441k_fixture_to_m4a() {
    // S = 3000, N = 5, D = 1600, P = 520.
    assert_m4a_structure(
        "mono-441k-16.flac",
        "mono.m4a",
        (44_100, 1, 16),
        5,
        3000,
        [0x12, 0x08],
        " 00000000 00000640 00000208 0000000000000BB8 \
         00000000 00000000 00000000 00000000 \
         00000000 00000000 00000000 00000000",
    );
}

#[test]
fn m4a_payload_matches_adts_access_units() {
    let directory = TempDir::new("m4a-payload");
    let adts_output = directory.join("reference.aac");
    let m4a_output = directory.join("output.m4a");

    convert_file(&fixture("stereo-48k-16.flac"), &adts_output).unwrap();
    convert_file_with_options(
        &fixture("stereo-48k-16.flac"),
        &m4a_output,
        &ConvertOptions {
            format: OutputFormat::M4a,
            ..Default::default()
        },
    )
    .map(|(summary, _, _)| summary)
    .unwrap();

    let adts_bytes = fs::read(&adts_output).unwrap();
    let frames = parse_adts(&adts_bytes);
    assert_eq!(frames.len(), 14);
    let mut expected_payload = Vec::new();
    for frame in &frames {
        expected_payload.extend_from_slice(&adts_bytes[frame.start + 7..frame.end]);
    }

    let m4a_bytes = fs::read(&m4a_output).unwrap();
    let root = parse_mp4(&m4a_bytes);
    let mdat = root.require("mdat");
    assert_eq!(
        &m4a_bytes[mdat.payload_start()..mdat.end],
        expected_payload.as_slice(),
        "M4A mdat must contain exactly the ADTS access units, with no missing final frame"
    );
}

#[test]
fn m4a_rejects_truncated_input_without_publishing() {
    let directory = TempDir::new("m4a-truncated");
    let output = directory.join("out.m4a");
    let err = convert_file_with_options(
        &fixture("truncated-stereo-48k-16.flac"),
        &output,
        &ConvertOptions {
            format: OutputFormat::M4a,
            ..Default::default()
        },
    )
    .map(|(summary, _, _)| summary)
    .unwrap_err();
    assert!(matches!(err, ConvertError::DecodeFailed));
    assert!(!output.exists());
    assert!(temp_output_files(directory.path()).is_empty());
}

#[test]
fn m4a_rejects_md5_mismatch_without_publishing() {
    let directory = TempDir::new("m4a-md5-mismatch");
    let output = directory.join("out.m4a");
    let err = convert_file_with_options(
        &fixture("md5-mismatch-stereo-48k-16.flac"),
        &output,
        &ConvertOptions {
            format: OutputFormat::M4a,
            ..Default::default()
        },
    )
    .map(|(summary, _, _)| summary)
    .unwrap_err();
    assert!(matches!(err, ConvertError::DecodeFailed));
    assert!(!output.exists());
    assert!(temp_output_files(directory.path()).is_empty());
}

#[test]
fn m4a_accepts_absent_md5() {
    let directory = TempDir::new("m4a-no-md5");
    let output = directory.join("out.m4a");
    let summary = convert_file_with_options(
        &fixture("no-md5-stereo-48k-16.flac"),
        &output,
        &ConvertOptions {
            format: OutputFormat::M4a,
            ..Default::default()
        },
    )
    .map(|(summary, _, _)| summary)
    .unwrap();
    assert_eq!(summary.encoded_frames, 14);
    parse_mp4(&fs::read(&output).unwrap());
    assert!(temp_output_files(directory.path()).is_empty());
}

#[test]
fn m4a_rejects_existing_output_without_touching_it() {
    let directory = TempDir::new("m4a-existing");
    let output = directory.join("out.m4a");
    fs::write(&output, b"existing").unwrap();
    let err = convert_file_with_options(
        &fixture("stereo-48k-16.flac"),
        &output,
        &ConvertOptions {
            format: OutputFormat::M4a,
            ..Default::default()
        },
    )
    .map(|(summary, _, _)| summary)
    .unwrap_err();
    assert!(matches!(err, ConvertError::OutputExists(_)));
    assert_eq!(fs::read(&output).unwrap(), b"existing");
    assert!(temp_output_files(directory.path()).is_empty());
}

#[test]
fn concurrent_m4a_publication_never_replaces_the_winner() {
    let directory = TempDir::new("m4a-race");
    let output = directory.join("out.m4a");
    let barrier = Arc::new(Barrier::new(3));
    let mut handles = Vec::new();
    for _ in 0..2 {
        let input = fixture("stereo-48k-16.flac");
        let output = output.clone();
        let barrier = Arc::clone(&barrier);
        handles.push(thread::spawn(move || {
            barrier.wait();
            convert_file_with_options(
                &input,
                &output,
                &ConvertOptions {
                    format: OutputFormat::M4a,
                    ..Default::default()
                },
            )
            .map(|(summary, _, _)| summary)
        }));
    }
    barrier.wait();

    let results: Vec<_> = handles
        .into_iter()
        .map(|handle| handle.join().unwrap())
        .collect();
    assert_eq!(
        results.iter().filter(|result| result.is_ok()).count(),
        1,
        "exactly one publication must win: {results:?}"
    );
    assert!(
        results
            .iter()
            .any(|result| matches!(result, Err(ConvertError::OutputExists(_)))),
        "the loser must be rejected as an existing output: {results:?}"
    );

    let bytes = fs::read(&output).unwrap();
    parse_mp4(&bytes);
    assert!(temp_output_files(directory.path()).is_empty());
}

/// Default M4A output carries `iTunSMPB` plus a standard `edts`/`elst` edit
/// list with the Apple-style brand, whatever the fixture.
#[test]
fn m4a_default_output_carries_smpb_and_edit_list() {
    for (input, output_name, sample_rate, source_frames, expected_frames, expected_smpb) in [
        (
            "stereo-48k-16.flac",
            "stereo.m4a",
            48_000u32,
            12_000u64,
            14u64,
            " 00000000 00000640 000002E0 0000000000002EE0 \
             00000000 00000000 00000000 00000000 \
             00000000 00000000 00000000 00000000",
        ),
        (
            "mono-441k-16.flac",
            "mono.m4a",
            44_100,
            3_000,
            5,
            " 00000000 00000640 00000208 0000000000000BB8 \
             00000000 00000000 00000000 00000000 \
             00000000 00000000 00000000 00000000",
        ),
    ] {
        let directory = TempDir::new("m4a-default-gapless");
        let output = directory.join(output_name);
        convert_file_with_options(
            &fixture(input),
            &output,
            &ConvertOptions {
                format: OutputFormat::M4a,
                ..Default::default()
            },
        )
        .map(|(summary, _, _)| summary)
        .unwrap();
        let bytes = fs::read(&output).unwrap();
        let root = parse_mp4(&bytes);
        let moov = root.require("moov");
        let trak = moov.require("trak");
        assert_eq!(&bytes[8..12], b"M4A ");
        assert_eq!(
            mp4_mvhd(&bytes, moov.require("mvhd")),
            (sample_rate, source_frames),
            "{input}: mvhd presentation duration"
        );
        assert_eq!(
            mp4_mdhd(&bytes, trak.require("mdhd")),
            (sample_rate, expected_frames * 1024),
            "{input}: mdhd encoded media duration"
        );
        assert_eq!(
            mp4_tkhd(&bytes, trak.require("tkhd")),
            (1, source_frames),
            "{input}: tkhd presentation duration"
        );
        assert_eq!(
            mp4_elst(&bytes, trak.require("edts").require("elst")),
            vec![(source_frames, 1600, 0x0001_0000)],
            "{input}: edit list trims delay and padding"
        );
        assert_eq!(mp4_itunsmpb(&bytes, &root), expected_smpb);
        assert!(temp_output_files(directory.path()).is_empty());
    }
}

/// Two-frame streams (`S <= 448` with `D = 1600`, `L = 1024`) omit the
/// `edts`/`elst` edit list because FFmpeg 9.0.2 decodes such edit lists as
/// empty. They rely on `iTunSMPB` only; `mvhd`/`tkhd` still report the
/// trimmed source presentation duration while `mdhd` keeps `N * 1024`.
#[test]
fn m4a_two_frame_stream_omits_edit_list_and_relies_on_smpb() {
    let directory = TempDir::new("m4a-two-frame");
    let output = directory.join("boundary.m4a");
    let summary = convert_file_with_options(
        &fixture("boundary-48k-24.flac"),
        &output,
        &ConvertOptions {
            format: OutputFormat::M4a,
            write_tags: false,
            ..Default::default()
        },
    )
    .map(|(summary, _, _)| summary)
    .unwrap();
    assert_eq!(summary.encoded_frames, 2);
    let bytes = fs::read(&output).unwrap();
    let root = parse_mp4(&bytes);
    let moov = root.require("moov");
    let trak = moov.require("trak");
    assert_eq!(mp4_mvhd(&bytes, moov.require("mvhd")), (48_000, 72));
    assert_eq!(mp4_mdhd(&bytes, trak.require("mdhd")), (48_000, 2 * 1024));
    assert_eq!(mp4_tkhd(&bytes, trak.require("tkhd")), (1, 72));
    assert!(
        trak.find("edts").is_none(),
        "two-frame stream must omit the edit list for FFmpeg compatibility"
    );
    assert_eq!(
        mp4_itunsmpb(&bytes, &root),
        " 00000000 00000640 00000178 0000000000000048 \
         00000000 00000000 00000000 00000000 \
         00000000 00000000 00000000 00000000"
    );
    assert!(temp_output_files(directory.path()).is_empty());
}
