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
                "MC5_LFE {tag}: transport=adts decoder=aac-dec lfe_power={low:.1} max_leak_ratio={leak:.5} max_mid_in_lfe={mid_in_lfe:.5} min_tone_ratio={worst_ratio:.2}"
            );
        }
    }
}
