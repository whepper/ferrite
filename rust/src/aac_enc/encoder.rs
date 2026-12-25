//! Ferrite: part of a Third-Party Modified Version of the Fraunhofer FDK AAC
//! Codec Library for Android. Modifications and Rust implementation copyright
//! © 2025–2026 Jeroen Steenvoorde. Modification notice date: 2026-10-26.
//! Package: ferrite-aac (package license FDK-AAC); see rust/NOTICE for the full license text.
//! Production single-threaded AAC-LC encoder API (VBR-1 through VBR-6,
//! default VBR-6, plus CBR target-bitrate mode; FPE psychoacoustic engine
//! by default, Q31 selectable).
//!
//! Owned, pull-style `Encoder` over the existing encoding pipeline. No
//! numerical behavior is changed here: `push`/`flush` drive the same
//! `PcmFeeder` + `StreamEncoder::step_frame` path as the test-gated driver,
//! and every loud finding still fails loudly (as a typed `Err`, with the
//! encoder poisoned — never a silent skip).
//!
//! Validated scope: 1–8 channels × 44.1/48 kHz × ADTS or Raw, in VBR
//! (profiles 1–6) or CBR target-bitrate mode. The public API selects the
//! layout by channel count (`ChannelMode::from_channel_count`: mono, stereo,
//! 3.0, 4.0, 5.0, 5.1, 6.1, and 7.1). ADTS supports channel configurations
//! 1–7, so 6.1 (configuration 11) is Raw-only per D2 (ADTS has a 3-bit
//! `channel_configuration` field and cannot signal 11/12/14 without a PCE);
//! Raw supports every reachable layout. The two additional 8-channel aliases
//! (7.1-rear configuration 12 and 7.1-top-front configuration 14) remain
//! crate-internal via `StreamEncoder::with_config_for_mode`. Anything else is
//! rejected at construction. VBR-6 (Ferrite, 20 kHz) is the default; VBR-5
//! remains available explicitly as the upstream baseline. CBR mode is
//! selected on [`EncoderConfig`] (`new_cbr` / `with_cbr_bitrate` /
//! `with_bitrate_mode`) and honoured end to end by both engines; see
//! [`BitrateMode`](super::config::BitrateMode) for its reservoir and
//! delivered-rate semantics.
//!
//! Psychoacoustic engine: [`EncoderConfig::with_psy_engine`] selects the lane
//! and [`Encoder::new`] preserves it, so the OD-12 default (FPE) and the
//! selectable Q31 numerical reference are both reachable through this API.
//!
//! M7.6 adds two non-behavioral accessors: [`AdtsFrame::raw_payload`] (a
//! borrowed view of the AAC access unit with the ADTS header removed) and
//! [`EncoderConfig::audio_specific_config`] (the two-byte AAC-LC
//! AudioSpecificConfig). Encoded bytes, transport selection, delay, and flush
//! behavior are unchanged.
//!
//! Additive Raw transport: with [`TransportType::Raw`]
//! every sink emits the raw AAC-LC access unit alone (no 7-byte ADTS
//! header), byte-identical to the corresponding ADTS frame's payload,
//! with [`Encoder::audio_specific_config`] supplying the out-of-band
//! AudioSpecificConfig for MP4/M4A (`mp4a`/`esds`), HLS/fMP4, WebCodecs,
//! and RTP muxers. Rate-control decisions are transport-independent, and
//! [`TransportType::Adts`] output is
//! byte-unchanged.
//!
//! Additive reuse API: [`Encoder::push_into`] / [`Encoder::flush_into`]
//! append ADTS bytes to caller-owned buffers instead of allocating a fresh
//! `Vec<AdtsFrame>` (and a fresh byte vector per frame) on every call, and
//! [`AdtsBuffer`] bundles those buffers with frame/payload slicing helpers
//! for muxers. A nonempty [`AdtsBuffer`] accepts only appends of its own
//! transport (a mismatched append is rejected with
//! [`EncodeError::TransportMismatch`] before any state changes); an empty
//! or cleared buffer accepts either. Output bytes, frame boundaries, and
//! failure semantics are identical to `push`/`flush` on both
//! psychoacoustic engines; the existing `push`/`flush`/`AdtsFrame` surface
//! is unchanged.
//!
//! Additive `f32` input: [`Encoder::push_f32`] /
//! [`Encoder::push_f32_into`] / [`Encoder::push_f32_into_buffer`] accept
//! normalized interleaved `f32` PCM in place of `i16`, converting each
//! sample directly into the feeder's staging buffers (no temporary `i16`
//! allocation). The conversion and clamping rules are documented on
//! [`Encoder::push_f32_into_buffer`]; output for inputs that quantize to
//! the same `i16` programme is byte-identical to the `i16` paths.

pub use super::adts::AdtsError;
pub use super::bitenc::BitEncError;
use super::config::{ConfigError, EncoderConfig, TransportType};
pub use super::frame::FrameError;
use super::pcm::{FeederError, PcmFeeder, PcmFrame};
pub use super::rate::QcError;
use super::stream_driver::{StepError, StreamEncoder};

use super::adts::{
    crc16_adts, crc16_adts_update, ADTS_HEADER_BYTES, ADTS_HEADER_BYTES_CRC, ADTS_PROFILE_AAC_LC,
};

/// One complete frame as emitted by the encoder: an ADTS frame (7-byte
/// header plus raw-data block) under [`TransportType::Adts`], or a bare
/// raw AAC-LC access unit under [`TransportType::Raw`].
#[derive(Debug, Clone)]
pub struct AdtsFrame {
    bytes: Vec<u8>,
    frame_index: u32,
    transport: TransportType,
}

impl AdtsFrame {
    /// The complete frame bytes: 7-byte ADTS header plus raw-data block
    /// under ADTS transport, or the raw AAC access unit alone under Raw
    /// transport, byte-exact either way.
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// Transport this frame was emitted under.
    pub fn transport(&self) -> TransportType {
        self.transport
    }

    /// 0-based position of this frame in the stream.
    pub fn frame_index(&self) -> u32 {
        self.frame_index
    }

    /// Borrow the raw AAC access-unit payload.
    ///
    /// Under Raw transport the frame bytes already are the raw access
    /// unit, so the whole slice is returned. Under ADTS transport the
    /// returned slice starts at the first byte of the `raw_data_block`
    /// (the 7-byte header excluded), and the framing invariant below is
    /// re-checked before anything is returned.
    ///
    /// It is a view into [`bytes`](Self::bytes); nothing is copied or
    /// re-encoded. Because the ADTS frame bytes are exposed to callers, this
    /// accessor re-checks
    /// the framing invariant before returning: MPEG-4 ADTS, layer 0, AAC-LC
    /// profile, a declared frame length equal to the buffer length, and
    /// exactly one raw data block. The header is 7 bytes, or 9 when
    /// `protection_absent = 0`, in which case the `crc_check` is verified
    /// over the header and payload before returning. A mutated or truncated
    /// frame is rejected with [`AdtsError::MalformedFrame`] instead of
    /// returning arbitrary bytes.
    ///
    /// # Examples
    ///
    /// ```
    /// use ferrite_aac::aac_enc::config::{EncoderConfig, TransportType};
    /// use ferrite_aac::aac_enc::encoder::Encoder;
    ///
    /// let cfg = EncoderConfig::new(48000, 1, 1024, TransportType::Adts).unwrap();
    /// let mut encoder = Encoder::new(cfg).unwrap();
    /// let frames = encoder.push(&vec![0i16; 2048]).unwrap();
    /// let frame = &frames[0];
    /// let payload = frame.raw_payload().unwrap();
    /// assert_eq!(payload, &frame.bytes()[7..]);
    /// assert!(!payload.is_empty());
    /// ```
    pub fn raw_payload(&self) -> Result<&[u8], AdtsError> {
        if self.transport == TransportType::Raw {
            if self.bytes.is_empty() {
                return Err(AdtsError::MalformedFrame("frame contains no AAC payload"));
            }
            return Ok(&self.bytes);
        }
        let bytes = &self.bytes;
        if bytes.len() < ADTS_HEADER_BYTES {
            return Err(AdtsError::MalformedFrame(
                "frame contains no AAC payload after the header",
            ));
        }
        if bytes[0] != 0xFF || bytes[1] & 0xF0 != 0xF0 {
            return Err(AdtsError::MalformedFrame("bad syncword"));
        }
        if bytes[1] & 0x08 != 0 {
            return Err(AdtsError::MalformedFrame("not MPEG-4 ADTS"));
        }
        if bytes[1] & 0x06 != 0 {
            return Err(AdtsError::MalformedFrame("nonzero ADTS layer"));
        }
        let header_bytes = if bytes[1] & 0x01 == 1 {
            ADTS_HEADER_BYTES
        } else {
            // CRC-protected frame: 9-byte header, verify crc_check over the
            // first 7 header bytes plus the raw data block.
            ADTS_HEADER_BYTES_CRC
        };
        if bytes.len() <= header_bytes {
            return Err(AdtsError::MalformedFrame(
                "frame contains no AAC payload after the header",
            ));
        }
        if header_bytes == ADTS_HEADER_BYTES_CRC {
            let payload = &bytes[header_bytes..];
            let want = ((u16::from(bytes[7]) << 8) | u16::from(bytes[8])) as u16;
            let got = crc16_adts_update(crc16_adts(&bytes[..7]), payload);
            if got != want {
                return Err(AdtsError::MalformedFrame("ADTS crc_check mismatch"));
            }
        }
        if (bytes[2] >> 6) & 0x03 != ADTS_PROFILE_AAC_LC {
            return Err(AdtsError::MalformedFrame("not AAC-LC profile"));
        }
        let declared = ((usize::from(bytes[3] & 0x03)) << 11)
            | (usize::from(bytes[4]) << 3)
            | (usize::from(bytes[5]) >> 5);
        if declared != bytes.len() {
            return Err(AdtsError::MalformedFrame(
                "frame_length field does not match buffer length",
            ));
        }
        if bytes[6] & 0x03 != 0 {
            return Err(AdtsError::MalformedFrame(
                "multiple raw data blocks in one ADTS frame",
            ));
        }
        Ok(&bytes[header_bytes..])
    }
}

/// Caller-owned reusable buffer for [`Encoder::push_into_buffer`] /
/// [`Encoder::flush_into_buffer`]: the flat concatenation of every frame
/// appended since the last [`clear`](Self::clear) (ADTS frames, or bare
/// raw access units under [`TransportType::Raw`]), plus the exact
/// byte length of each frame in order.
///
/// Keeping the two vectors bundled (and the fields private) preserves the
/// invariant `frame_lengths().iter().sum::<usize>() == bytes().len()`.
/// Callers drain it with [`clear`](Self::clear) — which retains capacity —
/// after consuming each batch, so a pre-sized buffer performs no
/// allocation in steady state. Slices handed out by [`frames`](Self::frames)
/// are complete ADTS frames; [`raw_payloads`](Self::raw_payloads) strips the
/// 7-byte header, giving a muxer the bare AAC access units directly.
///
/// Every frame buffered since the last [`clear`](Self::clear) shares one
/// transport — the one reported by [`transport`](Self::transport) and applied
/// by [`raw_payloads`](Self::raw_payloads) to every frame. An empty buffer
/// (new, or after `clear`) accepts either transport; appending from an
/// encoder whose transport differs from a nonempty buffer's is rejected
/// with [`EncodeError::TransportMismatch`] before any bytes, lengths,
/// transport, or encoder state change, so the call can be retried after
/// draining or into an empty buffer. To switch transports, use a separate
/// buffer or drain and clear this one first. Callers that previously
/// appended both transports to one buffer and consumed the output via
/// [`frames`](Self::frames) now receive that error instead.
#[derive(Debug, Clone)]
pub struct AdtsBuffer {
    bytes: Vec<u8>,
    frame_lengths: Vec<usize>,
    /// Transport of the buffered frames: the transport of the encoder that
    /// last appended frames to this buffer
    /// ([`TransportType::Adts`] until the first append); the
    /// `push_into_buffer`/`flush_into_buffer` forms keep it in sync so
    /// [`raw_payloads`](Self::raw_payloads) interprets frames correctly
    /// under either transport. Nonempty appends must match it (see the
    /// type documentation), so it describes every buffered frame.
    transport: TransportType,
}

impl Default for AdtsBuffer {
    fn default() -> Self {
        Self {
            bytes: Vec::new(),
            frame_lengths: Vec::new(),
            transport: TransportType::Adts,
        }
    }
}

impl AdtsBuffer {
    /// An empty buffer holding no allocation.
    pub fn new() -> Self {
        Self::default()
    }

    /// An empty buffer pre-sized for `byte_capacity` frame bytes and
    /// `frame_capacity` frames, so steady-state appends do not reallocate.
    pub fn with_capacity(byte_capacity: usize, frame_capacity: usize) -> Self {
        Self {
            bytes: Vec::with_capacity(byte_capacity),
            frame_lengths: Vec::with_capacity(frame_capacity),
            transport: TransportType::Adts,
        }
    }

    /// Transport of the buffered frames (the transport of the encoder that
    /// last appended frames; [`TransportType::Adts`] until the first
    /// append). A nonempty buffer only accepts appends of this transport.
    pub fn transport(&self) -> TransportType {
        self.transport
    }

    /// Drop all buffered frames while retaining capacity for reuse. The
    /// recorded transport is retained until the next append that adds
    /// frames, but an empty buffer accepts appends of either transport:
    /// the retained label alone does not restrict reuse.
    pub fn clear(&mut self) {
        self.bytes.clear();
        self.frame_lengths.clear();
    }

    /// Flat frame bytes in stream order (sum of all frame lengths):
    /// ADTS-framed, or bare raw access units under Raw transport.
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// Byte length of each buffered frame, in stream order.
    pub fn frame_lengths(&self) -> &[usize] {
        &self.frame_lengths
    }

    /// Number of complete ADTS frames buffered.
    pub fn frame_count(&self) -> usize {
        self.frame_lengths.len()
    }

    /// Whether no frames are buffered.
    pub fn is_empty(&self) -> bool {
        self.frame_lengths.is_empty()
    }

    /// Capacity of the underlying byte buffer, in bytes.
    pub fn byte_capacity(&self) -> usize {
        self.bytes.capacity()
    }

    /// Capacity of the underlying frame-length buffer, in frames.
    pub fn frame_capacity(&self) -> usize {
        self.frame_lengths.capacity()
    }

    /// Iterate the buffered frames as complete emitted byte slices
    /// (ADTS header included under ADTS transport; the bare access unit
    /// under Raw transport), in stream order.
    pub fn frames(&self) -> impl Iterator<Item = &[u8]> + '_ {
        let bytes: &[u8] = &self.bytes;
        let mut offset = 0usize;
        self.frame_lengths.iter().map(move |&len| {
            let frame = &bytes[offset..offset + len];
            offset += len;
            frame
        })
    }

    /// Iterate the buffered frames' raw AAC access-unit payloads, in
    /// stream order — the slices an MP4/M4A muxer wants.
    ///
    /// Under ADTS transport the 7-byte header is removed from each frame;
    /// under Raw transport each frame already is a bare access unit and
    /// is yielded whole, so `raw_payloads()` equals [`frames`](Self::frames)
    /// in content.
    pub fn raw_payloads(&self) -> impl Iterator<Item = &[u8]> + '_ {
        let transport = self.transport;
        self.frames().map(move |frame| {
            if transport == TransportType::Raw {
                frame
            } else {
                // 7-byte header, or 9 with a CRC (protection_absent = 0).
                let header = if frame.len() > 1 && frame[1] & 0x01 == 0 {
                    ADTS_HEADER_BYTES_CRC
                } else {
                    ADTS_HEADER_BYTES
                };
                frame.get(header..).unwrap_or(&[])
            }
        })
    }
}

/// Failure of one encoding step. Terminal encoding failures poison the
/// encoder; the recoverable variants ([`UnalignedInput`](Self::UnalignedInput),
/// [`TransportMismatch`](Self::TransportMismatch)) and `AlreadyFinished`
/// change no encoder state and permit continuation (retry).
#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum EncodeError {
    /// Configuration outside the validated matrix (1–8 channels ×
    /// 44.1/48 kHz × ADTS/Raw: ADTS for channel configurations 1–7; Raw for
    /// all reachable layouts, including Raw-only 6.1 / configuration 11).
    /// Decided here so `ConfigError` keeps its truthful meaning for
    /// constructor-level validation.
    UnsupportedConfiguration {
        /// Requested sample rate in Hz.
        sample_rate: u32,
        /// Requested channel count.
        channels: u32,
        /// Requested transport.
        transport: super::config::TransportType,
    },
    /// `EncoderConfig` construction failure.
    Config(ConfigError),
    /// Input length is not a multiple of the channel count. Rejected before
    /// buffering; the encoder is NOT poisoned and the call may be retried
    /// with aligned input. One of the two recoverable errors (the other is
    /// [`TransportMismatch`](Self::TransportMismatch)).
    UnalignedInput {
        /// Length of the rejected input slice.
        len: usize,
        /// Channel count the length was not a multiple of.
        channels: u32,
    },
    /// An [`AdtsBuffer`] append whose transport differs from the transport
    /// of the frames already buffered since the last
    /// [`clear`](AdtsBuffer::clear). Rejected before any samples are
    /// consumed: the buffer (bytes, frame lengths, and recorded transport)
    /// is unchanged, the encoder is NOT poisoned or finished, and the same
    /// input may be retried after draining/clearing the buffer or into an
    /// empty buffer. The other recoverable error.
    TransportMismatch {
        /// Transport of the frames already in the buffer.
        buffer_transport: TransportType,
        /// Transport the attempting encoder emits under.
        encoder_transport: TransportType,
    },
    /// Push or flush after successful completion. No state change.
    AlreadyFinished,
    /// A frame failed to encode. Frames completed earlier in the same call
    /// are discarded (reported via `completed_before`); the encoder is
    /// poisoned and subsequent calls return [`EncodeError::Poisoned`].
    FrameFailed {
        /// 0-based index of the frame that failed.
        frame_index: u32,
        /// Frames completed earlier in the same call (discarded).
        completed_before: usize,
        /// What went wrong in the failed frame.
        kind: EncodeFailure,
    },
    /// Any use after a terminal error. No output.
    Poisoned,
}

/// What went wrong when a frame failed. `BitEncError`/`AdtsError` have no
/// variants here by design: the S8 write path converts both into
/// `FrameError` (`frame.rs` `From` impls) before they reach the driver
/// boundary, so they can never surface as their own types (M6.0 contract
/// refinement, source-verified).
#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum EncodeFailure {
    /// Frame skipped with diagnostic notes (frontend mismatch, low-overlap
    /// shape, or an untyped write-path failure without a typed error).
    SkippedFrame {
        /// Diagnostic notes recorded for the skipped frame.
        notes: Vec<String>,
    },
    /// Crash-marked frame (`crash != -1` in the frame snapshot) that
    /// produced no bytes, or bytes accompanied by diagnostic notes:
    /// nothing is emitted. A crash-recovered frame with bytes and no
    /// notes/errors emits (FDK parity); only the unrecovered or
    /// note-carrying combinations reach this variant.
    CrashedFrame {
        /// Diagnostic notes recorded for the crash-marked frame.
        notes: Vec<String>,
    },
    /// Rate-control failure (`iterations` exhausted or bit-reservoir short).
    QcFailed(QcError),
    /// Bitstream write failure (element, static agreement, raw block, ADTS).
    FrameWrite(FrameError),
}

impl std::fmt::Display for EncodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            EncodeError::UnsupportedConfiguration {
                sample_rate,
                channels,
                transport,
            } => {
                write!(
                    f,
                    "unsupported configuration: {sample_rate} Hz, {channels}ch, {transport:?} (validated: 1-8 channels x 44.1/48 kHz; ADTS configs 1-7, Raw all configs)"
                )
            }
            EncodeError::Config(e) => write!(f, "invalid encoder config: {e}"),
            EncodeError::UnalignedInput { len, channels } => {
                write!(
                    f,
                    "input length {len} is not a multiple of {channels} channels"
                )
            }
            EncodeError::TransportMismatch {
                buffer_transport,
                encoder_transport,
            } => {
                write!(
                    f,
                    "transport mismatch: buffer holds {buffer_transport:?} frames, encoder emits {encoder_transport:?}; clear the buffer or use a matching encoder"
                )
            }
            EncodeError::AlreadyFinished => write!(f, "encoder already finished"),
            EncodeError::FrameFailed {
                frame_index,
                completed_before,
                kind,
            } => {
                write!(f, "frame {frame_index} failed after {completed_before} completed this call: {kind}")
            }
            EncodeError::Poisoned => write!(f, "encoder poisoned by an earlier terminal error"),
        }
    }
}

impl std::error::Error for EncodeError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Config(err) => Some(err),
            Self::FrameFailed { kind, .. } => Some(kind),
            _ => None,
        }
    }
}

impl std::fmt::Display for EncodeFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            EncodeFailure::SkippedFrame { notes } => {
                write!(f, "frame skipped [{}]", notes.join("; "))
            }
            EncodeFailure::CrashedFrame { notes } => {
                write!(f, "crash-marked frame discarded [{}]", notes.join("; "))
            }
            EncodeFailure::QcFailed(e) => write!(f, "rate-control failure: {e}"),
            EncodeFailure::FrameWrite(e) => write!(f, "bitstream write failure: {e}"),
        }
    }
}

impl std::error::Error for EncodeFailure {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::QcFailed(err) => Some(err),
            Self::FrameWrite(err) => Some(err),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Lifecycle {
    Open,
    Finished,
    Poisoned,
}

/// Owned single-threaded AAC-LC encoder (default VBR-6; CBR target
/// bitrate selectable on [`EncoderConfig`]).
/// Feed PCM with [`push`](Self::push) until the input is exhausted, then call
/// [`flush`](Self::flush) exactly once to emit the padded tail; the stream is
/// complete only after a successful `flush`.
///
/// No internal synchronization is provided: use one encoder per stream and
/// serialize `&mut self` access. Moving a finished or open encoder between
/// threads is safe because it owns only plain data, but concurrent encoding
/// through one encoder is not supported.
///
/// For allocation-sensitive streaming or muxing loops,
/// [`push_into`](Self::push_into) / [`flush_into`](Self::flush_into) (or
/// their [`AdtsBuffer`] forms) append to caller-owned buffers
/// with byte-identical output and no per-call output allocation in steady
/// state. Normalized `f32` PCM can be fed instead of `i16` through
/// [`push_f32`](Self::push_f32) / [`push_f32_into`](Self::push_f32_into) /
/// [`push_f32_into_buffer`](Self::push_f32_into_buffer) with identical
/// output for the same quantized programme.
///
/// With [`TransportType::Raw`], every sink (`push`, `push_into`,
/// `push_into_buffer`, the `push_f32` forms, and their `flush` twins)
/// emits the bare AAC-LC access unit — no 7-byte ADTS header — suitable
/// for MP4/M4A (`mp4a`/`esds`), HLS/fMP4, WebCodecs, and RTP muxers
/// alongside [`audio_specific_config`](Self::audio_specific_config).
/// Each Raw frame is byte-identical to the payload of the corresponding
/// ADTS frame (`adts_frame[7..]`), frame lengths record the raw lengths,
/// and failure/rollback semantics are unchanged. The [`AdtsBuffer`] forms
/// additionally reject an append (or flush) whose transport differs from a
/// nonempty buffer's — [`EncodeError::TransportMismatch`], before any state
/// changes; clear the buffer to switch transports.
/// [`TransportType::Adts`] remains the default and is byte-unchanged.
///
/// # Examples
///
/// Encode one second of mono 48 kHz silence and collect the ADTS stream:
///
/// ```
/// use ferrite_aac::aac_enc::config::{EncoderConfig, TransportType};
/// use ferrite_aac::aac_enc::encoder::Encoder;
///
/// let cfg = EncoderConfig::new(48000, 1, 1024, TransportType::Adts).unwrap();
/// let mut encoder = Encoder::new(cfg).unwrap();
/// let mut stream = Vec::new();
/// for frame in encoder.push(&vec![0i16; 48000]).unwrap() {
///     stream.extend_from_slice(frame.bytes());
/// }
/// for frame in encoder.flush().unwrap() {
///     stream.extend_from_slice(frame.bytes());
/// }
/// assert!(encoder.is_finished());
/// assert_eq!(&stream[..2], &[0xFF, 0xF1], "ADTS syncword");
/// ```
pub struct Encoder {
    /// Validated configuration this encoder was built from (transport
    /// selection and AudioSpecificConfig source). Carried across the
    /// re-validation in [`new`](Self::new) exactly like the
    /// psychoacoustic/rate-control selections.
    config: EncoderConfig,
    feeder: PcmFeeder,
    inner: StreamEncoder,
    state: Lifecycle,
    frame_index: u32,
    /// Test-only deterministic terminal-failure injection, compiled out of
    /// production builds: fail the frame with this index.
    #[cfg(test)]
    failure_injection: Option<(u32, EncodeFailure)>,
}

/// Destination for completed frames in the shared emit core. `Frames` is
/// the legacy owned-frames sink; `Buffer` appends ADTS bytes and frame
/// lengths to caller-owned vectors.
enum EmitSink<'a> {
    Frames(&'a mut Vec<AdtsFrame>),
    Buffer {
        out: &'a mut Vec<u8>,
        frame_lengths: &'a mut Vec<usize>,
    },
}

/// One step's outcome, normalized across both sinks: exactly one of
/// `owned_bytes` (Frames) / `appended_len` (Buffer) is present when
/// `has_bytes` is true.
struct SteppedFrame {
    has_bytes: bool,
    appended_len: Option<usize>,
    owned_bytes: Option<Vec<u8>>,
    step_error: Option<StepError>,
    crash: i32,
    notes: Vec<String>,
}

/// Restore a `Buffer` sink to its entry lengths (no-op for `Frames`,
/// whose in-call frames are dropped by the caller on error).
fn rollback_sink(sink: &mut EmitSink<'_>, out_len: usize, frame_lengths_len: usize) {
    if let EmitSink::Buffer { out, frame_lengths } = sink {
        out.truncate(out_len);
        frame_lengths.truncate(frame_lengths_len);
    }
}

impl Encoder {
    /// Build an encoder for the validated matrix only: 1–8 channels ×
    /// 44.1/48 kHz × ADTS or Raw, any VBR-1 through VBR-6 profile or any valid
    /// CBR target; default VBR-6 when the config uses
    /// [`EncoderConfig::new`] or [`EncoderConfig::stereo_48k_adts`].
    ///
    /// Channel counts 1–8 select the layout via
    /// [`EncoderConfig::channel_mode`] (`ChannelMode::from_channel_count`):
    /// mono, stereo, 3.0, 4.0, 5.0, 5.1, 6.1, and 7.1. ADTS accepts channel
    /// configurations 1–7 (every reachable layout except 6.1); 6.1
    /// (configuration 11) is Raw-only per D2 and is rejected under ADTS with
    /// [`EncodeError::UnsupportedConfiguration`]. Raw accepts every reachable
    /// layout (1–8 channels). The additional 8-channel aliases (7.1-rear
    /// configuration 12 and 7.1-top-front configuration 14) remain
    /// crate-internal and are not selectable through the channel-count-only
    /// public API.
    ///
    /// Configuration snapshots are embedded at compile time, so construction
    /// has no runtime filesystem, installation, or source-tree dependency.
    pub fn new(config: EncoderConfig) -> Result<Self, EncodeError> {
        let (sr, ch, tp) = (config.sample_rate(), config.channels(), config.transport());
        let mode = super::channel_map::ChannelMode::from_channel_count(ch);
        let mode_supported = match mode {
            Some(m) => !(tp == TransportType::Adts && m.channel_config() > 7),
            None => false,
        };
        if !((sr == 44100 || sr == 48000)
            && mode_supported
            && matches!(tp, TransportType::Adts | TransportType::Raw))
        {
            return Err(EncodeError::UnsupportedConfiguration {
                sample_rate: sr,
                channels: ch,
                transport: tp,
            });
        }
        // Re-validate through the constructor (infallible given the screen
        // above, but the constructor owns the truth about validity);
        // preserve the selected rate-control mode and the selected
        // psychoacoustic engine, so explicit `with_psy_engine` reaches the
        // production path. The mode is carried as the authoritative
        // `BitrateMode`, not as `config.vbr_mode()`: in CBR mode the
        // latter is only the mapped psychoacoustic profile, and routing
        // the re-validation through `new_with_mode` would silently
        // downgrade a CBR request to that VBR profile — the same
        // silent-no-op failure mode the carried selections below guard
        // against (a CBR stream delivered at VBR rates, indistinguishable
        // unless the caller measures it).
        let cfg = EncoderConfig::new_with_bitrate_mode(
            sr,
            ch,
            config.frame_length(),
            tp,
            config.bitrate_mode(),
        )
        .map_err(EncodeError::Config)?
        .with_psy_engine(config.psy_engine());
        // Carried like the engine selection above: dropping it would make
        // `with_adts_crc(true)` a silent no-op emitting the default 7-byte
        // header. The builder rejects CRC+Raw, so a Raw config cannot
        // reach this point with the flag set.
        let cfg = cfg
            .with_adts_crc(config.adts_crc())
            .map_err(EncodeError::Config)?;
        Ok(Self {
            config: cfg,
            feeder: PcmFeeder::new(cfg),
            inner: StreamEncoder::with_config(cfg),
            state: Lifecycle::Open,
            frame_index: 0,
            #[cfg(test)]
            failure_injection: None,
        })
    }

    /// Selected VBR profile for this encoder. In CBR mode this is the
    /// mapped psychoacoustic profile (see
    /// [`BitrateMode`](super::config::BitrateMode)); use
    /// [`bitrate_mode`](Self::bitrate_mode) for the authoritative
    /// rate-control selection.
    pub fn vbr_mode(&self) -> super::config::VbrMode {
        // The StreamEncoder stores the profile it was built from, so this
        // reads the mode the caller's `EncoderConfig` selected (VBR-6 when
        // the config came from a default constructor).
        self.inner.vbr_mode()
    }

    /// Selected rate-control mode for this encoder (VBR profile or CBR
    /// target), preserved end to end from the caller's `EncoderConfig`.
    pub fn bitrate_mode(&self) -> super::config::BitrateMode {
        self.inner.bitrate_mode()
    }

    /// Output transport this encoder emits under, preserved from the
    /// caller's [`EncoderConfig`] ([`TransportType::Adts`] by default;
    /// [`TransportType::Raw`] emits bare AAC-LC access units). See the
    /// type-level documentation for the Raw payload contract.
    pub fn transport(&self) -> TransportType {
        self.config.transport()
    }

    /// Two-byte ISO/IEC 14496-3 §1.6.2.1 `AudioSpecificConfig` for this
    /// encoder's configuration: `audioObjectType = 2` (AAC-LC), the
    /// sampling-frequency index, the channel configuration, and
    /// `GASpecificConfig = 0b000` (1024-sample frames, no core-coder or
    /// extension signalling) — exactly the configuration this encoder
    /// implements, in either transport. The 4-bit channel-configuration
    /// field expresses every reachable layout, including Raw-only 6.1
    /// (configuration 11).
    ///
    /// This is the out-of-band configuration a muxer pairs with
    /// [`TransportType::Raw`] access units (MP4/M4A `mp4a`/`esds`,
    /// HLS/fMP4, WebCodecs, RTP). It is also the bytes
    /// [`EncoderConfig::audio_specific_config`] returns for the same
    /// configuration; the result is infallible here because construction
    /// already screened the sample rate and channel count/layout.
    ///
    /// # Examples
    ///
    /// ```
    /// use ferrite_aac::aac_enc::config::{EncoderConfig, TransportType};
    /// use ferrite_aac::aac_enc::encoder::Encoder;
    ///
    /// let cfg = EncoderConfig::new(48000, 2, 1024, TransportType::Raw).unwrap();
    /// let mut encoder = Encoder::new(cfg).unwrap();
    /// assert_eq!(encoder.transport(), TransportType::Raw);
    /// assert_eq!(encoder.audio_specific_config(), [0x11, 0x90]);
    ///
    /// // Raw frames need no header stripping: frame bytes already are
    /// // the access units the AudioSpecificConfig describes.
    /// let frames = encoder.push(&vec![0i16; 4096]).unwrap();
    /// assert_eq!(frames.len(), 2);
    /// for frame in &frames {
    ///     assert_eq!(frame.bytes(), frame.raw_payload().unwrap());
    ///     assert!(!frame.bytes().is_empty());
    /// }
    /// assert!(encoder.flush().unwrap().len() > 0);
    /// assert!(encoder.is_finished());
    /// ```
    pub fn audio_specific_config(&self) -> [u8; 2] {
        // `Encoder::new` screened the configuration to the validated
        // matrix (44.1/48 kHz, 1–8 channels), whose channel configurations
        // 1–7 and 11 the two-byte form always expresses, so the fallible
        // config accessor cannot fail here — the same construction-validated
        // invariant `EncoderConfig::channel_mode` relies on.
        self.config
            .audio_specific_config()
            .expect("validated at construction: ASC is always expressible")
    }

    /// Feed interleaved i16 PCM in WAV channel order (`[M..]` mono,
    /// `[LRLR..]` stereo, or `channels` interleaved samples per frame for
    /// multichannel layouts). Returns one [`AdtsFrame`] per completed
    /// 1024-sample block, in order.
    /// Empty input is a successful no-op. Unaligned input is rejected before
    /// buffering (recoverable). Any encoding failure poisons the encoder.
    ///
    /// Bounded chunks are still recommended for peak memory: the feeder
    /// copies each push into per-channel buffers, and a whole-file push holds
    /// the source, that copy, and every returned frame at once. Buffer work
    /// is linear for any push size; a chunk target around 8,000 sample frames
    /// per channel keeps peak memory small.
    pub fn push(&mut self, samples: &[i16]) -> Result<Vec<AdtsFrame>, EncodeError> {
        self.ensure_open()?;
        if samples.is_empty() {
            return Ok(Vec::new());
        }
        let frames = self.feed(samples)?;
        self.emit_frames(frames)
    }

    /// Feed interleaved i16 PCM into caller-owned buffers, appending one
    /// complete ADTS frame per completed 1024-sample block.
    ///
    /// Under [`TransportType::Raw`] each appended frame is the bare
    /// access unit and the recorded lengths are the raw lengths.
    ///
    /// Bytes are appended to `out` and each frame's exact byte length to
    /// `frame_lengths`, in order; neither buffer is cleared, so frames
    /// slice out as `out[prefix..prefix + frame_lengths[i]]`. Returns the
    /// number of frames appended by this call. Keeping both buffers across
    /// calls (draining them together, e.g. with [`Vec::clear`] on each, or
    /// via [`AdtsBuffer`]) makes steady-state calls allocation-free:
    /// pre-size once with `reserve`/`with_capacity` and no per-frame byte
    /// vector is ever allocated.
    ///
    /// Termination and error semantics are identical to
    /// [`push`](Self::push). In particular, on a terminal
    /// [`EncodeError::FrameFailed`] both buffers are restored to their
    /// entry lengths (frames completed earlier in this call are discarded
    /// and counted in `completed_before`) and the encoder is poisoned; on
    /// recoverable or lifecycle errors (`UnalignedInput`,
    /// `AlreadyFinished`, `Poisoned`) the buffers are untouched. Empty
    /// input is a successful no-op returning `0`.
    ///
    /// # Examples
    ///
    /// ```
    /// use ferrite_aac::aac_enc::config::{EncoderConfig, TransportType};
    /// use ferrite_aac::aac_enc::encoder::Encoder;
    ///
    /// let cfg = EncoderConfig::new(48000, 1, 1024, TransportType::Adts).unwrap();
    /// let mut encoder = Encoder::new(cfg).unwrap();
    /// let mut out = Vec::new();
    /// let mut frame_lengths = Vec::new();
    /// let n = encoder
    ///     .push_into(&vec![0i16; 2048], &mut out, &mut frame_lengths)
    ///     .unwrap();
    /// assert_eq!(n, 2);
    /// assert_eq!(frame_lengths.iter().sum::<usize>(), out.len());
    /// assert_eq!(&out[..2], &[0xFF, 0xF1], "ADTS syncword");
    /// // First frame's raw AAC payload: header stripped, bounds exact.
    /// let payload = &out[7..frame_lengths[0]];
    /// assert!(!payload.is_empty());
    /// assert!(encoder.flush_into(&mut out, &mut frame_lengths).unwrap() > 0);
    /// assert!(encoder.is_finished());
    /// ```
    pub fn push_into(
        &mut self,
        samples: &[i16],
        out: &mut Vec<u8>,
        frame_lengths: &mut Vec<usize>,
    ) -> Result<usize, EncodeError> {
        self.ensure_open()?;
        if samples.is_empty() {
            return Ok(0);
        }
        let frames = self.feed(samples)?;
        self.emit_frames_into(frames, out, frame_lengths)
    }

    /// [`push_into`](Self::push_into) for an [`AdtsBuffer`]: same bytes,
    /// boundaries, and failure semantics, with the buffer invariant
    /// (`sum(frame_lengths) == bytes.len()`) maintained by the type.
    ///
    /// The buffer must be empty or already hold frames of this encoder's
    /// transport: appending samples to a nonempty buffer of the other
    /// transport is rejected with [`EncodeError::TransportMismatch`] before
    /// any samples are consumed — bytes, frame lengths, and the recorded
    /// transport are unchanged, the encoder is not poisoned or finished,
    /// and the same samples may be retried after [`AdtsBuffer::clear`] (or
    /// draining) or into an empty buffer. Empty input is a successful
    /// no-op returning `0` that leaves the buffer, including its recorded
    /// transport, untouched. A nonempty opposite-transport push is rejected
    /// even if it would only prime the encoder (emit no frame yet).
    ///
    /// # Examples
    ///
    /// ```
    /// use ferrite_aac::aac_enc::config::{EncoderConfig, TransportType};
    /// use ferrite_aac::aac_enc::encoder::{AdtsBuffer, Encoder};
    ///
    /// let cfg = EncoderConfig::new(48000, 1, 1024, TransportType::Adts).unwrap();
    /// let mut encoder = Encoder::new(cfg).unwrap();
    /// let mut buf = AdtsBuffer::with_capacity(4096, 16);
    /// assert_eq!(encoder.push_into_buffer(&vec![0i16; 2048], &mut buf).unwrap(), 2);
    /// assert_eq!(buf.frame_count(), 2);
    /// for payload in buf.raw_payloads() {
    ///     assert!(!payload.is_empty());
    /// }
    /// buf.clear(); // retains capacity for the next batch
    /// assert!(buf.is_empty() && buf.byte_capacity() >= 4096);
    /// ```
    pub fn push_into_buffer(
        &mut self,
        samples: &[i16],
        buf: &mut AdtsBuffer,
    ) -> Result<usize, EncodeError> {
        // Lifecycle precedence mirrors `push_into` (a finished/poisoned
        // encoder rejects even empty input); empty input is then a no-op
        // that must not relabel a nonempty buffer's transport.
        self.ensure_open()?;
        if samples.is_empty() {
            return Ok(0);
        }
        self.ensure_buffer_transport(buf)?;
        let n = self.push_into(samples, &mut buf.bytes, &mut buf.frame_lengths)?;
        if n > 0 {
            // Record the writing encoder's transport so `AdtsBuffer`
            // payload slicing interprets the appended frames correctly
            // (bare access units under Raw, header-stripped under ADTS).
            // A zero-frame call appends no frames, so it must not relabel
            // the buffer either.
            buf.transport = self.config.transport();
        }
        Ok(n)
    }

    /// Feed interleaved normalized `f32` PCM in WAV channel order (`[M..]`
    /// mono, `[LRLR..]` stereo, or `channels` interleaved samples per frame
    /// for multichannel layouts) — the `f32` twin of [`push`](Self::push).
    /// Returns one [`AdtsFrame`] per completed 1024-sample block, in order. Empty
    /// input is a successful no-op. Unaligned input is rejected before
    /// buffering (recoverable). Any encoding failure poisons the encoder.
    ///
    /// Each sample is converted to `i16` exactly as documented on
    /// [`push_f32_into_buffer`](Self::push_f32_into_buffer), directly into
    /// the feeder's staging buffers: no temporary `i16` buffer is
    /// allocated for the input.
    ///
    /// Termination and error semantics are identical to [`push`](Self::push).
    pub fn push_f32(&mut self, pcm: &[f32]) -> Result<Vec<AdtsFrame>, EncodeError> {
        self.ensure_open()?;
        if pcm.is_empty() {
            return Ok(Vec::new());
        }
        let frames = self.feed_f32(pcm)?;
        self.emit_frames(frames)
    }

    /// Feed interleaved normalized `f32` PCM into caller-owned buffers,
    /// appending one complete ADTS frame per completed 1024-sample block
    /// — the `f32` twin of [`push_into`](Self::push_into), with identical
    /// signature and semantics.
    ///
    /// Under [`TransportType::Raw`] each appended frame is the bare
    /// access unit and the recorded lengths are the raw lengths.
    ///
    /// Bytes are appended to `out` and each frame's exact byte length to
    /// `frame_lengths`, in order; neither buffer is cleared, so frames
    /// slice out as `out[prefix..prefix + frame_lengths[i]]`. Returns the
    /// number of frames appended by this call. Keeping both buffers across
    /// calls (draining them together, e.g. with [`Vec::clear`] on each, or
    /// via [`AdtsBuffer`]) makes steady-state calls allocation-free:
    /// pre-size once with `reserve`/`with_capacity` and no per-frame byte
    /// vector is ever allocated. Each sample is converted directly into
    /// the feeder's staging buffers, so no temporary `i16` buffer is
    /// allocated for the input on any call.
    ///
    /// Termination and error semantics are identical to
    /// [`push_f32`](Self::push_f32). In particular, on a terminal
    /// [`EncodeError::FrameFailed`] both buffers are restored to their
    /// entry lengths (frames completed earlier in this call are discarded
    /// and counted in `completed_before`) and the encoder is poisoned; on
    /// recoverable or lifecycle errors (`UnalignedInput`,
    /// `AlreadyFinished`, `Poisoned`) the buffers are untouched. Empty
    /// input is a successful no-op returning `0`. See
    /// [`push_f32_into_buffer`](Self::push_f32_into_buffer) for the exact
    /// `f32`-to-`i16` conversion and clamping rules.
    ///
    /// # Examples
    ///
    /// ```
    /// use ferrite_aac::aac_enc::config::{EncoderConfig, TransportType};
    /// use ferrite_aac::aac_enc::encoder::Encoder;
    ///
    /// let cfg = EncoderConfig::new(48000, 1, 1024, TransportType::Adts).unwrap();
    /// let mut encoder = Encoder::new(cfg).unwrap();
    /// let mut out = Vec::new();
    /// let mut frame_lengths = Vec::new();
    /// let n = encoder
    ///     .push_f32_into(&vec![0.0f32; 2048], &mut out, &mut frame_lengths)
    ///     .unwrap();
    /// assert_eq!(n, 2);
    /// assert_eq!(frame_lengths.iter().sum::<usize>(), out.len());
    /// assert_eq!(&out[..2], &[0xFF, 0xF1], "ADTS syncword");
    /// // First frame's raw AAC payload: header stripped, bounds exact.
    /// let payload = &out[7..frame_lengths[0]];
    /// assert!(!payload.is_empty());
    /// assert!(encoder.flush_into(&mut out, &mut frame_lengths).unwrap() > 0);
    /// assert!(encoder.is_finished());
    /// ```
    pub fn push_f32_into(
        &mut self,
        pcm: &[f32],
        out: &mut Vec<u8>,
        frame_lengths: &mut Vec<usize>,
    ) -> Result<usize, EncodeError> {
        self.ensure_open()?;
        if pcm.is_empty() {
            return Ok(0);
        }
        let frames = self.feed_f32(pcm)?;
        self.emit_frames_into(frames, out, frame_lengths)
    }

    /// Feed interleaved normalized `f32` PCM into an [`AdtsBuffer`] — the
    /// `f32` twin of [`push_into_buffer`](Self::push_into_buffer): same
    /// bytes, boundaries, and failure semantics (including the
    /// nonempty-buffer [`EncodeError::TransportMismatch`] rejection and the
    /// empty-input no-op), with the buffer invariant
    /// (`sum(frame_lengths) == bytes.len()`) maintained by the type.
    /// Termination is the usual [`flush_into_buffer`](Self::flush_into_buffer)
    /// (or the owned [`flush`](Self::flush)); there is no `f32`-specific
    /// flush because flushing takes no input.
    ///
    /// Conversion (exact and panic-free). Input is normalized interleaved
    /// `f32` PCM, nominally in `[-1.0, 1.0]`; out-of-range and non-finite
    /// values are converted, never rejected:
    ///
    /// - `NaN` becomes `0`;
    /// - values `<= -1.0` (including `-inf`) saturate to [`i16::MIN`];
    /// - values `>= 1.0` (including `+inf`) saturate to [`i16::MAX`];
    /// - finite values in between are scaled by `32768.0`, rounded to
    ///   nearest with ties away from zero (matching [`f32::round`]), and
    ///   clamped to the `i16` range — the clamp only takes effect for
    ///   values just below `1.0` whose rounded product is `32768.0`.
    ///   `-0.0` converts to `0`.
    ///
    /// Quantized equivalence: an `i16` sample `v` fed as
    /// `v as f32 / 32768.0` converts back to exactly `v` (for every `v`,
    /// including [`i16::MIN`]), so `f32` input derived that way encodes
    /// byte-identically to the corresponding `i16` programme on every
    /// validated configuration. Conversion happens directly into the
    /// feeder's staging buffers: no temporary `i16` buffer is allocated
    /// for the input on any call.
    ///
    /// # Examples
    ///
    /// ```
    /// use ferrite_aac::aac_enc::config::{EncoderConfig, TransportType};
    /// use ferrite_aac::aac_enc::encoder::{AdtsBuffer, Encoder};
    ///
    /// let cfg = EncoderConfig::new(48000, 1, 1024, TransportType::Adts).unwrap();
    /// let mut encoder = Encoder::new(cfg).unwrap();
    /// let mut buf = AdtsBuffer::with_capacity(4096, 16);
    /// assert_eq!(encoder.push_f32_into_buffer(&vec![0.0f32; 2048], &mut buf).unwrap(), 2);
    /// assert_eq!(buf.frame_count(), 2);
    /// for payload in buf.raw_payloads() {
    ///     assert!(!payload.is_empty());
    /// }
    /// assert!(encoder.flush_into_buffer(&mut buf).unwrap() > 0);
    /// assert!(encoder.is_finished());
    /// assert_eq!(&buf.bytes()[..2], &[0xFF, 0xF1], "ADTS syncword");
    /// buf.clear(); // retains capacity for the next batch
    /// assert!(buf.is_empty() && buf.byte_capacity() >= 4096);
    /// ```
    pub fn push_f32_into_buffer(
        &mut self,
        pcm: &[f32],
        out: &mut AdtsBuffer,
    ) -> Result<usize, EncodeError> {
        // Same gate order as `push_into_buffer`: lifecycle, empty no-op,
        // then the transport check — all before any samples are consumed.
        self.ensure_open()?;
        if pcm.is_empty() {
            return Ok(0);
        }
        self.ensure_buffer_transport(out)?;
        let n = self.push_f32_into(pcm, &mut out.bytes, &mut out.frame_lengths)?;
        if n > 0 {
            out.transport = self.config.transport();
        }
        Ok(n)
    }

    /// End of input: emit the padded partial frame (if any) plus zero-padded
    /// delay frames, exactly once. Marks the encoder finished.
    pub fn flush(&mut self) -> Result<Vec<AdtsFrame>, EncodeError> {
        self.ensure_open()?;
        let frames = self.finish_feeder()?;
        let out = self.emit_frames(frames)?;
        self.state = Lifecycle::Finished;
        Ok(out)
    }

    /// [`flush`](Self::flush) into caller-owned buffers: appends the
    /// padded partial frame (if any) plus zero-padded delay frames to
    /// `out`/`frame_lengths` exactly as [`flush`](Self::flush) returns
    /// them, marks the encoder finished, and returns the number of frames
    /// appended by this call. Buffers are appended to, never cleared.
    ///
    /// Failure semantics mirror [`flush`](Self::flush): on a terminal
    /// `FrameFailed` both buffers are restored to their entry lengths and
    /// the encoder is poisoned (not finished); lifecycle errors leave the
    /// buffers untouched.
    ///
    /// # Examples
    ///
    /// ```
    /// use ferrite_aac::aac_enc::config::{EncoderConfig, TransportType};
    /// use ferrite_aac::aac_enc::encoder::Encoder;
    ///
    /// let cfg = EncoderConfig::new(48000, 1, 1024, TransportType::Adts).unwrap();
    /// let mut encoder = Encoder::new(cfg).unwrap();
    /// let mut out = Vec::new();
    /// let mut frame_lengths = Vec::new();
    /// let n = encoder.flush_into(&mut out, &mut frame_lengths).unwrap();
    /// assert!(n > 0);
    /// assert_eq!(n, frame_lengths.len());
    /// assert_eq!(frame_lengths.iter().sum::<usize>(), out.len());
    /// assert_eq!(&out[..2], &[0xFF, 0xF1], "ADTS syncword");
    /// assert!(encoder.is_finished());
    /// ```
    pub fn flush_into(
        &mut self,
        out: &mut Vec<u8>,
        frame_lengths: &mut Vec<usize>,
    ) -> Result<usize, EncodeError> {
        self.ensure_open()?;
        let frames = self.finish_feeder()?;
        let n = self.emit_frames_into(frames, out, frame_lengths)?;
        self.state = Lifecycle::Finished;
        Ok(n)
    }

    /// [`flush_into`](Self::flush_into) for an [`AdtsBuffer`]; see
    /// [`push_into_buffer`](Self::push_into_buffer). A nonempty buffer of
    /// the other transport is rejected with
    /// [`EncodeError::TransportMismatch`] before the feeder is finished, so
    /// the encoder is neither finished nor poisoned and the flush may be
    /// retried after [`AdtsBuffer::clear`] or into an empty buffer.
    pub fn flush_into_buffer(&mut self, buf: &mut AdtsBuffer) -> Result<usize, EncodeError> {
        self.ensure_open()?;
        self.ensure_buffer_transport(buf)?;
        let n = self.flush_into(&mut buf.bytes, &mut buf.frame_lengths)?;
        if n > 0 {
            buf.transport = self.config.transport();
        }
        Ok(n)
    }

    /// `AdtsBuffer` transport gate: a nonempty buffer holds frames of one
    /// transport (reported by [`AdtsBuffer::transport`] and applied by
    /// [`AdtsBuffer::raw_payloads`] to every frame), so an encoder emitting
    /// under the other transport cannot append to it. Checked before any
    /// samples are fed or the feeder is finished, so rejection leaves the
    /// buffer and this encoder unchanged and the call retryable. An empty
    /// buffer (new or cleared) accepts either transport.
    fn ensure_buffer_transport(&self, buf: &AdtsBuffer) -> Result<(), EncodeError> {
        let encoder_transport = self.config.transport();
        if !buf.is_empty() && buf.transport != encoder_transport {
            return Err(EncodeError::TransportMismatch {
                buffer_transport: buf.transport,
                encoder_transport,
            });
        }
        Ok(())
    }

    /// Lifecycle gate shared by `push`/`flush` and their `_into` twins:
    /// the check precedes every other branch (including empty input), so a
    /// finished or poisoned encoder rejects all calls uniformly.
    fn ensure_open(&self) -> Result<(), EncodeError> {
        match self.state {
            Lifecycle::Open => Ok(()),
            Lifecycle::Finished => Err(EncodeError::AlreadyFinished),
            Lifecycle::Poisoned => Err(EncodeError::Poisoned),
        }
    }

    /// Buffer one push of interleaved PCM, mapping feeder errors exactly
    /// as the legacy `push` did. Caller must have passed
    /// [`ensure_open`](Self::ensure_open) and the empty-input check.
    fn feed(&mut self, samples: &[i16]) -> Result<Vec<PcmFrame>, EncodeError> {
        match self.feeder.push_interleaved(samples) {
            Ok(frames) => Ok(frames),
            Err(FeederError::UnalignedInput { len, channels }) => {
                Err(EncodeError::UnalignedInput { len, channels })
            }
            // Unreachable: state is Open, so the feeder cannot be finished.
            // Fail closed (poison) rather than inventing a recovery mapping.
            Err(FeederError::AlreadyFinished) => {
                self.state = Lifecycle::Poisoned;
                Err(EncodeError::Poisoned)
            }
        }
    }

    /// Buffer one push of normalized `f32` PCM, mapping feeder errors
    /// exactly as [`feed`](Self::feed) does for `i16`. The feeder converts
    /// each sample directly into its staging buffers, so no temporary
    /// `i16` buffer is allocated here. Caller must have passed
    /// [`ensure_open`](Self::ensure_open) and the empty-input check.
    fn feed_f32(&mut self, pcm: &[f32]) -> Result<Vec<PcmFrame>, EncodeError> {
        match self.feeder.push_interleaved_f32(pcm) {
            Ok(frames) => Ok(frames),
            Err(FeederError::UnalignedInput { len, channels }) => {
                Err(EncodeError::UnalignedInput { len, channels })
            }
            // Unreachable: state is Open, so the feeder cannot be finished.
            // Fail closed (poison) rather than inventing a recovery mapping.
            Err(FeederError::AlreadyFinished) => {
                self.state = Lifecycle::Poisoned;
                Err(EncodeError::Poisoned)
            }
        }
    }

    /// Finish the feeder for `flush`/`flush_into`; same fail-closed
    /// mapping as the legacy `flush`.
    fn finish_feeder(&mut self) -> Result<Vec<PcmFrame>, EncodeError> {
        match self.feeder.finish() {
            Ok(frames) => Ok(frames),
            // Unreachable: state is Open, so the feeder is unfinished. Fail
            // closed: poison so `is_finished` stays truthful for a terminal
            // error instead of reporting an untouched encoder.
            Err(_) => {
                self.state = Lifecycle::Poisoned;
                Err(EncodeError::Poisoned)
            }
        }
    }

    /// True after successful `flush` or after any terminal error.
    pub fn is_finished(&self) -> bool {
        self.state != Lifecycle::Open
    }

    /// Drive one [`PcmFrame`] batch through the shared emit core into
    /// owned [`AdtsFrame`]s (the legacy `push`/`flush` sink).
    fn emit_frames(&mut self, frames: Vec<PcmFrame>) -> Result<Vec<AdtsFrame>, EncodeError> {
        let mut out = Vec::with_capacity(frames.len());
        self.emit_frames_sink(frames, EmitSink::Frames(&mut out))?;
        Ok(out)
    }

    /// Drive one [`PcmFrame`] batch through the shared emit core into
    /// caller-owned buffers (the `push_into`/`flush_into` sink). Returns
    /// the number of frames appended by this call.
    fn emit_frames_into(
        &mut self,
        frames: Vec<PcmFrame>,
        out: &mut Vec<u8>,
        frame_lengths: &mut Vec<usize>,
    ) -> Result<usize, EncodeError> {
        self.emit_frames_sink(frames, EmitSink::Buffer { out, frame_lengths })
    }

    /// Shared emit core behind `push`/`flush` and `push_into`/`flush_into`:
    /// one loop, one outcome classification, one failure contract. The
    /// sinks differ only in where a completed frame's bytes land — a fresh
    /// owned `Vec` per frame (`Frames`, via `step_frame`) or an append to
    /// the caller's buffer (`Buffer`, via `step_frame_into`, allocating
    /// nothing when the buffer has spare capacity).
    ///
    /// Fail-closed contract, identical for both sinks: in-call completed
    /// frames are discarded on failure (reported via `completed_before`)
    /// and the encoder is poisoned. For the `Buffer` sink "discarded"
    /// means both caller buffers are truncated back to their entry
    /// lengths, so a failed call appends nothing net.
    fn emit_frames_sink(
        &mut self,
        mut frames: Vec<PcmFrame>,
        mut sink: EmitSink<'_>,
    ) -> Result<usize, EncodeError> {
        let (entry_out_len, entry_lengths_len) = match &sink {
            EmitSink::Frames(_) => (0, 0),
            EmitSink::Buffer { out, frame_lengths } => (out.len(), frame_lengths.len()),
        };
        let mut completed = 0usize;
        // Drain by value so each stepped frame (and finally the empty batch
        // container) can be handed back to the feeder pool for reuse; the
        // stepping order is unchanged. On failure the encoder is poisoned
        // and the unstepped remainder is simply dropped.
        for fr in frames.drain(..) {
            let idx = self.frame_index;
            // Step 3b: borrow the PCM channels directly (no `to_vec` copies).
            let stepped = match &mut sink {
                EmitSink::Frames(_) => {
                    let (bytes, snap) = self.inner.step_frame(idx, fr.channels());
                    SteppedFrame {
                        has_bytes: bytes.is_some(),
                        appended_len: None,
                        owned_bytes: bytes,
                        step_error: snap.step_error,
                        crash: snap.crash,
                        notes: snap.notes,
                    }
                }
                EmitSink::Buffer { out, .. } => {
                    let (len, snap) = self.inner.step_frame_into(idx, fr.channels(), out);
                    SteppedFrame {
                        has_bytes: len.is_some(),
                        appended_len: len,
                        owned_bytes: None,
                        step_error: snap.step_error,
                        crash: snap.crash,
                        notes: snap.notes,
                    }
                }
            };
            // The frame has been fully consumed by the step above; return
            // its allocation to the feeder pool for the next batch.
            self.feeder.recycle_frame(fr);
            self.frame_index += 1;
            // Test-only failure injection: the step has already run, so
            // the inner state advanced exactly as in a real terminal
            // failure. The Buffer sink rolls back to its entry lengths,
            // mirroring the Frames sink dropping its in-call frames.
            #[cfg(test)]
            if let Some((at, kind)) = self.failure_injection.clone() {
                if idx == at {
                    rollback_sink(&mut sink, entry_out_len, entry_lengths_len);
                    self.state = Lifecycle::Poisoned;
                    return Err(EncodeError::FrameFailed {
                        frame_index: idx,
                        completed_before: completed,
                        kind,
                    });
                }
            }
            let SteppedFrame {
                has_bytes,
                appended_len,
                owned_bytes,
                step_error,
                crash,
                notes,
            } = stepped;
            match classify_outcome(has_bytes, step_error, crash, notes) {
                Ok(()) => {
                    completed += 1;
                    match &mut sink {
                        EmitSink::Frames(frames_out) => {
                            frames_out.push(AdtsFrame {
                                bytes: owned_bytes
                                    .expect("classify Ok implies bytes present (Frames sink)"),
                                frame_index: idx,
                                transport: self.config.transport(),
                            });
                        }
                        EmitSink::Buffer { frame_lengths, .. } => {
                            frame_lengths.push(
                                appended_len.expect("classify Ok implies a length (Buffer sink)"),
                            );
                        }
                    }
                }
                Err(kind) => {
                    rollback_sink(&mut sink, entry_out_len, entry_lengths_len);
                    self.state = Lifecycle::Poisoned;
                    return Err(EncodeError::FrameFailed {
                        frame_index: idx,
                        completed_before: completed,
                        kind,
                    });
                }
            }
        }
        // Batch fully drained: hand the empty container back to the pool.
        self.feeder.recycle_frames_vec(frames);
        Ok(completed)
    }

    /// Test-only seam: fail the frame with index `at` after `step_frame` has
    /// run. Compiled out of production builds; never reachable through the
    /// public API.
    #[cfg(test)]
    fn inject_failure(&mut self, at: u32, kind: EncodeFailure) {
        self.failure_injection = Some((at, kind));
    }
}

/// Fail-closed mapping from one `step_frame` outcome to the API contract.
/// Pure function (no encoder state): unit-testable without forcing the
/// encoder. Ordering is deliberate — a typed error always wins; a crash
/// marker without bytes discards; notes-with-bytes discards; a clean frame
/// (including a crash-recovered frame that emitted bytes with no notes)
/// emits. Delegates the decision to [`classify_outcome`] so the owned and
/// appended sinks can never drift apart. Test-only: production goes
/// through `classify_outcome` directly, and this wrapper exists to pin
/// the owned-bytes mapping shape in `outcome_mapping_table`.
#[cfg(test)]
fn map_outcome(
    frame_index: u32,
    bytes: Option<Vec<u8>>,
    step_error: Option<StepError>,
    crash: i32,
    notes: Vec<String>,
) -> Result<Option<AdtsFrame>, EncodeFailure> {
    let has_bytes = bytes.is_some();
    classify_outcome(has_bytes, step_error, crash, notes)?;
    Ok(Some(AdtsFrame {
        bytes: bytes.expect("classify_outcome Ok implies bytes present"),
        frame_index,
        transport: TransportType::Adts,
    }))
}

/// Sink-independent core of [`map_outcome`]: `Ok(())` means the frame
/// emits; `Err` carries the failure kind (diagnostic notes ride along,
/// except on typed-error arms where they are dropped, as before).
fn classify_outcome(
    has_bytes: bool,
    step_error: Option<StepError>,
    crash: i32,
    notes: Vec<String>,
) -> Result<(), EncodeFailure> {
    match (has_bytes, step_error, crash, notes.is_empty()) {
        (_, Some(StepError::Qc(e)), _, _) => Err(EncodeFailure::QcFailed(e)),
        (_, Some(StepError::Frame(e)), _, _) => Err(EncodeFailure::FrameWrite(e)),
        // Crash-marked frame with no bytes: discarded (crash recovery that
        // could not produce output; the driver now emits recoverable crash
        // frames instead of returning None for them).
        (false, None, c, _) if c != -1 => Err(EncodeFailure::CrashedFrame { notes }),
        (false, None, _, _) => Err(EncodeFailure::SkippedFrame { notes }),
        // Defensive: notes on a frame that produced bytes are disqualifying.
        (true, None, _, false) => Err(EncodeFailure::CrashedFrame { notes }),
        (true, None, _, true) => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::aac_enc::channel_map::ChannelMode;
    use crate::aac_enc::config::{PsyEngineKind, TransportType};

    fn mono48() -> EncoderConfig {
        EncoderConfig::new(48000, 1, 1024, TransportType::Adts).unwrap()
    }

    fn stereo48() -> EncoderConfig {
        EncoderConfig::new(48000, 2, 1024, TransportType::Adts).unwrap()
    }

    /// Structural ADTS check: 12-bit syncword and a frame_length field equal
    /// to the emitted size (independent of the encoder's accounting).
    fn assert_adts(frame: &AdtsFrame) {
        let b = &frame.bytes;
        assert!(
            b.len() >= 7,
            "frame {} shorter than ADTS header",
            frame.frame_index
        );
        assert_eq!(b[0], 0xFF, "syncword high byte");
        assert_eq!(b[1] & 0xF0, 0xF0, "syncword low nibble");
        let len =
            (((b[3] & 0x03) as usize) << 11) | ((b[4] as usize) << 3) | ((b[5] as usize) >> 5);
        assert_eq!(len, b.len(), "ADTS frame_length must match bytes");
    }

    // M6.0 lifecycle 1+3+5: valid input, empty input, flush with buffered input.
    #[test]
    fn empty_and_partial_flush_behaves() {
        let mut enc = Encoder::new(mono48()).unwrap();
        assert!(!enc.is_finished());
        assert!(enc.push(&[]).unwrap().is_empty());
        // 2000 samples = 1 full frame + 976 buffered.
        let out = enc.push(&vec![0i16; 2000]).unwrap();
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].frame_index, 0);
        assert_adts(&out[0]);
        let tail = enc.flush().unwrap();
        // 976 pending + delay pad: ceil((2000 + 1600 - 1024) / 1024) = 3 frames.
        assert_eq!(tail.len(), 3);
        for (i, f) in tail.iter().enumerate() {
            assert_eq!(f.frame_index, 1 + i as u32);
            assert_adts(f);
        }
        assert!(enc.is_finished());
    }

    // M6.0 lifecycle 3: flush with no input at all still yields a valid,
    // complete ADTS stream (delay frames only).
    #[test]
    fn empty_input_flush_emits_valid_stream() {
        let mut enc = Encoder::new(mono48()).unwrap();
        let tail = enc.flush().unwrap();
        assert_eq!(tail.len(), 2, "ceil(1600 / 1024) delay frames");
        for (i, f) in tail.iter().enumerate() {
            assert_eq!(f.frame_index, i as u32);
            assert_adts(f);
        }
        assert!(enc.is_finished());
    }

    // M6.0 lifecycle 2: input split at arbitrary valid boundaries.
    #[test]
    fn split_input_matches_single_push() {
        let pcm = vec![1000i16; 5000];
        let mut a = Encoder::new(stereo48()).unwrap();
        let mut joined = Vec::new();
        let mut idx = 0u32;
        for chunk in pcm.chunks(333 * 2) {
            for f in a.push(chunk).unwrap() {
                assert_eq!(f.frame_index, idx, "chunked push order");
                idx += 1;
                joined.extend_from_slice(&f.bytes);
            }
        }
        for f in a.flush().unwrap() {
            assert_eq!(f.frame_index, idx, "flush order after chunked pushes");
            idx += 1;
            joined.extend_from_slice(&f.bytes);
        }
        let mut b = Encoder::new(stereo48()).unwrap();
        let mut whole = Vec::new();
        for f in b.push(&pcm).unwrap() {
            whole.extend_from_slice(&f.bytes);
        }
        for f in b.flush().unwrap() {
            whole.extend_from_slice(&f.bytes);
        }
        assert_eq!(joined, whole, "split/blue push must be byte-identical");
    }

    // M6.0 lifecycle 6+7: repeated flush, input after finish.
    #[test]
    fn double_flush_and_post_finish_push_fail() {
        let mut enc = Encoder::new(mono48()).unwrap();
        assert!(!enc.flush().unwrap().is_empty());
        assert!(enc.is_finished());
        assert!(matches!(enc.flush(), Err(EncodeError::AlreadyFinished)));
        assert!(matches!(
            enc.push(&[0i16; 4]),
            Err(EncodeError::AlreadyFinished)
        ));
        // Empty input after completion is also rejected: the lifecycle check
        // precedes the empty-input no-op.
        assert!(matches!(enc.push(&[]), Err(EncodeError::AlreadyFinished)));
        assert!(enc.is_finished());
    }

    // M6.0 lifecycle 8: invalid length rejected before buffering (recoverable).
    #[test]
    fn unaligned_input_rejected_and_recoverable() {
        let mut enc = Encoder::new(stereo48()).unwrap();
        assert!(matches!(
            enc.push(&[0i16; 3]),
            Err(EncodeError::UnalignedInput {
                len: 3,
                channels: 2
            })
        ));
        assert!(!enc.is_finished());
        // The rejected samples were not buffered and no state advanced: the
        // post-error stream is byte-identical to a fresh encoder fed the same
        // aligned input.
        let aligned = vec![0i16; 2048];
        let out = enc.push(&aligned).unwrap();
        assert_eq!(out.len(), 1);
        let mut got = Vec::new();
        for f in &out {
            got.extend_from_slice(&f.bytes);
        }
        for f in enc.flush().unwrap() {
            got.extend_from_slice(&f.bytes);
        }
        let mut fresh = Encoder::new(stereo48()).unwrap();
        let mut want = Vec::new();
        for f in fresh.push(&aligned).unwrap() {
            want.extend_from_slice(&f.bytes);
        }
        for f in fresh.flush().unwrap() {
            want.extend_from_slice(&f.bytes);
        }
        assert_eq!(got, want, "rejected push must leave no buffered state");
    }

    // MC.4 config scope: validated matrix accepted, everything else refused.
    #[test]
    fn config_scope_gates() {
        for tp in [TransportType::Adts, TransportType::Raw] {
            for (sr, ch) in [
                (44100u32, 1u32),
                (44100, 2),
                (48000, 1),
                (48000, 2),
            ] {
                assert!(
                    Encoder::new(EncoderConfig::new(sr, ch, 1024, tp).unwrap()).is_ok(),
                    "validated mono/stereo cell {sr}/{ch} {tp:?}"
                );
            }
        }
        for sr in [44100u32, 48000] {
            for ch in 1..=8u32 {
                let raw = EncoderConfig::new(sr, ch, 1024, TransportType::Raw).unwrap();
                assert!(
                    Encoder::new(raw).is_ok(),
                    "raw validated cell {sr}/{ch}"
                );
                let adts = EncoderConfig::new(sr, ch, 1024, TransportType::Adts).unwrap();
                if adts.channel_mode().channel_config() > 7 {
                    assert!(
                        matches!(
                            Encoder::new(adts),
                            Err(EncodeError::UnsupportedConfiguration { .. })
                        ),
                        "D2 Raw-only cell {sr}/{ch} ADTS"
                    );
                } else {
                    assert!(
                        Encoder::new(adts).is_ok(),
                        "adts validated cell {sr}/{ch}"
                    );
                }
            }
        }
        // Out-of-scope rates are refused on both transports.
        for tp in [TransportType::Adts, TransportType::Raw] {
            for (sr, ch) in [(32000u32, 1u32), (96000, 1), (8000, 2)] {
                let cfg = EncoderConfig::new(sr, ch, 1024, tp).unwrap();
                assert!(
                    matches!(
                        Encoder::new(cfg),
                        Err(EncodeError::UnsupportedConfiguration { .. })
                    ),
                    "out-of-scope cell {sr}/{ch} {tp:?} refused"
                );
            }
        }
        // Bad frame length fails at the constructor level.
        let bad = EncoderConfig::new(48000, 2, 512, TransportType::Adts);
        assert!(matches!(bad, Err(ConfigError::UnsupportedFrameLength(512))));
    }

    // MC.4: public Encoder construction + encode + ASC for every reachable
    // layout on both engines. Public layout selection is by channel count:
    // ADTS covers channel configurations 1–7 (1–6 and 8 channels); 6.1
    // (7 channels, configuration 11) is Raw-only per D2. Raw covers 1–8.
    #[test]
    fn mc4_public_api_encodes_all_reachable_layouts_both_engines() {
        for engine in [PsyEngineKind::Q31, PsyEngineKind::Fpe] {
            for ch in 1..=8u32 {
                let mode = ChannelMode::from_channel_count(ch).unwrap();
                let transports: &[TransportType] = if mode.channel_config() > 7 {
                    &[TransportType::Raw]
                } else {
                    &[TransportType::Adts, TransportType::Raw]
                };
                for &tp in transports {
                    let ctx = format!("{engine:?} 48000Hz {ch}ch {mode:?} {tp:?}");
                    let cfg = EncoderConfig::new(48000, ch, 1024, tp)
                        .unwrap()
                        .with_psy_engine(engine);
                    let pcm = pattern_pcm(1024, ch as usize);
                    let mut enc = Encoder::new(cfg).unwrap_or_else(|e| panic!("{ctx}: {e}"));
                    assert_eq!(enc.transport(), tp, "{ctx}: transport");
                    let want_asc = cfg.audio_specific_config().unwrap();
                    assert_eq!(enc.audio_specific_config(), want_asc, "{ctx}: ASC");
                    assert_eq!(
                        (enc.audio_specific_config()[1] >> 3) & 0x0F,
                        mode.channel_config() as u8,
                        "{ctx}: ASC channel configuration"
                    );
                    let mut frames = enc.push(&pcm).unwrap_or_else(|e| panic!("{ctx}: push {e}"));
                    frames.extend(enc.flush().unwrap_or_else(|e| panic!("{ctx}: flush {e}")));
                    assert!(enc.is_finished(), "{ctx}: finished");
                    assert!(
                        frames.len() >= 3,
                        "{ctx}: expected pushed frame plus delay frames, got {}",
                        frames.len()
                    );
                    for (i, frame) in frames.iter().enumerate() {
                        let ctx_i = format!("{ctx} frame {i}");
                        assert_eq!(frame.frame_index(), i as u32, "{ctx_i}: index");
                        assert!(!frame.bytes().is_empty(), "{ctx_i}: empty");
                        if tp == TransportType::Adts {
                            assert_adts(frame);
                            let adts_cfg = ((frame.bytes[2] & 0x01) << 2)
                                | ((frame.bytes[3] >> 6) & 0x03);
                            assert_eq!(
                                u32::from(adts_cfg),
                                mode.channel_config(),
                                "{ctx_i}: ADTS channel configuration"
                            );
                        } else {
                            assert_eq!(
                                frame.bytes(),
                                frame.raw_payload().unwrap(),
                                "{ctx_i}: raw payload"
                            );
                        }
                    }
                }
            }
        }
    }

    // MC.4: invalid channel counts still fail at EncoderConfig; D2 rejects
    // 6.1 + ADTS at Encoder::new with the unchanged error variant shape;
    // 6.1 + Raw and 8-channel + ADTS succeed; the Display text reflects the
    // multichannel matrix.
    #[test]
    fn mc4_public_api_rejects_invalid_counts_and_enforces_d2_adts_61() {
        for ch in [0u32, 9, 10, 16, u32::MAX] {
            for tp in [TransportType::Adts, TransportType::Raw] {
                assert_eq!(
                    EncoderConfig::new(48000, ch, 1024, tp),
                    Err(ConfigError::UnsupportedChannelCount(ch)),
                    "{ch}ch {tp:?}"
                );
            }
        }

        for sr in [44100u32, 48000] {
            let adts_cfg = EncoderConfig::new(sr, 7, 1024, TransportType::Adts).unwrap();
            assert_eq!(adts_cfg.channel_mode(), ChannelMode::SevenChannels61);
            assert_eq!(adts_cfg.channel_mode().channel_config(), 11);
            match Encoder::new(adts_cfg) {
                Err(EncodeError::UnsupportedConfiguration {
                    sample_rate,
                    channels,
                    transport,
                }) => {
                    assert_eq!(sample_rate, sr);
                    assert_eq!(channels, 7);
                    assert_eq!(transport, TransportType::Adts);
                }
                Ok(_) => panic!("{sr}Hz 6.1 ADTS unexpectedly accepted"),
                Err(other) => panic!("{sr}Hz 6.1 ADTS wrong error: {other}"),
            }
            // CRC-protected ADTS is still ADTS: D2 applies unchanged.
            let crc_cfg = adts_cfg.with_adts_crc(true).unwrap();
            assert!(matches!(
                Encoder::new(crc_cfg),
                Err(EncodeError::UnsupportedConfiguration { .. })
            ));
            // Raw 6.1 succeeds.
            let raw_cfg = EncoderConfig::new(sr, 7, 1024, TransportType::Raw).unwrap();
            let mut enc = Encoder::new(raw_cfg).unwrap_or_else(|e| panic!("{sr}Hz 6.1 Raw: {e}"));
            assert_eq!(enc.transport(), TransportType::Raw);
            let frames = enc.flush().unwrap();
            assert!(!frames.is_empty());
            assert!(enc.is_finished());
        }

        // 8-channel 7.1 (configuration 7) is ADTS-supported.
        let cfg8 = EncoderConfig::new(48000, 8, 1024, TransportType::Adts).unwrap();
        assert_eq!(cfg8.channel_mode(), ChannelMode::EightChannels71);
        assert_eq!(cfg8.channel_mode().channel_config(), 7);
        let mut enc8 = Encoder::new(cfg8).unwrap();
        let frames8 = enc8.flush().unwrap();
        assert!(!frames8.is_empty());
        for frame in &frames8 {
            assert_adts(frame);
            let adts_cfg = ((frame.bytes[2] & 0x01) << 2) | ((frame.bytes[3] >> 6) & 0x03);
            assert_eq!(u32::from(adts_cfg), 7, "8ch ADTS channel configuration");
        }

        let err = match Encoder::new(EncoderConfig::new(48000, 7, 1024, TransportType::Adts).unwrap()) {
            Err(e) => e,
            Ok(_) => panic!("6.1 ADTS unexpectedly accepted"),
        };
        let msg = err.to_string();
        assert!(
            msg.contains("1-8 channels")
                && msg.contains("ADTS configs 1-7")
                && msg.contains("Raw all configs"),
            "unexpected UnsupportedConfiguration message: {msg}"
        );
    }

    // MC.4: public Encoder::audio_specific_config() agrees with
    // EncoderConfig::audio_specific_config() for every reachable layout and
    // transport; 6.1 carries channel configuration 11.
    #[test]
    fn mc4_public_api_asc_matches_config_all_layouts_and_6_1_carries_config_11() {
        for sr in [44100u32, 48000] {
            let freq_idx = match sr {
                44100 => 4u8,
                48000 => 3u8,
                _ => unreachable!(),
            };
            for ch in 1..=8u32 {
                let mode = ChannelMode::from_channel_count(ch).unwrap();
                for tp in [TransportType::Adts, TransportType::Raw] {
                    if tp == TransportType::Adts && mode.channel_config() > 7 {
                        continue;
                    }
                    let ctx = format!("{sr}Hz {ch}ch {mode:?} {tp:?}");
                    let cfg = EncoderConfig::new(sr, ch, 1024, tp).unwrap();
                    let enc = Encoder::new(cfg).unwrap_or_else(|e| panic!("{ctx}: {e}"));
                    let asc = enc.audio_specific_config();
                    assert_eq!(asc, cfg.audio_specific_config().unwrap(), "{ctx}: config ASC");
                    assert_eq!(asc[0] >> 3, 2, "{ctx}: audioObjectType AAC-LC");
                    assert_eq!(
                        ((asc[0] & 0x07) << 1) | (asc[1] >> 7),
                        freq_idx,
                        "{ctx}: sampling-frequency index"
                    );
                    assert_eq!(
                        (asc[1] >> 3) & 0x0F,
                        mode.channel_config() as u8,
                        "{ctx}: channel configuration"
                    );
                }
            }
        }
        // Explicit 6.1 vectors (configuration 11): 48 kHz -> [0x11, 0xD8],
        // 44.1 kHz -> [0x12, 0x58].
        for (sr, want) in [(48000u32, [0x11u8, 0xD8]), (44100, [0x12, 0x58])] {
            let cfg = EncoderConfig::new(sr, 7, 1024, TransportType::Raw).unwrap();
            let enc = Encoder::new(cfg).unwrap();
            assert_eq!(enc.audio_specific_config(), want, "{sr}Hz 6.1 ASC");
            assert_eq!(
                (enc.audio_specific_config()[1] >> 3) & 0x0F,
                11,
                "{sr}Hz 6.1 channel configuration"
            );
        }
    }

    /// Deterministic multi-tone + noise programme (same generator shape as
    /// the `rust/tests/cbr.rs` integration matrix, trimmed to unit-test
    /// length): tones at moderate level plus 6 % pseudo-noise exercise
    /// both the clamp (loud frames) and fill (quiet frames) sides of the
    /// CBR budget.
    fn cbr_programme(sr: u32, ch: u32, seconds: usize) -> Vec<i16> {
        let frames = sr as usize * seconds;
        let mut out = vec![0i16; frames * ch as usize];
        let mut seed: u32 = 0x1234_5678 ^ sr ^ (ch << 16);
        let mut rnd = move || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            ((seed >> 16) as i32) - 32768
        };
        for i in 0..frames {
            let t = i as f64 / sr as f64;
            for c in 0..ch as usize {
                let f = 220.0 + 110.0 * c as f64;
                let s = (t * f * std::f64::consts::TAU).sin() * 9000.0
                    + (t * (f * 2.76) * std::f64::consts::TAU).sin() * 4500.0
                    + (t * 347.0 * std::f64::consts::TAU).sin() * 3000.0
                    + rnd() as f64 * 0.06;
                let env = 0.75 + 0.25 * (t * 1.7).sin();
                out[i * ch as usize + c] = (s * env).clamp(-32767.0, 32767.0) as i16;
            }
        }
        out
    }

    /// Encode `pcm` in CBR mode and return (delivered bit/s, bytes, frames).
    /// Delivered rate is over emitted frames (input + flush delay frames,
    /// each budgeted at the target), matching `rust/tests/cbr.rs`.
    fn encode_cbr(sr: u32, ch: u32, bitrate_bps: u32, engine: PsyEngineKind, pcm: &[i16]) -> f64 {
        let cfg = EncoderConfig::new_cbr(sr, ch, 1024, TransportType::Adts, bitrate_bps)
            .unwrap()
            .with_psy_engine(engine);
        let mut enc = Encoder::new(cfg).unwrap();
        assert_eq!(
            enc.bitrate_mode(),
            crate::aac_enc::config::BitrateMode::Cbr(bitrate_bps),
            "CBR selection must survive Encoder::new re-validation"
        );
        let mut bytes = 0usize;
        let mut frames = 0usize;
        for f in enc.push(pcm).unwrap() {
            bytes += f.bytes().len();
            frames += 1;
        }
        for f in enc.flush().unwrap() {
            bytes += f.bytes().len();
            frames += 1;
        }
        bytes as f64 * 8.0 / (frames as f64 * 1024.0 / sr as f64)
    }

    #[test]
    fn cbr_delivers_target_within_tolerance_on_both_engines() {
        for engine in [PsyEngineKind::Fpe, PsyEngineKind::Q31] {
            for (sr, ch, bps) in [(48000u32, 2u32, 128_000u32), (44100, 1, 64_000)] {
                let pcm = cbr_programme(sr, ch, 2);
                let delivered = encode_cbr(sr, ch, bps, engine, &pcm);
                let err = (delivered - bps as f64).abs() / bps as f64;
                assert!(
                    err <= 0.05,
                    "{engine:?} {sr}Hz {ch}ch target {bps}: delivered {delivered:.0} ({err:.2}%)"
                );
            }
        }
    }

    #[test]
    fn cbr_silence_is_fill_padded_to_target() {
        // Silence spends almost nothing naturally; CBR must fill-pad
        // frames up to the budget instead of collapsing toward zero.
        let pcm = vec![0i16; 48_000 * 2];
        let delivered = encode_cbr(48000, 1, 96_000, PsyEngineKind::Fpe, &pcm);
        let err = (delivered - 96_000.0).abs() / 96_000.0;
        assert!(err <= 0.05, "silence delivered {delivered:.0} ({err:.2}%)");
    }

    #[test]
    fn cbr_builder_and_constructor_agree_byte_for_byte() {
        let via_ctor = EncoderConfig::new_cbr(48000, 2, 1024, TransportType::Adts, 96_000).unwrap();
        let via_builder = EncoderConfig::new(48000, 2, 1024, TransportType::Adts)
            .unwrap()
            .with_cbr_bitrate(96_000)
            .unwrap();
        assert_eq!(via_ctor, via_builder);
        let pcm = cbr_programme(48000, 2, 1);
        let encode = |cfg: EncoderConfig| {
            let mut enc = Encoder::new(cfg).unwrap();
            let mut out = Vec::new();
            for f in enc.push(&pcm).unwrap() {
                out.extend_from_slice(f.bytes());
            }
            for f in enc.flush().unwrap() {
                out.extend_from_slice(f.bytes());
            }
            out
        };
        assert_eq!(encode(via_ctor), encode(via_builder));
    }

    // M6.0 lifecycle 9+10 + crash policy: mapping table unit coverage.
    // Synthetic outcomes only (no encoder forcing); proves every arm maps.
    #[test]
    fn outcome_mapping_table() {
        // Clean emit.
        let ok = map_outcome(7, Some(vec![0xFF]), None, -1, Vec::new()).unwrap();
        let f = ok.expect("emits");
        assert_eq!(f.frame_index, 7);
        // Crash-marked frame without bytes: discarded. (Bytes with a crash
        // marker plus notes are still discarded below; bytes with a crash
        // marker and no notes — a recovered crash frame — emit, per FDK.)
        for bytes in [None, Some(vec![0xFF])] {
            let err = map_outcome(
                3,
                bytes,
                None,
                0,
                vec!["gain-loop crash recovery (maxSfb reduced) crash=0".to_string()],
            );
            assert!(
                matches!(err, Err(EncodeFailure::CrashedFrame { .. })),
                "crash marker with notes must map to CrashedFrame, got {err:?}"
            );
        }
        // Crash-recovered frame: bytes, no error, no notes — emits.
        let ok = map_outcome(7303, Some(vec![0xFF]), None, 45, Vec::new()).unwrap();
        assert_eq!(ok.expect("crash-recovered frame emits").frame_index, 7303);
        // Notes + bytes without a crash marker are still disqualifying.
        let err = map_outcome(
            3,
            Some(vec![0xFF]),
            None,
            -1,
            vec!["unexpected note".to_string()],
        );
        assert!(
            matches!(err, Err(EncodeFailure::CrashedFrame { .. })),
            "notes with bytes must never emit, got {err:?}"
        );
        // Typed QC error.
        let err = map_outcome(
            0,
            None,
            Some(StepError::Qc(QcError::QuantError)),
            -1,
            vec!["qc error".to_string()],
        );
        assert!(
            matches!(err, Err(EncodeFailure::QcFailed(_))),
            "qc, got {err:?}"
        );
        // Typed frame error.
        let err = map_outcome(
            0,
            None,
            Some(StepError::Frame(FrameError::BadFrameLength("x"))),
            -1,
            vec!["raw block".to_string()],
        );
        assert!(
            matches!(err, Err(EncodeFailure::FrameWrite(_))),
            "frame, got {err:?}"
        );
        // Notes-only skip without a crash marker (frontend mismatch,
        // low-overlap).
        let err = map_outcome(5, None, None, -1, vec!["geometry len".to_string()]);
        assert!(
            matches!(err, Err(EncodeFailure::SkippedFrame { .. })),
            "skip, got {err:?}"
        );
        // Hypothetical bytes + typed error (no current path produces this):
        // fail closed, never emit.
        let err = map_outcome(
            0,
            Some(vec![0xFF]),
            Some(StepError::Qc(QcError::BitresTooLow)),
            -1,
            Vec::new(),
        );
        assert!(err.is_err(), "bytes+error must never emit");
    }

    // Frame indices count every attempted frame in order.
    #[test]
    fn frame_indices_are_sequential() {
        let mut enc = Encoder::new(mono48()).unwrap();
        let mut idx = 0u32;
        for f in enc.push(&vec![0i16; 5000]).unwrap() {
            assert_eq!(f.frame_index, idx);
            idx += 1;
        }
        for f in enc.flush().unwrap() {
            assert_eq!(f.frame_index, idx);
            idx += 1;
        }
        assert_eq!(idx, 7, "5000 samples + delay pad at 48k mono");
    }

    #[test]
    fn frame_failure_display_and_source_preserve_cause() {
        use std::error::Error as _;

        let qc = EncodeError::FrameFailed {
            frame_index: 42,
            completed_before: 1,
            kind: EncodeFailure::QcFailed(QcError::BitresTooLow),
        };
        let text = qc.to_string();
        assert!(text.contains("frame 42"), "{text}");
        assert!(text.contains("bit reservoir is too small"), "{text}");
        let kind = qc.source().expect("frame error source");
        assert!(kind.to_string().contains("rate-control failure"), "{kind}");
        assert!(
            kind.source()
                .expect("QC error source")
                .to_string()
                .contains("bit reservoir"),
            "QC source must be preserved"
        );

        let frame = EncodeError::FrameFailed {
            frame_index: 7,
            completed_before: 0,
            kind: EncodeFailure::FrameWrite(FrameError::BadFrameLength("test")),
        };
        assert!(
            frame.to_string().contains("bad frame length: test"),
            "{frame}"
        );
    }

    #[test]
    fn raw_payload_borrows_bytes_after_adts_header() {
        let mut enc = Encoder::new(stereo48()).unwrap();
        let frames = enc.push(&vec![0i16; 4096]).unwrap();
        assert_eq!(frames.len(), 2);

        let mut payload_total = 0;
        let mut adts_total = 0;
        for frame in &frames {
            let payload = frame.raw_payload().unwrap();
            assert_eq!(payload, &frame.bytes[ADTS_HEADER_BYTES..]);
            assert_eq!(
                payload.as_ptr(),
                frame.bytes[ADTS_HEADER_BYTES..].as_ptr(),
                "payload must be a borrowed view, not a copy"
            );
            assert!(!payload.is_empty());
            payload_total += payload.len();
            adts_total += frame.bytes.len();
        }
        assert_eq!(payload_total + ADTS_HEADER_BYTES * frames.len(), adts_total);
    }

    #[test]
    fn raw_payload_rejects_malformed_frames() {
        let mut enc = Encoder::new(mono48()).unwrap();
        let valid = enc.push(&vec![0i16; 2048]).unwrap().remove(0);

        let mut header_only = valid.clone();
        header_only.bytes.truncate(ADTS_HEADER_BYTES);
        assert!(matches!(
            header_only.raw_payload(),
            Err(AdtsError::MalformedFrame(_))
        ));

        let mut truncated = valid.clone();
        truncated.bytes.pop();
        assert!(matches!(
            truncated.raw_payload(),
            Err(AdtsError::MalformedFrame(_))
        ));

        let mut bad_sync = valid.clone();
        bad_sync.bytes[0] = 0;
        assert!(matches!(
            bad_sync.raw_payload(),
            Err(AdtsError::MalformedFrame("bad syncword"))
        ));

        let mut crc = valid.clone();
        crc.bytes[1] &= !0x01;
        // Claiming protection_absent = 0 without a valid crc_check (the old
        // payload bytes are not a CRC) must be rejected.
        assert!(matches!(
            crc.raw_payload(),
            Err(AdtsError::MalformedFrame("ADTS crc_check mismatch"))
        ));

        let mut profile = valid.clone();
        profile.bytes[2] &= 0x3F;
        assert!(matches!(
            profile.raw_payload(),
            Err(AdtsError::MalformedFrame("not AAC-LC profile"))
        ));

        let mut blocks = valid.clone();
        blocks.bytes[6] |= 0x01;
        assert!(matches!(
            blocks.raw_payload(),
            Err(AdtsError::MalformedFrame(_))
        ));

        assert!(valid.raw_payload().is_ok());
    }

    // M6.0 lifecycle 9+10 at the encoder level: the terminal state rejects all
    // further use and never resumes. The failure->poison transition itself is
    // one unconditional assignment in `emit_frames`; no deterministic live
    // trigger exists (M5.g/M5.h prove crash/retry never fire on the corpus),
    // so the state is entered here directly rather than via a production hook.
    #[test]
    fn poisoned_encoder_rejects_all_operations() {
        let mut enc = Encoder::new(stereo48()).unwrap();
        enc.state = Lifecycle::Poisoned;
        assert!(enc.is_finished(), "poisoned counts as finished");
        assert!(matches!(enc.push(&[0i16; 4]), Err(EncodeError::Poisoned)));
        assert!(matches!(enc.flush(), Err(EncodeError::Poisoned)));
        assert!(enc.is_finished(), "failed calls must not clear poisoning");
    }

    // M6.3 Scope C: push-time terminal failure through the real `emit_frames`
    // path, via the test-only injection seam (compiled out of production).
    #[test]
    fn push_failure_poisons_and_discards_in_call_frames() {
        let mut enc = Encoder::new(mono48()).unwrap();
        // 4096 samples = 4 complete frames in one call; fail the third.
        enc.inject_failure(
            2,
            EncodeFailure::CrashedFrame {
                notes: vec!["injected".to_string()],
            },
        );
        match enc.push(&vec![0i16; 4096]) {
            Err(EncodeError::FrameFailed {
                frame_index,
                completed_before,
                kind,
            }) => {
                assert_eq!(frame_index, 2);
                assert_eq!(
                    completed_before, 2,
                    "frames completed earlier in the call are counted"
                );
                assert!(matches!(kind, EncodeFailure::CrashedFrame { .. }));
            }
            other => panic!("expected FrameFailed, got {other:?}"),
        }
        assert!(enc.is_finished(), "terminal failure poisons");
        assert!(
            matches!(enc.push(&[0i16; 4]), Err(EncodeError::Poisoned)),
            "later pushes must not resume encoding"
        );
        assert!(matches!(enc.flush(), Err(EncodeError::Poisoned)));
    }

    // M6.3 Scope C: flush-time terminal failure, same real path as push.
    #[test]
    fn flush_failure_poisons_and_emits_nothing() {
        let mut enc = Encoder::new(mono48()).unwrap();
        // 1500 samples: one frame now, 476 buffered; the first flush frame is
        // stream frame 1.
        assert_eq!(enc.push(&vec![0i16; 1500]).unwrap().len(), 1);
        enc.inject_failure(1, EncodeFailure::QcFailed(QcError::BitresTooLow));
        match enc.flush() {
            Err(EncodeError::FrameFailed {
                frame_index,
                completed_before,
                kind,
            }) => {
                assert_eq!(frame_index, 1);
                assert_eq!(completed_before, 0);
                assert!(matches!(kind, EncodeFailure::QcFailed(_)));
            }
            other => panic!("expected FrameFailed, got {other:?}"),
        }
        assert!(enc.is_finished(), "flush failure poisons");
        assert!(matches!(enc.push(&[0i16; 4]), Err(EncodeError::Poisoned)));
        assert!(matches!(enc.flush(), Err(EncodeError::Poisoned)));
    }

    // VBR profiles: default is VBR-6, explicit selection works for all six.
    #[test]
    fn default_profile_is_vbr6() {
        use crate::aac_enc::config::VbrMode;
        let cfg = EncoderConfig::new(48000, 2, 1024, TransportType::Adts).unwrap();
        assert_eq!(cfg.vbr_mode(), VbrMode::Vbr6);
        assert_eq!(EncoderConfig::stereo_48k_adts().vbr_mode(), VbrMode::Vbr6);
        let enc = Encoder::new(cfg).unwrap();
        assert_eq!(enc.vbr_mode(), VbrMode::Vbr6);
        // Encode smoke: mono + stereo silence must succeed on the default.
        for (sr, ch) in [(44100, 1), (44100, 2), (48000, 1), (48000, 2)] {
            let cfg = EncoderConfig::new(sr, ch, 1024, TransportType::Adts).unwrap();
            let mut enc = Encoder::new(cfg).unwrap();
            let n = 2048 * ch as usize;
            for f in enc.push(&vec![0i16; n]).unwrap() {
                assert_adts(&f);
            }
            for f in enc.flush().unwrap() {
                assert_adts(&f);
            }
            assert!(enc.is_finished());
        }
    }

    #[test]
    fn all_profiles_encode_mono_and_stereo() {
        use crate::aac_enc::config::{VbrMode, FRAME_LENGTH};
        // Representative PCM: silence + sine-ish ramp (deterministic, no fixtures).
        for mode in VbrMode::ALL {
            for (sr, ch) in [(44100u32, 1u32), (44100, 2), (48000, 1), (48000, 2)] {
                let cfg =
                    EncoderConfig::new_with_mode(sr, ch, FRAME_LENGTH, TransportType::Adts, mode)
                        .unwrap();
                let mut enc = Encoder::new(cfg).unwrap();
                assert_eq!(enc.vbr_mode(), mode, "{mode} at {sr}/{ch}");
                // 3000 samples per channel: partial + full frames + flush tail.
                let total = 3000 * ch as usize;
                let mut pcm = Vec::with_capacity(total);
                for i in 0..3000 {
                    let s = ((i as f32 * 0.1).sin() * 8000.0) as i16;
                    for _ in 0..ch {
                        pcm.push(s);
                    }
                }
                let mut count = 0u32;
                for f in enc.push(&pcm).unwrap() {
                    assert_adts(&f);
                    // VBR fullness signal 0x7FF: low 5 bits of byte 5 and byte 6 == 0xFC.
                    assert_eq!(f.bytes[5] & 0x1F, 0x1F, "{mode} VBR fullness hi");
                    assert_eq!(f.bytes[6], 0xFC, "{mode} VBR fullness lo");
                    assert_eq!(f.frame_index, count, "{mode} order");
                    count += 1;
                }
                for f in enc.flush().unwrap() {
                    assert_adts(&f);
                    assert_eq!(f.frame_index, count, "{mode} flush order");
                    count += 1;
                }
                assert!(count >= 3, "{mode} at {sr}/{ch} emitted {count} frames");
                assert!(enc.is_finished());
            }
        }
    }

    #[test]
    fn vbr5_baseline_unchanged_and_vbr6_differs_only_in_bandwidth() {
        use crate::aac_enc::config::{VbrMode, FRAME_LENGTH};
        let vbr5 = EncoderConfig::new_with_mode(
            48000,
            2,
            FRAME_LENGTH,
            TransportType::Adts,
            VbrMode::Vbr5,
        )
        .unwrap();
        let vbr6 = EncoderConfig::new_with_mode(
            48000,
            2,
            FRAME_LENGTH,
            TransportType::Adts,
            VbrMode::Vbr6,
        )
        .unwrap();
        assert_eq!(vbr5.nominal_bitrate(), 192_000);
        assert_eq!(vbr6.nominal_bitrate(), 192_000);
        assert_eq!(vbr5.vbr_qual_factor(), vbr6.vbr_qual_factor());
        assert_eq!(vbr5.vbr_qual_q31(), vbr6.vbr_qual_q31());
        assert_eq!(vbr5.effective_bandwidth_hz(), 19293);
        assert_eq!(vbr6.effective_bandwidth_hz(), 20_000);
        // Afterburner is unconditionally on and PNS effectively off for every
        // VBR profile by construction: no config knob exists, and the driver
        // always passes NO_NOISE_PNS with invQuant=2. This is asserted
        // structurally here (config surface has no afterburner/PNS fields).
        for mode in VbrMode::ALL {
            let stereo =
                EncoderConfig::new_with_mode(48000, 2, FRAME_LENGTH, TransportType::Adts, mode)
                    .unwrap();
            let mono =
                EncoderConfig::new_with_mode(48000, 1, FRAME_LENGTH, TransportType::Adts, mode)
                    .unwrap();
            // Nominal derivation respects mono/stereo distinction.
            assert_eq!(
                stereo.nominal_bitrate(),
                mode.profile().stereo_total_bitrate()
            );
            assert_eq!(mono.nominal_bitrate(), mode.profile().mono_bitrate());
        }
    }

    #[test]
    fn vbr6_bandwidth_propagates_to_psy_and_qc() {
        use crate::aac_enc::config::{VbrMode, FRAME_LENGTH};
        use crate::aac_enc::psy::PsyTables;
        use crate::aac_enc::psy_config::load_cfg_for_profile;
        use crate::aac_enc::rate::{calc_bits_per_frame, derive_qc_init};
        // Stereo 48 kHz: VBR-5 vs VBR-6 share bitrates, differ in bandwidth.
        for mode in [VbrMode::Vbr5, VbrMode::Vbr6] {
            let cfg =
                EncoderConfig::new_with_mode(48000, 2, FRAME_LENGTH, TransportType::Adts, mode)
                    .unwrap();
            // Config-level bandwidth is the profile value (clamp inactive).
            assert_eq!(cfg.effective_bandwidth_hz(), mode.profile().bandwidth_hz());
        }
        let vbr5 = EncoderConfig::new_with_mode(
            48000,
            2,
            FRAME_LENGTH,
            TransportType::Adts,
            VbrMode::Vbr5,
        )
        .unwrap();
        let vbr6 = EncoderConfig::new_with_mode(
            48000,
            2,
            FRAME_LENGTH,
            TransportType::Adts,
            VbrMode::Vbr6,
        )
        .unwrap();
        // QC init: average/max/min identical (same bitrate), meanPe differs
        // (bandwidth-derived). This distinguishes config validation from
        // spectral-output claims: it proves the bandwidth reaches the
        // rate-control path, not that output contains energy at 20 kHz.
        let avg5 = calc_bits_per_frame(192_000, 1024, 48000);
        let avg6 = calc_bits_per_frame(192_000, 1024, 48000);
        assert_eq!(avg5, avg6);
        let qc5 = derive_qc_init(
            192_000,
            avg5,
            2,
            2,
            48000,
            vbr5.effective_bandwidth_hz() as i32,
            1024,
        );
        let qc6 = derive_qc_init(
            192_000,
            avg6,
            2,
            2,
            48000,
            vbr6.effective_bandwidth_hz() as i32,
            1024,
        );
        assert_eq!(qc5.average_bits, qc6.average_bits);
        assert_eq!(qc5.max_bits, qc6.max_bits);
        assert_eq!(qc5.min_bits, qc6.min_bits);
        assert_eq!(qc5.bit_res, qc6.bit_res);
        assert_eq!(qc5.bit_res_mode, qc6.bit_res_mode);
        assert_ne!(qc5.mean_pe, qc6.mean_pe, "meanPe must reflect bandwidth");
        // Psy tables: SFB geometry reflects bandwidth; TNS/allowIS shared
        // behaviour preserved. VBR-5/VBR-6 share per-channel bitrates by
        // Ferrite definition, so both resolve to the same committed
        // snapshots (profile-keyed, no fallback).
        let ((snap5_long, _), (snap5_short, _)) =
            load_cfg_for_profile(48000, VbrMode::Vbr5.profile(), false);
        let ((snap6_long, _), (snap6_short, _)) =
            load_cfg_for_profile(48000, VbrMode::Vbr6.profile(), false);
        let t5 = PsyTables::for_rate(
            48000,
            96_000,
            192_000,
            vbr5.effective_bandwidth_hz(),
            snap5_long.min_snr_ld.clone(),
            snap5_short.min_snr_ld.clone(),
        )
        .unwrap();
        let t6 = PsyTables::for_rate(
            48000,
            96_000,
            192_000,
            vbr6.effective_bandwidth_hz(),
            snap6_long.min_snr_ld.clone(),
            snap6_short.min_snr_ld.clone(),
        )
        .unwrap();
        // Bandwidth moves the low-pass line and active count; spreading/TNS
        // order/coefRes are shared.
        assert_ne!(
            t5.long_cfg.lowpass_line(),
            t6.long_cfg.lowpass_line(),
            "long lowpass must differ"
        );
        assert_ne!(
            t5.long_cfg.sfb_active(),
            t6.long_cfg.sfb_active(),
            "long active must differ (45 vs 46 at 48 kHz)"
        );
        assert_eq!(t5.long_cfg.allow_ms(), t6.long_cfg.allow_ms());
        assert_eq!(t5.long_cfg.allow_is(), t6.long_cfg.allow_is());
        assert_eq!(t5.tns_long.max_order, t6.tns_long.max_order);
        assert_eq!(t5.tns_long.coef_res, t6.tns_long.coef_res);
    }

    /// Encode one PCM buffer through the production `Encoder` with `config`.
    fn encode_all(config: EncoderConfig, interleaved: &[i16]) -> Vec<u8> {
        let mut enc = Encoder::new(config).expect("encoder");
        let mut out = Vec::new();
        for frame in enc.push(interleaved).expect("push") {
            assert_adts(&frame);
            out.extend_from_slice(&frame.bytes);
        }
        for frame in enc.flush().expect("flush") {
            assert_adts(&frame);
            out.extend_from_slice(&frame.bytes);
        }
        assert!(enc.is_finished());
        out
    }

    /// OD-12 promotion (2 December 2026): the production default is FPE, and
    /// both lanes stay explicitly selectable end to end through `Encoder`.
    ///
    /// The test is behavioural on purpose: `Encoder::new` used to rebuild its
    /// config from the constructor default, which discarded the caller's
    /// `with_psy_engine` choice. Comparing bytes proves the selected lane
    /// actually reaches the encoder, not just the config struct.
    #[test]
    fn default_engine_is_fpe_and_both_lanes_are_explicitly_selectable() {
        let pcm = crate::aac_enc::testdata::fixture_samples("sine-stereo");
        assert_eq!(pcm.len(), 2, "sine-stereo is stereo");
        let mut interleaved = Vec::with_capacity(pcm[0].len() * 2);
        for (i, _) in pcm[0].iter().enumerate() {
            interleaved.extend(pcm.iter().map(|channel| channel[i]));
        }

        let base = stereo48();
        let default = encode_all(base, &interleaved);
        let explicit_fpe = encode_all(base.with_psy_engine(PsyEngineKind::Fpe), &interleaved);
        let explicit_q31 = encode_all(base.with_psy_engine(PsyEngineKind::Q31), &interleaved);

        assert_eq!(
            default, explicit_fpe,
            "the default configuration must resolve to the FPE lane"
        );
        assert_ne!(
            default, explicit_q31,
            "explicit Q31 must select the other lane, not the default"
        );
        assert_ne!(
            explicit_fpe, explicit_q31,
            "the two lanes must remain distinguishable"
        );
    }

    // ---- Additive reuse API (`push_into`/`flush_into`/`AdtsBuffer`) ----

    /// Deterministic non-trivial programme: per-channel pseudo-noise mixed
    /// with a sine, so frames exercise window switching and real payloads.
    fn pattern_pcm(per_channel: usize, channels: usize) -> Vec<i16> {
        let mut pcm = Vec::with_capacity(per_channel * channels);
        for t in 0..per_channel {
            for ch in 0..channels {
                let noise = ((((t.wrapping_mul(1103515245).wrapping_add(12345 + ch * 7919)) >> 16)
                    & 0x7FFF) as i16)
                    - 0x1000;
                let tone = ((t as f32 * 0.05 + ch as f32).sin() * 4000.0) as i16;
                pcm.push(noise.wrapping_add(tone));
            }
        }
        pcm
    }

    fn cfg_for(sr: u32, ch: u32, engine: PsyEngineKind) -> EncoderConfig {
        EncoderConfig::new(sr, ch, 1024, TransportType::Adts)
            .unwrap()
            .with_psy_engine(engine)
    }

    /// Slice buffered ADTS bytes by frame lengths (test-side mirror of the
    /// documented caller contract).
    fn split_frames<'a>(bytes: &'a [u8], lengths: &[usize]) -> Vec<&'a [u8]> {
        let mut out = Vec::with_capacity(lengths.len());
        let mut offset = 0;
        for &len in lengths {
            out.push(&bytes[offset..offset + len]);
            offset += len;
        }
        assert_eq!(offset, bytes.len(), "lengths must tile the buffer");
        out
    }

    // Byte-identical parity: push/flush vs push_into/flush_into across the
    // full validated matrix on both engines, fed in frame-unaligned chunks.
    #[test]
    fn into_matches_push_flush_across_matrix() {
        for engine in [PsyEngineKind::Fpe, PsyEngineKind::Q31] {
            for (sr, ch) in [(44100u32, 1usize), (44100, 2), (48000, 1), (48000, 2)] {
                let ctx = format!("{engine:?} {sr}Hz {ch}ch");
                let pcm = pattern_pcm(5000, ch);
                let chunk = 333 * ch;

                let mut reference = Encoder::new(cfg_for(sr, ch as u32, engine)).unwrap();
                let mut want_frames: Vec<AdtsFrame> = Vec::new();
                for part in pcm.chunks(chunk) {
                    want_frames.extend(reference.push(part).unwrap());
                }
                want_frames.extend(reference.flush().unwrap());
                assert!(reference.is_finished(), "{ctx}");

                let mut into = Encoder::new(cfg_for(sr, ch as u32, engine)).unwrap();
                let mut out: Vec<u8> = Vec::new();
                let mut lengths: Vec<usize> = Vec::new();
                let mut appended = 0usize;
                for part in pcm.chunks(chunk) {
                    appended += into.push_into(part, &mut out, &mut lengths).unwrap();
                }
                appended += into.flush_into(&mut out, &mut lengths).unwrap();
                assert!(into.is_finished(), "{ctx}");

                assert_eq!(appended, want_frames.len(), "{ctx}: frame count");
                assert_eq!(
                    lengths,
                    want_frames
                        .iter()
                        .map(|f| f.bytes.len())
                        .collect::<Vec<_>>(),
                    "{ctx}: frame boundaries"
                );
                let got_frames = split_frames(&out, &lengths);
                for (i, (got, want)) in got_frames.iter().zip(&want_frames).enumerate() {
                    assert_eq!(*got, want.bytes.as_slice(), "{ctx} frame {i}: bytes");
                    assert_adts(want);
                    // Raw-payload access for muxing: buffer slice after the
                    // header equals AdtsFrame::raw_payload on the reference.
                    assert_eq!(
                        &got[ADTS_HEADER_BYTES..],
                        want.raw_payload().unwrap(),
                        "{ctx} frame {i}: raw payload"
                    );
                }
            }
        }
    }

    // Append semantics: successive calls accumulate; clearing both buffers
    // and reusing them reproduces a fresh-buffer stream byte-for-byte.
    #[test]
    fn into_appends_across_calls_and_reuse_after_clear_matches_fresh() {
        let pcm = pattern_pcm(4096, 1);
        let mut enc = Encoder::new(mono48()).unwrap();
        let mut out: Vec<u8> = Vec::new();
        let mut lengths: Vec<usize> = Vec::new();
        assert_eq!(
            enc.push_into(&pcm[..2048], &mut out, &mut lengths).unwrap(),
            2
        );
        assert_eq!(
            enc.push_into(&pcm[2048..], &mut out, &mut lengths).unwrap(),
            2
        );
        assert_eq!(lengths.len(), 4);
        let first_stream = out.clone();
        enc.flush_into(&mut out, &mut lengths).unwrap();

        // Fresh reference buffers, single-push feeding.
        let mut fresh = Encoder::new(mono48()).unwrap();
        let mut want: Vec<u8> = Vec::new();
        let mut want_lengths: Vec<usize> = Vec::new();
        for f in fresh.push(&pcm).unwrap() {
            want_lengths.push(f.bytes.len());
            want.extend_from_slice(&f.bytes);
        }
        for f in fresh.flush().unwrap() {
            want_lengths.push(f.bytes.len());
            want.extend_from_slice(&f.bytes);
        }
        // The pre-flush prefix appended by two calls is the reference prefix.
        assert_eq!(
            &first_stream,
            &want[..first_stream.len()],
            "split into-calls must prefix-match a single push"
        );

        // Reuse after clear: a new stream into the same buffers (cleared)
        // is byte-identical to the fresh-buffer result obtained above.
        out.clear();
        lengths.clear();
        let mut again = Encoder::new(mono48()).unwrap();
        again.push_into(&pcm, &mut out, &mut lengths).unwrap();
        again.flush_into(&mut out, &mut lengths).unwrap();
        assert_eq!(out, want, "cleared reuse must reproduce the fresh stream");
        assert_eq!(lengths, want_lengths);
    }

    // Empty input, unaligned input, and lifecycle/poisoned states must
    // leave caller buffers untouched (exactly as push leaves no residue).
    #[test]
    fn into_errors_leave_buffers_untouched() {
        let mut enc = Encoder::new(stereo48()).unwrap();
        let mut out = vec![0xEEu8; 3];
        let mut lengths = vec![3usize];
        assert_eq!(enc.push_into(&[], &mut out, &mut lengths).unwrap(), 0);
        assert_eq!(out, [0xEE; 3]);
        assert_eq!(lengths, [3]);
        assert!(matches!(
            enc.push_into(&[0i16; 3], &mut out, &mut lengths),
            Err(EncodeError::UnalignedInput {
                len: 3,
                channels: 2
            })
        ));
        assert_eq!(out, [0xEE; 3], "unaligned input must not append");
        assert_eq!(lengths, [3]);
        assert!(!enc.is_finished(), "unaligned input is recoverable");
        // Retry with aligned input after clearing the sentinels.
        out.clear();
        lengths.clear();
        assert_eq!(
            enc.push_into(&vec![0i16; 2048], &mut out, &mut lengths)
                .unwrap(),
            1
        );

        // After flush_into, both into-methods reject with AlreadyFinished.
        let snapshot = (out.clone(), lengths.clone());
        enc.flush_into(&mut out, &mut lengths).unwrap();
        assert!(enc.is_finished());
        let after_flush = (out.clone(), lengths.clone());
        assert!(matches!(
            enc.push_into(&[0i16; 2], &mut out, &mut lengths),
            Err(EncodeError::AlreadyFinished)
        ));
        assert!(matches!(
            enc.flush_into(&mut out, &mut lengths),
            Err(EncodeError::AlreadyFinished)
        ));
        assert_eq!((out.clone(), lengths.clone()), after_flush);
        assert_ne!(after_flush, snapshot, "flush must have appended");

        // Poisoned encoder: both into-methods reject, buffers untouched.
        let mut poisoned = Encoder::new(mono48()).unwrap();
        poisoned.state = Lifecycle::Poisoned;
        let mut p_out = vec![0x11u8; 2];
        let mut p_lengths = vec![2usize];
        assert!(matches!(
            poisoned.push_into(&[0i16; 4], &mut p_out, &mut p_lengths),
            Err(EncodeError::Poisoned)
        ));
        assert!(matches!(
            poisoned.flush_into(&mut p_out, &mut p_lengths),
            Err(EncodeError::Poisoned)
        ));
        assert_eq!(p_out, [0x11; 2]);
        assert_eq!(p_lengths, [2]);
    }

    // Terminal failure mid-call: buffers restored to entry state (in-call
    // frames discarded, counted in completed_before), encoder poisoned —
    // the push contract, transactionally applied to the caller buffers.
    #[test]
    fn into_push_failure_restores_buffers_and_poisons() {
        let mut enc = Encoder::new(mono48()).unwrap();
        enc.inject_failure(
            2,
            EncodeFailure::CrashedFrame {
                notes: vec!["injected".to_string()],
            },
        );
        // Pre-existing buffered content must survive the failed call.
        let mut out = vec![0xEEu8; 5];
        let mut lengths = vec![5usize];
        match enc.push_into(&vec![0i16; 4096], &mut out, &mut lengths) {
            Err(EncodeError::FrameFailed {
                frame_index,
                completed_before,
                ..
            }) => {
                assert_eq!(frame_index, 2);
                assert_eq!(completed_before, 2, "two frames completed, then discarded");
            }
            other => panic!("expected FrameFailed, got {other:?}"),
        }
        assert_eq!(out, [0xEE; 5], "failed call must append nothing net");
        assert_eq!(lengths, [5]);
        assert!(enc.is_finished(), "terminal failure poisons");
        assert!(matches!(
            enc.push_into(&[0i16; 4], &mut out, &mut lengths),
            Err(EncodeError::Poisoned)
        ));
        assert!(matches!(
            enc.flush_into(&mut out, &mut lengths),
            Err(EncodeError::Poisoned)
        ));
    }

    #[test]
    fn into_flush_failure_restores_buffers_and_poisons() {
        let mut enc = Encoder::new(mono48()).unwrap();
        let mut out: Vec<u8> = Vec::new();
        let mut lengths: Vec<usize> = Vec::new();
        // 1500 samples: one frame now, 476 buffered for flush.
        assert_eq!(
            enc.push_into(&vec![0i16; 1500], &mut out, &mut lengths)
                .unwrap(),
            1
        );
        let before = (out.clone(), lengths.clone());
        enc.inject_failure(1, EncodeFailure::QcFailed(QcError::BitresTooLow));
        match enc.flush_into(&mut out, &mut lengths) {
            Err(EncodeError::FrameFailed {
                frame_index,
                completed_before,
                ..
            }) => {
                assert_eq!(frame_index, 1);
                assert_eq!(completed_before, 0);
            }
            other => panic!("expected FrameFailed, got {other:?}"),
        }
        assert_eq!(
            (out, lengths),
            before,
            "failed flush must restore the pre-call buffers"
        );
        assert!(enc.is_finished(), "flush failure poisons");
    }

    // AdtsBuffer: bundled buffers slice into exactly the push/flush frames
    // and payloads; clear() resets content but retains capacity.
    #[test]
    fn adts_buffer_matches_push_and_clear_retains_capacity() {
        let pcm = pattern_pcm(5000, 2);
        let mut reference = Encoder::new(stereo48()).unwrap();
        let mut want: Vec<AdtsFrame> = Vec::new();
        for part in pcm.chunks(333 * 2) {
            want.extend(reference.push(part).unwrap());
        }
        want.extend(reference.flush().unwrap());

        let mut enc = Encoder::new(stereo48()).unwrap();
        let mut buf = AdtsBuffer::with_capacity(4096, 16);
        assert!(buf.byte_capacity() >= 4096);
        assert!(buf.frame_capacity() >= 16);
        let mut appended = 0;
        for part in pcm.chunks(333 * 2) {
            appended += enc.push_into_buffer(part, &mut buf).unwrap();
        }
        appended += enc.flush_into_buffer(&mut buf).unwrap();
        assert_eq!(appended, want.len());
        assert_eq!(buf.frame_count(), want.len());
        assert_eq!(buf.frame_lengths().iter().sum::<usize>(), buf.bytes().len());
        for (got, want_frame) in buf.frames().zip(&want) {
            assert_eq!(got, want_frame.bytes.as_slice());
        }
        for (payload, want_frame) in buf.raw_payloads().zip(&want) {
            assert_eq!(payload, want_frame.raw_payload().unwrap());
        }
        let (bytes_cap, frames_cap) = (buf.byte_capacity(), buf.frame_capacity());
        buf.clear();
        assert!(buf.is_empty());
        assert!(buf.bytes().is_empty() && buf.frame_lengths().is_empty());
        assert_eq!(
            buf.byte_capacity(),
            bytes_cap,
            "clear retains byte capacity"
        );
        assert_eq!(
            buf.frame_capacity(),
            frames_cap,
            "clear retains frame capacity"
        );
    }

    // Steady-state reuse: after warm-up (and a one-time reserve), clearing
    // and refilling the caller buffers performs zero reallocations.
    #[test]
    fn into_output_buffers_do_not_reallocate_in_steady_state() {
        let chunk = pattern_pcm(1024, 2); // exactly one stereo frame per call
        let mut enc = Encoder::new(stereo48()).unwrap();
        let mut out: Vec<u8> = Vec::new();
        let mut lengths: Vec<usize> = Vec::new();
        out.reserve(8192);
        lengths.reserve(64);
        // Warm-up: encoder scratch and buffer growth settle here.
        for _ in 0..8 {
            assert_eq!(enc.push_into(&chunk, &mut out, &mut lengths).unwrap(), 1);
            out.clear();
            lengths.clear();
        }
        let (out_ptr, out_cap, len_ptr, len_cap) = (
            out.as_ptr(),
            out.capacity(),
            lengths.as_ptr(),
            lengths.capacity(),
        );
        assert!(out_cap >= 8192 && len_cap >= 64, "pre-sized capacities");
        for _ in 0..32 {
            assert_eq!(enc.push_into(&chunk, &mut out, &mut lengths).unwrap(), 1);
            assert_eq!(out.as_ptr(), out_ptr, "byte buffer reallocated");
            assert_eq!(out.capacity(), out_cap, "byte buffer grew");
            assert_eq!(lengths.as_ptr(), len_ptr, "length buffer reallocated");
            assert_eq!(lengths.capacity(), len_cap, "length buffer grew");
            out.clear();
            lengths.clear();
        }
    }

    // ---- Additive f32 input (`push_f32`/`push_f32_into`/`push_f32_into_buffer`) ----

    /// Quantized conversion used by the equivalence tests: every `i16`
    /// value is exact in `f32` after scaling by `1/32768`, and the
    /// documented `f32` conversion inverts it exactly (pinned for all
    /// values in `pcm::tests::f32_sample_conversion_roundtrips_every_i16`).
    fn to_f32_pcm(pcm: &[i16]) -> Vec<f32> {
        pcm.iter().map(|&s| s as f32 / 32768.0).collect()
    }

    /// Encode `pcm` through `push_into_buffer`/`flush_into_buffer` in the
    /// given per-channel chunk schedule (cycled). Returns the flat bytes
    /// and frame lengths.
    fn encode_i16_buffer(
        cfg: EncoderConfig,
        pcm: &[i16],
        chunks: &[usize],
    ) -> (Vec<u8>, Vec<usize>) {
        let channels = cfg.channels() as usize;
        let mut enc = Encoder::new(cfg).unwrap();
        let mut buf = AdtsBuffer::new();
        let mut pos = 0usize;
        let mut ci = 0usize;
        while pos < pcm.len() {
            let take = (chunks[ci % chunks.len()] * channels).min(pcm.len() - pos);
            assert!(take > 0, "chunking stalled");
            enc.push_into_buffer(&pcm[pos..pos + take], &mut buf)
                .unwrap();
            pos += take;
            ci += 1;
        }
        enc.flush_into_buffer(&mut buf).unwrap();
        assert!(enc.is_finished());
        (buf.bytes().to_vec(), buf.frame_lengths().to_vec())
    }

    /// `f32` twin of [`encode_i16_buffer`].
    fn encode_f32_buffer(
        cfg: EncoderConfig,
        pcm: &[f32],
        chunks: &[usize],
    ) -> (Vec<u8>, Vec<usize>) {
        let channels = cfg.channels() as usize;
        let mut enc = Encoder::new(cfg).unwrap();
        let mut buf = AdtsBuffer::new();
        let mut pos = 0usize;
        let mut ci = 0usize;
        while pos < pcm.len() {
            let take = (chunks[ci % chunks.len()] * channels).min(pcm.len() - pos);
            assert!(take > 0, "chunking stalled");
            enc.push_f32_into_buffer(&pcm[pos..pos + take], &mut buf)
                .unwrap();
            pos += take;
            ci += 1;
        }
        enc.flush_into_buffer(&mut buf).unwrap();
        assert!(enc.is_finished());
        (buf.bytes().to_vec(), buf.frame_lengths().to_vec())
    }

    // Byte-identical parity: i16 vs f32 (quantized) across the full
    // validated matrix on both engines, fed in frame-unaligned chunks.
    #[test]
    fn f32_into_buffer_matches_i16_across_matrix() {
        for engine in [PsyEngineKind::Fpe, PsyEngineKind::Q31] {
            for (sr, ch) in [(44100u32, 1usize), (44100, 2), (48000, 1), (48000, 2)] {
                let ctx = format!("{engine:?} {sr}Hz {ch}ch");
                let pcm = pattern_pcm(5000, ch);
                let f32_pcm = to_f32_pcm(&pcm);
                let want = encode_i16_buffer(cfg_for(sr, ch as u32, engine), &pcm, &[333]);
                let got = encode_f32_buffer(cfg_for(sr, ch as u32, engine), &f32_pcm, &[333]);
                assert_eq!(got.1, want.1, "{ctx}: frame boundaries");
                assert_eq!(got.0, want.0, "{ctx}: bytes");
            }
        }
    }

    // Byte-identical parity across explicit VBR profiles and CBR targets,
    // with an irregular chunk schedule (1, 1023, 17, 2048 samples/channel).
    #[test]
    fn f32_into_buffer_matches_i16_vbr_and_cbr() {
        use crate::aac_enc::config::VbrMode;
        let chunks = &[1usize, 1023, 17, 2048];
        let configs: Vec<(String, EncoderConfig)> = vec![
            (
                "VBR1 stereo48".to_string(),
                EncoderConfig::new(48000, 2, 1024, TransportType::Adts)
                    .unwrap()
                    .with_vbr_mode(VbrMode::Vbr1),
            ),
            (
                "VBR4 mono44".to_string(),
                EncoderConfig::new(44100, 1, 1024, TransportType::Adts)
                    .unwrap()
                    .with_vbr_mode(VbrMode::Vbr4),
            ),
            (
                "CBR128k stereo48".to_string(),
                EncoderConfig::new_cbr(48000, 2, 1024, TransportType::Adts, 128_000).unwrap(),
            ),
            (
                "CBR64k mono44".to_string(),
                EncoderConfig::new_cbr(44100, 1, 1024, TransportType::Adts, 64_000).unwrap(),
            ),
        ];
        for (ctx, cfg) in configs {
            let ch = cfg.channels() as usize;
            let pcm = pattern_pcm(4096, ch);
            let f32_pcm = to_f32_pcm(&pcm);
            let want = encode_i16_buffer(cfg, &pcm, chunks);
            let got = encode_f32_buffer(cfg, &f32_pcm, chunks);
            assert_eq!(got, want, "{ctx}");
        }
    }

    // Separate-buffer (`push_f32_into`/`flush_into`) and owned
    // (`push_f32`/`flush`) forms are byte-identical to the i16 reference
    // stream, including frame boundaries.
    #[test]
    fn f32_into_and_owned_match_i16_reference() {
        for ch in [1usize, 2] {
            let ctx = format!("{ch}ch");
            let cfg = || EncoderConfig::new(48000, ch as u32, 1024, TransportType::Adts).unwrap();
            let pcm = pattern_pcm(3000, ch);
            let f32_pcm = to_f32_pcm(&pcm);

            let mut reference = Encoder::new(cfg()).unwrap();
            let mut want: Vec<u8> = Vec::new();
            let mut want_lengths: Vec<usize> = Vec::new();
            for part in pcm.chunks(333 * ch) {
                for f in reference.push(part).unwrap() {
                    want_lengths.push(f.bytes.len());
                    want.extend_from_slice(&f.bytes);
                }
            }
            for f in reference.flush().unwrap() {
                want_lengths.push(f.bytes.len());
                want.extend_from_slice(&f.bytes);
            }
            let want_frames = want_lengths.len();

            // Separate-buffer form: bytes and lengths recorded exactly as
            // `push_into`/`flush_into` record them for i16.
            let mut into_enc = Encoder::new(cfg()).unwrap();
            let mut out: Vec<u8> = Vec::new();
            let mut lengths: Vec<usize> = Vec::new();
            let mut got_frames = 0usize;
            for part in f32_pcm.chunks(333 * ch) {
                got_frames += into_enc
                    .push_f32_into(part, &mut out, &mut lengths)
                    .unwrap();
            }
            got_frames += into_enc.flush_into(&mut out, &mut lengths).unwrap();
            assert!(into_enc.is_finished(), "{ctx} into");
            assert_eq!(got_frames, want_frames, "{ctx} into: frame count");
            assert_eq!(lengths, want_lengths, "{ctx} into: frame boundaries");
            assert_eq!(
                lengths.iter().sum::<usize>(),
                out.len(),
                "{ctx} into: lengths tile the buffer"
            );
            assert_eq!(out, want, "{ctx} into: bytes");

            // Owned form.
            let mut owned_enc = Encoder::new(cfg()).unwrap();
            let mut got: Vec<u8> = Vec::new();
            let mut got_indexes: Vec<u32> = Vec::new();
            for part in f32_pcm.chunks(333 * ch) {
                for f in owned_enc.push_f32(part).unwrap() {
                    got_indexes.push(f.frame_index());
                    got.extend_from_slice(f.bytes());
                }
            }
            for f in owned_enc.flush().unwrap() {
                got_indexes.push(f.frame_index());
                got.extend_from_slice(f.bytes());
            }
            assert_eq!(got_indexes.len(), want_frames, "{ctx} owned: frame count");
            assert_eq!(
                got_indexes,
                (0..want_frames as u32).collect::<Vec<_>>(),
                "{ctx} owned: frame indexes"
            );
            assert_eq!(got, want, "{ctx} owned: bytes");
        }
    }

    // Edge values encode exactly as the hand-written expected i16
    // programme: NaN -> 0, +/-inf and out-of-range saturate, full-scale
    // and silence match their i16 counterparts.
    #[test]
    fn f32_edge_values_match_documented_i16_programme() {
        let f32_pattern: [f32; 17] = [
            f32::NAN,
            f32::INFINITY,
            f32::NEG_INFINITY,
            2.5,
            -2.5,
            1.0,
            -1.0,
            0.0,
            -0.0,
            0.5,
            -0.5,
            32767.0 / 32768.0,
            -32767.0 / 32768.0,
            0.99999,
            0.99997,
            16384.5 / 32768.0,
            -16384.5 / 32768.0,
        ];
        let i16_pattern: [i16; 17] = [
            0,
            i16::MAX,
            i16::MIN,
            i16::MAX,
            i16::MIN,
            i16::MAX,
            i16::MIN,
            0,
            0,
            16384,
            -16384,
            32767,
            -32767,
            i16::MAX,
            32767,
            16385,
            -16385,
        ];
        let total = 4096usize;
        let mut f32_pcm = Vec::with_capacity(total);
        let mut i16_pcm = Vec::with_capacity(total);
        for i in 0..total {
            f32_pcm.push(f32_pattern[i % f32_pattern.len()]);
            i16_pcm.push(i16_pattern[i % i16_pattern.len()]);
        }
        let want = encode_i16_buffer(mono48(), &i16_pcm, &[1024]);
        let got = encode_f32_buffer(mono48(), &f32_pcm, &[1024]);
        assert_eq!(got, want, "edge programme mono");

        // Stereo full-scale alternating extremes plus silence.
        let mut f32_full: Vec<f32> = Vec::with_capacity(4096);
        let mut i16_full: Vec<i16> = Vec::with_capacity(4096);
        for _ in 0..2048 {
            f32_full.extend_from_slice(&[1.0, -1.0]);
            i16_full.extend_from_slice(&[i16::MAX, i16::MIN]);
        }
        let want = encode_i16_buffer(stereo48(), &i16_full, &[1024]);
        let got = encode_f32_buffer(stereo48(), &f32_full, &[1024]);
        assert_eq!(got, want, "full-scale stereo");

        let want = encode_i16_buffer(stereo48(), &vec![0i16; 4096], &[333]);
        let got = encode_f32_buffer(stereo48(), &vec![0.0f32; 4096], &[333]);
        assert_eq!(got, want, "silence stereo");
    }

    // Empty input, unaligned input, and lifecycle/poisoned states mirror
    // the i16 contract and leave caller buffers untouched.
    #[test]
    fn f32_errors_leave_buffers_untouched_and_recover() {
        let mut enc = Encoder::new(stereo48()).unwrap();
        let mut buf = AdtsBuffer {
            bytes: vec![0xEE; 3],
            frame_lengths: vec![3],
            transport: TransportType::Adts,
        };
        assert_eq!(enc.push_f32_into_buffer(&[], &mut buf).unwrap(), 0);
        assert_eq!(buf.bytes(), [0xEE; 3]);
        assert_eq!(buf.frame_lengths(), [3]);
        let mut flat = vec![0xEEu8; 3];
        let mut flat_lengths = vec![3usize];
        assert_eq!(
            enc.push_f32_into(&[], &mut flat, &mut flat_lengths)
                .unwrap(),
            0
        );
        assert_eq!(flat, [0xEE; 3]);
        assert_eq!(flat_lengths, [3]);
        assert!(enc.push_f32(&[]).unwrap().is_empty());

        assert!(matches!(
            enc.push_f32_into_buffer(&[0.0, 0.5, -0.5], &mut buf),
            Err(EncodeError::UnalignedInput {
                len: 3,
                channels: 2
            })
        ));
        assert_eq!(buf.bytes(), [0xEE; 3], "unaligned must not append");
        assert_eq!(buf.frame_lengths(), [3]);
        assert!(matches!(
            enc.push_f32_into(&[0.0, 0.5, -0.5], &mut flat, &mut flat_lengths),
            Err(EncodeError::UnalignedInput {
                len: 3,
                channels: 2
            })
        ));
        assert_eq!(flat, [0xEE; 3]);
        assert_eq!(flat_lengths, [3]);
        assert!(!enc.is_finished(), "unaligned input is recoverable");

        // Retry with aligned input: the rejected samples left no residue,
        // so the stream matches a fresh encoder byte-for-byte.
        buf.clear();
        assert_eq!(
            enc.push_f32_into_buffer(&vec![0.0f32; 2048], &mut buf)
                .unwrap(),
            1
        );
        let fresh = encode_f32_buffer(stereo48(), &vec![0.0f32; 2048], &[2048]);
        let flushed = enc.flush_into_buffer(&mut buf).unwrap();
        assert!(flushed > 0);
        assert!(enc.is_finished());
        assert_eq!(
            (buf.bytes().to_vec(), buf.frame_lengths().to_vec()),
            fresh,
            "rejected f32 push must leave no buffered state"
        );

        // After finish: AlreadyFinished (including for empty input — the
        // lifecycle check precedes the empty no-op), buffers untouched.
        let snapshot = (buf.bytes().to_vec(), buf.frame_lengths().to_vec());
        assert!(matches!(
            enc.push_f32_into_buffer(&[0.0, 0.0], &mut buf),
            Err(EncodeError::AlreadyFinished)
        ));
        assert!(matches!(
            enc.push_f32_into(&[0.0, 0.0], &mut flat, &mut flat_lengths),
            Err(EncodeError::AlreadyFinished)
        ));
        assert!(matches!(
            enc.push_f32(&[]),
            Err(EncodeError::AlreadyFinished)
        ));
        assert!(matches!(
            enc.push_f32_into_buffer(&[], &mut buf),
            Err(EncodeError::AlreadyFinished)
        ));
        assert_eq!(
            (buf.bytes().to_vec(), buf.frame_lengths().to_vec()),
            snapshot
        );
        assert_eq!(flat, [0xEE; 3]);
        assert_eq!(flat_lengths, [3]);

        // Poisoned encoder: all f32 forms reject, buffers untouched.
        let mut poisoned = Encoder::new(mono48()).unwrap();
        poisoned.state = Lifecycle::Poisoned;
        let mut p_buf = AdtsBuffer {
            bytes: vec![0x11; 2],
            frame_lengths: vec![2],
            transport: TransportType::Adts,
        };
        let mut p_flat = vec![0x11u8; 2];
        let mut p_flat_lengths = vec![2usize];
        assert!(matches!(
            poisoned.push_f32_into_buffer(&[0.0; 4], &mut p_buf),
            Err(EncodeError::Poisoned)
        ));
        assert!(matches!(
            poisoned.push_f32_into(&[0.0; 4], &mut p_flat, &mut p_flat_lengths),
            Err(EncodeError::Poisoned)
        ));
        assert!(matches!(
            poisoned.push_f32(&[0.0; 4]),
            Err(EncodeError::Poisoned)
        ));
        assert_eq!(p_buf.bytes(), [0x11; 2]);
        assert_eq!(p_buf.frame_lengths(), [2]);
        assert_eq!(p_flat, [0x11; 2]);
        assert_eq!(p_flat_lengths, [2]);
    }

    // Terminal failure mid-call: both caller buffers restored to entry
    // state (in-call frames discarded, counted in completed_before),
    // encoder poisoned — the push contract applied to the f32 forms.
    #[test]
    fn f32_push_failure_restores_buffers_and_poisons() {
        let mut enc = Encoder::new(mono48()).unwrap();
        enc.inject_failure(
            2,
            EncodeFailure::CrashedFrame {
                notes: vec!["injected".to_string()],
            },
        );
        let mut buf = AdtsBuffer {
            bytes: vec![0xEE; 5],
            frame_lengths: vec![5],
            transport: TransportType::Adts,
        };
        match enc.push_f32_into_buffer(&vec![0.0f32; 4096], &mut buf) {
            Err(EncodeError::FrameFailed {
                frame_index,
                completed_before,
                ..
            }) => {
                assert_eq!(frame_index, 2);
                assert_eq!(completed_before, 2, "two frames completed, then discarded");
            }
            other => panic!("expected FrameFailed, got {other:?}"),
        }
        assert_eq!(
            buf.bytes(),
            [0xEE; 5],
            "failed call must append nothing net"
        );
        assert_eq!(buf.frame_lengths(), [5]);
        assert!(enc.is_finished(), "terminal failure poisons");
        assert!(matches!(
            enc.push_f32_into_buffer(&[0.0; 4], &mut buf),
            Err(EncodeError::Poisoned)
        ));

        // Separate-buffer sink: both buffers roll back to entry lengths.
        let mut flat_enc = Encoder::new(mono48()).unwrap();
        flat_enc.inject_failure(
            1,
            EncodeFailure::CrashedFrame {
                notes: vec!["injected".to_string()],
            },
        );
        let mut flat = vec![0x11u8; 2];
        let mut flat_lengths = vec![2usize];
        match flat_enc.push_f32_into(&vec![0.0f32; 4096], &mut flat, &mut flat_lengths) {
            Err(EncodeError::FrameFailed {
                frame_index,
                completed_before,
                ..
            }) => {
                assert_eq!(frame_index, 1);
                assert_eq!(completed_before, 1);
            }
            other => panic!("expected FrameFailed, got {other:?}"),
        }
        assert_eq!(
            flat, [0x11; 2],
            "failed call must append nothing net to out"
        );
        assert_eq!(
            flat_lengths,
            [2],
            "failed call must append nothing net to frame_lengths"
        );
        assert!(flat_enc.is_finished(), "terminal failure poisons");
    }

    // Steady-state reuse on the f32 hot path: after warm-up (and a
    // one-time reserve), clearing and refilling the caller buffers
    // performs zero reallocations — conversion allocates no temporary
    // i16 buffer.
    #[test]
    fn f32_into_buffers_do_not_reallocate_in_steady_state() {
        let chunk_i16 = pattern_pcm(1024, 2); // exactly one stereo frame per call
        let chunk = to_f32_pcm(&chunk_i16);

        // AdtsBuffer form.
        let mut enc = Encoder::new(stereo48()).unwrap();
        let mut buf = AdtsBuffer::with_capacity(8192, 64);
        for _ in 0..8 {
            assert_eq!(enc.push_f32_into_buffer(&chunk, &mut buf).unwrap(), 1);
            buf.clear();
        }
        let (bytes_ptr, bytes_cap, len_ptr, len_cap) = (
            buf.bytes().as_ptr(),
            buf.byte_capacity(),
            buf.frame_lengths().as_ptr(),
            buf.frame_capacity(),
        );
        assert!(bytes_cap >= 8192 && len_cap >= 64, "pre-sized capacities");
        for _ in 0..32 {
            assert_eq!(enc.push_f32_into_buffer(&chunk, &mut buf).unwrap(), 1);
            assert_eq!(buf.bytes().as_ptr(), bytes_ptr, "byte buffer reallocated");
            assert_eq!(buf.byte_capacity(), bytes_cap, "byte buffer grew");
            assert_eq!(
                buf.frame_lengths().as_ptr(),
                len_ptr,
                "length buffer reallocated"
            );
            assert_eq!(buf.frame_capacity(), len_cap, "length buffer grew");
            buf.clear();
        }

        // Separate-buffer form.
        let mut flat_enc = Encoder::new(stereo48()).unwrap();
        let mut flat: Vec<u8> = Vec::with_capacity(8192);
        let mut flat_lengths: Vec<usize> = Vec::with_capacity(64);
        for _ in 0..8 {
            assert_eq!(
                flat_enc
                    .push_f32_into(&chunk, &mut flat, &mut flat_lengths)
                    .unwrap(),
                1
            );
            flat.clear();
            flat_lengths.clear();
        }
        let (flat_ptr, flat_cap, flat_len_ptr, flat_len_cap) = (
            flat.as_ptr(),
            flat.capacity(),
            flat_lengths.as_ptr(),
            flat_lengths.capacity(),
        );
        assert!(
            flat_cap >= 8192 && flat_len_cap >= 64,
            "pre-sized capacities"
        );
        for _ in 0..32 {
            assert_eq!(
                flat_enc
                    .push_f32_into(&chunk, &mut flat, &mut flat_lengths)
                    .unwrap(),
                1
            );
            assert_eq!(flat.as_ptr(), flat_ptr, "byte buffer reallocated");
            assert_eq!(flat.capacity(), flat_cap, "byte buffer grew");
            assert_eq!(
                flat_lengths.as_ptr(),
                flat_len_ptr,
                "length buffer reallocated"
            );
            assert_eq!(flat_lengths.capacity(), flat_len_cap, "length buffer grew");
            flat.clear();
            flat_lengths.clear();
        }
    }

    // ---- Additive Raw transport (`TransportType::Raw`) ----

    fn raw_cfg_for(sr: u32, ch: u32, cbr: bool, tp: TransportType) -> EncoderConfig {
        if cbr {
            let bps = if ch == 1 { 64_000 } else { 128_000 };
            EncoderConfig::new_cbr(sr, ch, 1024, tp, bps).unwrap()
        } else {
            EncoderConfig::new(sr, ch, 1024, tp).unwrap()
        }
    }

    fn encode_owned_i16(cfg: EncoderConfig, pcm: &[i16]) -> Vec<AdtsFrame> {
        let mut enc = Encoder::new(cfg).unwrap();
        let mut out = enc.push(pcm).unwrap();
        out.extend(enc.flush().unwrap());
        assert!(enc.is_finished());
        out
    }

    fn encode_owned_f32(cfg: EncoderConfig, pcm: &[f32]) -> Vec<AdtsFrame> {
        let mut enc = Encoder::new(cfg).unwrap();
        let mut out = enc.push_f32(pcm).unwrap();
        out.extend(enc.flush().unwrap());
        assert!(enc.is_finished());
        out
    }

    fn encode_flat_i16(cfg: EncoderConfig, pcm: &[i16]) -> (Vec<u8>, Vec<usize>) {
        let mut enc = Encoder::new(cfg).unwrap();
        let mut out = Vec::new();
        let mut lengths = Vec::new();
        enc.push_into(pcm, &mut out, &mut lengths).unwrap();
        enc.flush_into(&mut out, &mut lengths).unwrap();
        assert!(enc.is_finished());
        (out, lengths)
    }

    fn encode_flat_f32(cfg: EncoderConfig, pcm: &[f32]) -> (Vec<u8>, Vec<usize>) {
        let mut enc = Encoder::new(cfg).unwrap();
        let mut out = Vec::new();
        let mut lengths = Vec::new();
        enc.push_f32_into(pcm, &mut out, &mut lengths).unwrap();
        enc.flush_into(&mut out, &mut lengths).unwrap();
        assert!(enc.is_finished());
        (out, lengths)
    }

    // Byte-for-byte parity: every Raw frame equals the ADTS frame's
    // payload across mono/stereo x 44.1/48 kHz x VBR/CBR x i16/f32 x
    // every sink (owned, flat buffers, AdtsBuffer), push and flush.
    #[test]
    fn raw_matches_adts_payload_across_matrix_and_sinks() {
        for (sr, ch) in [(44100u32, 1usize), (44100, 2), (48000, 1), (48000, 2)] {
            for cbr in [false, true] {
                let ctx = format!("{sr}Hz {ch}ch cbr={cbr}");
                let pcm = pattern_pcm(5000, ch);
                let f32_pcm = to_f32_pcm(&pcm);
                let adts_cfg = || raw_cfg_for(sr, ch as u32, cbr, TransportType::Adts);
                let raw_cfg = || raw_cfg_for(sr, ch as u32, cbr, TransportType::Raw);

                // Owned i16 sink (`push`/`flush`).
                let adts_frames = encode_owned_i16(adts_cfg(), &pcm);
                let raw_frames = encode_owned_i16(raw_cfg(), &pcm);
                assert_eq!(
                    raw_frames.len(),
                    adts_frames.len(),
                    "{ctx} owned: frame count"
                );
                assert!(!adts_frames.is_empty(), "{ctx} owned: non-empty");
                for (i, (raw, adts)) in raw_frames.iter().zip(&adts_frames).enumerate() {
                    assert_eq!(
                        raw.frame_index(),
                        adts.frame_index(),
                        "{ctx} frame {i}: index"
                    );
                    assert_eq!(
                        raw.bytes(),
                        &adts.bytes()[ADTS_HEADER_BYTES..],
                        "{ctx} frame {i}: raw == adts[7..]"
                    );
                    assert_eq!(
                        raw.transport(),
                        TransportType::Raw,
                        "{ctx} frame {i}: raw transport"
                    );
                    assert_eq!(
                        adts.transport(),
                        TransportType::Adts,
                        "{ctx} frame {i}: adts transport"
                    );
                    assert_eq!(
                        raw.raw_payload().unwrap(),
                        raw.bytes(),
                        "{ctx} frame {i}: raw payload is the frame"
                    );
                    assert_eq!(
                        adts.raw_payload().unwrap(),
                        &adts.bytes()[ADTS_HEADER_BYTES..],
                        "{ctx} frame {i}: adts payload"
                    );
                }

                // Owned f32 sink (`push_f32`/`flush`): the quantized f32
                // programme is the i16 programme, established above.
                let raw_f32_frames = encode_owned_f32(raw_cfg(), &f32_pcm);
                assert_eq!(
                    raw_f32_frames.len(),
                    adts_frames.len(),
                    "{ctx} f32 owned: frame count"
                );
                for (i, (raw, adts)) in raw_f32_frames.iter().zip(&adts_frames).enumerate() {
                    assert_eq!(
                        raw.frame_index(),
                        adts.frame_index(),
                        "{ctx} f32 frame {i}: index"
                    );
                    assert_eq!(
                        raw.bytes(),
                        &adts.bytes()[ADTS_HEADER_BYTES..],
                        "{ctx} f32 frame {i}: raw == adts[7..]"
                    );
                }

                // Flat-buffer sinks (`push_into`/`push_f32_into` +
                // `flush_into`): recorded lengths are the raw lengths.
                for (label, adts_flat, raw_flat) in [
                    (
                        "i16 push_into",
                        encode_flat_i16(adts_cfg(), &pcm),
                        encode_flat_i16(raw_cfg(), &pcm),
                    ),
                    (
                        "f32 push_f32_into",
                        encode_flat_f32(adts_cfg(), &f32_pcm),
                        encode_flat_f32(raw_cfg(), &f32_pcm),
                    ),
                ] {
                    let c = format!("{ctx} {label}");
                    assert_eq!(raw_flat.1.len(), adts_flat.1.len(), "{c}: frame count");
                    assert_eq!(
                        raw_flat.1.iter().sum::<usize>(),
                        raw_flat.0.len(),
                        "{c}: lengths tile the buffer"
                    );
                    for (i, (&raw_len, &adts_len)) in
                        raw_flat.1.iter().zip(&adts_flat.1).enumerate()
                    {
                        assert_eq!(
                            raw_len + ADTS_HEADER_BYTES,
                            adts_len,
                            "{c} frame {i}: raw length"
                        );
                    }
                    let raw_slices = split_frames(&raw_flat.0, &raw_flat.1);
                    let adts_slices = split_frames(&adts_flat.0, &adts_flat.1);
                    for (i, (r, a)) in raw_slices.iter().zip(&adts_slices).enumerate() {
                        assert_eq!(*r, &a[ADTS_HEADER_BYTES..], "{c} frame {i}: bytes");
                    }
                }

                // AdtsBuffer i16 sink (`push_into_buffer` /
                // `flush_into_buffer`), fed in unaligned chunks.
                let (adts_bytes, adts_lens) = encode_i16_buffer(adts_cfg(), &pcm, &[333]);
                let mut raw_enc = Encoder::new(raw_cfg()).unwrap();
                let mut raw_buf = AdtsBuffer::new();
                let mut pos = 0usize;
                let chunk = 333 * ch;
                while pos < pcm.len() {
                    let take = chunk.min(pcm.len() - pos);
                    raw_enc
                        .push_into_buffer(&pcm[pos..pos + take], &mut raw_buf)
                        .unwrap();
                    pos += take;
                }
                raw_enc.flush_into_buffer(&mut raw_buf).unwrap();
                assert!(raw_enc.is_finished(), "{ctx} buffer: finished");
                assert_eq!(
                    raw_buf.transport(),
                    TransportType::Raw,
                    "{ctx} buffer: transport synced from the encoder"
                );
                assert_eq!(
                    raw_buf.frame_count(),
                    adts_lens.len(),
                    "{ctx} buffer: frame count"
                );
                assert_eq!(
                    raw_buf.frame_lengths().iter().sum::<usize>(),
                    raw_buf.bytes().len(),
                    "{ctx} buffer: lengths tile the buffer"
                );
                let adts_slices = split_frames(&adts_bytes, &adts_lens);
                for (i, (payload, adts_frame)) in
                    raw_buf.raw_payloads().zip(&adts_slices).enumerate()
                {
                    assert_eq!(
                        payload,
                        &adts_frame[ADTS_HEADER_BYTES..],
                        "{ctx} buffer frame {i}: payload"
                    );
                }
                for (i, (frame, payload)) in
                    raw_buf.frames().zip(raw_buf.raw_payloads()).enumerate()
                {
                    assert_eq!(
                        frame, payload,
                        "{ctx} buffer frame {i}: frames == payloads under Raw"
                    );
                }

                // AdtsBuffer f32 sink (`push_f32_into_buffer`).
                let (adts_f32_bytes, adts_f32_lens) =
                    encode_f32_buffer(adts_cfg(), &f32_pcm, &[333]);
                let (raw_f32_bytes, raw_f32_lens) = encode_f32_buffer(raw_cfg(), &f32_pcm, &[333]);
                assert_eq!(
                    raw_f32_lens.len(),
                    adts_f32_lens.len(),
                    "{ctx} f32 buffer: frame count"
                );
                for (i, (&r, &a)) in raw_f32_lens.iter().zip(&adts_f32_lens).enumerate() {
                    assert_eq!(
                        r + ADTS_HEADER_BYTES,
                        a,
                        "{ctx} f32 buffer frame {i}: length"
                    );
                }
                let raw_slices = split_frames(&raw_f32_bytes, &raw_f32_lens);
                let adts_slices = split_frames(&adts_f32_bytes, &adts_f32_lens);
                for (i, (r, a)) in raw_slices.iter().zip(&adts_slices).enumerate() {
                    assert_eq!(
                        *r,
                        &a[ADTS_HEADER_BYTES..],
                        "{ctx} f32 buffer frame {i}: bytes"
                    );
                }
            }
        }
    }

    // Exact AudioSpecificConfig vectors for every validated
    // (sample_rate, channels) cell, on the Encoder, agreeing with the
    // EncoderConfig accessor (the bytes aac-convert's M4A `esds`
    // builder embeds) in both transports.
    #[test]
    fn encoder_audio_specific_config_matches_vectors_and_config() {
        let cases: [(u32, u32, [u8; 2]); 4] = [
            (44100, 1, [0x12, 0x08]),
            (44100, 2, [0x12, 0x10]),
            (48000, 1, [0x11, 0x88]),
            (48000, 2, [0x11, 0x90]),
        ];
        for (sr, ch, want) in cases {
            for tp in [TransportType::Adts, TransportType::Raw] {
                let ctx = format!("{sr}Hz {ch}ch {tp:?}");
                let cfg = EncoderConfig::new(sr, ch, 1024, tp).unwrap();
                let enc = Encoder::new(cfg).unwrap();
                assert_eq!(enc.transport(), tp, "{ctx}: transport");
                assert_eq!(enc.audio_specific_config(), want, "{ctx}: ASC vector");
                assert_eq!(
                    enc.audio_specific_config(),
                    cfg.audio_specific_config().unwrap(),
                    "{ctx}: ASC agrees with EncoderConfig"
                );
            }
        }
    }

    // Terminal-failure rollback under Raw mirrors ADTS exactly: caller
    // buffers are restored to their entry lengths, in-call frames are
    // discarded and counted, and the encoder is poisoned.
    #[test]
    fn raw_push_and_flush_failures_roll_back_like_adts() {
        let raw_mono = || mono48().with_transport(TransportType::Raw);

        // push_into mid-call failure.
        let mut enc = Encoder::new(raw_mono()).unwrap();
        enc.inject_failure(
            2,
            EncodeFailure::CrashedFrame {
                notes: vec!["injected".to_string()],
            },
        );
        let mut out = vec![0xEEu8; 5];
        let mut lengths = vec![5usize];
        match enc.push_into(&vec![0i16; 4096], &mut out, &mut lengths) {
            Err(EncodeError::FrameFailed {
                frame_index,
                completed_before,
                ..
            }) => {
                assert_eq!(frame_index, 2);
                assert_eq!(completed_before, 2, "two frames completed, discarded");
            }
            other => panic!("expected FrameFailed, got {other:?}"),
        }
        assert_eq!(out, [0xEE; 5], "failed call must append nothing net");
        assert_eq!(lengths, [5]);
        assert!(enc.is_finished(), "terminal failure poisons");

        // flush_into_buffer failure: pre-call buffer contents restored.
        let mut enc = Encoder::new(raw_mono()).unwrap();
        let mut buf = AdtsBuffer::new();
        assert_eq!(
            enc.push_into_buffer(&vec![0i16; 1500], &mut buf).unwrap(),
            1
        );
        let before = (buf.bytes().to_vec(), buf.frame_lengths().to_vec());
        enc.inject_failure(1, EncodeFailure::QcFailed(QcError::BitresTooLow));
        match enc.flush_into_buffer(&mut buf) {
            Err(EncodeError::FrameFailed {
                frame_index,
                completed_before,
                ..
            }) => {
                assert_eq!(frame_index, 1);
                assert_eq!(completed_before, 0);
            }
            other => panic!("expected FrameFailed, got {other:?}"),
        }
        assert_eq!(
            (buf.bytes().to_vec(), buf.frame_lengths().to_vec()),
            before,
            "failed flush must restore the pre-call buffer"
        );
        assert!(enc.is_finished(), "terminal failure poisons");
    }

    // Zero-reallocation steady state under Raw on both reuse sinks,
    // mirroring the ADTS guarantee: after warm-up and a one-time
    // reserve, clearing and refilling performs no reallocation.
    #[test]
    fn raw_into_buffers_do_not_reallocate_in_steady_state() {
        let chunk = pattern_pcm(1024, 2); // exactly one stereo frame per call
        let raw_stereo = || stereo48().with_transport(TransportType::Raw);

        // Separate-buffer form (`push_into`). A shadow ADTS encoder is fed
        // the identical chunk sequence in lockstep so each measured frame
        // has a same-position ADTS length to compare (raw length + 7);
        // frame lengths vary with encoder state, so a first-frame
        // reference would not be comparable.
        let mut enc = Encoder::new(raw_stereo()).unwrap();
        let mut shadow = Encoder::new(stereo48()).unwrap();
        let mut shadow_out: Vec<u8> = Vec::new();
        let mut shadow_lengths: Vec<usize> = Vec::new();
        let mut out: Vec<u8> = Vec::new();
        let mut lengths: Vec<usize> = Vec::new();
        out.reserve(8192);
        lengths.reserve(64);
        for _ in 0..8 {
            assert_eq!(enc.push_into(&chunk, &mut out, &mut lengths).unwrap(), 1);
            assert_eq!(
                shadow
                    .push_into(&chunk, &mut shadow_out, &mut shadow_lengths)
                    .unwrap(),
                1
            );
            out.clear();
            lengths.clear();
            shadow_out.clear();
            shadow_lengths.clear();
        }
        let (out_ptr, out_cap, len_ptr, len_cap) = (
            out.as_ptr(),
            out.capacity(),
            lengths.as_ptr(),
            lengths.capacity(),
        );
        assert!(out_cap >= 8192 && len_cap >= 64, "pre-sized capacities");
        for _ in 0..32 {
            assert_eq!(enc.push_into(&chunk, &mut out, &mut lengths).unwrap(), 1);
            assert_eq!(
                shadow
                    .push_into(&chunk, &mut shadow_out, &mut shadow_lengths)
                    .unwrap(),
                1
            );
            assert_eq!(out.as_ptr(), out_ptr, "byte buffer reallocated");
            assert_eq!(out.capacity(), out_cap, "byte buffer grew");
            assert_eq!(lengths.as_ptr(), len_ptr, "length buffer reallocated");
            assert_eq!(lengths.capacity(), len_cap, "length buffer grew");
            assert_eq!(
                lengths[0] + ADTS_HEADER_BYTES,
                shadow_lengths[0],
                "raw length"
            );
            assert_eq!(
                &out[..],
                &shadow_out[ADTS_HEADER_BYTES..],
                "raw bytes == adts[7..]"
            );
            assert_eq!(out.len(), lengths[0], "raw length tiles the buffer");
            out.clear();
            lengths.clear();
            shadow_out.clear();
            shadow_lengths.clear();
        }

        // AdtsBuffer form (`push_into_buffer`), with a lockstep ADTS
        // shadow encoder as above.
        let mut enc = Encoder::new(raw_stereo()).unwrap();
        let mut shadow = Encoder::new(stereo48()).unwrap();
        let mut shadow_buf = AdtsBuffer::new();
        let mut buf = AdtsBuffer::with_capacity(8192, 64);
        for _ in 0..8 {
            assert_eq!(enc.push_into_buffer(&chunk, &mut buf).unwrap(), 1);
            assert_eq!(shadow.push_into_buffer(&chunk, &mut shadow_buf).unwrap(), 1);
            buf.clear();
            shadow_buf.clear();
        }
        assert_eq!(
            buf.transport(),
            TransportType::Raw,
            "buffer transport synced from the encoder"
        );
        let (bytes_ptr, bytes_cap, len_ptr, len_cap) = (
            buf.bytes().as_ptr(),
            buf.byte_capacity(),
            buf.frame_lengths().as_ptr(),
            buf.frame_capacity(),
        );
        assert!(bytes_cap >= 8192 && len_cap >= 64, "pre-sized capacities");
        for _ in 0..32 {
            assert_eq!(enc.push_into_buffer(&chunk, &mut buf).unwrap(), 1);
            assert_eq!(shadow.push_into_buffer(&chunk, &mut shadow_buf).unwrap(), 1);
            assert_eq!(buf.bytes().as_ptr(), bytes_ptr, "byte buffer reallocated");
            assert_eq!(buf.byte_capacity(), bytes_cap, "byte buffer grew");
            assert_eq!(
                buf.frame_lengths().as_ptr(),
                len_ptr,
                "length buffer reallocated"
            );
            assert_eq!(buf.frame_capacity(), len_cap, "length buffer grew");
            assert_eq!(
                buf.frame_lengths()[0] + ADTS_HEADER_BYTES,
                shadow_buf.frame_lengths()[0],
                "raw length"
            );
            assert_eq!(
                buf.bytes(),
                &shadow_buf.bytes()[ADTS_HEADER_BYTES..],
                "raw bytes == adts[7..]"
            );
            buf.clear();
            shadow_buf.clear();
        }
    }

    // ---- Mixed-transport `AdtsBuffer` append contract ----
    //
    // A buffer records one transport for every frame buffered since the
    // last clear, and `raw_payloads` applies it uniformly. A nonempty
    // buffer therefore accepts only appends of its own transport; the
    // opposite transport is rejected before any state changes (see
    // `TransportMismatch`). These tests pin both mixed directions, the
    // same-transport controls, clear/reuse in both directions, and that a
    // rejected encoder is untouched (retry matches a fresh equivalent).

    type BufferSnapshot = (Vec<u8>, Vec<usize>, TransportType, Vec<Vec<u8>>);

    fn buffer_snapshot(buf: &AdtsBuffer) -> BufferSnapshot {
        (
            buf.bytes().to_vec(),
            buf.frame_lengths().to_vec(),
            buf.transport(),
            buf.raw_payloads().map(|p| p.to_vec()).collect(),
        )
    }

    fn assert_adts_slice(frame: &[u8]) {
        assert!(
            frame.len() > ADTS_HEADER_BYTES,
            "shorter than an ADTS header"
        );
        assert_eq!(frame[0], 0xFF, "syncword high byte");
        assert_eq!(frame[1] & 0xF0, 0xF0, "syncword low nibble");
        let declared = ((usize::from(frame[3] & 0x03)) << 11)
            | (usize::from(frame[4]) << 3)
            | (usize::from(frame[5]) >> 5);
        assert_eq!(
            declared,
            frame.len(),
            "declared length must match the slice"
        );
    }

    /// Every buffered frame must be interpretable under the buffer's single
    /// recorded transport: ADTS frames carry a valid header (and payloads
    /// strip it), Raw frames are yielded whole as payloads.
    fn assert_buffer_frames_valid(buf: &AdtsBuffer) {
        assert_eq!(
            buf.frame_lengths().iter().sum::<usize>(),
            buf.bytes().len(),
            "frame lengths must tile the buffer"
        );
        for (i, frame) in buf.frames().enumerate() {
            assert_eq!(frame.len(), buf.frame_lengths()[i], "frame {i} length");
            if buf.transport() == TransportType::Adts {
                assert_adts_slice(frame);
                assert_eq!(
                    buf.raw_payloads().nth(i).unwrap(),
                    &frame[ADTS_HEADER_BYTES..],
                    "frame {i}: ADTS payload"
                );
            } else {
                assert_eq!(
                    buf.raw_payloads().nth(i).unwrap(),
                    frame,
                    "frame {i}: Raw payload is the frame"
                );
            }
        }
    }

    fn assert_transport_mismatch(
        result: &Result<usize, EncodeError>,
        buffer_transport: TransportType,
        encoder_transport: TransportType,
    ) {
        assert!(
            matches!(
                result,
                Err(EncodeError::TransportMismatch {
                    buffer_transport: bt,
                    encoder_transport: et,
                }) if *bt == buffer_transport && *et == encoder_transport
            ),
            "expected TransportMismatch {{ buffer: {buffer_transport:?}, encoder: {encoder_transport:?} }}, got {result:?}"
        );
    }

    fn assert_mixed_append_rejected(
        first_transport: TransportType,
        second_transport: TransportType,
    ) {
        assert_ne!(first_transport, second_transport);
        let pcm = pattern_pcm(4096, 1);
        let (pcm_first, pcm_second) = pcm.split_at(2048);

        // First append: a real, nonempty buffer in the first transport.
        let mut buf = AdtsBuffer::new();
        let mut first_enc = Encoder::new(mono48().with_transport(first_transport)).unwrap();
        assert_eq!(first_enc.push_into_buffer(pcm_first, &mut buf).unwrap(), 2);
        assert!(!buf.is_empty() && !buf.bytes().is_empty() && buf.frame_count() == 2);
        assert_eq!(buf.transport(), first_transport);
        assert_buffer_frames_valid(&buf);
        let snapshot = buffer_snapshot(&buf);

        // The second encoder would emit into a fresh buffer (and a sub-frame
        // priming push there emits nothing — neither is the mixed attempt).
        let mut equiv_enc = Encoder::new(mono48().with_transport(second_transport)).unwrap();
        let mut equiv_buf = AdtsBuffer::new();
        let would_n = equiv_enc
            .push_into_buffer(pcm_second, &mut equiv_buf)
            .unwrap();
        assert!(would_n >= 1, "second segment must emit into a fresh buffer");
        assert_eq!(equiv_buf.transport(), second_transport);
        let mut priming_probe = Encoder::new(mono48().with_transport(second_transport)).unwrap();
        let mut priming_fresh = AdtsBuffer::new();
        assert_eq!(
            priming_probe
                .push_into_buffer(&pcm_second[..500], &mut priming_fresh)
                .unwrap(),
            0,
            "priming segment emits no frame into a fresh buffer"
        );
        let equiv_push_snapshot = buffer_snapshot(&equiv_buf);

        // The mixed attempts: priming (zero frames), empty, and emitting.
        let mut second_enc = Encoder::new(mono48().with_transport(second_transport)).unwrap();
        let priming = second_enc.push_into_buffer(&pcm_second[..500], &mut buf);
        assert_transport_mismatch(&priming, first_transport, second_transport);
        assert_eq!(
            buffer_snapshot(&buf),
            snapshot,
            "rejected priming append must change nothing"
        );
        assert!(
            !second_enc.is_finished(),
            "rejection must not poison or finish"
        );

        assert_eq!(second_enc.push_into_buffer(&[], &mut buf).unwrap(), 0);
        assert_eq!(
            buffer_snapshot(&buf),
            snapshot,
            "empty append must be a no-op (no transport relabel)"
        );

        let attempt = second_enc.push_into_buffer(pcm_second, &mut buf);
        assert_transport_mismatch(&attempt, first_transport, second_transport);
        assert_eq!(
            buffer_snapshot(&buf),
            snapshot,
            "rejected mixed append must change no bytes, lengths, transport, or payloads"
        );
        assert!(
            !second_enc.is_finished(),
            "rejection must not poison or finish"
        );

        // The buffer still accepts a valid same-transport append afterward.
        let mut same_enc = Encoder::new(mono48().with_transport(first_transport)).unwrap();
        let same_n = same_enc.push_into_buffer(pcm_second, &mut buf).unwrap();
        assert!(same_n >= 1);
        assert_eq!(buf.transport(), first_transport);
        assert_eq!(
            &buf.bytes()[..snapshot.0.len()],
            &snapshot.0[..],
            "prefix bytes"
        );
        assert_eq!(
            &buf.frame_lengths()[..snapshot.1.len()],
            &snapshot.1[..],
            "prefix lengths"
        );
        let mut same_fresh = Encoder::new(mono48().with_transport(first_transport)).unwrap();
        let mut same_fresh_buf = AdtsBuffer::new();
        assert_eq!(
            same_fresh
                .push_into_buffer(pcm_second, &mut same_fresh_buf)
                .unwrap(),
            same_n
        );
        assert_eq!(
            &buf.bytes()[snapshot.0.len()..],
            same_fresh_buf.bytes(),
            "appended segment bytes match a fresh encode"
        );
        assert_eq!(
            &buf.frame_lengths()[snapshot.1.len()..],
            same_fresh_buf.frame_lengths(),
            "appended segment lengths match a fresh encode"
        );
        let mut want_payloads = snapshot.3.clone();
        want_payloads.extend(same_fresh_buf.raw_payloads().map(|p| p.to_vec()));
        assert_eq!(
            buf.raw_payloads().map(|p| p.to_vec()).collect::<Vec<_>>(),
            want_payloads,
            "payloads of the whole buffer"
        );
        assert_buffer_frames_valid(&buf);

        // The rejected encoder is untouched: retrying the same samples into
        // a compatible empty buffer, then flushing, matches an equivalent
        // encoder that never encountered the rejection (push and flush).
        let mut retry_buf = AdtsBuffer::new();
        assert_eq!(
            second_enc
                .push_into_buffer(pcm_second, &mut retry_buf)
                .unwrap(),
            would_n
        );
        assert_eq!(
            buffer_snapshot(&retry_buf),
            equiv_push_snapshot,
            "retry push must match the equivalent encoder"
        );
        equiv_enc.flush_into_buffer(&mut equiv_buf).unwrap();
        second_enc.flush_into_buffer(&mut retry_buf).unwrap();
        assert!(second_enc.is_finished() && equiv_enc.is_finished());
        assert_eq!(
            buffer_snapshot(&retry_buf),
            buffer_snapshot(&equiv_buf),
            "retry through flush must match the equivalent encoder"
        );
        assert_buffer_frames_valid(&retry_buf);
    }

    #[test]
    fn adts_then_raw_mixed_append_rejected_and_retryable() {
        assert_mixed_append_rejected(TransportType::Adts, TransportType::Raw);
    }

    #[test]
    fn raw_then_adts_mixed_append_rejected_and_retryable() {
        assert_mixed_append_rejected(TransportType::Raw, TransportType::Adts);
    }

    // Same-transport controls: a second, separate encoder of the buffer's
    // transport appends successfully in both transports, as the exact
    // concatenation of the two fresh-buffer segment encodes.
    #[test]
    fn same_transport_second_encoder_appends_accepted() {
        for tp in [TransportType::Adts, TransportType::Raw] {
            let ctx = format!("{tp:?}");
            let pcm = pattern_pcm(4096, 1);
            let (pcm_first, pcm_second) = pcm.split_at(2048);

            let mut buf = AdtsBuffer::new();
            let mut first_enc = Encoder::new(mono48().with_transport(tp)).unwrap();
            assert_eq!(
                first_enc.push_into_buffer(pcm_first, &mut buf).unwrap(),
                2,
                "{ctx}"
            );
            let first_snapshot = buffer_snapshot(&buf);

            let mut second_enc = Encoder::new(mono48().with_transport(tp)).unwrap();
            let second_n = second_enc.push_into_buffer(pcm_second, &mut buf).unwrap();
            assert!(second_n >= 1, "{ctx}: second append emits");
            assert_eq!(buf.transport(), tp, "{ctx}: transport");
            assert_eq!(
                buf.frame_count(),
                first_snapshot.1.len() + second_n,
                "{ctx}"
            );
            assert_buffer_frames_valid(&buf);

            // Suffix and payloads match a fresh encode of the second segment.
            let mut fresh = Encoder::new(mono48().with_transport(tp)).unwrap();
            let mut fresh_buf = AdtsBuffer::new();
            assert_eq!(
                fresh.push_into_buffer(pcm_second, &mut fresh_buf).unwrap(),
                second_n,
                "{ctx}"
            );
            assert_eq!(
                &buf.bytes()[..first_snapshot.0.len()],
                &first_snapshot.0[..],
                "{ctx}: prefix"
            );
            assert_eq!(
                &buf.bytes()[first_snapshot.0.len()..],
                fresh_buf.bytes(),
                "{ctx}: suffix bytes"
            );
            assert_eq!(
                &buf.frame_lengths()[first_snapshot.1.len()..],
                fresh_buf.frame_lengths(),
                "{ctx}: suffix lengths"
            );
            let mut want_payloads = first_snapshot.3.clone();
            want_payloads.extend(fresh_buf.raw_payloads().map(|p| p.to_vec()));
            assert_eq!(
                buf.raw_payloads().map(|p| p.to_vec()).collect::<Vec<_>>(),
                want_payloads,
                "{ctx}: payloads"
            );
        }
    }

    // Clear/reuse: after `clear`, the opposite transport is accepted and
    // the result (bytes, boundaries, payloads) is exactly a fresh-buffer
    // encode of the new segment; no old bytes or boundaries remain.
    #[test]
    fn clear_and_reuse_opposite_transport_matches_fresh_encode() {
        for (first_transport, second_transport) in [
            (TransportType::Adts, TransportType::Raw),
            (TransportType::Raw, TransportType::Adts),
        ] {
            let ctx = format!("{first_transport:?} -> {second_transport:?}");
            let pcm = pattern_pcm(4096, 1);
            let (pcm_first, pcm_second) = pcm.split_at(2048);

            let mut buf = AdtsBuffer::with_capacity(4096, 16);
            let mut first_enc = Encoder::new(mono48().with_transport(first_transport)).unwrap();
            assert_eq!(
                first_enc.push_into_buffer(pcm_first, &mut buf).unwrap(),
                2,
                "{ctx}"
            );
            assert_eq!(buf.transport(), first_transport, "{ctx}");
            let old_snapshot = buffer_snapshot(&buf);
            let (bytes_cap, frames_cap) = (buf.byte_capacity(), buf.frame_capacity());
            assert!(bytes_cap >= 4096 && frames_cap >= 16, "{ctx}: pre-sized");

            buf.clear();
            assert!(buf.is_empty() && buf.frame_count() == 0, "{ctx}: cleared");
            assert!(
                buf.bytes().is_empty() && buf.frame_lengths().is_empty(),
                "{ctx}: cleared"
            );
            assert_eq!(
                buf.byte_capacity(),
                bytes_cap,
                "{ctx}: clear retains byte capacity"
            );
            assert_eq!(
                buf.frame_capacity(),
                frames_cap,
                "{ctx}: clear retains frame capacity"
            );
            assert_eq!(
                buf.transport(),
                first_transport,
                "{ctx}: clear retains the recorded transport until frames are appended"
            );

            let mut second_enc = Encoder::new(mono48().with_transport(second_transport)).unwrap();
            let pushed = second_enc.push_into_buffer(pcm_second, &mut buf).unwrap();
            assert!(
                pushed >= 1,
                "{ctx}: opposite transport accepted after clear"
            );
            assert!(
                second_enc.flush_into_buffer(&mut buf).unwrap() > 0,
                "{ctx}: flush"
            );
            assert_eq!(
                buf.transport(),
                second_transport,
                "{ctx}: transport after reuse"
            );
            assert_buffer_frames_valid(&buf);

            // Exactly the fresh-buffer encode of the second segment.
            let mut equiv_enc = Encoder::new(mono48().with_transport(second_transport)).unwrap();
            let mut equiv_buf = AdtsBuffer::new();
            assert_eq!(
                equiv_enc
                    .push_into_buffer(pcm_second, &mut equiv_buf)
                    .unwrap(),
                pushed,
                "{ctx}: fresh push count"
            );
            equiv_enc.flush_into_buffer(&mut equiv_buf).unwrap();
            assert_eq!(
                buffer_snapshot(&buf),
                buffer_snapshot(&equiv_buf),
                "{ctx}: cleared reuse must reproduce the fresh-buffer stream"
            );
            assert_ne!(
                buf.frame_lengths(),
                old_snapshot.1.as_slice(),
                "{ctx}: old frame boundaries are gone"
            );
        }
    }

    // The flush and `f32` buffer forms apply the same gate, before the
    // feeder is finished or any samples are consumed.
    #[test]
    fn mixed_flush_and_f32_buffer_appends_rejected_without_consuming_encoder() {
        let pcm = pattern_pcm(4096, 1);
        let (pcm_first, pcm_second) = pcm.split_at(2048);

        // Nonempty ADTS buffer.
        let mut buf = AdtsBuffer::new();
        let mut adts_enc = Encoder::new(mono48()).unwrap();
        assert_eq!(adts_enc.push_into_buffer(pcm_first, &mut buf).unwrap(), 2);
        let snapshot = buffer_snapshot(&buf);

        // Raw flush into the ADTS buffer: rejected, encoder not finished.
        let mut raw_enc = Encoder::new(mono48().with_transport(TransportType::Raw)).unwrap();
        let flush_attempt = raw_enc.flush_into_buffer(&mut buf);
        assert_transport_mismatch(&flush_attempt, TransportType::Adts, TransportType::Raw);
        assert_eq!(
            buffer_snapshot(&buf),
            snapshot,
            "rejected flush changes nothing"
        );
        assert!(
            !raw_enc.is_finished(),
            "rejected flush must not finish the encoder"
        );

        // Retry through flush into an empty buffer matches an equivalent
        // flush-only encoder.
        let mut equiv_enc = Encoder::new(mono48().with_transport(TransportType::Raw)).unwrap();
        let mut equiv_buf = AdtsBuffer::new();
        let equiv_n = equiv_enc.flush_into_buffer(&mut equiv_buf).unwrap();
        assert!(equiv_n > 0);
        let mut retry_buf = AdtsBuffer::new();
        assert_eq!(raw_enc.flush_into_buffer(&mut retry_buf).unwrap(), equiv_n);
        assert!(raw_enc.is_finished() && equiv_enc.is_finished());
        assert_eq!(buffer_snapshot(&retry_buf), buffer_snapshot(&equiv_buf));

        // Raw `f32` append into the same (still ADTS) buffer: rejected.
        let second_f32 = to_f32_pcm(pcm_second);
        let mut raw_f32_enc = Encoder::new(mono48().with_transport(TransportType::Raw)).unwrap();
        let f32_attempt = raw_f32_enc.push_f32_into_buffer(&second_f32, &mut buf);
        assert_transport_mismatch(&f32_attempt, TransportType::Adts, TransportType::Raw);
        assert_eq!(
            buffer_snapshot(&buf),
            snapshot,
            "rejected f32 append changes nothing"
        );
        assert!(!raw_f32_enc.is_finished());
        assert_eq!(raw_f32_enc.push_f32_into_buffer(&[], &mut buf).unwrap(), 0);
        assert_eq!(
            buffer_snapshot(&buf),
            snapshot,
            "empty f32 append is a no-op"
        );

        // Retry the `f32` samples into an empty buffer through flush.
        let mut equiv_f32_enc = Encoder::new(mono48().with_transport(TransportType::Raw)).unwrap();
        let mut equiv_f32_buf = AdtsBuffer::new();
        let equiv_f32_n = equiv_f32_enc
            .push_f32_into_buffer(&second_f32, &mut equiv_f32_buf)
            .unwrap();
        assert!(equiv_f32_n >= 1);
        let mut retry_f32_buf = AdtsBuffer::new();
        assert_eq!(
            raw_f32_enc
                .push_f32_into_buffer(&second_f32, &mut retry_f32_buf)
                .unwrap(),
            equiv_f32_n
        );
        equiv_f32_enc.flush_into_buffer(&mut equiv_f32_buf).unwrap();
        raw_f32_enc.flush_into_buffer(&mut retry_f32_buf).unwrap();
        assert_eq!(
            buffer_snapshot(&retry_f32_buf),
            buffer_snapshot(&equiv_f32_buf),
            "f32 retry must match the equivalent encoder"
        );
        assert_buffer_frames_valid(&retry_f32_buf);
    }
}
