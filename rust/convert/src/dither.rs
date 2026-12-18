//! Deterministic TPDF dithering for the >16-bit to 16-bit PCM reduction.
//!
//! The encoder's public PCM interface is `i16`, so 24-bit integer, 32-bit
//! integer, and 32-bit float sources have to be re-quantized before encoding.
//! Truncating them produces correlated quantization distortion; this module
//! replaces that with triangular-PDF (TPDF) dither so the quantization error
//! is decorrelated from the signal.
//!
//! Three properties are deliberate:
//!
//! - **Deterministic.** The noise comes from a self-contained `splitmix64`
//!   generator seeded with a fixed per-track constant, so converting the same
//!   file twice yields byte-identical output. The seed does not depend on the
//!   input path, so the bytes also do not depend on where the file lives.
//! - **Per-sample sequential.** The generator state advances once per sample
//!   in stream order (never per packet), so the same audio yields the same
//!   PCM regardless of container or decoder packet size.
//! - **16-bit untouched.** Nothing here runs for 16-bit input; the decode path
//!   keeps Symphonia's `i16` conversion verbatim.
//!
//! The noise is the difference of two uniform draws on `[-0.5, 0.5)`, i.e. a
//! triangular distribution over `(-1, 1)` 16-bit LSB with zero mean and
//! variance `1/6` LSB². Its spectrum is flat (no noise shaping).

use std::fmt;
use std::str::FromStr;

/// Fixed per-track dither seed (`splitmix64` state). Chosen once and never
/// derived from the input, so repeated conversions are bit-identical and the
/// output does not depend on the file name or location.
const SEED: u64 = 0x4665_7272_6974_6532;

/// Dither applied when a source wider than 16 bits is reduced to the
/// encoder's `i16` PCM interface.
///
/// 16-bit input is never dithered; the mode only affects 24-bit integer,
/// 32-bit integer, and 32-bit float sources.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum DitherMode {
    /// Triangular-PDF dither (2 LSB peak-to-peak), deterministic per track.
    #[default]
    Tpdf,
    /// No dither: truncate to the 16-bit grid (arithmetic floor), which is the
    /// pre-dither reduction and is kept for debugging and legacy parity.
    None,
}

impl DitherMode {
    /// True when dither noise is added during the 16-bit reduction.
    pub fn is_enabled(self) -> bool {
        matches!(self, Self::Tpdf)
    }
}

impl fmt::Display for DitherMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Tpdf => "tpdf",
            Self::None => "none",
        })
    }
}

impl FromStr for DitherMode {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "tpdf" => Ok(Self::Tpdf),
            "none" => Ok(Self::None),
            _ => Err(format!(
                "invalid dither mode: {value} (expected tpdf or none)"
            )),
        }
    }
}

/// Per-file diagnostic notice for a source wider than 16 bits.
///
/// `width` is the source description reported by the decoder (`24-bit`,
/// `32-bit integer`, `32-bit float`), so the notice names both the reduction
/// and the reduction policy actually in effect.
pub(crate) fn precision_notice(width: &str, mode: DitherMode) -> String {
    match mode {
        DitherMode::Tpdf => format!(
            "{width} → 16-bit (TPDF dither) before AAC encoding; low-order source \
             precision is replaced by deterministic dither noise"
        ),
        DitherMode::None => format!(
            "{width} → 16-bit (truncation, no dither) before AAC encoding; low-order \
             source precision is discarded"
        ),
    }
}

/// Triangular-PDF noise generator over `splitmix64`.
pub(crate) struct TpdfDither {
    state: u64,
}

impl TpdfDither {
    /// Start a dither sequence from `seed`. One instance serves one track.
    pub(crate) fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    /// Next `splitmix64` output. Self-contained: no external RNG dependency.
    fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// One uniform draw on `[-0.5, 0.5)`, built from the top 53 bits so the
    /// result is exactly representable and platform-independent.
    fn uniform(&mut self) -> f64 {
        const SCALE: f64 = 1.0 / (1u64 << 53) as f64;
        ((self.next_u64() >> 11) as f64 * SCALE) - 0.5
    }

    /// One TPDF noise sample in 16-bit LSB units, on `(-1, 1)`.
    pub(crate) fn next_lsb_noise(&mut self) -> f64 {
        self.uniform() - self.uniform()
    }
}

/// Clamping accounting for one track's wide-sample stream.
///
/// [`WideTo16::reduce`] (and the resampler's pre-filter clamp) fold every
/// reduced sample through [`ClipStats::record`]: finite samples beyond
/// `±1.0` count as clamped hot input and raise `max_abs`; `±Inf` counts
/// without a finite overshoot figure (`max_abs` becomes infinite). NaN is
/// not counted — its `0.0` rendering is unchanged and is not clipping. The
/// accounting never alters samples: encoded bytes are identical with or
/// without it.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct ClipStats {
    clipped: u64,
    max_abs: f64,
}

impl ClipStats {
    /// Fold one normalized sample into the accounting.
    pub(crate) fn record(&mut self, sample: f64) {
        let magnitude = sample.abs();
        if magnitude > 1.0 {
            self.clipped += 1;
            if magnitude > self.max_abs {
                self.max_abs = magnitude;
            }
        }
    }

    /// Fold a sample block into the accounting.
    pub(crate) fn record_slice(&mut self, samples: &[f64]) {
        for sample in samples {
            self.record(*sample);
        }
    }

    /// Sum two stages' accounting (counts add, overshoot takes the max).
    pub(crate) fn merged(self, other: Self) -> Self {
        Self {
            clipped: self.clipped + other.clipped,
            max_abs: self.max_abs.max(other.max_abs),
        }
    }

    /// The one per-file warning for clamped hot input, or `None` when
    /// nothing clamped. Overshoot is `20·log10(max_abs)` in dBFS.
    pub(crate) fn warning(&self) -> Option<String> {
        if self.clipped == 0 {
            return None;
        }
        let overshoot_db = 20.0 * self.max_abs.log10();
        Some(format!(
            "input clipping: {} sample(s) exceeded full scale (0 dBFS) and were \
             clamped to full scale (maximum overshoot +{overshoot_db:.2} dB)",
            self.clipped
        ))
    }
}

/// Wide-source to `i16` reduction with the selected dither policy.
pub(crate) struct WideTo16 {
    dither: Option<TpdfDither>,
    clip: ClipStats,
}

impl WideTo16 {
    /// Build the reduction used for one track. `DitherMode::None` performs the
    /// legacy truncation with no generator state at all.
    pub(crate) fn new(mode: DitherMode) -> Self {
        Self {
            dither: mode.is_enabled().then(|| TpdfDither::new(SEED)),
            clip: ClipStats::default(),
        }
    }

    /// Clamping accounting accumulated by [`Self::reduce`] so far.
    pub(crate) fn clip_stats(&self) -> ClipStats {
        self.clip
    }

    /// Replace `out` with the 16-bit rendering of `samples`, where each sample
    /// is the decoder's normalized value (`1.0` is full scale, matching
    /// Symphonia's integer-to-float scaling).
    pub(crate) fn reduce(&mut self, samples: &[f64], out: &mut Vec<i16>) {
        self.clip.record_slice(samples);
        out.clear();
        out.reserve(samples.len());
        match self.dither.as_mut() {
            Some(dither) => {
                out.extend(samples.iter().map(|sample| quantize(*sample, Some(dither))))
            }
            None => out.extend(samples.iter().map(|sample| quantize(*sample, None))),
        }
    }
}

/// Quantize one normalized sample to the 16-bit grid.
///
/// Out-of-range floats are clamped to full scale rather than wrapped, and
/// NaN/Inf resolve to `0.0` (silence), so a malformed float stream can never
/// turn into a full-scale artefact.
pub(crate) fn quantize(sample: f64, dither: Option<&mut TpdfDither>) -> i16 {
    let normalized = if sample.is_nan() {
        0.0
    } else {
        sample.clamp(-1.0, 1.0)
    };
    let scaled = normalized * 32_768.0;
    let value = match dither {
        Some(dither) => (scaled + dither.next_lsb_noise()).round(),
        None => scaled.floor(),
    };
    value.clamp(-32_768.0, 32_767.0) as i16
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reconstruct the normalized sample for a 24-bit integer source value.
    fn s24(value: i32) -> f64 {
        f64::from(value) / 8_388_608.0
    }

    #[test]
    fn dither_mode_parses_and_display_round_trips() {
        assert_eq!("tpdf".parse::<DitherMode>(), Ok(DitherMode::Tpdf));
        assert_eq!("none".parse::<DitherMode>(), Ok(DitherMode::None));
        assert!("TPDF".parse::<DitherMode>().is_err());
        assert!("rectangular".parse::<DitherMode>().is_err());
        assert_eq!(DitherMode::default(), DitherMode::Tpdf);
        assert_eq!(DitherMode::Tpdf.to_string(), "tpdf");
        assert_eq!(DitherMode::None.to_string(), "none");
        assert!(DitherMode::Tpdf.is_enabled());
        assert!(!DitherMode::None.is_enabled());
    }

    #[test]
    fn truncation_matches_the_arithmetic_right_shift_it_replaces() {
        // The pre-dither reduction for 24-bit input was `value >> 8`; the
        // floor of the normalized sample scaled to 16-bit units must be
        // identical at both full-scale extremes and across the sign change.
        let cases = [
            0x7F_FFFF, -0x80_0000, -1, 1, 255, 256, -256, -255, 0x12_3456, -0x12_3456, 0,
        ];
        for value in cases {
            assert_eq!(
                quantize(s24(value), None),
                (value >> 8) as i16,
                "24-bit value {value}"
            );
        }
    }

    #[test]
    fn truncation_matches_the_arithmetic_right_shift_for_32_bit_integer() {
        for value in [
            i32::MAX,
            i32::MIN,
            -1,
            1,
            0x7FFF_FFFF,
            0x0001_0000,
            -0x0001_0000,
            0x1234_5678,
            -0x1234_5678,
        ] {
            let normalized = f64::from(value) / 2_147_483_648.0;
            assert_eq!(
                quantize(normalized, None),
                (value >> 16) as i16,
                "32-bit value {value}"
            );
        }
    }

    #[test]
    fn truncation_is_exact_for_16_bit_levels() {
        for value in [-32_768i32, -12_000, -1, 0, 1, 12_000, 32_767] {
            for normalized in [
                f64::from(value) / 32_768.0,
                f64::from(value) / 8_388_608.0 * 256.0,
            ] {
                assert_eq!(quantize(normalized, None), value as i16);
            }
        }
    }

    #[test]
    fn out_of_range_floats_clamp_instead_of_wrapping() {
        for (sample, expected) in [
            (1.0, 32_767),
            (1.5, 32_767),
            (f64::MAX, 32_767),
            (f64::INFINITY, 32_767),
            (-1.0, -32_768),
            (-1.5, -32_768),
            (f64::MIN, -32_768),
            (f64::NEG_INFINITY, -32_768),
            (f64::NAN, 0),
        ] {
            assert_eq!(quantize(sample, None), expected, "sample {sample}");
            // Dithering only moves the decision by at most one step, so a
            // clamped or non-finite sample can never wrap past full scale.
            let mut dither = TpdfDither::new(SEED);
            let dithered = quantize(sample, Some(&mut dither));
            assert!(
                (i32::from(dithered) - i32::from(expected)).abs() <= 1,
                "dithered {sample} -> {dithered}, expected about {expected}"
            );
        }
    }

    #[test]
    fn dithered_full_scale_stays_inside_the_16_bit_range() {
        let mut dither = TpdfDither::new(SEED);
        for _ in 0..10_000 {
            assert!((-32_768..=-32_767).contains(&i32::from(quantize(-1.0, Some(&mut dither)))));
            assert_eq!(quantize(1.0, Some(&mut dither)), 32_767);
        }
    }

    #[test]
    fn tpdf_noise_is_bounded_triangular_and_zero_mean() {
        let mut dither = TpdfDither::new(SEED);
        let draws = 200_000;
        let mut sum = 0.0;
        let mut sum_squares = 0.0;
        let mut inside_band = 0usize;
        for _ in 0..draws {
            let noise = dither.next_lsb_noise();
            assert!((-1.0..1.0).contains(&noise), "noise {noise} left (-1, 1)");
            sum += noise;
            sum_squares += noise * noise;
            if noise.abs() < 0.5 {
                inside_band += 1;
            }
        }
        let mean = sum / draws as f64;
        let variance = sum_squares / draws as f64 - mean * mean;
        assert!(
            mean.abs() < 0.01,
            "TPDF mean {mean} must be ~0 (no DC bias)"
        );
        assert!(
            (variance - 1.0 / 6.0).abs() < 0.01,
            "TPDF variance {variance} must be ~1/6 LSB^2"
        );
        let inside = inside_band as f64 / draws as f64;
        assert!(
            (inside - 0.75).abs() < 0.01,
            "triangular CDF at 0.5 LSB must be ~3/4, got {inside}"
        );
    }

    #[test]
    fn dither_sequence_is_reproducible_from_the_fixed_seed() {
        let mut first = TpdfDither::new(SEED);
        let mut second = TpdfDither::new(SEED);
        let mut other = TpdfDither::new(SEED ^ 1);
        let mut differs = false;
        for _ in 0..64 {
            let a = first.next_lsb_noise();
            let b = second.next_lsb_noise();
            assert_eq!(a.to_bits(), b.to_bits(), "same seed must replay exactly");
            if a.to_bits() != other.next_lsb_noise().to_bits() {
                differs = true;
            }
        }
        assert!(
            differs,
            "a different seed must produce a different sequence"
        );
    }

    #[test]
    fn reduction_shifts_dither_but_preserves_the_signal() {
        // A 24-bit ramp: dithering changes the low-order decision, yet every
        // sample must stay within one 16-bit LSB of the truncated value.
        let samples: Vec<f64> = (-5_000..5_000).map(|value| s24(value * 1000)).collect();
        let mut truncated = Vec::new();
        WideTo16::new(DitherMode::None).reduce(&samples, &mut truncated);
        let mut dithered = Vec::new();
        WideTo16::new(DitherMode::Tpdf).reduce(&samples, &mut dithered);

        assert_eq!(truncated.len(), samples.len());
        assert_eq!(dithered.len(), samples.len());
        assert_ne!(truncated, dithered, "TPDF must change the reduction");
        for (index, (loud, quiet)) in dithered.iter().zip(&truncated).enumerate() {
            // Truncation floors a value that dithering rounds after adding up
            // to one LSB of noise, so a sample can move by at most two LSB.
            assert!(
                (i32::from(*loud) - i32::from(*quiet)).abs() <= 2,
                "sample {index}: {loud} vs {quiet}"
            );
        }

        let mut repeat = Vec::new();
        WideTo16::new(DitherMode::Tpdf).reduce(&samples, &mut repeat);
        assert_eq!(dithered, repeat, "the reduction must be reproducible");
    }

    #[test]
    fn dither_is_sequential_across_reduction_calls() {
        // The generator advances across chunks: one whole-buffer reduction and
        // a chunked reduction of the same samples must agree byte for byte,
        // which is what makes container-independent output possible.
        let samples: Vec<f64> = (0..1_000)
            .map(|value| s24(value * 1000 - 500_000))
            .collect();
        let mut whole = Vec::new();
        WideTo16::new(DitherMode::Tpdf).reduce(&samples, &mut whole);

        let mut reduction = WideTo16::new(DitherMode::Tpdf);
        let mut accumulated = Vec::new();
        let mut chunked = Vec::new();
        for chunk in samples.chunks(37) {
            reduction.reduce(chunk, &mut chunked);
            accumulated.extend_from_slice(&chunked);
        }
        assert_eq!(whole, accumulated);
    }

    #[test]
    fn clip_stats_counts_hot_samples_and_formats_one_warning() {
        // NaN renders as silence (unchanged) and never counts as clipping;
        // in-range samples never count; hot finite samples count with the
        // largest overshoot winning.
        let mut reduction = WideTo16::new(DitherMode::None);
        let hot = 10f64.powf(2.8 / 20.0);
        let mut out = Vec::new();
        reduction.reduce(&[0.5, f64::NAN, -1.0, hot, -hot, 1.0], &mut out);
        let stats = reduction.clip_stats();
        assert_eq!(stats.clipped, 2);
        let warning = stats.warning().expect("hot input must warn");
        assert!(warning.contains("2 sample(s) exceeded full scale"), "{warning}");
        assert!(warning.contains("+2.80 dB"), "{warning}");
        // Encoded bytes are unaffected by the accounting: hot samples clamp
        // exactly as before.
        assert_eq!(out, vec![16384, 0, -32768, 32767, -32768, 32767]);

        // Nothing clamped: no warning.
        let mut quiet = WideTo16::new(DitherMode::Tpdf);
        quiet.reduce(&[0.0, -1.0, 0.25], &mut out);
        assert_eq!(quiet.clip_stats().warning(), None);
    }

    #[test]
    fn precision_notice_names_the_depth_and_the_active_policy() {
        assert_eq!(
            precision_notice("24-bit", DitherMode::Tpdf),
            "24-bit → 16-bit (TPDF dither) before AAC encoding; low-order source precision is \
             replaced by deterministic dither noise"
        );
        assert_eq!(
            precision_notice("32-bit float", DitherMode::Tpdf),
            "32-bit float → 16-bit (TPDF dither) before AAC encoding; low-order source precision \
             is replaced by deterministic dither noise"
        );
        assert_eq!(
            precision_notice("32-bit integer", DitherMode::None),
            "32-bit integer → 16-bit (truncation, no dither) before AAC encoding; low-order \
             source precision is discarded"
        );
    }
}
