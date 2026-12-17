//! UI-neutral conversion defaults, validation, and resolution.
//!
//! The CLI and the desktop GUI both resolve their options through this module
//! so the two interfaces cannot drift on defaults, ranges, or the engine-aware
//! perceptual rules. Parsing CLI spellings and enforcing flag-presence
//! conflicts stays in the CLI; everything that describes the resulting
//! conversion lives here.

use std::fmt;

// Re-exported so interface crates can describe engine and VBR choices without
// taking their own direct dependency on the encoder crate.
pub use ferrite_aac::aac_enc::config::{PsyEngineKind, VbrMode};

use crate::{CoverArtMode, DitherMode, OutputFormat, PerceptualOptions, ResampleMode};

/// Lower bound for a CBR target bitrate in kbit/s (total, all channels).
pub const BITRATE_MIN_KBPS: u32 = 16;
/// Upper bound for a CBR target bitrate in kbit/s (total, all channels).
pub const BITRATE_MAX_KBPS: u32 = 320;
/// Smallest accepted tonality-correction strength.
pub const TONALITY_MIN: f64 = 0.0;
/// Largest accepted tonality-correction strength.
pub const TONALITY_MAX: f64 = 1.0;

/// Default VBR profile for the CLI and GUI.
pub const DEFAULT_VBR_MODE: VbrMode = VbrMode::Vbr6;
/// Default output container when no output extension or explicit choice applies.
pub const DEFAULT_BATCH_FORMAT: OutputFormat = OutputFormat::M4a;
/// Default cover-art handling.
pub const DEFAULT_COVER_ART: CoverArtMode = CoverArtMode::Embedded;
/// Default dither policy for sources wider than 16 bits.
pub const DEFAULT_DITHER: DitherMode = DitherMode::Tpdf;
/// Default resampling policy. `Auto` engages only above 48 kHz (rates the
/// former `Off` default rejected), so no previously succeeding conversion
/// changes a byte.
pub const DEFAULT_RESAMPLE: ResampleMode = ResampleMode::Auto;
/// Default for writing user metadata into M4A output.
pub const DEFAULT_WRITE_TAGS: bool = true;
/// Default for descending into subdirectories in directory mode.
pub const DEFAULT_RECURSIVE: bool = true;
/// Default for treating existing destinations as skips.
pub const DEFAULT_SKIP_EXISTING: bool = false;

/// A rejected settings request with a user-facing explanation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettingsError(String);

impl SettingsError {
    /// User-facing explanation.
    pub fn message(&self) -> &str {
        &self.0
    }

    fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl fmt::Display for SettingsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for SettingsError {}

/// Rate-control selection shared by every interface.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RateControl {
    /// Quality-selected variable bitrate at one of the profiles (1–7).
    Vbr(VbrMode),
    /// Constrained constant bitrate at a total target in bit/s.
    Cbr {
        /// Total target bitrate for all channels, in bit/s.
        target_bitrate_bps: u32,
    },
}

/// Explicit perceptual-model requests before engine-aware defaults apply.
///
/// `disabled` is the full opt-out (`--no-perceptual`). The remaining fields
/// are optional explicit overrides in the same precedence order as the CLI.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct PerceptualRequest {
    /// Full opt-out: both models off.
    pub disabled: bool,
    /// Explicit tonality-correction strength.
    pub tonality_strength: Option<f64>,
    /// Explicit ATH selection (`true` enables, `false` disables).
    pub absolute_threshold: Option<bool>,
    /// Explicit ATH playback level reference in dB SPL.
    pub ath_level_reference: Option<f64>,
}

/// Complete encoding request before defaults and engine-aware rules apply.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EncodingRequest {
    /// Rate-control selection.
    pub rate_control: RateControl,
    /// Psychoacoustic engine.
    pub engine: PsyEngineKind,
    /// Perceptual-model overrides.
    pub perceptual: PerceptualRequest,
    /// Dither policy for wide sources.
    pub dither: DitherMode,
    /// Resampling policy for Hi-Res sources.
    pub resample: ResampleMode,
}

impl Default for EncodingRequest {
    fn default() -> Self {
        Self {
            rate_control: RateControl::Vbr(DEFAULT_VBR_MODE),
            engine: PsyEngineKind::default(),
            perceptual: PerceptualRequest::default(),
            dither: DEFAULT_DITHER,
            resample: DEFAULT_RESAMPLE,
        }
    }
}

/// Encoding settings after validation, defaults, and engine-aware resolution.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ResolvedEncoding {
    /// Validated rate-control selection.
    pub rate_control: RateControl,
    /// Selected psychoacoustic engine.
    pub engine: PsyEngineKind,
    /// Fully resolved perceptual-model options.
    pub perceptual: PerceptualOptions,
    /// Dither policy for wide sources.
    pub dither: DitherMode,
    /// Resampling policy for Hi-Res sources.
    pub resample: ResampleMode,
}

impl ResolvedEncoding {
    /// Split rate control into the library's `(vbr_mode, target_bitrate_bps)`
    /// pair. `vbr_mode` is ignored by the encoder when the target is `Some`.
    pub fn vbr_selection(&self) -> (VbrMode, Option<u32>) {
        match self.rate_control {
            RateControl::Vbr(mode) => (mode, None),
            RateControl::Cbr { target_bitrate_bps } => (DEFAULT_VBR_MODE, Some(target_bitrate_bps)),
        }
    }
}

/// Validate a CBR target bitrate in kbit/s.
pub fn validate_bitrate_kbps(kbps: u32) -> Result<(), SettingsError> {
    if !(BITRATE_MIN_KBPS..=BITRATE_MAX_KBPS).contains(&kbps) {
        return Err(SettingsError::new(format!(
            "invalid CBR target bitrate: {kbps} kbit/s (expected {BITRATE_MIN_KBPS}..={BITRATE_MAX_KBPS} \
             kbit/s overall; mono supports 16..=256 and stereo 32..=320)"
        )));
    }
    Ok(())
}

/// Validate a CBR target bitrate in bit/s.
pub fn validate_target_bitrate_bps(target_bitrate_bps: u32) -> Result<(), SettingsError> {
    let min = BITRATE_MIN_KBPS * 1000;
    let max = BITRATE_MAX_KBPS * 1000;
    if !(min..=max).contains(&target_bitrate_bps) {
        return Err(SettingsError::new(format!(
            "invalid CBR target bitrate: {target_bitrate_bps} bit/s (expected {min}..={max} \
             bit/s overall; mono supports 16..=256 kbit/s and stereo 32..=320 kbit/s)"
        )));
    }
    Ok(())
}

/// Validate a tonality-correction strength.
pub fn validate_tonality(strength: f64) -> Result<(), SettingsError> {
    if !strength.is_finite() || !(TONALITY_MIN..=TONALITY_MAX).contains(&strength) {
        return Err(SettingsError::new(
            "invalid tonality strength: expected a finite number in 0.0..=1.0",
        ));
    }
    Ok(())
}

/// Validate an ATH playback level reference in dB SPL.
pub fn validate_ath_level_reference(level: f64) -> Result<(), SettingsError> {
    if !level.is_finite() {
        return Err(SettingsError::new(
            "invalid ATH level reference: expected a finite dB SPL value",
        ));
    }
    Ok(())
}

/// Validate an explicit worker count.
pub fn validate_jobs(jobs: usize) -> Result<(), SettingsError> {
    if jobs == 0 {
        return Err(SettingsError::new(
            "invalid worker count: 0 (expected a positive integer)",
        ));
    }
    Ok(())
}

/// Engine-aware perceptual defaults before any explicit override.
///
/// Both engines default both models off since OD-42 (2026-12-18, reversing
/// the OD-38 promotion under which FPE defaulted both on); on FPE they are
/// opt-in via `--ath` / `--tonality`. Q31 keeps both off so the reference
/// engine's output is unchanged from its historical behavior.
pub fn default_perceptual_for(engine: PsyEngineKind) -> PerceptualOptions {
    let (tonality_strength, absolute_threshold) = match engine {
        PsyEngineKind::Fpe => (0.0, false),
        PsyEngineKind::Q31 => (0.0, false),
        // A future engine lane defaults to perceptual-off until this module
        // grows explicit defaults for it.
        _ => (0.0, false),
    };
    PerceptualOptions {
        tonality_strength,
        absolute_threshold,
        ath_level_reference: PerceptualOptions::DEFAULT_ATH_LEVEL_REFERENCE,
    }
}

/// Resolve an [`EncodingRequest`] into concrete settings.
///
/// This is the single source of truth for the CLI and GUI defaults:
/// - both engines default both models off since OD-42 (FPE opt-in via
///   explicit `--ath` / `--tonality`; ATH level reference `96 dB SPL`);
/// - Q31 defaults both models off and rejects explicit active requests;
/// - `disabled` is the full opt-out and conflicts with any explicit override;
/// - an ATH level reference requires ATH to be on.
pub fn resolve_encoding(request: EncodingRequest) -> Result<ResolvedEncoding, SettingsError> {
    let EncodingRequest {
        rate_control,
        engine,
        perceptual,
        dither,
        resample,
    } = request;

    match rate_control {
        RateControl::Vbr(_) => {}
        RateControl::Cbr { target_bitrate_bps } => validate_target_bitrate_bps(target_bitrate_bps)?,
    }
    if let Some(strength) = perceptual.tonality_strength {
        validate_tonality(strength)?;
    }
    if let Some(level) = perceptual.ath_level_reference {
        validate_ath_level_reference(level)?;
    }
    if perceptual.disabled
        && (perceptual.tonality_strength.is_some()
            || perceptual.absolute_threshold.is_some()
            || perceptual.ath_level_reference.is_some())
    {
        return Err(SettingsError::new(
            "--no-perceptual conflicts with --tonality, --ath, --no-ath, and --ath-lref: it is \
             already the full opt-out",
        ));
    }
    let requests_active_model = perceptual
        .tonality_strength
        .is_some_and(|strength| strength > 0.0)
        || perceptual.absolute_threshold == Some(true)
        || perceptual.ath_level_reference.is_some();
    if engine == PsyEngineKind::Q31 && requests_active_model {
        return Err(SettingsError::new(
            "--tonality and --ath are FPE-only and cannot be combined with --engine q31 \
             (the Q31 reference engine ignores both models)",
        ));
    }

    let mut resolved = default_perceptual_for(engine);
    if perceptual.disabled {
        resolved.tonality_strength = TONALITY_MIN;
        resolved.absolute_threshold = false;
    }
    if let Some(strength) = perceptual.tonality_strength {
        resolved.tonality_strength = strength;
    }
    if let Some(ath) = perceptual.absolute_threshold {
        resolved.absolute_threshold = ath;
    }
    if let Some(level) = perceptual.ath_level_reference {
        resolved.ath_level_reference = level;
    }
    if perceptual.ath_level_reference.is_some() && !resolved.absolute_threshold {
        return Err(SettingsError::new(
            "--ath-lref requires the ATH to be on: it is disabled by --no-ath, \
             --no-perceptual, or --engine q31",
        ));
    }

    Ok(ResolvedEncoding {
        rate_control,
        engine,
        perceptual: resolved,
        dither,
        resample,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fpe_defaults_disable_both_perceptual_models() {
        // OD-42 (2026-12-18): both models off by default on FPE too, reversing
        // the OD-38 promotion. Superseded OD-38 expectations retained
        // verbatim: tonality_strength 1.0, absolute_threshold true.
        let resolved = resolve_encoding(EncodingRequest::default()).unwrap();
        assert_eq!(resolved.engine, PsyEngineKind::Fpe);
        assert_eq!(resolved.rate_control, RateControl::Vbr(VbrMode::Vbr6));
        assert_eq!(resolved.perceptual.tonality_strength, 0.0);
        assert!(!resolved.perceptual.absolute_threshold);
        assert_eq!(
            resolved.perceptual.ath_level_reference,
            PerceptualOptions::DEFAULT_ATH_LEVEL_REFERENCE
        );
        assert_eq!(resolved.dither, DitherMode::Tpdf);
        // Intentional default flip: previously ResampleMode::Off (see
        // DEFAULT_RESAMPLE). Auto passes 44.1/48 kHz through untouched.
        assert_eq!(resolved.resample, ResampleMode::Auto);
    }

    #[test]
    fn q31_defaults_perceptual_off() {
        let resolved = resolve_encoding(EncodingRequest {
            engine: PsyEngineKind::Q31,
            ..EncodingRequest::default()
        })
        .unwrap();
        assert_eq!(resolved.perceptual.tonality_strength, 0.0);
        assert!(!resolved.perceptual.absolute_threshold);
    }

    #[test]
    fn opt_out_clears_both_models() {
        let resolved = resolve_encoding(EncodingRequest {
            perceptual: PerceptualRequest {
                disabled: true,
                ..PerceptualRequest::default()
            },
            ..EncodingRequest::default()
        })
        .unwrap();
        assert_eq!(resolved.perceptual.tonality_strength, 0.0);
        assert!(!resolved.perceptual.absolute_threshold);
    }

    #[test]
    fn q31_rejects_active_models_but_accepts_neutral_tonality() {
        let err = resolve_encoding(EncodingRequest {
            engine: PsyEngineKind::Q31,
            perceptual: PerceptualRequest {
                tonality_strength: Some(0.5),
                ..PerceptualRequest::default()
            },
            ..EncodingRequest::default()
        })
        .unwrap_err();
        assert!(err.message().contains("FPE-only"));
        assert!(resolve_encoding(EncodingRequest {
            engine: PsyEngineKind::Q31,
            perceptual: PerceptualRequest {
                tonality_strength: Some(0.0),
                ..PerceptualRequest::default()
            },
            ..EncodingRequest::default()
        })
        .is_ok());
    }

    #[test]
    fn cbr_range_is_enforced() {
        assert!(validate_target_bitrate_bps(16_000).is_ok());
        assert!(validate_target_bitrate_bps(320_000).is_ok());
        assert!(validate_target_bitrate_bps(15_999).is_err());
        assert!(validate_target_bitrate_bps(320_001).is_err());
    }

    #[test]
    fn explicit_ath_level_requires_enabled_ath() {
        let err = resolve_encoding(EncodingRequest {
            perceptual: PerceptualRequest {
                absolute_threshold: Some(false),
                ath_level_reference: Some(96.0),
                ..PerceptualRequest::default()
            },
            ..EncodingRequest::default()
        })
        .unwrap_err();
        assert!(err.message().contains("requires the ATH to be on"));
    }

    #[test]
    fn tonality_and_level_must_be_finite() {
        assert!(validate_tonality(f64::NAN).is_err());
        assert!(validate_tonality(1.01).is_err());
        assert!(validate_ath_level_reference(f64::INFINITY).is_err());
        assert!(validate_jobs(0).is_err());
    }
}
