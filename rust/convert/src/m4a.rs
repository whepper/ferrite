//! Audio-only MP4/M4A muxing for the converter.
//!
//! The native encoder produces complete ADTS frames in a reusable
//! `AdtsBuffer`; this module consumes each frame's validation-checked raw
//! access-unit payload (`AdtsBuffer::raw_payloads`) and
//! writes it through `shiguredo_mp4`'s streaming `Mp4FileMuxer`. The muxer
//! keeps only per-sample metadata, so the complete AAC payload is never held
//! in memory.
//!
//! Mono/stereo streams carry `iTunSMPB` gapless signalling plus a standard
//! ISO-BMFF `edts`/`elst` edit list (except for two-frame streams, which rely
//! on `iTunSMPB` only) with the Apple-style `M4A` brand; see the README for the
//! measured timing behavior and the compatibility evidence. Multichannel
//! (>2 channel) output follows the audio-only policy (D1): it omits
//! `iTunSMPB`/`edts`/`elst`, presents the full encoded media timeline, and
//! keeps only the encoder identity (`©too`) plus `mp4a.channelcount` and the
//! 2-byte 4-bit AudioSpecificConfig (`esds`) with no `chan` box.
//!
//! Fast-start layout (`moov` before `mdat`) is produced in one payload write
//! when the container reports the total source frame count and the exact final
//! `moov` size is known before streaming. The writer predicts the encoded
//! frame count from the source duration, builds the final gapless/metadata
//! `moov` in a sizing muxer, and reserves exactly that space in the real
//! muxer (`reserved_moov_box_size` minus the pinned muxer's fixed 72-byte
//! `free` head overhead). The temp file head is extended without writing
//! placeholder bytes, payload samples stream once at their final offsets, and
//! `finish` overwrites the reserved head in place with the final `moov`/`ftyp`
//! and the finalized `mdat` header. If the frame count is unavailable, stco
//! safety near/above 4 GiB cannot be guaranteed, or the finalized size differs
//! from the reservation, the historical zero-reservation second-pass
//! relocation remains the fallback (including its payload copy and
//! `stco`/`co64` patching). Audio payloads, timestamps, and metadata are
//! preserved; only box order and chunk offsets differ between the two paths.

use std::num::NonZeroU16;
use std::num::NonZeroU32;
use std::path::Path;

use ferrite_aac::aac_enc::config::EncoderConfig;
use shiguredo_mp4::boxes::{
    AudioSampleEntryFields, EsdsBox, MoovBox, Mp4aBox, SampleEntry, UnknownBox,
};
use shiguredo_mp4::descriptors::{
    DecoderConfigDescriptor, DecoderSpecificInfo, EsDescriptor, SlConfigDescriptor,
};
use shiguredo_mp4::mux::{Mp4FileMuxer, Mp4FileMuxerOptions, MuxError, Sample};
use shiguredo_mp4::{BoxSize, BoxType, Decode, Either, Encode, FixedPointNumber, TrackKind, Uint};

use crate::gapless::GaplessAccounting;
use crate::gapless::{DEFAULT_FTYP_BYTES, M4A_FTYP_BYTES};
use crate::output::TempOutput;
use crate::{AudioProperties, ConvertError};

/// Fixed 28-byte `ftyp` length (both pinned `ftyp` variants are 28 bytes).
const FTYP_LEN: u64 = 28;
/// The muxer always emits a 16-byte large-`mdat` header.
const MDAT_HEADER_LEN: u64 = 16;
/// `shiguredo_mp4` 2026.5.0 always appends an 8-byte `free` header plus its
/// fixed 64-byte ftyp-update payload to the head region. Subtracting this
/// overhead from an exact final `moov` size makes the reserved head region
/// exactly `ftyp + moov`, leaving no trailing `free` box.
const MUXER_FTYP_FREE_TOTAL_BYTES: u64 = 8 + 64;
/// Conservative upper bound for one raw AAC access unit (ADTS 13-bit frame
/// length maximum 8191 minus the 7-byte header is below this).
const MAX_RAW_AAC_FRAME_BYTES: u64 = 8_191;
/// Bounded copy chunk for relocation and fallback payload shifts.
const COPY_CHUNK: u64 = 64 * 1024;

/// Streaming M4A writer over one temporary output file.
pub(crate) struct M4aWriter {
    output: TempOutput,
    muxer: Mp4FileMuxer,
    /// Byte position where the next sample payload must be written.
    offset: u64,
    timescale: NonZeroU32,
    frame_length: u32,
    sample_entry: SampleEntry,
    sample_count: u64,
    /// Final `moov` size reserved for in-place fast-start finalization, when
    /// exact sizing succeeded before streaming. `None` selects the historical
    /// zero-reservation relocation fallback.
    reserved_moov_len: Option<u64>,
    /// True for the multichannel (>2 channel) audio-only policy (D1):
    /// omits `iTunSMPB` and `edts`/`elst` while retaining the media timeline,
    /// encoder identity in `ilst`, and fast-start layout.
    audio_only: bool,
}

impl M4aWriter {
    pub(crate) fn create(
        output_path: &Path,
        properties: AudioProperties,
        config: EncoderConfig,
        predicted_source_frames: Option<u64>,
        extra_ilst: &[Vec<u8>],
        audio_only: bool,
    ) -> Result<Self, ConvertError> {
        let asc = config
            .audio_specific_config()
            .map_err(ConvertError::AudioSpecificConfig)?;
        let sample_entry = mp4a_sample_entry(properties, asc);
        let reserved = predicted_source_frames.and_then(|source_frames| {
            plan_reserved_moov_len(
                properties,
                config,
                &sample_entry,
                source_frames,
                extra_ilst,
                audio_only,
            )
        });
        let reserved_moov_len = reserved.map(|(moov_len, _)| moov_len);
        let reserved_moov_box_size = reserved.map_or(0, |(_, box_size)| box_size);
        let options = Mp4FileMuxerOptions {
            reserved_moov_box_size,
            ..Default::default()
        };
        let muxer = Mp4FileMuxer::with_options(options).map_err(ConvertError::Muxer)?;
        let mut output = TempOutput::create(output_path)?;
        let offset = muxer.initial_boxes_bytes().len() as u64;
        if let Some(expected_moov_len) = reserved_moov_len {
            let expected_offset = FTYP_LEN
                .checked_add(expected_moov_len)
                .and_then(|value| value.checked_add(MDAT_HEADER_LEN))
                .ok_or(ConvertError::GaplessSignalling(
                    "reserved moov box overflows the payload offset",
                ))?;
            if offset != expected_offset {
                return Err(ConvertError::GaplessSignalling(
                    "muxer reservation did not produce the expected fast-start head",
                ));
            }
            // Extend the fresh temp file to the final payload offset without
            // writing zero placeholder bytes. The final ftyp/moov/mdat header
            // overwrite this head completely before publication.
            output.set_len(offset)?;
            output.seek(std::io::SeekFrom::Start(offset))?;
        } else {
            output.write_all(muxer.initial_boxes_bytes())?;
        }
        let timescale =
            NonZeroU32::new(properties.sample_rate).expect("validated sample rate is nonzero");

        Ok(Self {
            output,
            muxer,
            offset,
            timescale,
            frame_length: config.frame_length() as u32,
            sample_entry,
            sample_count: 0,
            reserved_moov_len,
            audio_only,
        })
    }

    /// Append one validated AAC access unit.
    pub(crate) fn write_payload(&mut self, payload: &[u8]) -> Result<(), ConvertError> {
        self.output.write_all(payload)?;
        self.muxer
            .append_sample(&Sample {
                track_kind: TrackKind::Audio,
                // Only the first sample needs the entry; later ones inherit it.
                sample_entry: (self.sample_count == 0).then(|| self.sample_entry.clone()),
                keyframe: true,
                timescale: self.timescale,
                duration: self.frame_length,
                composition_time_offset: None,
                data_offset: self.offset,
                data_size: payload.len(),
            })
            .map_err(ConvertError::Muxer)?;
        self.offset += payload.len() as u64;
        self.sample_count += 1;
        Ok(())
    }

    /// Finalize the container with `iTunSMPB` and `edts`/`elst` gapless
    /// signalling plus optional user metadata, and return the final file size.
    ///
    /// The encoded AAC samples are preserved untouched: only the `moov`
    /// metadata is re-encoded, appending the `iTunSMPB` `udta` item,
    /// rewriting the `ftyp` brand to the Apple-style `M4A` set CoreAudio
    /// requires, and rewriting presentation durations. `mvhd` and `tkhd`
    /// durations become the trimmed source presentation duration in the movie
    /// timescale (the converter's single track gives equal movie and media
    /// timescales), while `mdhd` keeps the encoded media duration `N * L` so
    /// FFmpeg's `iTunSMPB` tail trimming still applies. For streams with at
    /// least three encoded frames, a single `edts`/`elst` entry starts at the
    /// encoder delay `D` and covers `S` media units, trimming both priming
    /// and tail padding; two-frame streams omit the edit list because FFmpeg
    /// 9.0.2 decodes their edit lists empty, leaving `iTunSMPB` as the
    /// signalling. `extra_ilst` holds complete `ilst` child boxes (M4A text
    /// atoms, starting with the caller's encoder identification) appended
    /// after the `iTunSMPB` item; an empty slice writes gapless signalling
    /// only. In the trailing-`moov` fallback the rewritten `moov` must be the
    /// final box so growth only extends the file; anything else fails without
    /// publishing.
    ///
    /// The file is finalized to fast-start layout (`ftyp`, `moov`, `mdat`).
    /// When the exact final `moov` size was reserved before streaming, the
    /// final `moov`/`ftyp` and mdat header overwrite the reserved head in
    /// place and the payload is never copied. If the finalized size differs
    /// from the reservation (or no reservation was possible), the historical
    /// trailing-`moov` relocation path still guarantees fast-start output and
    /// patches `stco`/`co64` chunk offsets. The returned size is the final
    /// file size.
    pub(crate) fn finish(
        &mut self,
        accounting: &GaplessAccounting,
        extra_ilst: &[Vec<u8>],
    ) -> Result<u64, ConvertError> {
        let finalized = self.muxer.finalize().map_err(ConvertError::Muxer)?;
        let faststart = finalized.is_faststart_enabled();
        let mut mdat_header: Option<(u64, Vec<u8>)> = None;
        let moov_offset;
        if faststart {
            // Only an exact reservation (or a tiny-moov historical fallback)
            // can produce a fast-start finalize; a zero-reservation muxer
            // must not silently take this path because finish's head handling
            // relies on the reserved layout.
            if self.reserved_moov_len.is_none() {
                return Err(ConvertError::GaplessSignalling(
                    "unexpected fast-start from muxer with zero reservation",
                ));
            }
            let (offset, bytes) = finalized
                .offset_and_bytes_pairs()
                .find(|(offset, _)| *offset != 0)
                .map(|(offset, bytes)| (offset, bytes.to_vec()))
                .ok_or(ConvertError::GaplessSignalling(
                    "finalized fast-start container has no mdat header",
                ))?;
            mdat_header = Some((offset, bytes));
            moov_offset = FTYP_LEN;
        } else {
            let mut found_offset = None;
            let mut found_len = 0u64;
            for (offset, bytes) in finalized.offset_and_bytes_pairs() {
                if bytes.get(4..8) == Some(b"moov") {
                    found_offset = Some(offset);
                    found_len = bytes.len() as u64;
                }
                self.output.seek(std::io::SeekFrom::Start(offset))?;
                self.output.write_all(bytes)?;
            }
            let found_offset =
                found_offset
                    .filter(|_| found_len > 0)
                    .ok_or(ConvertError::GaplessSignalling(
                        "finalized container has no moov box",
                    ))?;
            let end = self.output.seek(std::io::SeekFrom::End(0))?;
            if found_offset.checked_add(found_len) != Some(end) {
                return Err(ConvertError::GaplessSignalling(
                    "moov box is not the final box",
                ));
            }
            moov_offset = found_offset;
        }

        let mut moov = finalized.moov_box().clone();
        if moov.trak_boxes.len() != 1 {
            return Err(ConvertError::GaplessSignalling(
                "finalized container does not contain exactly one track",
            ));
        }
        let movie_timescale = moov.mvhd_box.timescale;
        let media_timescale = moov.trak_boxes[0].mdia_box.mdhd_box.timescale;
        if movie_timescale != media_timescale {
            return Err(ConvertError::GaplessSignalling(
                "M4A movie and media timescales differ",
            ));
        }
        let presentation_duration = if self.audio_only {
            // No gapless signalling: present the full encoded media timeline
            // (`N * frame_length`) and omit `iTunSMPB` and `edts`/`elst`.
            self.sample_count
                .checked_mul(u64::from(self.frame_length))
                .ok_or(ConvertError::GaplessSignalling(
                    "media duration overflowed",
                ))?
        } else {
            accounting.source_frames()
        };
        moov.mvhd_box.duration = presentation_duration;
        let trak = &mut moov.trak_boxes[0];
        if trak.edts_box.is_some() {
            return Err(ConvertError::GaplessSignalling(
                "finalized track already carries an edit list",
            ));
        }
        trak.tkhd_box.duration = presentation_duration;
        let udta = if self.audio_only {
            trak.edts_box = None;
            udta_box_without_gapless(extra_ilst)?
        } else {
            trak.edts_box = accounting
                .edit_list()
                .map_err(|err| ConvertError::GaplessSignalling(err.message()))?;
            accounting
                .udta_box_with_tags(extra_ilst)
                .map_err(|err| ConvertError::GaplessSignalling(err.message()))?
        };
        moov.unknown_boxes.push(udta);
        let rewritten = moov
            .encode_to_vec()
            .map_err(MuxError::EncodeError)
            .map_err(ConvertError::Muxer)?;
        let rewritten_len = u64::try_from(rewritten.len())
            .map_err(|_| ConvertError::GaplessSignalling("rewritten moov box too large"))?;

        if faststart {
            let expected_moov_len = self.reserved_moov_len.expect("checked above");
            let (mdat_offset, header_bytes) = mdat_header.expect("set above");
            let expected_mdat_offset = moov_offset.checked_add(expected_moov_len).ok_or(
                ConvertError::GaplessSignalling("reserved moov box overflows the layout"),
            )?;
            if mdat_offset != expected_mdat_offset {
                return Err(ConvertError::GaplessSignalling(
                    "finalized fast-start mdat offset does not match the reserved moov size",
                ));
            }
            let old_payload_start = mdat_offset.checked_add(header_bytes.len() as u64).ok_or(
                ConvertError::GaplessSignalling("reserved fast-start layout overflowed"),
            )?;
            let payload_len = self.offset.checked_sub(old_payload_start).ok_or(
                ConvertError::GaplessSignalling("reserved payload length underflowed"),
            )?;
            if rewritten_len == expected_moov_len {
                verify_chunk_offsets_within_mdat(&moov, old_payload_start, payload_len)?;
                self.output.seek(std::io::SeekFrom::Start(mdat_offset))?;
                self.output.write_all(&header_bytes)?;
                self.output.seek(std::io::SeekFrom::Start(moov_offset))?;
                self.output.write_all(&rewritten)?;
                self.output.seek(std::io::SeekFrom::Start(0))?;
                self.output.write_all(&M4A_FTYP_BYTES)?;
                let end = self.output.seek(std::io::SeekFrom::End(0))?;
                if end != self.offset {
                    return Err(ConvertError::GaplessSignalling(
                        "fast-start final size mismatch",
                    ));
                }
            } else {
                finish_faststart_reservation_mismatch(
                    &mut self.output,
                    &moov,
                    &rewritten,
                    old_payload_start,
                    &header_bytes,
                    self.offset,
                )?;
            }
            relocate_moov_before_mdat(&mut self.output)?;
            return self.output.seek(std::io::SeekFrom::End(0));
        }

        let new_end = moov_offset.checked_add(rewritten.len() as u64).ok_or(
            ConvertError::GaplessSignalling("rewritten moov box overflows the file size"),
        )?;
        self.output.seek(std::io::SeekFrom::Start(moov_offset))?;
        self.output.write_all(&rewritten)?;
        self.output.set_len(new_end)?;

        // `iTunSMPB` additionally requires an `M4A` brand: CoreAudio ignores
        // the metadata under the muxer's default `isom` brands. The
        // replacement is the same 28 bytes, so no offset changes.
        self.output.seek(std::io::SeekFrom::Start(0))?;
        let mut ftyp = [0u8; 28];
        self.output.read_exact(&mut ftyp)?;
        if ftyp != DEFAULT_FTYP_BYTES {
            return Err(ConvertError::GaplessSignalling(
                "unexpected ftyp layout for brand splice",
            ));
        }
        self.output.seek(std::io::SeekFrom::Start(0))?;
        self.output.write_all(&M4A_FTYP_BYTES)?;

        // With no exact reservation (or a trailing muxer fallback), relocate
        // the trailing `moov` before `mdat` to guarantee fast-start layout.
        relocate_moov_before_mdat(&mut self.output)?;

        self.output.seek(std::io::SeekFrom::End(0))
    }

    pub(crate) fn publish(self, output: &Path) -> Result<(), ConvertError> {
        self.output.publish(output)
    }
}

/// Predict the exact final `moov` size when the total source frame count is
/// known, returning `(final_moov_len, reserved_moov_box_size)` only when stco
/// is guaranteed for the whole stream.
///
/// A throwaway muxer with the same sample-entry/timescale appends `N` dummy
/// samples to build the base `moov`; the same duration/edit-list/udta edits as
/// `finish` then produce the exact final encoded size (including artwork and
/// tags). Any uncertainty or coordinate overflow returns `None`, selecting
/// the historical relocation fallback.
fn plan_reserved_moov_len(
    properties: AudioProperties,
    config: EncoderConfig,
    sample_entry: &SampleEntry,
    predicted_source_frames: u64,
    extra_ilst: &[Vec<u8>],
    audio_only: bool,
) -> Option<(u64, usize)> {
    let frame_length = u64::try_from(config.frame_length()).ok()?;
    if frame_length == 0 {
        return None;
    }
    let delay = u64::try_from(config.encoder_delay()).ok()?;
    let encoded_frames = predicted_source_frames
        .checked_add(delay)?
        .div_ceil(frame_length);
    if encoded_frames == 0 {
        return None;
    }
    let accounting =
        GaplessAccounting::compute(predicted_source_frames, encoded_frames, frame_length, delay)
            .ok()?;
    let timescale = NonZeroU32::new(properties.sample_rate)?;

    let options = Mp4FileMuxerOptions {
        reserved_moov_box_size: 0,
        ..Default::default()
    };
    let mut sizing = Mp4FileMuxer::with_options(options).ok()?;
    let data_offset = sizing.initial_boxes_bytes().len() as u64;
    let mut first_entry = Some(sample_entry.clone());
    for _ in 0..encoded_frames {
        sizing
            .append_sample(&Sample {
                track_kind: TrackKind::Audio,
                sample_entry: first_entry.take(),
                keyframe: true,
                timescale,
                duration: u32::try_from(frame_length).ok()?,
                composition_time_offset: None,
                data_offset,
                data_size: 0,
            })
            .ok()?;
    }
    let finalized = sizing.finalize().ok()?;
    let mut moov = finalized.moov_box().clone();
    if moov.trak_boxes.len() != 1 {
        return None;
    }
    let movie_timescale = moov.mvhd_box.timescale;
    let media_timescale = moov.trak_boxes[0].mdia_box.mdhd_box.timescale;
    if movie_timescale != media_timescale {
        return None;
    }
    let presentation_duration = if audio_only {
        encoded_frames.checked_mul(frame_length)?
    } else {
        predicted_source_frames
    };
    moov.mvhd_box.duration = presentation_duration;
    {
        let trak = &mut moov.trak_boxes[0];
        if trak.edts_box.is_some() {
            return None;
        }
        trak.tkhd_box.duration = presentation_duration;
        trak.edts_box = if audio_only {
            None
        } else {
            accounting.edit_list().ok()?
        };
    }
    let udta = if audio_only {
        udta_box_without_gapless(extra_ilst).ok()?
    } else {
        accounting.udta_box_with_tags(extra_ilst).ok()?
    };
    moov.unknown_boxes.push(udta);
    let rewritten = moov.encode_to_vec().ok()?;
    let final_moov_len = u64::try_from(rewritten.len()).ok()?;

    // A single audio chunk spans all samples; stco is guaranteed only when the
    // whole payload end (and the final chunk offset) stays within u32::MAX.
    let payload_start = FTYP_LEN
        .checked_add(final_moov_len)?
        .checked_add(MDAT_HEADER_LEN)?;
    let max_payload = encoded_frames.checked_mul(MAX_RAW_AAC_FRAME_BYTES)?;
    if payload_start > u64::from(u32::MAX)
        || payload_start.checked_add(max_payload)? > u64::from(u32::MAX)
    {
        return None;
    }

    let reserved = final_moov_len.checked_sub(MUXER_FTYP_FREE_TOTAL_BYTES)?;
    let reserved_usize = usize::try_from(reserved).ok()?;
    Some((final_moov_len, reserved_usize))
}

/// Fallback when a reserved fast-start `moov` changes size at finalize time
/// (for example an inaccurate container frame count or a co64 promotion).
///
/// Shifts the already-streamed payload to its new offset with the same bounded
/// chunk copy as relocation and rewrites the final boxes at their exact final
/// positions. This writes the payload a second time only on this exceptional
/// path; the common reserved path never calls it.
fn finish_faststart_reservation_mismatch(
    output: &mut TempOutput,
    original_moov: &MoovBox,
    initial_rewritten: &[u8],
    old_payload_start: u64,
    mdat_header: &[u8],
    payload_end: u64,
) -> Result<u64, ConvertError> {
    let payload_len =
        payload_end
            .checked_sub(old_payload_start)
            .ok_or(ConvertError::GaplessSignalling(
                "reserved payload length underflowed",
            ))?;
    let header_len = u64::try_from(mdat_header.len())
        .map_err(|_| ConvertError::GaplessSignalling("mdat header too large"))?;

    // Rebuild the final moov at the new payload offset, iterating in case an
    // stco table must promote to co64 (which grows moov by 4 bytes/chunk).
    let mut new_moov_len = u64::try_from(initial_rewritten.len())
        .map_err(|_| ConvertError::GaplessSignalling("rewritten moov box too large"))?;
    let mut new_moov_bytes = Vec::new();
    let mut converged = false;
    for _ in 0..4 {
        let new_payload_start = FTYP_LEN
            .checked_add(new_moov_len)
            .and_then(|value| value.checked_add(header_len))
            .ok_or(ConvertError::GaplessSignalling(
                "relocated layout overflowed",
            ))?;
        let delta = i64::try_from(i128::from(new_payload_start) - i128::from(old_payload_start))
            .map_err(|_| ConvertError::GaplessSignalling("relocated layout overflowed"))?;
        let mut patched = original_moov.clone();
        apply_chunk_offset_shift(&mut patched, delta)?;
        verify_chunk_offsets_within_mdat(&patched, new_payload_start, payload_len)?;
        let encoded = patched
            .encode_to_vec()
            .map_err(MuxError::EncodeError)
            .map_err(ConvertError::Muxer)?;
        let encoded_len = encoded.len() as u64;
        new_moov_bytes = encoded;
        if encoded_len == new_moov_len {
            converged = true;
            break;
        }
        new_moov_len = encoded_len;
    }
    if !converged {
        return Err(ConvertError::GaplessSignalling(
            "relocated moov size did not converge",
        ));
    }
    let new_payload_start = FTYP_LEN
        .checked_add(new_moov_len)
        .and_then(|value| value.checked_add(header_len))
        .ok_or(ConvertError::GaplessSignalling(
            "relocated layout overflowed",
        ))?;
    let final_len =
        new_payload_start
            .checked_add(payload_len)
            .ok_or(ConvertError::GaplessSignalling(
                "relocated layout overflowed",
            ))?;

    let mut chunk_buf = vec![0u8; COPY_CHUNK as usize];
    if new_payload_start < old_payload_start {
        let mut done = 0u64;
        while done < payload_len {
            let chunk = (payload_len - done).min(COPY_CHUNK);
            let chunk_usize = usize::try_from(chunk)
                .map_err(|_| ConvertError::GaplessSignalling("copy chunk too large"))?;
            output.seek(std::io::SeekFrom::Start(old_payload_start + done))?;
            output.read_exact(&mut chunk_buf[..chunk_usize])?;
            output.seek(std::io::SeekFrom::Start(new_payload_start + done))?;
            output.write_all(&chunk_buf[..chunk_usize])?;
            done += chunk;
        }
    } else if new_payload_start > old_payload_start {
        output.set_len(final_len)?;
        let mut remaining = payload_len;
        while remaining > 0 {
            let chunk = remaining.min(COPY_CHUNK);
            let chunk_usize = usize::try_from(chunk)
                .map_err(|_| ConvertError::GaplessSignalling("copy chunk too large"))?;
            let src = old_payload_start + remaining - chunk;
            let dst = new_payload_start + remaining - chunk;
            output.seek(std::io::SeekFrom::Start(src))?;
            output.read_exact(&mut chunk_buf[..chunk_usize])?;
            output.seek(std::io::SeekFrom::Start(dst))?;
            output.write_all(&chunk_buf[..chunk_usize])?;
            remaining -= chunk;
        }
    }

    let new_mdat_offset =
        new_payload_start
            .checked_sub(header_len)
            .ok_or(ConvertError::GaplessSignalling(
                "relocated layout overflowed",
            ))?;
    output.seek(std::io::SeekFrom::Start(0))?;
    output.write_all(&M4A_FTYP_BYTES)?;
    output.seek(std::io::SeekFrom::Start(FTYP_LEN))?;
    output.write_all(&new_moov_bytes)?;
    output.seek(std::io::SeekFrom::Start(new_mdat_offset))?;
    output.write_all(mdat_header)?;
    output.set_len(final_len)?;
    Ok(final_len)
}

/// Top-level box location for relocation parsing.
struct TopBox {
    kind: [u8; 4],
    start: u64,
    end: u64,
    header_len: u64,
}

/// Parse top-level boxes, verifying they tile the file exactly.
fn parse_top_boxes(output: &mut TempOutput, file_len: u64) -> Result<Vec<TopBox>, ConvertError> {
    let mut boxes = Vec::new();
    let mut offset = 0u64;
    while offset < file_len {
        output.seek(std::io::SeekFrom::Start(offset))?;
        let mut header = [0u8; 8];
        output.read_exact(&mut header)?;
        let size32 = u32::from_be_bytes(header[0..4].try_into().expect("slice len 4"));
        let mut kind = [0u8; 4];
        kind.copy_from_slice(&header[4..8]);
        let (size, header_len) = if size32 == 1 {
            let mut large = [0u8; 8];
            output.read_exact(&mut large)?;
            let size = u64::from_be_bytes(large);
            if size < 16 {
                return Err(ConvertError::GaplessSignalling(
                    "invalid large MP4 box size",
                ));
            }
            (size, 16u64)
        } else if size32 == 0 {
            (file_len - offset, 8u64)
        } else {
            let size = u64::from(size32);
            if size < 8 {
                return Err(ConvertError::GaplessSignalling("invalid MP4 box size"));
            }
            (size, 8u64)
        };
        let end = offset
            .checked_add(size)
            .ok_or(ConvertError::GaplessSignalling("MP4 box size overflowed"))?;
        if end > file_len {
            return Err(ConvertError::GaplessSignalling("MP4 box overruns file"));
        }
        boxes.push(TopBox {
            kind,
            start: offset,
            end,
            header_len,
        });
        offset = end;
    }
    if offset != file_len {
        return Err(ConvertError::GaplessSignalling(
            "MP4 boxes do not tile the file",
        ));
    }
    Ok(boxes)
}

/// Add `delta` to every chunk offset in `moov`, promoting any `stco` table
/// that would overflow `u32` to `co64`.
///
/// Returns `true` when at least one table was promoted. All tracks are
/// visited; every entry in each table is shifted, not just the first.
fn apply_chunk_offset_delta(moov: &mut MoovBox, delta: u64) -> Result<bool, ConvertError> {
    let mut promoted_any = false;
    for trak in &mut moov.trak_boxes {
        let stbl = &mut trak.mdia_box.minf_box.stbl_box;
        promoted_any |= shift_chunk_offset_table(&mut stbl.stco_or_co64_box, delta)?;
    }
    Ok(promoted_any)
}

/// Shift every chunk offset by a signed `delta`, promoting `stco` to `co64`
/// when a positive shift overflows `u32` and rejecting underflow on a negative
/// shift.
fn apply_chunk_offset_shift(moov: &mut MoovBox, delta: i64) -> Result<bool, ConvertError> {
    if delta >= 0 {
        return apply_chunk_offset_delta(moov, delta as u64);
    }
    let decrement = delta.unsigned_abs();
    for trak in &mut moov.trak_boxes {
        let table = &mut trak.mdia_box.minf_box.stbl_box.stco_or_co64_box;
        match table {
            Either::A(stco) => {
                for offset in &mut stco.chunk_offsets {
                    let updated = u64::from(*offset)
                        .checked_sub(decrement)
                        .ok_or(ConvertError::GaplessSignalling("chunk offset underflowed"))?;
                    *offset = u32::try_from(updated)
                        .map_err(|_| ConvertError::GaplessSignalling("chunk offset overflowed"))?;
                }
            }
            Either::B(co64) => {
                for offset in &mut co64.chunk_offsets {
                    *offset = offset
                        .checked_sub(decrement)
                        .ok_or(ConvertError::GaplessSignalling("chunk offset underflowed"))?;
                }
            }
        }
    }
    Ok(false)
}

/// Shift one `stco`/`co64` table by `delta`, promoting `stco` to `co64` when
/// any shifted offset would exceed `u32::MAX`. Returns `true` on promotion.
fn shift_chunk_offset_table(
    table: &mut Either<shiguredo_mp4::boxes::StcoBox, shiguredo_mp4::boxes::Co64Box>,
    delta: u64,
) -> Result<bool, ConvertError> {
    match table {
        Either::A(stco) => {
            let mut promoted: Vec<u64> = Vec::with_capacity(stco.chunk_offsets.len());
            let mut needs_promotion = false;
            for offset in &stco.chunk_offsets {
                let updated = u64::from(*offset)
                    .checked_add(delta)
                    .ok_or(ConvertError::GaplessSignalling("chunk offset overflowed"))?;
                if updated > u64::from(u32::MAX) {
                    needs_promotion = true;
                }
                promoted.push(updated);
            }
            if needs_promotion {
                *table = Either::B(shiguredo_mp4::boxes::Co64Box {
                    chunk_offsets: promoted,
                });
                Ok(true)
            } else {
                for (slot, updated) in stco.chunk_offsets.iter_mut().zip(promoted.iter()) {
                    *slot = *updated as u32;
                }
                Ok(false)
            }
        }
        Either::B(co64) => {
            for offset in &mut co64.chunk_offsets {
                *offset = offset
                    .checked_add(delta)
                    .ok_or(ConvertError::GaplessSignalling("chunk offset overflowed"))?;
            }
            Ok(false)
        }
    }
}

/// Verify every chunk offset points inside the relocated `mdat` payload.
fn verify_chunk_offsets_within_mdat(
    moov: &MoovBox,
    payload_start: u64,
    payload_len: u64,
) -> Result<(), ConvertError> {
    let payload_end =
        payload_start
            .checked_add(payload_len)
            .ok_or(ConvertError::GaplessSignalling(
                "relocated layout overflowed",
            ))?;
    for trak in &moov.trak_boxes {
        let stbl = &trak.mdia_box.minf_box.stbl_box;
        let offsets: Vec<u64> = match &stbl.stco_or_co64_box {
            Either::A(stco) => stco.chunk_offsets.iter().map(|o| u64::from(*o)).collect(),
            Either::B(co64) => co64.chunk_offsets.clone(),
        };
        for offset in offsets {
            if offset < payload_start || offset > payload_end {
                return Err(ConvertError::GaplessSignalling(
                    "relocated chunk offset points outside the mdat payload",
                ));
            }
        }
    }
    Ok(())
}

/// Relocate `moov` before `mdat` for fast-start streaming.
///
/// After [`M4aWriter::finish`] writes gapless signalling and tags, the file is
/// a valid non-fast-start container (`ftyp`, `free`, `mdat`, `moov`). This
/// rewrites it in place to (`ftyp`, `moov`, `mdat`), patching every
/// `stco`/`co64` chunk offset by the payload shift using the existing MP4
/// library (`MoovBox::decode`/`encode`). Audio payloads are moved with a
/// bounded 64 KiB backward copy, so peak memory is the `moov` box (already
/// held for the `udta` rewrite) plus one chunk, never the audio payload.
/// Already fast-start files are a verified no-op.
fn relocate_moov_before_mdat(output: &mut TempOutput) -> Result<(), ConvertError> {
    let file_len = output.seek(std::io::SeekFrom::End(0))?;
    let boxes = parse_top_boxes(output, file_len)?;
    let ftyp = boxes.first().ok_or(ConvertError::GaplessSignalling(
        "finalized container has no boxes",
    ))?;
    if &ftyp.kind != b"ftyp" {
        return Err(ConvertError::GaplessSignalling(
            "finalized container does not start with ftyp",
        ));
    }
    let mdat = boxes
        .iter()
        .find(|b| &b.kind == b"mdat")
        .ok_or(ConvertError::GaplessSignalling(
            "finalized container has no mdat box",
        ))?;
    let moov = boxes
        .iter()
        .find(|b| &b.kind == b"moov")
        .ok_or(ConvertError::GaplessSignalling(
            "finalized container has no moov box",
        ))?;
    if moov.start < mdat.start {
        // Already fast-start: verify tiling already checked above; nothing to move.
        return Ok(());
    }
    // Expected non-fast-start layout: mdat payload immediately followed by moov at end.
    if mdat.end != moov.start || moov.end != file_len {
        return Err(ConvertError::GaplessSignalling(
            "unexpected box order for fast-start relocation",
        ));
    }
    // Only `free` padding may precede `mdat` besides the leading `ftyp`.
    // `free` is discardable padding; any other top-level box would be silently
    // dropped by the rewrite below, so reject it instead.
    let mdat_index = boxes
        .iter()
        .position(|b| &b.kind == b"mdat")
        .expect("mdat found above");
    for pre in &boxes[..mdat_index] {
        if &pre.kind != b"ftyp" && &pre.kind != b"free" {
            return Err(ConvertError::GaplessSignalling(
                "unsupported top-level box before mdat for fast-start relocation",
            ));
        }
    }
    if boxes.get(mdat_index + 1).map(|b| &b.kind) != Some(b"moov") || boxes.len() != mdat_index + 2
    {
        return Err(ConvertError::GaplessSignalling(
            "unexpected box order for fast-start relocation",
        ));
    }

    let ftyp_len = ftyp.end - ftyp.start;
    let old_header_len = mdat.header_len;
    if old_header_len != 8 && old_header_len != 16 {
        return Err(ConvertError::GaplessSignalling(
            "unsupported mdat header size",
        ));
    }
    let old_payload_start = mdat
        .start
        .checked_add(old_header_len)
        .ok_or(ConvertError::GaplessSignalling("mdat header overflowed"))?;
    if old_payload_start > moov.start {
        return Err(ConvertError::GaplessSignalling("mdat payload is empty"));
    }
    let payload_len = moov.start - old_payload_start;
    let moov_len = moov.end - moov.start;
    let moov_len_usize = usize::try_from(moov_len)
        .map_err(|_| ConvertError::GaplessSignalling("moov box too large"))?;

    // Old mdat header bytes are reused at the new location: payload size is
    // unchanged, so the size field stays valid.
    output.seek(std::io::SeekFrom::Start(mdat.start))?;
    let old_header_len_usize = usize::try_from(old_header_len)
        .map_err(|_| ConvertError::GaplessSignalling("mdat header too large"))?;
    let mut header_bytes = vec![0u8; old_header_len_usize];
    output.read_exact(&mut header_bytes)?;

    output.seek(std::io::SeekFrom::Start(moov.start))?;
    let mut moov_bytes = vec![0u8; moov_len_usize];
    output.read_exact(&mut moov_bytes)?;
    let (original_moov, consumed) = MoovBox::decode(&moov_bytes)
        .map_err(|_| ConvertError::GaplessSignalling("could not decode moov box"))?;
    if consumed != moov_bytes.len() {
        return Err(ConvertError::GaplessSignalling(
            "moov box did not decode exactly",
        ));
    }

    // New payload start depends on the re-encoded moov size, which can grow
    // by 4 bytes per chunk if an `stco` must promote to `co64`. Iterate to a
    // fixed point (at most a few rounds; typically one).
    let mut new_moov_len = moov_len;
    let mut new_moov_bytes = Vec::new();
    let mut converged = false;
    for _ in 0..4 {
        let new_payload_start = ftyp_len
            .checked_add(new_moov_len)
            .and_then(|v| v.checked_add(old_header_len))
            .ok_or(ConvertError::GaplessSignalling(
                "relocated layout overflowed",
            ))?;
        let delta = (new_payload_start as i64)
            .checked_sub(old_payload_start as i64)
            .ok_or(ConvertError::GaplessSignalling(
                "relocated layout overflowed",
            ))?;
        if delta < 0 {
            return Err(ConvertError::GaplessSignalling(
                "relocated moov does not fit before mdat",
            ));
        }
        let delta = delta as u64;
        let mut patched = original_moov.clone();
        apply_chunk_offset_delta(&mut patched, delta)?;
        verify_chunk_offsets_within_mdat(&patched, new_payload_start, payload_len)?;
        let encoded = patched
            .encode_to_vec()
            .map_err(MuxError::EncodeError)
            .map_err(ConvertError::Muxer)?;
        if encoded.len() as u64 == new_moov_len {
            new_moov_bytes = encoded;
            converged = true;
            break;
        }
        new_moov_len = encoded.len() as u64;
        new_moov_bytes = encoded;
    }
    if !converged {
        return Err(ConvertError::GaplessSignalling(
            "relocated moov size did not converge",
        ));
    }
    let new_payload_start = ftyp_len
        .checked_add(new_moov_len)
        .and_then(|v| v.checked_add(old_header_len))
        .ok_or(ConvertError::GaplessSignalling(
            "relocated layout overflowed",
        ))?;
    let new_file_len =
        new_payload_start
            .checked_add(payload_len)
            .ok_or(ConvertError::GaplessSignalling(
                "relocated layout overflowed",
            ))?;

    // Move payload forward with a bounded backward copy (destination is after
    // source, so backwards is overlap-safe). The new payload end lies within
    // the old file (the dropped `free` box shrinks the file), so no extension
    // is needed before copying.
    let mut chunk_buf = vec![0u8; COPY_CHUNK as usize];
    let mut remaining = payload_len;
    while remaining > 0 {
        let chunk = remaining.min(COPY_CHUNK);
        let chunk_usize = usize::try_from(chunk)
            .map_err(|_| ConvertError::GaplessSignalling("copy chunk too large"))?;
        let src = old_payload_start + remaining - chunk;
        let dst = new_payload_start + remaining - chunk;
        output.seek(std::io::SeekFrom::Start(src))?;
        output.read_exact(&mut chunk_buf[..chunk_usize])?;
        output.seek(std::io::SeekFrom::Start(dst))?;
        output.write_all(&chunk_buf[..chunk_usize])?;
        remaining -= chunk;
    }

    output.seek(std::io::SeekFrom::Start(ftyp_len))?;
    output.write_all(&new_moov_bytes)?;
    output.seek(std::io::SeekFrom::Start(ftyp_len + new_moov_len))?;
    output.write_all(&header_bytes)?;
    output.set_len(new_file_len)?;

    // Verify the rewritten layout tiles and is fast-start.
    let verify_len = output.seek(std::io::SeekFrom::End(0))?;
    if verify_len != new_file_len {
        return Err(ConvertError::GaplessSignalling(
            "relocated file size mismatch",
        ));
    }
    let verify_boxes = parse_top_boxes(output, verify_len)?;
    let verify_mdat =
        verify_boxes
            .iter()
            .find(|b| &b.kind == b"mdat")
            .ok_or(ConvertError::GaplessSignalling(
                "relocated container has no mdat box",
            ))?;
    let verify_moov =
        verify_boxes
            .iter()
            .find(|b| &b.kind == b"moov")
            .ok_or(ConvertError::GaplessSignalling(
                "relocated container has no moov box",
            ))?;
    if !(verify_moov.start < verify_mdat.start) {
        return Err(ConvertError::GaplessSignalling(
            "relocation did not produce fast-start layout",
        ));
    }
    Ok(())
}

/// Complete `udta` box (`udta > meta > ilst`) carrying only the supplied
/// `ilst` children and no `iTunSMPB` item.
///
/// Used by the multichannel audio-only path (D1), which omits gapless
/// signalling while retaining the encoder identification atom. The skeleton
/// (`meta` version/flags, Apple `mdir` handler) matches
/// `GaplessAccounting::udta_box_with_tags` byte-for-byte minus the freeform
/// item.
fn udta_box_without_gapless(extra_ilst_children: &[Vec<u8>]) -> Result<UnknownBox, ConvertError> {
    const META_HDLR_PAYLOAD: [u8; 26] = [
        0x00, 0x00, 0x00, 0x00, // version/flags
        0x00, 0x00, 0x00, 0x00, // pre_defined
        0x6d, 0x64, 0x69, 0x72, // handler_type 'mdir'
        0x61, 0x70, 0x70, 0x6c, // Apple's fixed 'appl' word
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    ];
    let too_large = || ConvertError::Metadata("M4A metadata too large");
    let mut ilst_payload = Vec::new();
    for child in extra_ilst_children {
        let new_len = ilst_payload
            .len()
            .checked_add(child.len())
            .ok_or_else(too_large)?;
        if new_len > u32::MAX as usize - 8 {
            return Err(too_large());
        }
        ilst_payload.extend_from_slice(child);
    }
    let ilst = crate::gapless::boxed(b"ilst", &ilst_payload).map_err(|_| too_large())?;
    let mut meta_payload = Vec::new();
    meta_payload.extend_from_slice(&[0x00, 0x00, 0x00, 0x00]); // version/flags
    meta_payload.extend_from_slice(
        &crate::gapless::boxed(b"hdlr", &META_HDLR_PAYLOAD).map_err(|_| too_large())?,
    );
    meta_payload.extend_from_slice(&ilst);
    let meta = crate::gapless::boxed(b"meta", &meta_payload).map_err(|_| too_large())?;
    let size = u32::try_from(meta.len().checked_add(8).ok_or_else(too_large)?)
        .map_err(|_| too_large())?;
    Ok(UnknownBox {
        box_type: BoxType::Normal(*b"udta"),
        box_size: BoxSize::U32(size),
        payload: meta,
    })
}

/// Build the `mp4a` sample entry and its `esds`/AudioSpecificConfig.
fn mp4a_sample_entry(properties: AudioProperties, asc: [u8; 2]) -> SampleEntry {
    let dec_specific = DecoderSpecificInfo {
        payload: asc.to_vec(),
    };
    let dec_config = DecoderConfigDescriptor {
        object_type_indication:
            DecoderConfigDescriptor::OBJECT_TYPE_INDICATION_AUDIO_ISO_IEC_14496_3,
        stream_type: DecoderConfigDescriptor::STREAM_TYPE_AUDIO,
        up_stream: DecoderConfigDescriptor::UP_STREAM_FALSE,
        buffer_size_db: Uint::<u32, 24>::new(0),
        // VBR bitrates are not declared by the encoder API; 0 means unknown.
        max_bitrate: 0,
        avg_bitrate: 0,
        dec_specific_info: Some(dec_specific),
    };
    let es = EsDescriptor {
        es_id: EsDescriptor::MIN_ES_ID,
        stream_priority: EsDescriptor::LOWEST_STREAM_PRIORITY,
        depends_on_es_id: None,
        url_string: None,
        ocr_es_id: None,
        dec_config_descr: dec_config,
        sl_config_descr: SlConfigDescriptor,
    };

    SampleEntry::Mp4a(Mp4aBox {
        audio: AudioSampleEntryFields {
            data_reference_index: NonZeroU16::MIN,
            channelcount: properties.channels as u16,
            samplesize: 16,
            samplerate: FixedPointNumber::new(properties.sample_rate as u16, 0u16),
        },
        esds_box: EsdsBox { es },
        unknown_boxes: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    use shiguredo_mp4::boxes::{Co64Box, StcoBox};

    fn stco(offsets: &[u32]) -> Either<StcoBox, Co64Box> {
        Either::A(StcoBox {
            chunk_offsets: offsets.to_vec(),
        })
    }

    fn co64(offsets: &[u64]) -> Either<StcoBox, Co64Box> {
        Either::B(Co64Box {
            chunk_offsets: offsets.to_vec(),
        })
    }

    #[test]
    fn stco_shifts_every_entry_without_promotion() {
        let mut table = stco(&[100, 200, 300]);
        assert!(!shift_chunk_offset_table(&mut table, 800).unwrap());
        match table {
            Either::A(stco) => assert_eq!(stco.chunk_offsets, vec![900, 1000, 1100]),
            Either::B(_) => panic!("must stay stco below u32::MAX"),
        }
    }

    #[test]
    fn stco_promotes_when_any_entry_overflows_u32() {
        // Only the middle entry overflows: promotion must still shift every
        // entry, not just the first, and must switch the whole table to co64.
        let max = u32::MAX;
        let mut table = stco(&[100, max - 10, 300]);
        assert!(shift_chunk_offset_table(&mut table, 20).unwrap());
        match table {
            Either::B(co64) => assert_eq!(
                co64.chunk_offsets,
                vec![120, u64::from(max) + 10, 320],
                "every entry must shift, overflowing entry included"
            ),
            Either::A(_) => panic!("must promote to co64 on overflow"),
        }
    }

    #[test]
    fn stco_at_exact_u32_max_boundary() {
        // Landing exactly on u32::MAX stays stco; one more promotes.
        let mut table = stco(&[100]);
        assert!(!shift_chunk_offset_table(&mut table, u64::from(u32::MAX) - 100).unwrap());
        match &table {
            Either::A(stco) => assert_eq!(stco.chunk_offsets, vec![u32::MAX]),
            Either::B(_) => panic!("exact u32::MAX must stay stco"),
        }
        assert!(shift_chunk_offset_table(&mut table, 1).unwrap());
        match table {
            Either::B(co64) => assert_eq!(co64.chunk_offsets, vec![u64::from(u32::MAX) + 1]),
            Either::A(_) => panic!("u32::MAX + 1 must promote"),
        }
    }

    #[test]
    fn co64_shifts_every_entry() {
        let base = u64::from(u32::MAX) + 100;
        let mut table = co64(&[base, 5000]);
        assert!(!shift_chunk_offset_table(&mut table, 800).unwrap());
        match table {
            Either::B(co64) => assert_eq!(co64.chunk_offsets, vec![base + 800, 5800]),
            Either::A(_) => panic!("co64 must stay co64"),
        }
    }

    // The `esds` DecoderSpecificInfo built for the `mp4a` sample entry
    // carries exactly the two-byte AudioSpecificConfig the Raw-transport
    // encoder reports for the same configuration — the bytes an
    // MP4/M4A muxer pairs with bare access units.
    #[test]
    fn esds_asc_matches_raw_encoder_audio_specific_config() {
        use ferrite_aac::aac_enc::config::TransportType;
        use ferrite_aac::aac_enc::encoder::Encoder;

        let cases: [(u32, u32, [u8; 2]); 4] = [
            (44100, 1, [0x12, 0x08]),
            (44100, 2, [0x12, 0x10]),
            (48000, 1, [0x11, 0x88]),
            (48000, 2, [0x11, 0x90]),
        ];
        for (sample_rate, channels, want) in cases {
            let ctx = format!("{sample_rate} Hz {channels} ch");
            let cfg = EncoderConfig::new(sample_rate, channels, 1024, TransportType::Raw)
                .expect("validated Raw configuration");
            let encoder = Encoder::new(cfg).expect("validated Raw encoder");
            let asc = encoder.audio_specific_config();
            assert_eq!(asc, want, "{ctx}: encoder ASC vector");

            let properties = AudioProperties {
                sample_rate,
                channels,
                bits_per_sample: 16,
            };
            let entry = mp4a_sample_entry(properties, asc);
            let SampleEntry::Mp4a(mp4a) = entry else {
                panic!("{ctx}: expected an mp4a sample entry");
            };
            let payload = mp4a
                .esds_box
                .es
                .dec_config_descr
                .dec_specific_info
                .expect("esds carries DecoderSpecificInfo")
                .payload;
            assert_eq!(payload, asc.to_vec(), "{ctx}: esds ASC");
        }
    }

    #[test]
    fn chunk_offset_overflow_fails_closed() {
        let mut table = co64(&[u64::MAX - 5]);
        assert!(shift_chunk_offset_table(&mut table, 10).is_err());
        let mut table = stco(&[1]);
        assert!(shift_chunk_offset_table(&mut table, u64::MAX).is_err());
    }

    #[test]
    fn empty_table_shifts_without_promotion() {
        let mut table = stco(&[]);
        assert!(!shift_chunk_offset_table(&mut table, 800).unwrap());
        match table {
            Either::A(stco) => assert!(stco.chunk_offsets.is_empty()),
            Either::B(_) => panic!("empty stco must stay stco"),
        }
    }

    #[test]
    fn promoted_co64_round_trips_through_encode_decode() {
        let max = u32::MAX;
        let mut table = stco(&[100, max - 10]);
        assert!(shift_chunk_offset_table(&mut table, 20).unwrap());
        let co64 = match table {
            Either::B(co64) => co64,
            Either::A(_) => panic!("must promote"),
        };
        let bytes = co64.encode_to_vec().unwrap();
        let (decoded, consumed) = Co64Box::decode(&bytes).unwrap();
        assert_eq!(consumed, bytes.len());
        assert_eq!(decoded.chunk_offsets, vec![120, u64::from(max) + 10]);
    }

    #[test]
    fn reserved_faststart_matches_relocation_for_exact_and_mismatched_predictions() {
        use std::sync::atomic::{AtomicU64, Ordering};

        use ferrite_aac::aac_enc::config::TransportType;

        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "aac-convert-m4a-reserve-test-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&dir).unwrap();

        let properties = AudioProperties {
            sample_rate: 48_000,
            channels: 2,
            bits_per_sample: 16,
        };
        let config =
            EncoderConfig::new(48_000, 2, 1024, TransportType::Adts).expect("valid config");
        let payloads: Vec<Vec<u8>> = (0..7u8)
            .map(|index| vec![index.wrapping_mul(29); 100 + usize::from(index) * 37])
            .collect();
        let accounting = GaplessAccounting::compute(5_000, 7, 1024, 1600).unwrap();

        let run = |name: &str, predicted: Option<u64>| -> Vec<u8> {
            let output = dir.join(name);
            let mut writer =
                M4aWriter::create(&output, properties, config, predicted, &[], false).unwrap();
            for payload in &payloads {
                writer.write_payload(payload).unwrap();
            }
            let reported = writer.finish(&accounting, &[]).unwrap();
            writer.publish(&output).unwrap();
            let bytes = std::fs::read(&output).unwrap();
            assert_eq!(reported, bytes.len() as u64, "{name}: reported size");
            bytes
        };

        let relocated = run("relocated.m4a", None);
        let exact = run("exact.m4a", Some(5_000));
        // Under-prediction grows the moov and shifts the payload forward;
        // over-prediction shrinks it and shifts the payload backward.
        let under = run("under.m4a", Some(2_000));
        let over = run("over.m4a", Some(20_000));
        assert_eq!(exact, relocated, "exact reservation must match relocation");
        assert_eq!(under, relocated, "short prediction fallback must match");
        assert_eq!(over, relocated, "long prediction fallback must match");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
