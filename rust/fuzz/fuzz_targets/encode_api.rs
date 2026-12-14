#![no_main]

use ferrite_aac::aac_enc::config::{BitrateMode, EncoderConfig, PsyEngineKind, TransportType, VbrMode};
use ferrite_aac::aac_enc::encoder::{EncodeError, Encoder};
use libfuzzer_sys::fuzz_target;

fn check_frames(frames: &[ferrite_aac::aac_enc::encoder::AdtsFrame], adts: bool) {
    for f in frames {
        let bytes = f.bytes();
        assert!(!bytes.is_empty());
        if adts {
            assert!(bytes.len() >= 7);
            assert_eq!(bytes[0], 0xFF, "ADTS syncword high byte");
            assert_eq!(bytes[1] & 0xF0, 0xF0, "ADTS syncword low nibble");
            let len = ((bytes[3] as usize & 0x03) << 11)
                | ((bytes[4] as usize) << 3)
                | ((bytes[5] as usize) >> 5);
            assert_eq!(len, bytes.len(), "ADTS frame_length field matches actual length");
        } else {
            assert_eq!(f.raw_payload().unwrap(), bytes);
        }
    }
}

fuzz_target!(|data: &[u8]| {
    if data.len() < 8 {
        return;
    }
    let sample_rate = if data[0] & 1 == 0 { 44100 } else { 48000 };
    let channels = if data[1] & 1 == 0 { 1 } else { 2 };
    let adts = data[2] & 1 == 0;
    let transport = if adts { TransportType::Adts } else { TransportType::Raw };
    let engine = if data[3] & 1 == 0 { PsyEngineKind::Fpe } else { PsyEngineKind::Q31 };

    let base = EncoderConfig::new(sample_rate, channels, 1024, transport).unwrap();
    let cfg = match data[4] % 8 {
        0 => base,
        1..=6 => base.with_vbr_mode(VbrMode::from_number((data[4] % 8) as u32).unwrap()),
        _ => match base.with_bitrate_mode(BitrateMode::Cbr(8_000 + (data[5] as u32) * 512)) {
            Ok(c) => c,
            Err(_) => return,
        },
    }
    .with_psy_engine(engine);
    let Ok(mut enc) = Encoder::new(cfg) else { return };

    let pcm_bytes = &data[6..];
    let pcm: Vec<i16> = pcm_bytes
        .chunks_exact(2)
        .map(|c| i16::from_le_bytes([c[0], c[1]]))
        .collect();

    // Feed in irregular chunk sizes derived from the input.
    let mut pos = 0usize;
    let mut step = 1usize + (data[6] as usize % 13) * 517;
    while pos < pcm.len() {
        let end = (pos + step).min(pcm.len());
        match enc.push(&pcm[pos..end]) {
            Ok(frames) => check_frames(&frames, adts),
            Err(EncodeError::UnalignedInput { .. }) => {}
            Err(e) => panic!("push failed on valid input: {e:?}"),
        }
        pos = end;
        step = 1 + (step * 7 + 1) % 8191;
    }
    // Unaligned tail must be rejected without poisoning the encoder.
    if channels == 2 {
        assert!(matches!(
            enc.push(&pcm[pcm.len() - 1..]),
            Err(EncodeError::UnalignedInput { .. })
        ));
    }
    let tail = enc.flush().expect("flush must succeed");
    check_frames(&tail, adts);
    assert!(enc.is_finished());

    // f32 path on the same bytes reinterpreted as f32 bit patterns.
    if pcm_bytes.len() >= 4 {
        let mut floats: Vec<f32> = pcm_bytes
            .chunks_exact(4)
            .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
            .filter(|f| f.is_finite())
            .collect();
        floats.truncate(floats.len() - floats.len() % channels as usize);
        let Ok(mut enc32) = Encoder::new(cfg) else { return };
        let frames = enc32.push_f32(&floats).expect("push_f32 must not fail");
        check_frames(&frames, adts);
        let tail = enc32.flush().expect("flush must succeed");
        check_frames(&tail, adts);
    }
});
