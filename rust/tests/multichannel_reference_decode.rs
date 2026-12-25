//! MC.5 independent decode validation with the FDK-lineage reference
//! `aac-dec` binary (via `AAC_DEC_BIN`), matching the `fpe_decode`/M5.a
//! convention. ADTS supports channel configurations 1–7 only; 6.1
//! (configuration 11) and the crate-internal aliases are Raw-only per D2
//! and are validated through FFmpeg/CoreAudio (M4A-wrapped Raw) and
//! structural tests instead.
//!
//! CI's `decode-validation` job builds `aac-dec` from the trusted decoder
//! revision and runs this file with `--ignored`; a missing `AAC_DEC_BIN`
//! fails loudly.

mod mc5_common;

use ferrite_aac::aac_enc::config::{PsyEngineKind, TransportType, VbrMode};

use mc5_common::*;

/// The pinned FDK `aac-dec` reference decoder's default PCM output cap.
///
/// FDK PCM downmix `pcmDmx_Reset` defaults `numOutChannelsMax = 6`
/// (`pcmdmx_lib.cpp`), and `aac-dec.c` never sets
/// `AAC_PCM_MAX_OUTPUT_CHANNELS`. Decoding a compliant 7.1 (config 7) stream
/// therefore succeeds but writes a 6-channel WAV (the default FDK 7.1→5.1
/// downmix), not 8 channels. Full 8-channel 7.1 channel order and LFE
/// isolation are validated by the local FFmpeg 9.1 and CoreAudio tests in
/// `tests/multichannel_validation.rs` and converter
/// `tests/independent_decode.rs`.
const FDK_AAC_DEC_DEFAULT_MAX_OUTPUT_CHANNELS: usize = 6;

/// Validate the reference decoder's config-7 output under its documented
/// default 6-channel PCM cap: successful decode (checked by
/// [`decode_adts_aac_dec`]), 48 kHz, exactly 6 output channels, decoded
/// length against the emitted frame count using 6 channels, and a non-silence
/// sanity floor. This intentionally does not assert 8-channel identity/LFE;
/// those are covered by FFmpeg 9.1 + CoreAudio.
fn assert_reference_7_1_fdk_default_downmix(
    decoded: &[i16],
    sample_rate: u32,
    channels: usize,
    emitted_frames: usize,
    tag: &str,
) -> f64 {
    assert_eq!(sample_rate, 48_000, "{tag}: decoded sample rate");
    assert_eq!(
        channels, FDK_AAC_DEC_DEFAULT_MAX_OUTPUT_CHANNELS,
        "{tag}: FDK aac-dec default PCM output is 6 channels (7.1→5.1 downmix)"
    );
    assert_decoded_length(decoded, channels, emitted_frames, tag);
    let windows = interior_channels(decoded, channels, 8192, 4096);
    let mut min_rms = f64::INFINITY;
    for (ch, window) in windows.iter().enumerate() {
        let level = rms(window);
        assert!(
            level > 50.0,
            "{tag} downmix ch{ch}: decoded RMS {level:.1} too low (silent output)"
        );
        min_rms = min_rms.min(level);
    }
    min_rms
}

#[test]
#[ignore = "requires AAC_DEC_BIN; run in decode-validation CI with --ignored"]
fn reference_aac_dec_adts_decode_channel_order_all_layouts_both_engines() {
    for layout in adts_layouts() {
        for engine in [PsyEngineKind::Fpe, PsyEngineKind::Q31] {
            let tag = format!(
                "reference-adts-{}-{}",
                layout.label,
                if matches!(engine, PsyEngineKind::Fpe) {
                    "fpe"
                } else {
                    "q31"
                }
            );
            let frequencies = channel_order_frequencies(layout);
            let pcm = tone_pcm(48_000, &frequencies, FIXTURE_FRAMES, FIXTURE_AMP);
            let cfg = config_for(
                48_000,
                layout.channels as u32,
                TransportType::Adts,
                engine,
                RateMode::Vbr(VbrMode::Vbr6),
            );
            let (adts, frames) = encode_all(cfg, &pcm);
            let (sample_rate, channels, decoded) = decode_adts_aac_dec(&adts, &tag);
            if layout.channel_config == 7 {
                let min_rms = assert_reference_7_1_fdk_default_downmix(
                    &decoded,
                    sample_rate,
                    channels,
                    frames.len(),
                    &tag,
                );
                eprintln!(
                    "MC5_DECODE {tag}: transport=adts decoder=aac-dec frames={} decoded_channels={} (fdk default downmix) min_rms={min_rms:.1}",
                    frames.len(),
                    channels
                );
                continue;
            }
            assert_eq!(sample_rate, 48_000, "{tag}: decoded sample rate");
            assert_eq!(channels, layout.channels, "{tag}: decoded channels");
            assert_decoded_length(&decoded, layout.channels, frames.len(), &tag);
            let identity: Vec<usize> = (0..layout.channels).collect();
            let worst_ratio = assert_channel_order(
                &decoded,
                layout.channels,
                48_000,
                &frequencies,
                &identity,
                &tag,
            );
            eprintln!(
                "MC5_DECODE {tag}: transport=adts decoder=aac-dec frames={} min_tone_ratio={worst_ratio:.2}",
                frames.len()
            );
        }
    }
}

#[test]
#[ignore = "requires AAC_DEC_BIN; run in decode-validation CI with --ignored"]
fn reference_aac_dec_adts_lfe_content_and_isolation_both_engines() {
    for layout in lfe_layouts().filter(|layout| layout.channel_config <= 7) {
        for engine in [PsyEngineKind::Fpe, PsyEngineKind::Q31] {
            let tag = format!(
                "reference-adts-lfe-{}-{}",
                layout.label,
                if matches!(engine, PsyEngineKind::Fpe) {
                    "fpe"
                } else {
                    "q31"
                }
            );
            let frequencies = lfe_frequencies(layout);
            let pcm = tone_pcm(48_000, &frequencies, FIXTURE_FRAMES, FIXTURE_AMP);
            let cfg = config_for(
                48_000,
                layout.channels as u32,
                TransportType::Adts,
                engine,
                RateMode::Vbr(VbrMode::Vbr6),
            );
            let (adts, frames) = encode_all(cfg, &pcm);
            let (sample_rate, channels, decoded) = decode_adts_aac_dec(&adts, &tag);
            if layout.channel_config == 7 {
                let min_rms = assert_reference_7_1_fdk_default_downmix(
                    &decoded,
                    sample_rate,
                    channels,
                    frames.len(),
                    &tag,
                );
                eprintln!(
                    "MC5_LFE {tag}: transport=adts decoder=aac-dec frames={} decoded_channels={} (fdk default downmix) min_rms={min_rms:.1}",
                    frames.len(),
                    channels
                );
                continue;
            }
            assert_eq!(sample_rate, 48_000, "{tag}: decoded sample rate");
            assert_eq!(channels, layout.channels, "{tag}: decoded channels");
            assert_decoded_length(&decoded, layout.channels, frames.len(), &tag);
            let identity: Vec<usize> = (0..layout.channels).collect();
            let lfe_output = layout.lfe_wav.expect("LFE layout");
            let worst_ratio = assert_channel_order(
                &decoded,
                layout.channels,
                48_000,
                &frequencies,
                &identity,
                &tag,
            );
            let (low, leak, mid_in_lfe) = assert_lfe_isolation(
                &decoded,
                layout,
                48_000,
                &frequencies,
                &identity,
                lfe_output,
                &tag,
            );
            eprintln!(
                "MC5_LFE {tag}: transport=adts decoder=aac-dec frames={} lfe_power={low:.1} max_leak_ratio={leak:.5} max_mid_in_lfe={mid_in_lfe:.5} min_tone_ratio={worst_ratio:.2}",
                frames.len()
            );
        }
    }
}
