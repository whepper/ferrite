mod common;

use std::fs;
use std::path::Path;
use std::process::Command;

use aac_convert::{convert_file, ConvertOptions};
use common::{fixture, parse_mp4, TempDir};

#[test]
#[ignore = "requires ffmpeg and ffprobe on PATH"]
fn independent_decoder_accepts_the_adts_output() {
    if Command::new("ffmpeg").arg("-version").output().is_err()
        || Command::new("ffprobe").arg("-version").output().is_err()
    {
        eprintln!("ffmpeg/ffprobe are not available; independent decoder check skipped");
        return;
    }

    let directory = TempDir::new("ffmpeg");
    let output = directory.join("out.aac");
    convert_file(&fixture("stereo-48k-16.flac"), &output).unwrap();

    let probe = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-select_streams",
            "a:0",
            "-show_entries",
            "stream=codec_name,sample_rate,channels",
            "-of",
            "default=nw=1",
        ])
        .arg(&output)
        .output()
        .unwrap();
    assert!(
        probe.status.success(),
        "ffprobe stderr: {}",
        String::from_utf8_lossy(&probe.stderr)
    );
    let text = String::from_utf8_lossy(&probe.stdout);
    assert!(text.contains("codec_name=aac"), "{text}");
    assert!(text.contains("sample_rate=48000"), "{text}");
    assert!(text.contains("channels=2"), "{text}");

    let decode = Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(&output)
        .args(["-f", "null", "-"])
        .output()
        .unwrap();
    assert!(
        decode.status.success(),
        "ffmpeg stderr: {}",
        String::from_utf8_lossy(&decode.stderr)
    );
    assert!(
        decode.stderr.is_empty(),
        "ffmpeg reported errors: {}",
        String::from_utf8_lossy(&decode.stderr)
    );
}

#[test]
#[ignore = "requires ffmpeg and ffprobe on PATH"]
fn independent_decoder_accepts_the_m4a_output() {
    if Command::new("ffmpeg").arg("-version").output().is_err()
        || Command::new("ffprobe").arg("-version").output().is_err()
    {
        eprintln!("ffmpeg/ffprobe are not available; independent decoder check skipped");
        return;
    }

    let directory = TempDir::new("ffmpeg-m4a");
    for (input, name, rate, channels, frames) in [
        ("stereo-48k-16.flac", "stereo.m4a", 48_000, 2, 14),
        ("mono-441k-16.flac", "mono.m4a", 44_100, 1, 5),
    ] {
        let output = directory.join(name);
        aac_convert::convert_file_with_options(
            &fixture(input),
            &output,
            &ConvertOptions {
                format: aac_convert::OutputFormat::M4a,
                ..Default::default()
            },
        )
        .map(|(summary, _, _)| summary)
        .unwrap();

        let probe = Command::new("ffprobe")
            .args([
                "-v",
                "error",
                "-select_streams",
                "a:0",
                "-show_entries",
                "stream=codec_name,profile,sample_rate,channels,nb_frames,start_time",
                "-of",
                "default=nw=1",
            ])
            .arg(&output)
            .output()
            .unwrap();
        assert!(
            probe.status.success(),
            "ffprobe stderr: {}",
            String::from_utf8_lossy(&probe.stderr)
        );
        let text = String::from_utf8_lossy(&probe.stdout);
        assert!(text.contains("codec_name=aac"), "{text}");
        assert!(text.contains("profile=LC"), "{text}");
        assert!(text.contains(&format!("sample_rate={rate}")), "{text}");
        assert!(text.contains(&format!("channels={channels}")), "{text}");
        assert!(text.contains(&format!("nb_frames={frames}")), "{text}");
        assert!(
            text.contains("start_time=0.000000"),
            "edit list must make the stream start at zero: {text}"
        );

        let decode = Command::new("ffmpeg")
            .args(["-v", "error", "-i"])
            .arg(&output)
            .args(["-f", "null", "-"])
            .output()
            .unwrap();
        assert!(
            decode.status.success(),
            "ffmpeg stderr: {}",
            String::from_utf8_lossy(&decode.stderr)
        );
        assert!(
            decode.stderr.is_empty(),
            "ffmpeg reported errors: {}",
            String::from_utf8_lossy(&decode.stderr)
        );
    }
}

fn ffmpeg_available() -> bool {
    Command::new("ffmpeg").arg("-version").output().is_ok()
        && Command::new("ffprobe").arg("-version").output().is_ok()
}

fn ffmpeg_major_version() -> u32 {
    Command::new("ffmpeg")
        .arg("-version")
        .output()
        .map(|out| {
            let text = String::from_utf8_lossy(&out.stdout);
            text.split_whitespace()
                .nth(2)
                .and_then(|version| version.split('.').next())
                .and_then(|major| major.parse::<u32>().ok())
                .unwrap_or(0)
        })
        .unwrap_or(0)
}

/// Very short two-frame streams carry no `edts`/`elst` entry: FFmpeg 9.0.2
/// decodes such edit lists as empty, so these streams rely on `iTunSMPB`
/// only. Verify the independent FFmpeg decode still returns the exact
/// source length (72 frames for the boundary fixture) on FFmpeg 9+, while
/// pre-9 only trims the 1600-sample delay (448 frames out of 2048).
#[test]
#[ignore = "requires ffmpeg and ffprobe on PATH"]
fn independent_decoder_preserves_two_frame_stream_without_edit_list() {
    if !ffmpeg_available() {
        eprintln!("ffmpeg/ffprobe are not available; two-frame decode check skipped");
        return;
    }
    let directory = TempDir::new("ffmpeg-m4a-two-frame");
    let output = directory.join("boundary.m4a");
    let summary = aac_convert::convert_file_with_options(
        &fixture("boundary-48k-24.flac"),
        &output,
        &ConvertOptions {
            format: aac_convert::OutputFormat::M4a,
            write_tags: false,
            ..Default::default()
        },
    )
    .map(|(summary, _, _)| summary)
    .unwrap();
    assert_eq!(summary.encoded_frames, 2);
    let bytes = fs::read(&output).unwrap();
    let root = parse_mp4(&bytes);
    assert!(root.require("trak").find("edts").is_none());

    let pcm_path = directory.join("boundary.s16le");
    let decode = Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-i"])
        .arg(&output)
        .args(["-f", "s16le", "-ac", "2", "-ar", "48000"])
        .arg(&pcm_path)
        .output()
        .unwrap();
    assert!(
        decode.status.success(),
        "ffmpeg decode stderr: {}",
        String::from_utf8_lossy(&decode.stderr)
    );
    let decoded_frames = fs::metadata(&pcm_path).unwrap().len() / (2 * 2);
    let ffmpeg_major = ffmpeg_major_version();
    if ffmpeg_major >= 9 {
        assert_eq!(
            decoded_frames, 72,
            "ffmpeg {ffmpeg_major} must present exactly the 72 source frames"
        );
    } else {
        assert_eq!(
            decoded_frames, 448,
            "pre-9 ffmpeg trims only the 1600-sample delay (2048 - 1600 = 448)"
        );
    }
}

/// Minimal `ffprobe -of json` string-field lookup for the flat
/// `format.tags` object. The fixture values contain no quotes or escapes
/// beyond the simple cases handled here, and the tag keys used below are
/// unique in the probe output; this is test-only parsing, not a JSON
/// parser.
fn ffprobe_json_tag(json: &str, key: &str) -> Option<String> {
    // Some keys also occur earlier as non-string stream fields (for
    // example the numeric `"comment": 0` disposition entry), so scan
    // occurrences until one carries a string value.
    let needle = format!("\"{key}\"");
    let mut search_from = 0;
    let rest = loop {
        let start = search_from + json[search_from..].find(&needle)?;
        let after_key = &json[start + needle.len()..];
        let after_colon = &after_key[after_key.find(':')? + 1..];
        search_from = start + needle.len();
        if let Some(value) = after_colon.trim_start().strip_prefix('"') {
            break value;
        }
    };
    let mut out = String::new();
    let mut chars = rest.chars();
    while let Some(ch) = chars.next() {
        match ch {
            '"' => return Some(out),
            '\\' => match chars.next() {
                Some('"') => out.push('"'),
                Some('\\') => out.push('\\'),
                Some('/') => out.push('/'),
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some('r') => out.push('\r'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => break,
            },
            _ => out.push(ch),
        }
    }
    None
}

/// SHA-256 (FIPS 180-4) over `data`, rendered as lowercase hex. Test-only:
/// the converter has no hash dependency and adding one for this check
/// would violate the zero-new-dependencies rule for this change.
fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in msg.as_chunks::<64>().0 {
        let mut w = [0u32; 64];
        for (i, word) in w.iter_mut().take(16).enumerate() {
            *word = u32::from_be_bytes(chunk[i * 4..i * 4 + 4].try_into().unwrap());
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let (mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh) =
            (h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7]);
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (slot, value) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *slot = slot.wrapping_add(value);
        }
    }
    let mut out = String::with_capacity(64);
    for word in h {
        out.push_str(&format!("{word:08x}"));
    }
    out
}

fn extract_first_cover(input: &Path, destination: &Path) {
    let extract = Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-i"])
        .arg(input)
        .args(["-map", "0:v:0", "-c", "copy", "-frames:v", "1"])
        .arg(destination)
        .output()
        .unwrap();
    assert!(
        extract.status.success(),
        "ffmpeg cover extraction failed for {}: {}",
        input.display(),
        String::from_utf8_lossy(&extract.stderr)
    );
}

/// Independent tag/cover round-trip: convert the combined synthetic
/// fixture (all ten G0 core tags incl. multi-valued text fields, plus an
/// embedded front-cover JPEG; same 12,000-frame stereo audio as
/// `stereo-48k-16.flac`) to M4A, then verify with ffprobe/ffmpeg that
/// the tags, the `©too`/`encoder` identity, the embedded cover bytes,
/// and the gapless-decoded sample count survive the container.
#[test]
#[ignore = "requires ffmpeg and ffprobe on PATH"]
fn independent_m4a_tag_and_cover_round_trip() {
    if !ffmpeg_available() {
        eprintln!("ffmpeg/ffprobe are not available; independent M4A tag/cover check skipped");
        return;
    }
    // Guard the test-only SHA-256 against the FIPS 180-4 example vector.
    assert_eq!(
        sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );

    let directory = TempDir::new("ffmpeg-m4a-tags");
    let input = fixture("tagged-full-48k-16.flac");
    let output = directory.join("tagged-full.m4a");
    let summary = aac_convert::convert_file_with_options(
        &input,
        &output,
        &ConvertOptions {
            format: aac_convert::OutputFormat::M4a,
            ..Default::default()
        },
    )
    .map(|(summary, _, _)| summary)
    .unwrap();
    assert_eq!(summary.encoded_frames, 14);
    assert_eq!(summary.properties.sample_rate, 48_000);
    assert_eq!(summary.properties.channels, 2);

    let probe = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-show_format",
            "-show_streams",
            "-of",
            "json",
        ])
        .arg(&output)
        .output()
        .unwrap();
    assert!(
        probe.status.success(),
        "ffprobe stderr: {}",
        String::from_utf8_lossy(&probe.stderr)
    );
    let json = String::from_utf8_lossy(&probe.stdout);
    assert!(json.contains("\"codec_name\": \"aac\""), "{json}");
    assert!(json.contains("\"profile\": \"LC\""), "{json}");
    assert!(json.contains("\"sample_rate\": \"48000\""), "{json}");

    // G0 core set as ffprobe reports M4A format tags. Multi-valued text
    // fields arrive joined with "; " (duplicates removed, source order),
    // numeric fields keep the first value with its total, and `date`
    // values are joined while `date` still wins over the absent `year`
    // mapping for this fixture (see `tagged-multivalue-48k-16.flac`).
    for (key, expected) in [
        ("title", "Multi Title"),
        ("artist", "Artist B; Artist A"),
        ("album", "Multi Album"),
        ("track", "7/9"),
        ("disc", "1/3"),
        ("album_artist", "Album Artist One; Album Artist Two"),
        ("date", "2020-01-01; 2019-01-01"),
        ("genre", "Genre One; Genre Two"),
        ("composer", "Composer One; Composer Two"),
        ("comment", "Comment One; Comment Two"),
    ] {
        assert_eq!(
            ffprobe_json_tag(&json, key).as_deref(),
            Some(expected),
            "tag {key} in ffprobe output:\n{json}"
        );
    }
    // `©too` surfaces as the `encoder` tag, generated independently of
    // the source `encoder` Vorbis comment (Lavf… in the fixture) and
    // present for every tagged M4A.
    let encoder_tag = ffprobe_json_tag(&json, "encoder")
        .unwrap_or_else(|| panic!("missing encoder tag in ffprobe output:\n{json}"));
    assert!(
        encoder_tag.starts_with(&format!("Ferrite {} (FPE", env!("CARGO_PKG_VERSION"))),
        "unexpected encoder tag: {encoder_tag}"
    );
    assert!(
        ffprobe_json_tag(&json, "iTunSMPB").is_some(),
        "missing iTunSMPB gapless tag in ffprobe output:\n{json}"
    );

    // Embedded cover: extract stream-copied bytes from both the source
    // FLAC and the converted M4A and require SHA-256 (and byte)
    // identity — the `covr` payload must be the original image bytes.
    let source_cover = directory.join("source-cover.jpg");
    let output_cover = directory.join("output-cover.jpg");
    extract_first_cover(&input, &source_cover);
    extract_first_cover(&output, &output_cover);
    let source_bytes = fs::read(&source_cover).unwrap();
    let output_bytes = fs::read(&output_cover).unwrap();
    assert!(!source_bytes.is_empty(), "source cover extraction is empty");
    assert_eq!(
        sha256_hex(&output_bytes),
        sha256_hex(&source_bytes),
        "extracted cover SHA-256 differs: output {} vs source {}",
        sha256_hex(&output_bytes),
        sha256_hex(&source_bytes)
    );
    assert_eq!(output_bytes, source_bytes);

    // Gapless: the edit list and `iTunSMPB` both describe the trim, and an
    // independent decode presents the 12,000 source sample frames per
    // channel, not the 14,336-sample encoded container timeline. FFmpeg
    // 9.0.2 (the version in the README's verified evidence) trims both the
    // 1600-sample encoder delay and the 736-sample tail padding; FFmpeg 8.x
    // trims the delay but still emits the tail padding (12,736 frames).
    // Assert the exact count for the ffmpeg in use so either behaviour is
    // pinned rather than silently accepted.
    let ffmpeg_major = ffmpeg_major_version();
    let pcm_path = directory.join("decoded.s16le");
    let decode = Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-i"])
        .arg(&output)
        .args(["-f", "s16le", "-ac", "2", "-ar", "48000"])
        .arg(&pcm_path)
        .output()
        .unwrap();
    assert!(
        decode.status.success(),
        "ffmpeg decode stderr: {}",
        String::from_utf8_lossy(&decode.stderr)
    );
    let decoded_frames = fs::metadata(&pcm_path).unwrap().len() / (2 * 2);
    if ffmpeg_major >= 9 {
        assert_eq!(
            decoded_frames, 12_000,
            "ffmpeg {ffmpeg_major} decode must present exactly the 12000 source frames per channel"
        );
    } else {
        assert_eq!(
            decoded_frames, 12_736,
            "ffmpeg {ffmpeg_major} decode must trim the 1600-sample delay (14336 - 1600 = 12736 frames; tail padding still emitted pre-9)"
        );
    }
}

/// ffprobe + ffmpeg decode gate for one converted file: AAC-LC stream at
/// the expected rate/channel count, and a silent (error-free) decode.
fn probe_and_decode(output: &Path, sample_rate: u32, channels: u32) {
    let probe = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-select_streams",
            "a:0",
            "-show_entries",
            "stream=codec_name,profile,sample_rate,channels",
            "-of",
            "default=nw=1",
        ])
        .arg(output)
        .output()
        .unwrap();
    assert!(
        probe.status.success(),
        "ffprobe stderr: {}",
        String::from_utf8_lossy(&probe.stderr)
    );
    let text = String::from_utf8_lossy(&probe.stdout);
    assert!(text.contains("codec_name=aac"), "{text}");
    assert!(text.contains("profile=LC"), "{text}");
    assert!(
        text.contains(&format!("sample_rate={sample_rate}")),
        "{text}"
    );
    assert!(text.contains(&format!("channels={channels}")), "{text}");

    let decode = Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(output)
        .args(["-f", "null", "-"])
        .output()
        .unwrap();
    assert!(
        decode.status.success(),
        "ffmpeg stderr: {}",
        String::from_utf8_lossy(&decode.stderr)
    );
    assert!(
        decode.stderr.is_empty(),
        "ffmpeg reported errors: {}",
        String::from_utf8_lossy(&decode.stderr)
    );
}

#[test]
#[ignore = "requires ffmpeg and ffprobe on PATH"]
fn cbr_adts_decodes_with_ffmpeg() {
    if !ffmpeg_available() {
        eprintln!("ffmpeg/ffprobe are not available; CBR ADTS decode check skipped");
        return;
    }
    let directory = TempDir::new("ffmpeg-cbr-adts");
    let output = directory.join("cbr128.aac");
    aac_convert::convert_file_with_options(
        &fixture("loud-clip-48k-16.flac"),
        &output,
        &ConvertOptions {
            format: aac_convert::OutputFormat::Adts,
            target_bitrate_bps: Some(128_000),
            ..Default::default()
        },
    )
    .map(|(summary, _, _)| summary)
    .unwrap();
    probe_and_decode(&output, 48_000, 2);
}

#[test]
#[ignore = "requires ffmpeg and ffprobe on PATH"]
fn cbr_m4a_decodes_with_ffmpeg() {
    if !ffmpeg_available() {
        eprintln!("ffmpeg/ffprobe are not available; CBR M4A decode check skipped");
        return;
    }
    let directory = TempDir::new("ffmpeg-cbr-m4a");
    let output = directory.join("cbr96.m4a");
    aac_convert::convert_file_with_options(
        &fixture("loud-mono-441k-16.flac"),
        &output,
        &ConvertOptions {
            format: aac_convert::OutputFormat::M4a,
            target_bitrate_bps: Some(96_000),
            ..Default::default()
        },
    )
    .map(|(summary, _, _)| summary)
    .unwrap();
    probe_and_decode(&output, 44_100, 1);
}
