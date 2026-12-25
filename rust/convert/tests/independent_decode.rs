mod common;

use std::fs;
use std::path::Path;
use std::process::Command;

use aac_convert::{convert_file, convert_file_with_options, ConvertOptions, OutputFormat};
use common::{
    append_wav_list_info, fixture, layout_frequencies, lfe_layout_frequencies, parse_mp4,
    tone_pcm16, wav_pcm16_samples, TempDir, TestLayout, TEST_LAYOUTS,
};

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

// ---------------------------------------------------------------------------
// Multichannel converter FFmpeg-gated validation (OD-AAC-CONVERT-MC-1 / WP6)
// ---------------------------------------------------------------------------

/// Decode an audio file with FFmpeg `-strict strict` and return interleaved
/// i16 PCM. Used by the multichannel converter validation tests below.
fn ffmpeg_decode_to_i16(input: &Path, tag: &str) -> Vec<i16> {
    let directory = TempDir::new("ffmpeg-decode-pcm");
    let raw = directory.join("decoded.s16le");
    let output = Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-strict", "strict", "-i"])
        .arg(input)
        .args(["-f", "s16le", "-acodec", "pcm_s16le"])
        .arg(&raw)
        .output()
        .expect("ffmpeg must be on PATH for multichannel converter tests");
    assert!(
        output.status.success(),
        "{tag}: ffmpeg decode failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        output.stderr.is_empty(),
        "{tag}: ffmpeg reported decode errors: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let bytes = fs::read(&raw).expect("read decoded PCM");
    assert_eq!(bytes.len() % 2, 0, "{tag}: decoded PCM byte count");
    bytes
        .chunks_exact(2)
        .map(|pair| i16::from_le_bytes([pair[0], pair[1]]))
        .collect()
}

fn ffprobe_multichannel_stream(path: &Path, tag: &str, sample_rate: u32, channels: u16) {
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
        .arg(path)
        .output()
        .expect("ffprobe must be on PATH for multichannel converter tests");
    assert!(
        probe.status.success(),
        "{tag}: ffprobe stderr: {}",
        String::from_utf8_lossy(&probe.stderr)
    );
    let text = String::from_utf8_lossy(&probe.stdout);
    assert!(text.contains("codec_name=aac"), "{tag}: {text}");
    assert!(text.contains("profile=LC"), "{tag}: {text}");
    assert!(
        text.contains(&format!("sample_rate={sample_rate}")),
        "{tag}: {text}"
    );
    assert!(
        text.contains(&format!("channels={channels}")),
        "{tag}: {text}"
    );
}

fn ffprobe_json(path: &Path, tag: &str) -> String {
    let probe = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-show_format",
            "-show_streams",
            "-of",
            "json",
        ])
        .arg(path)
        .output()
        .expect("ffprobe must be on PATH for multichannel converter tests");
    assert!(
        probe.status.success(),
        "{tag}: ffprobe stderr: {}",
        String::from_utf8_lossy(&probe.stderr)
    );
    String::from_utf8_lossy(&probe.stdout).into_owned()
}

fn goertzel_power(samples: &[f64], sample_rate: u32, freq: f64) -> f64 {
    let n = samples.len();
    assert!(n > 0, "empty analysis window");
    let omega = std::f64::consts::TAU * freq / f64::from(sample_rate);
    let coeff = 2.0 * omega.cos();
    let (mut s1, mut s2) = (0.0f64, 0.0f64);
    for &x in samples {
        let s0 = x + coeff * s1 - s2;
        s2 = s1;
        s1 = s0;
    }
    let power = s1 * s1 + s2 * s2 - coeff * s1 * s2;
    power / ((n as f64) * (n as f64))
}

fn interior_channels(
    decoded: &[i16],
    channels: usize,
    skip_start: usize,
    skip_end: usize,
) -> Vec<Vec<f64>> {
    assert_eq!(
        decoded.len() % channels,
        0,
        "decoded sample count {} not divisible by channels {channels}",
        decoded.len()
    );
    let total_frames = decoded.len() / channels;
    assert!(
        total_frames > skip_start + skip_end + 4096,
        "decoded stream too short: {total_frames} frames"
    );
    let start = skip_start;
    let end = total_frames - skip_end;
    let mut out = vec![Vec::with_capacity(end - start); channels];
    for frame in start..end {
        for (channel, slot) in out.iter_mut().enumerate() {
            slot.push(f64::from(decoded[frame * channels + channel]));
        }
    }
    out
}

fn rms(samples: &[f64]) -> f64 {
    (samples.iter().map(|x| x * x).sum::<f64>() / samples.len() as f64).sqrt()
}

fn assert_channel_order(
    decoded: &[i16],
    channels: usize,
    sample_rate: u32,
    frequencies: &[f64],
    expected_tone_for_output: &[usize],
    tag: &str,
) -> f64 {
    assert_eq!(channels, frequencies.len(), "{tag}: frequencies length");
    assert_eq!(
        channels,
        expected_tone_for_output.len(),
        "{tag}: expected mapping length"
    );
    let windows = interior_channels(decoded, channels, 8192, 4096);
    let mut worst_ratio = f64::INFINITY;
    let mut mapping = Vec::new();
    let mut failures = Vec::new();
    for (out_ch, window) in windows.iter().enumerate() {
        let level = rms(window);
        if level <= 500.0 {
            failures.push(format!(
                "{tag} out ch{out_ch}: decoded RMS {level:.1} too low"
            ));
        }
        let powers: Vec<f64> = frequencies
            .iter()
            .map(|&freq| goertzel_power(window, sample_rate, freq))
            .collect();
        let dominant = powers
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.partial_cmp(b.1).unwrap())
            .map(|(idx, _)| idx)
            .unwrap();
        mapping.push(dominant);
        let expected = expected_tone_for_output[out_ch];
        let expected_power = powers[expected];
        let other_max = powers
            .iter()
            .enumerate()
            .filter(|&(idx, _)| idx != expected)
            .map(|(_, &p)| p)
            .fold(0.0f64, f64::max);
        let ratio = expected_power / other_max.max(1e-12);
        if expected_power <= 25_000.0 || ratio <= 10.0 {
            failures.push(format!(
                "{tag} out ch{out_ch}: expected WAV tone {expected} ({:.0} Hz) power \
                 {expected_power:.1}, ratio {ratio:.2}, powers={powers:?}",
                frequencies[expected]
            ));
        }
        worst_ratio = worst_ratio.min(ratio);
    }
    if !failures.is_empty() {
        panic!("mapping={mapping:?} failures={failures:?}");
    }
    worst_ratio
}

fn assert_lfe_isolation(
    decoded: &[i16],
    layout: TestLayout,
    sample_rate: u32,
    frequencies: &[f64],
    expected_tone_for_output: &[usize],
    lfe_output_channel: usize,
    tag: &str,
) -> (f64, f64, f64) {
    let channels = usize::from(layout.channels);
    let lfe_wav = layout.lfe_wav.expect("layout has LFE");
    assert_eq!(frequencies[lfe_wav], common::LFE_TONE_HZ);
    assert_eq!(
        expected_tone_for_output[lfe_output_channel], lfe_wav,
        "{tag}: LFE output position"
    );
    let windows = interior_channels(decoded, channels, 8192, 4096);
    let mut lfe_low_power = 0.0;
    let mut max_leak_ratio = 0.0f64;
    let mut max_mid_in_lfe_ratio = 0.0f64;
    for (out_ch, window) in windows.iter().enumerate() {
        let level = rms(window);
        assert!(
            level > 500.0,
            "{tag} out ch{out_ch}: RMS {level:.1} too low"
        );
        let low_power = goertzel_power(window, sample_rate, common::LFE_TONE_HZ);
        let mid_powers: Vec<(usize, f64)> = frequencies
            .iter()
            .enumerate()
            .filter(|&(wav, _)| wav != lfe_wav)
            .map(|(wav, &freq)| (wav, goertzel_power(window, sample_rate, freq)))
            .collect();
        if out_ch == lfe_output_channel {
            lfe_low_power = low_power;
            assert!(
                low_power > 20_000.0,
                "{tag}: LFE channel low-frequency power {low_power:.1} too low"
            );
            for &(wav, mid_power) in &mid_powers {
                let ratio = mid_power / low_power.max(1e-12);
                max_mid_in_lfe_ratio = max_mid_in_lfe_ratio.max(ratio);
                assert!(
                    ratio < 0.05,
                    "{tag}: non-LFE tone wav{wav} leaked into LFE (ratio {ratio:.4})"
                );
            }
        } else {
            let expected_wav = expected_tone_for_output[out_ch];
            assert_ne!(
                expected_wav, lfe_wav,
                "{tag} out ch{out_ch}: unexpected LFE tone"
            );
            let own_power = mid_powers
                .iter()
                .find(|&&(wav, _)| wav == expected_wav)
                .expect("non-LFE channel has a mid tone")
                .1;
            assert!(
                own_power > 25_000.0,
                "{tag} out ch{out_ch}: own mid tone power {own_power:.1} too low"
            );
            let leak_ratio = low_power / own_power.max(1e-12);
            max_leak_ratio = max_leak_ratio.max(leak_ratio);
            assert!(
                leak_ratio < 0.05,
                "{tag} out ch{out_ch}: LFE 80 Hz leaked into non-LFE channel (ratio {leak_ratio:.4})"
            );
            let other_mid_max = mid_powers
                .iter()
                .filter(|&&(wav, _)| wav != expected_wav)
                .map(|&(_, p)| p)
                .fold(0.0f64, f64::max);
            assert!(
                own_power > 10.0 * other_mid_max.max(1e-12),
                "{tag} out ch{out_ch}: own tone not dominant over other mid tones"
            );
        }
    }
    (lfe_low_power, max_leak_ratio, max_mid_in_lfe_ratio)
}

fn assert_decoded_length_tolerance(
    decoded: &[i16],
    channels: usize,
    encoded_frames: u64,
    tag: &str,
) {
    assert_eq!(
        decoded.len() % channels,
        0,
        "{tag}: decoded sample count not divisible by channels"
    );
    let got_frames = (decoded.len() / channels) as u64;
    let want_frames = encoded_frames * 1024;
    let diff = got_frames.abs_diff(want_frames);
    assert!(
        diff <= 4 * 1024,
        "{tag}: decoded frames {got_frames} vs expected timeline {want_frames} (diff {diff})"
    );
}

fn write_layout_tone_wav(
    path: &Path,
    layout: TestLayout,
    sample_rate: u32,
    frequencies: &[f64],
    append_tags: bool,
) {
    const FRAMES: usize = 40 * 1024;
    let samples = tone_pcm16(sample_rate, frequencies, FRAMES, 9_000.0);
    let mut bytes = wav_pcm16_samples(layout.channels, sample_rate, &samples);
    if append_tags {
        bytes = append_wav_list_info(
            bytes,
            &[
                ("INAM", "Multichannel Hidden Title"),
                ("IART", "Multichannel Hidden Artist"),
                ("IPRD", "Multichannel Hidden Album"),
            ],
        );
    }
    fs::write(path, bytes).unwrap();
}

fn is_lfe_layout(layout: TestLayout) -> bool {
    layout.lfe_wav.is_some()
}

#[test]
#[ignore = "requires ffmpeg and ffprobe on PATH"]
fn ffmpeg_multichannel_adts_decode_channel_order_and_lfe() {
    if !ffmpeg_available() {
        eprintln!("ffmpeg/ffprobe are not available; multichannel ADTS decode check skipped");
        return;
    }
    for layout in TEST_LAYOUTS {
        if layout.channel_config > 7 {
            continue; // 6.1 is M4A-only
        }
        let tag = format!("converter-ffmpeg-adts-{}", layout.label);
        let directory = TempDir::new("ffmpeg-mc-adts");
        let input = directory.join("input.wav");
        let frequencies = layout_frequencies(layout);
        write_layout_tone_wav(&input, layout, 48_000, &frequencies, false);
        let output = directory.join("out.aac");
        let summary = convert_file_with_options(
            &input,
            &output,
            &ConvertOptions {
                format: OutputFormat::Adts,
                ..Default::default()
            },
        )
        .map(|(summary, _, _)| summary)
        .unwrap();
        ffprobe_multichannel_stream(&output, &tag, 48_000, layout.channels);
        let decoded = ffmpeg_decode_to_i16(&output, &tag);
        assert_decoded_length_tolerance(
            &decoded,
            usize::from(layout.channels),
            summary.encoded_frames,
            &tag,
        );
        let identity: Vec<usize> = (0..usize::from(layout.channels)).collect();
        let ratio = assert_channel_order(
            &decoded,
            usize::from(layout.channels),
            48_000,
            &frequencies,
            &identity,
            &tag,
        );
        eprintln!(
            "CONVERTER_DECODE {tag}: transport=adts decoder=ffmpeg frames={} asc_config={} \
             min_tone_ratio={ratio:.2}",
            summary.encoded_frames, layout.channel_config
        );

        if is_lfe_layout(layout) {
            let lfe_tag = format!("converter-ffmpeg-adts-lfe-{}", layout.label);
            let lfe_input = directory.join("lfe-input.wav");
            let lfe_frequencies = lfe_layout_frequencies(layout);
            write_layout_tone_wav(&lfe_input, layout, 48_000, &lfe_frequencies, false);
            let lfe_output = directory.join("lfe-out.aac");
            let lfe_summary = convert_file_with_options(
                &lfe_input,
                &lfe_output,
                &ConvertOptions {
                    format: OutputFormat::Adts,
                    ..Default::default()
                },
            )
            .map(|(summary, _, _)| summary)
            .unwrap();
            let lfe_decoded = ffmpeg_decode_to_i16(&lfe_output, &lfe_tag);
            assert_decoded_length_tolerance(
                &lfe_decoded,
                usize::from(layout.channels),
                lfe_summary.encoded_frames,
                &lfe_tag,
            );
            let lfe_output_channel = layout.lfe_wav.unwrap();
            let (low, leak, mid_in_lfe) = assert_lfe_isolation(
                &lfe_decoded,
                layout,
                48_000,
                &lfe_frequencies,
                &identity,
                lfe_output_channel,
                &lfe_tag,
            );
            eprintln!(
                "CONVERTER_LFE {lfe_tag}: transport=adts decoder=ffmpeg lfe_power={low:.1} \
                 max_leak_ratio={leak:.5} max_mid_in_lfe={mid_in_lfe:.5}"
            );
        }
    }
}

#[test]
#[ignore = "requires ffmpeg and ffprobe on PATH"]
fn ffmpeg_multichannel_m4a_decode_channel_order_lfe_and_audio_only_metadata() {
    if !ffmpeg_available() {
        eprintln!("ffmpeg/ffprobe are not available; multichannel M4A decode check skipped");
        return;
    }
    for layout in TEST_LAYOUTS {
        let rates: &[u32] = if layout.channel_config == 11 || layout.channel_config == 7 {
            &[48_000, 44_100]
        } else {
            &[48_000]
        };
        for &sample_rate in rates {
            let tag = format!("converter-ffmpeg-m4a-{}-{sample_rate}", layout.label);
            let directory = TempDir::new("ffmpeg-mc-m4a");
            let input = directory.join("input.wav");
            let frequencies = layout_frequencies(layout);
            // Multichannel inputs deliberately carry RIFF INFO tags that must
            // not reach the audio-only M4A.
            let append_tags = layout.channels > 2;
            write_layout_tone_wav(&input, layout, sample_rate, &frequencies, append_tags);
            let output = directory.join("out.m4a");
            let summary = convert_file_with_options(
                &input,
                &output,
                &ConvertOptions {
                    format: OutputFormat::M4a,
                    ..Default::default()
                },
            )
            .map(|(summary, _, _)| summary)
            .unwrap();
            ffprobe_multichannel_stream(&output, &tag, sample_rate, layout.channels);
            let decoded = ffmpeg_decode_to_i16(&output, &tag);
            assert_decoded_length_tolerance(
                &decoded,
                usize::from(layout.channels),
                summary.encoded_frames,
                &tag,
            );
            let identity: Vec<usize> = (0..usize::from(layout.channels)).collect();
            let ratio = assert_channel_order(
                &decoded,
                usize::from(layout.channels),
                sample_rate,
                &frequencies,
                &identity,
                &tag,
            );

            let json = ffprobe_json(&output, &tag);
            if layout.channels > 2 {
                let encoder = ffprobe_json_tag(&json, "encoder")
                    .unwrap_or_else(|| panic!("{tag}: missing encoder tag:\n{json}"));
                assert!(
                    encoder.starts_with(&format!("Ferrite {} (FPE)", env!("CARGO_PKG_VERSION"))),
                    "{tag}: unexpected encoder tag {encoder:?}"
                );
                for absent in [
                    "title",
                    "artist",
                    "album",
                    "iTunSMPB",
                    "iTunNORM",
                    "REPLAYGAIN_TRACK_GAIN",
                    "REPLAYGAIN_ALBUM_GAIN",
                ] {
                    assert_eq!(
                        ffprobe_json_tag(&json, absent),
                        None,
                        "{tag}: multichannel audio-only output must not carry {absent}: {json}"
                    );
                }
            }
            let bytes = fs::read(&output).unwrap();
            let root = parse_mp4(&bytes);
            let trak = root.require("trak");
            if layout.channels > 2 {
                assert!(
                    trak.find("edts").is_none(),
                    "{tag}: no edts for audio-only M4A"
                );
                assert!(
                    trak.find("elst").is_none(),
                    "{tag}: no elst for audio-only M4A"
                );
                let ilst = root.require("udta").require("meta").require("ilst");
                assert_eq!(
                    common::mp4_ilst_children(&bytes, ilst)
                        .into_iter()
                        .map(|(kind, _)| kind)
                        .collect::<Vec<_>>(),
                    vec![*b"\xa9too"],
                    "{tag}: only ©too in ilst"
                );
                assert!(
                    common::mp4_ilst_freeform(&bytes, ilst).is_empty(),
                    "{tag}: no freeform atoms"
                );
            }
            eprintln!(
                "CONVERTER_DECODE {tag}: transport=m4a decoder=ffmpeg frames={} \
                 min_tone_ratio={ratio:.2}",
                summary.encoded_frames
            );

            if is_lfe_layout(layout) {
                let lfe_tag = format!("converter-ffmpeg-m4a-lfe-{}-{sample_rate}", layout.label);
                let lfe_input = directory.join("lfe-input.wav");
                let lfe_frequencies = lfe_layout_frequencies(layout);
                write_layout_tone_wav(&lfe_input, layout, sample_rate, &lfe_frequencies, false);
                let lfe_output = directory.join("lfe-out.m4a");
                let lfe_summary = convert_file_with_options(
                    &lfe_input,
                    &lfe_output,
                    &ConvertOptions {
                        format: OutputFormat::M4a,
                        ..Default::default()
                    },
                )
                .map(|(summary, _, _)| summary)
                .unwrap();
                let lfe_decoded = ffmpeg_decode_to_i16(&lfe_output, &lfe_tag);
                assert_decoded_length_tolerance(
                    &lfe_decoded,
                    usize::from(layout.channels),
                    lfe_summary.encoded_frames,
                    &lfe_tag,
                );
                let lfe_output_channel = layout.lfe_wav.unwrap();
                let (low, leak, mid_in_lfe) = assert_lfe_isolation(
                    &lfe_decoded,
                    layout,
                    sample_rate,
                    &lfe_frequencies,
                    &identity,
                    lfe_output_channel,
                    &lfe_tag,
                );
                eprintln!(
                    "CONVERTER_LFE {lfe_tag}: transport=m4a decoder=ffmpeg lfe_power={low:.1} \
                     max_leak_ratio={leak:.5} max_mid_in_lfe={mid_in_lfe:.5}"
                );
            }
        }
    }
}

// ---------------------------------------------------------------------------
// macOS CoreAudio validation of actual converter outputs (local validation;
// ignored in plain `cargo test` like the FFmpeg-gated tests above).
// ---------------------------------------------------------------------------

#[cfg(target_os = "macos")]
fn parse_wav_i16(bytes: &[u8]) -> (u32, usize, Vec<i16>) {
    assert!(bytes.len() >= 12, "WAV too short");
    assert_eq!(&bytes[0..4], b"RIFF", "WAV RIFF");
    assert_eq!(&bytes[8..12], b"WAVE", "WAV WAVE");
    let mut offset = 12usize;
    let mut sample_rate = 0u32;
    let mut channels = 0usize;
    let mut bits = 0u16;
    let mut data: Option<&[u8]> = None;
    while offset + 8 <= bytes.len() {
        let id = &bytes[offset..offset + 4];
        let size = u32::from_le_bytes(bytes[offset + 4..offset + 8].try_into().unwrap()) as usize;
        let body_start = offset + 8;
        let body_end = body_start.checked_add(size).expect("WAV chunk length");
        assert!(body_end <= bytes.len(), "WAV chunk overruns file");
        if id == b"fmt " {
            assert!(size >= 16, "WAV fmt chunk too short");
            let format = u16::from_le_bytes(bytes[body_start..body_start + 2].try_into().unwrap());
            assert!(
                format == 1 || format == 0xFFFE,
                "unexpected WAV format tag {format:#x}"
            );
            channels = u16::from_le_bytes(bytes[body_start + 2..body_start + 4].try_into().unwrap())
                as usize;
            sample_rate =
                u32::from_le_bytes(bytes[body_start + 4..body_start + 8].try_into().unwrap());
            bits = u16::from_le_bytes(bytes[body_start + 14..body_start + 16].try_into().unwrap());
        } else if id == b"data" {
            data = Some(&bytes[body_start..body_end]);
        }
        offset = body_end + (size & 1);
    }
    assert!(sample_rate > 0, "WAV missing fmt chunk");
    assert!(channels > 0, "WAV missing channel count");
    assert_eq!(bits, 16, "WAV must be 16-bit PCM");
    let data = data.expect("WAV missing data chunk");
    assert_eq!(data.len() % (2 * channels), 0, "WAV data alignment");
    let pcm = data
        .chunks_exact(2)
        .map(|pair| i16::from_le_bytes([pair[0], pair[1]]))
        .collect();
    (sample_rate, channels, pcm)
}

#[cfg(target_os = "macos")]
fn afconvert_decode(input: &Path, tag: &str) -> (u32, usize, Vec<i16>) {
    let directory = TempDir::new("afconvert-decoded");
    let wav = directory.join("decoded.wav");
    let output = Command::new("afconvert")
        .args(["-f", "WAVE", "-d", "LEI16"])
        .arg(input)
        .arg(&wav)
        .output()
        .expect("afconvert must be on PATH for macOS CoreAudio validation");
    assert!(
        output.status.success(),
        "{tag}: afconvert failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    parse_wav_i16(&fs::read(&wav).expect("read afconvert WAV"))
}

#[cfg(target_os = "macos")]
fn coreaudio_coder_order(layout: TestLayout) -> (Vec<usize>, usize) {
    let mode = ferrite_aac::aac_enc::channel_map::ChannelMode::from_channel_count(u32::from(
        layout.channels,
    ))
    .expect("supported layout");
    let mapping = mode.map_cfg().to_vec();
    let lfe_output = layout
        .lfe_wav
        .map(|wav| {
            mapping
                .iter()
                .position(|&mapped| mapped == wav)
                .expect("LFE WAV channel present in mapCfg")
        })
        .unwrap_or(0);
    (mapping, lfe_output)
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "requires macOS CoreAudio afconvert"]
fn coreaudio_converter_multichannel_outputs_channel_order_and_lfe() {
    for layout in TEST_LAYOUTS {
        let tag = format!("converter-coreaudio-m4a-{}", layout.label);
        let directory = TempDir::new("coreaudio-mc-m4a");
        let input = directory.join("input.wav");
        let frequencies = layout_frequencies(layout);
        write_layout_tone_wav(&input, layout, 48_000, &frequencies, false);
        let output = directory.join("out.m4a");
        let summary = convert_file_with_options(
            &input,
            &output,
            &ConvertOptions {
                format: OutputFormat::M4a,
                ..Default::default()
            },
        )
        .map(|(summary, _, _)| summary)
        .unwrap();
        let (rate, channels, decoded) = afconvert_decode(&output, &tag);
        assert_eq!(rate, 48_000, "{tag}: decoded rate");
        assert_eq!(
            channels,
            usize::from(layout.channels),
            "{tag}: decoded channels"
        );
        assert_decoded_length_tolerance(&decoded, channels, summary.encoded_frames, &tag);
        let (mapping, _) = coreaudio_coder_order(layout);
        let ratio = assert_channel_order(&decoded, channels, 48_000, &frequencies, &mapping, &tag);
        eprintln!(
            "CONVERTER_DECODE {tag}: transport=m4a decoder=coreaudio frames={} \
             mapping={mapping:?} min_tone_ratio={ratio:.2}",
            summary.encoded_frames
        );
        if let Some(lfe_wav) = layout.lfe_wav {
            let lfe_tag = format!("converter-coreaudio-m4a-lfe-{}", layout.label);
            let lfe_input = directory.join("lfe-input.wav");
            let lfe_frequencies = lfe_layout_frequencies(layout);
            write_layout_tone_wav(&lfe_input, layout, 48_000, &lfe_frequencies, false);
            let lfe_output = directory.join("lfe-out.m4a");
            let lfe_summary = convert_file_with_options(
                &lfe_input,
                &lfe_output,
                &ConvertOptions {
                    format: OutputFormat::M4a,
                    ..Default::default()
                },
            )
            .map(|(summary, _, _)| summary)
            .unwrap();
            let (_, lfe_channels, lfe_decoded) = afconvert_decode(&lfe_output, &lfe_tag);
            assert_decoded_length_tolerance(
                &lfe_decoded,
                lfe_channels,
                lfe_summary.encoded_frames,
                &lfe_tag,
            );
            let lfe_output_channel = mapping.iter().position(|&m| m == lfe_wav).unwrap();
            let (low, leak, mid_in_lfe) = assert_lfe_isolation(
                &lfe_decoded,
                layout,
                48_000,
                &lfe_frequencies,
                &mapping,
                lfe_output_channel,
                &lfe_tag,
            );
            eprintln!(
                "CONVERTER_LFE {lfe_tag}: transport=m4a decoder=coreaudio lfe_power={low:.1} \
                 max_leak_ratio={leak:.5} max_mid_in_lfe={mid_in_lfe:.5}"
            );
        }
    }

    // 44.1 kHz actual M4A outputs for the two layouts whose ASC carries
    // non-trivial configuration/rate vectors (6.1 config 11, 7.1 config 7).
    for layout in [TEST_LAYOUTS[6], TEST_LAYOUTS[7]] {
        let tag = format!("converter-coreaudio-m4a-{}-44100", layout.label);
        let directory = TempDir::new("coreaudio-mc-m4a-44k");
        let input = directory.join("input.wav");
        let frequencies = layout_frequencies(layout);
        write_layout_tone_wav(&input, layout, 44_100, &frequencies, false);
        let output = directory.join("out.m4a");
        let summary = convert_file_with_options(
            &input,
            &output,
            &ConvertOptions {
                format: OutputFormat::M4a,
                ..Default::default()
            },
        )
        .map(|(summary, _, _)| summary)
        .unwrap();
        let (rate, channels, decoded) = afconvert_decode(&output, &tag);
        assert_eq!(rate, 44_100, "{tag}: decoded rate");
        assert_eq!(
            channels,
            usize::from(layout.channels),
            "{tag}: decoded channels"
        );
        assert_decoded_length_tolerance(&decoded, channels, summary.encoded_frames, &tag);
        let (mapping, _) = coreaudio_coder_order(layout);
        let ratio = assert_channel_order(&decoded, channels, 44_100, &frequencies, &mapping, &tag);
        eprintln!(
            "CONVERTER_DECODE {tag}: transport=m4a decoder=coreaudio frames={} \
             mapping={mapping:?} min_tone_ratio={ratio:.2}",
            summary.encoded_frames
        );
    }

    for layout in TEST_LAYOUTS {
        if layout.channel_config > 7 {
            continue; // 6.1 is M4A-only
        }
        let tag = format!("converter-coreaudio-adts-{}", layout.label);
        let directory = TempDir::new("coreaudio-mc-adts");
        let input = directory.join("input.wav");
        let frequencies = layout_frequencies(layout);
        write_layout_tone_wav(&input, layout, 48_000, &frequencies, false);
        let output = directory.join("out.aac");
        let summary = convert_file_with_options(
            &input,
            &output,
            &ConvertOptions {
                format: OutputFormat::Adts,
                ..Default::default()
            },
        )
        .map(|(summary, _, _)| summary)
        .unwrap();
        let (rate, channels, decoded) = afconvert_decode(&output, &tag);
        assert_eq!(rate, 48_000, "{tag}: decoded rate");
        assert_eq!(
            channels,
            usize::from(layout.channels),
            "{tag}: decoded channels"
        );
        assert_decoded_length_tolerance(&decoded, channels, summary.encoded_frames, &tag);
        let (mapping, _) = coreaudio_coder_order(layout);
        let ratio = assert_channel_order(&decoded, channels, 48_000, &frequencies, &mapping, &tag);
        eprintln!(
            "CONVERTER_DECODE {tag}: transport=adts decoder=coreaudio frames={} \
             mapping={mapping:?} min_tone_ratio={ratio:.2}",
            summary.encoded_frames
        );
        if let Some(lfe_wav) = layout.lfe_wav {
            let lfe_tag = format!("converter-coreaudio-adts-lfe-{}", layout.label);
            let lfe_input = directory.join("lfe-input.wav");
            let lfe_frequencies = lfe_layout_frequencies(layout);
            write_layout_tone_wav(&lfe_input, layout, 48_000, &lfe_frequencies, false);
            let lfe_output = directory.join("lfe-out.aac");
            let lfe_summary = convert_file_with_options(
                &lfe_input,
                &lfe_output,
                &ConvertOptions {
                    format: OutputFormat::Adts,
                    ..Default::default()
                },
            )
            .map(|(summary, _, _)| summary)
            .unwrap();
            let (_, lfe_channels, lfe_decoded) = afconvert_decode(&lfe_output, &lfe_tag);
            assert_decoded_length_tolerance(
                &lfe_decoded,
                lfe_channels,
                lfe_summary.encoded_frames,
                &lfe_tag,
            );
            let lfe_output_channel = mapping.iter().position(|&m| m == lfe_wav).unwrap();
            let (low, leak, mid_in_lfe) = assert_lfe_isolation(
                &lfe_decoded,
                layout,
                48_000,
                &lfe_frequencies,
                &mapping,
                lfe_output_channel,
                &lfe_tag,
            );
            eprintln!(
                "CONVERTER_LFE {lfe_tag}: transport=adts decoder=coreaudio lfe_power={low:.1} \
                 max_leak_ratio={leak:.5} max_mid_in_lfe={mid_in_lfe:.5}"
            );
        }
    }
}
