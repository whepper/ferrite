//! Integration tests for the opt-in CRC-protected ADTS mode
//! (`EncoderConfig::with_adts_crc`).

use ferrite_aac::aac_enc::config::{EncoderConfig, TransportType};
use ferrite_aac::aac_enc::encoder::Encoder;

fn crc16(data: &[u8]) -> u16 {
    let mut crc: u16 = 0xFFFF;
    for &b in data {
        crc ^= u16::from(b) << 8;
        for _ in 0..8 {
            crc = if crc & 0x8000 != 0 { (crc << 1) ^ 0x8005 } else { crc << 1 };
        }
    }
    crc
}

#[test]
fn crc_frames_are_well_formed_and_verifiable() {
    let cfg = EncoderConfig::new(48000, 2, 1024, TransportType::Adts)
        .unwrap()
        .with_adts_crc(true)
        .unwrap();
    let mut enc = Encoder::new(cfg).unwrap();
    let pcm: Vec<i16> = (0..48000u32)
        .map(|i| (i.wrapping_mul(2654435761) >> 16) as i16)
        .collect();
    let mut frames = enc.push(&pcm).unwrap();
    frames.extend(enc.flush().unwrap());
    assert!(frames.len() > 10);
    for f in &frames {
        let b = f.bytes();
        assert!(b.len() > 9);
        assert_eq!(b[0], 0xFF);
        assert_eq!(b[1] & 0xF0, 0xF0);
        assert_eq!(b[1] & 0x01, 0, "protection_absent = 0");
        let declared = ((b[3] as usize & 0x03) << 11) | ((b[4] as usize) << 3) | (b[5] as usize >> 5);
        assert_eq!(declared, b.len(), "frame_length counts the 9-byte header");
        assert_eq!(b[6] & 0x03, 0, "single raw data block");
        let want = (u16::from(b[7]) << 8) | u16::from(b[8]);
        let got = {
            let mut c = crc16(&b[..7]);
            c = {
                let mut crc = c;
                for &x in &b[9..] {
                    crc ^= u16::from(x) << 8;
                    for _ in 0..8 {
                        crc = if crc & 0x8000 != 0 { (crc << 1) ^ 0x8005 } else { crc << 1 };
                    }
                }
                crc
            };
            c
        };
        assert_eq!(got, want, "crc_check covers header[0..7] + raw block");
        let payload = f.raw_payload().unwrap();
        assert_eq!(payload, &b[9..]);
    }
}

#[test]
fn crc_payloads_match_no_crc_payloads() {
    // The CRC only changes the transport header; raw blocks must be
    // byte-identical to the default no-CRC encode of the same PCM.
    let pcm: Vec<i16> = (0..16384).map(|i| (i as i16).wrapping_mul(251)).collect();
    let plain = EncoderConfig::new(44100, 1, 1024, TransportType::Adts).unwrap();
    let crc = plain.with_adts_crc(true).unwrap();
    let mut a = Encoder::new(plain).unwrap();
    let mut b = Encoder::new(crc).unwrap();
    let fa = a.push(&pcm).unwrap();
    let fb = b.push(&pcm).unwrap();
    assert_eq!(fa.len(), fb.len());
    for (x, y) in fa.iter().zip(fb.iter()) {
        assert_eq!(x.raw_payload().unwrap(), y.raw_payload().unwrap());
        // Syncword, profile/frequency/channel bytes are identical; the
        // protection_absent bit and frame_length (2-byte CRC field) differ.
        assert_eq!(x.bytes()[0], 0xFF);
        assert_eq!(x.bytes()[2], y.bytes()[2]);
        assert_eq!(x.bytes()[1] & 0x01, 1);
        assert_eq!(y.bytes()[1] & 0x01, 0);
        let len_x = ((x.bytes()[3] as usize & 0x03) << 11)
            | ((x.bytes()[4] as usize) << 3)
            | (x.bytes()[5] as usize >> 5);
        let len_y = ((y.bytes()[3] as usize & 0x03) << 11)
            | ((y.bytes()[4] as usize) << 3)
            | (y.bytes()[5] as usize >> 5);
        assert_eq!(len_y - len_x, 2, "CRC header is exactly 2 bytes longer");
    }
}

#[test]
fn crc_rejected_for_raw_transport() {
    let raw = EncoderConfig::new(48000, 2, 1024, TransportType::Raw).unwrap();
    assert!(raw.with_adts_crc(true).is_err());
    // Also when the transport is switched to Raw after enabling CRC.
    let cfg = EncoderConfig::stereo_48k_adts().with_adts_crc(true).unwrap();
    let raw = cfg.with_transport(TransportType::Raw);
    assert!(Encoder::new(raw).is_err());
}

#[test]
fn default_output_has_no_crc() {
    let cfg = EncoderConfig::stereo_48k_adts();
    assert!(!cfg.adts_crc());
    let mut enc = Encoder::new(cfg).unwrap();
    let frames = enc.push(&vec![0i16; 2048]).unwrap();
    for f in &frames {
        assert_eq!(f.bytes()[1] & 0x01, 1, "protection_absent stays 1");
        assert_eq!(f.bytes().len() >= 7, true);
    }
}
