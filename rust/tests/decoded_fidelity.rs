//! Decoded-waveform fidelity regressions.
//!
//! These tests are deliberately decoder-in-the-loop: encode through the
//! public `Encoder` API, decode the emitted ADTS stream with an independent
//! FFmpeg build, align the documented encoder delay (`encoder_delay()`), and
//! compare every interior 1024-sample frame against the source waveform. The
//! former Q31 low-bandwidth defect emitted structurally valid ADTS whose short
//! frames carried a zeroed spectrum (some frames decoded to exact digital
//! silence), so shape-only checks cannot catch it.
//!
//! One test is marked `#[ignore]` because it requires `ffmpeg` on `PATH`; CI's
//! ffmpeg job runs it explicitly. When run, a missing decoder or a non-empty
//! FFmpeg error stream fails loudly — this test never degrades to a skip.

use std::fs;
use std::path::PathBuf;
use std::process::Command;

use ferrite_aac::aac_enc::config::{
    BitrateMode, EncoderConfig, PsyEngineKind, TransportType, VbrMode, FRAME_LENGTH,
};
use ferrite_aac::aac_enc::encoder::Encoder;

/// A frame whose decoded RMS amplitude ratio or waveform correlation falls
/// below this is a dropout/attenuation regression, not ordinary codec noise.
const MIN_RMS_RATIO: f64 = 0.6;
const MIN_CORRELATION: f64 = 0.6;

#[derive(Clone, Copy)]
enum RateMode {
    Vbr(VbrMode),
    Cbr(u32),
}

struct Case {
    tag: &'static str,
    sample_rate: u32,
    channels: usize,
    engine: PsyEngineKind,
    mode: RateMode,
    frames: usize,
}

/// Deterministic transient-rich programme: a quiet tonal bed with a sharp,
/// decaying multi-tone attack every sixth frame. Each attack drives the block
/// switcher through Start -> Short -> Stop, ensuring short blocks are
/// exercised throughout the stream (not just at the initial onset).
fn programme(sample_rate: u32, channels: usize, frames: usize) -> Vec<i16> {
    let samples = frames * FRAME_LENGTH;
    let mut pcm = vec![0i16; samples * channels];
    for frame in 0..frames {
        for n in 0..FRAME_LENGTH {
            let index = frame * FRAME_LENGTH + n;
            let t = index as f64 / sample_rate as f64;
            let base_l = (std::f64::consts::TAU * 220.0 * t).sin() * 0.07
                + (std::f64::consts::TAU * 660.0 * t).sin() * 0.04;
            let base_r = (std::f64::consts::TAU * 330.0 * t).sin() * 0.07
                + (std::f64::consts::TAU * 880.0 * t).sin() * 0.04;
            let burst = if frame % 6 == 0 && n < 160 {
                let env = 1.0 - n as f64 / 160.0;
                ((std::f64::consts::TAU * 1800.0 * t + 0.5).sin()
                    + (std::f64::consts::TAU * 4200.0 * t + 0.3).sin() * 0.7
                    + (std::f64::consts::TAU * 8000.0 * t + 0.7).sin() * 0.4)
                    * 0.28
                    * env
            } else {
                0.0
            };
            let l = ((base_l + burst) * 26_000.0).clamp(-32_767.0, 32_767.0);
            let r = ((base_r - burst) * 26_000.0).clamp(-32_767.0, 32_767.0);
            let out = &mut pcm[index * channels..(index + 1) * channels];
            out[0] = l as i16;
            if channels == 2 {
                out[1] = r as i16;
            }
        }
    }
    pcm
}

fn config_for_parts(
    sample_rate: u32,
    channels: usize,
    engine: PsyEngineKind,
    mode: RateMode,
) -> EncoderConfig {
    let base = EncoderConfig::new(
        sample_rate,
        channels as u32,
        FRAME_LENGTH,
        TransportType::Adts,
    )
    .expect("supported test configuration");
    let configured = match mode {
        RateMode::Vbr(mode) => base.with_vbr_mode(mode),
        RateMode::Cbr(bps) => base
            .with_bitrate_mode(BitrateMode::Cbr(bps))
            .expect("supported CBR target"),
    };
    configured.with_psy_engine(engine)
}

fn config_for(case: &Case) -> EncoderConfig {
    config_for_parts(case.sample_rate, case.channels, case.engine, case.mode)
}

fn encode_all(config: EncoderConfig, pcm: &[i16]) -> (Vec<u8>, usize) {
    let mut encoder = Encoder::new(config).expect("encoder construction");
    let mut bytes = Vec::new();
    let mut frame_count = 0usize;
    for frame in encoder.push(pcm).expect("push succeeds") {
        bytes.extend_from_slice(frame.bytes());
        frame_count += 1;
    }
    for frame in encoder.flush().expect("flush succeeds") {
        bytes.extend_from_slice(frame.bytes());
        frame_count += 1;
    }
    assert!(encoder.is_finished(), "encoder must finish after flush");
    (bytes, frame_count)
}

fn decode_with_ffmpeg(aac_bytes: &[u8], tag: &str) -> Vec<i16> {
    let dir = std::env::temp_dir();
    let unique = format!("ferrite_decoded_fidelity_{}_{}", std::process::id(), tag);
    let aac: PathBuf = dir.join(format!("{unique}.aac"));
    let raw: PathBuf = dir.join(format!("{unique}.s16le"));
    let _ = fs::remove_file(&raw);
    fs::write(&aac, aac_bytes).expect("write ADTS stream");

    let output = Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-i"])
        .arg(&aac)
        .args(["-f", "s16le", "-acodec", "pcm_s16le"])
        .arg(&raw)
        .output()
        .expect("ffmpeg must be available on PATH for decoded-waveform fidelity tests");
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    let _ = fs::remove_file(&aac);
    assert!(
        output.status.success(),
        "{tag}: ffmpeg decode failed (status {:?}): {stderr}",
        output.status.code()
    );
    assert!(
        stderr.is_empty(),
        "{tag}: ffmpeg reported decode errors: {stderr}"
    );
    let bytes = fs::read(&raw).expect("read decoded PCM");
    let _ = fs::remove_file(&raw);
    assert_eq!(bytes.len() % 2, 0, "{tag}: decoded PCM byte count");
    bytes
        .chunks_exact(2)
        .map(|pair| i16::from_le_bytes([pair[0], pair[1]]))
        .collect()
}

fn assert_fidelity_with_config(
    tag: &str,
    channels: usize,
    config: EncoderConfig,
    input_frames: usize,
    pcm: &[i16],
) {
    let delay = config.encoder_delay();
    let (adts, emitted_frames) = encode_all(config, pcm);
    assert!(emitted_frames > 0, "{tag}: no ADTS frames emitted");
    let decoded = decode_with_ffmpeg(&adts, tag);
    let expected_samples = emitted_frames * FRAME_LENGTH * channels;
    assert_eq!(
        decoded.len(),
        expected_samples,
        "{tag}: decoded sample count (ADTS stream should decode every frame)"
    );

    let mut worst_ratio = f64::INFINITY;
    let mut worst_ratio_at = (0usize, 0usize);
    let mut worst_corr = f64::INFINITY;
    let mut worst_corr_at = (0usize, 0usize);
    let mut checked = 0usize;

    // Skip the first and last source frames: their windows overlap priming /
    // flush padding and are not interior frames of the encoded signal.
    for frame in 1..input_frames.saturating_sub(1) {
        let source_base = frame * FRAME_LENGTH;
        let decoded_base = (source_base + delay) * channels;
        assert!(
            decoded_base + FRAME_LENGTH * channels <= decoded.len(),
            "{tag} frame {frame}: decoded stream too short for alignment"
        );
        for channel in 0..channels {
            let (mut ref_energy, mut dec_energy, mut dot) = (0.0f64, 0.0f64, 0.0f64);
            for i in 0..FRAME_LENGTH {
                let reference = pcm[(source_base + i) * channels + channel] as f64;
                let decoded_sample = decoded[(source_base + delay + i) * channels + channel] as f64;
                ref_energy += reference * reference;
                dec_energy += decoded_sample * decoded_sample;
                dot += reference * decoded_sample;
            }
            // Only non-silent source frames carry a meaningful ratio.
            assert!(
                ref_energy > 1e6,
                "{tag} frame {frame} ch{channel}: programme unexpectedly silent"
            );
            let ratio = (dec_energy / ref_energy).sqrt();
            let corr = if dec_energy > 0.0 {
                dot / (ref_energy * dec_energy).sqrt()
            } else {
                0.0
            };
            checked += 1;
            if ratio < worst_ratio {
                worst_ratio = ratio;
                worst_ratio_at = (frame, channel);
            }
            if corr < worst_corr {
                worst_corr = corr;
                worst_corr_at = (frame, channel);
            }
            assert!(
                ratio >= MIN_RMS_RATIO,
                "{tag} frame {frame} ch{channel}: decoded RMS ratio {ratio:.3} < {MIN_RMS_RATIO} \
                 (dropout/attenuation regression)"
            );
            assert!(
                corr >= MIN_CORRELATION,
                "{tag} frame {frame} ch{channel}: waveform correlation {corr:.3} < \
                 {MIN_CORRELATION} (dropout/attenuation regression)"
            );
        }
    }
    assert!(checked > 0, "{tag}: no interior frames checked");
    eprintln!(
        "DECODED_FIDELITY {tag}: frames={input_frames} checked={checked} \
         min_ratio={worst_ratio:.3}@f{}ch{} min_corr={worst_corr:.3}@f{}ch{} bytes={}",
        worst_ratio_at.0,
        worst_ratio_at.1,
        worst_corr_at.0,
        worst_corr_at.1,
        adts.len()
    );
}

fn assert_case_fidelity(case: &Case) {
    let pcm = programme(case.sample_rate, case.channels, case.frames);
    assert_fidelity_with_config(case.tag, case.channels, config_for(case), case.frames, &pcm);
}

#[test]
#[ignore = "requires ffmpeg on PATH"]
fn q31_low_bandwidth_decoded_waveforms_do_not_drop_out() {
    let cases = [
        Case {
            tag: "q31-48k-stereo-vbr1",
            sample_rate: 48_000,
            channels: 2,
            engine: PsyEngineKind::Q31,
            mode: RateMode::Vbr(VbrMode::Vbr1),
            frames: 96,
        },
        Case {
            tag: "q31-48k-stereo-vbr2",
            sample_rate: 48_000,
            channels: 2,
            engine: PsyEngineKind::Q31,
            mode: RateMode::Vbr(VbrMode::Vbr2),
            frames: 96,
        },
        Case {
            tag: "q31-48k-stereo-vbr3",
            sample_rate: 48_000,
            channels: 2,
            engine: PsyEngineKind::Q31,
            mode: RateMode::Vbr(VbrMode::Vbr3),
            frames: 96,
        },
        Case {
            tag: "q31-48k-stereo-vbr4",
            sample_rate: 48_000,
            channels: 2,
            engine: PsyEngineKind::Q31,
            mode: RateMode::Vbr(VbrMode::Vbr4),
            frames: 96,
        },
        Case {
            tag: "q31-48k-stereo-cbr64",
            sample_rate: 48_000,
            channels: 2,
            engine: PsyEngineKind::Q31,
            mode: RateMode::Cbr(64_000),
            frames: 96,
        },
        Case {
            tag: "q31-48k-stereo-cbr128",
            sample_rate: 48_000,
            channels: 2,
            engine: PsyEngineKind::Q31,
            mode: RateMode::Cbr(128_000),
            frames: 96,
        },
        Case {
            tag: "q31-48k-mono-vbr1",
            sample_rate: 48_000,
            channels: 1,
            engine: PsyEngineKind::Q31,
            mode: RateMode::Vbr(VbrMode::Vbr1),
            frames: 64,
        },
        Case {
            tag: "q31-44k-stereo-vbr1",
            sample_rate: 44_100,
            channels: 2,
            engine: PsyEngineKind::Q31,
            mode: RateMode::Vbr(VbrMode::Vbr1),
            frames: 64,
        },
        Case {
            tag: "q31-44k-mono-vbr1",
            sample_rate: 44_100,
            channels: 1,
            engine: PsyEngineKind::Q31,
            mode: RateMode::Vbr(VbrMode::Vbr1),
            frames: 64,
        },
    ];
    for case in &cases {
        assert_case_fidelity(case);
    }
}

struct XorShift(u64);

impl XorShift {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
}

/// Pseudo-random transient-rich programme for the decoder-in-the-loop
/// property matrix. The deterministic PRNG varies tones, amplitudes, burst
/// placement/length, and phase per seed while keeping every interior frame
/// clearly non-silent.
fn property_programme(sample_rate: u32, channels: usize, frames: usize, seed: u64) -> Vec<i16> {
    let mut rng = XorShift(seed | 1);
    let f_l = 110.0 + (rng.next() % 440) as f64;
    let f_r = 110.0 + (rng.next() % 440) as f64;
    let f_burst = 1_200.0 + (rng.next() % 4_000) as f64;
    let a_l = 0.04 + (rng.next() % 90) as f64 / 1_000.0;
    let a_r = 0.04 + (rng.next() % 90) as f64 / 1_000.0;
    let phase = (rng.next() % 628) as f64 / 100.0;
    let period = 4 + (rng.next() % 6) as usize;
    let burst_len = 64 + (rng.next() % 240) as usize;
    let samples = frames * FRAME_LENGTH;
    let mut pcm = vec![0i16; samples * channels];
    for index in 0..samples {
        let frame = index / FRAME_LENGTH;
        let n = index % FRAME_LENGTH;
        let t = index as f64 / sample_rate as f64;
        let base_l = (std::f64::consts::TAU * f_l * t).sin() * a_l
            + (std::f64::consts::TAU * 2.0 * f_l * t + 0.3).sin() * a_l * 0.3;
        let base_r = (std::f64::consts::TAU * f_r * t + phase).sin() * a_r
            + (std::f64::consts::TAU * 1.5 * f_r * t + 0.7).sin() * a_r * 0.25;
        let burst = if frame % period == 0 && n < burst_len {
            let env = 1.0 - n as f64 / burst_len as f64;
            ((std::f64::consts::TAU * f_burst * t + 0.2).sin()
                + (std::f64::consts::TAU * 1.37 * f_burst * t + 0.9).sin() * 0.6)
                * 0.25
                * env
        } else {
            0.0
        };
        let out = index * channels;
        pcm[out] = ((base_l + burst) * 26_000.0).clamp(-32_767.0, 32_767.0) as i16;
        if channels == 2 {
            pcm[out + 1] = ((base_r - burst) * 26_000.0).clamp(-32_767.0, 32_767.0) as i16;
        }
    }
    pcm
}

/// Deterministic decoder-in-the-loop property matrix: varies engine, rate,
/// channels, VBR/CBR mode, frame length, and pseudo-random programme while
/// asserting the same per-frame decoded-waveform fidelity contract as the
/// regression cases. This is the CI-runnable counterpart to the shape-only
/// `encode_api` fuzz target; a structural encoder regression that drops or
/// attenuates short frames fails here through an independent FFmpeg decode.
#[test]
#[ignore = "requires ffmpeg on PATH"]
fn decoder_in_the_loop_property_matrix() {
    let modes = [
        RateMode::Vbr(VbrMode::Vbr1),
        RateMode::Vbr(VbrMode::Vbr2),
        RateMode::Vbr(VbrMode::Vbr3),
        RateMode::Vbr(VbrMode::Vbr4),
        RateMode::Vbr(VbrMode::Vbr5),
        RateMode::Vbr(VbrMode::Vbr6),
        RateMode::Vbr(VbrMode::Vbr1),
        RateMode::Vbr(VbrMode::Vbr3),
    ];
    let mut rng = XorShift(0xDEC0_DE1E_5EED_1234);
    for case_index in 0..24usize {
        let sample_rate = if case_index % 2 == 0 { 44_100 } else { 48_000 };
        let channels = if (case_index / 2) % 2 == 0 { 1 } else { 2 };
        let engine = if (case_index / 4) % 2 == 0 {
            PsyEngineKind::Fpe
        } else {
            PsyEngineKind::Q31
        };
        let mode = if case_index % 3 == 2 {
            RateMode::Cbr(if channels == 1 { 64_000 } else { 128_000 })
        } else {
            modes[case_index % modes.len()]
        };
        let frames = 32 + (case_index % 3) * 8;
        let seed = rng.next() ^ (case_index as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let tag = format!("property-{case_index:02}");
        let pcm = property_programme(sample_rate, channels, frames, seed);
        let config = config_for_parts(sample_rate, channels, engine, mode);
        assert_fidelity_with_config(&tag, channels, config, frames, &pcm);
    }
}

#[test]
#[ignore = "requires ffmpeg on PATH"]
fn fpe_profiles_decoded_waveforms_do_not_drop_out() {
    let cases = [
        Case {
            tag: "fpe-48k-stereo-vbr1",
            sample_rate: 48_000,
            channels: 2,
            engine: PsyEngineKind::Fpe,
            mode: RateMode::Vbr(VbrMode::Vbr1),
            frames: 96,
        },
        Case {
            tag: "fpe-48k-stereo-vbr2",
            sample_rate: 48_000,
            channels: 2,
            engine: PsyEngineKind::Fpe,
            mode: RateMode::Vbr(VbrMode::Vbr2),
            frames: 96,
        },
        Case {
            tag: "fpe-48k-stereo-vbr3",
            sample_rate: 48_000,
            channels: 2,
            engine: PsyEngineKind::Fpe,
            mode: RateMode::Vbr(VbrMode::Vbr3),
            frames: 96,
        },
        Case {
            tag: "fpe-48k-stereo-vbr4",
            sample_rate: 48_000,
            channels: 2,
            engine: PsyEngineKind::Fpe,
            mode: RateMode::Vbr(VbrMode::Vbr4),
            frames: 96,
        },
        Case {
            tag: "fpe-44k-mono-vbr1",
            sample_rate: 44_100,
            channels: 1,
            engine: PsyEngineKind::Fpe,
            mode: RateMode::Vbr(VbrMode::Vbr1),
            frames: 64,
        },
    ];
    for case in &cases {
        assert_case_fidelity(case);
    }
}
