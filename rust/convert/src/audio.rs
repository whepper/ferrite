use std::fs::File;
use std::path::Path;

use symphonia::core::codecs::audio::well_known::{
    CODEC_ID_ALAC, CODEC_ID_FLAC, CODEC_ID_PCM_F32BE, CODEC_ID_PCM_F32BE_PLANAR,
    CODEC_ID_PCM_F32LE, CODEC_ID_PCM_F32LE_PLANAR, CODEC_ID_PCM_F64BE, CODEC_ID_PCM_F64BE_PLANAR,
    CODEC_ID_PCM_F64LE, CODEC_ID_PCM_F64LE_PLANAR, CODEC_ID_PCM_S16BE, CODEC_ID_PCM_S16BE_PLANAR,
    CODEC_ID_PCM_S16LE, CODEC_ID_PCM_S16LE_PLANAR, CODEC_ID_PCM_S24BE, CODEC_ID_PCM_S24BE_PLANAR,
    CODEC_ID_PCM_S24LE, CODEC_ID_PCM_S24LE_PLANAR, CODEC_ID_PCM_S32BE, CODEC_ID_PCM_S32BE_PLANAR,
    CODEC_ID_PCM_S32LE, CODEC_ID_PCM_S32LE_PLANAR, CODEC_ID_PCM_S8, CODEC_ID_PCM_S8_PLANAR,
    CODEC_ID_PCM_U16BE, CODEC_ID_PCM_U16BE_PLANAR, CODEC_ID_PCM_U16LE, CODEC_ID_PCM_U16LE_PLANAR,
    CODEC_ID_PCM_U24BE, CODEC_ID_PCM_U24BE_PLANAR, CODEC_ID_PCM_U24LE, CODEC_ID_PCM_U24LE_PLANAR,
    CODEC_ID_PCM_U32BE, CODEC_ID_PCM_U32BE_PLANAR, CODEC_ID_PCM_U32LE, CODEC_ID_PCM_U32LE_PLANAR,
    CODEC_ID_PCM_U8, CODEC_ID_PCM_U8_PLANAR,
};
use symphonia::core::codecs::audio::{AudioCodecId, AudioDecoder, AudioDecoderOptions};
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, FormatReader, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;

use crate::{AudioProperties, ConvertError};

/// Probe hint for a supported input extension, or `None` to let Symphonia
/// score by content alone for any other file name.
pub(crate) fn hint_for_path(path: &Path) -> Option<&'static str> {
    match path
        .extension()
        .and_then(|extension| extension.to_str())
        .map(|extension| extension.to_ascii_lowercase())
        .as_deref()
    {
        Some("flac") => Some("flac"),
        Some("wav") => Some("wav"),
        Some("aiff" | "aif") => Some("aiff"),
        Some("m4a") => Some("m4a"),
        Some("mp4") => Some("mp4"),
        Some("alac") => Some("alac"),
        _ => None,
    }
}

/// Effective bits per sample for floating-point PCM codecs. The RIFF
/// reader reports `bits_per_sample = None` for float WAVE/AIFF, so the
/// codec identity is the only source for the exact width; returning it
/// here lets `AudioProperties::validate` reject float input with
/// `UnsupportedBitDepth` instead of a generic missing-properties error.
fn float_pcm_bits(codec: AudioCodecId) -> Option<u32> {
    match codec {
        CODEC_ID_PCM_F32LE
        | CODEC_ID_PCM_F32LE_PLANAR
        | CODEC_ID_PCM_F32BE
        | CODEC_ID_PCM_F32BE_PLANAR => Some(32),
        CODEC_ID_PCM_F64LE
        | CODEC_ID_PCM_F64LE_PLANAR
        | CODEC_ID_PCM_F64BE
        | CODEC_ID_PCM_F64BE_PLANAR => Some(64),
        _ => None,
    }
}

/// Whether `codec` is admitted as converter input: FLAC, any PCM
/// variant (width is gated separately by `AudioProperties::validate`),
/// or ALAC. Everything else — AAC/MP3/Vorbis in an MP4 or other
/// container — is rejected as `UnsupportedInput` at open, so e.g. an
/// AAC `.m4a` can never be mistaken for an ALAC input.
fn is_admitted_codec(codec: AudioCodecId) -> bool {
    matches!(
        codec,
        CODEC_ID_ALAC
            | CODEC_ID_FLAC
            | CODEC_ID_PCM_S8
            | CODEC_ID_PCM_S8_PLANAR
            | CODEC_ID_PCM_S16LE
            | CODEC_ID_PCM_S16LE_PLANAR
            | CODEC_ID_PCM_S16BE
            | CODEC_ID_PCM_S16BE_PLANAR
            | CODEC_ID_PCM_S24LE
            | CODEC_ID_PCM_S24LE_PLANAR
            | CODEC_ID_PCM_S24BE
            | CODEC_ID_PCM_S24BE_PLANAR
            | CODEC_ID_PCM_S32LE
            | CODEC_ID_PCM_S32LE_PLANAR
            | CODEC_ID_PCM_S32BE
            | CODEC_ID_PCM_S32BE_PLANAR
            | CODEC_ID_PCM_U8
            | CODEC_ID_PCM_U8_PLANAR
            | CODEC_ID_PCM_U16LE
            | CODEC_ID_PCM_U16LE_PLANAR
            | CODEC_ID_PCM_U16BE
            | CODEC_ID_PCM_U16BE_PLANAR
            | CODEC_ID_PCM_U24LE
            | CODEC_ID_PCM_U24LE_PLANAR
            | CODEC_ID_PCM_U24BE
            | CODEC_ID_PCM_U24BE_PLANAR
            | CODEC_ID_PCM_U32LE
            | CODEC_ID_PCM_U32LE_PLANAR
            | CODEC_ID_PCM_U32BE
            | CODEC_ID_PCM_U32BE_PLANAR
            | CODEC_ID_PCM_F32LE
            | CODEC_ID_PCM_F32LE_PLANAR
            | CODEC_ID_PCM_F32BE
            | CODEC_ID_PCM_F32BE_PLANAR
            | CODEC_ID_PCM_F64LE
            | CODEC_ID_PCM_F64LE_PLANAR
            | CODEC_ID_PCM_F64BE
            | CODEC_ID_PCM_F64BE_PLANAR
    )
}

/// Bit depth from an ALAC magic cookie. Symphonia's isomp4 reader
/// parses the cookie for channels/sample-rate/extra data but never
/// copies its bit-depth byte into the codec parameters, so for ALAC
/// tracks the width lives only at cookie offset 5 (after the u32
/// frame length and the compatible-version byte). Verified against
/// ffmpeg-encoded 16- and 24-bit fixtures.
fn alac_cookie_bits(codec: AudioCodecId, extra_data: &Option<Box<[u8]>>) -> Option<u32> {
    if codec != CODEC_ID_ALAC {
        return None;
    }
    let cookie = extra_data.as_ref()?;
    let depth = u32::from(*cookie.get(5)?);
    (1..=32).contains(&depth).then_some(depth)
}

/// Probe only the audio codec identity of `path` (no decode), for
/// batch discovery's `.m4a` sniff. `None` means the file could not be
/// probed at all; callers decide how to treat unknown codecs.
pub(crate) fn probe_audio_codec(path: &Path) -> Option<AudioCodecId> {
    let file = File::open(path).ok()?;
    let source = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(extension) = hint_for_path(path) {
        hint.with_extension(extension);
    }
    let format = symphonia::default::get_probe()
        .probe(
            &hint,
            source,
            FormatOptions::default(),
            MetadataOptions::default(),
        )
        .ok()?;
    let track = format.default_track(TrackType::Audio)?;
    let params = track.codec_params.as_ref()?.audio()?;
    Some(params.codec)
}

/// Whether `codec` is ALAC — the batch `.m4a` admission test.
pub(crate) fn is_alac_codec(codec: AudioCodecId) -> bool {
    codec == CODEC_ID_ALAC
}

/// A validated FLAC, WAV, AIFF, or ALAC-in-M4A stream and its decoder, producing
/// interleaved `i16` PCM under the converter's fixed input envelope
/// (44.1/48 kHz, mono/stereo, 16-bit or 24-bit integer; see
/// `AudioProperties::validate`).
pub(crate) struct AudioSource {
    format: Box<dyn FormatReader>,
    decoder: Box<dyn AudioDecoder>,
    track_id: u32,
    properties: AudioProperties,
}

impl AudioSource {
    pub(crate) fn open(path: &Path) -> Result<Self, ConvertError> {
        let file =
            File::open(path).map_err(|err| ConvertError::InputOpen(path.to_path_buf(), err))?;
        let metadata = file
            .metadata()
            .map_err(|err| ConvertError::InputOpen(path.to_path_buf(), err))?;
        if !metadata.is_file() {
            return Err(ConvertError::InputNotFile(path.to_path_buf()));
        }

        let source = MediaSourceStream::new(Box::new(file), Default::default());
        let mut hint = Hint::new();
        if let Some(extension) = hint_for_path(path) {
            hint.with_extension(extension);
        }
        let format = symphonia::default::get_probe()
            .probe(
                &hint,
                source,
                FormatOptions::default(),
                MetadataOptions::default(),
            )
            .map_err(|_| ConvertError::UnsupportedInput(path.to_path_buf()))?;

        let (track_id, properties, decoder) = {
            let track = format
                .default_track(TrackType::Audio)
                .ok_or(ConvertError::MissingAudioTrack)?;
            let params = track
                .codec_params
                .as_ref()
                .and_then(|params| params.audio())
                .ok_or(ConvertError::MissingAudioProperties)?;

            let sample_rate = params
                .sample_rate
                .ok_or(ConvertError::MissingAudioProperties)?;
            let channels = params
                .channels
                .as_ref()
                .map(|channels| channels.count())
                .ok_or(ConvertError::MissingAudioProperties)?;
            let channels =
                u32::try_from(channels).map_err(|_| ConvertError::MissingAudioProperties)?;
            if !is_admitted_codec(params.codec) {
                return Err(ConvertError::UnsupportedInput(path.to_path_buf()));
            }
            let bits_per_sample = params
                .bits_per_sample
                .or_else(|| float_pcm_bits(params.codec))
                .or_else(|| alac_cookie_bits(params.codec, &params.extra_data))
                .ok_or(ConvertError::MissingAudioProperties)?;
            let properties = AudioProperties {
                sample_rate,
                channels,
                bits_per_sample,
            };
            properties.validate()?;

            let mut options = AudioDecoderOptions::default();
            options.verify = true;
            let decoder = symphonia::default::get_codecs()
                .make_audio_decoder(params, &options)
                .map_err(|_| ConvertError::UnsupportedInput(path.to_path_buf()))?;

            (track.id, properties, decoder)
        };

        Ok(Self {
            format,
            decoder,
            track_id,
            properties,
        })
    }

    pub(crate) fn properties(&self) -> AudioProperties {
        self.properties
    }

    /// Decode the next audio packet into interleaved `i16` PCM.
    ///
    /// Returns `false` at end of stream. The destination vector is replaced
    /// with exactly the samples from one decoded packet. Samples wider than
    /// 16 bits arrive left-justified from the decoder and are truncated to
    /// their top 16 bits by Symphonia's conversion; callers disclose that
    /// reduction (see `AudioProperties::validate`).
    pub(crate) fn next_pcm(&mut self, pcm: &mut Vec<i16>) -> Result<bool, ConvertError> {
        loop {
            let packet = match self.format.next_packet() {
                Ok(Some(packet)) => packet,
                Ok(None) => return Ok(false),
                Err(_) => return Err(ConvertError::DecodeFailed),
            };
            if packet.track_id != self.track_id {
                continue;
            }

            let decoded = self
                .decoder
                .decode(&packet)
                .map_err(|_| ConvertError::DecodeFailed)?;
            if decoded.spec().rate() != self.properties.sample_rate
                || decoded.spec().channels().count() != self.properties.channels as usize
            {
                return Err(ConvertError::DecodeFailed);
            }
            decoded.copy_to_vec_interleaved::<i16>(pcm);
            return Ok(true);
        }
    }

    /// Run the decoder's end-of-stream verification.
    ///
    /// FLAC carries an MD5 of the unencoded PCM. A present-but-mismatched
    /// checksum is treated as a decode failure. WAV/AIFF PCM decoders
    /// report no verification result (`None`), which passes.
    pub(crate) fn verify(&mut self) -> Result<(), ConvertError> {
        if self.decoder.finalize().verify_ok == Some(false) {
            return Err(ConvertError::DecodeFailed);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    fn fixture(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures")
            .join(name)
    }

    #[test]
    fn decodes_stereo_16_bit_interleaved_pcm() {
        let mut source = AudioSource::open(&fixture("stereo-48k-16.flac")).unwrap();
        assert_eq!(
            source.properties(),
            AudioProperties {
                sample_rate: 48_000,
                channels: 2,
                bits_per_sample: 16,
            }
        );

        let mut pcm = Vec::new();
        let mut all = Vec::new();
        while source.next_pcm(&mut pcm).unwrap() {
            all.extend_from_slice(&pcm);
        }
        source.verify().unwrap();

        assert_eq!(all.len(), 12_000 * 2);
        assert_eq!(
            &all[0..6],
            &[-12_000, 12_000, -11_998, 11_998, -11_996, 11_996]
        );
        // Crossing the encoder's 8,000-frame chunk boundary must not disturb
        // the canonical left/right interleaving.
        assert_eq!(
            &all[8_000 * 2..8_000 * 2 + 4],
            &[4_000, -4_000, 4_002, -4_002]
        );
    }

    #[test]
    fn accepts_24_bit_input_truncated_to_top_16_bits() {
        let mut source = AudioSource::open(&fixture("stereo-48k-24.flac")).unwrap();
        assert_eq!(
            source.properties(),
            AudioProperties {
                sample_rate: 48_000,
                channels: 2,
                bits_per_sample: 24,
            }
        );

        let mut pcm = Vec::new();
        let mut all = Vec::new();
        while source.next_pcm(&mut pcm).unwrap() {
            all.extend_from_slice(&pcm);
        }
        source.verify().unwrap();

        // Fixture signal: (i * 1000 - 500000, 500000 - i * 1000), i in 0..1000.
        // Truncation keeps the top 16 bits (arithmetic >> 8, floor): hand-computed.
        assert_eq!(all.len(), 1000 * 2);
        assert_eq!(&all[0..4], &[-1954, 1953, -1950, 1949]);
    }

    #[test]
    fn truncates_24_bit_boundary_values_exactly() {
        let mut source = AudioSource::open(&fixture("boundary-48k-24.flac")).unwrap();
        assert_eq!(source.properties().bits_per_sample, 24);

        let mut pcm = Vec::new();
        let mut all = Vec::new();
        while source.next_pcm(&mut pcm).unwrap() {
            all.extend_from_slice(&pcm);
        }
        source.verify().unwrap();

        // Hand-computed literals for the crafted 24-bit vector (see
        // fixtures/README.md): arithmetic right shift by 8, floor for
        // negatives, exact at both full-scale extremes.
        assert_eq!(
            &all[0..16],
            &[
                32767, -32768, // 0x7FFFFF, -0x800000
                -1, 0, // -1, 1
                0, 0, // silence
                0, 1, // 255, 256
                -1, -1, // -256, -255
                4660, -4661, // 0x123456, -0x123456
                32767, -32767, // 2^23 - 256, -(2^23 - 256)
                -32768, 32766, // -(2^23 - 255), 2^23 - 257
            ]
        );
        // Ramp (i * 257, -(i * 257)), i in 0..64: channel order and breadth.
        assert_eq!(all.len(), (8 + 64) * 2);
        for (i, pair) in all[16..].chunks_exact(2).enumerate() {
            let v = (i as i32) * 257;
            assert_eq!(pair[0], (v >> 8) as i16, "left ramp sample {i}");
            assert_eq!(pair[1], ((-v) >> 8) as i16, "right ramp sample {i}");
        }
    }

    #[test]
    fn accepts_mono_24_bit_input() {
        let mut source = AudioSource::open(&fixture("mono-441k-24.flac")).unwrap();
        assert_eq!(
            source.properties(),
            AudioProperties {
                sample_rate: 44_100,
                channels: 1,
                bits_per_sample: 24,
            }
        );

        let mut pcm = Vec::new();
        let mut frames = 0usize;
        while source.next_pcm(&mut pcm).unwrap() {
            frames += pcm.len();
        }
        source.verify().unwrap();
        assert_eq!(frames, 1000);
    }

    #[test]
    fn rejects_unsupported_sample_rate() {
        let err = match AudioSource::open(&fixture("mono-32k-16.flac")) {
            Ok(_) => panic!("32 kHz input was accepted"),
            Err(err) => err,
        };
        assert!(matches!(err, ConvertError::UnsupportedSampleRate(32_000)));
    }

    #[test]
    fn wav_and_aiff_decode_the_same_pcm_as_flac() {
        // stereo-48k-16.wav/.aiff carry the exact PCM of the FLAC fixture.
        for name in ["stereo-48k-16.wav", "stereo-48k-16.aiff"] {
            let mut source = AudioSource::open(&fixture(name)).unwrap();
            assert_eq!(
                source.properties(),
                AudioProperties {
                    sample_rate: 48_000,
                    channels: 2,
                    bits_per_sample: 16,
                },
                "{name}"
            );
            let mut pcm = Vec::new();
            let mut all = Vec::new();
            while source.next_pcm(&mut pcm).unwrap() {
                all.extend_from_slice(&pcm);
            }
            source.verify().unwrap();
            assert_eq!(all.len(), 12_000 * 2, "{name}");
            assert_eq!(
                &all[0..6],
                &[-12_000, 12_000, -11_998, 11_998, -11_996, 11_996],
                "{name}"
            );
        }
        // mono-441k-16.wav/.aiff: same 3,000-frame signal as the FLAC.
        for name in ["mono-441k-16.wav", "mono-441k-16.aiff"] {
            let mut source = AudioSource::open(&fixture(name)).unwrap();
            assert_eq!(source.properties().sample_rate, 44_100, "{name}");
            assert_eq!(source.properties().channels, 1, "{name}");
            let mut pcm = Vec::new();
            let mut frames = 0usize;
            while source.next_pcm(&mut pcm).unwrap() {
                frames += pcm.len();
            }
            source.verify().unwrap();
            assert_eq!(frames, 3_000, "{name}");
        }
    }

    #[test]
    fn wav_and_aiff_24_bit_truncate_like_flac() {
        for name in ["stereo-48k-24.wav", "stereo-48k-24.aiff"] {
            let mut source = AudioSource::open(&fixture(name)).unwrap();
            assert_eq!(source.properties().bits_per_sample, 24, "{name}");
            let mut pcm = Vec::new();
            assert!(source.next_pcm(&mut pcm).unwrap(), "{name}");
            assert_eq!(&pcm[0..4], &[-1954, 1953, -1950, 1949], "{name}");
            source.verify().unwrap();
        }
        for name in ["mono-441k-24.wav", "mono-441k-24.aiff"] {
            let mut source = AudioSource::open(&fixture(name)).unwrap();
            let mut pcm = Vec::new();
            let mut frames = 0usize;
            while source.next_pcm(&mut pcm).unwrap() {
                frames += pcm.len();
            }
            source.verify().unwrap();
            assert_eq!(frames, 1_000, "{name}");
        }
    }

    #[test]
    fn rejects_32_bit_float_and_int_wav() {
        for name in ["float-stereo-48k.wav", "int32-stereo-48k.wav"] {
            let err = match AudioSource::open(&fixture(name)) {
                Ok(_) => panic!("32-bit input was accepted: {name}"),
                Err(err) => err,
            };
            assert!(
                matches!(err, ConvertError::UnsupportedBitDepth(32)),
                "{name}: {err:?}"
            );
        }
    }

    #[test]
    fn alac_m4a_decode_is_sample_exact() {
        // stereo-48k-16.m4a carries the exact PCM of the FLAC fixture;
        // bit depth comes from the ALAC magic cookie (Symphonia's
        // isomp4 reader does not surface it in codec parameters).
        let mut source = AudioSource::open(&fixture("stereo-48k-16.m4a")).unwrap();
        assert_eq!(
            source.properties(),
            AudioProperties {
                sample_rate: 48_000,
                channels: 2,
                bits_per_sample: 16,
            }
        );
        let mut pcm = Vec::new();
        let mut all = Vec::new();
        while source.next_pcm(&mut pcm).unwrap() {
            all.extend_from_slice(&pcm);
        }
        source.verify().unwrap();
        assert_eq!(all.len(), 12_000 * 2);
        assert_eq!(
            &all[0..6],
            &[-12_000, 12_000, -11_998, 11_998, -11_996, 11_996]
        );
        assert_eq!(&all[all.len() - 4..], &[11_996, -11_996, 11_998, -11_998]);

        let mut source = AudioSource::open(&fixture("stereo-48k-24.m4a")).unwrap();
        assert_eq!(source.properties().bits_per_sample, 24);
        let mut pcm = Vec::new();
        assert!(source.next_pcm(&mut pcm).unwrap());
        assert_eq!(&pcm[0..4], &[-1954, 1953, -1950, 1949]);
        source.verify().unwrap();

        let mut source = AudioSource::open(&fixture("mono-441k-16.m4a")).unwrap();
        assert_eq!(
            source.properties(),
            AudioProperties {
                sample_rate: 44_100,
                channels: 1,
                bits_per_sample: 16,
            }
        );
        let mut pcm = Vec::new();
        let mut frames = 0usize;
        let mut is_first_packet = true;
        while source.next_pcm(&mut pcm).unwrap() {
            if is_first_packet {
                assert_eq!(pcm[0], -10_000);
                is_first_packet = false;
            }
            frames += pcm.len();
        }
        source.verify().unwrap();
        assert_eq!(frames, 3_000);
    }

    #[test]
    fn rejects_unsupported_channel_count() {
        let err = match AudioSource::open(&fixture("three-channel-48k-16.flac")) {
            Ok(_) => panic!("three-channel input was accepted"),
            Err(err) => err,
        };
        assert!(matches!(err, ConvertError::UnsupportedChannels(3)));
    }
}
