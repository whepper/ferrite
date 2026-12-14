//! Deterministic randomized stress test over the public encoder API.
//! Complements the libFuzzer target in `rust/fuzz/` with a stable-toolchain,
//! CI-runnable sweep: random validated configurations and random PCM payloads
//! must never panic, must always produce well-formed frames, and must reject
//! unaligned input without poisoning the encoder.

use ferrite_aac::aac_enc::config::{BitrateMode, EncoderConfig, TransportType, VbrMode};
use ferrite_aac::aac_enc::encoder::{AdtsFrame, EncodeError, Encoder};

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

fn check_frames(frames: &[AdtsFrame], adts: bool) {
    for f in frames {
        let bytes = f.bytes();
        assert!(!bytes.is_empty());
        if adts {
            assert!(bytes.len() >= 7);
            assert_eq!(bytes[0], 0xFF);
            assert_eq!(bytes[1] & 0xF0, 0xF0);
            let len = ((bytes[3] as usize & 0x03) << 11)
                | ((bytes[4] as usize) << 3)
                | ((bytes[5] as usize) >> 5);
            assert_eq!(len, bytes.len());
        } else {
            assert_eq!(f.raw_payload().unwrap(), bytes);
        }
    }
}

#[test]
fn random_configs_and_payloads_never_panic_and_stay_well_formed() {
    let mut rng = XorShift(0x5EED_1234_ABCD_9876);
    for _ in 0..200 {
        let sample_rate = if rng.next() & 1 == 0 { 44100 } else { 48000 };
        let channels = if rng.next() & 1 == 0 { 1 } else { 2 };
        let adts = rng.next() & 1 == 0;
        let transport = if adts { TransportType::Adts } else { TransportType::Raw };
        let base = EncoderConfig::new(sample_rate, channels, 1024, transport).unwrap();
        let cfg = match rng.next() % 8 {
            0 => base,
            n @ 1..=6 => base.with_vbr_mode(VbrMode::from_number(n as u32).unwrap()),
            _ => {
                let bps = 8_000 + (rng.next() % 512) as u32 * 512;
                match base.with_bitrate_mode(BitrateMode::Cbr(bps)) {
                    Ok(c) => c,
                    Err(_) => continue,
                }
            }
        };
        let mut enc = Encoder::new(cfg).unwrap();

        let n = (rng.next() % 20_000) as usize;
        let pcm: Vec<i16> = (0..n).map(|_| (rng.next() >> 48) as i16).collect();
        let mut pos = 0;
        while pos < pcm.len() {
            let step = 1 + (rng.next() % 8192) as usize;
            let end = (pos + step).min(pcm.len());
            match enc.push(&pcm[pos..end]) {
                Ok(frames) => check_frames(&frames, adts),
                Err(EncodeError::UnalignedInput { .. }) => {}
                Err(e) => panic!("push failed on valid input: {e:?}"),
            }
            pos = end;
        }
        if !pcm.is_empty() && channels == 2 {
            assert!(matches!(
                enc.push(&pcm[pcm.len() - 1..]),
                Err(EncodeError::UnalignedInput { .. })
            ));
        }
        let tail = enc.flush().unwrap();
        check_frames(&tail, adts);
        assert!(enc.is_finished());
    }
}
