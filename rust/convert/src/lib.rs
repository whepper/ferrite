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
//! `iTunSMPB` and standard `edts`/`elst` gapless signalling with the
//! Apple-style brand so honoring decoders present exactly the source audio.
//! `mvhd`/`tkhd` report the trimmed source presentation duration while `mdhd`
//! keeps the encoded media timeline; two-frame streams omit the edit list and
//! rely on `iTunSMPB` only. M4A additionally carries the core Vorbis-comment
//! text tags (title, artist, album, track and disc numbers with totals, album
//! artist, date/year, genre, composer, comment), the extended native atoms
//! (lyrics, grouping, copyright, compilation flag, BPM, sort-order fields), a
//! `----` freeform atom for every other text tag, and at most one JPEG/PNG
//! cover image. Cover art can be embedded in the `covr` atom,
//! extracted as `cover.jpg`/`cover.png`, or both; ADTS carries no tags or
//! cover art. See the README.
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

//! A note on [`ConvertError`]: its `Muxer` variant exposes the pinned
//! `shiguredo_mp4` muxer's error type directly, so a muxer dependency
//! upgrade is a semver-visible change for downstream matches. This is
//! deliberate: the typed muxer error (and its `source()` chain) is more
//! useful than an opaque string, and the dependency is pinned.
//!
//! ## Examples
//!
//! Convert one file with the defaults (ADTS output, VBR-6) via
//! [`convert_file`]:
//!
//! ```no_run
//! use std::path::Path;
//!
//! let summary = aac_convert::convert_file(
//!     Path::new("input.flac"),
//!     Path::new("output.aac"),
//! )
//! .unwrap();
//! assert!(summary.encoded_frames > 0);
//! ```
//!
//! Use [`convert_file_with_options`] for M4A output or any other option.
//! Start from [`ConvertOptions::default()`] and override only the fields
//! you need; the field names below map to the CLI flags of the same name:
//!
//! ```no_run
//! use std::path::Path;
//!
//! use aac_convert::{
//!     convert_file_with_options, ConvertOptions, DitherMode, OutputFormat, ResampleMode,
//! };
//!
//! let options = ConvertOptions {
//!     format: OutputFormat::M4a,
//!     resample: ResampleMode::Auto, // --resample auto
//!     // --dither tpdf (the default), or DitherMode::None for --dither none
//!     dither: DitherMode::Tpdf,
//!     // --bitrate 128: CBR total bit/s, overrides vbr_mode
//!     target_bitrate_bps: Some(128_000),
//!     ..ConvertOptions::default()
//! };
//!
//! let (summary, diagnostics, _cover_art) = convert_file_with_options(
//!     Path::new("input.wav"),
//!     Path::new("output.m4a"),
//!     &options,
//! )
//! .unwrap();
//! assert!(summary.output_bytes > 0);
//! for warning in &diagnostics.warnings {
//!     eprintln!("warning: {warning}");
//! }
//! ```

#![warn(missing_docs)]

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
pub mod settings;

pub use dither::DitherMode;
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
pub(crate) const CHUNK_FRAMES: usize = 8_000;

/// Upper bound on the ADTS frames one [`CHUNK_FRAMES`] push can complete:
/// every `FRAME_LENGTH`-sample frame needs one drain slot, plus the partial
/// tail.
const FRAMES_PER_CHUNK: usize = CHUNK_FRAMES / FRAME_LENGTH + 1;

/// Byte capacity reserved once for the reusable ADTS frame buffer, sized for
/// the widest frame the 13-bit ADTS length field can describe.
const CHUNK_ADTS_BYTES: usize = FRAMES_PER_CHUNK * 8191;

/// Output container written by the converter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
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
#[non_exhaustive]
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
/// reference arm ignores them and rejects an active set. `Default` is
/// **both models off since OD-42** (2026-12-18, reversing the OD-38
/// promotion; `tonality_strength = 0.0`, ATH off, `L_ref = 96 dB SPL` kept
/// for opt-in), matching `ferrite_aac::aac_enc::config::EncoderConfig`'s own
/// constructors, so a default-constructed value continues to be an identity
/// on the configuration. The default (`tonality_strength = 0.0`,
/// `absolute_threshold = false`) is also what `aac-convert --no-perceptual`
/// resolves to and leaves the output **bit-identical** to the pre-OD-38 FPE
/// default; the OD-38 pair remains the explicit opt-in.
///
/// Nothing here is a quality claim: neither model has decoder-backed
/// validation yet (ADR-0006 D-6). They exist so A/B material can be produced.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PerceptualOptions {
    /// Tonality-corrected masking strength in `0.0..=1.0` (ADR-0006 §2).
    /// `0.0` (the default since OD-42) disables the model and skips its
    /// measurement; `1.0` (the OD-38 default) applies the full deviation.
    pub tonality_strength: f64,
    /// Frequency-dependent absolute threshold of hearing (ADR-0006 §3).
    /// `false` (the default since OD-42; `true` was the OD-38 default).
    pub absolute_threshold: bool,
    /// Playback level reference for the ATH: the dB SPL assumed for `0 dBFS`
    /// (ADR-0006 decision A-1). Only read when `absolute_threshold` is set.
    pub ath_level_reference: f64,
}

impl Default for PerceptualOptions {
    fn default() -> Self {
        Self {
            // OD-42 (2026-12-18): demoted from the OD-38 promotion back to
            // `0.0` / `false` — the pre-OD-38 default, also the explicit
            // opt-out — so this type follows the encoder library's
            // perceptual default (both models opt-in).
            tonality_strength: 0.0,
            absolute_threshold: false,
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
#[non_exhaustive]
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
#[non_exhaustive]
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
#[non_exhaustive]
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
#[non_exhaustive]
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
/// Counts what the mapping produced for one input: native atoms actually
/// written, freeform atoms written, keys not copied in any form, and warnings
/// for malformed, invalid, unsupported, or genuinely lossy values. Missing
/// optional fields (including absent artwork) are silent. Warnings never fail
/// the conversion. ADTS conversions and `--no-tags` M4A conversions report no
/// mapped atoms; `--no-tags` additionally suppresses warnings while keys
/// that would not be copied are still counted.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct TagDiagnostics {
    /// Number of native M4A metadata atoms written (`0`–`20`): the text,
    /// `trkn`/`disk`, `tmpo` and `cpil` atoms. Freeform atoms and cover art
    /// are not counted here.
    pub mapped: usize,
    /// Freeform `----` atom names written (`mean com.apple.iTunes`), sorted.
    pub freeform: Vec<String>,
    /// Distinct source keys that were not written in any form, lowercased
    /// and sorted. This includes the converter-owned keys (`encoder` and
    /// the ReplayGain/iTunNORM names), which the output replaces with its
    /// own values; the `tags not copied` warning in [`Self::warnings`]
    /// names the keys that are genuinely lost.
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
/// models, the 16-bit reduction policy, and the Hi-Res resampling
/// policy. [`Default`] is the historical behavior in every field except
/// `resample`, which defaults to [`ResampleMode::Auto`]: `Auto` engages
/// only above 48 kHz, so a default-constructed value still reproduces the
/// pre-resampling output exactly for every input that used to succeed
/// (44.1/48 kHz passes through untouched), while Hi-Res input that used to
/// be rejected now converts. Set [`ResampleMode::Off`] explicitly to
/// restore the historical rejection.
///
/// Construction policy (1.x): the fields are the supported construction
/// surface. Construct with a struct literal ending in
/// `..Default::default()` (or mutate a `Default` value) so that fields
/// added in a minor release (such as `target_bitrate_bps`) default
/// correctly instead of breaking the literal.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ConvertOptions {
    /// Output container written.
    pub format: OutputFormat,
    /// Write user metadata atoms for M4A output (`--no-tags` sets `false`).
    pub write_tags: bool,
    /// Cover-art handling for M4A output with tags enabled.
    pub cover_art: CoverArtMode,
    /// VBR profile for encoding (VBR-1 through VBR-7; default VBR-6).
    /// Used only when `target_bitrate_bps` is `None`; see that field.
    pub vbr_mode: VbrMode,
    /// CBR target bitrate in bit/s (total, all channels), or `None`
    /// (the default) for VBR encoding via `vbr_mode`.
    ///
    /// When `Some(bps)`, the conversion encodes in constrained CBR mode
    /// at that target (validated per file by the encoder library:
    /// 16 000 bit/s per effective channel minimum, up to 256 000 bit/s
    /// mono / 160 000 bit/s per effective channel) and `vbr_mode` is
    /// ignored — the psychoacoustic profile is the encoder library's
    /// nearest-profile mapping for the target. The CLI enforces
    /// `--vbr`/`--bitrate` mutual exclusion by flag presence; library
    /// callers set exactly one of the two selections, and this field
    /// taking precedence is the documented library rule. The default
    /// `None` reproduces the historical VBR output byte-for-byte.
    pub target_bitrate_bps: Option<u32>,
    /// Psychoacoustic engine for encoding.
    pub engine: PsyEngineKind,
    /// FPE perceptual models (FPE-only; off by default since OD-42).
    pub perceptual: PerceptualOptions,
    /// Reduction policy for sources wider than 16 bits.
    pub dither: DitherMode,
    /// Hi-Res resampling (`--resample`). The default,
    /// [`ResampleMode::Auto`], keeps 44.1/48 kHz untouched and resamples
    /// only rates above 48 kHz; [`ResampleMode::Off`] rejects anything but
    /// 44.1/48 kHz exactly as before resampling existed.
    pub resample: ResampleMode,
}

impl Default for ConvertOptions {
    fn default() -> Self {
        Self {
            format: OutputFormat::Adts,
            write_tags: true,
            cover_art: CoverArtMode::Embedded,
            vbr_mode: VbrMode::Vbr6,
            target_bitrate_bps: None,
            engine: PsyEngineKind::default(),
            perceptual: PerceptualOptions::default(),
            dither: DitherMode::default(),
            resample: ResampleMode::default(),
        }
    }
}

/// Failure of a single-file conversion.
#[derive(Debug)]
#[non_exhaustive]
pub enum ConvertError {
    /// The input could not be opened or inspected.
    InputOpen(PathBuf, io::Error),
    /// The input exists but is not a regular file.
    InputNotFile(PathBuf),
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
    ///
    /// This exposes the pinned muxer's error type
    /// (`shiguredo_mp4::mux::MuxError`) directly and keeps it in the
    /// `source()` chain; a muxer upgrade is therefore semver-visible.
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
                 (use --resample auto for input above 48 kHz, or --resample 44100|48000 \
                 for any rate)"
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
    /// when `resample` can convert it, so [`ResampleMode::Off`] keeps
    /// rejecting Hi-Res input with
    /// [`ConvertError::UnsupportedSampleRate`], the default `Auto` accepts
    /// every rate above 48 kHz, and a rate that is already the chosen target
    /// stays on the untouched passthrough path.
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
/// This keeps the original M7.3 behavior (including an explicit
/// [`ResampleMode::Off`]). Use [`convert_file_with_options`] to select M4A
/// or any other option; its [`Default`] value for every field except
/// `resample` reproduces this function's conversion apart from the output
/// format, and `Auto` resampling leaves every 44.1/48 kHz conversion
/// byte-identical to it.
///
/// Per-file warnings (tag issues, the precision notice, cover-art outcomes)
/// are not returned by this function; use [`convert_file_with_options`] to
/// inspect them. Only the precision notice can arise here, as ADTS output
/// never carries tags or cover art.
///
/// The destination is written through a temporary file in its parent
/// directory and published by an atomic hard link only after decoding, encoder
/// flush, output validation, file flush, and sync have succeeded. The hard link
/// fails if the destination already exists, so an existing output is never
/// replaced. Filesystems that do not support hard links fail the conversion;
/// there is no check-then-rename fallback.
pub fn convert_file(input: &Path, output: &Path) -> Result<ConversionSummary, ConvertError> {
    convert_inner(
        input,
        output,
        OutputFormat::Adts,
        true,
        true,
        None,
        None,
        VbrMode::Vbr6,
        None,
        PsyEngineKind::default(),
        PerceptualOptions::default(),
        DitherMode::default(),
        ResampleMode::Off,
    )
    .map(|(summary, _, _)| summary)
}

/// Shared implementation of the cover-art-aware entry points behind
/// [`convert_file_with_options`].
#[allow(clippy::too_many_arguments)]
fn convert_file_with_artwork(
    input: &Path,
    output: &Path,
    format: OutputFormat,
    write_tags: bool,
    write_loudness: bool,
    cover_art: CoverArtMode,
    vbr_mode: VbrMode,
    target_bitrate_bps: Option<u32>,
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
    let loudness = if interesting && write_loudness {
        Some(loudness::analyze_single(input, resample))
    } else {
        None
    };
    let (summary, _, diagnostics) = convert_inner(
        input,
        output,
        format,
        write_tags,
        embed,
        conversion_cover,
        loudness.as_ref(),
        vbr_mode,
        target_bitrate_bps,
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
/// This is the full single-file entry point: every option the converter
/// supports is a [`ConvertOptions`] field. [`ConvertOptions::resample`]
/// additionally allows Hi-Res input to be
/// converted: [`ResampleMode::Auto`] keeps 44.1/48 kHz untouched and maps
/// 88.2/176.4 kHz to 44.1 kHz and every other rate above 48 kHz to 48 kHz
/// (rates below 44.1 kHz are rejected under `auto`), and
/// [`ResampleMode::Fixed`] converts anything not already at the chosen rate.
/// When the stream is resampled, the encoder, the M4A timescale, the `iTunSMPB`
/// source-frame count, and [`ConversionSummary::properties`] all use the
/// **target** rate and the exact resampled frame count. A per-file notice
/// (`96000 Hz → 48000 Hz (resampled)`) is prepended to the tag diagnostics.
///
/// With [`ConvertOptions::resample`] at [`ResampleMode::Off`], nothing in
/// this function differs from the pre-resampling converter; `Off` is no
/// longer the default (`Auto` is), but it remains available explicitly.
pub fn convert_file_with_options(
    input: &Path,
    output: &Path,
    options: &ConvertOptions,
) -> Result<(ConversionSummary, TagDiagnostics, Vec<CoverArtReport>), ConvertError> {
    convert_file_with_options_and_loudness(input, output, options, true)
}

/// Variant of [`convert_file_with_options`] with explicit loudness control:
/// `write_loudness == false` (the CLI `--no-loudness` flag) skips the loudness
/// analysis and writes no ReplayGain/iTunNORM atoms while keeping all other
/// tags. It is a separate function rather than a `ConvertOptions` field
/// because adding a field to that exhaustively constructible struct would be
/// a semver-major change.
pub fn convert_file_with_options_and_loudness(
    input: &Path,
    output: &Path,
    options: &ConvertOptions,
    write_loudness: bool,
) -> Result<(ConversionSummary, TagDiagnostics, Vec<CoverArtReport>), ConvertError> {
    convert_file_with_artwork(
        input,
        output,
        options.format,
        options.write_tags,
        write_loudness,
        options.cover_art,
        options.vbr_mode,
        options.target_bitrate_bps,
        options.engine,
        options.perceptual,
        options.dither,
        options.resample,
    )
}

/// Convert one FLAC, WAV, AIFF, or ALAC file with explicit metadata control plus precomputed
/// loudness atoms (batch loudness pre-pass).
///
/// Batch-internal variant of the single-file conversion: like
/// [`convert_file_with_options`], except the loudness
/// atoms and warnings are supplied by the caller (album pre-pass) instead of
/// being analyzed for a degenerate one-member album. `None` writes no
/// loudness atoms; M4A conversions with tags and `None` behave exactly like
/// the pre-loudness converter. `write_loudness` is `false` when the caller
/// opted out of loudness (`--no-loudness`): the batch pre-pass then does not
/// run and `None` is expected for every M4A-with-tags entry.
#[allow(clippy::too_many_arguments)]
pub(crate) fn convert_file_with_format_tags_and_loudness(
    input: &Path,
    output: &Path,
    format: OutputFormat,
    write_tags: bool,
    write_loudness: bool,
    embed_cover: bool,
    resolved_cover: Option<ResolvedCover>,
    loudness: Option<&loudness::FileLoudness>,
    vbr_mode: VbrMode,
    target_bitrate_bps: Option<u32>,
    engine: PsyEngineKind,
    perceptual: PerceptualOptions,
    dither: DitherMode,
    resample: ResampleMode,
) -> Result<(ConversionSummary, TagDiagnostics), ConvertError> {
    if matches!(format, OutputFormat::M4a) && write_tags && write_loudness {
        debug_assert!(
            loudness.is_some(),
            "batch M4A conversions with tags always carry pre-pass loudness"
        );
    }
    convert_inner(
        input,
        output,
        format,
        write_tags,
        embed_cover,
        resolved_cover,
        loudness,
        vbr_mode,
        target_bitrate_bps,
        engine,
        perceptual,
        dither,
        resample,
    )
    .map(|(summary, _, diagnostics)| (summary, diagnostics))
}

#[allow(clippy::too_many_arguments)]
fn convert_inner(
    input: &Path,
    output: &Path,
    format: OutputFormat,
    write_tags: bool,
    embed_cover: bool,
    resolved_cover: Option<ResolvedCover>,
    loudness: Option<&loudness::FileLoudness>,
    vbr_mode: VbrMode,
    target_bitrate_bps: Option<u32>,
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

    // Rate-control selection: a CBR target (`target_bitrate_bps`) takes
    // precedence over the VBR profile; `None` keeps the historical VBR
    // construction byte-for-byte. An out-of-range CBR target fails here,
    // before any temporary output exists, as `EncoderConfig` — the
    // per-file channel count is only known at this point.
    let config = match target_bitrate_bps {
        Some(bitrate_bps) => EncoderConfig::new_cbr(
            properties.sample_rate,
            properties.channels,
            FRAME_LENGTH,
            TransportType::Adts,
            bitrate_bps,
        ),
        None => EncoderConfig::new_with_mode(
            properties.sample_rate,
            properties.channels,
            FRAME_LENGTH,
            TransportType::Adts,
            vbr_mode,
        ),
    }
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
    // Source frames are counted for M4A output so gapless accounting can be
    // validated before publication. The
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

    let gapless = is_m4a.then(|| {
        gapless::GaplessAccounting::compute(
            source_frames,
            encoded_frames,
            FRAME_LENGTH as u64,
            config.encoder_delay() as u64,
        )
        .map_err(|err| ConvertError::GaplessSignalling(err.message()))
    });
    let gapless = match gapless {
        Some(result) => Some(result?),
        None => None,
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
            // Keys that no atom can carry are reported once per file, after
            // the tag and cover warnings and before the loudness warnings.
            let not_copied = set.not_copied_warnings(loudness.is_some());
            set.warnings.extend(not_copied);
            let diagnostics = TagDiagnostics {
                mapped: set.mapped_count(),
                freeform: set.freeform_names(),
                unmapped: set.unmapped(),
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
                    freeform: Vec::new(),
                    unmapped: set.unmapped(),
                    warnings: Vec::new(),
                },
            )
        }
    };
    // Precomputed loudness atoms (batch album pre-pass or the degenerate
    // one-member single-file pass) extend the tag list after text atoms and
    // cover art (L2 ilst order). Loudness warnings follow tag/cover warnings.
    // ADTS, `--no-tags`, and `--no-loudness` conversions never carry loudness.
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
    // as reduced 16-bit PCM via the decode path, a resampled source changes
    // sample rate, and hot input may have been clamped to full scale; each is
    // named once per converted file. They are emitted in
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
    // Hot input clamped to full scale during the encode reduction (or the
    // resampler's pre-filter clamp) warns exactly once per file, alongside
    // the precision notice; the accounting never alters encoded bytes.
    let clip_warning = match resampler.as_ref() {
        Some(stream) => stream.clip_stats().warning(),
        None => source.clip_stats().warning(),
    };
    if let Some(warning) = clip_warning {
        notices.push(warning);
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
    /// `gapless` carries the validated accounting for M4A output; `None`
    /// (ADTS) keeps the historical behavior. `tag_ilst` holds complete
    /// `ilst` child boxes appended after the `iTunSMPB` item; it is empty
    /// for ADTS, untagged, and `--no-tags` conversions. M4A output without
    /// accounting is a broken internal invariant and fails closed instead
    /// of writing unsignalled output.
    fn finish(
        &mut self,
        gapless: Option<gapless::GaplessAccounting>,
        tag_ilst: &[Vec<u8>],
    ) -> Result<u64, ConvertError> {
        match self {
            Self::Adts { written, .. } => Ok(*written),
            Self::M4a(writer) => match gapless {
                Some(accounting) => writer.finish(&accounting, tag_ilst),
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
    /// out here instead of relying on `Default` (both-off since OD-42;
    /// perceptual-on under OD-38).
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

        // OD-42 (2026-12-18): the library default is both models off, so it
        // identifies neither. Superseded OD-38 expectation retained verbatim:
        // default active with suffix "+tonality=1+ath@96".
        assert!(!PerceptualOptions::default().is_active());
        assert_eq!(PerceptualOptions::default().identification_suffix(), "");

        // The suffix is a property of the settings, not of the engine: the CLI
        // refuses the Q31 combination before anything is encoded.
        assert_eq!(
            meta::encoder_identification_labelled(
                PsyEngineKind::Fpe,
                &none.identification_suffix()
            ),
            format!("Ferrite {} (FPE)", env!("CARGO_PKG_VERSION"))
        );
    }

    /// The default instance must be an identity on the encoder configuration.
    ///
    /// `apply` always sets all three fields, so this checks the *values* it
    /// writes against a configuration built without them: that is what makes
    /// "the default is the library default" a property of the code rather than
    /// of the callers happening not to pass anything. Since OD-42 that default
    /// is both models off (the OD-38 promoted pair superseded), so `Default`
    /// and the encoder's own constructors must agree field for field.
    #[test]
    fn default_perceptual_options_do_not_change_the_configuration() {
        let base = EncoderConfig::new(48_000, 2, FRAME_LENGTH, TransportType::Adts)
            .unwrap()
            .with_psy_engine(PsyEngineKind::Fpe);
        let applied = PerceptualOptions::default().apply(base);
        assert_eq!(applied, base);
        assert_eq!(applied.tonality_strength(), 0.0);
        assert!(!applied.ath_enabled());
        assert_eq!(
            applied.ath_level_reference(),
            PerceptualOptions::DEFAULT_ATH_LEVEL_REFERENCE
        );
        assert_eq!(
            applied.ath_max_db_re_fs(),
            base.ath_max_db_re_fs(),
            "the cap is the encoder's own default; the CLI does not override it"
        );

        // The opt-out is the pre-OD-38 configuration; since OD-42 it *is*
        // the library default (under OD-38 it was not). The explicit opt-in
        // pair is the configuration that now differs from the default.
        let opted_out = off().apply(base);
        assert_eq!(opted_out, base);
        assert_eq!(opted_out.tonality_strength(), 0.0);
        assert!(!opted_out.ath_enabled());
        let opted_in = PerceptualOptions {
            tonality_strength: 1.0,
            absolute_threshold: true,
            ath_level_reference: PerceptualOptions::DEFAULT_ATH_LEVEL_REFERENCE,
        }
        .apply(base);
        assert_ne!(opted_in, base);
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
            convert_file_with_options(
                &input,
                output,
                &ConvertOptions {
                    format: OutputFormat::M4a,
                    write_tags: true,
                    cover_art: CoverArtMode::Embedded,
                    vbr_mode: VbrMode::Vbr6,
                    engine: PsyEngineKind::Q31,
                    perceptual,
                    ..Default::default()
                },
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
        // The opt-out is written out explicitly here.
        let control = dir.join("q31-baseline.m4a");
        run(&control, off()).expect("plain Q31 must keep working through the library");
        assert!(control.exists(), "the control conversion must write output");

        // OD-42 (2026-12-18): the default instance is both-models-off, so it
        // is a valid Q31 request now (under OD-38 the perceptual-on default
        // was rejected here by design; that expectation is superseded).
        let default_arm = dir.join("q31-default.m4a");
        run(&default_arm, PerceptualOptions::default())
            .expect("the both-off default is a valid Q31 request");
        assert!(default_arm.exists());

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
                    .map(|frame| frame.bytes().to_vec()),
            );
            frames.extend(
                encoder
                    .flush()
                    .unwrap()
                    .iter()
                    .map(|frame| frame.bytes().to_vec()),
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
