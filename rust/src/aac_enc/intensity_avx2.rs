//! Ferrite: part of a Third-Party Modified Version of the Fraunhofer FDK AAC
//! Codec Library for Android. Modifications and Rust implementation copyright
//! © 2025–2026 Jeroen Steenvoorde. Modification notice date: 2026-10-26.
//! Package: ferrite-aac (package license FDK-AAC); see rust/NOTICE for the full license text.
//! x86-64 AVX2 acceleration for the intensity-stereo per-band correlation
//! kernels in [`super::intensity`].
//!
//! Eight-lines-at-a-time vectorization of `calcSfbMaxScale`'s magnitude
//! scan and of the two accumulation passes of `sfb_correlation`. The
//! scalar loops in [`super::intensity`] remain the reference and the
//! fallback for tails, non-x86-64 targets, and x86-64 without AVX2.
//!
//! All arithmetic is Q31 integer: wrapping adds are associative modulo
//! 2^32, so vector-lane summation order is exact; `fmult_div2` is the
//! plain `>>32` high half of the 64-bit product, reconstructed from the
//! even/odd `mul_epi32` halves exactly as in `quant_avx2` (logical
//! shifts keep the correct low word; the fill bits fall outside it);
//! the magnitude maximum is an order-free signed max whose `i32::MIN`
//! lane behavior (`pcmpeqd`-style abs keeps `INT_MIN` negative, so it
//! never wins over the zero-initialized accumulator) matches the scalar
//! `wrapping_abs` scan exactly.
//!
//! Dispatch lives in [`super::intensity`]: x86-64 with AVX2 uses this
//! module after `is_x86_feature_detected!("avx2")`; the entry points
//! carry `#[target_feature(enable = "avx2")]` and `#[inline(never)]` so
//! AVX2 instructions can never be inlined into baseline code that runs
//! before the runtime feature check.

#[cfg(target_arch = "x86_64")]
use super::q31::{fmult_div2, shift_int};
#[cfg(target_arch = "x86_64")]
use core::arch::x86_64::*;

/// Eight lanes of scalar `fmult_div2(a, b) = (a*b)>>32` narrowed to `i32`
/// (plain high half; see module docs and `quant_avx2::fixmuldiv2_ds8`).
///
/// # Safety
/// Requires AVX2. Pure register arithmetic; no memory access.
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
unsafe fn fmult_div2_8(a: __m256i, b: __m256i) -> __m256i {
    let even = _mm256_mul_epi32(a, b);
    let a_odd = _mm256_srli_epi64::<32>(a);
    let b_odd = _mm256_srli_epi64::<32>(b);
    let odd = _mm256_mul_epi32(a_odd, b_odd);
    let even_s = _mm256_srli_epi64::<32>(even);
    let odd_s = _mm256_srli_epi64::<32>(odd);
    let odd_hi = _mm256_slli_epi64::<32>(odd_s);
    _mm256_blend_epi32::<0xAA>(even_s, odd_hi)
}

/// Wrapping horizontal sum of eight `i32` lanes (associative mod `2^32`).
///
/// # Safety
/// Requires AVX2. SSE2-level shuffles only; no memory access.
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
unsafe fn hsum_wrapping(v: __m256i) -> i32 {
    let lo = _mm256_castsi256_si128(v);
    let hi = _mm256_extracti128_si256::<1>(v);
    let s = _mm_add_epi32(lo, hi);
    let s = _mm_add_epi32(s, _mm_shuffle_epi32::<0x4E>(s));
    let a = _mm_cvtsi128_si32(s);
    let b = _mm_cvtsi128_si32(_mm_shuffle_epi32::<0x55>(s));
    a.wrapping_add(b)
}

/// Signed horizontal maximum of eight `i32` lanes.
///
/// # Safety
/// Requires AVX2. SSE2-level shuffles only; no memory access.
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
unsafe fn hmax_s32(v: __m256i) -> i32 {
    let lo = _mm256_castsi256_si128(v);
    let hi = _mm256_extracti128_si256::<1>(v);
    let s = _mm_max_epi32(lo, hi);
    let s = _mm_max_epi32(s, _mm_shuffle_epi32::<0x4E>(s));
    let a = _mm_cvtsi128_si32(s);
    let b = _mm_cvtsi128_si32(_mm_shuffle_epi32::<0x55>(s));
    a.max(b)
}

/// Maximum of `wrapping_abs` over `spec` (the scan inside
/// `calcSfbMaxScale`), returned unconverted (callers apply the
/// zero/max-to-scale rule). Always `>= 0`.
///
/// # Safety
/// Requires AVX2. `spec` is a valid slice; reads exactly its elements
/// (full 8-lane groups plus a scalar tail).
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
#[inline(never)]
pub(crate) unsafe fn max_abs_avx2(spec: &[i32]) -> i32 {
    let mut m = _mm256_setzero_si256();
    let (groups, tail) = spec.as_chunks::<8>();
    for g in groups {
        let v = _mm256_loadu_si256(g.as_ptr() as *const __m256i);
        m = _mm256_max_epi32(m, _mm256_abs_epi32(v));
    }
    let mut peak = hmax_s32(m);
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
/// Requires AVX2. `spec_l` and `spec_r` must have equal length
/// (asserted in debug); the slices guarantee pointer validity. Reads
/// exactly the paired elements; the tail uses the scalar primitives.
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
#[inline(never)]
pub(crate) unsafe fn correlation_means_avx2(
    spec_l: &[i32],
    spec_r: &[i32],
    s: i32,
    inv_n: i32,
) -> (i32, i32) {
    debug_assert_eq!(spec_l.len(), spec_r.len());
    debug_assert!((0..=30).contains(&s));
    let sh = _mm256_set1_epi32(s);
    let inv = _mm256_set1_epi32(inv_n);
    let mut ml = _mm256_setzero_si256();
    let mut mr = _mm256_setzero_si256();
    let (groups_l, tail_l) = spec_l.as_chunks::<8>();
    let (groups_r, tail_r) = spec_r.as_chunks::<8>();
    for (gl, gr) in groups_l.iter().zip(groups_r.iter()) {
        let l = _mm256_sllv_epi32(_mm256_loadu_si256(gl.as_ptr() as *const __m256i), sh);
        let r = _mm256_sllv_epi32(_mm256_loadu_si256(gr.as_ptr() as *const __m256i), sh);
        ml = _mm256_add_epi32(ml, fmult_div2_8(l, inv));
        mr = _mm256_add_epi32(mr, fmult_div2_8(r, inv));
    }
    let mut ml_s = hsum_wrapping(ml);
    let mut mr_s = hsum_wrapping(mr);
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
/// [`correlation_means_avx2`]).
///
/// # Safety
/// Requires AVX2. `spec_l` and `spec_r` must have equal length
/// (asserted in debug); the slices guarantee pointer validity. Reads
/// exactly the paired elements; the tail uses the scalar primitives.
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
#[inline(never)]
pub(crate) unsafe fn correlation_cross_avx2(
    spec_l: &[i32],
    spec_r: &[i32],
    s: i32,
    inv_n: i32,
    ml: i32,
    mr: i32,
) -> (i32, i32, i32) {
    debug_assert_eq!(spec_l.len(), spec_r.len());
    debug_assert!((0..=30).contains(&s));
    let sh = _mm256_set1_epi32(s);
    let inv = _mm256_set1_epi32(inv_n);
    let ml_v = _mm256_set1_epi32(ml);
    let mr_v = _mm256_set1_epi32(mr);
    let mut prod = _mm256_setzero_si256();
    let mut sq_l = _mm256_setzero_si256();
    let mut sq_r = _mm256_setzero_si256();
    let (groups_l, tail_l) = spec_l.as_chunks::<8>();
    let (groups_r, tail_r) = spec_r.as_chunks::<8>();
    for (gl, gr) in groups_l.iter().zip(groups_r.iter()) {
        let l = _mm256_sllv_epi32(_mm256_loadu_si256(gl.as_ptr() as *const __m256i), sh);
        let r = _mm256_sllv_epi32(_mm256_loadu_si256(gr.as_ptr() as *const __m256i), sh);
        let tmp_l = _mm256_sub_epi32(fmult_div2_8(l, inv), ml_v);
        let tmp_r = _mm256_sub_epi32(fmult_div2_8(r, inv), mr_v);
        prod = _mm256_add_epi32(prod, fmult_div2_8(tmp_l, tmp_r));
        sq_l = _mm256_add_epi32(sq_l, fmult_div2_8(tmp_l, tmp_l));
        sq_r = _mm256_add_epi32(sq_r, fmult_div2_8(tmp_r, tmp_r));
    }
    let mut prod_s = hsum_wrapping(prod);
    let mut sq_l_s = hsum_wrapping(sq_l);
    let mut sq_r_s = hsum_wrapping(sq_r);
    for (&l, &r) in tail_l.iter().zip(tail_r.iter()) {
        let tmp_l = fmult_div2(shift_int(l, s), inv_n).wrapping_sub(ml);
        let tmp_r = fmult_div2(shift_int(r, s), inv_n).wrapping_sub(mr);
        prod_s = prod_s.wrapping_add(fmult_div2(tmp_l, tmp_r));
        sq_l_s = sq_l_s.wrapping_add(fmult_div2(tmp_l, tmp_l));
        sq_r_s = sq_r_s.wrapping_add(fmult_div2(tmp_r, tmp_r));
    }
    (prod_s, sq_l_s, sq_r_s)
}

#[cfg(all(test, target_arch = "x86_64"))]
mod tests {
    use super::super::intensity::calc_sfb_max_scale;
    use super::*;

    fn avx2_available() -> bool {
        std::arch::is_x86_feature_detected!("avx2")
    }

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

    /// The AVX2 magnitude scan must reproduce `calc_sfb_max_scale`
    /// exactly, including the all-zero and `INT_MIN`-only bands.
    #[test]
    fn avx2_max_abs_matches_scalar() {
        if !avx2_available() {
            eprintln!("AVX2_TEST avx2_max_abs_matches_scalar: SKIP (no AVX2)");
            return;
        }
        let mut rng = Rng(0xA17E_2026_0001);
        let mut checked = 0usize;
        for n in [0usize, 1, 2, 3, 4, 5, 7, 8, 9, 16, 31, 64, 129] {
            for _ in 0..40 {
                let spec: Vec<i32> = (0..n).map(|_| rng.next_i32()).collect();
                let mut want_peak = 0i32;
                for &v in &spec {
                    want_peak = want_peak.max(v.wrapping_abs());
                }
                let got_peak = unsafe { max_abs_avx2(&spec) };
                assert_eq!(got_peak, want_peak, "max_abs n={n}");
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
            vec![i32::MIN; 8],
            vec![i32::MIN, 0, -1, 1],
            vec![0; 16],
            vec![i32::MAX; 9],
        ] {
            let mut want_peak = 0i32;
            for &v in &spec {
                want_peak = want_peak.max(v.wrapping_abs());
            }
            assert_eq!(unsafe { max_abs_avx2(&spec) }, want_peak, "edge {spec:?}");
            checked += 1;
        }
        println!("AVX2_TEST avx2_max_abs_matches_scalar: checked={checked}");
        assert!(checked > 400);
    }

    /// Both AVX2 correlation kernels must agree with scalar reference
    /// transcriptions of their passes on random bands of every width
    /// residue and shifts across the whole `0..=30` range.
    #[test]
    fn avx2_correlation_kernels_match_scalar_tails() {
        if !avx2_available() {
            eprintln!("AVX2_TEST avx2_correlation_kernels_match_scalar_tails: SKIP (no AVX2)");
            return;
        }
        use crate::aac_enc::q31::{fmult_div2, shift_int};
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
                for &s in &[0i32, 1, 7, 17, 30] {
                    let inv_n = 0x1234_5678i32;
                    // Scalar reference for both passes.
                    let (mut ml_w, mut mr_w) = (0i32, 0i32);
                    for j in 0..n {
                        ml_w = ml_w.wrapping_add(fmult_div2(shift_int(spec_l[j], s), inv_n));
                        mr_w = mr_w.wrapping_add(fmult_div2(shift_int(spec_r[j], s), inv_n));
                    }
                    let (ml_g, mr_g) =
                        unsafe { correlation_means_avx2(&spec_l, &spec_r, s, inv_n) };
                    assert_eq!((ml_g, mr_g), (ml_w, mr_w), "means n={n} s={s}");
                    let ml2 = fmult_div2(ml_g, inv_n);
                    let mr2 = fmult_div2(mr_g, inv_n);
                    let (mut prod_w, mut sq_l_w, mut sq_r_w) = (0i32, 0i32, 0i32);
                    for j in 0..n {
                        let tmp_l = fmult_div2(shift_int(spec_l[j], s), inv_n).wrapping_sub(ml2);
                        let tmp_r = fmult_div2(shift_int(spec_r[j], s), inv_n).wrapping_sub(mr2);
                        prod_w = prod_w.wrapping_add(fmult_div2(tmp_l, tmp_r));
                        sq_l_w = sq_l_w.wrapping_add(fmult_div2(tmp_l, tmp_l));
                        sq_r_w = sq_r_w.wrapping_add(fmult_div2(tmp_r, tmp_r));
                    }
                    let got =
                        unsafe { correlation_cross_avx2(&spec_l, &spec_r, s, inv_n, ml2, mr2) };
                    assert_eq!(got, (prod_w, sq_l_w, sq_r_w), "cross n={n} s={s}");
                }
                checked += 1;
            }
        }
        println!("AVX2_TEST avx2_correlation_kernels_match_scalar_tails: checked={checked}");
        assert!(checked > 500);
    }
}
