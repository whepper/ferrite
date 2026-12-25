//! MC.5 report-only performance benchmark for all reachable public layouts.
//!
//! Run explicitly in release (never part of CI gates):
//!
//! ```text
//! cargo test --locked --release --test multichannel_bench -- --ignored --nocapture
//! ```
//!
//! Deterministic per-channel tone+noise fixture, 10 s per run at 44.1/48 kHz,
//! all 8 public channel counts × both engines × VBR-6/CBR, median of three
//! runs after a warm-up encode. Output lines start with `MC5_BENCH ` and
//! `MC5_BENCH_SUMMARY ` for the evidence report. A superlinear flag is
//! emitted when a layout's per-channel encode cost exceeds twice the
//! same-engine/mode stereo per-channel cost; there is no hard gate.

use std::time::Instant;

use ferrite_aac::aac_enc::config::{
    BitrateMode, EncoderConfig, PsyEngineKind, TransportType, VbrMode, FRAME_LENGTH,
};
use ferrite_aac::aac_enc::encoder::Encoder;

const CHUNK_SAMPLES_PER_CHANNEL: usize = 8_000;

fn engine_label(engine: PsyEngineKind) -> &'static str {
    match engine {
        PsyEngineKind::Fpe => "fpe",
        PsyEngineKind::Q31 => "q31",
        _ => "unknown",
    }
}

fn fixture(sample_rate: u32, channels: usize, seconds: usize) -> Vec<i16> {
    let frames = sample_rate as usize * seconds;
    let mut out = vec![0i16; frames * channels];
    let mut seed: u32 = 0x1234_5678 ^ sample_rate ^ ((channels as u32) << 16);
    let mut rnd = move || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        ((seed >> 16) as i32) - 32768
    };
    for i in 0..frames {
        let t = i as f64 / sample_rate as f64;
        for c in 0..channels {
            let f = 220.0 + 123.0 * c as f64;
            let s = (t * f * std::f64::consts::TAU).sin() * 8_000.0
                + (t * (f * 2.76) * std::f64::consts::TAU).sin() * 3_500.0
                + (t * 347.0 * std::f64::consts::TAU).sin() * 2_500.0
                + rnd() as f64 * 0.05;
            let env = 0.75 + 0.25 * (t * 1.7).sin();
            out[i * channels + c] = (s * env).clamp(-32_767.0, 32_767.0) as i16;
        }
    }
    out
}

fn config_for(
    sample_rate: u32,
    channels: usize,
    engine: PsyEngineKind,
    cbr_bps: Option<u32>,
) -> EncoderConfig {
    // Raw access units keep the benchmark transport-independent and valid
    // for every reachable layout including Raw-only 6.1 (config 11).
    let base = EncoderConfig::new(
        sample_rate,
        channels as u32,
        FRAME_LENGTH,
        TransportType::Raw,
    )
    .expect("supported benchmark configuration");
    let configured = match cbr_bps {
        Some(bps) => base
            .with_bitrate_mode(BitrateMode::Cbr(bps))
            .expect("valid CBR target"),
        None => base.with_vbr_mode(VbrMode::Vbr6),
    };
    configured.with_psy_engine(engine)
}

fn encode_once(config: EncoderConfig, pcm: &[i16]) -> (usize, usize) {
    let channels = config.channels() as usize;
    let mut enc = Encoder::new(config).expect("encoder");
    let mut out = Vec::new();
    let mut lengths = Vec::new();
    let mut frames = 0usize;
    let mut total_bytes = 0usize;
    for chunk in pcm.chunks(CHUNK_SAMPLES_PER_CHANNEL * channels) {
        frames += enc
            .push_into(chunk, &mut out, &mut lengths)
            .expect("push_into");
        total_bytes += out.len();
        out.clear();
        lengths.clear();
    }
    frames += enc.flush_into(&mut out, &mut lengths).expect("flush_into");
    total_bytes += out.len();
    (frames, total_bytes)
}

fn time_run(config: EncoderConfig, pcm: &[i16], reps: usize) -> (f64, usize, usize) {
    // Warm-up (not timed).
    let (warm_frames, warm_bytes) = encode_once(config, pcm);
    let mut times = Vec::with_capacity(reps);
    let mut frames = warm_frames;
    let mut bytes = warm_bytes;
    for _ in 0..reps {
        let start = Instant::now();
        let (got_frames, got_bytes) = encode_once(config, pcm);
        let elapsed = start.elapsed().as_secs_f64() * 1000.0;
        frames = got_frames;
        bytes = got_bytes;
        assert_eq!(frames, warm_frames, "deterministic benchmark frame count");
        assert_eq!(bytes, warm_bytes, "deterministic benchmark output");
        times.push(elapsed);
    }
    times.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let median = times[times.len() / 2];
    (median, frames, bytes)
}

#[test]
#[ignore = "report-only performance benchmark; run explicitly in release"]
fn mc5_multichannel_performance_benchmark() {
    let seconds: usize = std::env::var("MC5_BENCH_SECONDS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(10);
    let reps: usize = std::env::var("MC5_BENCH_REPS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(3);
    assert!(reps >= 1 && reps <= 20);
    let sample_rates: Vec<u32> = match std::env::var("MC5_BENCH_RATES") {
        Ok(v) => v
            .split(',')
            .map(|s| s.trim().parse::<u32>().expect("rate"))
            .collect(),
        Err(_) => vec![48_000, 44_100],
    };

    for sample_rate in sample_rates {
        for engine in [PsyEngineKind::Fpe, PsyEngineKind::Q31] {
            for cbr in [false, true] {
                let mode_label = if cbr { "CBR" } else { "VBR6" };
                let mut baseline_per_channel: Option<f64> = None;
                for ch in 1..=8usize {
                    let effective = match ch {
                        6 | 7 | 8 => ch - 1,
                        _ => ch,
                    };
                    let cbr_bps = if cbr {
                        Some(64_000 * effective as u32)
                    } else {
                        None
                    };
                    let pcm = fixture(sample_rate, ch, seconds);
                    let config = config_for(sample_rate, ch, engine, cbr_bps);
                    let (median_ms, frames, bytes) = time_run(config, &pcm, reps);
                    let audio_seconds = seconds as f64;
                    let throughput = audio_seconds / (median_ms / 1000.0);
                    let per_channel_ms = median_ms / ch as f64;
                    if ch == 2 {
                        baseline_per_channel = Some(per_channel_ms);
                    }
                    let scaling = baseline_per_channel.map(|b| per_channel_ms / b);
                    let flag = scaling
                        .map(|s| if s > 2.0 { "SUPERLINEAR" } else { "ok" })
                        .unwrap_or("baseline");
                    let mode_desc = match cbr_bps {
                        Some(bps) => format!("cbr-{bps}"),
                        None => "vbr6".to_string(),
                    };
                    eprintln!(
                        "MC5_BENCH rate={sample_rate} ch={ch} engine={} mode={mode_desc} audio_s={seconds} reps={reps} median_ms={median_ms:.1} throughput_x={throughput:.2} per_channel_ms={per_channel_ms:.2} scaling_vs_stereo={} flag={flag} frames={frames} bytes={bytes}",
                        engine_label(engine),
                        scaling
                            .map(|s| format!("{s:.3}"))
                            .unwrap_or_else(|| "n/a".to_string())
                    );
                    assert!(frames > 0 && bytes > 0);
                }
                // Keep mode_label live in a summary line for the reader.
                eprintln!(
                    "MC5_BENCH_SUMMARY rate={sample_rate} engine={} mode={mode_label} layouts=1-8 reps={reps} audio_s={seconds}",
                    engine_label(engine)
                );
            }
        }
    }
}
