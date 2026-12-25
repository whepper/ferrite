//! Optional Hi-Res resampling (`--resample`) acceptance tests.
//!
//! Covers the v0.9.0 PR 3 checklist: `off` keeps rejecting Hi-Res input,
//! `auto` maps 96 kHz to 48 kHz and 88.2 kHz to 44.1 kHz, the fixed rates
//! convert in both directions, the resampled timeline reaches the encoder, the
//! M4A timescale, and the gapless `iTunSMPB` source-frame count, and the
//! zero-touch invariant holds byte for byte on 44.1/48 kHz sources.
//!
//! Two things are asserted where they can be observed honestly:
//!
//! - **Tone preservation** is asserted on the resampled PCM in the
//!   `src/resample.rs` unit tests (zero-crossing cycle counts and peak per
//!   channel). This suite never decodes AAC payloads: the repository's decoder
//!   round-trip tests need `ffmpeg`, which is deliberately not a build or test
//!   dependency here.
//! - **Zero-touch invariance** is asserted against SHA-256 goldens recorded
//!   from the pre-resampling converter (`origin/main`, the 0.8.0 encoder), so
//!   the check is against the historical bytes and not merely against
//!   `--resample off` and `--resample auto` agreeing with each other.

mod common;

use std::fs;
use std::path::Path;

use aac_convert::batch::{execute_plan_with_options, plan_batch, BatchFileOutcome, BatchOptions};
use aac_convert::{
    convert_file_with_options, ConvertError, ConvertOptions, CoverArtMode, DitherMode,
    OutputFormat, ResampleMode,
};
use common::{
    fixture, mp4_elst, mp4_itunsmpb, mp4_mdhd, mp4_mvhd, mp4_stts, parse_adts, parse_mp4,
    sha256_hex, TempDir,
};
use ferrite_aac::aac_enc::config::{PsyEngineKind, VbrMode};

/// Options matching the historical CLI default, with the resampling policy
/// under test.
fn options(format: OutputFormat, resample: ResampleMode) -> ConvertOptions {
    ConvertOptions {
        format,
        write_tags: true,
        cover_art: CoverArtMode::Embedded,
        vbr_mode: VbrMode::Vbr6,
        target_bitrate_bps: None,
        engine: PsyEngineKind::default(),
        dither: DitherMode::Tpdf,
        resample,
    }
}

/// Resampled frame count the container must describe:
/// `round(frames * target / source)`.
fn expected_frames(frames: u64, source: u64, target: u64) -> u64 {
    ((u128::from(frames) * u128::from(target) + u128::from(source) / 2) / u128::from(source)) as u64
}

/// Convert one fixture and return the summary fields the tests care about.
fn convert(
    directory: &TempDir,
    output_name: &str,
    input: &str,
    options: &ConvertOptions,
) -> (u64, u64, u32, Vec<String>) {
    let output = directory.join(output_name);
    let (summary, diagnostics, covers) =
        convert_file_with_options(&fixture(input), &output, options).unwrap();
    assert!(covers.is_empty(), "no external cover art is expected");
    (
        summary.encoded_frames,
        summary.output_bytes,
        summary.properties.sample_rate,
        diagnostics.warnings,
    )
}

/// The `iTunSMPB` source-sample field of an M4A output.
fn smpb_source_samples(bytes: &[u8]) -> u64 {
    let value = mp4_itunsmpb(bytes, &parse_mp4(bytes));
    let fields: Vec<&str> = value.split_whitespace().collect();
    assert_eq!(fields.len(), 12, "iTunSMPB layout: {value}");
    u64::from_str_radix(fields[3], 16).expect("source sample count is hexadecimal")
}

/// Total encoded frames described by the `stts` table.
fn stts_frames(bytes: &[u8]) -> u64 {
    let root = parse_mp4(bytes);
    let stts = root.require("stts");
    u64::from(
        mp4_stts(bytes, stts)
            .iter()
            .map(|(count, _)| count)
            .sum::<u32>(),
    )
}

#[test]
fn off_rejects_hires_input_with_unsupported_sample_rate() {
    for (input, rate) in [
        ("hires-stereo-96k-24.wav", 96_000u32),
        ("hires-stereo-882k-24.wav", 88_200),
        ("hires-mono-882k-24.wav", 88_200),
    ] {
        for format in [OutputFormat::Adts, OutputFormat::M4a] {
            let directory = TempDir::new("resample-off");
            let output = directory.join("out.m4a");
            let error = convert_file_with_options(
                &fixture(input),
                &output,
                &options(format, ResampleMode::Off),
            )
            .expect_err("Hi-Res input must be rejected with --resample off");
            match error {
                ConvertError::UnsupportedSampleRate(reported) => {
                    assert_eq!(reported, rate, "{input}")
                }
                other => panic!("{input}: unexpected error {other}"),
            }
            assert!(
                !output.exists(),
                "{input}: a rejected conversion must not publish output"
            );
            assert!(
                common::temp_output_files(directory.path()).is_empty(),
                "{input}: a rejected conversion must not leave a temporary file"
            );
        }
    }
}

#[test]
fn auto_maps_96k_stereo_to_48k_for_adts_and_m4a() {
    let input = "hires-stereo-96k-24.wav";
    let resampled = expected_frames(12_000, 96_000, 48_000);
    assert_eq!(resampled, 6_000);

    let directory = TempDir::new("resample-auto-96k");
    let (frames, bytes, rate, warnings) = convert(
        &directory,
        "out.aac",
        input,
        &options(OutputFormat::Adts, ResampleMode::Auto),
    );
    assert_eq!(rate, 48_000);
    assert_eq!(
        warnings.first().map(String::as_str),
        Some("96000 Hz \u{2192} 48000 Hz (resampled)"),
        "the resample notice must lead the per-file diagnostics"
    );
    let adts = fs::read(directory.join("out.aac")).unwrap();
    assert_eq!(bytes, adts.len() as u64);
    let parsed = parse_adts(&adts);
    assert_eq!(parsed.len() as u64, frames);
    assert_eq!(frames, 8, "6000 resampled frames at VBR-6");
    for frame in &parsed {
        assert_eq!(frame.sample_rate_index, 3, "ADTS must declare 48 kHz");
        assert_eq!(frame.channel_configuration, 2, "stereo");
    }

    let (frames, bytes, rate, warnings) = convert(
        &directory,
        "out.m4a",
        input,
        &options(OutputFormat::M4a, ResampleMode::Auto),
    );
    assert_eq!(rate, 48_000);
    assert_eq!(
        warnings.first().map(String::as_str),
        Some("96000 Hz \u{2192} 48000 Hz (resampled)")
    );
    let m4a = fs::read(directory.join("out.m4a")).unwrap();
    assert_eq!(bytes, m4a.len() as u64);
    let root = parse_mp4(&m4a);
    let (timescale, _) = mp4_mdhd(&m4a, root.require("mdhd"));
    assert_eq!(timescale, 48_000, "the media timescale is the target rate");
    assert_eq!(stts_frames(&m4a), frames);
    assert_eq!(
        smpb_source_samples(&m4a),
        resampled,
        "iTunSMPB must describe the exact resampled frame count"
    );
    assert_eq!(mp4_mvhd(&m4a, root.require("mvhd")), (48_000, resampled));
    assert_eq!(
        mp4_elst(&m4a, root.require("edts").require("elst")),
        vec![(resampled, 1600, 0x0001_0000)],
        "edit list must describe the exact resampled frame count"
    );
}

#[test]
fn auto_maps_882k_to_441k_mono_and_stereo() {
    for (input, resampled, frames, channel_configuration) in [
        ("hires-stereo-882k-24.wav", 4_410u64, 6u64, 2u8),
        ("hires-mono-882k-24.wav", 4_410, 6, 1),
    ] {
        assert_eq!(resampled, expected_frames(8_820, 88_200, 44_100));
        let directory = TempDir::new("resample-auto-882k");

        let (encoded, _, rate, warnings) = convert(
            &directory,
            "out.aac",
            input,
            &options(OutputFormat::Adts, ResampleMode::Auto),
        );
        assert_eq!(rate, 44_100);
        assert!(warnings[0].starts_with("88200 Hz \u{2192} 44100 Hz (resampled)"));
        let adts = fs::read(directory.join("out.aac")).unwrap();
        let parsed = parse_adts(&adts);
        assert_eq!(parsed.len() as u64, encoded);
        assert_eq!(encoded, frames);
        for frame in &parsed {
            assert_eq!(frame.sample_rate_index, 4, "ADTS must declare 44.1 kHz");
            assert_eq!(frame.channel_configuration, channel_configuration);
        }

        let (encoded, _, rate, warnings) = convert(
            &directory,
            "out.m4a",
            input,
            &options(OutputFormat::M4a, ResampleMode::Auto),
        );
        assert_eq!(rate, 44_100);
        assert!(warnings[0].starts_with("88200 Hz \u{2192} 44100 Hz (resampled)"));
        let m4a = fs::read(directory.join("out.m4a")).unwrap();
        let root = parse_mp4(&m4a);
        let (timescale, _) = mp4_mdhd(&m4a, root.require("mdhd"));
        assert_eq!(timescale, 44_100);
        assert_eq!(stts_frames(&m4a), encoded);
        assert_eq!(smpb_source_samples(&m4a), resampled);
        assert_eq!(mp4_mvhd(&m4a, root.require("mvhd")), (44_100, resampled));
        assert_eq!(
            mp4_elst(&m4a, root.require("edts").require("elst")),
            vec![(resampled, 1600, 0x0001_0000)]
        );
    }
}

#[test]
fn fixed_rates_convert_in_both_directions() {
    struct Case {
        input: &'static str,
        source: u64,
        target: u64,
        frames_in: u64,
    }
    let cases = [
        // 48 kHz stereo down to 44.1 kHz.
        Case {
            input: "stereo-48k-16.flac",
            source: 48_000,
            target: 44_100,
            frames_in: 12_000,
        },
        // 44.1 kHz mono up to 48 kHz.
        Case {
            input: "mono-441k-16.flac",
            source: 44_100,
            target: 48_000,
            frames_in: 3_000,
        },
        // Hi-Res down to the chosen rate: 96 kHz stereo to 44.1 kHz.
        Case {
            input: "hires-stereo-96k-24.wav",
            source: 96_000,
            target: 44_100,
            frames_in: 12_000,
        },
        // Hi-Res down to 48 kHz through an explicit fixed rate.
        Case {
            input: "hires-stereo-882k-24.wav",
            source: 88_200,
            target: 48_000,
            frames_in: 8_820,
        },
    ];
    for case in cases {
        let resampled = expected_frames(case.frames_in, case.source, case.target);
        let directory = TempDir::new("resample-fixed");
        let (encoded, _, rate, warnings) = convert(
            &directory,
            "out.m4a",
            case.input,
            &options(OutputFormat::M4a, ResampleMode::Fixed(case.target as u32)),
        );
        assert_eq!(rate, case.target as u32, "{}", case.input);
        let expected_notice = format!("{} Hz \u{2192} {} Hz (resampled)", case.source, case.target);
        assert_eq!(
            warnings.first().map(String::as_str),
            Some(expected_notice.as_str()),
            "{}",
            case.input
        );
        let m4a = fs::read(directory.join("out.m4a")).unwrap();
        let root = parse_mp4(&m4a);
        let (timescale, _) = mp4_mdhd(&m4a, root.require("mdhd"));
        assert_eq!(timescale, case.target as u32, "{}", case.input);
        assert_eq!(stts_frames(&m4a), encoded, "{}", case.input);
        assert_eq!(
            smpb_source_samples(&m4a),
            resampled,
            "{}: exact resampled frame count",
            case.input
        );
        assert_eq!(
            mp4_mvhd(&m4a, root.require("mvhd")),
            (case.target as u32, resampled),
            "{}: mvhd presentation duration",
            case.input
        );
        assert_eq!(
            mp4_elst(&m4a, root.require("edts").require("elst")),
            vec![(resampled, 1600, 0x0001_0000)],
            "{}: edit list presentation duration",
            case.input
        );
    }
}

#[test]
fn fixed_rate_matching_the_source_never_resamples() {
    // `--resample 48000` on a 48 kHz or `--resample 44100` on a 44.1 kHz source
    // must stay on the passthrough path: no notice, and byte-identical output
    // to the default conversion.
    for (input, rate, source_rate) in [
        ("stereo-48k-16.flac", ResampleMode::Fixed(48_000), 48_000u32),
        ("mono-441k-16.flac", ResampleMode::Fixed(44_100), 44_100),
    ] {
        let directory = TempDir::new("resample-noop");
        let (_, _, sample_rate, warnings) = convert(
            &directory,
            "out.m4a",
            input,
            &options(OutputFormat::M4a, rate),
        );
        assert_eq!(sample_rate, source_rate, "{input}");
        assert!(
            !warnings
                .iter()
                .any(|warning| warning.contains("(resampled)")),
            "{input}: a matching rate must not report resampling: {warnings:?}"
        );
        assert_eq!(
            sha256_hex(&fs::read(directory.join("out.m4a")).unwrap()),
            golden_m4a(input),
            "{input}: a matching rate must be byte-identical to origin/main"
        );
    }
}

#[test]
fn zero_touch_goldens_match_origin_main() {
    // Every 44.1/48 kHz source must produce exactly the bytes the
    // pre-resampling converter produced, under `off` and under `auto`.
    for (input, source_rate, adts_golden, m4a_golden) in GOLDENS {
        for resample in [ResampleMode::Off, ResampleMode::Auto] {
            let directory = TempDir::new("resample-zero-touch");

            let (_, _, rate, warnings) = convert(
                &directory,
                "out.aac",
                input,
                &options(OutputFormat::Adts, resample),
            );
            assert_eq!(rate, source_rate, "{input}");
            assert!(
                !warnings
                    .iter()
                    .any(|warning| warning.contains("(resampled)")),
                "{input}: {resample} must not report resampling"
            );
            assert_eq!(
                sha256_hex(&fs::read(directory.join("out.aac")).unwrap()),
                *adts_golden,
                "{input} (ADTS, {resample}) must stay byte-identical to origin/main"
            );

            let (_, _, rate, warnings) = convert(
                &directory,
                "out.m4a",
                input,
                &options(OutputFormat::M4a, resample),
            );
            assert_eq!(rate, source_rate, "{input}");
            assert!(
                !warnings
                    .iter()
                    .any(|warning| warning.contains("(resampled)")),
                "{input}: {resample} must not report resampling"
            );
            assert_eq!(
                sha256_hex(&fs::read(directory.join("out.m4a")).unwrap()),
                *m4a_golden,
                "{input} (M4A, {resample}) must stay byte-identical to origin/main"
            );
        }
    }
}

fn golden_m4a(input: &str) -> String {
    GOLDENS
        .iter()
        .find(|(name, _, _, _)| *name == input)
        .map(|(_, _, _, m4a)| (*m4a).to_string())
        .expect("every golden fixture has an M4A hash")
}

/// SHA-256 goldens for 44.1/48 kHz sources, recorded from the pre-resampling
/// converter (`origin/main` at 0.8.0) with the CLI defaults this suite
/// reproduces: VBR-6, FPE with the OD-38 perceptual default, TPDF dither,
/// embedded cover art, user tags on.
///
/// **Re-recorded for the exact-zero TPDF skip (2026-12-19).** Only
/// `stereo-48k-24.flac` moves: the fixture contains one exact-zero frame
/// (frame 500, sample indices 1000 and 1001); index 1000 had legacy dither
/// output `-1` and now emits `0`, while index 1001 was already `0`. All other
/// samples keep their pre-change dither values (feeding the old and new
/// dithered 16-bit PCM through `--dither none` reproduces the old and new
/// ADTS/M4A hashes exactly). Superseded 2.0.1 hashes retained verbatim:
///
/// - `stereo-48k-24.flac` ADTS: `a321b7bbe6f9fdb1ae162e1e6bb876cee098658611ccb864215f0d31b5f286d4`
/// - `stereo-48k-24.flac` M4A: `5734080d63314d6c7563e9626a51febe499a8362d861328ca0a46f9eca4ea318`
///
/// **Re-recorded for OD-42 (2026-12-18).** Both perceptual models are off
/// by default again (owner decision reversing OD-38/OD-41), so every golden
/// below moves to the both-off stream (default == `--no-perceptual`
/// byte-for-byte; the explicit opt-in `--ath --tonality 1` still reproduces
/// the superseded recording below). **Removal (2026-12-18, owner
/// direction):** both models are deleted entirely, so the both-off stream
/// above is now the only behaviour and these goldens are unchanged.
///
/// **Re-recorded for 2.1.0 (2026-12-25, version bump only).** The only
/// difference from the 2.0.3 recording is the crate version inside the
/// `©too` atom (`Ferrite 2.1.0 (…)` instead of `Ferrite 2.0.3 (…)`): every
/// M4A here has byte-identical length and exactly two differing bytes versus
/// the 2.0.3 output (`0`→`1` and `3`→`0` in the version digits, i.e. the
/// version string `2.0.3`→`2.1.0`); verified on all four M4A fixtures by
/// encoding them and substituting `2.1.0` back to `2.0.3`, which reproduces
/// each previous digest exactly, and by the unchanged ADTS hashes, since ADTS
/// carries no version metadata. Pre-bump 2.0.3 M4A hashes retained verbatim:
///
/// - `stereo-48k-16.flac`: `d44f9c830ec6851d571eb78bd5df93b5d503c255697ccd0a53f5c7c15afa31f3`
/// - `mono-441k-16.flac`: `77ae52e8b2b1ea1285aff9dfcb10121e6bf77eebb61b8c22df48267bef030aab`
/// - `stereo-48k-24.flac`: `2f8cc585ae69ff8a493b278542d1675d008a1167b0a8e7f27c3cb79044b92e45`
/// - `tagged-full-48k-16.flac`: `2ce1280274c312d36bd00f2253954ad23d91cee41583c030829b3f50c57ddd6b`
///
/// **Re-recorded for 2.0.3 (2026-12-23, version bump only).** The only
/// difference from the 2.0.2 recording is the crate version inside the
/// `©too` atom (`Ferrite 2.0.3 (…)` instead of `Ferrite 2.0.2 (…)`): every
/// M4A here has byte-identical length and exactly one differing byte versus
/// the 2.0.2 output (the last version digit, `2`→`3`; verified by encoding
/// `stereo-48k-16.flac` and substituting `2.0.3` back to `2.0.2`, which
/// reproduces the previous digest exactly, and by the unchanged ADTS
/// hashes, since ADTS carries no version metadata). Pre-bump 2.0.2 M4A
/// hashes retained verbatim:
///
/// - `stereo-48k-16.flac`: `270d27316ed1bd23d1752c1123e17f903feec25728ddb50d7b455bf30490c852`
/// - `mono-441k-16.flac`: `f56f4d0e9fc427d8b7d8d8ff019d293860571f6fc4119868bd6c5b51b12b3248`
/// - `stereo-48k-24.flac`: `1585ed4d427e78874962fc601c7737777909dd081771c7a3f77d512f04f8e23e`
/// - `tagged-full-48k-16.flac`: `44bac1e34524a16b2a000d4fea9720d130f9ca7816d6ec3ef434916c87d147a6`
///
/// **Re-recorded for 2.0.2 (2026-12-19, version bump only).** The only
/// difference from the 2.0.1 recording is the crate version inside the
/// `©too` atom (`Ferrite 2.0.2 (…)` instead of `Ferrite 2.0.1 (…)`): every
/// M4A here has byte-identical length and exactly one differing byte versus
/// the 2.0.1 output (the last version digit, `1`→`2`; verified by encoding
/// `stereo-48k-16.flac` and substituting `2.0.2` back to `2.0.1`, which
/// reproduces the previous digest exactly, and by the unchanged ADTS
/// hashes, since ADTS carries no version metadata). Pre-bump 2.0.1 M4A
/// hashes retained verbatim:
///
/// - `stereo-48k-16.flac`: `3094166f61db052b21f6f7eab1a94d0a5180c5b6b32a5bacf3c58d78e9b70cdf`
/// - `mono-441k-16.flac`: `2962a998706c541a6bea55f9794cee5cd768122d748d86b8e68b6c88b738c9bd`
/// - `stereo-48k-24.flac`: `5e45974004bb4f82ef69bbb75397e223749a7f5a5d3d14d744b9b7a56250e765`
/// - `tagged-full-48k-16.flac`: `f2def1c5640e93f06ed809c5eee5ffd6685126f96af1e1880438507e253e42b9`
///
/// **Re-recorded for 2.0.1 (2026-12-19, version bump only).** The only
/// difference from the 2.0.0 recording is the crate version inside the
/// `©too` atom (`Ferrite 2.0.1 (…)` instead of `Ferrite 2.0.0 (…)`): every
/// M4A here has byte-identical length and exactly one differing byte versus
/// the 2.0.0 output (the last version digit, `0`→`1`; verified by encoding
/// `stereo-48k-16.flac` and substituting `2.0.1` back to `2.0.0`, which
/// reproduces the previous digest exactly, and by the unchanged ADTS
/// hashes, since ADTS carries no version metadata). Pre-bump 2.0.0 M4A
/// hashes retained verbatim:
///
/// - `stereo-48k-16.flac`: `a8b40ffba14e2a8bcc773ec1e24d43ba8c547a39461cc41cb953d66e3f66fd5f`
/// - `mono-441k-16.flac`: `e0a36e5da136dc6ef1cfb5c62e6b1d810015748c6752bca90468626226b7ce10`
/// - `stereo-48k-24.flac`: `30a4354f2b381e1b0c90eff293bf93e94c2fa8485756f8a3c16418b1c387c4a6`
/// - `tagged-full-48k-16.flac`: `c35339e7a3be4e160cc5c4466aa5fe2f7c58a9f1e930942a1608c5f29ee98d6a`
///
/// **Re-recorded for 2.0.0 (2026-12-18, version bump only).** The only
/// difference from the 1.3.0 recording is the crate version inside the
/// `©too` atom (`Ferrite 2.0.0 (…)` instead of `Ferrite 1.3.0 (…)`): every
/// M4A here has byte-identical length and exactly two differing bytes versus
/// the 1.3.0 output (`1`→`2` at byte 1 of the version and `3`→`0` at byte 3;
/// byte 2, 4, and 5 are `.`, `.`, and `0`), and substituting `2.0.0` back to
/// `1.3.0` reproduces the previous digest exactly. The ADTS hashes are
/// unchanged because ADTS carries no version metadata. Pre-bump 1.3.0 M4A
/// hashes retained verbatim:
///
/// - `stereo-48k-16.flac`: `0ced1b78ac2f25227f6affd704779c5d5af06ca775c57bcda4850227b4eb9c62`
/// - `mono-441k-16.flac`: `47bc0505a9c940bb454424cd8e5828c25b9e6da6c1c40ca5865abc426cc9d85e`
/// - `stereo-48k-24.flac`: `00d768d3429309e71121f92bfae445012b683d7199730d49e102071f8a8eddc3`
/// - `tagged-full-48k-16.flac`: `d06e56c8f849f77b463eaf27b89342bf4d0d26b326ed96132a41f36127af2834`
///
/// Superseded 1.3.0 hashes retained verbatim:
///
/// - `stereo-48k-16.flac` ADTS: `e31f152f587e9ea22701aaff51b49bf3f92f7b77b17ca180632a4d2fdfd54ca7`
/// - `stereo-48k-16.flac` M4A: `f957171112200c4063b8eb2d712ce500262e67213063309c41ec087f5c14ee27`
/// - `mono-441k-16.flac` ADTS: `10cdfd017ba0a8e4bd01bc3ede5b8fc3acb666d693a808844b369735e75cdd2b`
/// - `mono-441k-16.flac` M4A: `9ca116fc8aa219f7b0fb74fb62ef1712205c207074bd268e3939ab92112a1e6d`
/// - `stereo-48k-24.flac` ADTS: `9572524d66d87ca69693207da83af737f4a91c183401b595233c88efa88f38b2`
/// - `stereo-48k-24.flac` M4A: `5591fefa0e53a79afd8b2365514e69a2dc2f306ad4528d5cfa740dba6250a860`
/// - `tagged-full-48k-16.flac` ADTS: `e31f152f587e9ea22701aaff51b49bf3f92f7b77b17ca180632a4d2fdfd54ca7`
/// - `tagged-full-48k-16.flac` M4A: `482bfe3bb4ab7c6c84ea67f78dd64a21fc73645248742178d21332742730cb02`
///
/// **Re-recorded for 1.3.0.** The only difference from the 1.2.0 recording is
/// the crate version inside the `©too` atom (`Ferrite 1.3.0 (…)` instead of
/// `Ferrite 1.2.0 (…)`): every M4A here has byte-identical length and exactly
/// one differing byte versus the 1.2.0 output, and substituting `1.3.0` back
/// to `1.2.0` reproduces the previous digest exactly. The ADTS hashes are
/// unchanged because ADTS carries no version metadata. Previous (1.2.0) M4A
/// hashes retained verbatim for provenance:
///
/// - `stereo-48k-16.flac`: `50bdfef3edb3958fe73d33ff4e4091863645019cf9d830f3a331e0f7743543da`
/// - `mono-441k-16.flac`: `736dd7bfbad765e29739ca60e7a7f1d93320036629b1b4faea91ebbdb3c7c7ad`
/// - `stereo-48k-24.flac`: `4141519eda873e36f20c22828010465a8978dc72de85dbca7ef4fcacd01a079b`
/// - `tagged-full-48k-16.flac`: `b108227b827fdcbf7869dd71991cba3ea261d139b4708fa448e9d975bde31836`
///
/// Earlier (1.1.0) M4A hashes retained verbatim:
///
/// - `stereo-48k-16.flac`: `6185c76bb810ed905bcce2ec82c0da677b5517cba5df52def6cc25cdce102710`
/// - `mono-441k-16.flac`: `502e396e4fa9f06185deeac1ddec10b0a6aa10bd105ebd1571d8dd554d927574`
/// - `stereo-48k-24.flac`: `61edb4175b626bf3577f4a225f948a03deffd47636ef9f5cbc6dcb212b8e1e14`
/// - `tagged-full-48k-16.flac`: `d3fa481f7871a4ba9bf972ca0b439063f217f3cd7115e12dee4ed4bf3a013798`
///
/// **Re-recorded for the M4A edit-list change (2026-12-16).** Every M4A now
/// carries the standard `edts`/`elst` gapless edit list plus trimmed
/// `mvhd`/`tkhd` durations, adding the 36-byte `edts` box to each file; ADTS
/// hashes are unchanged. The superseded pre-edit-list 1.2.0 M4A hashes are
/// retained verbatim for provenance:
///
/// - `stereo-48k-16.flac`: `913fc3a97ae7b4acebb0a12b26cdaecd045181dde234bff5ecd5b9c98764ad9a`
/// - `mono-441k-16.flac`: `f1b4eca328373cd39a22175e54244398775f2724d33119137762c4eaea8cfb5a`
/// - `stereo-48k-24.flac`: `174bd7e624428eac9aa3f2a06593a6a3076cc8f66d0a4e8639c9b5369921fff6`
/// - `tagged-full-48k-16.flac`: `672bd21b0283178005033950ebbffeb722d0c92c63340b0260008d81a778a028`
///
/// Earlier (1.0.0) M4A hashes retained verbatim:
///
/// - `stereo-48k-16.flac`: `4f16e55bb35a43786dc85b8d54a5de16e9de27c47fccd0344d8ffae2fbd41c56`
/// - `mono-441k-16.flac`: `0ca4a1bcd2e01ad514baef2a9a80326b138027bcc2ea26826b47641f258ee15d`
/// - `stereo-48k-24.flac`: `1a6d4a1ab1a5b1f2aec97e7edaa522ee88f6aa0fe4287508b4badbc39e0d293b`
/// - `tagged-full-48k-16.flac`: `85d7ab9a10a3067513edda0395ea5ecd81b17fed955c4dd01dc32d0efebcf7b9`
///
/// Earlier (0.9.0) M4A hashes retained verbatim:
///
/// - `stereo-48k-16.flac`: `d82d350c4c2c0a7759e3a2ba92cef1718e933c63470e505469d14ec89f41f493`
/// - `mono-441k-16.flac`: `a050d55f317a48fb8ce038bd1d494f19ec476913d5e1a979458c750f3fa0ad63`
/// - `stereo-48k-24.flac`: `24eb5aa91ae6f307e6d0f0299cabaaaf6d22b5cb3cb88aea15902f5776652753`
/// - `tagged-full-48k-16.flac`: `d14bcd59ab943f1ac9cc968301373d16e6a525ed9ccfefd7835392a7f393a05f`
///
/// Earlier (0.8.0) M4A hashes retained verbatim:
///
/// - `stereo-48k-16.flac`: `f39e1cc48104615ce7ebf06ce2f343400d9eeff3a04accd8fcd4a3a13776ac5e`
/// - `mono-441k-16.flac`: `e02c6365f2d8969aec5d23c5634e8886bfe8d94f486a575e99b63a8fc39649d9`
/// - `stereo-48k-24.flac`: `06177f8871de7c3ffd23a51929bd73243894f33fe0f6418cb46374d1fd6152de`
/// - `tagged-full-48k-16.flac`: `406639809a8066d4487fc8241a3a4ce2b118c27268fe921aa2c5cd88d33a478d`
///
/// **Re-recorded for the absolute-ATH fix (2026-12-17, owner-authorised;
/// ADR-0006 §3.4 A-2 amendment; docs/fpe/BASELINES.md).** The ATH now binds
/// at absolute level, so every default-conversion golden below moves. The
/// superseded hashes are retained verbatim:
///
/// - `stereo-48k-16.flac` ADTS: `8d60df885228e0b84889e53e80538c82d1e59349c03b065c5dc3ddf1a5175dae`
/// - `stereo-48k-16.flac` M4A: `fb66115a5986a9064c0c2b9ffbd7c94b5429732bf62689ddfa1a887f5c4f6a27`
/// - `mono-441k-16.flac` ADTS: `56b02e5dc8bd8f3309a2c90a2feccb61cb93d927c83533f7b8ee4bb1599c4c00`
/// - `mono-441k-16.flac` M4A: `ae79e944d5045eefae020d73122a3d7ac3b5f980311bb97a1a38cde18d544e9a`
/// - `stereo-48k-24.flac` ADTS: `2f2e4e5089ac8b574cb5c144ed77fc6ba21561ef40887994c5cf677a5418595c`
/// - `stereo-48k-24.flac` M4A: `3748739f8dc2f001f6c3ec105a3b75588f4f65bb7c2e4c9a6de73f715557494c`
/// - `tagged-full-48k-16.flac` ADTS: `8d60df885228e0b84889e53e80538c82d1e59349c03b065c5dc3ddf1a5175dae` (same audio as stereo-48k-16)
/// - `tagged-full-48k-16.flac` M4A: `86bfaae49f65c1e90a49c238b9d97492a928af70d707295ac12530cf63f00b30`
///
/// Layout: `(fixture, source rate, ADTS hash, M4A hash)`.
const GOLDENS: [(&str, u32, &str, &str); 4] = [
    (
        "stereo-48k-16.flac",
        48_000,
        "93c09cc3782272b2f9027c44743b0c38f7b8e1693f2dcf2c88a02dbe58df6162",
        "970fba5530d86b39ffbb7f684e8b3a8e4100cf91d4fff8f980004acbbb4beb73",
    ),
    (
        "mono-441k-16.flac",
        44_100,
        "ac2716d16e9f94613c03b62bec999714de0b4b0c4e3846867d6e2249564fb64b",
        "0a249a6bd4db329f05eb65fd79413b39db145ff89d12cd4ec72310b64b6212b3",
    ),
    (
        "stereo-48k-24.flac",
        48_000,
        "daebdd779982940f134376704047c7ebd186456850f37ab48f6d19fd27e18a36",
        "b46f0e005c2a6639d09723c9be2176ac37ff79ab92c5c77b413da16af100e210",
    ),
    (
        "tagged-full-48k-16.flac",
        48_000,
        "93c09cc3782272b2f9027c44743b0c38f7b8e1693f2dcf2c88a02dbe58df6162",
        "83787604c987de30074e5c6c9259aa7d172f342ff228272048c41dca5e18df3e",
    ),
];

#[test]
fn resampled_output_is_deterministic() {
    let directory = TempDir::new("resample-deterministic");
    for name in ["first.m4a", "second.m4a"] {
        convert(
            &directory,
            name,
            "hires-stereo-96k-24.wav",
            &options(OutputFormat::M4a, ResampleMode::Auto),
        );
    }
    assert_eq!(
        sha256_hex(&fs::read(directory.join("first.m4a")).unwrap()),
        sha256_hex(&fs::read(directory.join("second.m4a")).unwrap()),
        "repeated conversion of the same Hi-Res input must be byte-identical"
    );
}

#[test]
fn adts_and_m4a_carry_the_same_resampled_access_units() {
    let directory = TempDir::new("resample-payloads");
    convert(
        &directory,
        "out.aac",
        "hires-stereo-96k-24.wav",
        &options(OutputFormat::Adts, ResampleMode::Auto),
    );
    convert(
        &directory,
        "out.m4a",
        "hires-stereo-96k-24.wav",
        &options(OutputFormat::M4a, ResampleMode::Auto),
    );
    let adts = fs::read(directory.join("out.aac")).unwrap();
    let m4a = fs::read(directory.join("out.m4a")).unwrap();
    let root = parse_mp4(&m4a);
    let sizes = common::mp4_sample_sizes(&m4a, root.require("stsz"));
    let parsed = parse_adts(&adts);
    assert_eq!(sizes.len(), parsed.len());
    for (frame, size) in parsed.iter().zip(&sizes) {
        // `stsz` sizes are raw access units; an ADTS frame adds its 7-byte
        // header (this fixture set never uses the CRC form).
        assert_eq!(frame.end - frame.start, *size as usize + 7);
    }
}

#[test]
fn batch_resamples_only_the_hires_members() {
    let directory = TempDir::new("resample-batch");
    let input_root = directory.join("in");
    let output_root = directory.join("out");
    fs::create_dir_all(&input_root).unwrap();
    fs::create_dir_all(&output_root).unwrap();
    for name in ["hires-stereo-96k-24.wav", "stereo-48k-16.flac"] {
        fs::copy(fixture(name), input_root.join(name)).unwrap();
    }

    let plan = plan_batch(
        Path::new(&input_root),
        Path::new(&output_root),
        OutputFormat::Adts,
        false,
    )
    .unwrap();
    let execution = execute_plan_with_options(
        &plan,
        OutputFormat::Adts,
        &BatchOptions {
            dry_run: false,
            skip_existing: false,
            write_tags: true,
            cover_art: CoverArtMode::Embedded,
            jobs: 1,
            vbr_mode: VbrMode::Vbr6,
            target_bitrate_bps: None,
            engine: PsyEngineKind::default(),
            dither: DitherMode::Tpdf,
            resample: ResampleMode::Auto,
        },
    )
    .unwrap();

    let mut converted = 0;
    for result in &execution.outcome.results {
        match &result.outcome {
            BatchFileOutcome::Converted { properties, .. } => {
                converted += 1;
                // 96 kHz maps to 48 kHz and the 48 kHz member keeps its rate,
                // so both land in the encoder's envelope.
                assert_eq!(
                    properties.sample_rate,
                    48_000,
                    "{}",
                    result.relative_input.display()
                );
            }
            other => panic!(
                "{}: unexpected batch outcome {other:?}",
                result.relative_input.display()
            ),
        }
    }
    assert_eq!(converted, 2);

    // The 48 kHz member must be byte-identical to its single-file conversion;
    // only the Hi-Res member goes through the resampler.
    let batch_48k = fs::read(output_root.join("stereo-48k-16.aac")).unwrap();
    let single = TempDir::new("resample-batch-single");
    convert(
        &single,
        "single.aac",
        "stereo-48k-16.flac",
        &options(OutputFormat::Adts, ResampleMode::Auto),
    );
    assert_eq!(
        sha256_hex(&batch_48k),
        sha256_hex(&fs::read(single.join("single.aac")).unwrap()),
        "a 48 kHz batch member must not be resampled"
    );
}

#[test]
fn default_resample_policy_is_auto() {
    // Intentional default flip (owner decision, 2026-12-17): previously
    // Off in both option bundles. Auto engages only above 48 kHz, so no
    // previously succeeding conversion changes a byte.
    assert_eq!(ConvertOptions::default().resample, ResampleMode::Auto);
    assert_eq!(BatchOptions::default().resample, ResampleMode::Auto);
    // The shared settings constant the CLI/GUI resolve through agrees.
    assert_eq!(aac_convert::settings::DEFAULT_RESAMPLE, ResampleMode::Auto);
}

#[test]
fn dry_run_probes_hires_input_and_reports_planned_resample() {
    use aac_convert::batch::{probe_planned_input, BatchFileOutcome, PlannedInput};

    // The shared probe (also used by the GUI planner) classifies headers
    // without decoding: passthrough at encoder rates, resample above.
    assert_eq!(
        probe_planned_input(&fixture("hires-stereo-96k-24.wav"), ResampleMode::Auto),
        PlannedInput::Resample {
            source_rate: 96_000,
            target_rate: 48_000
        }
    );
    assert_eq!(
        probe_planned_input(&fixture("stereo-48k-16.flac"), ResampleMode::Auto),
        PlannedInput::Passthrough {
            sample_rate: 48_000
        }
    );

    let directory = TempDir::new("dry-run-hires");
    let input_root = directory.join("in");
    let output_root = directory.join("out");
    fs::create_dir_all(&input_root).unwrap();
    fs::copy(
        fixture("hires-stereo-96k-24.wav"),
        input_root.join("hires-stereo-96k-24.wav"),
    )
    .unwrap();
    let plan = plan_batch(
        Path::new(&input_root),
        Path::new(&output_root),
        OutputFormat::M4a,
        true,
    )
    .unwrap();

    // Default policy (auto): the dry run predicts success and names the
    // planned resample, writing nothing.
    let execution = execute_plan_with_options(
        &plan,
        OutputFormat::M4a,
        &BatchOptions {
            dry_run: true,
            ..BatchOptions::default()
        },
    )
    .unwrap();
    assert_eq!(execution.outcome.summary.converted, 1);
    assert_eq!(execution.outcome.summary.failed, 0);
    match &execution.outcome.results[0].outcome {
        BatchFileOutcome::PlannedResample {
            source_rate,
            target_rate,
        } => {
            assert_eq!(*source_rate, 96_000);
            assert_eq!(*target_rate, 48_000);
        }
        other => panic!("expected PlannedResample, got {other:?}"),
    }
    assert!(!output_root.join("hires-stereo-96k-24.m4a").exists());

    // Explicit off predicts the rejection the real conversion would hit.
    let execution_off = execute_plan_with_options(
        &plan,
        OutputFormat::M4a,
        &BatchOptions {
            dry_run: true,
            resample: ResampleMode::Off,
            ..BatchOptions::default()
        },
    )
    .unwrap();
    assert_eq!(execution_off.outcome.summary.failed, 1);
    match &execution_off.outcome.results[0].outcome {
        BatchFileOutcome::Failed { category, .. } => {
            assert_eq!(*category, "UnsupportedSampleRate");
        }
        other => panic!("expected UnsupportedSampleRate failure, got {other:?}"),
    }
}

#[test]
fn dry_run_probes_unsupported_rate_as_failure() {
    // 32 kHz is below the encoder envelope and `auto` does not upsample,
    // so the conversion rejects it; the dry run must say so up front
    // instead of planning success and failing mid-batch.
    let directory = TempDir::new("dry-run-unsupported");
    let input_root = directory.join("in");
    let output_root = directory.join("out");
    fs::create_dir_all(&input_root).unwrap();
    fs::copy(
        fixture("mono-32k-16.flac"),
        input_root.join("mono-32k-16.flac"),
    )
    .unwrap();
    let plan = plan_batch(
        Path::new(&input_root),
        Path::new(&output_root),
        OutputFormat::M4a,
        true,
    )
    .unwrap();
    let execution = execute_plan_with_options(
        &plan,
        OutputFormat::M4a,
        &BatchOptions {
            dry_run: true,
            ..BatchOptions::default()
        },
    )
    .unwrap();
    assert_eq!(execution.outcome.summary.converted, 0);
    assert_eq!(execution.outcome.summary.failed, 1);
    match &execution.outcome.results[0].outcome {
        BatchFileOutcome::Failed { category, message } => {
            assert_eq!(*category, "UnsupportedSampleRate");
            assert!(message.contains("32000"), "{message}");
        }
        other => panic!("expected UnsupportedSampleRate failure, got {other:?}"),
    }
    assert!(!output_root.exists());
}
