use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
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
use symphonia::core::io::{MediaSource, MediaSourceStream};
use symphonia::core::meta::MetadataOptions;

use crate::dither::{ClipStats, DitherMode, WideTo16};
use crate::resample::{ResampleMode, StreamResampler};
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
/// here lets `AudioProperties::validate` admit 32-bit float input (and
/// reject 64-bit float with `UnsupportedBitDepth`) instead of failing
/// with a generic missing-properties error.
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

/// A header shape that makes Symphonia 0.6.1's RIFF reader overflow a
/// `u16` multiply (`num_channels * bytes_per_sample`) while probing, which
/// panics in overflow-checked builds. Neither shape can occur in a valid
/// converter input (channels are gated to 1-8 later), so rejecting it in
/// [`probe_hazard`] preserves every accepted input's behavior while turning
/// the debug-build panic into the typed error the release build produces
/// (the multiply wraps there and probing then fails or reports the absurd
/// channel count).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ProbeHazard {
    /// WAV PCM `fmt` whose channel count overflows Symphonia's `u16`
    /// block-align multiply during probing (probing then fails there).
    WavPcmChannelOverflow,
    /// AIFF/AIFC PCM `COMM` whose channel count overflows the same multiply
    /// in `make_packet_info` (probing succeeds there and reports the count).
    AiffPcmChannelOverflow {
        /// Declared channel count.
        channels: u16,
        /// Effective PCM bits per sample after Symphonia's rounding.
        bits_per_sample: u16,
    },
}

/// Sniff `path` for a [`ProbeHazard`] by walking RIFF/AIFF chunks to the
/// first `fmt `/`COMM` chunk. Permissive by design: every ambiguity (short
/// reads, unknown magics, non-PCM formats, in-range counts) returns `None`
/// and leaves the file to Symphonia's own handling unchanged.
pub(crate) fn probe_hazard(path: &Path) -> Option<ProbeHazard> {
    let mut file = File::open(path).ok()?;
    let mut header = [0u8; 12];
    file.read_exact(&mut header).ok()?;
    if (&header[0..4] == b"RIFF" || &header[0..4] == b"RF64") && &header[8..12] == b"WAVE" {
        wav_probe_hazard(&mut file)
    } else if &header[0..4] == b"FORM" && (&header[8..12] == b"AIFF" || &header[8..12] == b"AIFC") {
        aiff_probe_hazard(&mut file, &header[8..12] == b"AIFC")
    } else {
        None
    }
}

fn skip_chunk(file: &mut File, size: u64) -> Option<()> {
    file.seek(SeekFrom::Current((size + (size % 2)) as i64))
        .ok()?;
    Some(())
}

fn wav_probe_hazard(file: &mut File) -> Option<ProbeHazard> {
    loop {
        let mut chunk = [0u8; 8];
        file.read_exact(&mut chunk).ok()?;
        let size = u64::from(u32::from_le_bytes(chunk[4..8].try_into().ok()?));
        if &chunk[0..4] == b"fmt " {
            if size < 16 {
                return None;
            }
            let mut fmt = [0u8; 16];
            file.read_exact(&mut fmt).ok()?;
            let format_tag = u16::from_le_bytes(fmt[0..2].try_into().ok()?);
            let channels = u16::from_le_bytes(fmt[2..4].try_into().ok()?);
            let bits = u16::from_le_bytes(fmt[14..16].try_into().ok()?);
            if format_tag == 1
                && matches!(bits, 16 | 24 | 32)
                && u32::from(channels) * (u32::from(bits) / 8) > u32::from(u16::MAX)
            {
                return Some(ProbeHazard::WavPcmChannelOverflow);
            }
            return None;
        }
        skip_chunk(file, size)?;
    }
}

fn aiff_probe_hazard(file: &mut File, aifc: bool) -> Option<ProbeHazard> {
    fn rounded_pcm_bits(sample_size: u16) -> Option<u16> {
        match sample_size {
            1..=8 => Some(8),
            9..=16 => Some(16),
            17..=24 => Some(24),
            25..=32 => Some(32),
            _ => None,
        }
    }
    loop {
        let mut chunk = [0u8; 8];
        file.read_exact(&mut chunk).ok()?;
        let size = u64::from(u32::from_be_bytes(chunk[4..8].try_into().ok()?));
        if &chunk[0..4] == b"COMM" {
            let need: usize = if aifc { 22 } else { 18 };
            if size < need as u64 {
                return None;
            }
            let mut comm = [0u8; 22];
            file.read_exact(&mut comm[..need]).ok()?;
            let channels = u16::from_be_bytes(comm[0..2].try_into().ok()?);
            let sample_size = u16::from_be_bytes(comm[6..8].try_into().ok()?);
            let effective_bits = if !aifc {
                rounded_pcm_bits(sample_size)?
            } else {
                match &comm[18..22] {
                    b"none" | b"NONE" => rounded_pcm_bits(sample_size)?,
                    b"in24" | b"IN24" if sample_size == 24 => 24,
                    b"in32" | b"IN32" | b"23ni" | b"23NI" if sample_size == 32 => 32,
                    b"sowt" | b"SOWT" | b"twos" | b"TWOS" if sample_size == 16 => 16,
                    b"raw " | b"RAW " if sample_size == 8 => 8,
                    _ => return None,
                }
            };
            if u32::from(channels) * (u32::from(effective_bits) / 8) > u32::from(u16::MAX) {
                return Some(ProbeHazard::AiffPcmChannelOverflow {
                    channels,
                    bits_per_sample: effective_bits,
                });
            }
            return None;
        }
        skip_chunk(file, size)?;
    }
}

/// Byte patches that make a streamed RIFF/WAVE header truthful.
///
/// Tools that write WAV to a non-seekable pipe (ffmpeg, sox, arecord) cannot
/// seek back to fill in the real sizes, so they emit u32::MAX or 0 for the
/// RIFF and data chunk size fields. Symphonia 0.6.1 maps a u32::MAX data
/// length to "unknown" and keeps reading until EOF, where its final packet
/// read fails with UnexpectedEof; the converter surfaces that as
/// DecodeFailed ("could not decode the input") even though every sample
/// decoded fine. Rewriting both size fields to the real byte counts makes the
/// demuxer end the stream cleanly, exactly like a seekably-written file.
///
/// Returns the (offset, little-endian u32) patches to apply, or None when
/// the file is not a RIFF/WAVE file. The file position is reset to 0 on return.
fn streamed_wav_patches(file: &mut File, file_len: u64) -> Option<Vec<(u64, [u8; 4])>> {
    let mut header = [0u8; 12];
    file.seek(SeekFrom::Start(0)).ok()?;
    file.read_exact(&mut header).ok()?;
    if &header[0..4] != b"RIFF" || &header[8..12] != b"WAVE" {
        return None;
    }
    let mut patches = Vec::new();
    let riff_size = u32::from_le_bytes(header[4..8].try_into().ok()?);
    if riff_size == u32::MAX || riff_size == 0 {
        let real = file_len.saturating_sub(8).min(u64::from(u32::MAX));
        patches.push((4, (real as u32).to_le_bytes()));
    }
    let mut offset = 12u64;
    loop {
        file.seek(SeekFrom::Start(offset)).ok()?;
        let mut chunk = [0u8; 8];
        if file.read_exact(&mut chunk).is_err() {
            break;
        }
        let size = u32::from_le_bytes(chunk[4..8].try_into().ok()?);
        if &chunk[0..4] == b"data" {
            if size == u32::MAX || size == 0 {
                let real = file_len.saturating_sub(offset + 8).min(u64::from(u32::MAX));
                patches.push((offset + 4, (real as u32).to_le_bytes()));
            }
            break;
        }
        offset = offset.saturating_add(8 + u64::from(size) + u64::from(size % 2));
    }
    file.seek(SeekFrom::Start(0)).ok()?;
    Some(patches)
}

/// A seekable File view that applies a few 4-byte header patches on read,
/// so a streamed WAV placeholder sizes become the real byte counts without
/// copying or modifying the original file.
struct PatchedHeaderSource {
    inner: File,
    len: u64,
    patches: Vec<(u64, [u8; 4])>,
}

impl Read for PatchedHeaderSource {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let count = self.inner.read(buf)?;
        if count > 0 {
            let end = self.inner.stream_position()?;
            let start = end - count as u64;
            for &(offset, bytes) in &self.patches {
                let patch_end = offset + 4;
                let overlap_start = offset.max(start);
                let overlap_end = patch_end.min(end);
                if overlap_start < overlap_end {
                    let src = (overlap_start - offset) as usize;
                    let dst = (overlap_start - start) as usize;
                    let len = (overlap_end - overlap_start) as usize;
                    buf[dst..dst + len].copy_from_slice(&bytes[src..src + len]);
                }
            }
        }
        Ok(count)
    }
}

impl Seek for PatchedHeaderSource {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        self.inner.seek(pos)
    }
}

impl MediaSource for PatchedHeaderSource {
    fn is_seekable(&self) -> bool {
        true
    }

    fn byte_len(&self) -> Option<u64> {
        Some(self.len)
    }
}

/// Probe only the audio codec identity of `path` (no decode), for
/// batch discovery's `.m4a` sniff. `None` means the file could not be
/// probed at all; callers decide how to treat unknown codecs.
pub(crate) fn probe_audio_codec(path: &Path) -> Option<AudioCodecId> {
    match probe_hazard(path) {
        // Probing fails for this shape, exactly as Symphonia reports it.
        Some(ProbeHazard::WavPcmChannelOverflow) => return None,
        // Probing succeeds there with a PCM codec (never ALAC); reporting
        // the codec preserves the batch admission decision.
        Some(ProbeHazard::AiffPcmChannelOverflow {
            bits_per_sample, ..
        }) => {
            return Some(match bits_per_sample {
                8 => CODEC_ID_PCM_S8,
                16 => CODEC_ID_PCM_S16BE,
                24 => CODEC_ID_PCM_S24BE,
                _ => CODEC_ID_PCM_S32BE,
            })
        }
        None => {}
    }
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
/// interleaved `i16` PCM under the converter's input envelope (44.1/48 kHz —
/// plus every rate the selected [`ResampleMode`] could convert — 1-8 channels
/// (mono, stereo, 3.0, 4.0, 5.0, 5.1, 6.1, 7.1), 16- or 24-bit integer,
/// 32-bit integer, or 32-bit float; see `AudioProperties::validate`). Channel
/// order is passed through unchanged in canonical WAV channel order.
///
/// 16-bit input is handed to the caller unchanged. Wider sources are decoded
/// as normalized `f64`, clamped, and reduced to the `i16` encoder interface
/// with the selected [`DitherMode`] (TPDF dither by default; exact-zero
/// samples stay `0` while the generator still advances). A resampling
/// conversion uses [`AudioSource::next_pcm_wide`] instead, so the source rate
/// is never quantized to 16 bits before the rate conversion.
pub(crate) struct AudioSource {
    format: Box<dyn FormatReader>,
    decoder: Box<dyn AudioDecoder>,
    track_id: u32,
    properties: AudioProperties,
    /// Total source sample frames reported by the container, when it carries
    /// an exact count (WAV/AIFF data length, FLAC STREAMINFO, ALAC duration).
    total_frames: Option<u64>,
    /// True when the admitted codec is IEEE floating-point PCM, which only
    /// changes the diagnostic wording (`32-bit float` vs `32-bit integer`).
    is_float: bool,
    /// Reduction used for sources wider than 16 bits.
    reduction: WideTo16,
    /// Scratch buffer holding one packet of normalized wide samples.
    wide: Vec<f64>,
}

impl AudioSource {
    /// Open a source, admitting the sample rates the selected resampling
    /// policy can convert.
    ///
    /// A 44.1/48 kHz source is always admitted. Any other rate is admitted only
    /// when `resample` converts it, so `--resample off` (the historical
    /// behavior) keeps failing with [`ConvertError::UnsupportedSampleRate`]
    /// before any decode work happens.
    pub(crate) fn open(
        path: &Path,
        dither: DitherMode,
        resample: ResampleMode,
    ) -> Result<Self, ConvertError> {
        let mut file =
            File::open(path).map_err(|err| ConvertError::InputOpen(path.to_path_buf(), err))?;
        let metadata = file
            .metadata()
            .map_err(|err| ConvertError::InputOpen(path.to_path_buf(), err))?;
        if !metadata.is_file() {
            return Err(ConvertError::InputNotFile(path.to_path_buf()));
        }
        // Reject the two header shapes that overflow Symphonia's probing
        // multiply in overflow-checked builds, with the typed errors the
        // release build reaches for them (see `probe_hazard`).
        match probe_hazard(path) {
            Some(ProbeHazard::WavPcmChannelOverflow) => {
                return Err(ConvertError::UnsupportedInput(path.to_path_buf()))
            }
            Some(ProbeHazard::AiffPcmChannelOverflow { channels, .. }) => {
                return Err(ConvertError::UnsupportedChannels(u32::from(channels)))
            }
            None => {}
        }

        // A WAV written to a pipe carries placeholder chunk sizes (ffmpeg emits
        // u32::MAX); patch them on the fly so the demuxer sees the real data
        // length and ends the stream cleanly instead of erroring at EOF.
        let source = match streamed_wav_patches(&mut file, metadata.len()) {
            Some(patches) if !patches.is_empty() => MediaSourceStream::new(
                Box::new(PatchedHeaderSource {
                    inner: file,
                    len: metadata.len(),
                    patches,
                }),
                Default::default(),
            ),
            _ => MediaSourceStream::new(Box::new(file), Default::default()),
        };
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

        let (track_id, properties, is_float, decoder, total_frames) = {
            let track = format
                .default_track(TrackType::Audio)
                .ok_or(ConvertError::MissingAudioTrack)?;
            let total_frames = track.num_frames;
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
            properties.validate(resample)?;

            let mut options = AudioDecoderOptions::default();
            options.verify = true;
            let decoder = symphonia::default::get_codecs()
                .make_audio_decoder(params, &options)
                .map_err(|_| ConvertError::UnsupportedInput(path.to_path_buf()))?;

            (
                track.id,
                properties,
                float_pcm_bits(params.codec).is_some(),
                decoder,
                total_frames,
            )
        };

        Ok(Self {
            format,
            decoder,
            track_id,
            properties,
            total_frames,
            is_float,
            reduction: WideTo16::new(dither),
            wide: Vec::new(),
        })
    }

    pub(crate) fn properties(&self) -> AudioProperties {
        self.properties
    }

    /// Total source sample frames reported by the container, when known.
    pub(crate) fn total_frames(&self) -> Option<u64> {
        self.total_frames
    }

    /// Clamping accounting accumulated by the 16-bit reduction so far.
    /// Only the passthrough encode path reduces through this source; the
    /// resampled path accounts in its `StreamResampler` instead.
    pub(crate) fn clip_stats(&self) -> ClipStats {
        self.reduction.clip_stats()
    }

    /// Source width as reported to the user (`16-bit`, `24-bit`,
    /// `32-bit integer`, `32-bit float`), for the per-file precision notice.
    pub(crate) fn depth_label(&self) -> &'static str {
        match (self.properties.bits_per_sample, self.is_float) {
            (16, _) => "16-bit",
            (24, _) => "24-bit",
            (32, true) => "32-bit float",
            (32, false) => "32-bit integer",
            _ => "unsupported-depth",
        }
    }

    /// Decode the next audio packet into interleaved `i16` PCM.
    ///
    /// Returns `false` at end of stream. The destination vector is replaced
    /// with exactly the samples from one decoded packet. 16-bit sources are
    /// converted by Symphonia exactly as before. Wider sources are decoded as
    /// normalized `f64`, clamped to full scale (NaN/Inf become silence), and
    /// reduced with the source's [`DitherMode`]; with [`DitherMode::Tpdf`] one
    /// noise draw advances per sample (exact-zero samples still advance it but
    /// render `0`), so the reduction depends only on the sample sequence,
    /// never on packet or container boundaries.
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
            if self.properties.bits_per_sample == 16 {
                decoded.copy_to_vec_interleaved::<i16>(pcm);
            } else {
                let Self {
                    wide, reduction, ..
                } = self;
                decoded.copy_to_vec_interleaved::<f64>(wide);
                reduction.reduce(wide, pcm);
            }
            return Ok(true);
        }
    }

    /// Decode the next audio packet into interleaved normalized `f64` PCM.
    ///
    /// Returns `false` at end of stream. Used only when a resampling conversion
    /// is active: the rate conversion runs on the decoder's full-precision
    /// representation, so no intermediate 16-bit quantization happens at the
    /// source rate. The destination vector is replaced with exactly the samples
    /// from one decoded packet.
    pub(crate) fn next_pcm_wide(&mut self, wide: &mut Vec<f64>) -> Result<bool, ConvertError> {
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
            decoded.copy_to_vec_interleaved::<f64>(wide);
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

/// Probe one input for planning (dry runs, GUI plan preview): open and
/// validate it exactly as a conversion would, without decoding audio, and
/// also construct the resampler when a target applies so a resampling
/// failure is predicted too. Returns the source properties and the
/// resample target (`None` = passthrough).
pub(crate) fn probe_input(
    path: &Path,
    resample: ResampleMode,
) -> Result<(AudioProperties, Option<u32>), ConvertError> {
    let source = AudioSource::open(path, DitherMode::None, resample)?;
    let properties = source.properties();
    let target = resample.target_rate(properties.sample_rate);
    if let Some(target_rate) = target {
        StreamResampler::new(
            properties.sample_rate,
            target_rate,
            properties.channels,
            DitherMode::None,
        )?;
    }
    Ok((properties, target))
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

    fn open(name: &str) -> AudioSource {
        AudioSource::open(&fixture(name), DitherMode::default(), ResampleMode::Off).unwrap()
    }

    fn open_undithered(name: &str) -> AudioSource {
        AudioSource::open(&fixture(name), DitherMode::None, ResampleMode::Off).unwrap()
    }

    #[test]
    fn decodes_stereo_16_bit_interleaved_pcm() {
        let mut source = open("stereo-48k-16.flac");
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
    fn accepts_24_bit_input_truncated_to_top_16_bits_without_dither() {
        let mut source = open_undithered("stereo-48k-24.flac");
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
        let mut source = open_undithered("boundary-48k-24.flac");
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
        let mut source = open("mono-441k-24.flac");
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
        let err = match AudioSource::open(
            &fixture("mono-32k-16.flac"),
            DitherMode::default(),
            ResampleMode::Off,
        ) {
            Ok(_) => panic!("32 kHz input was accepted"),
            Err(err) => err,
        };
        assert!(matches!(err, ConvertError::UnsupportedSampleRate(32_000)));
    }

    #[test]
    fn wav_and_aiff_decode_the_same_pcm_as_flac() {
        // stereo-48k-16.wav/.aiff carry the exact PCM of the FLAC fixture.
        for name in ["stereo-48k-16.wav", "stereo-48k-16.aiff"] {
            let mut source = open(name);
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
            let mut source = open(name);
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
            let mut source = open_undithered(name);
            assert_eq!(source.properties().bits_per_sample, 24, "{name}");
            let mut pcm = Vec::new();
            assert!(source.next_pcm(&mut pcm).unwrap(), "{name}");
            assert_eq!(&pcm[0..4], &[-1954, 1953, -1950, 1949], "{name}");
            source.verify().unwrap();
        }
        for name in ["mono-441k-24.wav", "mono-441k-24.aiff"] {
            let mut source = open_undithered(name);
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
    fn accepts_32_bit_int_and_float_wav() {
        // Both fixtures carry the exact PCM of stereo-48k-16.flac: the integer
        // form left-justified, the float form normalized. With dithering off
        // the reduction reproduces the 16-bit source sample for sample, which
        // proves the wider decode path is bit-exact and not merely close.
        for (name, expected_label) in [
            ("int32-stereo-48k.wav", "32-bit integer"),
            ("float-stereo-48k.wav", "32-bit float"),
        ] {
            let mut source = open_undithered(name);
            assert_eq!(
                source.properties(),
                AudioProperties {
                    sample_rate: 48_000,
                    channels: 2,
                    bits_per_sample: 32,
                },
                "{name}"
            );
            assert_eq!(source.depth_label(), expected_label, "{name}");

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
            assert_eq!(
                &all[all.len() - 4..],
                &[11_996, -11_996, 11_998, -11_998],
                "{name}"
            );
        }
    }

    #[test]
    fn wide_input_is_dithered_by_default_and_reproducibly() {
        // The default policy (TPDF) must move the low-order decision away from
        // the truncation result, stay within one 16-bit LSB of it, and replay
        // exactly on a second pass over the same file.
        let mut truncated = Vec::new();
        let mut source = open_undithered("int32-stereo-48k.wav");
        let mut pcm = Vec::new();
        while source.next_pcm(&mut pcm).unwrap() {
            truncated.extend_from_slice(&pcm);
        }
        source.verify().unwrap();

        let mut runs = Vec::new();
        for _ in 0..2 {
            let mut source = open("int32-stereo-48k.wav");
            let mut dithered = Vec::new();
            let mut pcm = Vec::new();
            while source.next_pcm(&mut pcm).unwrap() {
                dithered.extend_from_slice(&pcm);
            }
            source.verify().unwrap();
            runs.push(dithered);
        }

        assert_eq!(
            runs[0], runs[1],
            "repeated conversions must be bit-identical"
        );
        assert_ne!(runs[0], truncated, "TPDF must differ from truncation");
        for (index, (loud, quiet)) in runs[0].iter().zip(&truncated).enumerate() {
            assert!(
                (i32::from(*loud) - i32::from(*quiet)).abs() <= 1,
                "sample {index}: {loud} vs {quiet}"
            );
        }
    }

    #[test]
    fn depth_labels_name_the_source_width() {
        for (name, expected) in [
            ("stereo-48k-16.flac", "16-bit"),
            ("stereo-48k-24.flac", "24-bit"),
            ("int32-stereo-48k.wav", "32-bit integer"),
            ("float-stereo-48k.wav", "32-bit float"),
        ] {
            let source = open(name);
            assert_eq!(source.depth_label(), expected, "{name}");
        }
    }

    #[test]
    fn alac_m4a_decode_is_sample_exact() {
        // stereo-48k-16.m4a carries the exact PCM of the FLAC fixture;
        // bit depth comes from the ALAC magic cookie (Symphonia's
        // isomp4 reader does not surface it in codec parameters).
        let mut source = open("stereo-48k-16.m4a");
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

        let mut source = open_undithered("stereo-48k-24.m4a");
        assert_eq!(source.properties().bits_per_sample, 24);
        let mut pcm = Vec::new();
        assert!(source.next_pcm(&mut pcm).unwrap());
        assert_eq!(&pcm[0..4], &[-1954, 1953, -1950, 1949]);
        source.verify().unwrap();

        let mut source = open("mono-441k-16.m4a");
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
    fn accepts_three_channel_fixture_as_3_0() {
        let mut source = open("three-channel-48k-16.flac");
        assert_eq!(
            source.properties(),
            AudioProperties {
                sample_rate: 48_000,
                channels: 3,
                bits_per_sample: 16,
            }
        );
        let mut pcm = Vec::new();
        let mut all = Vec::new();
        while source.next_pcm(&mut pcm).unwrap() {
            all.extend_from_slice(&pcm);
        }
        source.verify().unwrap();
        assert_eq!(all.len(), 1000 * 3);
        // Generator: channel c at frame i is (i*3-1500, 1500-i*3, i).
        assert_eq!(&all[0..3], &[-1500, 1500, 0]);
        assert_eq!(&all[all.len() - 3..], &[1497, -1497, 999]);
    }

    #[test]
    fn rejects_unsupported_channel_counts_beyond_eight() {
        for channels in [9u16, 12, 26] {
            let path = write_temp(
                &format!("unsupported-{channels}.wav"),
                &crafted_wav(channels, 16, 1, false),
            );
            let err = AudioSource::open(&path, DitherMode::default(), ResampleMode::Off)
                .err()
                .unwrap_or_else(|| panic!("{channels}-channel input was accepted"));
            assert!(
                matches!(err, ConvertError::UnsupportedChannels(got) if got == u32::from(channels)),
                "{channels}: {err:?}"
            );
            let _ = std::fs::remove_file(&path);
        }
    }

    #[test]
    fn accepts_one_to_eight_channel_wav_inputs() {
        for channels in 1u16..=8 {
            let frames = 32u16;
            let mut body = b"WAVE".to_vec();
            body.extend_from_slice(b"fmt ");
            body.extend_from_slice(&16u32.to_le_bytes());
            body.extend_from_slice(&1u16.to_le_bytes());
            body.extend_from_slice(&channels.to_le_bytes());
            body.extend_from_slice(&48_000u32.to_le_bytes());
            body.extend_from_slice(&(48_000u32 * u32::from(channels) * 2).to_le_bytes());
            body.extend_from_slice(&(channels * 2).to_le_bytes());
            body.extend_from_slice(&16u16.to_le_bytes());
            body.extend_from_slice(b"data");
            body.extend_from_slice(&(u32::from(frames) * u32::from(channels) * 2).to_le_bytes());
            for frame in 0..i32::from(frames) {
                for channel in 0..i32::from(channels) {
                    let sample = (frame * (channel + 1)) as i16;
                    body.extend_from_slice(&sample.to_le_bytes());
                }
            }
            let mut bytes = b"RIFF".to_vec();
            bytes.extend_from_slice(&((body.len() as u32).to_le_bytes()));
            bytes.extend_from_slice(&body);
            let path = write_temp(&format!("channels-{channels}.wav"), &bytes);
            let mut source = AudioSource::open(&path, DitherMode::None, ResampleMode::Off)
                .unwrap_or_else(|err| panic!("{channels} channels rejected: {err:?}"));
            assert_eq!(source.properties().channels, u32::from(channels));
            let mut pcm = Vec::new();
            let mut all = Vec::new();
            while source.next_pcm(&mut pcm).unwrap() {
                all.extend_from_slice(&pcm);
            }
            source.verify().unwrap();
            assert_eq!(all.len(), usize::from(frames) * usize::from(channels));
            assert_eq!(all[0], 0);
            assert_eq!(all[usize::from(channels)], 1);
            let _ = std::fs::remove_file(&path);
        }
    }

    fn crafted_wav(channels: u16, bits: u16, format_tag: u16, junk_before_fmt: bool) -> Vec<u8> {
        let mut body = b"WAVE".to_vec();
        if junk_before_fmt {
            body.extend_from_slice(b"JUNK");
            body.extend_from_slice(&3u32.to_le_bytes());
            body.extend_from_slice(b"abc\0"); // 3 payload bytes + pad
        }
        body.extend_from_slice(b"fmt ");
        body.extend_from_slice(&16u32.to_le_bytes());
        body.extend_from_slice(&format_tag.to_le_bytes());
        body.extend_from_slice(&channels.to_le_bytes());
        body.extend_from_slice(&48_000u32.to_le_bytes());
        body.extend_from_slice(&0u32.to_le_bytes());
        body.extend_from_slice(&0u16.to_le_bytes());
        body.extend_from_slice(&bits.to_le_bytes());
        body.extend_from_slice(b"data");
        body.extend_from_slice(&0u32.to_le_bytes());
        let mut bytes = b"RIFF".to_vec();
        bytes.extend_from_slice(&(body.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&body);
        bytes
    }

    fn write_temp(filename: &str, bytes: &[u8]) -> PathBuf {
        let path =
            std::env::temp_dir().join(format!("ferrite-audit-{}-{filename}", std::process::id()));
        std::fs::write(&path, bytes).unwrap();
        path
    }

    /// Regression (v1.0.1 audit): Symphonia 0.6.1's WAV PCM fmt reader
    /// multiplies `num_channels * (bits/8)` in `u16` before validating the
    /// count, panicking in overflow-checked builds for absurd counts.
    /// `probe_hazard` must flag exactly the overflowing combinations.
    #[test]
    fn probe_hazard_flags_wav_pcm_channel_overflow_boundaries() {
        let cases: &[(u16, u16, u16, Option<ProbeHazard>)] = &[
            // (channels, bits, format_tag, expected)
            (2, 16, 1, None),
            (32_767, 16, 1, None),
            (32_768, 16, 1, Some(ProbeHazard::WavPcmChannelOverflow)),
            (21_845, 24, 1, None),
            (21_846, 24, 1, Some(ProbeHazard::WavPcmChannelOverflow)),
            (16_383, 32, 1, None),
            (16_384, 32, 1, Some(ProbeHazard::WavPcmChannelOverflow)),
            (65_535, 8, 1, None), // x1 never overflows; probing rejects it cleanly
            (65_535, 32, 3, None), // float fmt has no such multiply
            (65_535, 64, 1, None), // invalid PCM width is rejected before the multiply
        ];
        for &(channels, bits, tag, expected) in cases {
            let path = write_temp(
                &format!("hazard-wav-{channels}-{bits}-{tag}.wav"),
                &crafted_wav(channels, bits, tag, false),
            );
            assert_eq!(
                probe_hazard(&path),
                expected,
                "channels={channels} bits={bits} tag={tag}"
            );
            let _ = std::fs::remove_file(&path);
        }
        // The chunk walk must skip an odd-sized chunk (with pad byte) before fmt.
        let path = write_temp("hazard-wav-junk.wav", &crafted_wav(65_535, 16, 1, true));
        assert_eq!(
            probe_hazard(&path),
            Some(ProbeHazard::WavPcmChannelOverflow)
        );
        let _ = std::fs::remove_file(&path);
    }

    /// Regression (v1.0.1 audit): AIFF channel counts are `Discrete(n)` for
    /// any `n`, so the same `u16` multiply in `make_packet_info` overflows
    /// during probing in overflow-checked builds.
    #[test]
    fn probe_hazard_flags_aiff_pcm_channel_overflow_boundaries() {
        let fixture_bytes = std::fs::read(fixture("stereo-48k-16.aiff")).unwrap();
        let comm = fixture_bytes
            .windows(4)
            .position(|window| window == b"COMM")
            .expect("fixture COMM chunk");
        for (channels, expected) in [
            (2u16, None),
            (32_767, None),
            (
                32_768,
                Some(ProbeHazard::AiffPcmChannelOverflow {
                    channels: 32_768,
                    bits_per_sample: 16,
                }),
            ),
            (
                65_535,
                Some(ProbeHazard::AiffPcmChannelOverflow {
                    channels: 65_535,
                    bits_per_sample: 16,
                }),
            ),
        ] {
            let mut bytes = fixture_bytes.clone();
            bytes[comm + 8..comm + 10].copy_from_slice(&channels.to_be_bytes());
            let path = write_temp(&format!("hazard-aiff-{channels}.aiff"), &bytes);
            assert_eq!(probe_hazard(&path), expected, "channels={channels}");
            let _ = std::fs::remove_file(&path);
        }
    }

    #[test]
    fn absurd_wav_channel_count_is_typed_error_not_panic() {
        for (channels, bits) in [(65_535u16, 16u16), (21_846, 24), (16_384, 32)] {
            let path = write_temp(
                &format!("absurd-wav-{channels}-{bits}.wav"),
                &crafted_wav(channels, bits, 1, false),
            );
            let err = AudioSource::open(&path, DitherMode::default(), ResampleMode::Off)
                .err()
                .expect("absurd channel count must be rejected");
            assert!(
                matches!(err, ConvertError::UnsupportedInput(_)),
                "channels={channels} bits={bits}: {err:?}"
            );
            let _ = std::fs::remove_file(&path);
        }
    }

    #[test]
    fn absurd_aiff_channel_count_is_typed_error_not_panic() {
        let mut bytes = std::fs::read(fixture("stereo-48k-16.aiff")).unwrap();
        let comm = bytes
            .windows(4)
            .position(|window| window == b"COMM")
            .unwrap();
        bytes[comm + 8..comm + 10].copy_from_slice(&65_535u16.to_be_bytes());
        let path = write_temp("absurd-aiff.aiff", &bytes);
        let err = AudioSource::open(&path, DitherMode::default(), ResampleMode::Off)
            .err()
            .expect("absurd channel count must be rejected");
        assert!(
            matches!(err, ConvertError::UnsupportedChannels(65_535)),
            "{err:?}"
        );
        let _ = std::fs::remove_file(&path);
    }

    /// Regression (Hydrogenaudio report against aac-convert 1.2.0):
    /// ffmpeg -f wav - | aac-convert - spools a WAV whose RIFF/data chunk
    /// sizes are u32::MAX placeholders. Symphonia treats u32::MAX as "unknown
    /// length" and its final packet read at EOF fails with UnexpectedEof,
    /// which surfaced as DecodeFailed. The on-the-fly header patch must make
    /// the stream decode fully and end cleanly; a 0 placeholder behaves the
    /// same way.
    fn streamed_wav_bytes(riff_size: u32, data_size: u32, pcm: &[u8]) -> Vec<u8> {
        let mut body = b"WAVE".to_vec();
        body.extend_from_slice(b"fmt ");
        body.extend_from_slice(&16u32.to_le_bytes());
        body.extend_from_slice(&1u16.to_le_bytes()); // PCM
        body.extend_from_slice(&2u16.to_le_bytes()); // stereo
        body.extend_from_slice(&48_000u32.to_le_bytes());
        body.extend_from_slice(&192_000u32.to_le_bytes()); // byte rate
        body.extend_from_slice(&4u16.to_le_bytes()); // block align
        body.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
        body.extend_from_slice(b"data");
        body.extend_from_slice(&data_size.to_le_bytes());
        body.extend_from_slice(pcm);
        let mut bytes = b"RIFF".to_vec();
        bytes.extend_from_slice(&riff_size.to_le_bytes());
        bytes.extend_from_slice(&body);
        bytes
    }

    #[test]
    fn streamed_wav_with_placeholder_sizes_decodes_fully() {
        // 1,000 stereo frames of a ramp, as a piped ffmpeg WAV would carry them.
        let mut pcm = Vec::with_capacity(1_000 * 4);
        for i in 0..1_000i16 {
            pcm.extend_from_slice(&i.to_le_bytes());
            pcm.extend_from_slice(&(-i).to_le_bytes());
        }
        for &(riff_size, data_size) in &[(u32::MAX, u32::MAX), (0, 0)] {
            let path = write_temp(
                &format!("streamed-wav-{riff_size:x}-{data_size:x}.wav"),
                &streamed_wav_bytes(riff_size, data_size, &pcm),
            );
            let mut source = AudioSource::open(&path, DitherMode::None, ResampleMode::Off)
                .unwrap_or_else(|err| {
                    panic!("placeholder sizes {riff_size:#x}/{data_size:#x} rejected: {err:?}")
                });
            assert_eq!(source.properties().sample_rate, 48_000);
            assert_eq!(source.properties().channels, 2);
            assert_eq!(source.properties().bits_per_sample, 16);
            let mut all = Vec::new();
            let mut chunk = Vec::new();
            while source.next_pcm(&mut chunk).unwrap() {
                all.extend_from_slice(&chunk);
            }
            source.verify().unwrap();
            assert_eq!(
                all.len(),
                2_000,
                "placeholder sizes {riff_size:#x}/{data_size:#x}"
            );
            assert_eq!(&all[0..2], &[0, 0], "i = 0");
            assert_eq!(&all[1_998..2_000], &[999, -999], "i = 999");
            let _ = std::fs::remove_file(&path);
        }
    }
}
