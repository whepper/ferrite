//! Ferrite: part of a Third-Party Modified Version of the Fraunhofer FDK AAC
//! Codec Library for Android. Modifications and Rust implementation copyright
//! © 2025–2026 Jeroen Steenvoorde. Modification notice date: 2026-12-09.
//! Package: ferrite-aac (package license FDK-AAC); see rust/NOTICE for the full license text.
//!
//! FPE Phase 3 P3.2 — frequency-dependent absolute threshold of hearing
//! (ADR-0006 §3).
//!
//! Raises the PCM-floor stage's floor by the ISO 226:2003 threshold of hearing,
//! so bands in the ear's least sensitive regions (sub-100 Hz, above ~14 kHz) stop
//! receiving bits that cannot be heard. FPE-only and opt-in.
//!
//! **The curve itself is tabulated on [`crate::aac_enc::sfb::SfbConfig`]**
//! ([`super::super::sfb::SfbConfig::ath_db`]) in dB SPL, once per configuration.
//! This module owns only the conversion into the Q31-fraction domain, which is
//! where the modelling assumption lives.
//!
//! ## The level reference (ADR-0006 §3.1, decision A-1)
//!
//! An ATH is expressed in **dB SPL**; the threshold lane is a Q31 **fraction of
//! full scale**. Bridging them requires an explicit convention
//!
//! ```text
//! 0 dBFS  ≡  L_ref dB SPL        ath_fraction = 10^((ath_db - L_ref)/10)
//! ```
//!
//! which a codec cannot derive — it is a playback-level assumption, not a
//! measurable property of the signal. `L_ref` is therefore an owner decision
//! (A-1), not a tuned constant.
//!
//! ## Scaling (ADR-0006 §3.4, decision A-2)
//!
//! The floor is applied **unscaled** in the lane, i.e. the ATH term is *not*
//! multiplied by the PCM floor's `2^(∓energy_shift)` factor. That factor exists
//! because `pcm_quant` models quantizer noise in the stored domain; the ATH is a
//! property of the ear and must not inherit the block-exponent bookkeeping.
//!
//! Measured consequence, worth stating because it changes the model's character:
//! on real content the PCM floor lands at ≈1e-11 in the lane where the threshold
//! `T_f/16` sits at 1e-9…8e-7, so the PCM floor essentially never binds
//! (0/13 bands measured on m7-music frame 200). Because the unscaled ATH spans
//! 1e-11…1e-2 across the audio band, **wherever it is active it becomes the
//! binding floor** and the PCM term is irrelevant. That is the intended effect at
//! the extremes and is why the cap below matters.
//!
//! ## The cap (decision: `ath_max_db_re_fs`)
//!
//! `ath_max_db_re_fs` bounds the ATH fraction from **above**, i.e. it is a lower
//! bound on `ath_db - L_ref`. It is the band-edge safety valve: no band may be
//! raised past it purely because the curve is steep somewhere.
//!
//! Where it actually binds is worth stating, because it is not where it reads
//! like it should be. On the 49-band 48 kHz long layout the sampled curve peaks
//! at the *bottom* of the spectrum (46.1 dB SPL in the 47 Hz band →
//! `1.01e-5` ≈ −49.9 dB re FS), while the 19.9 kHz band is `2.28e-6`
//! (−56.4 dB). Every band is therefore under the default −40 dB cap, so at
//! 48 kHz the cap is **inert** by measurement (caps of 0, −20 and −40 dB give
//! identical bitstreams), it first clips the lowest band at −50 dB, and it only
//! reaches the top octave at or below −56.4 dB. Tightening it is the
//! bandwidth-safety dial, not a bitrate dial (ADR-0006 §10.2/§10.4).

/// Absolute-threshold configuration (ADR-0006 §3).
///
/// `Default` is **off**: `enabled = false` skips the whole ATH conversion, so the
/// threshold lane, the bitstream, and every committed pin are bit-identical to
/// the pre-Phase-3 baseline.
#[derive(Clone, Copy, Debug)]
pub(crate) struct AthParams {
    /// Opt-in switch. `false` (default) leaves the lane untouched.
    pub(crate) enabled: bool,
    /// `0 dBFS ≡ l_ref_db` dB SPL (decision A-1; owner-ratified default 96).
    pub(crate) l_ref_db: f64,
    /// Upper bound on the ATH fraction, in dB relative to full scale: the floor
    /// is `min(10^((ath_db - l_ref)/10), 10^(max_db_re_fs/10))`. Clamped to
    /// `≤ 0` so the curve can never raise a band above full scale.
    pub(crate) max_db_re_fs: f64,
}

impl Default for AthParams {
    fn default() -> Self {
        Self {
            enabled: false,
            l_ref_db: 96.0,
            max_db_re_fs: -40.0,
        }
    }
}

impl AthParams {
    /// True when the ATH stage runs. The orchestration uses this to skip the
    /// per-element conversion entirely, so the default path costs nothing.
    #[inline]
    pub(crate) fn enabled(&self) -> bool {
        self.enabled
    }

    /// Power fraction of full scale for a band whose ATH is `ath_db` SPL.
    ///
    /// Returns `0.0` when disabled (a floor of zero is a no-op), and falls back to
    /// `0.0` for a non-finite `ath_db` so a malformed table cannot raise the lane.
    /// The result is clamped to the cap and to `[0, 1]`.
    #[inline]
    pub(crate) fn fraction(&self, ath_db: f64) -> f64 {
        if !self.enabled || !ath_db.is_finite() {
            return 0.0;
        }
        let l_ref = if self.l_ref_db.is_finite() {
            self.l_ref_db
        } else {
            return 0.0;
        };
        let cap_db = if self.max_db_re_fs.is_finite() {
            self.max_db_re_fs.min(0.0)
        } else {
            0.0
        };
        let db_re_fs = (ath_db - l_ref).min(cap_db);
        let frac = 10f64.powf(db_re_fs / 10.0);
        if frac.is_finite() && frac > 0.0 {
            frac.min(1.0)
        } else {
            0.0
        }
    }

    /// Fills `out[..n]` with [`Self::fraction`] for the tabulated dB-SPL curve.
    /// One `powf` per band, called once per element (not per window).
    pub(crate) fn fractions_into(&self, ath_db: &[f64], n: usize, out: &mut [f64]) {
        debug_assert!(out.len() >= n);
        for (o, &db) in out.iter_mut().zip(ath_db.iter()).take(n) {
            *o = self.fraction(db);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disabled_yields_zero_floor() {
        let p = AthParams::default();
        assert!(!p.enabled());
        for db in [0.0, 20.0, 40.0, f64::NAN, f64::INFINITY] {
            assert_eq!(p.fraction(db), 0.0);
        }
    }

    #[test]
    fn fraction_follows_the_level_reference() {
        let p = AthParams {
            enabled: true,
            l_ref_db: 96.0,
            max_db_re_fs: 0.0,
        };
        // 96 dB SPL at 0 dBFS is full scale; 86 dB SPL is 10 dB below it.
        assert!((p.fraction(96.0) - 1.0).abs() < 1e-12);
        assert!((p.fraction(86.0) - 0.1).abs() < 1e-12);
        assert!((p.fraction(-4.0) - 1e-10).abs() < 1e-21);
        // The ATH dB value is the level at which a band only just becomes
        // audible: the *higher* it is, the less sensitive the ear and the larger
        // the floor the band may carry. Monotone in the curve's dB value.
        assert!(p.fraction(10.0) > p.fraction(0.0));
    }

    #[test]
    fn cap_bounds_the_floor() {
        let uncapped = AthParams {
            enabled: true,
            l_ref_db: 96.0,
            max_db_re_fs: 0.0,
        };
        let capped = AthParams {
            enabled: true,
            l_ref_db: 96.0,
            max_db_re_fs: -40.0,
        };
        // The cap is a ceiling on the floor, so it binds at the *bottom* of the
        // curve: 78.5 dB SPL at 20 Hz is -17.5 dB re FS uncapped, held at -40 dB
        // re FS by the cap.
        assert!((capped.fraction(78.5) - 1e-4).abs() < 1e-18);
        assert!(capped.fraction(78.5) < uncapped.fraction(78.5));
        // Below the cap the value is untouched: 40.2 dB SPL at 20 kHz is
        // -55.8 dB re FS, already under the ceiling.
        assert!((capped.fraction(40.2) - uncapped.fraction(40.2)).abs() < 1e-21);
        assert!((capped.fraction(40.2) - 10f64.powf(-5.58)).abs() < 1e-21);
    }

    #[test]
    fn non_finite_inputs_never_raise_the_lane() {
        let p = AthParams {
            enabled: true,
            l_ref_db: f64::NAN,
            max_db_re_fs: -40.0,
        };
        assert_eq!(p.fraction(20.0), 0.0);
        let p2 = AthParams {
            enabled: true,
            l_ref_db: 96.0,
            max_db_re_fs: f64::NAN,
        };
        // A non-finite cap degrades to "no raise above full scale", not a panic.
        assert!(p2.fraction(20.0) <= 1.0);
    }

    #[test]
    fn fractions_into_fills_exactly_n_entries() {
        let p = AthParams {
            enabled: true,
            l_ref_db: 96.0,
            max_db_re_fs: -40.0,
        };
        let curve = [40.2, 0.0, -6.0];
        let mut out = [-1.0f64; 4];
        p.fractions_into(&curve, 3, &mut out);
        assert!(out[0] > 0.0 && out[1] > 0.0 && out[2] > 0.0);
        assert_eq!(out[3], -1.0, "entries past n must be untouched");
    }
}
