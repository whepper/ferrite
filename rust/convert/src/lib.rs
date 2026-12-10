//! Single-file FLAC/WAV/AIFF/ALAC to AAC conversion (ADTS or M4A).
//!
//! This crate is deliberately a thin application around the existing
//! `ferrite_aac::aac_enc` encoder. It accepts one FLAC, WAV, AIFF, or ALAC file
//! (16-bit, 24-bit, 32-bit integer, or 32-bit float, with wider depths reduced
//! to 16-bit under a per-file warning) at 44.1 kHz or 48 kHz, mono or stereo,
//! and writes either an ADTS stream or an audio-only M4A container. Metadata is
//! mapped from FLAC Vorbis comments, WAV RIFF `INFO`, or AIFF native chunks
//! into the same M4A atom set.
//!
//! M4A is the intended user-facing output; ADTS remains available as an
//! engineering/test format. M4A uses `shiguredo_mp4`'s streaming muxer with
//! the encoder's raw access-unit payload and AudioSpecificConfig, plus
//! `iTunSMPB` gapless signalling with the Apple-style brand so honoring
//! decoders present exactly the source audio. M4A additionally carries the
//! G0-approved core Vorbis-comment text tags (title, artist, album, track and
//! disc numbers with totals, album artist, date/year, genre, composer,
//! comment) and at most one JPEG/PNG cover image. Cover art can be embedded in
//! the `covr` atom, extracted as `cover.jpg`/`cover.png`, or both; ADTS carries
//! no tags or cover art. No edit list is written and the duration fields keep
//! the encoded-stream timeline; see the README.
//!
//! The encoder's `i16` PCM interface is unchanged; input wider than 16 bits is
//! reduced to 16-bit PCM in the decode path with a per-file warning disclosing
//! the reduction. The default reduction adds deterministic TPDF dither so the
//! quantization error is decorrelated from the signal; [`DitherMode::None`]
//! restores the pre-dither truncation (see the README).
//!
//! Directory batch conversion is available under [`batch`]: recursive
//! discovery, deterministic planning, and bounded-concurrency execution
//! through the same per-file pipeline documented above. Each worker owns its
//! own decoder, encoder, and output publication path. Batch preparation reuses
//! conventional artwork files found in album directories before falling back
//! to embedded source pictures, and reports its progress through
//! renderer-agnostic events in [`progress`]; terminal rendering stays in the
//! CLI.

mod adts;
mod artwork;
mod audio;
pub mod batch;
mod dither;
mod gapless;
pub(crate) mod loudness;
mod m4a;
pub(crate) mod meta;
mod output;
mod parallel;
pub mod progress;
mod resample;

pub use dither::DitherMode;
pub use meta::{encoder_identification, encoder_identification_labelled, engine_label};
pub use resample::ResampleMode;

use std::error::Error as StdError;
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use ferrite_aac::aac_enc::config::{
    ConfigError, EncoderConfig, PsyEngineKind, TransportType, VbrMode, FRAME_LENGTH,
};
use ferrite_aac::aac_enc::encoder::{AdtsBuffer, AdtsError, EncodeError, Encoder};
use shiguredo_mp4::mux::MuxError;

/// Target number of sample frames per encoder push.
///
/// This keeps every encoder push (and the number of returned frames held at
/// once) bounded, so conversion memory stays flat. Decoded FLAC packets are
/// staged separately and are bounded by the decoder's FLAC block size, which
/// may exceed this value; the whole file is never buffered.
pub const CHUNK_FRAMES: usize = 8_000;

/// Upper bound on the ADTS frames one [`CHUNK_FRAMES`] push can complete:
/// every `FRAME_LENGTH`-sample frame needs one drain slot, plus the partial
/// tail.
const FRAMES_PER_CHUNK: usize = CHUNK_FRAMES / FRAME_LENGTH + 1;

/// Byte capacity reserved once for the reusable ADTS frame buffer, sized for
/// the widest frame the 13-bit ADTS length field can describe.
const CHUNK_ADTS_BYTES: usize = FRAMES_PER_CHUNK * 8191;

/// Output container written by the converter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputFormat {
    /// ADTS AAC stream (engineering/test output).
    Adts,
    /// Audio-only MP4/M4A container.
    M4a,
}

impl OutputFormat {
    /// Infer the format from the output path's extension.
    ///
    /// `.m4a` and `.mp4` select M4A. Everything else, including `.aac`,
    /// `.adts`, unknown extensions, and no extension, keeps the historical
    /// ADTS default. An explicit CLI `--format` overrides this inference.
    pub fn from_output_path(output: &Path) -> Self {
        match output
            .extension()
            .and_then(|extension| extension.to_str())
            .map(|extension| extension.to_ascii_lowercase())
            .as_deref()
        {
            Some("m4a" | "mp4") => Self::M4a,
            _ => Self::Adts,
        }
    }
}

impl fmt::Display for OutputFormat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Adts => "ADTS",
            Self::M4a => "M4A",
        })
    }
}

/// Cover-art handling requested by the CLI or library caller.
///
/// The default is [`Embedded`](Self::Embedded), preserving the historical
/// behavior. Extraction is available only for M4A output with user metadata
/// enabled; ADTS and `--no-tags` conversions never process artwork.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CoverArtMode {
    /// Embed selected artwork in the M4A `covr` atom (default).
    #[default]
    Embedded,
    /// Do not embed artwork; write `cover.jpg`/`cover.png` externally.
    External,
    /// Embed and write the same selected artwork externally.
    Both,
}

impl CoverArtMode {
    /// True when the selected image is embedded in M4A output.
    pub fn embeds(self) -> bool {
        matches!(self, Self::Embedded | Self::Both)
    }

    /// True when the selected image is written next to the audio output.
    pub fn extracts(self) -> bool {
        matches!(self, Self::External | Self::Both)
    }
}

impl fmt::Display for CoverArtMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Embedded => "embedded",
            Self::External => "external",
            Self::Both => "both",
        })
    }
}

/// FPE-only Phase 3 perceptual options ([ADR-0006](../../docs/fpe/adr/0006-fpe-perceptual-upgrades.md)).
///
/// Both models live in the float psychoacoustic engine and change its threshold
/// lane, so they are only meaningful on [`PsyEngineKind::Fpe`]; the Q31
/// reference arm ignores them and rejects an active set. `Default` is the
/// **library default since the OD-38 promotion** (`tonality_strength = 1.0`,
/// ATH on, `L_ref = 96 dB SPL`), matching `ferrite_aac::aac_enc::config::
/// EncoderConfig`'s own constructors, so a default-constructed value continues
/// to be an identity on the configuration. The explicit opt-out
/// (`tonality_strength = 0.0`, `absolute_threshold = false`) is what
/// `aac-convert --no-perceptual` resolves to and leaves the output
/// **bit-identical** to the pre-OD-38 FPE default.
///
/// Nothing here is a quality claim: neither model has decoder-backed
/// validation yet (ADR-0006 D-6). They exist so A/B material can be produced.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PerceptualOptions {
    /// Tonality-corrected masking strength in `0.0..=1.0` (ADR-0006 §2).
    /// `1.0` (the default since OD-38) applies the full deviation; `0.0`
    /// disables the model and skips its measurement.
    pub tonality_strength: f64,
    /// Frequency-dependent absolute threshold of hearing (ADR-0006 §3).
    /// `true` (the default since OD-38).
    pub absolute_threshold: bool,
    /// Playback level reference for the ATH: the dB SPL assumed for `0 dBFS`
    /// (ADR-0006 decision A-1). Only read when `absolute_threshold` is set.
    pub ath_level_reference: f64,
}

impl Default for PerceptualOptions {
    fn default() -> Self {
        Self {
            // OD-38 (2026-12-16): promoted from `0.0` / `false` — the
            // pre-OD-38 default, which is now the explicit opt-out — so this
            // type follows the encoder library's perceptual default.
            tonality_strength: 1.0,
            absolute_threshold: true,
            ath_level_reference: Self::DEFAULT_ATH_LEVEL_REFERENCE,
        }
    }
}

impl PerceptualOptions {
    /// Owner-ratified `0 dBFS ≡ 96 dB SPL` (ADR-0006 decision A-1).
    pub const DEFAULT_ATH_LEVEL_REFERENCE: f64 = 96.0;

    /// True when at least one model is switched on.
    pub fn is_active(&self) -> bool {
        self.tonality_strength > 0.0 || self.absolute_threshold
    }

    /// Identification suffix naming the active models, or `""` when off.
    ///
    /// Appended to the `<engine>` field of the `©too` encoder identification
    /// and of the CLI summary, so an A/B pair is distinguishable from the
    /// files themselves. The values are the ones actually used (strength and
    /// level reference), printed with `{}` so `1.0` reads as `1`.
    pub fn identification_suffix(&self) -> String {
        let mut suffix = String::new();
        if self.tonality_strength > 0.0 {
            suffix.push_str(&format!("+tonality={}", self.tonality_strength));
        }
        if self.absolute_threshold {
            suffix.push_str(&format!("+ath@{}", self.ath_level_reference));
        }
        suffix
    }

    /// Apply the options to a configuration.
    ///
    /// Every field is always set, including the defaults, because each setter
    /// writes exactly the value the constructor already uses: the default
    /// instance is therefore an identity on the configuration.
    fn apply(self, config: EncoderConfig) -> EncoderConfig {
        config
            .with_tonality_strength(self.tonality_strength)
            .with_ath(self.absolute_threshold)
            .with_ath_level_reference(self.ath_level_reference)
    }
}

impl std::str::FromStr for CoverArtMode {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "embedded" => Ok(Self::Embedded),
            "external" => Ok(Self::External),
            "both" => Ok(Self::Both),
            _ => Err(format!(
                "invalid cover-art mode: {value} (expected embedded, external, or both)"
            )),
        }
    }
}

/// What happened while publishing one external cover-art file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CoverArtAction {
    /// The image was published atomically under a new name.
    Written,
    /// A file already existed at the destination and was left untouched.
    Existing,
    /// Different tracks in one output directory selected different images;
    /// external publication was skipped for that directory.
    Conflicted,
    /// External artwork publication failed; audio conversion is unaffected.
    Failed {
        /// User-facing detail for stderr.
        message: String,
    },
}

/// One external cover-art outcome for an output directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoverArtReport {
    /// Target directory (relative to the output root in batch mode, or the
    /// resolved output parent for a single-file conversion).
    pub directory: PathBuf,
    /// Intended file name (`cover.jpg`, `cover.png`, or `cover.webp` for
    /// reused WebP album artwork); `None` for a conflict, where no image was
    /// selected for publication.
    pub file_name: Option<String>,
    /// What happened.
    pub action: CoverArtAction,
}

/// Pre-resolved album artwork supplied to one file conversion.
///
/// Batch preparation resolves artwork once per album directory and passes the
/// result to every member conversion. When this is present, the converter does
/// not re-select artwork from the source file; `warnings` carries the
/// diagnostics for that member from the album-level pass.
#[derive(Debug, Clone)]
pub(crate) struct ResolvedCover {
    /// Embeddable JPEG/PNG cover, if any. `None` means no artwork is embedded.
    pub(crate) cover: Option<meta::CoverArt>,
    /// Cover-selection warnings for this member from the album-level pass.
    pub(crate) warnings: Vec<String>,
}

/// Properties of the supported input (FLAC, WAV, or AIFF).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AudioProperties {
    /// Sample rate in Hz.
    pub sample_rate: u32,
    /// Channel count.
    pub channels: u32,
    /// Source bits per sample.
    pub bits_per_sample: u32,
}

/// Result of a successful single-file conversion.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConversionSummary {
    /// Input properties used for encoding.
    pub properties: AudioProperties,
    /// Number of AAC frames written.
    pub encoded_frames: u64,
    /// Number of bytes written to the output file.
    pub output_bytes: u64,
}

/// Per-file user-metadata diagnostics for an M4A conversion.
///
/// Counts what the G0 core mapping produced for one input: mapped atoms
/// actually written, unmapped (deferred or unknown) keys seen, and warnings
/// for malformed, invalid, unsupported, or genuinely lossy values. Missing
/// optional fields (including absent artwork) are silent. Warnings never fail
/// the conversion. ADTS conversions and `--no-tags` M4A conversions report no
/// mapped atoms; `--no-tags` additionally suppresses warnings while unmapped
/// keys are still counted.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TagDiagnostics {
    /// Number of M4A metadata atoms written (`0`–`10`).
    pub mapped: usize,
    /// Distinct unmapped Vorbis keys seen, lowercased and sorted.
    pub unmapped: Vec<String>,
    /// Per-file warnings for invalid or unsupported values, lossy numeric
    /// reductions, and invalid/unsupported artwork; plus the precision notice
    /// naming the source width and dither policy when the source exceeds 16
    /// bits.
    pub warnings: Vec<String>,
}

/// Everything one conversion can be asked to do.
///
/// This is the option bundle behind `aac-convert`'s CLI: format, metadata and
/// cover-art handling, VBR profile, psychoacoustic engine, FPE perceptual
/// models, the 16-bit reduction policy, and the optional Hi-Res resampling
/// policy. [`Default`] is the historical behavior in every field — including
/// [`ResampleMode::Off`] for `resample` — so a default-constructed value
/// reproduces the pre-resampling output exactly.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ConvertOptions {
    /// Output container written.
    pub format: OutputFormat,
    /// Write user metadata atoms for M4A output (`--no-tags` sets `false`).
    pub write_tags: bool,
    /// Cover-art handling for M4A output with tags enabled.
    pub cover_art: CoverArtMode,
    /// VBR profile for encoding (VBR-1 through VBR-6; default VBR-6).
    pub vbr_mode: VbrMode,
    /// Psychoacoustic engine for encoding.
    pub engine: PsyEngineKind,
    /// FPE perceptual models (FPE-only; the library default since OD-38).
    pub perceptual: PerceptualOptions,
    /// Reduction policy for sources wider than 16 bits.
    pub dither: DitherMode,
    /// Optional Hi-Res resampling (`--resample`). The default,
    /// [`ResampleMode::Off`], rejects anything but 44.1/48 kHz exactly as
    /// before.
    pub resample: ResampleMode,
}

impl Default for ConvertOptions {
    fn default() -> Self {
        Self {
            format: OutputFormat::Adts,
            write_tags: true,
            cover_art: CoverArtMode::Embedded,
            vbr_mode: VbrMode::Vbr6,
            engine: PsyEngineKind::default(),
            perceptual: PerceptualOptions::default(),
            dither: DitherMode::default(),
            resample: ResampleMode::default(),
        }
    }
}

/// Failure of a single-file conversion.
#[derive(Debug)]
pub enum ConvertError {
    /// The input could not be opened or inspected.
    InputOpen(PathBuf, io::Error),
    /// The input exists but is not a regular file.
    InputNotFile(PathBuf),
    /// The input was not recognized as a readable FLAC stream.
    ///
    /// Retained for compatibility with existing downstream matches; new
    /// probe/decoder failures are reported as [`UnsupportedInput`](Self::UnsupportedInput).
    InputNotFlac(PathBuf),
    /// The input was not recognized as a readable FLAC, WAV, AIFF, or
    /// ALAC-in-M4A stream (including a non-ALAC MP4 audio track).
    UnsupportedInput(PathBuf),
    /// No audio track was present.
    MissingAudioTrack,
    /// Sample rate, channels, or bit depth was absent from the stream.
    MissingAudioProperties,
    /// The sample rate is outside this milestone's supported set.
    UnsupportedSampleRate(u32),
    /// The channel count is outside this milestone's supported set.
    UnsupportedChannels(u32),
    /// The bit depth is outside the supported set (16, 24, and 32 bits; 32-bit
    /// input may be integer or IEEE float).
    UnsupportedBitDepth(u32),
    /// The Hi-Res resampler could not be created or failed while streaming.
    ///
    /// Only reachable with [`ResampleMode::Auto`] or
    /// [`ResampleMode::Fixed`]; `--resample off` never constructs a resampler.
    ResampleFailed(&'static str),
    /// Decoding or source-integrity verification failed.
    DecodeFailed,
    /// The input and output paths resolve to the same file.
    SamePath(PathBuf),
    /// The output path already exists.
    OutputExists(PathBuf),
    /// The output directory does not exist.
    OutputDirectoryMissing(PathBuf),
    /// The output path could not be inspected.
    OutputInspect(PathBuf, io::Error),
    /// A temporary output file could not be created.
    TempCreate(PathBuf, io::Error),
    /// A temporary output file could not be written.
    TempWrite(PathBuf, io::Error),
    /// The encoder configuration was rejected.
    EncoderConfig(ConfigError),
    /// The encoder failed while processing a frame.
    Encoder(EncodeError),
    /// A perceptual model was requested for the Q31 engine, which ignores both.
    ///
    /// Refused rather than ignored: encoding would otherwise produce Q31
    /// baseline output while the `©too` atom named models that never ran.
    PerceptualModelsRequireFpe,
    /// The encoder produced a frame that is not valid ADTS.
    AdtsInvalid(&'static str),
    /// The AAC decoder configuration could not be derived.
    AudioSpecificConfig(AdtsError),
    /// The MP4 muxer rejected a sample or could not finalize the container.
    Muxer(MuxError),
    /// M4A user metadata could not be read or serialized.
    ///
    /// Tag values that are merely missing, empty, or unparseable are warnings,
    /// never this error. This variant covers phase failures such as an
    /// unreadable comment block or an unserializable tag set.
    Metadata(&'static str),
    /// M4A gapless signalling failed.
    GaplessSignalling(&'static str),
    /// The temporary file could not be flushed or synced.
    Finalize(PathBuf, io::Error),
    /// The destination could not be published without replacing an existing file.
    Publish(PathBuf, io::Error),
}

impl fmt::Display for ConvertError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InputOpen(path, _) => {
                write!(f, "could not open input file: {}", path.display())
            }
            Self::InputNotFile(path) => {
                write!(f, "input is not a regular file: {}", path.display())
            }
            Self::InputNotFlac(path) => {
                write!(f, "input is not a supported FLAC file: {}", path.display())
            }
            Self::UnsupportedInput(path) => {
                write!(
                    f,
                    "input is not a supported FLAC, WAV, AIFF, or ALAC-in-M4A file: {}",
                    path.display()
                )
            }
            Self::MissingAudioTrack => write!(f, "input contains no audio track"),
            Self::MissingAudioProperties => {
                write!(f, "could not determine sample rate, channels, or bit depth")
            }
            Self::UnsupportedSampleRate(rate) => write!(
                f,
                "unsupported sample rate {rate} Hz; supported rates are 44100 and 48000 Hz \
                 (enable --resample to convert Hi-Res input)"
            ),
            Self::UnsupportedChannels(channels) => write!(
                f,
                "unsupported channel count {channels}; only mono and stereo are supported"
            ),
            Self::UnsupportedBitDepth(bits) => write!(
                f,
                "unsupported bit depth {bits}; only 16-bit, 24-bit, and 32-bit (integer or \
                 float) input is supported"
            ),
            Self::DecodeFailed => write!(
                f,
                "could not decode the input; the file may be corrupt or use unsupported features"
            ),
            Self::ResampleFailed(reason) => write!(
                f,
                "Hi-Res resampling failed ({reason}); no output file was published"
            ),
            Self::SamePath(path) => {
                write!(f, "input and output refer to the same file: {}", path.display())
            }
            Self::OutputExists(path) => write!(
                f,
                "output file already exists: {} (overwriting is not supported)",
                path.display()
            ),
            Self::OutputDirectoryMissing(path) => {
                write!(f, "output directory does not exist: {}", path.display())
            }
            Self::OutputInspect(path, _) => {
                write!(f, "could not inspect output path: {}", path.display())
            }
            Self::TempCreate(_, _) => {
                write!(f, "could not create a temporary output file in the destination directory")
            }
            Self::TempWrite(_, _) => write!(f, "could not write the temporary output file"),
            Self::EncoderConfig(err) => {
                write!(f, "encoder configuration rejected: {err}")
            }
            Self::Encoder(err) => write!(
                f,
                "AAC encoding failed: {err}; the temporary output was discarded and no output file was published"
            ),
            Self::PerceptualModelsRequireFpe => write!(
                f,
                "tonality and the absolute threshold of hearing require the FPE engine: \
                 the Q31 reference engine ignores both models"
            ),
            Self::AdtsInvalid(reason) => {
                write!(f, "the encoder produced an invalid ADTS stream ({reason})")
            }
            Self::AudioSpecificConfig(_) => write!(
                f,
                "could not derive the AAC decoder configuration for this input"
            ),
            Self::Muxer(_) => write!(f, "could not write the M4A container"),
            Self::GaplessSignalling(reason) => {
                write!(f, "M4A gapless signalling failed ({reason})")
            }
            Self::Metadata(reason) => {
                write!(f, "could not write M4A metadata ({reason})")
            }
            Self::Finalize(_, _) => write!(f, "could not finalize the output file"),
            Self::Publish(_, _) => write!(
                f,
                "could not publish the output file without replacing an existing file; \
                 the destination filesystem may not support hard links"
            ),
        }
    }
}

impl StdError for ConvertError {
    fn source(&self) -> Option<&(dyn StdError + 'static)> {
        match self {
            Self::InputOpen(_, err)
            | Self::OutputInspect(_, err)
            | Self::TempCreate(_, err)
            | Self::TempWrite(_, err)
            | Self::Finalize(_, err)
            | Self::Publish(_, err) => Some(err),
            Self::EncoderConfig(err) => Some(err),
            Self::Encoder(err) => Some(err),
            Self::AudioSpecificConfig(err) => Some(err),
            Self::Muxer(err) => Some(err),
            _ => None,
        }
    }
}

impl AudioProperties {
    /// Validate the input envelope under the selected resampling policy.
    ///
    /// 44.1 and 48 kHz are always accepted. Every other rate is accepted only
    /// when `resample` can convert it, so [`ResampleMode::Off`] (the default)
    /// keeps rejecting Hi-Res input with
    /// [`ConvertError::UnsupportedSampleRate`], and a rate that is already the
    /// chosen target stays on the untouched passthrough path.
    fn validate(self, resample: ResampleMode) -> Result<(), ConvertError> {
        if !resample.admits(self.sample_rate) {
            return Err(ConvertError::UnsupportedSampleRate(self.sample_rate));
        }
        if !matches!(self.channels, 1 | 2) {
            return Err(ConvertError::UnsupportedChannels(self.channels));
        }
        // The public encoder interface is `i16`. Sources wider than 16 bits
        // (24-bit integer, 32-bit integer, 32-bit float) are reduced by the
        // decode path under `DitherMode`, and a per-file warning discloses the
        // reduction at conversion time. Anything else — 8-bit, 64-bit float,
        // and other exotic widths — is rejected rather than silently reduced.
        if !matches!(self.bits_per_sample, 16 | 24 | 32) {
            return Err(ConvertError::UnsupportedBitDepth(self.bits_per_sample));
        }
        Ok(())
    }
}

/// Convert one FLAC, WAV, AIFF, or ALAC file to one ADTS file.
///
/// This keeps the original M7.3 behavior. Use
/// [`convert_file_with_format`] to select M4A.
///
/// Per-file warnings (tag issues, the precision notice, cover-art outcomes)
/// are not returned by this function; use
/// [`convert_file_with_format_and_tags`] to inspect them. Only the precision
/// notice can arise here, as ADTS output never carries tags or cover art.
///
/// The destination is written through a temporary file in its parent
/// directory and published by an atomic hard link only after decoding, encoder
/// flush, output validation, file flush, and sync have succeeded. The hard link
/// fails if the destination already exists, so an existing output is never
/// replaced. Filesystems that do not support hard links fail the conversion;
/// there is no check-then-rename fallback.
pub fn convert_file(input: &Path, output: &Path) -> Result<ConversionSummary, ConvertError> {
    convert_file_with_format(input, output, OutputFormat::Adts)
}

/// Convert one FLAC, WAV, AIFF, or ALAC file to ADTS or M4A, writing user metadata by default.
///
/// M4A writes an audio-only ISO BMFF file with one AAC-LC `mp4a` track. The
/// encoder still runs in its existing ADTS mode; each frame's validated raw
/// access-unit payload and the configuration's AudioSpecificConfig are passed
/// to the muxer. M4A output carries `iTunSMPB` gapless signalling (encoder
/// delay, tail padding, source-frame count) with the Apple-style `M4A` brand,
/// so decoders that honor it present exactly the source audio; no edit list
/// is written and the `mdhd`/`tkhd`/`mvhd` durations keep the full
/// encoded-stream timeline (see the crate README for the evidence and the
/// duration-display consequence). M4A additionally carries the G0-approved
/// core Vorbis-comment text tags and the `©too` encoder identification
/// (`Ferrite <version>`); ADTS carries no tags.
///
/// Output publication is identical for both formats: a same-directory
/// temporary file is flushed, synced, and hard-linked to the destination,
/// which fails atomically if the destination already exists.
///
/// Use [`convert_file_with_format_and_tags`] to omit user metadata or to
/// inspect per-file tag diagnostics.
///
/// Per-file warnings (tag issues, the precision notice, cover-art outcomes)
/// are not returned by this function; use
/// [`convert_file_with_format_and_tags`] to inspect them.
pub fn convert_file_with_format(
    input: &Path,
    output: &Path,
    format: OutputFormat,
) -> Result<ConversionSummary, ConvertError> {
    convert_file_with_format_vbr(input, output, format, VbrMode::Vbr6)
}

/// Convert one FLAC, WAV, AIFF, or ALAC file to ADTS or M4A with an explicit VBR profile.
///
/// Behaves like [`convert_file_with_format`], except `vbr_mode` selects
/// VBR-1 through VBR-6 (default [`VbrMode::Vbr6`] in the wrapper above).
pub fn convert_file_with_format_vbr(
    input: &Path,
    output: &Path,
    format: OutputFormat,
    vbr_mode: VbrMode,
) -> Result<ConversionSummary, ConvertError> {
    convert_inner(
        input,
        output,
        format,
        None,
        true,
        true,
        None,
        None,
        vbr_mode,
        PsyEngineKind::default(),
        PerceptualOptions::default(),
        DitherMode::default(),
        ResampleMode::Off,
    )
    .map(|(summary, _, _)| summary)
}

/// Convert one FLAC, WAV, AIFF, or ALAC file to ADTS or M4A with explicit metadata control.
///
/// Behaves like [`convert_file_with_format`], except `write_tags` selects
/// whether M4A output carries user metadata atoms (`true`) or gapless
/// signalling plus the `©too` encoder identification only (`false`, the
/// `--no-tags` CLI behavior). The flag is a no-op for ADTS output, which
/// never carries metadata. The returned [`TagDiagnostics`] report mapped
/// atoms, unmapped keys, and warnings for the converted file; warnings never
/// change the success outcome.
///
/// Single-file M4A conversions with tags run the loudness pre-pass for the
/// degenerate one-member album before converting (no second publication).
///
/// This function performs embedded-only artwork selection. It does not look
/// for conventional album image files beside the input; use
/// [`convert_file_with_format_tags_and_cover_art`] for external album
/// artwork discovery and reuse.
pub fn convert_file_with_format_and_tags(
    input: &Path,
    output: &Path,
    format: OutputFormat,
    write_tags: bool,
) -> Result<(ConversionSummary, TagDiagnostics), ConvertError> {
    convert_file_with_format_and_tags_vbr(input, output, format, write_tags, VbrMode::Vbr6)
}

/// Convert one FLAC, WAV, AIFF, or ALAC file with explicit metadata control and VBR profile.
///
/// Behaves like [`convert_file_with_format_and_tags`], except `vbr_mode`
/// selects VBR-1 through VBR-6.
///
/// This function performs embedded-only artwork selection, like
/// [`convert_file_with_format_and_tags`]; use
/// [`convert_file_with_format_tags_and_cover_art`] for external album
/// artwork discovery.
pub fn convert_file_with_format_and_tags_vbr(
    input: &Path,
    output: &Path,
    format: OutputFormat,
    write_tags: bool,
    vbr_mode: VbrMode,
) -> Result<(ConversionSummary, TagDiagnostics), ConvertError> {
    let loudness = if matches!(format, OutputFormat::M4a) && write_tags {
        Some(loudness::analyze_single(input, ResampleMode::Off))
    } else {
        None
    };
    convert_inner(
        input,
        output,
        format,
        None,
        write_tags,
        true,
        None,
        loudness.as_ref(),
        vbr_mode,
        PsyEngineKind::default(),
        PerceptualOptions::default(),
        DitherMode::default(),
        ResampleMode::Off,
    )
    .map(|(summary, _, diagnostics)| (summary, diagnostics))
}

/// Convert one FLAC, WAV, AIFF, or ALAC file with explicit user-metadata and cover-art control.
///
/// Behaves like [`convert_file_with_format_and_tags`], except
/// [`CoverArtMode`] selects whether selected artwork is embedded, written
/// externally as `cover.jpg`/`cover.png`, or both. External publication uses
/// the same atomic no-overwrite path as audio output; an existing cover file
/// is left untouched. Artwork publication problems are returned as reports
/// and never turn a successful audio conversion into an error.
///
/// Cover-art modes apply only to M4A output with tags enabled. ADTS output and
/// `write_tags == false` (`--no-tags`) never embed or extract artwork.
pub fn convert_file_with_format_tags_and_cover_art(
    input: &Path,
    output: &Path,
    format: OutputFormat,
    write_tags: bool,
    cover_art: CoverArtMode,
) -> Result<(ConversionSummary, TagDiagnostics, Vec<CoverArtReport>), ConvertError> {
    convert_file_with_format_tags_and_cover_art_vbr(
        input,
        output,
        format,
        write_tags,
        cover_art,
        VbrMode::Vbr6,
    )
}

/// Convert one FLAC, WAV, AIFF, or ALAC file with explicit cover-art control and VBR profile.
///
/// Behaves like [`convert_file_with_format_tags_and_cover_art`], except
/// `vbr_mode` selects VBR-1 through VBR-6. The psychoacoustic engine is
/// [`PsyEngineKind::default`] (the FPE production default since the OD-12
/// promotion); use
/// [`convert_file_with_format_tags_and_cover_art_vbr_and_engine`] to select
/// the lane explicitly.
pub fn convert_file_with_format_tags_and_cover_art_vbr(
    input: &Path,
    output: &Path,
    format: OutputFormat,
    write_tags: bool,
    cover_art: CoverArtMode,
    vbr_mode: VbrMode,
) -> Result<(ConversionSummary, TagDiagnostics, Vec<CoverArtReport>), ConvertError> {
    convert_file_with_format_tags_and_cover_art_vbr_and_engine(
        input,
        output,
        format,
        write_tags,
        cover_art,
        vbr_mode,
        PsyEngineKind::default(),
    )
}

/// Convert one FLAC, WAV, AIFF, or ALAC file with explicit cover-art control, VBR profile, and
/// psychoacoustic engine.
///
/// Behaves like [`convert_file_with_format_tags_and_cover_art_vbr`], except
/// `engine` selects the encoder lane explicitly: [`PsyEngineKind::Fpe`] (the
/// production default) or [`PsyEngineKind::Q31`] (the numerical reference).
/// The selected lane is recorded in the M4A `©too` encoder identification atom
/// as `<crate version> (<engine>)` and reported by the CLI summary; ADTS has no
/// metadata container, so ADTS output carries the identity only in the tool's
/// own output.
pub fn convert_file_with_format_tags_and_cover_art_vbr_and_engine(
    input: &Path,
    output: &Path,
    format: OutputFormat,
    write_tags: bool,
    cover_art: CoverArtMode,
    vbr_mode: VbrMode,
    engine: PsyEngineKind,
) -> Result<(ConversionSummary, TagDiagnostics, Vec<CoverArtReport>), ConvertError> {
    convert_file_with_format_tags_cover_art_vbr_engine_and_perceptual(
        input,
        output,
        format,
        write_tags,
        cover_art,
        vbr_mode,
        engine,
        PerceptualOptions::default(),
    )
}

/// Convert one FLAC, WAV, AIFF, or ALAC file with explicit cover-art control, VBR profile,
/// psychoacoustic engine, and FPE perceptual options.
///
/// Behaves like [`convert_file_with_format_tags_and_cover_art_vbr_and_engine`],
/// except `perceptual` selects the Phase 3 models explicitly (ADR-0006). Both
/// are FPE-only and part of the library default since OD-38:
/// [`PerceptualOptions::default`] therefore reproduces the perceptual default of
/// the call above, and the opt-out instance reproduces the pre-OD-38 FPE output
/// exactly. The active models are appended to the `©too` encoder identification
/// (`Ferrite <version> (<engine>+tonality=<s>+ath@<L>)`) so A/B material is
/// self-describing.
#[allow(clippy::too_many_arguments)]
pub fn convert_file_with_format_tags_cover_art_vbr_engine_and_perceptual(
    input: &Path,
    output: &Path,
    format: OutputFormat,
    write_tags: bool,
    cover_art: CoverArtMode,
    vbr_mode: VbrMode,
    engine: PsyEngineKind,
    perceptual: PerceptualOptions,
) -> Result<(ConversionSummary, TagDiagnostics, Vec<CoverArtReport>), ConvertError> {
    convert_file_with_format_tags_cover_art_vbr_engine_perceptual_and_dither(
        input,
        output,
        format,
        write_tags,
        cover_art,
        vbr_mode,
        engine,
        perceptual,
        DitherMode::default(),
    )
}

/// Convert one FLAC, WAV, AIFF, or ALAC file with explicit cover-art control, VBR profile,
/// psychoacoustic engine, FPE perceptual options, and 16-bit reduction policy.
///
/// Behaves like [`convert_file_with_format_tags_cover_art_vbr_engine_and_perceptual`],
/// except `dither` selects how sources wider than 16 bits (24-bit integer,
/// 32-bit integer, 32-bit float) are reduced to the encoder's `i16` interface:
/// [`DitherMode::Tpdf`] (the default, deterministic per track) or
/// [`DitherMode::None`] (the pre-dither truncation, kept for debugging and
/// legacy parity). 16-bit input is never dithered, so it stays byte-identical
/// under either mode.
#[allow(clippy::too_many_arguments)]
pub fn convert_file_with_format_tags_cover_art_vbr_engine_perceptual_and_dither(
    input: &Path,
    output: &Path,
    format: OutputFormat,
    write_tags: bool,
    cover_art: CoverArtMode,
    vbr_mode: VbrMode,
    engine: PsyEngineKind,
    perceptual: PerceptualOptions,
    dither: DitherMode,
) -> Result<(ConversionSummary, TagDiagnostics, Vec<CoverArtReport>), ConvertError> {
    convert_file_with_artwork(
        input,
        output,
        format,
        write_tags,
        cover_art,
        vbr_mode,
        engine,
        perceptual,
        dither,
        ResampleMode::Off,
    )
}

/// Shared implementation of the cover-art-aware entry points.
///
/// `resample` is the only field the public wrappers above pin to
/// [`ResampleMode::Off`]; [`convert_file_with_options`] passes the caller's
/// policy through unchanged.
#[allow(clippy::too_many_arguments)]
fn convert_file_with_artwork(
    input: &Path,
    output: &Path,
    format: OutputFormat,
    write_tags: bool,
    cover_art: CoverArtMode,
    vbr_mode: VbrMode,
    engine: PsyEngineKind,
    perceptual: PerceptualOptions,
    dither: DitherMode,
    resample: ResampleMode,
) -> Result<(ConversionSummary, TagDiagnostics, Vec<CoverArtReport>), ConvertError> {
    let interesting = matches!(format, OutputFormat::M4a) && write_tags;
    let extract = interesting && cover_art.extracts();
    let embed = interesting && cover_art.embeds();

    // Reuse a conventional image beside the source file before falling back to
    // embedded pictures. This mirrors batch album discovery; a single input
    // file's parent is its one-member album directory.
    let existing = if interesting {
        let directory = input
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        artwork::discover(directory)
    } else {
        None
    };
    let mut resolved_cover = None;
    let mut external: Option<(String, Vec<u8>)> = None;
    if let Some(found) = &existing {
        match found.format {
            artwork::ArtworkFormat::Jpeg | artwork::ArtworkFormat::Png => {
                let cover = meta::CoverArt {
                    format: if found.format == artwork::ArtworkFormat::Jpeg {
                        meta::CoverFormat::Jpeg
                    } else {
                        meta::CoverFormat::Png
                    },
                    data: found.data.clone(),
                };
                if extract {
                    external = Some((cover.file_name(), cover.data.clone()));
                }
                resolved_cover = Some(cover);
            }
            artwork::ArtworkFormat::Webp => {
                if extract {
                    external = Some((
                        artwork::ArtworkFormat::Webp
                            .external_file_name()
                            .to_string(),
                        found.data.clone(),
                    ));
                }
            }
        }
    }

    // Pre-read embedded artwork only when extraction is requested and no
    // existing album image won. The selection is passed to the conversion so
    // the same bytes are not read a second time for tag diagnostics.
    let embedded_selection = if extract && existing.is_none() {
        meta::read_cover(input).ok()
    } else {
        None
    };
    let selected = embedded_selection
        .as_ref()
        .and_then(|(cover, _)| cover.clone());
    let mut conversion_cover = match (resolved_cover, embedded_selection) {
        (Some(cover), _) => Some(ResolvedCover {
            cover: embed.then_some(cover),
            warnings: Vec::new(),
        }),
        (None, Some((cover, warnings))) => Some(ResolvedCover {
            cover: if embed { cover } else { None },
            warnings,
        }),
        (None, None) => None,
    };
    // External-only mode with an existing album image (including WebP) must
    // not read embedded pictures at all: the external file is authoritative
    // and warnings from ignored embedded artwork would be spurious. Passing
    // an explicit empty resolution skips the per-file embedded selection in
    // `convert_inner` instead of falling back to it.
    if conversion_cover.is_none() && existing.is_some() && !embed && extract {
        conversion_cover = Some(ResolvedCover {
            cover: None,
            warnings: Vec::new(),
        });
    }
    let loudness = if interesting {
        Some(loudness::analyze_single(input, resample))
    } else {
        None
    };
    let (summary, _, diagnostics) = convert_inner(
        input,
        output,
        format,
        None,
        write_tags,
        embed,
        conversion_cover,
        loudness.as_ref(),
        vbr_mode,
        engine,
        perceptual,
        dither,
        resample,
    )?;
    let mut reports = Vec::new();
    if let Some((file_name, bytes)) = external {
        reports.push(publish_single_external_bytes(output, file_name, &bytes));
    } else if let Some(cover) = selected {
        reports.push(publish_single_external_cover(output, &cover));
    }
    Ok((summary, diagnostics, reports))
}

/// Convert one FLAC, WAV, AIFF, or ALAC file with the full option bundle,
/// including optional Hi-Res resampling.
///
/// Behaves like
/// [`convert_file_with_format_tags_cover_art_vbr_engine_perceptual_and_dither`],
/// except [`ConvertOptions::resample`] additionally allows Hi-Res input to be
/// converted: [`ResampleMode::Auto`] keeps 44.1/48 kHz untouched and maps
/// 88.2/176.4 kHz to 44.1 kHz and every other rate to 48 kHz, and
/// [`ResampleMode::Fixed`] converts anything not already at the chosen rate.
/// When the stream is resampled, the encoder, the M4A timescale, the `iTunSMPB`
/// source-frame count, and [`ConversionSummary::properties`] all use the
/// **target** rate and the exact resampled frame count. A per-file notice
/// (`96000 Hz → 48000 Hz (resampled)`) is prepended to the tag diagnostics.
///
/// With [`ConvertOptions::resample`] at [`ResampleMode::Off`] (the default),
/// nothing in this function differs from the path above.
pub fn convert_file_with_options(
    input: &Path,
    output: &Path,
    options: &ConvertOptions,
) -> Result<(ConversionSummary, TagDiagnostics, Vec<CoverArtReport>), ConvertError> {
    convert_file_with_artwork(
        input,
        output,
        options.format,
        options.write_tags,
        options.cover_art,
        options.vbr_mode,
        options.engine,
        options.perceptual,
        options.dither,
        options.resample,
    )
}

/// Convert one FLAC, WAV, AIFF, or ALAC file with explicit metadata control plus precomputed
/// loudness atoms (batch loudness pre-pass).
///
/// Behaves like [`convert_file_with_format_and_tags`], except the loudness
/// atoms and warnings are supplied by the caller (album pre-pass) instead of
/// being analyzed for a degenerate one-member album. `None` writes no
/// loudness atoms; M4A conversions with tags and `None` behave exactly like
/// the pre-loudness converter.
#[allow(clippy::too_many_arguments)]
pub(crate) fn convert_file_with_format_tags_and_loudness(
    input: &Path,
    output: &Path,
    format: OutputFormat,
    write_tags: bool,
    embed_cover: bool,
    resolved_cover: Option<ResolvedCover>,
    loudness: Option<&loudness::FileLoudness>,
    vbr_mode: VbrMode,
    engine: PsyEngineKind,
    perceptual: PerceptualOptions,
    dither: DitherMode,
    resample: ResampleMode,
) -> Result<(ConversionSummary, TagDiagnostics), ConvertError> {
    if matches!(format, OutputFormat::M4a) && write_tags {
        debug_assert!(
            loudness.is_some(),
            "batch M4A conversions with tags always carry pre-pass loudness"
        );
    }
    convert_inner(
        input,
        output,
        format,
        None,
        write_tags,
        embed_cover,
        resolved_cover,
        loudness,
        vbr_mode,
        engine,
        perceptual,
        dither,
        resample,
    )
    .map(|(summary, _, diagnostics)| (summary, diagnostics))
}

/// Experimental M4A signalling switch (M7.9 prototype, retained for research).
///
/// Default M4A output always carries `iTunSMPB` gapless signalling with the
/// Apple-style brand; this switch only adds an experimental `edts`/`elst`
/// entry on top. The edit list makes **no claim of gapless playback**: it is
/// honored by FFmpeg (except for very short streams, which decode empty) and
/// ignored by CoreAudio. See the crate README.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GaplessExperiment {
    /// Write a single `edts`/`elst` entry trimming the encoder delay and the
    /// tail padding (`media_time = D`, `edit_duration = S`) in addition to
    /// the default `iTunSMPB` metadata.
    pub edit_list: bool,
}

/// Convert one FLAC, WAV, AIFF, or ALAC file to M4A with an experimental edit list on top of the
/// default `iTunSMPB` signalling.
///
/// Behaves like [`convert_file_with_format`] with [`OutputFormat::M4a`],
/// except the output additionally carries one `edts`/`elst` entry. Extension
/// dispatch, [`convert_file`], and [`convert_file_with_format`] semantics are
/// unchanged.
///
/// Per-file warnings are not returned by this function; use
/// [`convert_file_with_format_and_tags`] to inspect them.
pub fn convert_file_m4a_experiment(
    input: &Path,
    output: &Path,
    experiment: GaplessExperiment,
) -> Result<ConversionSummary, ConvertError> {
    let loudness = Some(loudness::analyze_single(input, ResampleMode::Off));
    convert_inner(
        input,
        output,
        OutputFormat::M4a,
        Some(experiment),
        true,
        true,
        None,
        loudness.as_ref(),
        VbrMode::Vbr6,
        PsyEngineKind::default(),
        PerceptualOptions::default(),
        DitherMode::default(),
        ResampleMode::Off,
    )
    .map(|(summary, _, _)| summary)
}

#[allow(clippy::too_many_arguments)]
fn convert_inner(
    input: &Path,
    output: &Path,
    format: OutputFormat,
    experiment: Option<GaplessExperiment>,
    write_tags: bool,
    embed_cover: bool,
    resolved_cover: Option<ResolvedCover>,
    loudness: Option<&loudness::FileLoudness>,
    vbr_mode: VbrMode,
    engine: PsyEngineKind,
    perceptual: PerceptualOptions,
    dither: DitherMode,
    resample: ResampleMode,
) -> Result<(ConversionSummary, u64, TagDiagnostics), ConvertError> {
    // Guard before any path resolution or file creation, so a rejected request
    // cannot leave a temporary or published output behind.
    if engine == PsyEngineKind::Q31 && perceptual.is_active() {
        return Err(ConvertError::PerceptualModelsRequireFpe);
    }
    let paths = output::resolve_paths(input, output)?;
    // `AudioSource::open` validates the source envelope against the same
    // policy, so a Hi-Res source is admitted only when it can be converted and
    // `--resample off` still fails with `UnsupportedSampleRate`.
    let mut source = audio::AudioSource::open(&paths.input, dither, resample)?;
    let source_properties = source.properties();
    // The rate the encoder and the container see. `None` means the untouched
    // passthrough path: no resampler is constructed and the properties are the
    // source's own.
    let resample_target = resample.target_rate(source_properties.sample_rate);
    let properties = match resample_target {
        Some(sample_rate) => AudioProperties {
            sample_rate,
            ..source_properties
        },
        None => source_properties,
    };

    let config = EncoderConfig::new_with_mode(
        properties.sample_rate,
        properties.channels,
        FRAME_LENGTH,
        TransportType::Adts,
        vbr_mode,
    )
    .map_err(ConvertError::EncoderConfig)?
    .with_psy_engine(engine);
    let config = perceptual.apply(config);
    let mut encoder = Encoder::new(config).map_err(ConvertError::Encoder)?;
    let mut sink = Sink::create(format, &paths.output, properties, config)?;

    let mut pcm = Vec::new();
    let mut wide = Vec::new();
    let mut resampled = Vec::new();
    let mut adts_buffer = AdtsBuffer::with_capacity(CHUNK_ADTS_BYTES, FRAMES_PER_CHUNK);
    let mut encoded_frames = 0u64;
    // Source frames are counted for M4A output (default and experimental
    // alike) so gapless accounting can be validated before publication. The
    // ADTS path keeps its exact behavior: one predictable branch, no new
    // failure modes when ADTS is requested. With resampling active the count is
    // the resampled count, which is what the container's `iTunSMPB` must
    // describe.
    let is_m4a = matches!(format, OutputFormat::M4a);
    let mut source_frames = 0u64;
    let mut resampler = match resample_target {
        Some(target) => Some(resample::StreamResampler::new(
            source_properties.sample_rate,
            target,
            properties.channels,
            dither,
        )?),
        None => None,
    };

    loop {
        // Resampled input is decoded as normalized `f64` so the conversion
        // happens once, at full source precision, and the 16-bit reduction is
        // applied afterwards at the target rate. The passthrough path keeps its
        // historical `i16` decode untouched.
        let block: &[i16] = match resampler.as_mut() {
            Some(stream) => {
                if !source.next_pcm_wide(&mut wide)? {
                    break;
                }
                resampled.clear();
                stream.push(&wide, &mut resampled)?;
                &resampled
            }
            None => {
                if !source.next_pcm(&mut pcm)? {
                    break;
                }
                &pcm
            }
        };
        if is_m4a {
            count_source_frames(block, properties.channels, &mut source_frames)?;
        }
        encode_chunks(
            &mut encoder,
            block,
            properties,
            &mut sink,
            &mut adts_buffer,
            &mut encoded_frames,
        )?;
    }
    if let Some(stream) = resampler.as_mut() {
        // Emitting the filter tail is not optional: without it the last
        // source frames are still inside the resampler's history buffer.
        resampled.clear();
        stream.flush(&mut resampled)?;
        if is_m4a {
            count_source_frames(&resampled, properties.channels, &mut source_frames)?;
        }
        encode_chunks(
            &mut encoder,
            &resampled,
            properties,
            &mut sink,
            &mut adts_buffer,
            &mut encoded_frames,
        )?;
    }
    source.verify()?;

    encoder
        .flush_into_buffer(&mut adts_buffer)
        .map_err(ConvertError::Encoder)?;
    sink.write_buffer(&adts_buffer, properties, &mut encoded_frames)?;

    let gapless = match (is_m4a, experiment) {
        (false, _) => None,
        (true, experiment) => Some((
            gapless::GaplessAccounting::compute(
                source_frames,
                encoded_frames,
                FRAME_LENGTH as u64,
                config.encoder_delay() as u64,
            )
            .map_err(|err| ConvertError::GaplessSignalling(err.message()))?,
            experiment.map_or(false, |experiment| experiment.edit_list),
        )),
    };
    // User metadata is read after integrity verification so corrupt or
    // tagless inputs keep today's failure semantics, and tag errors can
    // never resurrect a failed decode. ADTS never reads tags.
    let (tag_ilst, mut diagnostics) = match (is_m4a, write_tags) {
        (false, _) => (Vec::new(), TagDiagnostics::default()),
        (true, true) => {
            // Album artwork may already have been resolved once by the batch
            // preparation pass. In that case the file's own picture metadata
            // is not re-selected (no second extraction), and the member-level
            // warnings from that pass are attached here.
            let mut set = match resolved_cover {
                Some(resolved) => {
                    let mut set = meta::read_tags(&paths.input, false)?;
                    if embed_cover {
                        set.cover = resolved.cover;
                    }
                    set.warnings.extend(resolved.warnings);
                    set
                }
                None => meta::read_tags(&paths.input, true)?,
            };
            let diagnostics = TagDiagnostics {
                mapped: set.mapped_count(),
                unmapped: set.unmapped.clone(),
                warnings: set.warnings.clone(),
            };
            // External-only mode still selects artwork so invalid/unsupported
            // candidates warn, but the selected image is not serialized into
            // the M4A.
            if !embed_cover {
                set.cover = None;
            }
            (set.ilst_children()?, diagnostics)
        }
        (true, false) => {
            // `--no-tags`: report what was seen but write nothing and warn
            // about nothing. Cover art is not selected either.
            let set = meta::read_tags(&paths.input, false).unwrap_or_default();
            (
                Vec::new(),
                TagDiagnostics {
                    mapped: 0,
                    unmapped: set.unmapped,
                    warnings: Vec::new(),
                },
            )
        }
    };
    // Precomputed loudness atoms (batch album pre-pass or the degenerate
    // one-member single-file pass) extend the tag list after text atoms and
    // cover art (L2 ilst order). Loudness warnings follow tag/cover warnings.
    // ADTS and `--no-tags` conversions never carry loudness.
    let mut tag_ilst = tag_ilst;
    // Every M4A file identifies its encoder. This is deliberately independent
    // of `write_tags`: `--no-tags` omits user metadata, not the identification
    // of the generated file. It is inserted before user atoms so it cannot be
    // displaced by any source-derived metadata, and ADTS writes none.
    if is_m4a {
        tag_ilst.insert(
            0,
            meta::encoder_identification_atom(engine, &perceptual.identification_suffix())?,
        );
    }
    if let Some(precomputed) = loudness {
        debug_assert!(
            is_m4a && write_tags,
            "loudness atoms are M4A-with-tags only"
        );
        tag_ilst.extend(precomputed.atoms.iter().cloned());
        diagnostics
            .warnings
            .extend(precomputed.warnings.iter().cloned());
    }
    // Per-file notices, up front. Sources wider than 16 bits reach the encoder
    // as reduced 16-bit PCM via the decode path, and a resampled source changes
    // sample rate; both are named once per converted file. They are emitted in
    // single-file and batch runs alike (`convert_inner` runs once per file,
    // never per PCM chunk); dry runs never reach here. These are not tag
    // warnings, so `--no-tags` does not suppress them, and ADTS output carries
    // them too. The resample notice leads, because it names the change that
    // affects the output timeline.
    let mut notices = Vec::new();
    if let Some(target) = resample_target {
        notices.push(resample::notice(source_properties.sample_rate, target));
    }
    if properties.bits_per_sample > 16 {
        notices.push(dither::precision_notice(source.depth_label(), dither));
    }
    if !notices.is_empty() {
        diagnostics.warnings.splice(0..0, notices);
    }
    let output_bytes = sink.finish(gapless, &tag_ilst)?;
    sink.publish(&paths.output)?;
    Ok((
        ConversionSummary {
            properties,
            encoded_frames,
            output_bytes,
        },
        source_frames,
        diagnostics,
    ))
}

/// Publish one selected cover image next to an already-published audio file.
///
/// Publication is non-fatal by design: the audio output is already complete,
/// so an existing or unwritable cover file becomes a report, not an error.
fn publish_single_external_cover(output: &Path, cover: &meta::CoverArt) -> CoverArtReport {
    publish_single_external_bytes(output, cover.file_name(), &cover.data)
}

/// Publish one pre-selected image next to an already-published audio file.
fn publish_single_external_bytes(output: &Path, file_name: String, bytes: &[u8]) -> CoverArtReport {
    let resolved = output
        .canonicalize()
        .unwrap_or_else(|_| output.to_path_buf());
    let directory = resolved
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
        .to_path_buf();
    let action = publish_cover_file(&directory.join(&file_name), bytes);
    CoverArtReport {
        directory,
        file_name: Some(file_name),
        action,
    }
}

/// Atomically publish a cover file without ever replacing an existing path.
pub(crate) fn publish_cover_file(destination: &Path, bytes: &[u8]) -> CoverArtAction {
    match fs::symlink_metadata(destination) {
        Ok(_) => CoverArtAction::Existing,
        Err(err) if err.kind() == io::ErrorKind::NotFound => {
            match output::publish_bytes(destination, bytes) {
                Ok(()) => CoverArtAction::Written,
                // A concurrent writer won between the check and the link.
                Err(ConvertError::OutputExists(_)) => CoverArtAction::Existing,
                Err(err) => CoverArtAction::Failed {
                    message: err.to_string(),
                },
            }
        }
        Err(err) => CoverArtAction::Failed {
            message: format!("could not inspect cover destination: {err}"),
        },
    }
}

/// Add the frame count of one decoded (or resampled) block to the gapless
/// accounting, rejecting a channel-unaligned block.
fn count_source_frames(
    block: &[i16],
    channels: u32,
    source_frames: &mut u64,
) -> Result<(), ConvertError> {
    let channels = u64::from(channels);
    if (block.len() as u64) % channels != 0 {
        return Err(ConvertError::GaplessSignalling(
            "decoded PCM is not channel-aligned",
        ));
    }
    *source_frames = source_frames
        .checked_add((block.len() as u64) / channels)
        .ok_or(ConvertError::GaplessSignalling(
            "source-frame count overflowed",
        ))?;
    Ok(())
}

fn encode_chunks(
    encoder: &mut Encoder,
    pcm: &[i16],
    properties: AudioProperties,
    sink: &mut Sink,
    adts_buffer: &mut AdtsBuffer,
    encoded_frames: &mut u64,
) -> Result<(), ConvertError> {
    let samples_per_chunk = CHUNK_FRAMES * properties.channels as usize;
    for chunk in pcm.chunks(samples_per_chunk) {
        encoder
            .push_into_buffer(chunk, adts_buffer)
            .map_err(ConvertError::Encoder)?;
        sink.write_buffer(adts_buffer, properties, encoded_frames)?;
        adts_buffer.clear();
    }
    Ok(())
}

/// One of the two output containers, with its own frame-writing rules.
enum Sink {
    Adts {
        output: output::TempOutput,
        written: u64,
    },
    M4a(m4a::M4aWriter),
}

impl Sink {
    fn create(
        format: OutputFormat,
        output: &Path,
        properties: AudioProperties,
        config: EncoderConfig,
    ) -> Result<Self, ConvertError> {
        match format {
            OutputFormat::Adts => Ok(Self::Adts {
                output: output::TempOutput::create(output)?,
                written: 0,
            }),
            OutputFormat::M4a => Ok(Self::M4a(m4a::M4aWriter::create(
                output, properties, config,
            )?)),
        }
    }

    fn write_buffer(
        &mut self,
        buffer: &AdtsBuffer,
        properties: AudioProperties,
        encoded_frames: &mut u64,
    ) -> Result<(), ConvertError> {
        match self {
            Self::Adts { output, written } => {
                for frame in buffer.frames() {
                    adts::validate(frame, properties)?;
                    output.write_all(frame)?;
                    *written += frame.len() as u64;
                    *encoded_frames += 1;
                }
            }
            Self::M4a(writer) => {
                for (frame, payload) in buffer.frames().zip(buffer.raw_payloads()) {
                    adts::validate(frame, properties)?;
                    writer.write_payload(payload)?;
                    *encoded_frames += 1;
                }
            }
        }
        Ok(())
    }

    /// Finalize the container and return its final size.
    ///
    /// `gapless` carries validated accounting plus the experimental edit-list
    /// switch for M4A output; `None` (ADTS) keeps the historical behavior.
    /// `tag_ilst` holds complete `ilst` child boxes appended after the
    /// `iTunSMPB` item; it is empty for ADTS, untagged, and `--no-tags`
    /// conversions. M4A output without accounting is a broken internal
    /// invariant and fails closed instead of writing unsignalled output.
    fn finish(
        &mut self,
        gapless: Option<(gapless::GaplessAccounting, bool)>,
        tag_ilst: &[Vec<u8>],
    ) -> Result<u64, ConvertError> {
        match self {
            Self::Adts { written, .. } => Ok(*written),
            Self::M4a(writer) => match gapless {
                Some((accounting, edit_list)) => writer.finish(&accounting, edit_list, tag_ilst),
                None => Err(ConvertError::GaplessSignalling(
                    "missing gapless accounting for M4A output",
                )),
            },
        }
    }

    fn publish(self, output: &Path) -> Result<(), ConvertError> {
        match self {
            Self::Adts { output: temp, .. } => temp.publish(output),
            Self::M4a(writer) => writer.publish(output),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The opt-out instance of [`PerceptualOptions`] — both models off. This is
    /// the pre-OD-38 default and still the byte-identical baseline; it is spelt
    /// out here instead of relying on `Default`, which is perceptual-on since
    /// OD-38.
    fn off() -> PerceptualOptions {
        PerceptualOptions {
            tonality_strength: 0.0,
            absolute_threshold: false,
            ath_level_reference: PerceptualOptions::DEFAULT_ATH_LEVEL_REFERENCE,
        }
    }

    /// The perceptual suffix is the whole `\u00a9too`/summary contract: empty
    /// when nothing is active (so the historical string is reproduced
    /// byte-for-byte) and naming every active model with its settings.
    #[test]
    fn perceptual_suffix_names_exactly_the_active_models() {
        let none = off();
        assert!(!none.is_active());
        assert_eq!(none.identification_suffix(), "");

        let tonality = PerceptualOptions {
            tonality_strength: 0.75,
            ..off()
        };
        assert!(tonality.is_active());
        assert_eq!(tonality.identification_suffix(), "+tonality=0.75");

        let ath = PerceptualOptions {
            absolute_threshold: true,
            ..off()
        };
        assert!(ath.is_active());
        assert_eq!(ath.identification_suffix(), "+ath@96");

        let both = PerceptualOptions {
            tonality_strength: 1.0,
            absolute_threshold: true,
            ath_level_reference: 80.0,
        };
        assert_eq!(
            both.identification_suffix(),
            "+tonality=1+ath@80",
            "a whole-number strength must not print a trailing .0"
        );
        assert!(both.is_active());

        // OD-38 (2026-12-16): the library default is the promoted pair, and it
        // identifies both models.
        assert!(PerceptualOptions::default().is_active());
        assert_eq!(
            PerceptualOptions::default().identification_suffix(),
            "+tonality=1+ath@96"
        );

        // The suffix is a property of the settings, not of the engine: the CLI
        // refuses the Q31 combination before anything is encoded.
        assert_eq!(
            encoder_identification_labelled(PsyEngineKind::Q31, ""),
            encoder_identification(PsyEngineKind::Q31)
        );
        assert_eq!(
            encoder_identification_labelled(PsyEngineKind::Fpe, &none.identification_suffix()),
            format!("Ferrite {} (FPE)", env!("CARGO_PKG_VERSION"))
        );
    }

    /// The default instance must be an identity on the encoder configuration.
    ///
    /// `apply` always sets all three fields, so this checks the *values* it
    /// writes against a configuration built without them: that is what makes
    /// "the default is the library default" a property of the code rather than
    /// of the callers happening not to pass anything. Since OD-38 that default
    /// is the promoted perceptual pair, so `Default` and the encoder's own
    /// constructors must agree field for field.
    #[test]
    fn default_perceptual_options_do_not_change_the_configuration() {
        let base = EncoderConfig::new(48_000, 2, FRAME_LENGTH, TransportType::Adts)
            .unwrap()
            .with_psy_engine(PsyEngineKind::Fpe);
        let applied = PerceptualOptions::default().apply(base);
        assert_eq!(applied, base);
        assert_eq!(applied.tonality_strength(), 1.0);
        assert!(applied.ath_enabled());
        assert_eq!(
            applied.ath_level_reference(),
            PerceptualOptions::DEFAULT_ATH_LEVEL_REFERENCE
        );
        assert_eq!(
            applied.ath_max_db_re_fs(),
            base.ath_max_db_re_fs(),
            "the cap is the encoder's own default; the CLI does not override it"
        );

        // The opt-out is the pre-OD-38 configuration, and it is *not* the
        // library default any more.
        let opted_out = off().apply(base);
        assert_ne!(opted_out, base);
        assert_eq!(opted_out.tonality_strength(), 0.0);
        assert!(!opted_out.ath_enabled());
    }

    /// HIGH-4: the library used to accept `Q31` together with active
    /// `PerceptualOptions`, which encoded the Q31 baseline while stamping a
    /// `©too` atom naming models that never ran. The CLI has always refused
    /// that combination; `convert_inner` now enforces it for library callers
    /// too, before any path is resolved or file is created.
    #[test]
    fn q31_rejects_active_perceptual_options_without_writing_output() {
        let dir =
            std::env::temp_dir().join(format!("aac-convert-q31-perceptual-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let input = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/stereo-48k-16.flac");

        let run = |output: &Path, perceptual: PerceptualOptions| {
            convert_file_with_format_tags_cover_art_vbr_engine_and_perceptual(
                &input,
                output,
                OutputFormat::M4a,
                true,
                CoverArtMode::Embedded,
                VbrMode::Vbr6,
                PsyEngineKind::Q31,
                perceptual,
            )
        };

        for (case, perceptual) in [
            (
                "tonality",
                PerceptualOptions {
                    tonality_strength: 1.0,
                    ..off()
                },
            ),
            (
                "ath",
                PerceptualOptions {
                    absolute_threshold: true,
                    ..off()
                },
            ),
            (
                "both",
                PerceptualOptions {
                    tonality_strength: 1.0,
                    absolute_threshold: true,
                    ath_level_reference: 96.0,
                },
            ),
        ] {
            let output = dir.join(format!("rejected-{case}.m4a"));
            let err = run(&output, perceptual)
                .expect_err("Q31 with active perceptual models must be rejected");
            assert!(
                matches!(err, ConvertError::PerceptualModelsRequireFpe),
                "unexpected error for {case}: {err}"
            );
            assert!(
                !output.exists(),
                "a rejected request must leave no output file"
            );
        }

        // Control: the Q31 reference arm with the models off is still valid.
        // The opt-out is written out explicitly: the *default* instance is
        // perceptual-on since OD-38 and is rejected on Q31 by design.
        let control = dir.join("q31-baseline.m4a");
        run(&control, off()).expect("plain Q31 must keep working through the library");
        assert!(control.exists(), "the control conversion must write output");

        // The default instance is a Q31 rejection too — the promotion must not
        // have opened a path that stamps models the reference lane ignores.
        let default_arm = dir.join("q31-default.m4a");
        let err = run(&default_arm, PerceptualOptions::default())
            .expect_err("the perceptual default is not a valid Q31 request");
        assert!(matches!(err, ConvertError::PerceptualModelsRequireFpe));
        assert!(!default_arm.exists());

        let _ = fs::remove_dir_all(&dir);
    }

    fn encode(pcm: &[i16], chunked: bool) -> Vec<Vec<u8>> {
        let config = EncoderConfig::new(48_000, 2, FRAME_LENGTH, TransportType::Adts).unwrap();
        let mut encoder = Encoder::new(config).unwrap();
        let mut frames = Vec::new();
        if chunked {
            let mut buffer = AdtsBuffer::with_capacity(CHUNK_ADTS_BYTES, FRAMES_PER_CHUNK);
            let samples_per_chunk = CHUNK_FRAMES * 2;
            for chunk in pcm.chunks(samples_per_chunk) {
                encoder.push_into_buffer(chunk, &mut buffer).unwrap();
                frames.extend(buffer.frames().map(<[u8]>::to_vec));
                buffer.clear();
            }
            encoder.flush_into_buffer(&mut buffer).unwrap();
            frames.extend(buffer.frames().map(<[u8]>::to_vec));
        } else {
            frames.extend(
                encoder
                    .push(pcm)
                    .unwrap()
                    .iter()
                    .map(|frame| frame.bytes.clone()),
            );
            frames.extend(
                encoder
                    .flush()
                    .unwrap()
                    .iter()
                    .map(|frame| frame.bytes.clone()),
            );
        }
        frames
    }

    #[test]
    fn encoder_error_display_includes_frame_and_reason() {
        use ferrite_aac::aac_enc::encoder::EncodeFailure;
        use std::error::Error as _;

        let error = ConvertError::Encoder(EncodeError::FrameFailed {
            frame_index: 1496,
            completed_before: 0,
            kind: EncodeFailure::SkippedFrame {
                notes: vec!["frontend mismatch".to_string()],
            },
        });
        let text = error.to_string();
        assert!(text.contains("AAC encoding failed"), "{text}");
        assert!(text.contains("frame 1496"), "{text}");
        assert!(text.contains("frame skipped"), "{text}");
        assert!(text.contains("frontend mismatch"), "{text}");
        assert!(text.contains("no output file was published"), "{text}");
        assert!(
            error
                .source()
                .expect("encoder error source")
                .to_string()
                .contains("frame 1496"),
            "source chain must preserve the frame error"
        );
    }

    #[test]
    fn chunking_preserves_encoder_output_and_adt_sequence() {
        let frame_count = 12_000i32;
        let pcm: Vec<i16> = (0..frame_count)
            .flat_map(|i| {
                let left = (i * 2 - frame_count) as i16;
                let right = (frame_count - i * 2) as i16;
                [left, right]
            })
            .collect();

        let chunked = encode(&pcm, true);
        let direct = encode(&pcm, false);
        assert!(!chunked.is_empty());
        assert_eq!(chunked, direct);

        let properties = AudioProperties {
            sample_rate: 48_000,
            channels: 2,
            bits_per_sample: 16,
        };
        for frame in &chunked {
            adts::validate(frame, properties).unwrap();
        }
    }

    #[test]
    fn output_format_inference_is_documented() {
        use std::path::Path;

        assert_eq!(
            OutputFormat::from_output_path(Path::new("song.m4a")),
            OutputFormat::M4a
        );
        assert_eq!(
            OutputFormat::from_output_path(Path::new("song.MP4")),
            OutputFormat::M4a
        );
        for adts in ["song.aac", "song.adts", "song", "song.bin"] {
            assert_eq!(
                OutputFormat::from_output_path(Path::new(adts)),
                OutputFormat::Adts,
                "{adts}"
            );
        }
        assert_eq!(OutputFormat::Adts.to_string(), "ADTS");
        assert_eq!(OutputFormat::M4a.to_string(), "M4A");
    }

    #[test]
    fn validate_accepts_only_16_24_and_32_bit() {
        for bits in [16u32, 24, 32] {
            AudioProperties {
                sample_rate: 48_000,
                channels: 2,
                bits_per_sample: bits,
            }
            .validate(ResampleMode::Off)
            .unwrap();
        }
        // Focused rejection coverage without binary fixtures: 8/12/20-bit
        // integer, 64-bit float, and other exotic depths reach the same gate
        // and must keep failing closed.
        for bits in [8u32, 12, 20, 64] {
            match (AudioProperties {
                sample_rate: 48_000,
                channels: 2,
                bits_per_sample: bits,
            })
            .validate(ResampleMode::Off)
            {
                Err(ConvertError::UnsupportedBitDepth(got)) => assert_eq!(got, bits),
                other => panic!("bits={bits}: expected UnsupportedBitDepth, got {other:?}"),
            }
        }
    }
}
