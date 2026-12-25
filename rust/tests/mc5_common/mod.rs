//! Test-only fixtures and independent-decoder helpers for MC.5 validation.
//!
//! Everything here is deterministic and in-memory: per-channel tone
//! fixtures in WAV channel order, a minimal 16-bit PCM WAV parser, Goertzel
//! tone-energy analysis, temporary-file helpers for CoreAudio (`afconvert`),
//! FFmpeg/FFprobe subprocess decoding, a minimal ISO BMFF/M4A writer used to
//! present Raw access units to independent decoders with their
//! `AudioSpecificConfig`, and a helpers for the reference `aac-dec` WAV
//! output. No binary fixture files are committed.

#![allow(dead_code)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

use ferrite_aac::aac_enc::channel_map::ChannelMode;
use ferrite_aac::aac_enc::config::{
    BitrateMode, EncoderConfig, PsyEngineKind, TransportType, VbrMode, FRAME_LENGTH,
};
use ferrite_aac::aac_enc::encoder::Encoder;

/// One reachable public layout (1–8 channels).
#[derive(Clone, Copy, Debug)]
pub struct Layout {
    pub label: &'static str,
    pub channels: usize,
    pub mode: ChannelMode,
    pub channel_config: u32,
    pub lfe_wav: Option<usize>,
}

/// Public layouts in ascending channel-count order. `lfe_wav` is the WAV
/// input channel routed to the LFE element by `ChannelMode::map_cfg`.
pub const PUBLIC_LAYOUTS: [Layout; 8] = [
    Layout {
        label: "mono",
        channels: 1,
        mode: ChannelMode::Mono,
        channel_config: 1,
        lfe_wav: None,
    },
    Layout {
        label: "stereo",
        channels: 2,
        mode: ChannelMode::Stereo,
        channel_config: 2,
        lfe_wav: None,
    },
    Layout {
        label: "3.0",
        channels: 3,
        mode: ChannelMode::ThreeChannels,
        channel_config: 3,
        lfe_wav: None,
    },
    Layout {
        label: "4.0",
        channels: 4,
        mode: ChannelMode::FourChannels,
        channel_config: 4,
        lfe_wav: None,
    },
    Layout {
        label: "5.0",
        channels: 5,
        mode: ChannelMode::FiveChannels,
        channel_config: 5,
        lfe_wav: None,
    },
    Layout {
        label: "5.1",
        channels: 6,
        mode: ChannelMode::SixChannels51,
        channel_config: 6,
        lfe_wav: Some(3),
    },
    Layout {
        label: "6.1",
        channels: 7,
        mode: ChannelMode::SevenChannels61,
        channel_config: 11,
        lfe_wav: Some(3),
    },
    Layout {
        label: "7.1",
        channels: 8,
        mode: ChannelMode::EightChannels71,
        channel_config: 7,
        lfe_wav: Some(3),
    },
];

/// Layouts that support ADTS (channel configurations 1–7): all public
/// layouts except 6.1 / config 11 (D2 Raw-only).
pub fn adts_layouts() -> impl Iterator<Item = Layout> {
    PUBLIC_LAYOUTS
        .iter()
        .copied()
        .filter(|layout| layout.channel_config <= 7)
}

/// Layouts that carry an LFE element: 5.1, 6.1 and 7.1 (plus the two
/// crate-internal 8-channel aliases in unit tests).
pub fn lfe_layouts() -> impl Iterator<Item = Layout> {
    PUBLIC_LAYOUTS
        .iter()
        .copied()
        .filter(|layout| layout.lfe_wav.is_some())
}

/// Distinct mid-band tone per non-LFE WAV channel (Hz). All are well inside
/// the AAC-LC passband and are not harmonically related.
pub const MID_TONES_HZ: [f64; 8] = [420.0, 620.0, 860.0, 1120.0, 1420.0, 1760.0, 2140.0, 2540.0];

/// Distinct high-band tones for the LFE-leak fixture (Hz).
pub const LFE_OTHER_TONES_HZ: [f64; 7] = [1200.0, 1600.0, 2000.0, 2400.0, 2800.0, 3300.0, 3800.0];

/// Low-frequency tone assigned to the LFE input channel (Hz, <=120 Hz).
pub const LFE_TONE_HZ: f64 = 80.0;

/// 48 kHz fixture length: 40 frames (~0.85 s), enough steady-state samples
/// for narrow-band Goertzel analysis while staying fast in CI.
pub const FIXTURE_FRAMES: usize = 40;
pub const FIXTURE_AMP: f64 = 9_000.0;

/// Per-WAV-channel frequencies for the channel-order fixture: distinct
/// mid tones on non-LFE inputs and the low LFE tone on the LFE input (the
/// encoder's LFE lowpass would reject a mid tone, and the low tone doubles
/// as an LFE-routing check).
pub fn channel_order_frequencies(layout: Layout) -> Vec<f64> {
    let mut frequencies = vec![0.0f64; layout.channels];
    let mut next = 0usize;
    for (wav, slot) in frequencies.iter_mut().enumerate() {
        if layout.lfe_wav == Some(wav) {
            *slot = LFE_TONE_HZ;
        } else {
            *slot = MID_TONES_HZ[next];
            next += 1;
        }
    }
    frequencies
}

/// Per-WAV-channel frequencies for the LFE fixture: high-band tones on
/// every non-LFE channel, low tone on LFE.
pub fn lfe_frequencies(layout: Layout) -> Vec<f64> {
    let mut frequencies = vec![0.0f64; layout.channels];
    let mut next = 0usize;
    for (wav, slot) in frequencies.iter_mut().enumerate() {
        if layout.lfe_wav == Some(wav) {
            *slot = LFE_TONE_HZ;
        } else {
            *slot = LFE_OTHER_TONES_HZ[next];
            next += 1;
        }
    }
    frequencies
}

/// Interleaved i16 PCM in WAV channel order: each channel is a pure sine at
/// its assigned frequency.
pub fn tone_pcm(sample_rate: u32, frequencies: &[f64], frames: usize, amp: f64) -> Vec<i16> {
    let channels = frequencies.len();
    let samples = frames * FRAME_LENGTH;
    let mut pcm = vec![0i16; samples * channels];
    for n in 0..samples {
        let t = n as f64 / sample_rate as f64;
        for (c, &freq) in frequencies.iter().enumerate() {
            let sample = (std::f64::consts::TAU * freq * t).sin() * amp;
            pcm[n * channels + c] = sample.round().clamp(-32767.0, 32767.0) as i16;
        }
    }
    pcm
}

#[derive(Clone, Copy, Debug)]
pub enum RateMode {
    Vbr(VbrMode),
    Cbr(u32),
}

/// Build an `EncoderConfig` for the public matrix.
pub fn config_for(
    sample_rate: u32,
    channels: u32,
    transport: TransportType,
    engine: PsyEngineKind,
    rate: RateMode,
) -> EncoderConfig {
    let base = EncoderConfig::new(sample_rate, channels, FRAME_LENGTH, transport)
        .expect("supported test configuration");
    let configured = match rate {
        RateMode::Vbr(mode) => base.with_vbr_mode(mode),
        RateMode::Cbr(bps) => base
            .with_bitrate_mode(BitrateMode::Cbr(bps))
            .expect("supported CBR test target"),
    };
    configured.with_psy_engine(engine)
}

/// Encode through the public `Encoder` into per-frame byte vectors plus the
/// concatenated stream. Returns `(stream_bytes, frames)`.
pub fn encode_frames(
    config: EncoderConfig,
    pcm: &[i16],
    chunk_samples_per_channel: usize,
) -> (Vec<u8>, Vec<Vec<u8>>) {
    let channels = config.channels() as usize;
    let mut encoder = Encoder::new(config).expect("encoder construction");
    let mut stream = Vec::new();
    let mut frame_bytes = Vec::new();
    let chunk_len = chunk_samples_per_channel * channels;
    for chunk in pcm.chunks(chunk_len) {
        for frame in encoder.push(chunk).expect("push succeeds") {
            stream.extend_from_slice(frame.bytes());
            frame_bytes.push(frame.bytes().to_vec());
        }
    }
    for frame in encoder.flush().expect("flush succeeds") {
        stream.extend_from_slice(frame.bytes());
        frame_bytes.push(frame.bytes().to_vec());
    }
    assert!(encoder.is_finished(), "encoder must finish after flush");
    (stream, frame_bytes)
}

pub fn encode_all(config: EncoderConfig, pcm: &[i16]) -> (Vec<u8>, Vec<Vec<u8>>) {
    encode_frames(config, pcm, usize::MAX / 8)
}

static UNIQUE: AtomicU64 = AtomicU64::new(0);

/// Unique scratch path in the session/system temp directory.
pub fn temp_path(tag: &str, extension: &str) -> PathBuf {
    let id = UNIQUE.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!(
        "ferrite_mc5_{}_{}_{}.{}",
        std::process::id(),
        id,
        tag,
        extension
    ))
}

fn finish_cleanup(paths: &[&Path]) {
    for path in paths {
        let _ = fs::remove_file(path);
    }
}

fn assert_command_success(tag: &str, tool: &str, output: &std::process::Output) {
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "{tag}: {tool} failed (status {:?}): {stderr}",
        output.status.code()
    );
}

/// Decode an ADTS stream with FFmpeg and return interleaved i16 PCM.
pub fn decode_adts_ffmpeg(adts: &[u8], tag: &str) -> Vec<i16> {
    assert!(!adts.is_empty(), "{tag}: empty ADTS stream");
    let aac = temp_path(tag, "aac");
    let raw = temp_path(tag, "s16le");
    let _ = fs::remove_file(&raw);
    fs::write(&aac, adts).expect("write ADTS input");
    let output = Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-strict", "strict", "-i"])
        .arg(&aac)
        .args(["-f", "s16le", "-acodec", "pcm_s16le"])
        .arg(&raw)
        .output()
        .expect("ffmpeg must be on PATH for MC.5 decoder tests");
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    finish_cleanup(&[&aac]);
    assert_command_success(tag, "ffmpeg", &output);
    assert!(
        stderr.is_empty(),
        "{tag}: ffmpeg reported decode errors: {stderr}"
    );
    let bytes = fs::read(&raw).expect("read decoded PCM");
    finish_cleanup(&[&raw]);
    le_bytes_to_i16(&bytes, tag)
}

/// Decode a minimal M4A container carrying Raw access units with FFmpeg.
pub fn decode_m4a_ffmpeg(m4a: &[u8], tag: &str) -> Vec<i16> {
    assert!(!m4a.is_empty(), "{tag}: empty M4A stream");
    let input = temp_path(tag, "m4a");
    let raw = temp_path(tag, "s16le");
    let _ = fs::remove_file(&raw);
    fs::write(&input, m4a).expect("write M4A input");
    let output = Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-strict", "strict", "-i"])
        .arg(&input)
        .args(["-f", "s16le", "-acodec", "pcm_s16le"])
        .arg(&raw)
        .output()
        .expect("ffmpeg must be on PATH for MC.5 decoder tests");
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    finish_cleanup(&[&input]);
    assert_command_success(tag, "ffmpeg", &output);
    assert!(
        stderr.is_empty(),
        "{tag}: ffmpeg reported decode errors: {stderr}"
    );
    let bytes = fs::read(&raw).expect("read decoded PCM");
    finish_cleanup(&[&raw]);
    le_bytes_to_i16(&bytes, tag)
}

fn le_bytes_to_i16(bytes: &[u8], tag: &str) -> Vec<i16> {
    assert_eq!(bytes.len() % 2, 0, "{tag}: decoded PCM byte count");
    bytes
        .chunks_exact(2)
        .map(|pair| i16::from_le_bytes([pair[0], pair[1]]))
        .collect()
}

/// Probe an audio file with FFprobe and require the expected AAC-LC stream
/// parameters.
pub fn probe_with_ffprobe(path: &Path, tag: &str, sample_rate: u32, channels: usize) {
    let output = Command::new("ffprobe")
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
        .expect("ffprobe must be on PATH for MC.5 decoder tests");
    assert_command_success(tag, "ffprobe", &output);
    let text = String::from_utf8_lossy(&output.stdout);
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

/// Parse a 16-bit PCM WAV file (plain PCM or WAVE_FORMAT_EXTENSIBLE).
pub fn parse_wav_i16(bytes: &[u8]) -> (u32, usize, Vec<i16>) {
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
    let pcm = le_bytes_to_i16(data, "wav");
    (sample_rate, channels, pcm)
}

/// Decode an ADTS stream with macOS CoreAudio (`afconvert`) to WAV.
pub fn decode_adts_coreaudio(adts: &[u8], tag: &str) -> (u32, usize, Vec<i16>) {
    assert!(!adts.is_empty(), "{tag}: empty ADTS stream");
    let aac = temp_path(tag, "aac");
    let wav = temp_path(tag, "wav");
    let _ = fs::remove_file(&wav);
    fs::write(&aac, adts).expect("write ADTS input");
    let output = Command::new("afconvert")
        .args(["-f", "WAVE", "-d", "LEI16"])
        .arg(&aac)
        .arg(&wav)
        .output()
        .expect("afconvert must be on PATH for CoreAudio validation tests");
    finish_cleanup(&[&aac]);
    assert_command_success(tag, "afconvert", &output);
    let bytes = fs::read(&wav).unwrap_or_else(|e| panic!("{tag}: read afconvert WAV ({e})"));
    finish_cleanup(&[&wav]);
    parse_wav_i16(&bytes)
}

/// Decode a minimal M4A container with macOS CoreAudio (`afconvert`).
pub fn decode_m4a_coreaudio(m4a: &[u8], tag: &str) -> (u32, usize, Vec<i16>) {
    assert!(!m4a.is_empty(), "{tag}: empty M4A stream");
    let input = temp_path(tag, "m4a");
    let wav = temp_path(tag, "wav");
    let _ = fs::remove_file(&wav);
    fs::write(&input, m4a).expect("write M4A input");
    let output = Command::new("afconvert")
        .args(["-f", "WAVE", "-d", "LEI16"])
        .arg(&input)
        .arg(&wav)
        .output()
        .expect("afconvert must be on PATH for CoreAudio validation tests");
    finish_cleanup(&[&input]);
    assert_command_success(tag, "afconvert", &output);
    let bytes = fs::read(&wav).unwrap_or_else(|e| panic!("{tag}: read afconvert WAV ({e})"));
    finish_cleanup(&[&wav]);
    parse_wav_i16(&bytes)
}

/// Decode an ADTS stream with the reference FDK-lineage `aac-dec` binary
/// (gated on `AAC_DEC_BIN`), returning the parsed WAV.
pub fn decode_adts_aac_dec(adts: &[u8], tag: &str) -> (u32, usize, Vec<i16>) {
    let bin = std::env::var("AAC_DEC_BIN").expect(
        "MC.5 reference decode requires AAC_DEC_BIN; run in decode-validation CI or provide the reference aac-dec binary",
    );
    assert!(Path::new(&bin).is_file(), "AAC_DEC_BIN={bin} is not a file");
    let aac = temp_path(tag, "aac");
    let wav = temp_path(tag, "wav");
    let _ = fs::remove_file(&wav);
    fs::write(&aac, adts).expect("write ADTS input");
    let output = Command::new(&bin)
        .arg(&aac)
        .arg(&wav)
        .output()
        .expect("run reference aac-dec");
    finish_cleanup(&[&aac]);
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(
        output.status.success(),
        "{tag}: reference aac-dec rejected the stream (status {:?}): {stderr}",
        output.status.code()
    );
    assert!(
        stderr.is_empty(),
        "{tag}: reference aac-dec reported errors: {stderr}"
    );
    let bytes = fs::read(&wav).unwrap_or_else(|e| panic!("{tag}: read aac-dec WAV ({e})"));
    finish_cleanup(&[&wav]);
    parse_wav_i16(&bytes)
}

/// Goertzel tone power at `freq` over `samples`: |sum x[n] e^{-jwt}|^2 / N^2.
/// For a pure sine of amplitude A this is A^2 / 4.
pub fn goertzel_power(samples: &[f64], sample_rate: u32, freq: f64) -> f64 {
    let n = samples.len();
    assert!(n > 0, "empty analysis window");
    let omega = std::f64::consts::TAU * freq / sample_rate as f64;
    let coeff = 2.0 * omega.cos();
    let (mut s1, mut s2) = (0.0f64, 0.0f64);
    for &x in samples {
        let s0 = x + coeff * s1 - s2;
        s2 = s1;
        s1 = s0;
    }
    let power = s1 * s1 + s2 * s2 - coeff * s1 * s2;
    power / (n as f64 * n as f64)
}

/// Deinterleave decoded interleaved i16 PCM into per-channel interior
/// sample windows (trimming codec/decoder delay and tail).
pub fn interior_channels(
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
        for (c, slot) in out.iter_mut().enumerate() {
            slot.push(decoded[frame * channels + c] as f64);
        }
    }
    out
}

pub fn rms(samples: &[f64]) -> f64 {
    let energy: f64 = samples.iter().map(|x| x * x).sum();
    (energy / samples.len() as f64).sqrt()
}

/// Verify the decoded per-channel waveform energy and channel routing.
///
/// `expected_tone_for_output[out_ch]` names the WAV input channel index
/// whose tone must dominate decoded output channel `out_ch`. Returns the
/// minimum (dominant / strongest-other) power ratio observed.
pub fn assert_channel_order(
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
                "{tag} out ch{out_ch}: decoded RMS {level:.1} too low (silent/attenuated)"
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
                "{tag} out ch{out_ch}: expected WAV tone {expected} ({:.0} Hz) power {expected_power:.1}, ratio {ratio:.2}, powers={powers:?}",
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

/// Verify LFE content and isolation.
///
/// `expected_tone_for_output[out_ch]` names the WAV input channel whose
/// tone (or LFE low tone) must appear in decoded output channel
/// `out_ch`; `lfe_output_channel` is the decoded output position carrying
/// the LFE signal. Returns `(lfe_low_power, max_lfe_leak_ratio,
/// max_mid_in_lfe_ratio)` for evidence logging.
pub fn assert_lfe_isolation(
    decoded: &[i16],
    layout: Layout,
    sample_rate: u32,
    frequencies: &[f64],
    expected_tone_for_output: &[usize],
    lfe_output_channel: usize,
    tag: &str,
) -> (f64, f64, f64) {
    let channels = layout.channels;
    let lfe_wav = layout.lfe_wav.expect("layout has LFE");
    assert_eq!(frequencies[lfe_wav], LFE_TONE_HZ);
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
            "{tag} out ch{out_ch}: decoded RMS {level:.1} too low"
        );
        let low_power = goertzel_power(window, sample_rate, LFE_TONE_HZ);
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
                "{tag}: LFE channel low-frequency power {low_power:.1} too low (80 Hz lost)"
            );
            for &(wav, mid_power) in &mid_powers {
                let ratio = mid_power / low_power.max(1e-12);
                max_mid_in_lfe_ratio = max_mid_in_lfe_ratio.max(ratio);
                assert!(
                    ratio < 0.05,
                    "{tag}: non-LFE tone wav{wav} ({:.0} Hz) leaked into LFE (power {mid_power:.1} vs low {low_power:.1}, ratio {ratio:.4})",
                    frequencies[wav]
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
                "{tag} out ch{out_ch}: LFE 80 Hz leaked into non-LFE channel (low {low_power:.1} vs own {own_power:.1}, ratio {leak_ratio:.4})"
            );
            let other_mid_max = mid_powers
                .iter()
                .filter(|&&(wav, _)| wav != expected_wav)
                .map(|&(_, p)| p)
                .fold(0.0f64, f64::max);
            assert!(
                own_power > 10.0 * other_mid_max.max(1e-12),
                "{tag} out ch{out_ch}: own tone not dominant over other mid tones (own {own_power:.1}, other max {other_mid_max:.1})"
            );
        }
    }
    (lfe_low_power, max_leak_ratio, max_mid_in_lfe_ratio)
}

/// Check the decoded frame/sample count against the encoder's expected
/// output frame count. Decoders may apply container priming trim (macOS
/// CoreAudio trims 2112 samples from M4A) or add a small tail, so allow a
/// four-frame tolerance while still catching truncation or wrong channel
/// counts (which shift the total by `channels` multiples and are also
/// checked directly from the WAV header/decoded length).
pub fn assert_decoded_length(decoded: &[i16], channels: usize, emitted_frames: usize, tag: &str) {
    assert_eq!(
        decoded.len() % channels,
        0,
        "{tag}: decoded sample count not divisible by channels"
    );
    let got_frames = decoded.len() / channels;
    let want_frames = emitted_frames * FRAME_LENGTH;
    let diff = got_frames.abs_diff(want_frames);
    assert!(
        diff <= 4 * FRAME_LENGTH,
        "{tag}: decoded frames {got_frames} vs expected {want_frames} (emitted {emitted_frames}, diff {diff})"
    );
}

/// Minimal ISO BMFF (M4A) muxer for presenting Raw access units +
/// `AudioSpecificConfig` to independent decoders. One `mp4a` track, one
/// sample per access unit, 1024-sample duration per sample.
pub fn build_m4a(frames: &[Vec<u8>], sample_rate: u32, channels: u16, asc: [u8; 2]) -> Vec<u8> {
    assert!(!frames.is_empty(), "M4A needs at least one frame");
    let sample_count = frames.len() as u32;
    let total_samples = sample_count * FRAME_LENGTH as u32;

    let ftyp = box_bytes(
        b"ftyp",
        &[
            b"M4A ".as_slice(),
            &0u32.to_be_bytes(),
            b"M4A ".as_slice(),
            b"isom".as_slice(),
            b"mp42".as_slice(),
        ]
        .concat(),
    );

    let mut mdat_payload = Vec::new();
    for frame in frames {
        mdat_payload.extend_from_slice(frame);
    }
    let mdat = box_bytes(b"mdat", &mdat_payload);
    let mdat_data_offset = (ftyp.len() + 8) as u32;

    let mut mvhd_body = Vec::new();
    mvhd_body.extend_from_slice(&0u32.to_be_bytes()); // creation
    mvhd_body.extend_from_slice(&0u32.to_be_bytes()); // modification
    mvhd_body.extend_from_slice(&sample_rate.to_be_bytes()); // timescale
    mvhd_body.extend_from_slice(&total_samples.to_be_bytes()); // duration
    mvhd_body.extend_from_slice(&0x0001_0000u32.to_be_bytes()); // rate 1.0
    mvhd_body.extend_from_slice(&0x0100u16.to_be_bytes()); // volume 1.0
    mvhd_body.extend_from_slice(&0u16.to_be_bytes()); // reserved
    mvhd_body.extend_from_slice(&[0u8; 8]); // reserved
    mvhd_body.extend_from_slice(&matrix_identity());
    mvhd_body.extend_from_slice(&[0u8; 24]); // pre_defined
    mvhd_body.extend_from_slice(&2u32.to_be_bytes()); // next_track_ID
    let mvhd = full_box_bytes(b"mvhd", 0, 0, &mvhd_body);

    let mut tkhd_body = Vec::new();
    tkhd_body.extend_from_slice(&0u32.to_be_bytes()); // creation
    tkhd_body.extend_from_slice(&0u32.to_be_bytes()); // modification
    tkhd_body.extend_from_slice(&1u32.to_be_bytes()); // track_ID
    tkhd_body.extend_from_slice(&0u32.to_be_bytes()); // reserved
    tkhd_body.extend_from_slice(&total_samples.to_be_bytes()); // duration
    tkhd_body.extend_from_slice(&[0u8; 8]); // reserved
    tkhd_body.extend_from_slice(&0i16.to_be_bytes()); // layer
    tkhd_body.extend_from_slice(&0i16.to_be_bytes()); // alternate_group
    tkhd_body.extend_from_slice(&0x0100i16.to_be_bytes()); // volume
    tkhd_body.extend_from_slice(&0i16.to_be_bytes()); // reserved
    tkhd_body.extend_from_slice(&matrix_identity());
    tkhd_body.extend_from_slice(&0u32.to_be_bytes()); // width
    tkhd_body.extend_from_slice(&0u32.to_be_bytes()); // height
    let tkhd = full_box_bytes(b"tkhd", 0, 0x0000_0007, &tkhd_body);

    let mut mdhd_body = Vec::new();
    mdhd_body.extend_from_slice(&0u32.to_be_bytes()); // creation
    mdhd_body.extend_from_slice(&0u32.to_be_bytes()); // modification
    mdhd_body.extend_from_slice(&sample_rate.to_be_bytes()); // timescale
    mdhd_body.extend_from_slice(&total_samples.to_be_bytes()); // duration
    mdhd_body.extend_from_slice(&0x55c4u16.to_be_bytes()); // language "und"
    mdhd_body.extend_from_slice(&0u16.to_be_bytes()); // pre_defined
    let mdhd = full_box_bytes(b"mdhd", 0, 0, &mdhd_body);

    let mut hdlr_body = Vec::new();
    hdlr_body.extend_from_slice(&0u32.to_be_bytes()); // pre_defined
    hdlr_body.extend_from_slice(b"soun"); // handler_type
    hdlr_body.extend_from_slice(&[0u8; 12]); // reserved
    hdlr_body.extend_from_slice(b"SoundHandler\0");
    let hdlr = full_box_bytes(b"hdlr", 0, 0, &hdlr_body);

    let smhd = full_box_bytes(b"smhd", 0, 0, &[0u8; 4]);

    let url = full_box_bytes(b"url ", 0, 0x0000_0001, &[]);
    let mut dref_body = Vec::new();
    dref_body.extend_from_slice(&1u32.to_be_bytes());
    dref_body.extend_from_slice(&url);
    let dref = full_box_bytes(b"dref", 0, 0, &dref_body);
    let dinf = box_bytes(b"dinf", &dref);

    let esds = build_esds(asc);
    let mut mp4a_body = Vec::new();
    mp4a_body.extend_from_slice(&[0u8; 6]); // reserved
    mp4a_body.extend_from_slice(&1u16.to_be_bytes()); // data_reference_index
    mp4a_body.extend_from_slice(&0u16.to_be_bytes()); // version
    mp4a_body.extend_from_slice(&0u16.to_be_bytes()); // revision
    mp4a_body.extend_from_slice(&0u32.to_be_bytes()); // vendor
    mp4a_body.extend_from_slice(&channels.to_be_bytes());
    mp4a_body.extend_from_slice(&16u16.to_be_bytes()); // samplesize
    mp4a_body.extend_from_slice(&0u16.to_be_bytes()); // pre_defined
    mp4a_body.extend_from_slice(&0u16.to_be_bytes()); // reserved
    mp4a_body.extend_from_slice(&(sample_rate << 16).to_be_bytes());
    mp4a_body.extend_from_slice(&esds);
    let mp4a = box_bytes(b"mp4a", &mp4a_body);

    let mut stsd_body = Vec::new();
    stsd_body.extend_from_slice(&1u32.to_be_bytes());
    stsd_body.extend_from_slice(&mp4a);
    let stsd = full_box_bytes(b"stsd", 0, 0, &stsd_body);

    let mut stts_body = Vec::new();
    stts_body.extend_from_slice(&1u32.to_be_bytes());
    stts_body.extend_from_slice(&sample_count.to_be_bytes());
    stts_body.extend_from_slice(&(FRAME_LENGTH as u32).to_be_bytes());
    let stts = full_box_bytes(b"stts", 0, 0, &stts_body);

    let mut stsc_body = Vec::new();
    stsc_body.extend_from_slice(&1u32.to_be_bytes());
    stsc_body.extend_from_slice(&1u32.to_be_bytes()); // first_chunk
    stsc_body.extend_from_slice(&sample_count.to_be_bytes()); // samples_per_chunk
    stsc_body.extend_from_slice(&1u32.to_be_bytes()); // sample_description_index
    let stsc = full_box_bytes(b"stsc", 0, 0, &stsc_body);

    let mut stsz_body = Vec::new();
    stsz_body.extend_from_slice(&0u32.to_be_bytes()); // sample_size (variable)
    stsz_body.extend_from_slice(&sample_count.to_be_bytes());
    for frame in frames {
        stsz_body.extend_from_slice(&(frame.len() as u32).to_be_bytes());
    }
    let stsz = full_box_bytes(b"stsz", 0, 0, &stsz_body);

    let mut stco_body = Vec::new();
    stco_body.extend_from_slice(&1u32.to_be_bytes());
    stco_body.extend_from_slice(&mdat_data_offset.to_be_bytes());
    let stco = full_box_bytes(b"stco", 0, 0, &stco_body);

    let mut stbl_payload = Vec::new();
    stbl_payload.extend_from_slice(&stsd);
    stbl_payload.extend_from_slice(&stts);
    stbl_payload.extend_from_slice(&stsc);
    stbl_payload.extend_from_slice(&stsz);
    stbl_payload.extend_from_slice(&stco);
    let stbl = box_bytes(b"stbl", &stbl_payload);

    let mut minf_payload = Vec::new();
    minf_payload.extend_from_slice(&smhd);
    minf_payload.extend_from_slice(&dinf);
    minf_payload.extend_from_slice(&stbl);
    let minf = box_bytes(b"minf", &minf_payload);

    let mut mdia_payload = Vec::new();
    mdia_payload.extend_from_slice(&mdhd);
    mdia_payload.extend_from_slice(&hdlr);
    mdia_payload.extend_from_slice(&minf);
    let mdia = box_bytes(b"mdia", &mdia_payload);

    let mut trak_payload = Vec::new();
    trak_payload.extend_from_slice(&tkhd);
    trak_payload.extend_from_slice(&mdia);
    let trak = box_bytes(b"trak", &trak_payload);

    let mut moov_payload = Vec::new();
    moov_payload.extend_from_slice(&mvhd);
    moov_payload.extend_from_slice(&trak);
    let moov = box_bytes(b"moov", &moov_payload);

    let mut out = Vec::new();
    out.extend_from_slice(&ftyp);
    out.extend_from_slice(&mdat);
    out.extend_from_slice(&moov);
    out
}

fn matrix_identity() -> [u8; 36] {
    let values: [u32; 9] = [0x0001_0000, 0, 0, 0, 0x0001_0000, 0, 0, 0, 0x4000_0000];
    let mut out = [0u8; 36];
    for (i, v) in values.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&v.to_be_bytes());
    }
    out
}

fn box_bytes(kind: &[u8; 4], payload: &[u8]) -> Vec<u8> {
    let size = (8 + payload.len()) as u32;
    let mut out = Vec::with_capacity(size as usize);
    out.extend_from_slice(&size.to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(payload);
    out
}

fn full_box_bytes(kind: &[u8; 4], version: u8, flags: u32, payload: &[u8]) -> Vec<u8> {
    let mut body = Vec::with_capacity(4 + payload.len());
    let vf = ((version as u32) << 24) | (flags & 0x00FF_FFFF);
    body.extend_from_slice(&vf.to_be_bytes());
    body.extend_from_slice(payload);
    box_bytes(kind, &body)
}

fn descriptor_bytes(tag: u8, payload: &[u8]) -> Vec<u8> {
    let mut out = vec![tag];
    let len = payload.len();
    if len < 0x80 {
        out.push(len as u8);
    } else {
        out.push(0x80 | ((len >> 21) & 0x7f) as u8);
        out.push(0x80 | ((len >> 14) & 0x7f) as u8);
        out.push(0x80 | ((len >> 7) & 0x7f) as u8);
        out.push((len & 0x7f) as u8);
    }
    out.extend_from_slice(payload);
    out
}

fn build_esds(asc: [u8; 2]) -> Vec<u8> {
    let mut dec_specific = Vec::new();
    dec_specific.extend_from_slice(&asc);
    let dec_specific = descriptor_bytes(0x05, &dec_specific);

    let mut dec_config = Vec::new();
    dec_config.push(0x40); // objectTypeIndication: MPEG-4 Audio
    dec_config.push(0x15); // streamType audio (0x05 << 2) | upstream=0 | reserved=1
    dec_config.extend_from_slice(&[0, 0, 0]); // bufferSizeDB
    dec_config.extend_from_slice(&0u32.to_be_bytes()); // maxBitrate
    dec_config.extend_from_slice(&0u32.to_be_bytes()); // avgBitrate
    dec_config.extend_from_slice(&dec_specific);
    let dec_config = descriptor_bytes(0x04, &dec_config);

    let sl_config = descriptor_bytes(0x06, &[0x02]);

    let mut es = Vec::new();
    es.extend_from_slice(&0u16.to_be_bytes()); // ES_ID
    es.push(0); // flags
    es.extend_from_slice(&dec_config);
    es.extend_from_slice(&sl_config);
    let es = descriptor_bytes(0x03, &es);

    full_box_bytes(b"esds", 0, 0, &es)
}
