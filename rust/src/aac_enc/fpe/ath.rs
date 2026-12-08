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
//! ## Domain alignment with the post-`THR_SHIFTBITS` threshold lane
//!
//! The PCM-floor stage is
//!
//! ```text
//! T_f[b] = max(T_f[b] / 16.0, pcm_f[b]·2^(−es), ath_f[b])
//! ```
//!
//! so `ath_f` must enter in the **post-`/16`** domain — the same domain as
//! `pcm_f[b]·2^(−es)` — and *not* the 4-bit-headroom domain the threshold lane
//! starts in. That is an assumption worth auditing, so the whole chain from
//! digital full scale is worked here and pinned by the unit tests below.
//!
//! 1. **`E_f` is a power fraction of full scale.** [`super::output::fraction_to_stored`]
//!    is `round(v·2³¹)` and saturates at `i32::MAX` for `v = 1.0`, so `E_f = 1.0`
//!    is a 0 dBFS band.
//! 2. **`T_f = E_f·C_RATIO_F` is the *pre*-floor lane**, carrying the four
//!    `THR_SHIFTBITS` headroom bits: the Q31 mirror evaluates `thr >> 4` there
//!    and this chain applies `/16.0`. A 0 dBFS band therefore has
//!    `T_f/16 = C_RATIO_F/16 = 1.2589e-3`, i.e. **−29.0 dB re full scale**.
//! 3. **`pcm_f·2^(−es)` is already post-`/16`**: `pcm_f` is
//!    `pcm_quant_q31 / 2³¹`, a band-integrated power fraction, and `2^(−es)` is
//!    block-exponent bookkeeping for a value tabulated at a reference exponent.
//! 4. **`ath_fraction = 10^((ath_db − l_ref)/10)` is a power fraction of full
//!    scale** under the `0 dBFS ≡ l_ref dB SPL` convention (A-1).
//!
//! Steps 3 and 4 are both plain power fractions and step 2's `/16` yields one,
//! so the three terms are dimensionally consistent: **no `/16` and no `2^(±es)`
//! factor belongs on `ath_f`.** The `2^(−es)` on the `pcm_f` term is tabulation
//! bookkeeping, and the ATH has no such tabulation (decision A-2).
//!
//! **Worked 0 dBFS reference band** (ISO 226:2003 at 1 kHz, `ATH = 2.4 dB SPL`,
//! `l_ref = 96`):
//!
//! ```text
//! ath_f          = 10^((2.4 − 96)/10) = 4.3652e-10   →  −93.6 dB re FS
//! T_f/16 (E_f=1) = C_RATIO_F/16        = 1.2589e-3    →  −29.0 dB re FS
//! crossover      = E_f < 16·ath_f/C_RATIO_F = 3.4674e-7  →  −64.6 dBFS
//! ```
//!
//! `ath_f` sits 64.6 dB below a full-scale band's threshold, so it cannot bind
//! at 0 dBFS and starts binding once the band energy falls below −64.6 dBFS.
//! The dB identity `10·log10(ath_f) ≡ ath_db − l_ref` holds exactly, which is
//! the calibration claim: `--ath-lref 96` behaves as 96 dB SPL, not as a value
//! shifted by the 12.04 dB that a `THR_SHIFTBITS` misalignment would introduce.
//! Applied to `ath_f` itself, a missing `/16` would make the floor 12.04 dB
//! *more* aggressive and a stray `/16` 12.04 dB *less* aggressive; the kernel
//! assigns `ath_f` verbatim, so neither is present.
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
/// `Default` is the **library default** since the OD-38 promotion: the curve
/// conversion runs (`enabled = true`) at the ratified `L_ref = 96 dB SPL`.
/// `enabled = false` — the opt-out that `with_ath(false)` /
/// `aac-convert --no-perceptual` selects — skips the whole conversion, so the
/// threshold lane, the bitstream, and every pre-Phase-3 pin are bit-identical
/// to the pre-OD-38 default.
#[derive(Clone, Copy, Debug)]
pub(crate) struct AthParams {
    /// Switch. `true` is the library default since OD-38; `false` leaves the
    /// lane untouched.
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
            // OD-38 (2026-12-16): promoted from `false` — the pre-OD-38
            // default, now the `with_ath(false)` opt-out — to the enabled
            // model at the ratified level reference.
            enabled: true,
            l_ref_db: 96.0,
            max_db_re_fs: -40.0,
        }
    }
}

impl AthParams {
    /// True when the ATH stage runs. The orchestration uses this to skip the
    /// per-element conversion entirely, so the opt-out path costs nothing.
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

    /// OD-38 (2026-12-16): the library default is the enabled model at the
    /// owner-ratified `L_ref = 96 dB SPL` and the `-40 dB` re-full-scale cap.
    #[test]
    fn default_is_the_enabled_library_default() {
        let p = AthParams::default();
        assert!(p.enabled(), "OD-38 default must enable the ATH");
        assert_eq!(p.l_ref_db.to_bits(), 96.0f64.to_bits());
        assert_eq!(p.max_db_re_fs.to_bits(), (-40.0f64).to_bits());
    }

    #[test]
    fn disabled_yields_zero_floor() {
        let p = AthParams {
            enabled: false,
            ..AthParams::default()
        };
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

    /// HIGH-2 domain audit: `ath_f` enters the **post-`THR_SHIFTBITS`** lane,
    /// i.e. the threshold *after* its four headroom bits are removed (`/16`).
    /// Worked on a 0 dBFS reference band (ISO 226:2003 at 1 kHz,
    /// `ATH = 2.4 dB SPL`, `l_ref = 96`) so that either a missing or an extra
    /// `/16` (12.04 dB) would fail rather than pass unnoticed.
    #[test]
    fn ath_fraction_matches_the_post_shiftbits_threshold_domain() {
        use crate::aac_enc::fpe::constants::C_RATIO_F;
        use crate::aac_enc::fpe::thresholds::{apply_pcm_floor_f, init_threshold_f};

        // ISO 226:2003 Table 1 at 1 kHz.
        let ath_db = 2.4;
        let l_ref = 96.0;
        let p = AthParams {
            enabled: true,
            l_ref_db: l_ref,
            max_db_re_fs: 0.0,
        };
        let ath_f = p.fraction(ath_db);

        // (4) The calibration claim: `ath_f` is a power fraction of full scale
        // under `0 dBFS == l_ref dB SPL`, so its dB image is exactly
        // `ath_db - l_ref` (-93.6 dB re FS). A /16 misalignment breaks this.
        assert!(
            (10.0 * ath_f.log10() - (ath_db - l_ref)).abs() < 1e-9,
            "ATH dB image must be ath_db - l_ref",
        );

        // The floor kernel takes the *pre*-floor lane (`T_f`, the four
        // `THR_SHIFTBITS` headroom bits still present) and divides by 16
        // itself; `pcm_f` is zero here so only the threshold and the ATH
        // compete.
        let pcm_zero = [0.0];
        let mut energy_shift = 0;

        // (2) A 0 dBFS band: `E_f = 1.0` gives `T_f = C_RATIO_F`, so the band's
        // own post-shift threshold is `C_RATIO_F / 16` == -29.0 dB re FS.
        let t_pre_full_scale = init_threshold_f(1.0);
        let mut thr_full_scale = [t_pre_full_scale];
        apply_pcm_floor_f(&mut thr_full_scale, &pcm_zero, &[ath_f], &mut energy_shift);
        let t_post = t_pre_full_scale / 16.0;
        assert_eq!(
            thr_full_scale[0], t_post,
            "a 0 dBFS band keeps its own threshold"
        );
        assert!(
            (10.0 * t_post.log10() + 29.0).abs() < 1e-5,
            "0 dBFS post-shift threshold must be -29.0 dB re FS, got {}",
            10.0 * t_post.log10(),
        );

        // The band energy at which `T_f/16` crosses the ATH:
        // `E_f = 16*ath_f/C_RATIO_F` == 3.4674e-7 == -64.6 dBFS.
        let cross = 16.0 * ath_f / C_RATIO_F;
        assert!(
            (10.0 * cross.log10() + 64.6).abs() < 1e-5,
            "crossover must be -64.6 dBFS, got {}",
            10.0 * cross.log10(),
        );

        // (1)/(3) Below the crossover the ATH is the binding term and is
        // assigned verbatim: it is already in the post-`/16` domain, so it
        // must be neither x16 nor /16 there.
        let mut thr_ath = [init_threshold_f(cross * 0.99)];
        apply_pcm_floor_f(&mut thr_ath, &pcm_zero, &[ath_f], &mut energy_shift);
        assert_eq!(thr_ath[0], ath_f, "ATH must enter the lane unscaled");
        assert_ne!(thr_ath[0], ath_f * 16.0, "no stray x16 (+12.04 dB)");
        assert_ne!(thr_ath[0], ath_f / 16.0, "no stray /16 (-12.04 dB)");

        // Just above the crossover the band keeps its own threshold, so the
        // comparison direction is pinned as well.
        let above_pre = init_threshold_f(cross * 1.01);
        let mut thr_above = [above_pre];
        apply_pcm_floor_f(&mut thr_above, &pcm_zero, &[ath_f], &mut energy_shift);
        assert_eq!(
            thr_above[0],
            above_pre / 16.0,
            "a louder band keeps its threshold"
        );
    }
}
