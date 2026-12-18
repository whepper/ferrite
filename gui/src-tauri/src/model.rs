//! Serializable GUI settings and their translation into the converter's
//! shared, UI-neutral settings model.

use aac_convert::batch::{default_jobs, BatchOptions};
use aac_convert::settings::{
    default_perceptual_for, resolve_encoding, validate_ath_level_reference, validate_jobs,
    validate_tonality, EncodingRequest, PerceptualRequest, PsyEngineKind, RateControl,
    ResolvedEncoding, VbrMode, DEFAULT_BATCH_FORMAT, DEFAULT_COVER_ART, DEFAULT_DITHER,
    DEFAULT_RECURSIVE, DEFAULT_RESAMPLE, DEFAULT_SKIP_EXISTING, DEFAULT_VBR_MODE,
    DEFAULT_WRITE_TAGS,
};
use aac_convert::{ConvertOptions, CoverArtMode, DitherMode, OutputFormat, ResampleMode};
use serde::{Deserialize, Serialize};

/// Output container chosen in the GUI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FormatDto {
    /// Audio-only MP4/M4A container.
    M4a,
    /// ADTS AAC stream.
    Adts,
}

impl FormatDto {
    pub fn to_output(self) -> OutputFormat {
        match self {
            Self::M4a => OutputFormat::M4a,
            Self::Adts => OutputFormat::Adts,
        }
    }
}

/// Rate-control mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RateModeDto {
    /// VBR profile 1–7.
    Vbr,
    /// Constrained CBR at a total kbit/s target.
    Bitrate,
}

/// Psychoacoustic engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EngineDto {
    /// Floating-point engine.
    Fpe,
    /// Fixed-point reference engine.
    Q31,
}

impl EngineDto {
    pub fn to_engine(self) -> PsyEngineKind {
        match self {
            Self::Fpe => PsyEngineKind::Fpe,
            Self::Q31 => PsyEngineKind::Q31,
        }
    }
}

/// Cover-art handling.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CoverArtDto {
    /// Embed in M4A.
    Embedded,
    /// Write beside the audio file.
    External,
    /// Embed and write beside the audio file.
    Both,
}

impl CoverArtDto {
    pub fn to_mode(self) -> CoverArtMode {
        match self {
            Self::Embedded => CoverArtMode::Embedded,
            Self::External => CoverArtMode::External,
            Self::Both => CoverArtMode::Both,
        }
    }
}

/// Width-reduction policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DitherDto {
    /// Deterministic TPDF dither.
    Tpdf,
    /// Plain truncation.
    None,
}

impl DitherDto {
    pub fn to_mode(self) -> DitherMode {
        match self {
            Self::Tpdf => DitherMode::Tpdf,
            Self::None => DitherMode::None,
        }
    }
}

/// Resampling policy for Hi-Res inputs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ResampleDto {
    /// Reject anything outside the native envelope.
    #[serde(rename = "off")]
    Off,
    /// Keep 44.1/48 kHz, map Hi-Res to the nearest family target.
    #[serde(rename = "auto")]
    Auto,
    /// Resample everything not already at 44.1 kHz.
    #[serde(rename = "44100")]
    Rate44100,
    /// Resample everything not already at 48 kHz.
    #[serde(rename = "48000")]
    Rate48000,
}

impl ResampleDto {
    pub fn to_mode(self) -> ResampleMode {
        match self {
            Self::Off => ResampleMode::Off,
            Self::Auto => ResampleMode::Auto,
            Self::Rate44100 => ResampleMode::Fixed(44_100),
            Self::Rate48000 => ResampleMode::Fixed(48_000),
        }
    }
}

/// Parallel conversion worker selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum JobsModeDto {
    /// Use the detected logical CPU count.
    Auto,
    /// Use the explicit positive worker count.
    Custom,
}

/// Amount of detail shown in the activity log.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LogDetailDto {
    /// Human summary and failures.
    Normal,
    /// Every pipeline event, including preparation detail.
    Detailed,
    /// Failures only.
    Quiet,
}

/// Everything the settings inspector can change. The defaults come from the
/// converter's shared settings module so the GUI starts exactly where the CLI
/// starts (with M4A as the auto-named batch default).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GuiSettings {
    pub format: FormatDto,
    pub rate_mode: RateModeDto,
    pub vbr_profile: u8,
    pub bitrate_kbps: u32,
    pub engine: EngineDto,
    pub use_perceptual: bool,
    pub tonality: f64,
    pub ath: bool,
    pub ath_lref: f64,
    pub write_tags: bool,
    pub cover_art: CoverArtDto,
    pub dither: DitherDto,
    pub resample: ResampleDto,
    pub recursive: bool,
    pub skip_existing: bool,
    pub jobs_mode: JobsModeDto,
    pub jobs: u32,
    pub log_detail: LogDetailDto,
}

impl Default for GuiSettings {
    fn default() -> Self {
        let perceptual = default_perceptual_for(PsyEngineKind::default());
        Self {
            format: Self::default_format(),
            rate_mode: RateModeDto::Vbr,
            vbr_profile: u8::try_from(DEFAULT_VBR_MODE.number()).unwrap_or(6),
            // CBR has no default in the CLI because it is opt-in. 128 kbit/s
            // is the conventional starting point offered when the user first
            // switches the mode in the GUI.
            bitrate_kbps: 128,
            engine: match PsyEngineKind::default() {
                PsyEngineKind::Q31 => EngineDto::Q31,
                _ => EngineDto::Fpe,
            },
            use_perceptual: perceptual.is_active(),
            tonality: perceptual.tonality_strength,
            ath: perceptual.absolute_threshold,
            ath_lref: perceptual.ath_level_reference,
            write_tags: DEFAULT_WRITE_TAGS,
            cover_art: match DEFAULT_COVER_ART {
                CoverArtMode::External => CoverArtDto::External,
                CoverArtMode::Both => CoverArtDto::Both,
                _ => CoverArtDto::Embedded,
            },
            dither: match DEFAULT_DITHER {
                DitherMode::None => DitherDto::None,
                _ => DitherDto::Tpdf,
            },
            resample: match DEFAULT_RESAMPLE {
                ResampleMode::Auto => ResampleDto::Auto,
                ResampleMode::Fixed(44_100) => ResampleDto::Rate44100,
                ResampleMode::Fixed(48_000) => ResampleDto::Rate48000,
                _ => ResampleDto::Off,
            },
            recursive: DEFAULT_RECURSIVE,
            skip_existing: DEFAULT_SKIP_EXISTING,
            jobs_mode: JobsModeDto::Auto,
            jobs: u32::try_from(default_jobs()).unwrap_or(u32::MAX),
            log_detail: LogDetailDto::Normal,
        }
    }
}

impl GuiSettings {
    /// Whether the GUI's automatic formats are `DEFAULT_BATCH_FORMAT` (kept
    /// explicit so a shared default change flows into both interfaces).
    pub fn default_format() -> FormatDto {
        match DEFAULT_BATCH_FORMAT {
            OutputFormat::Adts => FormatDto::Adts,
            _ => FormatDto::M4a,
        }
    }

    /// Resolve, validate, and translate this UI state through the shared
    /// converter settings layer.
    pub fn resolve(&self) -> Result<ResolvedGuiSettings, String> {
        validate_tonality(self.tonality).map_err(|err| err.to_string())?;
        validate_ath_level_reference(self.ath_lref).map_err(|err| err.to_string())?;

        let engine = self.engine.to_engine();
        let rate_control = match self.rate_mode {
            RateModeDto::Vbr => {
                let profile = match self.vbr_profile {
                    1 => VbrMode::Vbr1,
                    2 => VbrMode::Vbr2,
                    3 => VbrMode::Vbr3,
                    4 => VbrMode::Vbr4,
                    5 => VbrMode::Vbr5,
                    6 => VbrMode::Vbr6,
                    7 => VbrMode::Vbr7,
                    other => {
                        return Err(format!(
                            "invalid VBR profile: {other} (expected 1, 2, 3, 4, 5, 6, or 7)"
                        ));
                    }
                };
                RateControl::Vbr(profile)
            }
            RateModeDto::Bitrate => {
                aac_convert::settings::validate_bitrate_kbps(self.bitrate_kbps)
                    .map_err(|err| err.to_string())?;
                RateControl::Cbr {
                    target_bitrate_bps: self.bitrate_kbps * 1000,
                }
            }
        };

        // Q31 ignores both perceptual models. The GUI shows them as off for
        // Q31, so it sends the neutral request the CLI spells "--engine q31".
        let perceptual_active = self.use_perceptual && engine == PsyEngineKind::Fpe;
        let perceptual_request = if !self.use_perceptual || engine == PsyEngineKind::Q31 {
            PerceptualRequest {
                disabled: true,
                ..PerceptualRequest::default()
            }
        } else {
            debug_assert!(perceptual_active);
            PerceptualRequest {
                disabled: false,
                tonality_strength: Some(self.tonality),
                absolute_threshold: Some(self.ath),
                ath_level_reference: self.ath.then_some(self.ath_lref),
            }
        };

        let encoding = resolve_encoding(EncodingRequest {
            rate_control,
            engine,
            perceptual: perceptual_request,
            dither: self.dither.to_mode(),
            resample: self.resample.to_mode(),
        })
        .map_err(|err| err.to_string())?;

        let jobs = match self.jobs_mode {
            JobsModeDto::Auto => default_jobs(),
            JobsModeDto::Custom => {
                let jobs =
                    usize::try_from(self.jobs).map_err(|_| "invalid worker count".to_string())?;
                validate_jobs(jobs).map_err(|err| err.to_string())?;
                jobs
            }
        };

        Ok(ResolvedGuiSettings {
            format: self.format.to_output(),
            encoding,
            write_tags: self.write_tags,
            cover_art: self.cover_art.to_mode(),
            recursive: self.recursive,
            skip_existing: self.skip_existing,
            jobs,
        })
    }
}

/// Concrete, validated settings passed to conversion jobs.
#[derive(Debug, Clone)]
pub struct ResolvedGuiSettings {
    pub format: OutputFormat,
    pub encoding: ResolvedEncoding,
    pub write_tags: bool,
    pub cover_art: CoverArtMode,
    pub recursive: bool,
    pub skip_existing: bool,
    pub jobs: usize,
}

impl ResolvedGuiSettings {
    pub fn convert_options(&self) -> ConvertOptions {
        let (vbr_mode, target_bitrate_bps) = self.encoding.vbr_selection();
        ConvertOptions {
            format: self.format,
            write_tags: self.write_tags,
            cover_art: self.cover_art,
            vbr_mode,
            target_bitrate_bps,
            engine: self.encoding.engine,
            perceptual: self.encoding.perceptual,
            dither: self.encoding.dither,
            resample: self.encoding.resample,
        }
    }

    pub fn batch_options(&self) -> BatchOptions {
        let (vbr_mode, target_bitrate_bps) = self.encoding.vbr_selection();
        BatchOptions {
            dry_run: false,
            skip_existing: self.skip_existing,
            write_tags: self.write_tags,
            cover_art: self.cover_art,
            jobs: self.jobs,
            vbr_mode,
            target_bitrate_bps,
            engine: self.encoding.engine,
            perceptual: self.encoding.perceptual,
            dither: self.encoding.dither,
            resample: self.encoding.resample,
        }
    }
}

/// Validate persisted settings and keep only a usable destination string.
pub fn validate_destination(destination: &Option<String>) -> Result<Option<String>, String> {
    match destination {
        None => Ok(None),
        Some(value) if value.trim().is_empty() => Ok(None),
        Some(value) => Ok(Some(value.clone())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aac_convert::batch::default_jobs;
    use aac_convert::PerceptualOptions;

    #[test]
    fn defaults_match_the_cli() {
        let settings = GuiSettings::default();
        assert_eq!(settings.format, FormatDto::M4a);
        assert_eq!(settings.rate_mode, RateModeDto::Vbr);
        assert_eq!(settings.vbr_profile, 6);
        assert_eq!(settings.engine, EngineDto::Fpe);
        // OD-42 (2026-12-18): both perceptual models off by default in the
        // GUI as in the CLI (superseded OD-38 expectations retained verbatim:
        // use_perceptual true, tonality 1.0, ath true).
        assert!(!settings.use_perceptual);
        assert_eq!(settings.tonality, 0.0);
        assert!(!settings.ath);
        assert_eq!(settings.ath_lref, 96.0);
        assert!(settings.write_tags);
        assert_eq!(settings.cover_art, CoverArtDto::Embedded);
        assert_eq!(settings.dither, DitherDto::Tpdf);
        // Intentional default flip (shared DEFAULT_RESAMPLE): previously Off.
        assert_eq!(settings.resample, ResampleDto::Auto);
        assert!(settings.recursive);
        assert!(!settings.skip_existing);
        assert_eq!(settings.jobs_mode, JobsModeDto::Auto);
        assert_eq!(settings.jobs as usize, default_jobs());

        let resolved = settings.resolve().unwrap();
        assert_eq!(resolved.format, OutputFormat::M4a);
        assert_eq!(
            resolved.encoding.rate_control,
            RateControl::Vbr(VbrMode::Vbr6)
        );
        assert_eq!(resolved.encoding.perceptual, PerceptualOptions::default());
        assert_eq!(resolved.jobs, default_jobs());
    }

    #[test]
    fn q31_resolves_perceptual_off_even_if_controls_were_left_on() {
        let settings = GuiSettings {
            engine: EngineDto::Q31,
            use_perceptual: true,
            tonality: 0.75,
            ath: true,
            ..GuiSettings::default()
        };
        let resolved = settings.resolve().unwrap();
        assert_eq!(resolved.encoding.engine, PsyEngineKind::Q31);
        assert_eq!(resolved.encoding.perceptual.tonality_strength, 0.0);
        assert!(!resolved.encoding.perceptual.absolute_threshold);
    }

    #[test]
    fn disabling_perceptual_maps_to_the_full_opt_out() {
        let settings = GuiSettings {
            use_perceptual: false,
            ..GuiSettings::default()
        };
        let resolved = settings.resolve().unwrap();
        assert_eq!(resolved.encoding.perceptual.tonality_strength, 0.0);
        assert!(!resolved.encoding.perceptual.absolute_threshold);
    }

    #[test]
    fn cbr_and_custom_jobs_are_validated() {
        let settings = GuiSettings {
            rate_mode: RateModeDto::Bitrate,
            bitrate_kbps: 128,
            jobs_mode: JobsModeDto::Custom,
            jobs: 3,
            ..GuiSettings::default()
        };
        let resolved = settings.resolve().unwrap();
        assert_eq!(
            resolved.encoding.rate_control,
            RateControl::Cbr {
                target_bitrate_bps: 128_000
            }
        );
        assert_eq!(resolved.jobs, 3);

        let bad_bitrate = GuiSettings {
            rate_mode: RateModeDto::Bitrate,
            bitrate_kbps: 8,
            ..GuiSettings::default()
        };
        assert!(bad_bitrate.resolve().is_err());
        let bad_jobs = GuiSettings {
            jobs_mode: JobsModeDto::Custom,
            jobs: 0,
            ..GuiSettings::default()
        };
        assert!(bad_jobs.resolve().is_err());
        let bad_profile = GuiSettings {
            vbr_profile: 9,
            ..GuiSettings::default()
        };
        assert!(bad_profile.resolve().is_err());
    }

    #[test]
    fn resample_variants_map_to_library_modes() {
        for (dto, expected) in [
            (ResampleDto::Off, ResampleMode::Off),
            (ResampleDto::Auto, ResampleMode::Auto),
            (ResampleDto::Rate44100, ResampleMode::Fixed(44_100)),
            (ResampleDto::Rate48000, ResampleMode::Fixed(48_000)),
        ] {
            assert_eq!(dto.to_mode(), expected);
        }
    }
}
