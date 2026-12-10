//! Ferrite: part of a Third-Party Modified Version of the Fraunhofer FDK AAC
//! Codec Library for Android. Modifications and Rust implementation copyright
//! © 2025–2026 Jeroen Steenvoorde. Modification notice date: 2026-10-26.
//! Package: ferrite-aac (package license FDK-AAC); see rust/NOTICE for the full license text.
//! ARM NEON (AArch64) acceleration for the intensity-stereo per-band
//! correlation kernels in [`super::intensity`].
//!
//! Four-lines-at-a-time vectorization of `calcSfbMaxScale`'s magnitude
//! scan and of the two accumulation passes of `sfb_correlation`. The
//! scalar loops in [`super::intensity`] remain the reference and the
//! fallback for tails and non-AArch64 targets.
//!
//! All arithmetic is Q31 integer: wrapping adds are associative modulo
//! 2^32, so vector-lane summation order is exact; `fmult_div2` is the
//! plain `>>32` high half of the 64-bit product (widening multiplies,
//! no saturation — the same re-derivation as the quantizer kernels);
//! the magnitude maximum is an order-free signed max whose `i32::MIN`
//! lane behavior (`vabsq` keeps `INT_MIN` negative, so it never wins
//! over the zero-initialized accumulator) matches the scalar
//! `wrapping_abs` scan exactly.

#[cfg(target_arch = "aarch64")]
use super::q31::{fmult_div2, shift_int};
#[cfg(target_arch = "aarch64")]
use core::arch::aarch64::*;

/// Eight lanes of scalar `fmult_div2(a, b) = (a*b)>>32` narrowed to `i32`
/// (plain high half; see module docs).
///
/// # Safety
/// Requires AArch64 NEON. Pure register arithmetic; no memory access.
#[cfg(target_arch = "aarch64")]
#[inline(always)]
unsafe fn fmult_div2_4(a: int32x4_t, b: int32x4_t) -> int32x4_t {
    let lo = vmull_s32(vget_low_s32(a), vget_low_s32(b));
    let hi = vmull_high_s32(a, b);
    let lo_s = vshrq_n_s64::<32>(lo);
    let hi_s = vshrq_n_s64::<32>(hi);
    vcombine_s32(vmovn_s64(lo_s), vmovn_s64(hi_s))
}

/// Maximum of `wrapping_abs` over `spec` (the scan inside
/// `calcSfbMaxScale`), returned unconverted (callers apply the
/// zero/max-to-scale rule). Always `>= 0`.
///
/// # Safety
/// Requires AArch64 NEON. `spec` is a valid slice; reads exactly its
/// elements (full 4-lane groups plus a scalar tail).
#[cfg(target_arch = "aarch64")]
pub(crate) unsafe fn max_abs_neon(spec: &[i32]) -> i32 {
    let mut m = vdupq_n_s32(0);
    let (groups, tail) = spec.as_chunks::<4>();
    for g in groups {
        let v = vld1q_s32(g.as_ptr());
        m = vmaxq_s32(m, vabsq_s32(v));
    }
    let mut peak = vmaxvq_s32(m);
    for &v in tail {
        peak = peak.max(v.wrapping_abs());
    }
    peak
}

/// First `sfb_correlation` pass: wrapping sums of
/// `fmult_div2(shift_int(x, s), inv_n)` over both channels. `s` must be
/// in `0..=30` (the `calc_sfb_max_scale` range), so the vector shift is
/// the scalar wrapping left shift lane-for-lane.
///
/// # Safety
/// Requires AArch64 NEON. `spec_l` and `spec_r` must have equal length
/// (asserted in debug); the slices guarantee pointer validity. Reads
/// exactly the paired elements; the tail uses the scalar primitives.
#[cfg(target_arch = "aarch64")]
pub(crate) unsafe fn correlation_means_neon(
    spec_l: &[i32],
    spec_r: &[i32],
    s: i32,
    inv_n: i32,
) -> (i32, i32) {
    debug_assert_eq!(spec_l.len(), spec_r.len());
    debug_assert!((0..=30).contains(&s));
    let sh = vdupq_n_s32(s);
    let inv = vdupq_n_s32(inv_n);
    let mut ml = vdupq_n_s32(0);
    let mut mr = vdupq_n_s32(0);
    let (groups_l, tail_l) = spec_l.as_chunks::<4>();
    let (groups_r, tail_r) = spec_r.as_chunks::<4>();
    for (gl, gr) in groups_l.iter().zip(groups_r.iter()) {
        let l = vshlq_s32(vld1q_s32(gl.as_ptr()), sh);
        let r = vshlq_s32(vld1q_s32(gr.as_ptr()), sh);
        ml = vaddq_s32(ml, fmult_div2_4(l, inv));
        mr = vaddq_s32(mr, fmult_div2_4(r, inv));
    }
    let mut ml_s = vaddvq_s32(ml);
    let mut mr_s = vaddvq_s32(mr);
    for (&l, &r) in tail_l.iter().zip(tail_r.iter()) {
        ml_s = ml_s.wrapping_add(fmult_div2(shift_int(l, s), inv_n));
        mr_s = mr_s.wrapping_add(fmult_div2(shift_int(r, s), inv_n));
    }
    (ml_s, mr_s)
}

/// Second `sfb_correlation` pass: with `tmp_x = fmult_div2(shift_int(x, s),
/// inv_n) - m_x` per line, the wrapping sums of
/// `fmult_div2(tmp_l, tmp_r)`, `fmult_div2(tmp_l, tmp_l)` and
/// `fmult_div2(tmp_r, tmp_r)`. `s` must be in `0..=30` (see
/// [`correlation_means_neon`]).
///
/// # Safety
/// Requires AArch64 NEON. `spec_l` and `spec_r` must have equal length
/// (asserted in debug); the slices guarantee pointer validity. Reads
/// exactly the paired elements; the tail uses the scalar primitives.
#[cfg(target_arch = "aarch64")]
pub(crate) unsafe fn correlation_cross_neon(
    spec_l: &[i32],
    spec_r: &[i32],
    s: i32,
    inv_n: i32,
    ml: i32,
    mr: i32,
) -> (i32, i32, i32) {
    debug_assert_eq!(spec_l.len(), spec_r.len());
    debug_assert!((0..=30).contains(&s));
    let sh = vdupq_n_s32(s);
    let inv = vdupq_n_s32(inv_n);
    let ml_v = vdupq_n_s32(ml);
    let mr_v = vdupq_n_s32(mr);
    let mut prod = vdupq_n_s32(0);
    let mut sq_l = vdupq_n_s32(0);
    let mut sq_r = vdupq_n_s32(0);
    let (groups_l, tail_l) = spec_l.as_chunks::<4>();
    let (groups_r, tail_r) = spec_r.as_chunks::<4>();
    for (gl, gr) in groups_l.iter().zip(groups_r.iter()) {
        let l = vshlq_s32(vld1q_s32(gl.as_ptr()), sh);
        let r = vshlq_s32(vld1q_s32(gr.as_ptr()), sh);
        let tmp_l = vsubq_s32(fmult_div2_4(l, inv), ml_v);
        let tmp_r = vsubq_s32(fmult_div2_4(r, inv), mr_v);
        prod = vaddq_s32(prod, fmult_div2_4(tmp_l, tmp_r));
        sq_l = vaddq_s32(sq_l, fmult_div2_4(tmp_l, tmp_l));
        sq_r = vaddq_s32(sq_r, fmult_div2_4(tmp_r, tmp_r));
    }
    let mut prod_s = vaddvq_s32(prod);
    let mut sq_l_s = vaddvq_s32(sq_l);
    let mut sq_r_s = vaddvq_s32(sq_r);
    for (&l, &r) in tail_l.iter().zip(tail_r.iter()) {
        let tmp_l = fmult_div2(shift_int(l, s), inv_n).wrapping_sub(ml);
        let tmp_r = fmult_div2(shift_int(r, s), inv_n).wrapping_sub(mr);
        prod_s = prod_s.wrapping_add(fmult_div2(tmp_l, tmp_r));
        sq_l_s = sq_l_s.wrapping_add(fmult_div2(tmp_l, tmp_l));
        sq_r_s = sq_r_s.wrapping_add(fmult_div2(tmp_r, tmp_r));
    }
    (prod_s, sq_l_s, sq_r_s)
}

#[cfg(all(test, target_arch = "aarch64"))]
mod tests {
    use super::super::intensity::{calc_sfb_max_scale, sfb_correlation};
    use super::*;

    struct Rng(u64);
    impl Rng {
        fn next_u32(&mut self) -> u32 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 >> 32) as u32
        }
        fn next_i32(&mut self) -> i32 {
            self.next_u32() as i32
        }
    }

    /// The NEON magnitude scan must reproduce `calc_sfb_max_scale`
    /// exactly, including the all-zero and `INT_MIN`-only bands.
    #[test]
    fn neon_max_abs_matches_scalar() {
        let mut rng = Rng(0xA17E_2026_0001);
        let mut checked = 0usize;
        for n in [0usize, 1, 2, 3, 4, 5, 7, 8, 9, 16, 31, 64, 129] {
            for _ in 0..40 {
                let spec: Vec<i32> = (0..n).map(|_| rng.next_i32()).collect();
                let mut want_peak = 0i32;
                for &v in &spec {
                    want_peak = want_peak.max(v.wrapping_abs());
                }
                let got_peak = unsafe { max_abs_neon(&spec) };
                assert_eq!(got_peak, want_peak, "max_abs n={n}");
                // Full-rule agreement through the production dispatch.
                let want_scale = if want_peak == 0 {
                    30
                } else {
                    (want_peak as u32).leading_zeros() as i32 - 1
                };
                assert_eq!(calc_sfb_max_scale(&spec, 0, n), want_scale, "scale n={n}");
                checked += 1;
            }
        }
        for spec in [
            vec![i32::MIN; 4],
            vec![i32::MIN, 0, -1, 1],
            vec![0; 8],
            vec![i32::MAX; 5],
        ] {
            let mut want_peak = 0i32;
            for &v in &spec {
                want_peak = want_peak.max(v.wrapping_abs());
            }
            assert_eq!(unsafe { max_abs_neon(&spec) }, want_peak, "edge {spec:?}");
            checked += 1;
        }
        println!("NEON_TEST neon_max_abs_matches_scalar: checked={checked}");
        assert!(checked > 400);
    }

    /// The full production `sfb_correlation` (which dispatches to these
    /// kernels on this target) must agree with a scalar reference
    /// transcription of the two passes on random bands of every width
    /// residue, including shifts across the whole `0..=30` range.
    #[test]
    fn neon_correlation_matches_scalar_reference() {
        fn reference(spec_l: &[i32], spec_r: &[i32], start: usize, end: usize) -> i32 {
            use crate::aac_enc::q31::{count_leading_zeros, fmult, shift_int as sh};
            use crate::aac_enc::q31::{fdiv_norm_e, fmult_div2, sqrt_fixp};
            let width = end.saturating_sub(start);
            if width == 0 {
                return 0;
            }
            let inv_n = crate::aac_enc::intensity::inv_int(width >> 1);
            if inv_n <= 0 {
                return 0;
            }
            let s_l = calc_sfb_max_scale(spec_l, start, end);
            let s_r = calc_sfb_max_scale(spec_r, start, end);
            let s = s_l.min(s_r);
            let mut ml = 0i32;
            let mut mr = 0i32;
            for j in start..end {
                ml = ml.wrapping_add(fmult_div2(sh(spec_l[j], s), inv_n));
                mr = mr.wrapping_add(fmult_div2(sh(spec_r[j], s), inv_n));
            }
            ml = fmult_div2(ml, inv_n);
            mr = fmult_div2(mr, inv_n);
            let (mut prod_lr, mut square_l, mut square_r) = (0i32, 0i32, 0i32);
            for j in start..end {
                let tmp_l = fmult_div2(sh(spec_l[j], s), inv_n).wrapping_sub(ml);
                let tmp_r = fmult_div2(sh(spec_r[j], s), inv_n).wrapping_sub(mr);
                prod_lr = prod_lr.wrapping_add(fmult_div2(tmp_l, tmp_r));
                square_l = square_l.wrapping_add(fmult_div2(tmp_l, tmp_l));
                square_r = square_r.wrapping_add(fmult_div2(tmp_r, tmp_r));
            }
            prod_lr = prod_lr.wrapping_shl(1);
            square_l = square_l.wrapping_shl(1);
            square_r = square_r.wrapping_shl(1);
            if square_l <= 0 || square_r <= 0 {
                return 0;
            }
            let mut s_l = (count_leading_zeros(square_l) - 1).max(0);
            let mut s_r = (count_leading_zeros(square_r) - 1).max(0);
            let s2 = ((s_l + s_r) >> 1) << 1;
            s_l = s_l.min(s2);
            s_r = s2 - s_l;
            let mut tmp = fmult(sh(square_l, s_l), sh(square_r, s_r));
            if tmp <= 0 {
                return 0;
            }
            tmp = sqrt_fixp(tmp);
            if tmp <= 0 {
                return 0;
            }
            let (mut corr, mut corr_sf) = if prod_lr < 0 {
                let (m, e) = fdiv_norm_e(prod_lr.wrapping_neg(), tmp);
                (m.wrapping_neg(), e)
            } else {
                fdiv_norm_e(prod_lr, tmp)
            };
            corr_sf = (corr_sf + ((s_l + s_r) >> 1)).clamp(-31, 31);
            // Production `q31_abs` is the wrapping `fix_abs`.
            let corr_abs = if corr < 0 { corr.wrapping_neg() } else { corr };
            if corr_sf < 0 {
                corr >>= -corr_sf;
            } else if corr_abs > (i32::MAX >> corr_sf) {
                corr = if corr < 0 { -i32::MAX } else { i32::MAX };
            } else {
                corr = corr.wrapping_shl(corr_sf as u32);
            }
            corr
        }
        let mut rng = Rng(0xC0FF_EE20_2600_0002);
        let mut checked = 0usize;
        for n in [0usize, 1, 2, 3, 4, 5, 6, 7, 8, 9, 15, 16, 17, 33, 64, 100] {
            for _ in 0..60 {
                let spec_l: Vec<i32> = (0..n)
                    .map(|_| rng.next_i32() >> (rng.next_u32() % 13))
                    .collect();
                let spec_r: Vec<i32> = (0..n)
                    .map(|_| rng.next_i32() >> (rng.next_u32() % 13))
                    .collect();
                let got = sfb_correlation(&spec_l, &spec_r, 0, n);
                let want = reference(&spec_l, &spec_r, 0, n);
                assert_eq!(got, want, "correlation n={n}");
                checked += 1;
            }
        }
        // Silent and single-line bands take the early returns.
        assert_eq!(sfb_correlation(&[0; 8], &[0; 8], 0, 8), 0);
        assert_eq!(sfb_correlation(&[5], &[-5], 0, 1), 0);
        println!("NEON_TEST neon_correlation_matches_scalar_reference: checked={checked}");
        assert!(checked > 500);
    }
}
