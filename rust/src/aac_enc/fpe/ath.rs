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
//! (corrected 2026-12-17; supersedes the original audit)
//!
//! The PCM-floor stage is
//!
//! ```text
//! T_f[b] = max(T_f[b] / 16.0, pcm_f[b]·2^(−es), ath_lane[b])
//! ```
//!
//! so `ath_lane` must enter in the **post-`/16`** domain — the same domain as
//! `pcm_f[b]·2^(−es)` — and *not* the 4-bit-headroom domain the threshold lane
//! starts in. Converting the FS fraction into that domain takes two steps
//! that the original (pre-2026-12-17) audit conflated, which is why the ATH
//! shipped peak-referenced:
//!
//! 1. **`E_f` is *not* a power fraction of full scale.** The rescale stage
//!    computes `E_f[b] = E_real[b]·2^(−2m)` where `E_real` is the shipped
//!    MDCT's coefficient energy and `m = mdct_scale` is the element peak
//!    exponent ([`super::energy::peak_exponent`]: `max(0, ceil(log2(peak)))+1`
//!    over the whole element's spectrum). The original audit assumed
//!    `E_f = 1.0 ⇔ 0 dBFS`; that is false for every `m` — a band's `E_f`
//!    depends on the frame peak through `2^(−2m)`.
//! 2. **`E_real` converts from FS power via the MDCT energy gain `G`.** A
//!    band carrying time-domain power fraction `p_b` re full scale has
//!    `E_real[b] ≈ G·p_b` with `G = 2N²` (`2^21` long, `2^15` short;
//!    [`super::constants::ATH_G_LONG_F`] / `ATH_G_SHORT_F`, derivation
//!    there). Hence `E_f[b] ≈ G·p_b·2^(−2m)`.
//! 3. **`T_f = E_f·C_RATIO_F` is the *pre*-floor lane**, carrying the four
//!    `THR_SHIFTBITS` headroom bits: the Q31 mirror evaluates `thr >> 4` there
//!    and this chain applies `/16.0`, so a band's own post-shift threshold is
//!    `E_f·C_RATIO_F/16` (−29.0 dB re its own `E_f`).
//! 4. **`pcm_f·2^(−es)` is already post-`/16`**: `pcm_f` is
//!    `pcm_quant_q31 / 2³¹`, a band-integrated power fraction, and `2^(−es)` is
//!    block-exponent bookkeeping for a value tabulated at a reference exponent.
//! 5. **`ath_fraction = 10^((ath_db − l_ref)/10)` is a power fraction of full
//!    scale** under the `0 dBFS ≡ l_ref dB SPL` convention (A-1).
//!
//! The lane value is therefore
//!
//! ```text
//! ath_lane[b] = ath_fraction[b] · G · 2^(−2m)
//! ```
//!
//! computed once per element at the final `m` (post-TNS), where `G` is
//! selected by the channel's window kind. The `G·2^(−2m)` factor is exactly
//! the normalisation the energies carry, so the ATH-vs-threshold comparison
//! is against absolute level: it cancels in the ratio below. No `/16`
//! belongs on `ath_lane` (it enters post-shift, like `pcm_f·2^(−es)`), and
//! the per-window `2^(∓es)` accumulator does not belong either (see
//! *Scaling* below).
//!
//! **Worked reference band** (ISO 226:2003 at 1 kHz, `ATH = 2.4 dB SPL`,
//! `l_ref = 96`, any element peak `m`, long windows):
//!
//! ```text
//! ath_fraction   = 10^((2.4 − 96)/10) = 4.3652e-10   →  −93.6 dB re FS (power)
//! ath_lane       = ath_fraction · 2^21 · 2^(−2m)
//! own threshold  = E_f·C_RATIO_F/16,  E_f = 2^21 · p_b · 2^(−2m)
//! ATH binds iff  p_b < 16·ath_fraction/C_RATIO_F = 3.4674e-7  →  −64.6 dBFS
//! ```
//!
//! The `G·2^(−2m)` factor cancels: the crossover is **−64.6 dBFS band power
//! at every frame peak**, where the pre-fix unscaled insertion put the
//! crossover `2^(2m)` higher in loud frames (measured 2026-12-17: `m=1`
//! quiet vs `m=10–11` masked, a 54–60 dB swing; a −80 dBFS 16 kHz tone was
//! coded in full alone yet removed next to a loud 1 kHz tone). The dB
//! identity `10·log10(ath_fraction) ≡ ath_db − l_ref` is unchanged —
//! `--ath-lref 96` still behaves as 96 dB SPL — and a `/16` misalignment
//! would still shift the floor by 12.04 dB; neither is present.
//!
//! ## Scaling (ADR-0006 §3.4, decision A-2 as amended 2026-12-17)
//!
//! The original A-2 decision applied the ATH **unscaled** in the lane, on
//! the premise that `E_f` was already a power fraction of full scale. That
//! premise is false (step 1 above): `E_f` carries the element's
//! `2^(−2m)` peak normalisation, so the unscaled ATH was peak-referenced —
//! inert on quiet content, binding on quiet bands of loud frames. The
//! amended rule (owner-authorised staged ATH fix, 2026-12-17):
//!
//! - the ATH **is** scaled by `G·2^(−2m)` at the per-element conversion —
//!   the same element exponent the energies carry, at the final post-TNS
//!   `m` — making the comparison absolute-level;
//! - the ATH is still **not** multiplied by the PCM floor's per-window
//!   `2^(∓energy_shift)` accumulator (`es` starts at `2m` and increments by
//!   `PCM_QUANT_THR_SCALE` per window). That accumulator exists because
//!   `pcm_quant` models quantizer noise in the stored domain; the ATH is a
//!   property of the ear and must not inherit per-window bookkeeping. The
//!   conversion runs once per element, so no per-window variation enters.
//!
//! Measured consequence of the pre-fix form, retained because it changes
//! the model's character: on real content the PCM floor lands at ≈1e-11 in
//! the lane where the threshold `T_f/16` sits at 1e-9…8e-7, so the PCM
//! floor essentially never binds (0/13 bands measured on m7-music frame
//! 200). Because the unscaled ATH spanned 1e-11…1e-2 across the audio band
//! while the lane itself floats with the frame peak, wherever it was active
//! it became the binding floor and the PCM term was irrelevant — at
//! peak-relative levels. Post-fix the ATH lane carries the same FS
//! fractions mapped through `G·2^(−2m)`, binding at the absolute crossovers
//! above; the cap below still bounds the steep band edges.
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
/// `Default` is the **library default** since OD-42 (2026-12-18, reversing
/// the OD-38 promotion): the curve conversion is off (`enabled = false`);
/// the opt-in `enabled = true` runs it at the ratified `L_ref = 96 dB SPL`.
/// `enabled = false` — also what `with_ath(false)` /
/// `aac-convert --no-perceptual` selects — skips the whole conversion, so the
/// threshold lane, the bitstream, and every pre-Phase-3 pin are bit-identical
/// to the pre-OD-38 default.
#[derive(Clone, Copy, Debug)]
pub(crate) struct AthParams {
    /// Switch. `false` is the library default since OD-42; `true` (the OD-38
    /// default) enables the stage and leaves the lane untouched when off.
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
            // OD-42 (2026-12-18): demoted from the OD-38 promotion back to
            // `false` — the pre-OD-38 default, also the `with_ath(false)`
            // opt-out — so the model is opt-in again. `l_ref_db`/`max_db_re_fs`
            // keep the ratified values for the opt-in path.
            enabled: false,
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

    /// Fills `out[..n]` with the **lane** ATH for the tabulated dB-SPL curve:
    /// `fraction(db) · G · 2^(−2·mdct_scale)`, where `G` is the MDCT
    /// band-energy gain for the window kind (`short`) and `mdct_scale` is
    /// the element's final (post-TNS) peak exponent — the same normalisation
    /// the band energies carry, so the comparison against `T_f/16` is at
    /// absolute level (module doc, step 2/5). The −40 dB cap inside
    /// [`Self::fraction`] is applied in the FS domain before this scaling.
    /// One `powf` per band, called once per element (not per window).
    pub(crate) fn fractions_into(
        &self,
        ath_db: &[f64],
        n: usize,
        out: &mut [f64],
        mdct_scale: i32,
        short: bool,
    ) {
        debug_assert!(out.len() >= n);
        let gain = if short {
            super::constants::ATH_G_SHORT_F
        } else {
            super::constants::ATH_G_LONG_F
        };
        // Exact power of two for every reachable exponent (as in
        // `thresholds::apply_pcm_floor_f`'s `2f64.powi` scaling).
        let lane_scale = gain * 2f64.powi(-2 * mdct_scale);
        for (o, &db) in out.iter_mut().zip(ath_db.iter()).take(n) {
            *o = self.fraction(db) * lane_scale;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// OD-42 (2026-12-18): the library default is the disabled model at the
    /// owner-ratified `L_ref = 96 dB SPL` and the `-40 dB` re-full-scale cap
    /// (kept for opt-in). Superseded OD-38 default retained verbatim:
    /// `enabled = true` ("OD-38 default must enable the ATH").
    #[test]
    fn default_is_the_disabled_library_default() {
        let p = AthParams::default();
        assert!(!p.enabled(), "OD-42 default must disable the ATH");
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
        // Lane conversion at `m = 0`, long: scale is `ATH_G_LONG_F`, so the
        // entries are the FS fractions times that exact gain (still > 0).
        p.fractions_into(&curve, 3, &mut out, 0, false);
        assert!(out[0] > 0.0 && out[1] > 0.0 && out[2] > 0.0);
        assert_eq!(out[3], -1.0, "entries past n must be untouched");
    }

    /// HIGH-2 domain audit, corrected 2026-12-17: the lane ATH enters the
    /// **post-`THR_SHIFTBITS`** lane (after its four headroom bits are
    /// removed, `/16`) scaled by `G·2^(−2m)`. The superseded version of this
    /// test assumed `E_f = 1.0` is a 0 dBFS band and inserted the raw FS
    /// fraction verbatim; `E_f = E_real·2^(−2m)` is peak-normalised, so that
    /// premise made the crossover frame-peak-dependent (the bug this fix
    /// removes). Worked at 1 kHz (ISO 226:2003, `ATH = 2.4 dB SPL`,
    /// `l_ref = 96`) at two element peaks (`m = 1` quiet-clamped, `m = 11`
    /// loud frame) so that a missing/extra `/16` (12.04 dB), a missing
    /// `G·2^(−2m)` factor, or a window-kind gain swap each fail.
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

        // Lane conversion: `ath_lane = ath_f · G · 2^(−2m)`, exact powers of
        // two throughout, so the physical crossover band power
        // `p* = (16·ath_lane/C_RATIO_F) / (G·2^(−2m))` must be identical at
        // every element peak — the regression pin for the peak-referencing
        // bug (pre-fix, `p*` rose by `2^(2m)`). Long and short gains alike.
        let g_long = crate::aac_enc::fpe::constants::ATH_G_LONG_F;
        let g_short = crate::aac_enc::fpe::constants::ATH_G_SHORT_F;
        let cross_p = 16.0 * ath_f / C_RATIO_F; // 3.4674e-7 == -64.6 dBFS
        assert!(
            (10.0 * cross_p.log10() + 64.6).abs() < 1e-5,
            "crossover must be -64.6 dBFS band power, got {}",
            10.0 * cross_p.log10(),
        );
        let lane_at = |m: i32, short: bool| {
            let mut out = [0.0f64; 1];
            p.fractions_into(&[ath_db], 1, &mut out, m, short);
            out[0]
        };
        for (m, short, gain) in [(1, false, g_long), (11, false, g_long), (1, true, g_short)] {
            let lane_scale = gain * 2f64.powi(-2 * m);
            let ath_lane = lane_at(m, short);
            assert_eq!(
                ath_lane,
                ath_f * lane_scale,
                "m={m} short={short}: lane ATH must be ath_f·G·2^-2m"
            );
            let p_star = (16.0 * ath_lane / C_RATIO_F) / lane_scale;
            assert_eq!(
                p_star, cross_p,
                "m={m} short={short}: physical crossover must be peak-invariant"
            );
        }

        // (2) A band at the crossover: its own post-shift threshold is
        // `E_f·C_RATIO_F/16` with `E_f = G·p·2^(−2m)` — not `C_RATIO_F/16`
        // at `E_f = 1` (the superseded premise). Below the crossover the
        // lane ATH is the binding term and is assigned verbatim by the
        // kernel: already post-`/16`, so neither x16 nor /16 there.
        let m = 11;
        let ath_lane = lane_at(m, false);
        let e_cross = g_long * cross_p * 2f64.powi(-2 * m);
        let mut thr_ath = [init_threshold_f(e_cross * 0.99)];
        apply_pcm_floor_f(&mut thr_ath, &pcm_zero, &[ath_lane], &mut energy_shift);
        assert_eq!(thr_ath[0], ath_lane, "lane ATH must bind verbatim");
        assert_ne!(thr_ath[0], ath_lane * 16.0, "no stray x16 (+12.04 dB)");
        assert_ne!(thr_ath[0], ath_lane / 16.0, "no stray /16 (-12.04 dB)");

        // Just above the crossover the band keeps its own threshold, so the
        // comparison direction is pinned as well.
        let above_pre = init_threshold_f(e_cross * 1.01);
        let mut thr_above = [above_pre];
        apply_pcm_floor_f(&mut thr_above, &pcm_zero, &[ath_lane], &mut energy_shift);
        assert_eq!(
            thr_above[0],
            above_pre / 16.0,
            "a louder band keeps its threshold"
        );
    }
}
