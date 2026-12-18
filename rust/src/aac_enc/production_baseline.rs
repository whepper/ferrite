//! Ferrite: part of a Third-Party Modified Version of the Fraunhofer FDK AAC
//! Codec Library for Android. Modifications and Rust implementation copyright
//! © 2025–2026 Jeroen Steenvoorde. Modification notice date: 2026-10-26.
//! Package: ferrite-aac (package license FDK-AAC); see rust/NOTICE for the full license text.
//! Production f32 transform/corpus regression pins.
//!
//! This test is deliberately independent of the removed f64 experiment. It
//! encodes the full in-repo corpus through the default `StreamEncoder` (the
//! same path used by the production `Encoder`) and pins both the exact ADTS
//! byte length and an FNV-1a 64 hash of every stream against the established
//! V3 baseline. Any change to the default transform, psychoacoustic decisions,
//! rate control, or frame assembly that moves output must be an explicit test
//! update, not an unnoticed regression.
//!
//! Expected values are from the retained V3 baseline
//! (`tools/aac-enc-metrics/fixtures-v3.json` and the M9 evidence set). The
//! V3 run also verified that the default build reproduces the historical
//! baseline byte-for-byte on all 19 fixtures on the recorded reference
//! platform (Apple Silicon macOS). Byte lengths are pinned on every platform;
//! exact hashes are enforced only on that reference platform because the
//! float encoder's least-significant decisions are not a portable
//! cross-architecture bit-pattern guarantee.

use super::config::{EncoderConfig, PsyEngineKind, TransportType, VbrMode, FRAME_LENGTH};
use super::encoder::Encoder;
use super::pcm::PcmFeeder;
use super::stream_driver::StreamEncoder;
use super::testdata;

/// (fixture key, C/ADTS stem, sample rate, channels, expected bytes, FNV-1a 64)
pub(crate) const BASELINE: [(&str, &str, u32, usize, usize, u64); 19] = [
    (
        "silence-stereo",
        "m2-silence-stereo-48k",
        48000,
        2,
        735,
        0x7713_057f_645e_a480,
    ),
    (
        "sine-stereo",
        "m2-sine-stereo-48k",
        48000,
        2,
        3147,
        0x8921_b76c_2eb4_297e,
    ),
    (
        "onset-stereo",
        "m2-onset-stereo-48k",
        48000,
        2,
        2359,
        0x2a6c_a107_a2f0_ba5d,
    ),
    (
        "stepdown-stereo",
        "m2-stepdown-stereo-48k",
        48000,
        2,
        2236,
        0xc5e3_cf81_d7c9_051d,
    ),
    (
        "click-mono",
        "m2-click-mono-48k",
        48000,
        1,
        2680,
        0x2c5e_9650_bd12_691c,
    ),
    (
        "impulse-mono",
        "m2-impulse-mono-48k",
        48000,
        1,
        306,
        0x0fef_4f3c_59ab_dbec,
    ),
    (
        "edge-mono",
        "m2-edge-mono-48k",
        48000,
        1,
        415,
        0x8d1d_7ff2_a90b_e28c,
    ),
    (
        "multitone-stereo",
        "m3-multitone-stereo-48k",
        48000,
        2,
        4819,
        0x2777_d738_0edf_b4e1,
    ),
    (
        "sweep-stereo",
        "m3-sweep-stereo-48k",
        48000,
        2,
        3988,
        0x264a_1b8e_77b4_69b7,
    ),
    (
        "noise-mono",
        "m3-noise-mono-48k",
        48000,
        1,
        10603,
        0x1d40_2183_d5f6_ea47,
    ),
    (
        "tonal-noise-stereo",
        "m3-tonal-noise-stereo-48k",
        48000,
        2,
        10630,
        0xdcc1_5ccc_2963_940c,
    ),
    (
        "quiet-sine-stereo",
        "m3-quiet-sine-stereo-48k",
        48000,
        2,
        4200,
        0xa1b6_c369_cc1b_8450,
    ),
    (
        "sine-stereo-44100",
        "m3-sine-stereo-441k",
        44100,
        2,
        2998,
        0x1ba2_1b60_517c_9291,
    ),
    (
        "onset-stereo-44100",
        "m3-onset-stereo-441k",
        44100,
        2,
        2250,
        0x7b3c_e9ae_a13d_7c47,
    ),
    (
        "stress-stereo",
        "m6-stress-stereo-48k",
        48000,
        2,
        10728,
        0x57fd_0bbb_44c9_60d8,
    ),
    (
        "music-stereo",
        "m7-music-stereo-48k",
        48000,
        2,
        250926,
        0x151e_37b9_67d5_2678,
    ),
    (
        "speech-pauses-stereo",
        "m7-speech-pauses-stereo-48k",
        48000,
        2,
        125818,
        0xe647_71cc_5687_e56b,
    ),
    (
        "speech-clean-stereo",
        "m7-speech-clean-stereo-48k",
        48000,
        2,
        127900,
        0xea31_83de_57cb_f39f,
    ),
    (
        "music-eroica-stereo",
        "m8-music-eroica-stereo-48k",
        48000,
        2,
        234229,
        0x3c40_aaae_9307_8019,
    ),
];

fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

fn interleave(pcm: &[Vec<i16>]) -> Vec<i16> {
    let s = pcm[0].len();
    let ch = pcm.len();
    let mut out = Vec::with_capacity(s * ch);
    for i in 0..s {
        for c in pcm.iter().take(ch) {
            out.push(c[i]);
        }
    }
    out
}

#[test]
fn production_f32_corpus_baseline_is_unchanged() {
    for (short, stem, sr, ch, want_bytes, want_hash) in BASELINE {
        let pcm = testdata::fixture_samples(short);
        assert_eq!(pcm.len(), ch, "{stem}: channel count");
        let cfg =
            EncoderConfig::new(sr, ch as u32, FRAME_LENGTH, TransportType::Adts).expect("cfg");
        let mut feeder = PcmFeeder::new(cfg);
        let mut frames = feeder
            .push_interleaved(&interleave(&pcm))
            .expect("feeder push");
        frames.extend(feeder.finish().expect("feeder finish"));
        let want_frames = (pcm[0].len() + 1600).div_ceil(FRAME_LENGTH);
        assert_eq!(frames.len(), want_frames, "{stem}: feeder frame law");

        let mut enc = StreamEncoder::with_mode(sr, ch, VbrMode::Vbr5);
        let mut adts = Vec::with_capacity(want_bytes);
        for (i, fr) in frames.iter().enumerate() {
            let (bytes, snap) = enc.step_frame(i as u32, fr.channels());
            assert!(snap.notes.is_empty(), "{stem} f{i}: notes {:?}", snap.notes);
            assert_eq!(snap.crash, -1, "{stem} f{i}: crash marker");
            let bytes = bytes.unwrap_or_else(|| panic!("{stem} f{i}: no bytes"));
            adts.extend_from_slice(&bytes);
        }
        assert_eq!(adts.len(), want_bytes, "{stem}: baseline byte length");
        // The V3 baseline was recorded on Apple Silicon macOS. Pin exact
        // content there; elsewhere keep the platform-neutral length/frame
        // checks and report that the exact hash was not enforced.
        if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
            assert_eq!(fnv1a64(&adts), want_hash, "{stem}: baseline ADTS hash");
        } else {
            eprintln!(
                "{stem}: exact ADTS hash not enforced on this target; \
                 byte length and frame count pinned"
            );
        }
    }
}

/// Default-profile (VBR-6) output pin for the production music fixture,
/// mirroring the `aac_bench_wav` example expectations. The VBR-5 corpus
/// baseline above pins the upstream-compatible profile through an explicit
/// `with_mode` selection; this pins what the *default* constructor produces,
/// so an accidental default-profile change is an explicit test update.
/// Recorded with the M7 audit sweep (2026-11-13, same reference platform as
/// the V3 baseline).
#[test]
fn production_default_profile_vbr6_music_baseline_is_unchanged() {
    let pcm = testdata::fixture_samples("music-stereo");
    assert_eq!(pcm.len(), 2, "music-stereo: channel count");
    let (sr, want_bytes, want_hash) = (48_000u32, 256_763, 0xd6fc_9d2c_59cf_5c36);
    let mut enc = StreamEncoder::new(sr, pcm.len());
    assert_eq!(enc.vbr_mode(), VbrMode::Vbr6, "default profile is VBR-6");
    let mut feeder = PcmFeeder::new(
        EncoderConfig::new(sr, pcm.len() as u32, FRAME_LENGTH, TransportType::Adts).expect("cfg"),
    );
    let frames = feeder
        .push_interleaved(&interleave(&pcm))
        .expect("feeder push");
    let mut frames = frames;
    frames.extend(feeder.finish().expect("feeder finish"));
    let want_frames = (pcm[0].len() + 1600).div_ceil(FRAME_LENGTH);
    assert_eq!(frames.len(), want_frames, "music-stereo: feeder frame law");
    let mut adts = Vec::with_capacity(want_bytes);
    for (i, fr) in frames.iter().enumerate() {
        let (bytes, snap) = enc.step_frame(i as u32, fr.channels());
        assert!(snap.notes.is_empty(), "f{i}: notes {:?}", snap.notes);
        assert_eq!(snap.crash, -1, "f{i}: crash marker");
        let bytes = bytes.unwrap_or_else(|| panic!("f{i}: no bytes"));
        adts.extend_from_slice(&bytes);
    }
    assert_eq!(adts.len(), want_bytes, "VBR-6 default byte length");
    if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        assert_eq!(fnv1a64(&adts), want_hash, "VBR-6 default ADTS hash");
    } else {
        eprintln!(
            "music-stereo: exact VBR-6 hash not enforced on this target; \
             byte length and frame count pinned"
        );
    }
}

/// VBR 1–4 tuning and engine-isolation pins (`docs/benchmarks/vbr14-tuning.md`):
/// the tuning is FPE-only at VBR-1..4, so
/// - FPE output at VBR-5/6 is byte-identical to `origin/main`,
/// while FPE VBR-1..4 pins the tuned output; and
/// - Q31 VBR-5/6 pins are unchanged upstream output; Q31 VBR-1..4 were
///   re-recorded on 2026-12-16 after the low-bandwidth short-block dropout
///   fix (`stream_driver::zero_inactive_bands` no longer reads zeroed grouped
///   offset padding). The superseded pre-fix Q31 VBR-1..4 pins are retained
///   verbatim in the comment on the rows below. Any other change to the Q31
///   lane, to VBR-5/6 on either engine, or to the tuned ladders fails here
///   loudly. Byte lengths are pinned on every platform; exact hashes follow
///   the corpus convention above (enforced on Apple Silicon macOS, reported
///   elsewhere). External SHA-256 verification over all four 48 kHz stereo
///   fixtures is recorded in the tuning report.
#[test]
fn vbr14_tuning_preserves_q31_and_vbr56_bytes() {
    // (engine, mode, expected ADTS bytes, FNV-1a 64) for `music-stereo`.
    // Superseded Q31 VBR-1..4 pins (pre-2026-12-16 dropout fix):
    //   VBR-1 116_827 0x1c6c_3c9f_8b8f_5f4b
    //   VBR-2 112_588 0x008c_3b58_31d6_a782
    //   VBR-3 126_388 0xc244_fdb6_a07d_7a0e
    //   VBR-4 161_386 0x58c7_9807_d205_941c
    let rows: &[(PsyEngineKind, VbrMode, usize, u64)] = &[
        // Q31 VBR-1..4: re-recorded after the short-block dropout fix.
        (
            PsyEngineKind::Q31,
            VbrMode::Vbr1,
            128_527,
            0x6393_4438_77e0_48d9,
        ),
        (
            PsyEngineKind::Q31,
            VbrMode::Vbr2,
            123_871,
            0x9d67_9728_0104_b0b5,
        ),
        (
            PsyEngineKind::Q31,
            VbrMode::Vbr3,
            138_392,
            0xb8d4_63f1_19da_a596,
        ),
        (
            PsyEngineKind::Q31,
            VbrMode::Vbr4,
            176_404,
            0xa7fc_7321_d762_1008,
        ),
        // Q31 VBR-5/6: untuned upstream pins (byte-identical after fix).
        (
            PsyEngineKind::Q31,
            VbrMode::Vbr5,
            250_926,
            0x151e_37b9_67d5_2678,
        ),
        (
            PsyEngineKind::Q31,
            VbrMode::Vbr6,
            256_763,
            0xd6fc_9d2c_59cf_5c36,
        ),
        // ATH (2026-12-17) re-record (absolute-ATH fix, ADR-0006 §3.4 A-2
        // amendment; docs/fpe/BASELINES.md): the FPE rows below move,
        // Q31 rows unchanged. Superseded FPE pins retained verbatim:
        //   VBR-5 235_064 0x785c_4c52_5d8d_0bbb
        //   VBR-6 236_950 0xb874_9af2_93a6_f33c
        //   VBR-1 123_441 0x22a4_efb3_7336_4ce9
        //   VBR-2 132_681 0xe028_d520_5023_b37c
        //   VBR-3 143_457 0x0786_7d84_7d0e_7588
        //   VBR-4 159_280 0xc61d_9746_a718_396d
        // OD-42 re-record (2026-12-18, owner decision reversing OD-38): both
        // perceptual models are off by default again, so the FPE rows return
        // to the pre-OD-38 (both-off) stream on the current chain; Q31 rows
        // unchanged (re-verified below, all six rows byte-identical).
        // Removal (2026-12-18): both models deleted; the both-off stream
        // below is now the only behaviour and these pins are unchanged.
        // Superseded ATH-on FPE pins retained verbatim:
        //   VBR-5 175_822 0x6d9f_dbc7_daa4_70a4
        //   VBR-6 175_945 0x92bb_1be8_c5fb_cb42
        //   VBR-1 104_041 0x83be_2963_ed63_ce48
        //   VBR-2 109_945 0xc91c_fcd6_4ee3_623d
        //   VBR-3 116_548 0xe644_c568_7af8_7883
        //   VBR-4 126_501 0xc6fb_7eec_d3e4_f88c
        // FPE VBR-5/6: untuned upstream pins.
        (
            PsyEngineKind::Fpe,
            VbrMode::Vbr5,
            249_250,
            0xd2b4_1a78_3477_161c,
        ),
        (
            PsyEngineKind::Fpe,
            VbrMode::Vbr6,
            255_079,
            0xad39_9832_b407_7489,
        ),
        // FPE VBR-1..4: tuned pins (bandwidth 18250/18500/18750/19000 Hz,
        // qual 0.250/0.225/0.200/0.170) — byte-identical after the Q31 fix.
        (
            PsyEngineKind::Fpe,
            VbrMode::Vbr1,
            128_153,
            0xde6a_4bb9_2f74_eeec,
        ),
        (
            PsyEngineKind::Fpe,
            VbrMode::Vbr2,
            137_903,
            0x6392_cb53_917c_5b2b,
        ),
        (
            PsyEngineKind::Fpe,
            VbrMode::Vbr3,
            149_153,
            0x6e10_e0bc_84ee_81ab,
        ),
        (
            PsyEngineKind::Fpe,
            VbrMode::Vbr4,
            168_733,
            0xbed0_434f_9964_a19c,
        ),
    ];
    let pcm = testdata::fixture_samples("music-stereo");
    assert_eq!(pcm.len(), 2, "music-stereo: channel count");
    let interleaved = interleave(&pcm);
    for &(engine, mode, want_bytes, want_hash) in rows {
        let cfg = EncoderConfig::new_with_mode(48_000, 2, FRAME_LENGTH, TransportType::Adts, mode)
            .expect("cfg")
            .with_psy_engine(engine);
        let mut enc = Encoder::new(cfg).expect("encoder");
        let mut adts = Vec::with_capacity(want_bytes);
        for frame in enc.push(&interleaved).expect("push") {
            adts.extend_from_slice(frame.bytes());
        }
        for frame in enc.flush().expect("flush") {
            adts.extend_from_slice(frame.bytes());
        }
        let tag = format!("{engine:?} {mode}");
        assert_eq!(adts.len(), want_bytes, "{tag}: ADTS byte length");
        if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
            assert_eq!(fnv1a64(&adts), want_hash, "{tag}: ADTS hash");
        } else {
            eprintln!("{tag}: exact hash not enforced on this target; byte length pinned");
        }
    }
}
