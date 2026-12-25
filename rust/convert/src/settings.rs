//! UI-neutral conversion defaults, validation, and resolution.
//!
//! The CLI and the desktop GUI both resolve their options through this module
//! so the two interfaces cannot drift on defaults or ranges. Parsing CLI
//! spellings and enforcing flag-presence
//! conflicts stays in the CLI; everything that describes the resulting
//! conversion lives here.

use std::fmt;

// Re-exported so interface crates can describe engine and VBR choices without
// taking their own direct dependency on the encoder crate.
pub use ferrite_aac::aac_enc::config::{PsyEngineKind, VbrMode};

use crate::{CoverArtMode, DitherMode, OutputFormat, ResampleMode};

/// Lower bound for a CBR target bitrate in kbit/s (total, all channels).
pub const BITRATE_MIN_KBPS: u32 = 16;
/// Generic upper bound for a CBR target bitrate in kbit/s (total, all
/// channels): 7 effective channels x 160 kbit/s covers 7.1 (1120 kbit/s).
/// The encoder validates the per-file layout range authoritatively
/// (mono 16..=256; multichannel 16..=160 per effective channel: stereo
/// 32..=320, 5.1 80..=800, 6.1 96..=960, 7.1 112..=1120).
pub const BITRATE_MAX_KBPS: u32 = 1120;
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

/// Complete encoding request before defaults and engine-aware rules apply.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EncodingRequest {
    /// Rate-control selection.
    pub rate_control: RateControl,
    /// Psychoacoustic engine.
    pub engine: PsyEngineKind,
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
             kbit/s overall; mono 16..=256; multichannel 16..=160 per effective channel: \
             stereo 32..=320, 5.1 80..=800, 6.1 96..=960, 7.1 112..=1120)"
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
             bit/s overall; mono 16..=256; multichannel 16..=160 per effective channel: \
             stereo 32..=320, 5.1 80..=800, 6.1 96..=960, 7.1 112..=1120 kbit/s)"
        )));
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

/// Resolve an [`EncodingRequest`] into concrete settings.
///
/// This is the single source of truth for the CLI and GUI defaults.
pub fn resolve_encoding(request: EncodingRequest) -> Result<ResolvedEncoding, SettingsError> {
    let EncodingRequest {
        rate_control,
        engine,
        dither,
        resample,
    } = request;

    match rate_control {
        RateControl::Vbr(_) => {}
        RateControl::Cbr { target_bitrate_bps } => validate_target_bitrate_bps(target_bitrate_bps)?,
    }

    Ok(ResolvedEncoding {
        rate_control,
        engine,
        dither,
        resample,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encoding_defaults_are_fpe_vbr6_tpdf_auto() {
        let resolved = resolve_encoding(EncodingRequest::default()).unwrap();
        assert_eq!(resolved.engine, PsyEngineKind::Fpe);
        assert_eq!(resolved.rate_control, RateControl::Vbr(VbrMode::Vbr6));
        assert_eq!(resolved.dither, DitherMode::Tpdf);
        // Intentional default flip: previously ResampleMode::Off (see
        // DEFAULT_RESAMPLE). Auto passes 44.1/48 kHz through untouched.
        assert_eq!(resolved.resample, ResampleMode::Auto);
    }

    #[test]
    fn cbr_range_is_enforced() {
        assert!(validate_target_bitrate_bps(16_000).is_ok());
        assert!(validate_target_bitrate_bps(320_000).is_ok());
        assert!(validate_target_bitrate_bps(1_120_000).is_ok());
        assert!(validate_target_bitrate_bps(15_999).is_err());
        assert!(validate_target_bitrate_bps(1_120_001).is_err());
        assert_eq!(BITRATE_MAX_KBPS, 1120);
        let text = validate_target_bitrate_bps(1_120_001)
            .unwrap_err()
            .to_string();
        assert!(
            text.contains("multichannel 16..=160 per effective channel"),
            "{text}"
        );
        assert!(text.contains("7.1 112..=1120"), "{text}");
    }

    #[test]
    fn invalid_worker_count_is_rejected() {
        assert!(validate_jobs(0).is_err());
        assert!(validate_jobs(1).is_ok());
    }
}
