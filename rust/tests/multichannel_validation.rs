//! MC.5 independent decode validation, channel-order and LFE verification.
//!
//! Public `Encoder` -> ADTS (configs 1–7) or Raw (+ASC via a minimal M4A
//! wrapper) -> independent decoder (FFmpeg; macOS CoreAudio `afconvert`)
//! -> per-channel tone energy (Goertzel) and LFE isolation checks.
//!
//! FFmpeg-gated tests are `#[ignore]`d like `decoded_fidelity.rs`; CI's
//! `independent-m4a-verify` ffmpeg lane runs them with `--ignored` and fails
//! loudly if `ffmpeg`/`ffprobe` is missing or reports decode errors. macOS
//! CoreAudio tests are compiled only on macOS and are also `#[ignore]`d so a
//! plain local `cargo test` needs no external decoder; run them explicitly
//! with `cargo test --test multichannel_validation coreaudio -- --ignored`.
//!
//! No binary fixtures are committed: every fixture is generated
//! deterministically in memory (`mc5_common`).

mod mc5_common;

use std::fs;

use ferrite_aac::aac_enc::config::{PsyEngineKind, TransportType, VbrMode, FRAME_LENGTH};

use mc5_common::*;

/// FFmpeg decodes AAC to its standard channel layout (WAVE order for these
/// layouts): output channel `k` carries WAV input channel `k`.
fn wav_order_identity(layout: Layout) -> (Vec<usize>, usize) {
    let mapping: Vec<usize> = (0..layout.channels).collect();
    let lfe_output = layout.lfe_wav.expect("LFE layout");
    (mapping, lfe_output)
}

/// macOS CoreAudio (`afconvert` WAV export) emits decoded channels in
/// MPEG/coder (element) order, so decoded output channel `c` must carry
/// the WAV input channel named by `ChannelMode::map_cfg()[c]`.
fn coreaudio_coder_order(layout: Layout) -> (Vec<usize>, usize) {
    let mapping = layout.mode.map_cfg().to_vec();
    let lfe_output = layout
        .lfe_wav
        .map(|wav| {
            mapping
                .iter()
                .position(|&mapped| mapped == wav)
                .expect("LFE WAV channel present in mapCfg")
        })
        .unwrap_or(0);
    (mapping, lfe_output)
}

#[test]
#[ignore = "requires ffmpeg and ffprobe on PATH"]
fn ffmpeg_adts_decode_validation_channel_order_all_layouts_both_engines() {
    for layout in adts_layouts() {
        for engine in [PsyEngineKind::Fpe, PsyEngineKind::Q31] {
            let tag = format!(
                "ffmpeg-adts-{}-{}-{}",
                layout.label,
                if matches!(engine, PsyEngineKind::Fpe) {
                    "fpe"
                } else {
                    "q31"
                },
                layout.channel_config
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
            assert_eq!(
                cfg.audio_specific_config().unwrap()[1] >> 3 & 0x0F,
                layout.channel_config as u8
            );
            let (adts, frames) = encode_all(cfg, &pcm);
            assert!(frames.len() > 1, "{tag}: too few ADTS frames");

            // Structural ADTS check: every frame carries this layout's
            // channel_configuration (the 3-bit field) and tiles the stream.
            let mut off = 0usize;
            let mut counted = 0usize;
            while off < adts.len() {
                assert!(off + 7 <= adts.len(), "{tag}: truncated ADTS header");
                assert_eq!(adts[off], 0xFF, "{tag}: sync high");
                assert_eq!(adts[off + 1] & 0xF0, 0xF0, "{tag}: sync low");
                let chan_cfg =
                    (u32::from(adts[off + 2] & 0x01) << 2) | (u32::from(adts[off + 3] >> 6) & 0x03);
                assert_eq!(
                    chan_cfg, layout.channel_config,
                    "{tag}: ADTS channel_configuration"
                );
                let len = ((usize::from(adts[off + 3] & 0x03)) << 11)
                    | (usize::from(adts[off + 4]) << 3)
                    | (usize::from(adts[off + 5]) >> 5);
                assert!(len >= 7 && off + len <= adts.len(), "{tag}: ADTS length");
                off += len;
                counted += 1;
            }
            assert_eq!(off, adts.len(), "{tag}: ADTS stream must tile exactly");
            assert_eq!(counted, frames.len(), "{tag}: ADTS frame count");

            let aac = temp_path(&tag, "aac");
            fs::write(&aac, &adts).expect("write ADTS file for ffprobe");
            probe_with_ffprobe(&aac, &tag, 48_000, layout.channels);
            let _ = fs::remove_file(&aac);

            let decoded = decode_adts_ffmpeg(&adts, &tag);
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
                "MC5_DECODE {tag}: transport=adts decoder=ffmpeg frames={} min_tone_ratio={worst_ratio:.2}",
                frames.len()
            );
        }
    }
}

#[test]
#[ignore = "requires ffmpeg and ffprobe on PATH"]
fn ffmpeg_adts_cbr_decode_validation_all_layouts_both_engines() {
    for layout in adts_layouts() {
        let effective = if layout.lfe_wav.is_some() {
            (layout.channels - 1) as u32
        } else {
            layout.channels as u32
        };
        let target = 64_000 * effective;
        for engine in [PsyEngineKind::Fpe, PsyEngineKind::Q31] {
            let tag = format!(
                "ffmpeg-adts-cbr-{}-{}",
                layout.label,
                if matches!(engine, PsyEngineKind::Fpe) {
                    "fpe"
                } else {
                    "q31"
                }
            );
            let frequencies = channel_order_frequencies(layout);
            let pcm = tone_pcm(48_000, &frequencies, 20, FIXTURE_AMP);
            let cfg = config_for(
                48_000,
                layout.channels as u32,
                TransportType::Adts,
                engine,
                RateMode::Cbr(target),
            );
            let (adts, frames) = encode_all(cfg, &pcm);
            let decoded = decode_adts_ffmpeg(&adts, &tag);
            assert_decoded_length(&decoded, layout.channels, frames.len(), &tag);
            let windows = interior_channels(&decoded, layout.channels, 8192, 4096);
            for (ch, window) in windows.iter().enumerate() {
                let level = rms(window);
                assert!(
                    level > 500.0,
                    "{tag} ch{ch}: decoded RMS {level:.1} too low"
                );
            }
            eprintln!(
                "MC5_DECODE {tag}: transport=adts rate=cbr target={target} decoder=ffmpeg frames={}",
                frames.len()
            );
        }
    }
}

#[test]
#[ignore = "requires ffmpeg on PATH"]
fn ffmpeg_adts_lfe_content_and_isolation_all_adts_lfe_layouts_both_engines() {
    for layout in lfe_layouts().filter(|layout| layout.channel_config <= 7) {
        for engine in [PsyEngineKind::Fpe, PsyEngineKind::Q31] {
            let tag = format!(
                "ffmpeg-adts-lfe-{}-{}",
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
            let decoded = decode_adts_ffmpeg(&adts, &tag);
            assert_decoded_length(&decoded, layout.channels, frames.len(), &tag);
            let (mapping, lfe_output) = wav_order_identity(layout);
            let worst_ratio = assert_channel_order(
                &decoded,
                layout.channels,
                48_000,
                &frequencies,
                &mapping,
                &tag,
            );
            let (low, leak, mid_in_lfe) = assert_lfe_isolation(
                &decoded,
                layout,
                48_000,
                &frequencies,
                &mapping,
                lfe_output,
                &tag,
            );
            eprintln!(
                "MC5_LFE {tag}: transport=adts decoder=ffmpeg lfe_power={low:.1} max_leak_ratio={leak:.5} max_mid_in_lfe={mid_in_lfe:.5} min_tone_ratio={worst_ratio:.2}"
            );
        }
    }
}

#[test]
#[ignore = "requires ffmpeg and ffprobe on PATH"]
fn ffmpeg_raw_m4a_decode_validation_channel_order_all_layouts_both_engines() {
    for layout in PUBLIC_LAYOUTS {
        for engine in [PsyEngineKind::Fpe, PsyEngineKind::Q31] {
            let tag = format!(
                "ffmpeg-raw-{}-{}",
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
                TransportType::Raw,
                engine,
                RateMode::Vbr(VbrMode::Vbr6),
            );
            let asc = cfg.audio_specific_config().unwrap();
            assert_eq!(
                (asc[1] >> 3) & 0x0F,
                layout.channel_config as u8,
                "{tag}: ASC channel configuration"
            );
            let (raw_stream, frames) = encode_all(cfg, &pcm);
            let raw_total: usize = frames.iter().map(Vec::len).sum();
            assert_eq!(raw_stream.len(), raw_total, "{tag}: raw frame tiling");
            assert_eq!(
                frames.len(),
                (FIXTURE_FRAMES * FRAME_LENGTH + cfg.encoder_delay()).div_ceil(FRAME_LENGTH),
                "{tag}: raw frame count"
            );
            let m4a = build_m4a(&frames, 48_000, layout.channels as u16, asc);
            let m4a_path = temp_path(&tag, "m4a");
            fs::write(&m4a_path, &m4a).expect("write M4A for ffprobe");
            probe_with_ffprobe(&m4a_path, &tag, 48_000, layout.channels);
            let _ = fs::remove_file(&m4a_path);

            let decoded = decode_m4a_ffmpeg(&m4a, &tag);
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
                "MC5_DECODE {tag}: transport=raw decoder=ffmpeg frames={} asc={asc:02x?} min_tone_ratio={worst_ratio:.2}",
                frames.len()
            );
        }
    }
}

#[test]
#[ignore = "requires ffmpeg on PATH"]
fn ffmpeg_raw_m4a_lfe_content_and_isolation_all_lfe_layouts_both_engines() {
    for layout in lfe_layouts() {
        for engine in [PsyEngineKind::Fpe, PsyEngineKind::Q31] {
            let tag = format!(
                "ffmpeg-raw-lfe-{}-{}",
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
                TransportType::Raw,
                engine,
                RateMode::Vbr(VbrMode::Vbr6),
            );
            let asc = cfg.audio_specific_config().unwrap();
            let (_, frames) = encode_all(cfg, &pcm);
            let m4a = build_m4a(&frames, 48_000, layout.channels as u16, asc);
            let decoded = decode_m4a_ffmpeg(&m4a, &tag);
            assert_decoded_length(&decoded, layout.channels, frames.len(), &tag);
            let (mapping, lfe_output) = wav_order_identity(layout);
            let worst_ratio = assert_channel_order(
                &decoded,
                layout.channels,
                48_000,
                &frequencies,
                &mapping,
                &tag,
            );
            let (low, leak, mid_in_lfe) = assert_lfe_isolation(
                &decoded,
                layout,
                48_000,
                &frequencies,
                &mapping,
                lfe_output,
                &tag,
            );
            eprintln!(
                "MC5_LFE {tag}: transport=raw decoder=ffmpeg lfe_power={low:.1} max_leak_ratio={leak:.5} max_mid_in_lfe={mid_in_lfe:.5} min_tone_ratio={worst_ratio:.2}"
            );
        }
    }
}

#[cfg(target_os = "macos")]
mod coreaudio {
    use super::*;

    #[test]
    #[ignore = "requires macOS CoreAudio afconvert"]
    fn coreaudio_adts_decode_validation_channel_order_all_layouts_both_engines() {
        for sample_rate in [48_000u32, 44_100] {
            for layout in adts_layouts() {
                for engine in [PsyEngineKind::Fpe, PsyEngineKind::Q31] {
                    let tag = format!(
                        "coreaudio-adts-{}-{}-{}-{sample_rate}",
                        layout.label,
                        if matches!(engine, PsyEngineKind::Fpe) {
                            "fpe"
                        } else {
                            "q31"
                        },
                        layout.channel_config
                    );
                    let frequencies = channel_order_frequencies(layout);
                    let pcm = tone_pcm(sample_rate, &frequencies, FIXTURE_FRAMES, FIXTURE_AMP);
                    let cfg = config_for(
                        sample_rate,
                        layout.channels as u32,
                        TransportType::Adts,
                        engine,
                        RateMode::Vbr(VbrMode::Vbr6),
                    );
                    let (adts, frames) = encode_all(cfg, &pcm);
                    let (decoded_rate, decoded_channels, decoded) =
                        decode_adts_coreaudio(&adts, &tag);
                    assert_eq!(decoded_rate, sample_rate, "{tag}: decoded sample rate");
                    assert_eq!(decoded_channels, layout.channels, "{tag}: decoded channels");
                    assert_decoded_length(&decoded, layout.channels, frames.len(), &tag);
                    let (mapping, _) = coreaudio_coder_order(layout);
                    let worst_ratio = assert_channel_order(
                        &decoded,
                        layout.channels,
                        sample_rate,
                        &frequencies,
                        &mapping,
                        &tag,
                    );
                    eprintln!(
                        "MC5_DECODE {tag}: transport=adts decoder=coreaudio frames={} mapping={mapping:?} min_tone_ratio={worst_ratio:.2}",
                        frames.len()
                    );
                }
            }
        }
    }

    #[test]
    #[ignore = "requires macOS CoreAudio afconvert"]
    fn coreaudio_adts_lfe_content_and_isolation_all_adts_lfe_layouts_both_engines() {
        for layout in lfe_layouts().filter(|layout| layout.channel_config <= 7) {
            for engine in [PsyEngineKind::Fpe, PsyEngineKind::Q31] {
                let tag = format!(
                    "coreaudio-adts-lfe-{}-{}",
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
                let (decoded_rate, decoded_channels, decoded) = decode_adts_coreaudio(&adts, &tag);
                assert_eq!(decoded_rate, 48_000, "{tag}: decoded sample rate");
                assert_eq!(decoded_channels, layout.channels, "{tag}: decoded channels");
                assert_decoded_length(&decoded, layout.channels, frames.len(), &tag);
                let (mapping, lfe_output) = coreaudio_coder_order(layout);
                let worst_ratio = assert_channel_order(
                    &decoded,
                    layout.channels,
                    48_000,
                    &frequencies,
                    &mapping,
                    &tag,
                );
                let (low, leak, mid_in_lfe) = assert_lfe_isolation(
                    &decoded,
                    layout,
                    48_000,
                    &frequencies,
                    &mapping,
                    lfe_output,
                    &tag,
                );
                eprintln!(
                    "MC5_LFE {tag}: transport=adts decoder=coreaudio mapping={mapping:?} lfe_power={low:.1} max_leak_ratio={leak:.5} max_mid_in_lfe={mid_in_lfe:.5} min_tone_ratio={worst_ratio:.2}"
                );
            }
        }
    }

    #[test]
    #[ignore = "requires macOS CoreAudio afconvert"]
    fn coreaudio_raw_m4a_decode_validation_channel_order_all_layouts_both_engines() {
        for layout in PUBLIC_LAYOUTS {
            for engine in [PsyEngineKind::Fpe, PsyEngineKind::Q31] {
                let tag = format!(
                    "coreaudio-raw-{}-{}",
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
                    TransportType::Raw,
                    engine,
                    RateMode::Vbr(VbrMode::Vbr6),
                );
                let asc = cfg.audio_specific_config().unwrap();
                let (_, frames) = encode_all(cfg, &pcm);
                let m4a = build_m4a(&frames, 48_000, layout.channels as u16, asc);
                let (decoded_rate, decoded_channels, decoded) = decode_m4a_coreaudio(&m4a, &tag);
                assert_eq!(decoded_rate, 48_000, "{tag}: decoded sample rate");
                assert_eq!(decoded_channels, layout.channels, "{tag}: decoded channels");
                assert_decoded_length(&decoded, layout.channels, frames.len(), &tag);
                let (mapping, _) = coreaudio_coder_order(layout);
                let worst_ratio = assert_channel_order(
                    &decoded,
                    layout.channels,
                    48_000,
                    &frequencies,
                    &mapping,
                    &tag,
                );
                eprintln!(
                    "MC5_DECODE {tag}: transport=raw decoder=coreaudio frames={} asc={asc:02x?} mapping={mapping:?} min_tone_ratio={worst_ratio:.2}",
                    frames.len()
                );
            }
        }
    }

    #[test]
    #[ignore = "requires macOS CoreAudio afconvert"]
    fn coreaudio_raw_m4a_lfe_content_and_isolation_all_lfe_layouts_both_engines() {
        for layout in lfe_layouts() {
            for engine in [PsyEngineKind::Fpe, PsyEngineKind::Q31] {
                let tag = format!(
                    "coreaudio-raw-lfe-{}-{}",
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
                    TransportType::Raw,
                    engine,
                    RateMode::Vbr(VbrMode::Vbr6),
                );
                let asc = cfg.audio_specific_config().unwrap();
                let (_, frames) = encode_all(cfg, &pcm);
                let m4a = build_m4a(&frames, 48_000, layout.channels as u16, asc);
                let (decoded_rate, decoded_channels, decoded) = decode_m4a_coreaudio(&m4a, &tag);
                assert_eq!(decoded_rate, 48_000, "{tag}: decoded sample rate");
                assert_eq!(decoded_channels, layout.channels, "{tag}: decoded channels");
                assert_decoded_length(&decoded, layout.channels, frames.len(), &tag);
                let (mapping, lfe_output) = coreaudio_coder_order(layout);
                let worst_ratio = assert_channel_order(
                    &decoded,
                    layout.channels,
                    48_000,
                    &frequencies,
                    &mapping,
                    &tag,
                );
                let (low, leak, mid_in_lfe) = assert_lfe_isolation(
                    &decoded,
                    layout,
                    48_000,
                    &frequencies,
                    &mapping,
                    lfe_output,
                    &tag,
                );
                eprintln!(
                    "MC5_LFE {tag}: transport=raw decoder=coreaudio mapping={mapping:?} lfe_power={low:.1} max_leak_ratio={leak:.5} max_mid_in_lfe={mid_in_lfe:.5} min_tone_ratio={worst_ratio:.2}"
                );
            }
        }
    }
}
