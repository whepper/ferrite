use std::ffi::OsStr;
use std::fs;
use std::io::{self, IsTerminal, Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicU64, Ordering};

use aac_convert::batch::{
    default_jobs, execute_plan_with_options_events_cancel_and_loudness, plan_batch,
    BatchFileOutcome, BatchOptions,
};
use aac_convert::progress::ProgressEvent;
use aac_convert::settings::{
    resolve_encoding, validate_ath_level_reference, validate_bitrate_kbps, validate_jobs,
    validate_tonality, EncodingRequest, PerceptualRequest, RateControl, BITRATE_MAX_KBPS,
    BITRATE_MIN_KBPS,
};
use aac_convert::{
    convert_file_with_options_and_loudness, ConvertOptions, CoverArtAction, CoverArtMode,
    CoverArtReport, DitherMode, OutputFormat, PerceptualOptions, ResampleMode,
};
use ferrite_aac::aac_enc::config::{
    EncoderConfig, PsyEngineKind, TransportType, VbrMode, FRAME_LENGTH,
};

mod cli_progress;

const APP_NAME: &str = "aac-convert";
/// Single source of truth for the application and encoder version: Cargo
/// package metadata. The library crate builds the `©too` encoder value from
/// the same variable.
const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Mirror of the library's internal encoder-identification formatting
/// (crate-private since 1.0). The binary and the M4A `©too` atom must report
/// the same version and lane, so keep this in sync with `meta` in the
/// library crate; the metadata and CLI tests pin both strings.
fn encoder_identification_labelled(engine: PsyEngineKind, suffix: &str) -> String {
    format!(
        "Ferrite {} ({}{})",
        env!("CARGO_PKG_VERSION"),
        engine_label(engine),
        suffix
    )
}

/// Short display label for the psychoacoustic lane (see
/// [`encoder_identification_labelled`]).
fn engine_label(engine: PsyEngineKind) -> &'static str {
    match engine {
        PsyEngineKind::Fpe => "FPE",
        PsyEngineKind::Q31 => "Q31",
        _ => "unknown",
    }
}

const USAGE: &str = "\
Usage: aac-convert [--format adts|m4a] [--vbr 1|2|3|4|5|6|7 | --bitrate <kbps>] [--engine fpe|q31]
                   [--tonality 0.0..1.0] [--ath|--no-ath] [--ath-lref dB]
                   [--no-perceptual] [--dither tpdf|none]
                   [--resample off|auto|44100|48000]
                   [--cover-art embedded|external|both] [--no-tags] [--no-loudness]
                   <input.flac|.wav|.aiff|.aif|.m4a> <output>
       aac-convert [--format m4a|adts] [--vbr 1|2|3|4|5|6|7 | --bitrate <kbps>] [--engine fpe|q31]
                   [--tonality 0.0..1.0] [--ath|--no-ath] [--ath-lref dB]
                   [--no-perceptual] [--dither tpdf|none]
                   [--resample off|auto|44100|48000]
                   [--recursive|--no-recursive] [--dry-run]
                   [--skip-existing] [--no-tags] [--no-loudness] [--jobs N]
                   [--cover-art embedded|external|both] [-v|--verbose] [-q|--quiet]
                   <input-dir> <output-root>
       aac-convert [options] -o <output> <input>
                   (-o - writes encoded audio to stdout; input - reads stdin)

Convert FLAC, WAV, AIFF, or ALAC-in-M4A files (44.1 kHz or 48 kHz, mono or
stereo) to AAC-LC using the native Ferrite Rust AAC-LC encoder (VBR-6
default, derived from FDK AAC). 16-bit input is used as-is. 24-bit integer,
32-bit integer, and 32-bit float input is reduced to 16-bit PCM before
encoding (one warning per file) with deterministic TPDF dither by default;
--dither none restores plain truncation. Other bit depths (8-bit, 64-bit
float) are rejected. Higher sample rates (88.2, 96, 176.4, 192 kHz, ...) are
converted under the default --resample auto, or rejected with
--resample off. MP4
files are accepted only when their audio track is ALAC — an AAC `.m4a`
input is rejected.

A regular file input converts one file; a directory input converts every
discovered FLAC/WAV/AIFF/ALAC file, mirroring the input structure.

Output format:
  --format m4a    Audio-only MP4/M4A container
  --format adts   ADTS AAC stream (engineering/test output)

Output destination:
  -o <output>, --output <output>
                  Output path instead of the second positional argument;
                  -o - (or --output -) writes encoded audio to stdout.
                  Both -o and --output accept a separate or =-joined value,
                  and -o<output> glued is accepted too.

VBR profile:
  --vbr 1..7     Select VBR-1 through VBR-7 (default: 6). VBR-1..VBR-5 are the
                 upstream FDK AAC profiles; VBR-6 is the Ferrite default
                 (VBR-5 settings with 20 kHz bandwidth instead of 19 293 Hz).
                 VBR-7 is an opt-in Ferrite top tier (VBR-6 settings with
                 quality factor 0.035, tuned to ~256 kbit/s music average)
                 that spends substantially more bits.

CBR target bitrate (mutually exclusive with --vbr):
  --bitrate <kbps>
                 Encode at a constant/constrained target bitrate of
                 <kbps> kbit/s total (all channels), e.g. --bitrate 128.
                 Delivered average bitrate tracks the target within a
                 few percent (ADTS header included; M4A payload runs
                 the ~2.6 kbit/s header rate below it). Supported range
                 is 16..=320 kbit/s overall, validated per file against
                 the channel count (mono 16..=256, stereo 32..=320).
                 Passing --vbr and --bitrate together is an error.
                 A trailing k is accepted (--bitrate 128k).

Psychoacoustic engine:
  --engine fpe   Floating-point psychoacoustic engine (FPE) - default
  --engine q31   Q31 fixed-point engine (selectable numerical reference)
Both engines are production-supported. Every M4A file records the encoder
identity as \"Ferrite <version> (<engine>)\" in its container (c)too atom,
independent of --no-tags. ADTS has no metadata container, so for ADTS output
the identity appears only in this tool's summary line.

Perceptual models (FPE only; OFF by default for both engines):
  --tonality <0.0..=1.0>  Tonality-corrected masking strength. Tonal bands get
                          tighter thresholds and noise-like bands looser ones,
                          bounded to +/-3 dB. Off by default (0.0); 1.0 enables
                          full strength on --engine fpe.
  --ath                   Enable the frequency-dependent absolute threshold of
                          hearing (ISO 226:2003), so bands below the threshold
                          at the assumed playback level stop receiving bits.
                          Off by default; this flag enables it on --engine fpe.
  --no-ath                Disable the ATH on FPE (already off by default);
                          an explicit --tonality is unaffected.
  --ath-lref <dB SPL>     Playback level assumed for 0 dBFS (default: 96.0).
                          Requires the ATH to be on.
  --no-perceptual         One-flag opt-out: baseline FPE (tonality 0, ATH off),
                          byte-identical to the engine's own default. Same as
                          --tonality 0 --no-ath.
--engine q31 keeps both models off and rejects an explicit request for them
(exit 2), because the Q31 reference engine ignores them. Active models are
named in the M4A (c)too tag and in this tool's summary and batch header lines,
e.g. Ferrite <version> (FPE+tonality=1+ath@96). Neither model has
decoder-backed quality validation yet, so both are off by default (OD-42);
--no-perceptual selects the same historical baseline explicitly.

16-bit reduction (sources wider than 16 bits):
  --dither tpdf   Triangular-PDF dither (default): reproducible noise of 2 LSB
                  peak-to-peak, decorrelating the quantization error from the
                  signal. The generator uses a fixed per-track seed, so
                  converting the same file twice is byte-identical.
  --dither none   Plain truncation to the 16-bit grid, with no dither. Kept for
                  debugging and parity with pre-dither releases.
16-bit input is never dithered, so --dither has no effect on it; loudness
measurement always uses the undithered reduction.

Hi-Res resampling (auto by default):
  --resample off      Reject anything outside 44.1/48 kHz (unchanged)
  --resample auto     Keep 44.1/48 kHz untouched; map 88.2/176.4 kHz to
                      44.1 kHz and every other rate above 48 kHz (96, 192
                      kHz, ...) to 48 kHz; rates below 44.1 kHz are rejected
                      (default)
  --resample 44100    Convert any source not already at 44.1 kHz to 44.1 kHz
  --resample 48000    Convert any source not already at 48 kHz to 48 kHz
Resampling runs a streaming windowed-sinc converter on the decoded samples at
full source precision, then reduces to 16-bit under the --dither policy at the
target rate. The encoder, the M4A timescale, the gapless iTunSMPB frame count
and edit-list duration all use the target rate and the exact resampled frame
count. One notice
per converted file names both rates, e.g. 96000 Hz -> 48000 Hz (resampled).
A file already at the target rate is never resampled, so its output stays
byte-identical; loudness is measured on the resampled stream at the target
rate, through the same resampler as the encode path.

Single-file mode: without --format, a .m4a or .mp4 output selects M4A; every
other extension selects ADTS. Existing output files are never overwritten.

Standard streams (stdin/stdout piping, single stream only):
  - as the input reads source audio from stdin. The format (WAV, FLAC, AIFF,
    or ALAC-in-M4A) is probed from the stream bytes; no filename extension is
    needed. Because decoders, tag/loudness readers, and the M4A muxer need a
    seekable source, stdin is buffered through a temporary file.
  -o - (--output -, or - as the positional output) writes encoded audio to
    stdout. Without --format, stdout defaults to ADTS (natively streamable);
    --format m4a writes a complete fast-start M4A container to stdout,
    buffered so its bytes match file-to-file output exactly.
  When audio goes to stdout, stdout carries audio bytes only: the startup
    banner, warnings, cover-art reports, and the summary line go to stderr.
  stdin/stdout are single-stream only. Directory/batch conversion, multiple
    inputs with -o -, --dry-run, and batch-only flags reject '-' inputs or
    '-' outputs with a usage error. For M4A to stdout, --cover-art external
    and both are rejected (there is no file beside stdout to write cover.jpg
    to); embedded (default) and --no-tags work. Input - always requires an
    output: -o <file>, -o -, or a second positional output path. A literal
    file named - is reached as ./-.

Batch (directory) mode: --format defaults to m4a and selects the output
extension (.m4a or .aac). Traversal is recursive by default; --no-recursive
converts only top-level files (last of the two flags wins). --dry-run prints
the plan without writing anything, probing each input's header so planned
resampling is reported and inputs the conversion would reject (for example
an unsupported sample rate) fail in the plan instead of mid-batch.
--skip-existing skips destinations that
already exist instead of failing on them; it never overwrites anything.
--no-tags omits user metadata from M4A output (accepted for ADTS as a no-op).
-v/--verbose adds per-file detail, including why entries were ignored;
-q/--quiet prints only the final summary (conflicts with --verbose).

Batch workers:
  --jobs <N>    Convert independent batch inputs using up to N worker threads.
                1 disables parallel execution. Batch use only; a single input
                remains sequential. Default: available logical CPUs, as
                reported in the batch header line. Result lines, summary order
                and output bytes are identical for every N; only completion
                order and wall-clock time change.

Cover art (M4A with tags):
  --cover-art embedded   Embed selected artwork in the M4A (default)
  --cover-art external   Write cover.jpg/cover.png beside the audio; do not embed
  --cover-art both       Embed and write the same selected artwork
Existing artwork in an album directory (cover, folder, front, or album with
.jpg/.jpeg/.png/.webp, case-insensitive) is reused before embedded pictures;
WebP is external-only and is written as cover.webp. External files are never
overwritten. Conflicting embedded artwork across tracks in one output directory
is reported and skipped for that directory. --no-tags and ADTS output never
embed or extract artwork.

Loudness (M4A with tags):
  M4A output with tags carries ReplayGain/iTunNORM loudness atoms, measured
  with a streaming R128 analysis of the source (a per-album pre-pass in batch
  mode). --no-loudness skips the analysis and writes no loudness atoms while
  keeping all other tags; it is a no-op for ADTS output and for --no-tags,
  which never carry loudness anyway.

Without --format, a .m4a or .mp4 output selects M4A; every other extension
selects ADTS. Existing output files are never overwritten.
";

fn usage_text() -> String {
    // The header carries the application identity; the version comes from
    // Cargo package metadata (no separate constant to drift).
    format!("{APP_NAME} {VERSION}\n\n{USAGE}")
}

fn print_usage() {
    print!("{}", usage_text());
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(CliError::Usage(message)) => {
            // Usage errors go to stderr only: when stdout is the requested
            // audio destination a failed invocation must never emit text
            // there. (Explicitly requested `--help` still prints to stdout.)
            eprintln!("error: {message}");
            eprintln!();
            eprint!("{}", usage_text());
            ExitCode::from(2)
        }
        Err(CliError::Conversion { input, error }) => {
            eprintln!("error: {}: {error}", input.display());
            ExitCode::FAILURE
        }
        Err(CliError::Setup(message)) => {
            eprintln!("error: {message}");
            ExitCode::from(3)
        }
        Err(CliError::Partial) => ExitCode::FAILURE,
    }
}

enum CliError {
    Usage(String),
    Conversion {
        input: PathBuf,
        error: aac_convert::ConvertError,
    },
    /// Directory-mode fatal setup failure (exit 3): nothing was converted.
    Setup(String),
    /// Batch completed with per-file failures (exit 1); details already printed.
    Partial,
}

fn parse_format(value: &OsStr) -> Result<OutputFormat, CliError> {
    match value.to_str() {
        Some("adts") => Ok(OutputFormat::Adts),
        Some("m4a") => Ok(OutputFormat::M4a),
        _ => Err(CliError::Usage(format!(
            "invalid output format: {} (expected adts or m4a)",
            value.to_string_lossy()
        ))),
    }
}

fn parse_cover_art(value: &OsStr) -> Result<CoverArtMode, CliError> {
    value
        .to_str()
        .ok_or_else(|| CliError::Usage("--cover-art requires embedded, external, or both".into()))?
        .parse::<CoverArtMode>()
        .map_err(CliError::Usage)
}

fn parse_vbr(value: &OsStr) -> Result<VbrMode, CliError> {
    let text = value
        .to_str()
        .ok_or_else(|| CliError::Usage("--vbr requires 1, 2, 3, 4, 5, 6, or 7".into()))?;
    text.parse::<VbrMode>().map_err(|_| {
        CliError::Usage(format!(
            "invalid --vbr value: {text} (expected 1, 2, 3, 4, 5, 6, or 7)"
        ))
    })
}

/// Parse `--bitrate <kbps>`: a total target bitrate in kbit/s, with an
/// optional trailing `k` (e.g. `128`, `128k`). The generic CLI range is
/// 16..=320 kbit/s; the per-channel-count range (mono 16..=256, stereo
/// 32..=320) is validated by the encoder library per file, so a value
/// like 16 passes the CLI and is then rejected for a stereo input with
/// the encoder's descriptive range error.
fn parse_bitrate(value: &OsStr) -> Result<u32, CliError> {
    let text = value
        .to_str()
        .ok_or_else(|| CliError::Usage("--bitrate requires a target bitrate in kbit/s".into()))?;
    let digits = text
        .strip_suffix("kbps")
        .or_else(|| text.strip_suffix("k"))
        .unwrap_or(text);
    let kbps: u32 = digits.parse().map_err(|_| {
        CliError::Usage(format!(
            "invalid --bitrate value: {text} (expected a target bitrate in kbit/s, e.g. 128)"
        ))
    })?;
    if validate_bitrate_kbps(kbps).is_err() {
        return Err(CliError::Usage(format!(
            "invalid --bitrate value: {text} (expected {BITRATE_MIN_KBPS}..={BITRATE_MAX_KBPS} \
             kbit/s overall; mono supports 16..=256 and stereo 32..=320)"
        )));
    }
    Ok(kbps * 1000)
}

/// Parse `--engine fpe|q31`.
///
/// Both engines stay explicitly selectable; the omitted flag resolves to the
/// library default, which is FPE since the OD-12 promotion.
fn parse_engine(value: &OsStr) -> Result<PsyEngineKind, CliError> {
    let text = value
        .to_str()
        .ok_or_else(|| CliError::Usage("--engine requires fpe or q31".into()))?;
    match text.to_ascii_lowercase().as_str() {
        "fpe" => Ok(PsyEngineKind::Fpe),
        "q31" => Ok(PsyEngineKind::Q31),
        other => Err(CliError::Usage(format!(
            "invalid --engine value: {other} (expected fpe or q31)"
        ))),
    }
}

/// Parse `--dither tpdf|none`: the 16-bit reduction policy for sources wider
/// than 16 bits.
fn parse_dither(value: &OsStr) -> Result<DitherMode, CliError> {
    value
        .to_str()
        .ok_or_else(|| CliError::Usage("--dither requires tpdf or none".into()))?
        .parse::<DitherMode>()
        .map_err(CliError::Usage)
}

/// Parse `--resample off|auto|48000|44100`: the Hi-Res resampling policy.
fn parse_resample(value: &OsStr) -> Result<ResampleMode, CliError> {
    value
        .to_str()
        .ok_or_else(|| CliError::Usage("--resample requires off, auto, 44100, or 48000".into()))?
        .parse::<ResampleMode>()
        .map_err(CliError::Usage)
}

fn parse_jobs(value: &OsStr) -> Result<usize, CliError> {
    let text = value
        .to_str()
        .ok_or_else(|| CliError::Usage("--jobs requires a positive integer".into()))?;
    let jobs: usize = text.parse().map_err(|_| {
        CliError::Usage(format!(
            "invalid --jobs value: {text} (expected a positive integer)"
        ))
    })?;
    if validate_jobs(jobs).is_err() {
        return Err(CliError::Usage(
            "invalid --jobs value: 0 (expected a positive integer)".into(),
        ));
    }
    Ok(jobs)
}

/// Parse `--tonality <0.0..=1.0>`: the Phase 3 tonality-corrected masking
/// strength (ADR-0006 §2). `0.0` is the default and disables the model.
fn parse_tonality(value: &OsStr) -> Result<f64, CliError> {
    let text = value
        .to_str()
        .ok_or_else(|| CliError::Usage("--tonality requires a number in 0.0..=1.0".to_string()))?;
    let parsed = text.parse::<f64>().map_err(|_| {
        CliError::Usage(format!(
            "invalid --tonality value: {text} (expected a number in 0.0..=1.0)"
        ))
    })?;
    if validate_tonality(parsed).is_err() {
        return Err(CliError::Usage(format!(
            "invalid --tonality value: {text} (expected a number in 0.0..=1.0)"
        )));
    }
    Ok(parsed)
}

/// Parse `--ath-lref <dB SPL>`: the playback level assumed for `0 dBFS` by the
/// absolute threshold of hearing (ADR-0006 decision A-1). The library clamps
/// nothing here beyond rejecting non-finite values: the level reference is a
/// playback assumption, not a range this tool can know better than the caller.
fn parse_ath_lref(value: &OsStr) -> Result<f64, CliError> {
    let text = value
        .to_str()
        .ok_or_else(|| CliError::Usage("--ath-lref requires a finite dB SPL value".to_string()))?;
    let parsed = text.parse::<f64>().map_err(|_| {
        CliError::Usage(format!(
            "invalid --ath-lref value: {text} (expected a finite dB SPL value)"
        ))
    })?;
    if validate_ath_level_reference(parsed).is_err() {
        return Err(CliError::Usage(format!(
            "invalid --ath-lref value: {text} (expected a finite dB SPL value)"
        )));
    }
    Ok(parsed)
}

struct Cli {
    explicit_format: Option<OutputFormat>,
    vbr_mode: VbrMode,
    /// CBR target bitrate in bit/s (`--bitrate`); `None` selects VBR.
    /// Mutually exclusive with an explicit `--vbr` (enforced at parse
    /// time by flag presence, so the VBR-6 default never conflicts).
    target_bitrate_bps: Option<u32>,
    engine: PsyEngineKind,
    recursive: Option<bool>,
    dry_run: bool,
    skip_existing: bool,
    no_tags: bool,
    no_loudness: bool,
    cover_art: CoverArtMode,
    dither: DitherMode,
    resample: ResampleMode,
    jobs: Option<usize>,
    verbose: bool,
    quiet: bool,
    /// FPE perceptual models. The CLI always resolves all three fields from the
    /// engine-aware defaults below, so this value never comes from
    /// `PerceptualOptions::default()` (which is both-models-off since
    /// OD-42).
    perceptual: PerceptualOptions,
    input: PathBuf,
    output: PathBuf,
}

impl Cli {
    /// True when the input path is the single dash: read audio from stdin.
    fn input_is_stdin(&self) -> bool {
        self.input == Path::new("-")
    }

    /// True when the output path is the single dash: write audio to stdout.
    fn output_is_stdout(&self) -> bool {
        self.output == Path::new("-")
    }

    /// Human-readable input name for diagnostics (`stdin` or the path).
    fn input_label(&self) -> String {
        if self.input_is_stdin() {
            "stdin".to_string()
        } else {
            self.input.display().to_string()
        }
    }

    /// Human-readable output name for diagnostics (`stdout` or the path).
    fn output_label(&self) -> String {
        if self.output_is_stdout() {
            "stdout".to_string()
        } else {
            self.output.display().to_string()
        }
    }
}

fn parse_cli() -> Result<Option<Cli>, CliError> {
    let arguments: Vec<_> = std::env::args_os().skip(1).collect();
    let mut positional = Vec::new();
    let mut explicit_format = None;
    let mut recursive = None;
    let mut dry_run = false;
    let mut skip_existing = false;
    let mut no_tags = false;
    let mut no_loudness = false;
    let mut cover_art = CoverArtMode::Embedded;
    let mut dither = DitherMode::default();
    let mut resample = ResampleMode::default();
    let mut vbr_mode = VbrMode::Vbr6;
    let mut vbr_seen = false;
    let mut target_bitrate_bps: Option<u32> = None;
    let mut engine = PsyEngineKind::default();
    // The perceptual models are *engine-aware* defaults: both engines run
    // neither by default since OD-42 (FPE opt-in; Q31 ignores them). Only
    // what the caller actually asked for is recorded here; the resolution
    // happens after the whole argument list is known, so flag order is
    // irrelevant.
    let mut tonality_strength = None;
    let mut ath_enable = false;
    let mut ath_disable = false;
    let mut no_perceptual = false;
    let mut ath_level_reference = None;
    let mut jobs = None;
    let mut verbose = false;
    let mut quiet = false;
    let mut output_flag: Option<PathBuf> = None;
    let mut options_done = false;
    let mut index = 0;

    while index < arguments.len() {
        let argument = &arguments[index];
        if !options_done {
            match argument.to_str() {
                Some("-h" | "--help") => {
                    print_usage();
                    return Ok(None);
                }
                Some("-V" | "--version") => {
                    // Standard CLI behaviour: version goes to stdout (the
                    // startup banner in `run` stays on stderr).
                    println!("{APP_NAME} {VERSION}");
                    return Ok(None);
                }
                Some("--") => {
                    options_done = true;
                    index += 1;
                    continue;
                }
                Some("-o" | "--output") => {
                    index += 1;
                    let value = arguments.get(index).ok_or_else(|| {
                        CliError::Usage(
                            "-o/--output requires an output path ('-' writes audio to stdout)"
                                .into(),
                        )
                    })?;
                    if value.is_empty() {
                        return Err(CliError::Usage(
                            "-o/--output requires a non-empty output path ('-' writes audio \
                             to stdout)"
                                .into(),
                        ));
                    }
                    output_flag = Some(PathBuf::from(value));
                    index += 1;
                    continue;
                }
                Some(value) if value.starts_with("--output=") => {
                    let raw = &value["--output=".len()..];
                    if raw.is_empty() {
                        return Err(CliError::Usage(
                            "-o/--output requires a non-empty output path ('-' writes audio \
                             to stdout)"
                                .into(),
                        ));
                    }
                    output_flag = Some(PathBuf::from(raw));
                    index += 1;
                    continue;
                }
                Some(value)
                    if value.starts_with("-o") && value.len() > 2 && !value.starts_with("--") =>
                {
                    // Glued short form: -o<path> (also -o=<path>, -o-).
                    let raw = value[2..].strip_prefix('=').unwrap_or(&value[2..]);
                    if raw.is_empty() {
                        return Err(CliError::Usage(
                            "-o/--output requires a non-empty output path ('-' writes audio \
                             to stdout)"
                                .into(),
                        ));
                    }
                    output_flag = Some(PathBuf::from(raw));
                    index += 1;
                    continue;
                }
                Some("--format") => {
                    index += 1;
                    let value = arguments
                        .get(index)
                        .ok_or_else(|| CliError::Usage("--format requires adts or m4a".into()))?;
                    explicit_format = Some(parse_format(value)?);
                    index += 1;
                    continue;
                }
                Some(value) if value.starts_with("--format=") => {
                    explicit_format = Some(parse_format(OsStr::new(&value["--format=".len()..]))?);
                    index += 1;
                    continue;
                }
                Some("--recursive") => {
                    recursive = Some(true);
                    index += 1;
                    continue;
                }
                Some("--no-recursive") => {
                    recursive = Some(false);
                    index += 1;
                    continue;
                }
                Some("--dry-run") => {
                    dry_run = true;
                    index += 1;
                    continue;
                }
                Some("--skip-existing") => {
                    skip_existing = true;
                    index += 1;
                    continue;
                }
                Some("--no-tags") => {
                    no_tags = true;
                    index += 1;
                    continue;
                }
                Some("--no-loudness") => {
                    no_loudness = true;
                    index += 1;
                    continue;
                }
                Some("--cover-art") => {
                    index += 1;
                    let value = arguments.get(index).ok_or_else(|| {
                        CliError::Usage("--cover-art requires embedded, external, or both".into())
                    })?;
                    cover_art = parse_cover_art(value)?;
                    index += 1;
                    continue;
                }
                Some(value) if value.starts_with("--cover-art=") => {
                    cover_art = parse_cover_art(OsStr::new(&value["--cover-art=".len()..]))?;
                    index += 1;
                    continue;
                }
                Some("--dither") => {
                    index += 1;
                    let value = arguments
                        .get(index)
                        .ok_or_else(|| CliError::Usage("--dither requires tpdf or none".into()))?;
                    dither = parse_dither(value)?;
                    index += 1;
                    continue;
                }
                Some(value) if value.starts_with("--dither=") => {
                    dither = parse_dither(OsStr::new(&value["--dither=".len()..]))?;
                    index += 1;
                    continue;
                }
                Some("--resample") => {
                    index += 1;
                    let value = arguments.get(index).ok_or_else(|| {
                        CliError::Usage("--resample requires off, auto, 44100, or 48000".into())
                    })?;
                    resample = parse_resample(value)?;
                    index += 1;
                    continue;
                }
                Some(value) if value.starts_with("--resample=") => {
                    resample = parse_resample(OsStr::new(&value["--resample=".len()..]))?;
                    index += 1;
                    continue;
                }
                Some("--vbr") => {
                    if target_bitrate_bps.is_some() {
                        return Err(CliError::Usage(
                            "--vbr and --bitrate are mutually exclusive: choose one rate-control mode"
                                .to_string(),
                        ));
                    }
                    index += 1;
                    let value = arguments.get(index).ok_or_else(|| {
                        CliError::Usage("--vbr requires 1, 2, 3, 4, 5, 6, or 7".into())
                    })?;
                    vbr_mode = parse_vbr(value)?;
                    vbr_seen = true;
                    index += 1;
                    continue;
                }
                Some(value) if value.starts_with("--vbr=") => {
                    if target_bitrate_bps.is_some() {
                        return Err(CliError::Usage(
                            "--vbr and --bitrate are mutually exclusive: choose one rate-control mode"
                                .to_string(),
                        ));
                    }
                    vbr_mode = parse_vbr(OsStr::new(&value["--vbr=".len()..]))?;
                    vbr_seen = true;
                    index += 1;
                    continue;
                }
                Some("--bitrate") => {
                    if vbr_seen {
                        return Err(CliError::Usage(
                            "--vbr and --bitrate are mutually exclusive: choose one rate-control mode"
                                .to_string(),
                        ));
                    }
                    index += 1;
                    let value = arguments.get(index).ok_or_else(|| {
                        CliError::Usage(
                            "--bitrate requires a target bitrate in kbit/s (e.g. 128)".into(),
                        )
                    })?;
                    target_bitrate_bps = Some(parse_bitrate(value)?);
                    index += 1;
                    continue;
                }
                Some(value) if value.starts_with("--bitrate=") => {
                    if vbr_seen {
                        return Err(CliError::Usage(
                            "--vbr and --bitrate are mutually exclusive: choose one rate-control mode"
                                .to_string(),
                        ));
                    }
                    target_bitrate_bps =
                        Some(parse_bitrate(OsStr::new(&value["--bitrate=".len()..]))?);
                    index += 1;
                    continue;
                }
                Some("--engine") => {
                    index += 1;
                    let value = arguments
                        .get(index)
                        .ok_or_else(|| CliError::Usage("--engine requires fpe or q31".into()))?;
                    engine = parse_engine(value)?;
                    index += 1;
                    continue;
                }
                Some(value) if value.starts_with("--engine=") => {
                    engine = parse_engine(OsStr::new(&value["--engine=".len()..]))?;
                    index += 1;
                    continue;
                }
                Some("--tonality") => {
                    index += 1;
                    let value = arguments.get(index).ok_or_else(|| {
                        CliError::Usage("--tonality requires a number in 0.0..=1.0".into())
                    })?;
                    tonality_strength = Some(parse_tonality(value)?);
                    index += 1;
                    continue;
                }
                Some(value) if value.starts_with("--tonality=") => {
                    tonality_strength =
                        Some(parse_tonality(OsStr::new(&value["--tonality=".len()..]))?);
                    index += 1;
                    continue;
                }
                Some("--ath") => {
                    ath_enable = true;
                    index += 1;
                    continue;
                }
                Some("--no-ath") => {
                    ath_disable = true;
                    index += 1;
                    continue;
                }
                Some("--no-perceptual") => {
                    no_perceptual = true;
                    index += 1;
                    continue;
                }
                Some("--ath-lref") => {
                    index += 1;
                    let value = arguments.get(index).ok_or_else(|| {
                        CliError::Usage("--ath-lref requires a finite dB SPL value".into())
                    })?;
                    ath_level_reference = Some(parse_ath_lref(value)?);
                    index += 1;
                    continue;
                }
                Some(value) if value.starts_with("--ath-lref=") => {
                    ath_level_reference =
                        Some(parse_ath_lref(OsStr::new(&value["--ath-lref=".len()..]))?);
                    index += 1;
                    continue;
                }
                Some("--jobs") => {
                    index += 1;
                    let value = arguments.get(index).ok_or_else(|| {
                        CliError::Usage("--jobs requires a positive integer".into())
                    })?;
                    jobs = Some(parse_jobs(value)?);
                    index += 1;
                    continue;
                }
                Some(value) if value.starts_with("--jobs=") => {
                    jobs = Some(parse_jobs(OsStr::new(&value["--jobs=".len()..]))?);
                    index += 1;
                    continue;
                }
                Some("-v" | "--verbose") => {
                    verbose = true;
                    index += 1;
                    continue;
                }
                Some("-q" | "--quiet") => {
                    quiet = true;
                    index += 1;
                    continue;
                }
                // A bare `-` is the stdin/stdout sentinel, never an option.
                Some(value) if value.starts_with('-') && value != "-" => {
                    return Err(CliError::Usage(format!("unknown option: {value}")));
                }
                _ => {}
            }
        }
        positional.push(argument.clone());
        index += 1;
    }

    // Resolve the input/output pair from positionals and/or -o/--output:
    // - with -o/--output: exactly one positional (the input; `-` = stdin),
    //   and `-o -`/`--output -` means stdout;
    // - without it: exactly two positionals (input, output; either may be `-`).
    let (input_path, output_path) = if let Some(flag_output) = output_flag {
        if positional.len() != 1 {
            let detail = if flag_output == Path::new("-") && positional.len() > 1 {
                "multiple input paths cannot be combined with -o - (stdout): stdout \
                 accepts exactly one input stream (one file, or '-' for stdin)"
            } else if positional.is_empty() {
                "missing input path: with -o/--output pass exactly one input \
                 ('-' reads stdin)"
            } else {
                "with -o/--output pass exactly one input path ('-' reads stdin); \
                 multiple inputs are not supported"
            };
            return Err(CliError::Usage(format!(
                "expected exactly one input path and one output path: {detail}"
            )));
        }
        (PathBuf::from(positional.remove(0)), flag_output)
    } else if positional.len() != 2 {
        let detail = if positional.len() == 1 && positional[0] == Path::new("-") {
            "input '-' (stdin) requires an output: pass -o <file>, -o - for stdout, \
             or a second positional output path"
        } else if positional.len() > 2 {
            "multiple input paths are not supported: pass exactly one input and one \
             output ('-' = stdin/stdout)"
        } else {
            "pass exactly one input and one output ('-' = stdin/stdout), or one input \
             with -o <output>"
        };
        return Err(CliError::Usage(format!(
            "expected exactly one input path and one output path: {detail}"
        )));
    } else {
        (
            PathBuf::from(positional.remove(0)),
            PathBuf::from(positional.remove(0)),
        )
    };
    if verbose && quiet {
        return Err(CliError::Usage(
            "--verbose and --quiet conflict; choose one".to_string(),
        ));
    }
    // Belt-and-braces: the per-flag checks above already reject the
    // second flag in either order; this keeps the invariant obvious (and
    // enforced) at the point the resolved `Cli` is built.
    if vbr_seen && target_bitrate_bps.is_some() {
        return Err(CliError::Usage(
            "--vbr and --bitrate are mutually exclusive: choose one rate-control mode".to_string(),
        ));
    }
    if ath_enable && ath_disable {
        return Err(CliError::Usage(
            "--ath and --no-ath conflict; choose one".to_string(),
        ));
    }
    // Every perceptual default, opt-out, engine-aware rule, and conflict is
    // resolved by the shared settings layer so the CLI and GUI apply the same
    // rules. Flag-presence conflicts (--vbr/--bitrate, --ath/--no-ath) stay
    // here because only a command line can express both.
    let rate_control = match target_bitrate_bps {
        Some(target_bitrate_bps) => RateControl::Cbr { target_bitrate_bps },
        None => RateControl::Vbr(vbr_mode),
    };
    let absolute_threshold = if ath_enable {
        Some(true)
    } else if ath_disable {
        Some(false)
    } else {
        None
    };
    let resolved = resolve_encoding(EncodingRequest {
        rate_control,
        engine,
        perceptual: PerceptualRequest {
            disabled: no_perceptual,
            tonality_strength,
            absolute_threshold,
            ath_level_reference,
        },
        dither,
        resample,
    })
    .map_err(|err| CliError::Usage(err.to_string()))?;
    let perceptual = resolved.perceptual;

    Ok(Some(Cli {
        explicit_format,
        vbr_mode,
        target_bitrate_bps,
        engine,
        recursive,
        dry_run,
        skip_existing,
        no_tags,
        no_loudness,
        cover_art,
        dither,
        resample,
        jobs,
        verbose,
        quiet,
        perceptual,
        input: input_path,
        output: output_path,
    }))
}

/// File-type dispatch for the input path.
enum InputKind {
    File,
    Directory,
}

fn dispatch_input(input: &PathBuf) -> Result<InputKind, CliError> {
    match fs::symlink_metadata(input) {
        Err(err) if err.kind() == io::ErrorKind::NotFound => Err(CliError::Setup(format!(
            "input path does not exist: {}",
            input.display()
        ))),
        Err(err) => Err(CliError::Setup(format!(
            "could not inspect input path: {} ({err})",
            input.display()
        ))),
        Ok(metadata) => {
            if metadata.is_symlink() {
                match input.canonicalize() {
                    Err(_) => Err(CliError::Setup(format!(
                        "input path does not exist: {}",
                        input.display()
                    ))),
                    Ok(target) => {
                        if target.is_file() {
                            Ok(InputKind::File)
                        } else if target.is_dir() {
                            Ok(InputKind::Directory)
                        } else {
                            Err(CliError::Setup(format!(
                                "input is neither a regular file nor a directory: {}",
                                input.display()
                            )))
                        }
                    }
                }
            } else if metadata.is_file() {
                Ok(InputKind::File)
            } else if metadata.is_dir() {
                Ok(InputKind::Directory)
            } else {
                Err(CliError::Setup(format!(
                    "input is neither a regular file nor a directory: {}",
                    input.display()
                )))
            }
        }
    }
}

fn run() -> Result<(), CliError> {
    let cli = match parse_cli()? {
        Some(cli) => cli,
        None => return Ok(()),
    };
    // Startup banner: stderr only, so stdout keeps the script-friendly result
    // stream. `--quiet` suppresses it with the rest of the non-essential
    // chatter, and dry runs keep stderr for real diagnostics only.
    if !cli.quiet && !cli.dry_run {
        eprintln!("{APP_NAME} {VERSION}");
    }
    // Stdin is a single stream by definition: it never dispatches to batch
    // mode, and batch-only flags are rejected by the single-file path below.
    if cli.input_is_stdin() {
        if io::stdin().is_terminal() {
            return Err(CliError::Usage(
                "input '-' (stdin) is a terminal: pipe audio into stdin (for example \
                 `cat song.wav | aac-convert - -o out.aac`), or name a file input"
                    .to_string(),
            ));
        }
        return run_single_file(&cli);
    }
    match dispatch_input(&cli.input)? {
        InputKind::File => run_single_file(&cli),
        InputKind::Directory => {
            if cli.output_is_stdout() {
                return Err(CliError::Usage(
                    "-o - (stdout) requires a single-file input: directory/batch \
                     conversion cannot write to stdout; convert files individually \
                     or name an output directory"
                        .to_string(),
                ));
            }
            run_batch(&cli)
        }
    }
}

fn run_single_file(cli: &Cli) -> Result<(), CliError> {
    // Batch-only options are usage errors on a file input: they would
    // otherwise silently do nothing (recursion, dry-run) or change the fixed
    // single-file report (verbosity).
    if cli.recursive.is_some() {
        return Err(CliError::Usage(
            "--recursive/--no-recursive requires a directory input".to_string(),
        ));
    }
    if cli.dry_run {
        return Err(CliError::Usage(
            "--dry-run requires a directory input".to_string(),
        ));
    }
    if cli.skip_existing {
        return Err(CliError::Usage(
            "--skip-existing requires a directory input".to_string(),
        ));
    }
    if cli.jobs.is_some() {
        return Err(CliError::Usage(
            "--jobs requires a directory input".to_string(),
        ));
    }
    if cli.verbose || cli.quiet {
        return Err(CliError::Usage(
            "--verbose/--quiet requires a directory input".to_string(),
        ));
    }

    // Without --format, stdout (`-`) has no extension to infer from and
    // `from_output_path` yields the streamable ADTS default; `--format m4a`
    // with `-o -` overrides it to a complete M4A container.
    let format = cli
        .explicit_format
        .unwrap_or_else(|| OutputFormat::from_output_path(&cli.output));
    // Stdout M4A keeps embedded artwork only: an external cover file would be
    // written beside the temporary staging output and discarded, so refuse
    // it instead of silently losing the artwork. ADTS never writes external
    // covers, so the historical no-op there is preserved.
    if cli.output_is_stdout() && matches!(format, OutputFormat::M4a) && cli.cover_art.extracts() {
        return Err(CliError::Usage(
            "--cover-art external/both cannot write an external cover file when the \
             audio output is stdout (-o -): use --cover-art embedded (the default) \
             or --no-tags"
                .to_string(),
        ));
    }
    let options = ConvertOptions {
        format,
        write_tags: !cli.no_tags,
        cover_art: cli.cover_art,
        vbr_mode: cli.vbr_mode,
        target_bitrate_bps: cli.target_bitrate_bps,
        engine: cli.engine,
        perceptual: cli.perceptual,
        dither: cli.dither,
        resample: cli.resample,
    };
    // Spool stdin/stdout through a seekable temporary staging directory so
    // the exact file-to-file pipeline runs unchanged (Symphonia probing,
    // tag/loudness re-reads, and the M4A fast-start relocation all need a
    // seekable file). Converting to a staging file first also guarantees no
    // partial audio reaches stdout when decoding fails late, and makes
    // piped output byte-identical to file output by construction.
    let mut spool: Option<SpoolDir> = None;
    let convert_input = if cli.input_is_stdin() {
        let dir = SpoolDir::create()?;
        let path = spool_stdin(dir.path())?;
        spool = Some(dir);
        path
    } else {
        cli.input.clone()
    };
    let convert_output = if cli.output_is_stdout() {
        if spool.is_none() {
            spool = Some(SpoolDir::create()?);
        }
        spool
            .as_ref()
            .expect("spool directory exists for stdout staging")
            .path()
            .join(if matches!(format, OutputFormat::M4a) {
                "output.m4a"
            } else {
                "output.aac"
            })
    } else {
        cli.output.clone()
    };
    let (summary, diagnostics, cover_reports) =
        convert_file_with_options_and_loudness(
            &convert_input,
            &convert_output,
            &options,
            !cli.no_loudness,
        )
        .map_err(|error| {
            let (error, input) = if cli.input_is_stdin() {
                (sanitize_stdin_error(error), PathBuf::from("stdin"))
            } else {
                (error, cli.input.clone())
            };
            CliError::Conversion { input, error }
        })?;
    for warning in &diagnostics.warnings {
        eprintln!("warning: {}: {warning}", cli.input_label());
    }
    if cli.output_is_stdout() {
        // Audio bytes only, after warnings: stdout carries nothing else.
        write_file_to_stdout(&convert_output)?;
    }
    for report in &cover_reports {
        print_cover_report(report, false, true);
    }
    // Rate-control label + nominal rate + active bandwidth. CBR reports
    // the requested target and the mapped profile's engine-aware
    // bandwidth (via a throwaway validated config, so the mapping lives
    // in exactly one place — the encoder library); VBR keeps the
    // historical profile-table reporting byte-for-byte.
    let (mode_label, nominal, active_bandwidth) = match cli.target_bitrate_bps {
        Some(bitrate_bps) => {
            let cfg = EncoderConfig::new_cbr(
                summary.properties.sample_rate,
                summary.properties.channels,
                FRAME_LENGTH,
                TransportType::Adts,
                bitrate_bps,
            )
            .expect("a converted CBR file had a validated configuration")
            .with_psy_engine(cli.engine);
            (
                format!("CBR {bitrate_bps} bit/s"),
                bitrate_bps,
                cfg.effective_bandwidth_hz(),
            )
        }
        None => {
            let profile = cli.vbr_mode.profile();
            let nominal = if summary.properties.channels == 1 {
                profile.mono_bitrate()
            } else {
                profile.stereo_total_bitrate()
            };
            // Report the active bandwidth: FPE at VBR-1..4 uses the Ferrite tuned
            // ladder; every other lane uses the profile table value.
            let active_bandwidth = if cli.engine == PsyEngineKind::Fpe {
                profile.fpe_bandwidth_hz()
            } else {
                profile.bandwidth_hz()
            };
            (cli.vbr_mode.to_string(), nominal, active_bandwidth)
        }
    };
    let summary_line = format!(
        "converted {} -> {} ({} AAC frames, {} bytes, {}, {}, nominal {} bit/s, {} Hz bandwidth, encoder {})",
        cli.input_label(),
        cli.output_label(),
        summary.encoded_frames,
        summary.output_bytes,
        format,
        mode_label,
        nominal,
        active_bandwidth,
        encoder_identification_labelled(cli.engine, &cli.perceptual.identification_suffix())
    );
    // Strict stdout hygiene: when stdout carries encoded audio the summary
    // is a diagnostic and belongs on stderr; file-to-file runs keep the
    // historical stdout summary byte-for-byte.
    if cli.output_is_stdout() {
        eprintln!("{summary_line}");
    } else {
        println!("{summary_line}");
    }
    Ok(())
}

/// Unique staging directory for stdin/stdout spooling, removed on drop.
///
/// Everything a piped conversion stages (the spooled stdin bytes and/or the
/// rendered stdout file) lives here and nowhere else, so a failure leaves no
/// stray files in the caller's directories and album-artwork discovery beside
/// a spooled input sees an empty directory, never the caller's pictures.
struct SpoolDir(PathBuf);

static SPOOL_COUNTER: AtomicU64 = AtomicU64::new(0);

impl SpoolDir {
    fn create() -> Result<Self, CliError> {
        for _ in 0..64 {
            let sequence = SPOOL_COUNTER.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "aac-convert-stdio-{}-{sequence}",
                std::process::id()
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Ok(Self(path)),
                Err(err) if err.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(err) => {
                    return Err(CliError::Setup(format!(
                        "could not create temporary staging directory for stdin/stdout \
                         buffering ({}): {err}",
                        path.display()
                    )));
                }
            }
        }
        Err(CliError::Setup(
            "could not create temporary staging directory for stdin/stdout buffering: \
             name space exhausted"
                .to_string(),
        ))
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for SpoolDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Spool-file extension for a probed stdin prefix. The spool file carries the
/// sniffed extension so Symphonia probing (and the tag readers keyed by
/// path) see the same hint a real file of that format would get, while the
/// choice itself comes from the stream bytes, never from a user filename.
fn sniff_extension(prefix: &[u8]) -> &'static str {
    if prefix.len() >= 4 && &prefix[0..4] == b"fLaC" {
        ".flac"
    } else if prefix.len() >= 12
        && (&prefix[0..4] == b"RIFF" || &prefix[0..4] == b"RF64")
        && &prefix[8..12] == b"WAVE"
    {
        ".wav"
    } else if prefix.len() >= 12
        && &prefix[0..4] == b"FORM"
        && (&prefix[8..12] == b"AIFF" || &prefix[8..12] == b"AIFC")
    {
        ".aiff"
    } else if prefix.len() >= 8 && &prefix[4..8] == b"ftyp" {
        ".m4a"
    } else {
        ""
    }
}

/// Read all of stdin into `directory` and return the spooled file path.
///
/// The first bytes are peeked to pick the spool extension (see
/// [`sniff_extension`]); the remainder streams after them. Short reads and
/// an immediately-empty stdin are handled by construction: an empty spool
/// simply fails probing downstream as an unsupported input.
fn spool_stdin(directory: &Path) -> Result<PathBuf, CliError> {
    let stdin = io::stdin();
    let mut lock = stdin.lock();
    let mut prefix = [0u8; 16];
    let mut filled = 0usize;
    while filled < prefix.len() {
        match lock.read(&mut prefix[filled..]) {
            Ok(0) => break,
            Ok(count) => filled += count,
            Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
            Err(err) => {
                return Err(CliError::Setup(format!("could not read stdin: {err}")));
            }
        }
    }
    let path = directory.join(format!("input{}", sniff_extension(&prefix[..filled])));
    let mut file = fs::File::create(&path).map_err(|err| {
        CliError::Setup(format!(
            "could not create temporary staging file for stdin ({}): {err}",
            path.display()
        ))
    })?;
    file.write_all(&prefix[..filled]).map_err(|err| {
        CliError::Setup(format!(
            "could not buffer stdin to the temporary staging file: {err}"
        ))
    })?;
    io::copy(&mut lock, &mut file)
        .map_err(|err| CliError::Setup(format!("could not read stdin: {err}")))?;
    file.flush().map_err(|err| {
        CliError::Setup(format!(
            "could not buffer stdin to the temporary staging file: {err}"
        ))
    })?;
    Ok(path)
}

/// Stream a finished staging file to stdout, audio bytes only.
fn write_file_to_stdout(path: &Path) -> Result<(), CliError> {
    let mut file = fs::File::open(path).map_err(|err| {
        CliError::Setup(format!(
            "could not read the converted audio for stdout: {err}"
        ))
    })?;
    let stdout = io::stdout();
    let mut lock = stdout.lock();
    io::copy(&mut file, &mut lock).map_err(|err| {
        CliError::Setup(format!("could not write encoded audio to stdout: {err}"))
    })?;
    lock.flush().map_err(|err| {
        CliError::Setup(format!("could not write encoded audio to stdout: {err}"))
    })?;
    Ok(())
}

/// Replace staging paths in conversion errors with the `stdin` label, so a
/// failed piped conversion names the stream rather than a temporary file.
fn sanitize_stdin_error(error: aac_convert::ConvertError) -> aac_convert::ConvertError {
    use aac_convert::ConvertError;
    match error {
        ConvertError::UnsupportedInput(_) => ConvertError::UnsupportedInput(PathBuf::from("stdin")),
        ConvertError::InputOpen(_, err) => ConvertError::InputOpen(PathBuf::from("stdin"), err),
        ConvertError::InputNotFile(_) => ConvertError::InputNotFile(PathBuf::from("stdin")),
        other => other,
    }
}

fn channel_word(channels: u32) -> &'static str {
    match channels {
        1 => "mono",
        2 => "stereo",
        _ => "multi",
    }
}

/// Effective worker count for the batch header line.
fn jobs_label(jobs: usize) -> String {
    if jobs == 1 {
        "1 job".to_string()
    } else {
        format!("{jobs} jobs")
    }
}

/// Report external cover-art outcomes on stderr.
///
/// Conflicts and failures are diagnostics and always print. A newly written
/// file prints once per output directory in normal mode; an untouched existing
/// file prints only in verbose mode.
fn print_cover_report(report: &CoverArtReport, quiet: bool, verbose: bool) {
    let output_root = report.directory == Path::new(".");
    let path = match &report.file_name {
        Some(file_name) if output_root => PathBuf::from(file_name),
        Some(file_name) => report.directory.join(file_name),
        None if output_root => PathBuf::from("output root"),
        None => report.directory.clone(),
    };
    let directory = if output_root {
        "output root".to_string()
    } else {
        report.directory.display().to_string()
    };
    match &report.action {
        CoverArtAction::Written => {
            if !quiet {
                eprintln!("cover {}: written", path.display());
            }
        }
        CoverArtAction::Existing => {
            if !quiet && verbose {
                eprintln!("cover {}: already exists; left unchanged", path.display());
            }
        }
        CoverArtAction::Conflicted => {
            eprintln!(
                "warning: external cover art not written for {directory}: \
                 source tracks contain different cover images"
            );
        }
        CoverArtAction::Failed { message } => {
            eprintln!(
                "warning: external cover art not written for {}: {message}",
                path.display()
            );
        }
        // Future cover-art actions render nothing until the CLI learns them.
        _ => {}
    }
}

fn run_batch(cli: &Cli) -> Result<(), CliError> {
    let format = cli.explicit_format.unwrap_or(OutputFormat::M4a);
    let recursive = cli.recursive.unwrap_or(true);
    let jobs = cli.jobs.unwrap_or_else(default_jobs);
    let plan = plan_batch(&cli.input, &cli.output, format, recursive)
        .map_err(|err| CliError::Setup(err.to_string()))?;

    let options = BatchOptions {
        dry_run: cli.dry_run,
        skip_existing: cli.skip_existing,
        write_tags: !cli.no_tags,
        cover_art: cli.cover_art,
        jobs,
        vbr_mode: cli.vbr_mode,
        target_bitrate_bps: cli.target_bitrate_bps,
        engine: cli.engine,
        perceptual: cli.perceptual,
        dither: cli.dither,
        resample: cli.resample,
    };

    let start = std::time::Instant::now();
    let quiet = cli.quiet;
    let dry_run = cli.dry_run;
    let mut display = cli_progress::ProgressDisplay::new(quiet, cli.verbose);
    let execution = execute_plan_with_options_events_cancel_and_loudness(
        &plan,
        format,
        &options,
        !cli.no_loudness,
        || false,
        |event| {
        // Dry runs report the plan on stdout and must not pretend to
        // encode; failures keep their detailed stderr diagnostic.
        if dry_run {
            if let ProgressEvent::FileFailed { item, message, .. } = &event {
                eprintln!("error: {}: {message}", item.relative_input.display());
            }
            return;
        }
        display.handle(&event);
        match &event {
            ProgressEvent::FileConverted { item, tags } => {
                // Warnings surface as soon as the file finishes, not after
                // the whole batch.
                for warning in &tags.warnings {
                    display.diagnostic(&format!(
                        "warning: {}: {warning}",
                        item.relative_input.display()
                    ));
                }
            }
            ProgressEvent::FileFailed { item, message, .. } => {
                display.diagnostic(&format!(
                    "error: {}: {message}",
                    item.relative_input.display()
                ));
            }
            _ => {}
        }
        },
    )
    .map_err(|err| CliError::Setup(err.to_string()))?;
    display.finish();
    let elapsed = start.elapsed();
    let outcome = &execution.outcome;

    let mode = if recursive { "recursive" } else { "top-level" };
    let skip_suffix = if cli.skip_existing {
        ", skip-existing"
    } else {
        ""
    };
    if !cli.quiet {
        let workers = jobs_label(jobs);
        // The header names the lane *and* the active opt-in models, so a dry
        // run shows what would be produced and an A/B pair is distinguishable
        // from the command output as well as from the files.
        let engine = format!(
            "{}{}",
            engine_label(cli.engine),
            cli.perceptual.identification_suffix()
        );
        // The resampling policy is named only when it differs from the
        // default `auto`: with the default the header keeps its historical
        // shape (auto never touches 44.1/48 kHz output).
        let resample = if cli.resample == ResampleMode::Auto {
            String::new()
        } else {
            format!(", resample {}", cli.resample)
        };
        let mode_label = match cli.target_bitrate_bps {
            Some(bitrate_bps) => format!("CBR {bitrate_bps} bit/s"),
            None => cli.vbr_mode.to_string(),
        };
        if cli.dry_run {
            println!(
                "batch: {} files, format {format}, {}, {mode}{skip_suffix}, {engine}{resample}, dry-run, {workers}",
                plan.entries.len(),
                mode_label,
            );
        } else {
            println!(
                "batch: {} files, format {format}, {}, {mode}{skip_suffix}, {engine}{resample}, {workers}",
                plan.entries.len(),
                mode_label,
            );
        }
        if cli.verbose {
            for ignored in &plan.ignored {
                match ignored.reason {
                    Some(reason) => println!("ignore {} ({reason})", ignored.relative.display()),
                    None => println!("ignore {}", ignored.relative.display()),
                }
            }
            // Tag diagnostics mirror the `ignore` lines: verbose-only, in
            // processing order, after the ignore tally. Dry runs never read
            // tags, so they report nothing here.
            if !cli.dry_run {
                for result in &outcome.results {
                    if let BatchFileOutcome::Converted { tags, .. } = &result.outcome {
                        println!(
                            "tags {}: {} mapped, {} unmapped",
                            result.relative_input.display(),
                            tags.mapped,
                            tags.unmapped.len()
                        );
                        for key in &tags.unmapped {
                            println!("unmapped {}: {key}", result.relative_input.display());
                        }
                        for name in &tags.freeform {
                            println!("freeform {}: {name}", result.relative_input.display());
                        }
                    }
                }
            }
        }
    }

    for report in &execution.cover_art {
        print_cover_report(report, cli.quiet, cli.verbose);
    }

    for result in &outcome.results {
        match &result.outcome {
            BatchFileOutcome::Converted {
                frames,
                bytes,
                properties,
                ..
            } => {
                if !cli.quiet {
                    let relative_output = result
                        .relative_output
                        .as_ref()
                        .expect("conversions always have a destination");
                    if cli.verbose {
                        println!(
                            "ok {} -> {} ({frames} frames, {bytes} bytes, {} Hz, {}, {}-bit)",
                            result.relative_input.display(),
                            relative_output.display(),
                            properties.sample_rate,
                            channel_word(properties.channels),
                            properties.bits_per_sample
                        );
                    } else {
                        println!(
                            "ok {} -> {} ({frames} frames, {bytes} bytes)",
                            result.relative_input.display(),
                            relative_output.display()
                        );
                    }
                }
            }
            BatchFileOutcome::Planned => {
                if !cli.quiet {
                    let relative_output = result
                        .relative_output
                        .as_ref()
                        .expect("planned items always have a destination");
                    println!(
                        "plan {} -> {}",
                        result.relative_input.display(),
                        relative_output.display()
                    );
                }
            }
            BatchFileOutcome::PlannedResample {
                source_rate,
                target_rate,
            } => {
                if !cli.quiet {
                    let relative_output = result
                        .relative_output
                        .as_ref()
                        .expect("planned items always have a destination");
                    println!(
                        "plan {} -> {} ({source_rate} Hz \u{2192} {target_rate} Hz, resampled)",
                        result.relative_input.display(),
                        relative_output.display()
                    );
                }
            }
            BatchFileOutcome::Skipped => {
                // Skips are informational, not diagnostics: stdout in
                // normal/verbose mode, nothing on stderr, nothing in quiet
                // mode beyond the summary.
                if !cli.quiet {
                    let relative_output = result
                        .relative_output
                        .as_ref()
                        .expect("skipped items always have a destination");
                    println!(
                        "skip {} -> {} (exists)",
                        result.relative_input.display(),
                        relative_output.display()
                    );
                }
            }
            BatchFileOutcome::Failed { category, .. } => {
                if !cli.quiet {
                    println!("fail {}: {category}", result.relative_input.display());
                }
            }
            // Future batch outcomes render nothing until the CLI summary
            // learns them; the summary tallies still count them.
            _ => {}
        }
    }

    let summary = &outcome.summary;
    // The summary shape is a pure function of the flags: without
    // `--skip-existing` it is byte-identical to the M8.2 four-count line, so
    // existing parsers keep working; with the flag it gains a trailing
    // skipped count.
    if cli.skip_existing {
        if cli.dry_run {
            println!(
                "dry-run: {} converted, {} failed, {} existing, {} ignored, {} skipped ({:.2}s)",
                summary.converted,
                summary.failed,
                summary.existing,
                summary.ignored,
                summary.skipped,
                elapsed.as_secs_f64()
            );
        } else {
            println!(
                "summary: {} converted, {} failed, {} existing, {} ignored, {} skipped ({:.2}s)",
                summary.converted,
                summary.failed,
                summary.existing,
                summary.ignored,
                summary.skipped,
                elapsed.as_secs_f64()
            );
        }
    } else if cli.dry_run {
        println!(
            "dry-run: {} converted, {} failed, {} existing, {} ignored ({:.2}s)",
            summary.converted,
            summary.failed,
            summary.existing,
            summary.ignored,
            elapsed.as_secs_f64()
        );
    } else {
        println!(
            "summary: {} converted, {} failed, {} existing, {} ignored ({:.2}s)",
            summary.converted,
            summary.failed,
            summary.existing,
            summary.ignored,
            elapsed.as_secs_f64()
        );
    }

    if summary.failed > 0 {
        return Err(CliError::Partial);
    }
    Ok(())
}
