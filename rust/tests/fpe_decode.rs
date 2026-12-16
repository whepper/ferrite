//! P2.5a-4b: independent decode validity for the native-`f64` S1/S2 seam.
//!
//! The FPE arm now drives form factor, PE and S2 from `f64`. This test encodes
//! through the public API only, then hands the resulting ADTS stream to the
//! **reference** Fraunhofer `aac-dec` binary, so a stream the seam broke cannot
//! pass on our own decoder's tolerance. It is gated on `AAC_DEC_BIN`, matching
//! the convention the rest of the suite uses for reference-decoder evidence.

use std::f64::consts::PI;
use std::path::PathBuf;
use std::process::Command;

use ferrite_aac::aac_enc::config::{EncoderConfig, PsyEngineKind, TransportType, FRAME_LENGTH};
use ferrite_aac::aac_enc::encoder::Encoder;

fn programme(frames: usize, channels: usize) -> Vec<Vec<i16>> {
    let mut out = Vec::with_capacity(frames);
    for f in 0..frames {
        let mut buf = vec![0i16; FRAME_LENGTH * channels];
        for n in 0..FRAME_LENGTH {
            let t = ((f * FRAME_LENGTH + n) as f64) / 48_000.0;
            let tone = (2.0 * PI * 440.0 * t).sin() * 0.30 + (2.0 * PI * 1370.0 * t).sin() * 0.20;
            let burst = if (f % 7) == 0 && n < 80 {
                (2.0 * PI * 3100.0 * t).sin() * 0.50
            } else {
                0.0
            };
            buf[n * channels] = ((tone + burst) * 26_000.0) as i16;
            if channels == 2 {
                buf[n * channels + 1] = ((tone - burst) * 26_000.0) as i16;
            }
        }
        out.push(buf);
    }
    out
}

fn encode(engine: PsyEngineKind, channels: usize) -> Vec<u8> {
    let pcm = programme(40, channels);
    let cfg = EncoderConfig::new(48_000, channels as u32, FRAME_LENGTH, TransportType::Adts)
        .expect("config")
        .with_psy_engine(engine);
    let mut enc = Encoder::new(cfg).expect("encoder");
    let mut bytes = Vec::new();
    for chunk in &pcm {
        for frame in enc.push(chunk).expect("push") {
            bytes.extend_from_slice(&frame.bytes());
        }
    }
    for frame in enc.flush().expect("flush") {
        bytes.extend_from_slice(&frame.bytes());
    }
    bytes
}

fn decode_with_reference(adts: &[u8], tag: &str) {
    let bin = std::env::var("AAC_DEC_BIN").expect(
        "fpe_decode requires AAC_DEC_BIN; run it in decode-validation CI or provide the public-history aac-dec binary",
    );
    assert!(!adts.is_empty(), "{tag}: no ADTS bytes");
    assert_eq!(adts[0], 0xFF, "{tag}: syncword high");
    let dir = std::env::temp_dir();
    let aac: PathBuf = dir.join(format!("ferrite_p2_5a_4b_{tag}.aac"));
    let wav: PathBuf = dir.join(format!("ferrite_p2_5a_4b_{tag}.wav"));
    std::fs::write(&aac, adts).expect("write adts");
    let _ = std::fs::remove_file(&wav);
    let out = Command::new(&bin)
        .arg(&aac)
        .arg(&wav)
        .output()
        .expect("run reference decoder");
    assert!(
        out.status.success(),
        "{tag}: reference aac-dec rejected the stream (status {:?})\nstderr: {}",
        out.status.code(),
        String::from_utf8_lossy(&out.stderr)
    );
    let decoded = std::fs::read(&wav).expect("decoded wav");
    assert!(
        decoded.len() > 44,
        "{tag}: reference decoder produced no payload ({} bytes)",
        decoded.len()
    );
    println!(
        "{tag}: reference aac-dec OK, adts={} bytes, decoded={} bytes",
        adts.len(),
        decoded.len()
    );
    let _ = std::fs::remove_file(&aac);
    let _ = std::fs::remove_file(&wav);
}

#[test]
#[ignore = "requires AAC_DEC_BIN; run in decode-validation CI with --ignored"]
fn fpe_float_s1_s2_stream_decodes_with_the_reference_decoder() {
    decode_with_reference(&encode(PsyEngineKind::Fpe, 2), "fpe_stereo");
}

#[test]
#[ignore = "requires AAC_DEC_BIN; run in decode-validation CI with --ignored"]
fn fpe_float_s1_s2_mono_stream_decodes_with_the_reference_decoder() {
    decode_with_reference(&encode(PsyEngineKind::Fpe, 1), "fpe_mono");
}

#[test]
#[ignore = "requires AAC_DEC_BIN; run in decode-validation CI with --ignored"]
fn q31_reference_lane_still_decodes_with_the_reference_decoder() {
    decode_with_reference(&encode(PsyEngineKind::Q31, 2), "q31_stereo");
}
