//! Ferrite: part of a Third-Party Modified Version of the Fraunhofer FDK AAC
//! Codec Library for Android. Modifications and Rust implementation copyright
//! © 2025–2026 Jeroen Steenvoorde. Modification notice date: 2026-10-26.
//! Package: ferrite-aac (package license FDK-AAC); see rust/NOTICE for the full license text.
//!
//! Phase 2 **P2.5a-1**: native `f64` log-domain primitives for the float lane.
//!
//! The Q31 reference lane expresses every log-domain quantity through two
//! fixed-point laws in [`super::q31`]:
//!
//! - [`q31::calc_ld_data`] — `fLog2`, a **degree-10 Taylor** evaluation of
//!   `log2(x)` with a `.5..1` mantissa normalization, returning
//!   `log2(x)/64` as Q31.
//! - [`q31::calc_inv_ld_data`] — `CalcInvLdData`, a **table-interpolated**
//!   `2^(64·ld)` (5-bit `EXP2`/`EXP2W`/`EXP2X` segments), clamped to
//!   `±31/64` in Ld units, returning a **plain integer** (not Q31), and
//!   returning `MAXVAL` for `ld == 0` as a "no data" sentinel.
//!
//! Both are approximations whose error exists only to fit `FIXP_DBL`. The
//! float lane carries the *exact* laws instead — the same class of sanctioned
//! divergence as P2.4's replacement of the `invSqrtNorm2²` approximation with
//! the exact `1/E_q` (`docs/fpe/assessment/Phase2-OD36-float-tns-pin-rerecord-2026-12-14.md`).
//!
//! Nothing in this module is consumed by a production stage yet: P2.5a-1
//! introduces the primitives and pins their agreement envelope against the
//! Q31 laws. P2.5a-3/P2.5a-4 wire them into S2/PE/IS.
//!
//! **The Q31 lane is untouched.** These functions add a parallel definition;
//! no `q31` behavior and no existing call site changes.

/// Ld value of a non-positive input: C `FL2FXCONST_DBL(-1.0f)` (Q31 `i32::MIN`).
pub(crate) const LD_SENTINEL_F: f64 = -1.0;

/// `NEG_LIM` of `CalcInvLdData` (`q31.rs:440`): `FL2FXCONST_DBL(-31.0/64.0)`.
/// Ld values below this clamp to zero.
pub(crate) const INV_LD_NEG_LIM: f64 = -31.0 / 64.0;

/// `POS_LIM` of `CalcInvLdData` (`q31.rs:441`): `FL2FXCONST_DBL(31.0/64.0)`.
/// Q31 saturates at or above this; the float lane does not (see
/// [`inv_ld_f`]). Retained so the agreement tests can state *where* the Q31
/// law stops being comparable.
#[cfg(test)]
pub(crate) const INV_LD_POS_LIM: f64 = 31.0 / 64.0;

/// C `MAXVAL` (`i32::MAX`) as the float lane represents it — the value the Q31
/// law saturates to, used by the agreement tests to exclude that region.
#[cfg(test)]
pub(crate) const INV_LD_MAXVAL_F: f64 = i32::MAX as f64;

/// Exact `fLog2` in the project's Ld convention: `log2(x) / 64`.
///
/// This is the law [`q31::calc_ld_data`] approximates.
///
/// **Domain.** `x` is the **real linear value**, not a Q31 integer. The Q31
/// law is defined on a Q31 *fraction*, so the correspondence is
/// `calc_ld_data(x_q31) ≈ q31(ld_f(x_q31 / 2^31))`. Verified empirically:
/// `calc_ld_data(2^30) = -33_550_519 ≈ Q31(-1/64)`, because
/// `2^30 / 2^31 = 0.5` and `log2(0.5)/64 = -1/64`. Energy, threshold and
/// spread stored ints are Q31 fractions; band widths and form-factor sums are
/// plain integers and use [`super::q31::calc_ld_int`] on the Q31 side.
///
/// Non-positive input yields [`LD_SENTINEL_F`], mirroring C's
/// `FL2FXCONST_DBL(-1.0f)` return for `x <= 0`.
#[inline]
pub(crate) fn ld_f(x: f64) -> f64 {
    if !(x > 0.0) {
        LD_SENTINEL_F
    } else {
        libm::log2(x) / 64.0
    }
}

/// Exact `CalcInvLdData`: `2^(64·ld)` as a **plain integer** value.
///
/// The float lane carries the exact law, so the two Q31 *representability*
/// artifacts are deliberately not reproduced:
///
/// - `POS_LIM` saturation (`ld >= 31/64 → MAXVAL`). In Q31 the linear value
///   stops fitting at `2^31`; an `f64` carries it.
/// - The `ld == 0 → MAXVAL` "no data" sentinel. C cannot distinguish "Ld 0"
///   from "unset" in one `FIXP_DBL`; the float lane states "no data" as
///   [`LD_SENTINEL_F`] instead, so Ld `0.0` is honestly the value `1.0`.
///   Carrying C's sentinel here would make `inv_ld_f(ld_f(1.0)) == MAXVAL`
///   and break the composability that is the point of the float lane.
///
/// The `NEG_LIM` clamp **is** reproduced (`ld <= -31/64 → 0`): it is the C
/// `set_zero` floor, it agrees with representing the [`LD_SENTINEL_F`]
/// "no data" state as zero linear energy, and it keeps the function total for
/// any subnormal-range Ld. `2^(64·ld)` underflows there anyway, so the clamp
/// is exact rather than approximate.
#[inline]
pub(crate) fn inv_ld_f(ld: f64) -> f64 {
    if ld.is_nan() {
        return f64::NAN;
    }
    if ld <= INV_LD_NEG_LIM {
        0.0
    } else {
        libm::exp2(64.0 * ld)
    }
}

/// Q31 Ld (`i32`) → real Ld (`f64`). Exact: Q31 Ld is `log2/64` scaled by `2^31`.
#[inline]
#[allow(dead_code)]
pub(crate) fn ld_f_of_q31(q: i32) -> f64 {
    q as f64 / 2_147_483_648.0
}

/// Real Ld (`f64`) → Q31 Ld (`i32`), the inverse of [`ld_f_of_q31`].
///
/// Rounds to nearest and saturates at the `i32` range, so a finite float Ld is
/// always representable. `i32::MIN` is reserved by C for the `-1.0` sentinel,
/// which [`ld_f`] already produces for non-positive input.
#[inline]
pub(crate) fn q31_of_ld_f(ld: f64) -> i32 {
    if ld.is_nan() {
        return 0;
    }
    let scaled = (ld * 2_147_483_648.0).round();
    if scaled >= i32::MAX as f64 {
        i32::MAX
    } else if scaled <= i32::MIN as f64 {
        i32::MIN
    } else {
        scaled as i32
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::aac_enc::q31::{calc_inv_ld_data, calc_ld_data};

    /// Q31 fractions spanning the stored-energy range the psy chain produces.
    /// `i32::MAX` itself is excluded: `fLog2`'s domain requires `x_m < 1.0`
    /// (Q31), and that single boundary value is C-artifact territory, not a
    /// law difference.
    fn q31_fractions() -> Vec<i32> {
        let mut v: Vec<i32> = Vec::new();
        for k in 0..31i64 {
            for cand in [1i64 << k, (1i64 << k) + 1, (1i64 << (k + 1)) - 1] {
                if let Ok(x) = i32::try_from(cand) {
                    v.push(x);
                }
            }
        }
        v.extend(1..=4096);
        let mut x = 3i32;
        while let Some(n) = x.checked_mul(7) {
            if n == i32::MAX {
                break;
            }
            v.push(n);
            x = n;
        }
        v.retain(|&x| x > 0 && x < i32::MAX);
        v.sort_unstable();
        v.dedup();
        v
    }

    /// Plain band widths / form-factor line counts (`prepare_sfb_pe` domain).
    fn line_counts() -> Vec<i32> {
        let mut v: Vec<i32> = (1..=192).collect();
        v.extend([256, 320, 384, 512, 576, 640, 768, 896, 1024]);
        v
    }

    /// `ld_f` vs the Q31 `fLog2` Taylor law, in Q31 LSBs of Ld.
    ///
    /// The float lane is the *exact* law, so the measured gap is the Q31 law's
    /// own approximation error plus its Q31 output rounding — not a defect in
    /// either. Pinned rather than described (P2.0 §7 rule 3): drift outside the
    /// band means one of the two laws changed and needs an explicit update.
    #[test]
    fn ld_f_matches_q31_flog2_on_q31_fractions() {
        let mut worst: i64 = 0;
        let mut worst_at = 0i32;
        let mut checked = 0usize;
        for x in q31_fractions() {
            let q31 = calc_ld_data(x);
            let f = q31_of_ld_f(ld_f(x as f64 / 2_147_483_648.0));
            let d = (f as i64 - q31 as i64).abs();
            checked += 1;
            if d > worst {
                worst = d;
                worst_at = x;
            }
        }
        println!(
            "ld_f vs calc_ld_data: worst |Δ| = {worst} Q31 LSB at x={worst_at} ({checked} pts)"
        );
        assert!(checked > 3000, "population too small: {checked}");
        assert!(
            worst <= 4096,
            "ld_f outside the declared envelope: {worst} LSB at x={worst_at}"
        );
    }

    /// `inv_ld_f` vs the Q31 `CalcInvLdData` table interpolation on the
    /// **plain line-count** domain, which is where PE consumes it
    /// (`prepare_sfb_pe`'s `nLines` estimate).
    ///
    /// **Measured finding.** The Q31 law is a 5-bit-segment table interpolation
    /// and is *coarse at small counts*: it returns 2 for 3 lines (50 % error).
    /// The float lane is the exact `2^(64·ld)`. The two envelopes are therefore
    /// pinned separately, so the small-count region is declared rather than
    /// averaged away — P2.5a-3 must expect movement there.
    #[test]
    fn inv_ld_f_declares_its_agreement_with_q31_calc_inv_ld_data() {
        let (mut worst_small, mut at_small) = (0.0f64, 0i32);
        let (mut worst_large, mut at_large) = (0.0f64, 0i32);
        let (mut n_small, mut n_large) = (0usize, 0usize);
        for n in line_counts() {
            let q = q31_of_ld_f(ld_f(n as f64));
            let want = calc_inv_ld_data(q) as f64;
            let got = inv_ld_f(ld_f_of_q31(q));
            if !(want > 0.0) || want >= INV_LD_MAXVAL_F {
                continue;
            }
            let rel = ((got - want) / want).abs();
            if n < 16 {
                n_small += 1;
                if rel > worst_small {
                    worst_small = rel;
                    at_small = n;
                }
            } else {
                n_large += 1;
                if rel > worst_large {
                    worst_large = rel;
                    at_large = n;
                }
            }
        }
        println!(
            "inv_ld_f agreement: n<16 worst rel = {worst_small:.3e} at n={at_small} \
             ({n_small} pts); n>=16 worst rel = {worst_large:.3e} at n={at_large} ({n_large} pts)"
        );
        assert!(n_small >= 14 && n_large >= 180, "population too small");
        // Small counts: the Q31 table is coarse (2 for 3). Declared, not averaged.
        assert!(
            worst_small <= 0.5 + 1e-9,
            "small-count envelope widened: {worst_small:.3e} at n={at_small}"
        );
        // Large counts: the table converges to the 4-bit segment quantum
        // (measured 6.25e-2 = 1/16 at n=17).
        assert!(
            worst_large <= 0.07,
            "large-count envelope widened: {worst_large:.3e} at n={at_large}"
        );
    }

    /// The float lane keeps the C `NEG_LIM` floor (which also states "no data"
    /// as zero linear energy) and drops the two Q31 representability artifacts.
    #[test]
    fn inv_ld_f_keeps_the_floor_and_drops_the_q31_artifacts() {
        assert_eq!(inv_ld_f(INV_LD_NEG_LIM), 0.0);
        assert_eq!(inv_ld_f(INV_LD_NEG_LIM - 1e-9), 0.0);
        assert_eq!(inv_ld_f(-1.0e9), 0.0);
        assert_eq!(inv_ld_f(LD_SENTINEL_F), 0.0);
        // Ld `0.0` is the value `1.0`, not C's MAXVAL "no data" sentinel.
        assert_eq!(inv_ld_f(0.0), 1.0);
        // No POS_LIM saturation: `2^31` stays representable.
        assert!((inv_ld_f(INV_LD_POS_LIM) - 2f64.powi(31)).abs() < 1.0);
        assert!(inv_ld_f(f64::NAN).is_nan());
        for ld in [-0.4f64, -0.25, -0.0625, 0.0625, 0.25, 0.4] {
            let want = (64.0 * ld).exp2();
            let got = inv_ld_f(ld);
            assert!(
                ((got - want) / want).abs() < 1e-12,
                "inv_ld_f({ld}) = {got}, want {want}"
            );
        }
    }

    /// `ld_f` then `inv_ld_f` is the identity on the linear domain, which is the
    /// property that lets the float stages drop the Ld round trip entirely.
    #[test]
    fn ld_f_then_inv_ld_f_is_the_identity() {
        for x in [1.0e-6f64, 0.001, 0.5, 1.0, 3.25, 64.0, 1024.0, 1.0e6] {
            let back = inv_ld_f(ld_f(x));
            assert!(
                ((back - x) / x).abs() < 1e-12,
                "round trip of {x} gave {back}"
            );
        }
    }

    /// Non-positive input keeps the documented `-1.0` sentinel.
    #[test]
    fn ld_f_is_total_on_non_positive_input() {
        for x in [0.0f64, -0.0, -1.0, -1.0e9] {
            assert_eq!(ld_f(x), LD_SENTINEL_F);
        }
        assert_eq!(ld_f(f64::NEG_INFINITY), LD_SENTINEL_F);
        assert_eq!(ld_f(f64::NAN), LD_SENTINEL_F);
    }

    /// The Q31 conversions round-trip exactly, so both lanes state one number.
    #[test]
    fn q31_conversions_are_exact_round_trips() {
        for &q in &[
            0i32,
            1,
            -1,
            0x3E00_0000,
            -0x4200_0000,
            0x0C00_0000,
            0x0600_0000,
            i32::MAX,
            i32::MIN,
        ] {
            assert_eq!(q31_of_ld_f(ld_f_of_q31(q)), q, "q31 round trip of {q}");
        }
    }
}
