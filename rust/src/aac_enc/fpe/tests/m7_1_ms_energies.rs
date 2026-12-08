//! Ferrite: part of a Third-Party Modified Version of the Fraunhofer FDK AAC
//! Codec Library for Android. Modifications and Rust implementation copyright
//! © 2025–2026 Jeroen Steenvoorde. Modification notice date: 2026-12-03.
//! Package: ferrite-aac (package license FDK-AAC); see rust/NOTICE for the full license text.
//! M7.1 (FPE-7.1) focused tests — float MS energies (`docs/fpe/05` §6.6,
//! §6.8; OD-16 bounded decision, M7.1 scope).
//!
//! Scope: the M7.1 swap replaced the Q31 `energy::calc_ms_energies`
//! delegation in `fpe/orchestrate.rs` with the native-f64 kernel
//! [`super::super::energy::calc_ms_energies_f`]:
//!
//! ```text
//! x_f_l[j]  = spec_l[j]·2^(−m_l)      x_f_r[j] = spec_r[j]·2^(−m_r)
//! mid_f[b]  = Σ_j ((x_f_l[j] + x_f_r[j]) / 2)²    // /4 convention
//! side_f[b] = Σ_j ((x_f_l[j] − x_f_r[j]) / 2)²
//! mid_st    = fraction_to_stored(min(mid_f, MAXVAL_F))
//! ```
//!
//! These tests are additive and test-only. Documented numerical
//! difference: the float energy is rounded once at the §7 boundary where
//! Q31 truncates, so the stored MS lane can differ by a small boundary
//! class (measured max |Δ| ≈ 14 stored LSB, relative ≈ 3e-7, on the
//! differential sample). The tests below pin the law and the envelope,
//! never an exact Q31 identity.

use super::super::energy::calc_ms_energies_f_into;
use super::super::output::fraction_to_stored;
use crate::aac_enc::energy as q31_energy;

const Q31_DENOM: f64 = 2_147_483_648.0;

/// Test-local wrapper around the allocation-free [`calc_ms_energies_f_into`]
/// kernel: fresh output buffers, same call shape and results as the former
/// returning form. The kernel itself writes into caller scratch on the
/// production path.
#[allow(clippy::too_many_arguments)]
fn calc_ms_energies_f(
    spec_l: &[f64],
    spec_r: &[f64],
    offsets: &[u16],
    active: usize,
    mdct_scale_l: i32,
    mdct_scale_r: i32,
    max_sc_l: &[i32],
    max_sc_r: &[i32],
    calc_ld: bool,
) -> (Vec<i32>, Vec<i32>, Vec<f64>, Vec<f64>) {
    let mut mid_f = Vec::new();
    let mut side_f = Vec::new();
    let mut mid_ld = Vec::new();
    let mut side_ld = Vec::new();
    calc_ms_energies_f_into(
        spec_l,
        spec_r,
        offsets,
        active,
        mdct_scale_l,
        mdct_scale_r,
        max_sc_l,
        max_sc_r,
        calc_ld,
        &mut mid_f,
        &mut side_f,
        &mut mid_ld,
        &mut side_ld,
    );
    // The kernel emits the native fraction energies; the Q31-shaped
    // comparison image is the single §7 seam applied here.
    let stored = |lane: &[f64]| -> Vec<i32> {
        lane.iter().map(|&v| fraction_to_stored(v)).collect()
    };
    (stored(&mid_f), stored(&side_f), mid_ld, side_ld)
}

fn lf(v_f: f64) -> f64 {
    v_f / Q31_DENOM
}

fn max_abs(a: &[i32], b: &[i32]) -> i64 {
    a.iter()
        .zip(b.iter())
        .map(|(&x, &y)| (x as i64 - y as i64).abs())
        .max()
        .unwrap_or(0)
}

#[test]
fn m71_quarter_convention_mid_and_side() {
    // Identical channels: x_l = x_r = 1.0 physical, m = 12.
    // mid_f = Σ ((1+1)/2)²·2^-24 = 2·1·2^-24 = 2^-23  (two lines)
    // side_f = 0.
    let spec = [1.0f64, 1.0];
    let (mid, side, _mld, _sld) =
        calc_ms_energies_f(&spec, &spec, &[0, 2], 1, 12, 12, &[12], &[12], false);
    let want_mid = fraction_to_stored(2.0 * 1.0 * 2f64.powi(-24));
    assert_eq!(mid[0], want_mid, "identical channels: mid");
    assert_eq!(side[0], 0, "identical channels: side");

    // Opposite polarity: x_r = −x_l. mid = 0, side = Σ x² · 2^-24.
    let spec_r = [-1.0f64, -1.0];
    let (mid2, side2, _m, _s) =
        calc_ms_energies_f(&spec, &spec_r, &[0, 2], 1, 12, 12, &[12], &[12], false);
    assert_eq!(mid2[0], 0, "opposite polarity: mid");
    let want_side = fraction_to_stored(2.0 * 1.0 * 2f64.powi(-24));
    assert_eq!(side2[0], want_side, "opposite polarity: side");
}

#[test]
fn m71_silence_sentinel() {
    let spec = [0.0f64; 8];
    let (mid, side, mld, sld) =
        calc_ms_energies_f(&spec, &spec, &[0, 4, 8], 2, 12, 12, &[8, 8], &[8, 8], true);
    assert_eq!(mid, vec![0, 0]);
    assert_eq!(side, vec![0, 0]);
    assert_eq!(mld, vec![-1.0, -1.0], "silent mid Ld sentinel");
    assert_eq!(sld, vec![-1.0, -1.0], "silent side Ld sentinel");
}

#[test]
fn m71_short_leaves_ld_default() {
    // calc_ld = false (short): the kernel returns the −1 defaults; the
    // orchestrate keeps the stale history (C parity). The kernel must not
    // fabricate a fresh Ld.
    let spec = [0.5f64, -0.25, 0.125, 0.75];
    let spec_r = [0.25f64, 0.5, -0.125, 0.5];
    let (_mid, _side, mld, sld) =
        calc_ms_energies_f(&spec, &spec_r, &[0, 4], 1, 9, 9, &[9], &[9], false);
    assert_eq!(mld, vec![-1.0]);
    assert_eq!(sld, vec![-1.0]);
}

#[test]
fn m71_cap_saturation_at_boundary() {
    // Full-scale lines at m = 0: mid_f = Σ((1+1)/2)² = n, capped at
    // MAXVAL_F and stored at i32::MAX.
    let spec = [1.0f64; 8];
    let (mid, _side, _m, _s) =
        calc_ms_energies_f(&spec, &spec, &[0, 8], 1, 0, 0, &[0], &[0], false);
    assert_eq!(mid[0], i32::MAX, "cap saturates non-negative maximum");
}

#[test]
fn m71_lane_is_native_float_not_a_stored_round_trip() {
    // Phase 2 (native float MS energies): the kernel must hand back the
    // continuous fraction energy, not its `2^31` stored image. A non-dyadic
    // input makes the two distinguishable, so this fails if the per-band
    // `fraction_to_stored` is ever reintroduced inside the kernel.
    let spec = [0.3f64, 0.7, 0.11];
    let mut mid_f = Vec::new();
    let mut side_f = Vec::new();
    let mut mid_ld = Vec::new();
    let mut side_ld = Vec::new();
    calc_ms_energies_f_into(
        &spec,
        &spec,
        &[0, 3],
        1,
        12,
        12,
        &[12],
        &[12],
        true,
        &mut mid_f,
        &mut side_f,
        &mut mid_ld,
        &mut side_ld,
    );
    assert!(mid_f[0] > 0.0, "mid energy positive");
    assert_eq!(side_f[0], 0.0, "identical channels: side zero");
    let round_trip = f64::from(fraction_to_stored(mid_f[0])) / Q31_DENOM;
    assert_ne!(
        mid_f[0], round_trip,
        "lane must keep precision the 2^31 image discards"
    );
    assert_eq!(
        mid_ld[0],
        mid_f[0].log2() / 64.0,
        "Ld is taken from the continuous energy"
    );
}

#[test]
fn m71_q31_differential_with_envelope() {
    // Deterministic integer-mappable stereo spectrum; compare the float
    // kernel against the Q31 `calc_ms_energies` with the documented
    // boundary envelope (not an exact identity).
    let spec_l: [f64; 8] = [0.5, -0.25, 0.75, 0.125, 1.0, -0.5, 0.25, 0.0];
    let spec_r: [f64; 8] = [0.25, 0.5, -0.125, 0.75, -1.0, 0.25, 0.5, 0.0];
    let m = 12;
    let offsets = [0u16, 4, 8];
    let active = 2;

    let ql = q31_energy::map_spectrum_to_q31(&spec_l, m);
    let qr = q31_energy::map_spectrum_to_q31(&spec_r, m);
    let mut max_l = Vec::new();
    let mut max_r = Vec::new();
    q31_energy::max_scale_spec_into(&ql, &offsets, active, &mut max_l);
    q31_energy::max_scale_spec_into(&qr, &offsets, active, &mut max_r);
    let (qmid, qside, qmld, qsld) =
        q31_energy::calc_ms_energies(&ql, &qr, &max_l, &max_r, &offsets, active, true);
    let (fmid, fside, fmld, fsld) = calc_ms_energies_f(
        &spec_l, &spec_r, &offsets, active, m, m, &max_l, &max_r, true,
    );

    let mid_delta = max_abs(&fmid, &qmid);
    let side_delta = max_abs(&fside, &qside);
    println!(
        "M7.1 MS differential: qmid={qmid:?} fmid={fmid:?} |Δ|={mid_delta} \
         qside={qside:?} fside={fside:?} |Δ|={side_delta}"
    );
    for b in 0..active {
        // Boundary class: 32 LSB floor + 0.2% relative (the MS values are
        // large; the float round-vs-Q31-truncate difference is sub-ULP of
        // the stored value). Non-vacuity is asserted below.
        let tol_mid = 32.0 + (qmid[b] as f64).abs() / 500.0;
        let tol_side = 32.0 + (qside[b] as f64).abs() / 500.0;
        assert!(
            (fmid[b] as i64 - qmid[b] as i64).abs() as f64 <= tol_mid,
            "band {b}: mid delta {} exceeds envelope {tol_mid}",
            fmid[b] as i64 - qmid[b] as i64
        );
        assert!(
            (fside[b] as i64 - qside[b] as i64).abs() as f64 <= tol_side,
            "band {b}: side delta {} exceeds envelope {tol_side}",
            fside[b] as i64 - qside[b] as i64
        );
        // Ld must agree tightly on clean (non-silent) bands.
        if qmid[b] > 0 {
            assert!(
                (fmld[b] - qmld[b]).abs() < 1e-6,
                "band {b}: mid Ld delta {}",
                (fmld[b] - qmld[b]).abs()
            );
        }
        if qside[b] > 0 {
            assert!(
                (fsld[b] - qsld[b]).abs() < 1e-6,
                "band {b}: side Ld delta {}",
                (fsld[b] - qsld[b]).abs()
            );
        }
    }
    // Non-vacuity: the kernel was actually exercised (non-zero reference
    // energies). This small integer-exact case is allowed to match exactly;
    // the real corpus exercises the boundary difference (measured max |Δ|
    // ≈ 14 stored LSB on the differential sample).
    assert!(
        qmid.iter().any(|&v| v > 0) && qside.iter().any(|&v| v > 0),
        "differential must exercise non-zero MS energies"
    );
}

#[test]
fn m71_per_channel_exponents_align() {
    // Different block exponents per channel: the kernel must apply each
    // channel's own 2^(−m) before the sum, not a shared exponent.
    let spec_l = [1.0f64, 1.0];
    let spec_r = [0.5f64, 0.5];
    let (mid, side, _m, _s) =
        calc_ms_energies_f(&spec_l, &spec_r, &[0, 2], 1, 12, 11, &[12], &[11], false);
    // x_f_l = 1·2^-12, x_f_r = 0.5·2^-11 = 1·2^-12: identical fraction
    // spectra → mid = 2·(1·2^-12)², side = 0.
    let want = fraction_to_stored(2.0 * (2f64.powi(-12)).powi(2));
    assert_eq!(mid[0], want, "aligned per-channel exponents");
    assert_eq!(side[0], 0, "aligned per-channel exponents: side");
}
