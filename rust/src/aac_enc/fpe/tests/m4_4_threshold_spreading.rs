//! Ferrite: part of a Third-Party Modified Version of the Fraunhofer FDK AAC
//! Codec Library for Android. Modifications and Rust implementation copyright
//! © 2025–2026 Jeroen Steenvoorde. Modification notice date: 2026-11-16.
//! Package: ferrite-aac (package license FDK-AAC); see rust/NOTICE for the full license text.
//! M4.4 (FPE-4.2a) focused tests — float threshold spreading (WP3/WP4a evidence,
//! kernel/dispatch/integration to follow).
//!
//! Scope (Rev 3.6 §§4.1–4.2, 7.5, 8.1/8.3/8.5/8.7, 10.1–10.2):
//! - WP3/OD-1 no-masking boundary probes against the exact OD-1(a) diff
//!   (Rev 3.6 §7.5.4): integer-exact Threshold-Ld predicate, recorded
//!   `pe_term = 512` row plus synthetic `q31_tol`-bound cases.
//! - Kernel, dispatch, integration, and census tests are added with the
//!   authorized M4.4 implementation (Rev 3.6 §§4, 8–9).
//!
//! Analytic note (Rev 3.6 §7.5.4, recorded separately from execution):
//! with round-half-away-from-zero the rounding cells are half-open
//! intervals of length 1, so any exact-energy divergence |a − b| ≥ 1
//! satisfies |round(a) − round(b)| ≥ 1. Stored-LSB no-masking through
//! `ld_to_e` additionally relies on the per-value round-trip error being
//! below 0.5 stored LSB (§7.5.2 model + Review 3 corroboration; `st = 0`
//! exact 0.25). Full predicate equivalence to the direct integer-delta
//! comparison requires the §7.5.2 exact-recovery invariant over all of D
//! (supported by accepted WP2 evidence with reference-platform,
//! harness-equivalence, and A1–A6 limitations; see WP1 reconciliation).
//!
//! Documented limitation (Rev 3.6 §7.5.4): these probes demonstrate a
//! failing case on the outside of each audit boundary but do not probe the
//! tightest failing delta for non-integer `tol_ld` (tightest = ⌈tol⌉;
//! the non-integer probe uses ⌈tol⌉ + 1). No stronger coverage claimed.
//!
//! These tests do not widen any tolerance, rebaseline any pin, or touch
//! production arithmetic (test-only, additive per §10.2).
//!
//! Remediation of the Gate 10 independent review (1 December 2026,
//! `docs/fpe/assessment/M4.4-Gate10-independent-review-mistral-vibe-2026-12-01.md`),
//! test-only, no production/CI/tolerance/gate change:
//! - **B-1 (BLOCKER, D4/Gate 5):** the dispatch-difference tests now assert
//!   the exact hand-derived §5.7 A/B/C **post-floor FPE law values at the
//!   production mirror** *and* the differing Q31 composite value on
//!   identical state, so a Q31 delegation at the call site fails them.
//! - **H-3:** `m44_mirror_mask_direction_asymmetric_exact_stored` drives the
//!   production call path with direction-asymmetric factors and asserts
//!   exact stored bands, so swapping `mask_hi`/`mask_lo` at the call site
//!   fails the suite on its own.
//! - **H-4:** the OD-1 probes drive `EnergyAudit::compare_ld` (the audited
//!   `LdClass::Threshold` arm) and additionally assert each boundary input
//!   is discriminating, so reverting the predicate or flipping its
//!   operator fails them.
//! - **H-5:** D2, D5, D6 and the D1 window multipliers are implemented.
//! - **H-6:** the §5.3 (+5 chain, both directions), §5.4 (winner flip) and
//!   §5.5 (short) hand cases are implemented, and the §8.3 mirror matrix
//!   is rebuilt with recorded realized maxima replacing the vacuous
//!   `max |Δ| = 0` tripwire.
//! - **H-7:** the K6/K8 docstrings now match their bodies.

use super::super::output::fraction_to_stored;
use super::super::thresholds::{spreading_max_f, test_hooks};
use super::audit::{ld_to_e, q31_tol_f, ChannelEnergyCtx, EnergyAudit, LdClass};
use crate::aac_enc::block_switch::WindowSequence;
use crate::aac_enc::sfb::{BlockKind, SfbConfig, THRESHOLD_LD_FLOOR};
use crate::aac_enc::fpe::thresholds::FpePreEchoState;
use crate::aac_enc::thresholds::{spreading_max, PreEchoState};

const Q31_DENOM: f64 = 2_147_483_648.0;
const MAX_Q31: i32 = i32::MAX;

/// Production Ld image of a stored threshold (Rev 3.6 §7.5.2 item 4):
/// exact `log2`/floor/`powf` semantics; `st = 0` floor at −33/64.
fn ld_of(st: i32) -> f64 {
    if st <= 0 {
        THRESHOLD_LD_FLOOR
    } else {
        (st as f64 / Q31_DENOM).log2() / 64.0
    }
}

/// Drive the **audited** OD-1 decision path
/// (`EnergyAudit::compare_ld`, `LdClass::Threshold`) for one boundary
/// comparison and return the recorded threshold-Ld failure count.
///
/// Gate 10 review H-4: a probe built on a test-local copy of the predicate
/// constrains nothing — it kept passing with the OD-1 arm reverted and with
/// its operator flipped. `compare_ld` owns the class gate and the OD-1 arm,
/// so its recorded outcome is the observable a probe must assert.
fn od1_compare_ld(got_st: i32, want_st: i32, tol: f64) -> usize {
    let conf = SfbConfig::new(48000, BlockKind::Long, 96000, 19293, true, true).unwrap();
    let ctx = ChannelEnergyCtx {
        tag: "od1 probe".to_string(),
        ch: 0,
        short: false,
        active: conf.sfb_active(),
        grouping: (0, [0u8; 4]),
        x: &[],
        tns_active: [false; 8],
        conf: &conf,
        is_lfe: false,
        seq: WindowSequence::Long,
    };
    let mut audit = EnergyAudit::default();
    audit.compare_ld(
        &ctx,
        LdClass::Threshold,
        format!("b31 {got_st} vs {want_st}"),
        ld_of(got_st),
        ld_of(want_st),
        tol,
    );
    assert_eq!(
        audit.ld.threshold.count, 1,
        "exactly one Threshold-Ld row must be audited"
    );
    audit.ld.threshold.failures
}

/// Assert a boundary input is **discriminating**, i.e. that it can fail
/// under the two mutations the probes exist to catch:
///
/// 1. the integer-exact delta equals `tol` *exactly*, so `>` → `>=` flags
///    a row that must pass;
/// 2. the pre-OD f64 form `|ld_to_e(got) − ld_to_e(want)| > tol` **rejects**
///    the row, so reverting the OD-1 arm (the Gate 10 H-4 mutation) flags
///    it too. This holds exactly where the `ld_to_e` round-trip error of
///    `got` exceeds that of `want` — the property that made the recorded
///    B1 row (2^-39 excess) the original finding, and the property the
///    plain `q31_tol` probes at `st ≈ 10^6` do *not* have (their error
///    difference is negative, so the reverted form still passes).
fn assert_od1_boundary_is_discriminating(got_st: i32, want_st: i32, tol: f64) {
    let e_got = ld_to_e(ld_of(got_st));
    let e_want = ld_to_e(ld_of(want_st));
    assert_eq!(
        ld_to_e(ld_of(got_st)).round() as i64,
        got_st as i64,
        "recovery must hold at {got_st}"
    );
    assert_eq!(
        ld_to_e(ld_of(want_st)).round() as i64,
        want_st as i64,
        "recovery must hold at {want_st}"
    );
    assert_eq!(
        (e_got.round() - e_want.round()).abs(),
        tol,
        "boundary must sit exactly on tol (operator-flip discrimination)"
    );
    assert!(
        (e_got - e_want).abs() > tol,
        "pre-OD f64 form must reject this row (revert discrimination): |Δe| = {} vs tol {tol}",
        (e_got - e_want).abs()
    );
}

/// Recorded boundary row (Rev 3.6 §§7.4 B1, 7.5.4): `speech-clean-stereo`
/// f137 ch0/ch1 b31, stored 1536 vs 1024, integer delta exactly
/// `pe_term = 512`, `tol_ld = 512.0`. Delta 512 passes; delta 513 fails.
/// Integer tol ⇒ 513 is the tightest failing delta (covered).
#[test]
fn m44_od1_boundary_pe_term_512_passes_and_plus_one_fails() {
    let st_want = 1024i32;
    let st_got = 1536i32;
    let tol = 512.0f64;
    assert_od1_boundary_is_discriminating(st_got, st_want, tol);
    assert_eq!(
        od1_compare_ld(st_got, st_want, tol),
        0,
        "delta 512 must pass at tol 512 through the audited predicate"
    );
    // Plus one fails (tightest for integer tol).
    let st_out = 1537i32;
    assert_eq!(
        od1_compare_ld(st_out, st_want, tol),
        1,
        "delta 513 must fail at tol 512 through the audited predicate"
    );
}

/// Synthetic `q31_tol`-bound case with integer tolerance at mid magnitude:
/// `st_want = 1_481_000`, `tol = q31_tol_f(want) = 32 + 1_481_000/500 =
/// 2994.0` (integer). Exact boundary (2994) passes; 2995 fails.
///
/// Independence from the recorded row: this pair is chosen so the pre-OD
/// f64 form rejects the boundary row (round-trip error excess 4.9·10^-9
/// LSB), i.e. `assert_od1_boundary_is_discriminating` holds — otherwise the
/// probe would survive the H-4 revert mutation.
#[test]
fn m44_od1_boundary_q31_tol_integer_passes_and_plus_one_fails() {
    let st_want = 1_481_000i32;
    let tol = q31_tol_f(st_want);
    assert_eq!(tol, 2994.0, "q31_tol is an integer at this reference");
    assert_eq!(tol.fract(), 0.0);
    let st_edge = st_want + 2994;
    let st_out = st_want + 2995;
    assert_od1_boundary_is_discriminating(st_edge, st_want, tol);
    assert_eq!(
        od1_compare_ld(st_edge, st_want, tol),
        0,
        "delta 2994 must pass at tol 2994 through the audited predicate"
    );
    assert_eq!(
        od1_compare_ld(st_out, st_want, tol),
        1,
        "delta 2995 must fail at tol 2994 through the audited predicate"
    );
    // ceil(tol)+1 also fails (explicitly, per §7.5.4 probe wording).
    // Integer tol ⇒ ceil(tol) = tol, so ceil+1 coincides with st_out.
    let st_ceil_plus_one = st_want + tol.ceil() as i32 + 1;
    assert_eq!(st_ceil_plus_one, st_out);
    assert_eq!(od1_compare_ld(st_ceil_plus_one, st_want, tol), 1);
}

/// Synthetic `q31_tol`-bound case with integer tolerance at high magnitude:
/// `st_want = 3_961_000`, `tol = q31_tol_f(want) = 32 + 3_961_000/500 =
/// 7954.0` (integer; error excess 1.4·10^-8 LSB). Exact boundary passes,
/// 7955 fails — both through the audited predicate.
#[test]
fn m44_od1_boundary_q31_tol_integer_high_magnitude() {
    let st_want = 3_961_000i32;
    let tol = q31_tol_f(st_want);
    assert_eq!(tol, 7954.0);
    assert_eq!(tol.fract(), 0.0);
    let st_edge = st_want + 7954;
    assert_od1_boundary_is_discriminating(st_edge, st_want, tol);
    assert_eq!(od1_compare_ld(st_edge, st_want, tol), 0);
    assert_eq!(od1_compare_ld(st_want + 7955, st_want, tol), 1);
}

/// Synthetic `q31_tol`-bound case with **non-integer** tolerance:
/// `st_want = 2002`, `tol = 32 + 2002/500 = 36.004`. Floor delta (36)
/// passes; ⌈tol⌉ (37) fails. The tightest failing delta (37 = ⌈tol⌉) *is*
/// asserted here, unlike the earlier draft of this probe.
///
/// **Documented scope limit (Gate 10 H-4, honest boundary):** for a
/// non-integer `tol` no integer delta can equal `tol`, so `>` and `>=` are
/// the *same* predicate over integer deltas, and the `ld_to_e` round-trip
/// error (< 2.7·10^-6 LSB) cannot cross the 0.004 fractional margin. This
/// probe therefore constrains the integer-rounding form through
/// `compare_ld` but is **not** operator-flip or revert evidence; the two
/// integer-tol probes above are. Both facts are asserted, not assumed.
#[test]
fn m44_od1_boundary_q31_tol_non_integer_semantics() {
    let st_want = 2002i32;
    let tol = q31_tol_f(st_want);
    assert!((tol - 36.004).abs() < 1e-9, "tol must be 36.004, got {tol}");
    assert_eq!(tol.ceil() as i32, 37);
    let st_floor = st_want + 36;
    let st_ceil = st_want + 37;
    assert_eq!(
        od1_compare_ld(st_floor, st_want, tol),
        0,
        "floor delta 36 must pass at tol 36.004"
    );
    assert_eq!(
        od1_compare_ld(st_ceil, st_want, tol),
        1,
        "ceil delta 37 must fail at tol 36.004"
    );
    // The operator flip is unobservable on integer deltas here (asserted).
    for d in 30..=40 {
        assert_eq!(
            (d as f64) > tol,
            (d as f64) >= tol,
            "delta {d}: `>` and `>=` agree for a non-integer tol"
        );
    }
    // The revert is unobservable too: the f64 delta stays inside tol.
    let e_got = ld_to_e(ld_of(st_floor));
    let e_want = ld_to_e(ld_of(st_want));
    assert!(
        (e_got - e_want).abs() <= tol,
        "non-integer boundary: the pre-OD f64 form also passes (no revert discrimination)"
    );
}

// ---------------------------------------------------------------------------
// §8.1 Kernel unit tests (spreading_max_f directly)
// ---------------------------------------------------------------------------

/// Stored image through the §7 boundary (round-half-away, saturating).
fn stored_of_frac(f: f64) -> i32 {
    fraction_to_stored(f)
}

/// Q31 reference on stored inputs (read-only kernel).
fn q31_spread(stored: &[i32], lo: &[i32], hi: &[i32]) -> Vec<i32> {
    let mut x = stored.to_vec();
    spreading_max(x.len(), lo, hi, &mut x);
    x
}

/// FPE kernel on fraction images with the §7 boundary per band.
fn fpe_spread(stored: &[i32], lo_f: &[f64], hi_f: &[f64]) -> Vec<i32> {
    let n = stored.len();
    let mut buf = vec![0f64; n];
    for (b, &t) in stored.iter().enumerate() {
        buf[b] = t as f64 / Q31_DENOM;
    }
    spreading_max_f(n, lo_f, hi_f, &mut buf);
    buf.iter().map(|&f| stored_of_frac(f)).collect()
}

/// K1: hand-computed two-pass envelope, synthetic half factors (§5.1).
/// Half factors hit the exact 0.5 boundary at the tail: Q31 floors 0.5
/// to 0, FPE rounds to 1 (documented +1 rounding difference, not a defect).
/// All other positions are bit-exact.
#[test]
fn m44_kernel_half_factors_agree_with_q31() {
    // half = 0x40000000 → 0.5 exactly.
    let half_q = 0x4000_0000i32;
    let half_f = 0.5f64;
    // Exact-agreement vectors (no 0.5 boundary reached).
    for stored in [vec![8, 8, 8, 8], vec![0, 0, 0, 8]] {
        let n = stored.len();
        let lo_q = vec![half_q; n];
        let hi_q = vec![half_q; n];
        let lo_f = vec![half_f; n];
        let hi_f = vec![half_f; n];
        let q = q31_spread(&stored, &lo_q, &hi_q);
        let f = fpe_spread(&stored, &lo_f, &hi_f);
        assert_eq!(f, q, "half-factor envelope must be bit-exact: {stored:?}");
    }
    // Boundary vector [4,0,0,0]: forward tail reaches exactly 0.5.
    // Q31 [4,2,1,0] vs FPE [4,2,1,1] — the +1 is the §7 boundary round.
    let stored = vec![4, 0, 0, 0];
    let n = stored.len();
    let lo_q = vec![half_q; n];
    let hi_q = vec![half_q; n];
    let lo_f = vec![half_f; n];
    let hi_f = vec![half_f; n];
    let q = q31_spread(&stored, &lo_q, &hi_q);
    let f = fpe_spread(&stored, &lo_f, &hi_f);
    assert_eq!(q, vec![4, 2, 1, 0]);
    assert_eq!(f, vec![4, 2, 1, 1]);
}

/// K2: rounding boundary §5.2 ([101,0,0]) — +1 demonstrated.
#[test]
fn m44_kernel_rounding_boundary_plus_one() {
    // Synthetic: hi[1] = 0.5 + epsilon? Use exact §5.2 construction:
    // seed x[0]=101 with hi[1] giving 50.5 → Q31 floors 50, FPE rounds 51.
    // half factor 0.5 on 101 gives exactly 50.5.
    let stored = vec![101, 0, 0];
    let n = 3;
    let half_q = 0x4000_0000i32;
    let hi_q = vec![0, half_q, half_q];
    let lo_q = vec![half_q, half_q, 0];
    let hi_f = vec![0.0, 0.5, 0.5];
    let lo_f = vec![0.5, 0.5, 0.0];
    let q = q31_spread(&stored, &lo_q, &hi_q);
    let f = fpe_spread(&stored, &lo_f, &hi_f);
    // Forward: d=101 → band1 = max(0, floor(50.5)=50) Q31 vs 51 FPE.
    assert_eq!(q[1], 50, "Q31 floors 50.5 to 50");
    assert_eq!(f[1], 51, "FPE rounds 50.5 to 51");
    // Backward pass with lo=0.5: band structure preserved.
    assert_eq!(q[0], 101);
    assert_eq!(f[0], 101);
    let _ = (n, q, f);
}

/// K3: zero and near-zero vectors.
#[test]
fn m44_kernel_zero_and_near_zero() {
    let n = 5;
    let lo_q = vec![0x4000_0000; n];
    let hi_q = vec![0x4000_0000; n];
    let lo_f = vec![0.5; n];
    let hi_f = vec![0.5; n];
    // All-zero ⇒ all-zero bit-exact.
    let z = vec![0; n];
    assert_eq!(fpe_spread(&z, &lo_f, &hi_f), vec![0; n]);
    assert_eq!(q31_spread(&z, &lo_q, &hi_q), vec![0; n]);
    // Stored-1 vectors: no negative outputs, small envelope.
    for s in [
        vec![1, 0, 0, 0, 0],
        vec![0, 0, 1, 0, 0],
        vec![1, 1, 1, 1, 1],
    ] {
        let f = fpe_spread(&s, &lo_f, &hi_f);
        assert!(f.iter().all(|&v| v >= 0), "no negatives: {s:?} → {f:?}");
    }
}

/// K4: single band (n=1) unchanged, bit-exact round-trip.
#[test]
fn m44_kernel_single_band_unchanged() {
    for st in [0, 1, 101, 1_000_000, MAX_Q31] {
        let lo_f = vec![0.5];
        let hi_f = vec![0.5];
        let f = fpe_spread(&[st], &lo_f, &hi_f);
        assert_eq!(f, vec![st], "n=1 must be identity");
    }
}

/// K5: impulse-at-each-position, monotone envelope, max-input bound.
#[test]
fn m44_kernel_impulse_envelope_bounded_by_max_input() {
    let cfg = SfbConfig::new(48000, BlockKind::Long, 96000, 19293, true, true).unwrap();
    let (hi_f, lo_f) = cfg.mask_factors();
    let (hi_q, lo_q) = cfg.mask_factors_q31();
    let n = cfg.sfb_count().min(45);
    let (hi_f, lo_f) = (&hi_f[..n], &lo_f[..n]);
    let (hi_q, lo_q) = (&hi_q[..n], &lo_q[..n]);
    let mut max_delta: i64 = 0;
    for pos in [0, n / 2, n - 1] {
        let mut seed = vec![0i32; n];
        seed[pos] = 1 << 30;
        let q = q31_spread(&seed, lo_q, hi_q);
        let f = fpe_spread(&seed, lo_f, hi_f);
        for (i, (&a, &b)) in f.iter().zip(q.iter()).enumerate() {
            assert!(a <= seed[pos], "envelope ≤ max input at {i}");
            max_delta = max_delta.max((a as i64 - b as i64).abs());
        }
    }
    println!("M4.4 K5 impulse max |Δ| = {max_delta}");
    assert!(
        max_delta <= 13 + 1,
        "impulse delta within structural + boundary"
    );
}

/// K6: exact factor boundaries — **all four** of §8.1: factors `0`,
/// `half`, `MAXVAL` and `MAXVAL−1`.
///
/// Products that are exact integers round-trip bit-exactly in both
/// engines; a product that is exactly half an LSB shows the documented
/// +1 (§5.2); `fmult(MAXVAL, d) = d − 1` is cross-checked against the Q31
/// kernel; and `MAXVAL−1` yields exactly one less than `MAXVAL` in **both**
/// engines at full scale, which is what distinguishes the two near-unity
/// factors instead of approximating both as "≈ 1 LSB loss".
#[test]
fn m44_kernel_factor_boundaries() {
    // --- factor 0: no propagation, both engines.
    let stored = vec![100, 0, 0];
    let zf = vec![0.0; 3];
    let zq = vec![0; 3];
    assert_eq!(fpe_spread(&stored, &zf, &zf), vec![100, 0, 0]);
    assert_eq!(q31_spread(&stored, &zq, &zq), vec![100, 0, 0]);

    // --- factor half = 0x40000000 (exact 0.5).
    // Exactly-integer product: 1000·½ = 500, no floor loss in either engine.
    let half_q = 0x4000_0000i32;
    assert_eq!(
        q31_spread(&[1000, 0], &[0, 0], &[0, half_q]),
        vec![1000, 500]
    );
    assert_eq!(
        fpe_spread(&[1000, 0], &[0.0, 0.0], &[0.0, 0.5]),
        vec![1000, 500]
    );
    // Exactly half-LSB product: 101·½ = 50.5 → Q31 floors 50, FPE rounds 51
    // (the §5.2 minimal +1 case, re-derived here on the factor boundary).
    assert_eq!(q31_spread(&[101, 0], &[0, 0], &[0, half_q]), vec![101, 50]);
    assert_eq!(
        fpe_spread(&[101, 0], &[0.0, 0.0], &[0.0, 0.5]),
        vec![101, 51]
    );

    // --- factor MAXVAL (0x7FFFFFFF): fmult(MAXVAL, d) = d − 1.
    let max_q = i32::MAX;
    let max_f = (i32::MAX as f64) / Q31_DENOM;
    let d = 1_000_000i32;
    let q = q31_spread(&[d, 0], &[0, 0], &[0, max_q]);
    assert_eq!(q[1], d - 1, "fmult(MAXVAL,d) = d-1 identity (d=1e6)");
    let f = fpe_spread(&[d, 0], &[0.0, 0.0], &[0.0, max_f]);
    assert_eq!(f[1], d, "FPE keeps d−d·2^-31 = 999999.9995 → rounds to d");

    // --- factor MAXVAL−1 (0x7FFFFFFE) at full scale: exactly one less than
    // the MAXVAL factor in both engines (d = MAXVAL).
    let dm = i32::MAX;
    let q_max = q31_spread(&[dm, 0], &[0, 0], &[0, max_q]);
    let f_max = fpe_spread(&[dm, 0], &[0.0, 0.0], &[0.0, max_f]);
    assert_eq!(q_max[1], dm - 1, "fmult(MAXVAL, MAXVAL) = MAXVAL-1");
    assert_eq!(f_max[1], dm - 1, "FPE (1−2^-31)·MAXVAL → MAXVAL-1");
    let q_less = q31_spread(&[dm, 0], &[0, 0], &[0, max_q - 1]);
    let f_less = fpe_spread(
        &[dm, 0],
        &[0.0, 0.0],
        &[0.0, (max_q - 1) as f64 / Q31_DENOM],
    );
    assert_eq!(q_less[1], dm - 2, "fmult(MAXVAL-1, MAXVAL) = MAXVAL-2");
    assert_eq!(f_less[1], dm - 2, "FPE with MAXVAL-1 → MAXVAL-2");
    assert_eq!(
        q_max[1] - q_less[1],
        1,
        "the two near-unity factors differ by exactly 1 LSB (Q31)"
    );
    assert_eq!(
        f_max[1] - f_less[1],
        1,
        "the two near-unity factors differ by exactly 1 LSB (FPE)"
    );
}

/// K7: edge bands — hi[0]/lo[n-1] never read.
#[test]
fn m44_kernel_edge_factors_never_read() {
    let stored = vec![10, 20, 30, 40];
    let n = stored.len();
    let mut lo = vec![0.5; n];
    let mut hi = vec![0.5; n];
    let base = fpe_spread(&stored, &lo, &hi);
    hi[0] = 0.99;
    lo[n - 1] = 0.99;
    let same = fpe_spread(&stored, &lo, &hi);
    assert_eq!(base, same, "hi[0]/lo[n-1] must not affect output");
}

/// K8: §5.7 **Case-B seed** (x0 = 1235) on the 48 kHz long tables — band-1
/// pre-floor Q31 47 / FPE 48 and the post-floor 2 / 3 split.
///
/// Scope note (Gate 10 review H-7): the earlier docstring claimed the
/// §5.3/§5.4/§5.5 table cases here; the body never contained them. Those
/// cases now live in `m44_kernel_table_chain_and_winner_flip_48k`, and this
/// docstring states what this test actually asserts.
#[test]
fn m44_kernel_table_cases_48k() {
    let cfg = SfbConfig::new(48000, BlockKind::Long, 96000, 19293, true, true).unwrap();
    let (hi_f, lo_f) = cfg.mask_factors();
    let (hi_q, lo_q) = cfg.mask_factors_q31();
    // §5.7 Case B: seed x[0]=1235, band 1 pre-floor Q31 47 / FPE 48.
    let n = 45;
    let mut seed_q = vec![0i32; n];
    seed_q[0] = 1235;
    let q = q31_spread(&seed_q, &lo_q[..n], &hi_q[..n]);
    let f = fpe_spread(&seed_q, &lo_f[..n], &hi_f[..n]);
    // hi[1] = 83033612 → 83033612*1235/2^31 = 47.7519 → floor 47, round 48.
    assert_eq!(q[1], 47, "Case B Q31 band 1");
    assert_eq!(f[1], 48, "Case B FPE band 1");
    // Post-floor with m=4 (>>4, PCM term 1): 47>>4=2 vs 48>>4=3.
    assert_eq!(47 >> 4, 2);
    assert_eq!(48 >> 4, 3);
}

/// §5.3 near-unity `MAXVAL` factor chains, §5.4 knife-edge winner flip and
/// §5.5 short-window table case — the Gate 3 hand-computed cases (Rev 3.6
/// §8.1 K8, §11 Gate 3) that the Gate 10 review found entirely absent
/// (H-6). All values are the specification's own hand-derived integers;
/// they are re-derived here from the committed 48 kHz tables in-test.
///
/// `lo[43..=39] = hi[40..=44] = MAXVAL`, `lo[38] = 1028979269/2^31`,
/// `hi[1] = 83033612/2^31`; at `d = 1000` the Q31 `fmult` loses 1 LSB per
/// `MAXVAL` step while the f64 product loses `d·2^-31 < 1` *fractionally*,
/// so the stored deltas accumulate along the chain: `[+3,+5,+4,+3,+2,+1,0]`.
#[test]
fn m44_kernel_table_chain_and_winner_flip_48k() {
    let cfg = SfbConfig::new(48000, BlockKind::Long, 96000, 19293, true, true).unwrap();
    let (hi_f, lo_f) = cfg.mask_factors();
    let (hi_q, lo_q) = cfg.mask_factors_q31();
    let n = 45;
    assert_eq!(cfg.sfb_active(), n, "long active band count");
    let bands = 38..=44;

    // --- §5.3 backward chain: seed x[44] = 1000.
    let mut seed = vec![0i32; n];
    seed[44] = 1000;
    let q = q31_spread(&seed, &lo_q[..n], &hi_q[..n]);
    let f = fpe_spread(&seed, &lo_f[..n], &hi_f[..n]);
    let q_spec = [476, 995, 996, 997, 998, 999, 1000];
    let f_spec = [479, 1000, 1000, 1000, 1000, 1000, 1000];
    for (i, b) in bands.clone().enumerate() {
        assert_eq!(q[b], q_spec[i], "§5.3 bwd Q31 band {b}");
        assert_eq!(f[b], f_spec[i], "§5.3 bwd FPE band {b}");
    }
    let delta: Vec<i64> = bands.clone().map(|b| f[b] as i64 - q[b] as i64).collect();
    assert_eq!(
        delta,
        vec![3, 5, 4, 3, 2, 1, 0],
        "§5.3 bwd Δ pattern (the +5 chain term)"
    );

    // --- §5.3 forward variant: seed x[39] = 1000 (through hi[40..=44] =
    // MAXVAL). Same envelope shape, mirrored: Δ = [0,0,+1,+2,+3,+4,+5].
    let mut seed = vec![0i32; n];
    seed[39] = 1000;
    let q = q31_spread(&seed, &lo_q[..n], &hi_q[..n]);
    let f = fpe_spread(&seed, &lo_f[..n], &hi_f[..n]);
    assert_eq!(f[38..=44], [479, 1000, 1000, 1000, 1000, 1000, 1000]);
    assert_eq!(q[38..=44], [479, 1000, 999, 998, 997, 996, 995]);
    let delta: Vec<i64> = bands.clone().map(|b| f[b] as i64 - q[b] as i64).collect();
    assert_eq!(
        delta,
        vec![0, 0, 1, 2, 3, 4, 5],
        "§5.3 fwd Δ pattern (+5 at band 44)"
    );

    // --- §5.4 knife-edge winner flip: x[39] = 1000, x[44] = 996.
    // The forward recursive term is fmult(MAXVAL,996) = 995 (Q31) vs
    // 996·(1−2^-31) = 995.9999995 (f64); at band 44 the local 996 wins for
    // Q31 while the FPE recursive term (~996.0 → 1000 via the MAXVAL-1
    // chain) wins, so the engines pick different maxima.
    let mut seed = vec![0i32; n];
    seed[39] = 1000;
    seed[44] = 996;
    let q = q31_spread(&seed, &lo_q[..n], &hi_q[..n]);
    let f = fpe_spread(&seed, &lo_f[..n], &hi_f[..n]);
    assert_eq!(
        q[39..=44],
        [1000, 999, 998, 997, 996, 996],
        "§5.4 Q31 bands 39..=44"
    );
    assert_eq!(
        f[39..=44],
        [1000, 1000, 1000, 1000, 1000, 1000],
        "§5.4 FPE bands 39..=44 (recursive term wins)"
    );
    let delta: Vec<i64> = (39..=44).map(|b| f[b] as i64 - q[b] as i64).collect();
    assert_eq!(delta, vec![0, 1, 2, 3, 4, 4], "§5.4 Δ pattern");
    assert_eq!(q[44], 996, "§5.4 Q31 keeps the stored value at band 44");
    assert_eq!(
        f[44], 1000,
        "§5.4 FPE takes the recursive winner at band 44"
    );

    // --- §5.5 short windows: 48 kHz short, active = 13, seed x[12] = 1008;
    // backward through lo[11] = MAXVAL (1 step), then lo[10] ≈ 0.08726.
    let cs = SfbConfig::new(48000, BlockKind::Short, 96000, 19293, true, true).unwrap();
    let (hi_sf, lo_sf) = cs.mask_factors();
    let (hi_sq, lo_sq) = cs.mask_factors_q31();
    let ns = 13;
    assert_eq!(cs.sfb_active(), ns, "short active band count");
    let mut seed = vec![0i32; ns];
    seed[12] = 1008;
    let q = q31_spread(&seed, &lo_sq[..ns], &hi_sq[..ns]);
    let f = fpe_spread(&seed, &lo_sf[..ns], &hi_sf[..ns]);
    assert_eq!(q[10..=12], [87, 1007, 1008], "§5.5 Q31 bands 10..=12");
    assert_eq!(f[10..=12], [88, 1008, 1008], "§5.5 FPE bands 10..=12");
}

/// K9: maximum values — no overflow/panic, envelope ≤ max input.
#[test]
fn m44_kernel_max_values_no_overflow() {
    let n = 8;
    let lo = vec![((i32::MAX as f64) / Q31_DENOM); n];
    let hi = vec![((i32::MAX as f64) / Q31_DENOM); n];
    let seed = vec![MAX_Q31; n];
    let out = fpe_spread(&seed, &lo, &hi);
    assert!(out
        .iter()
        .all(|&v| (0..=MAX_Q31).contains(&v) && (v as f64).is_finite()));
}

/// K10: minimum values — n=1, active=3 (long LFE), stored 0/1.
#[test]
fn m44_kernel_minimum_values() {
    for n in [1usize, 3] {
        for st in [0, 1] {
            let seed = vec![st; n];
            let lo = vec![0.5; n];
            let hi = vec![0.5; n];
            let out = fpe_spread(&seed, &lo, &hi);
            assert_eq!(out.len(), n);
            assert!(out.iter().all(|&v| v >= 0));
        }
    }
}

/// K11: inactive tail untouched.
#[test]
fn m44_kernel_active_tail_untouched() {
    let active = 5usize;
    let mut buf = [0f64; 64];
    for b in 0..64 {
        buf[b] = -999.0;
    }
    for b in 0..active {
        buf[b] = 100.0 / Q31_DENOM;
    }
    let lo = vec![0.5; active];
    let hi = vec![0.5; active];
    spreading_max_f(active, &lo, &hi, &mut buf[..active]);
    for b in active..64 {
        assert_eq!(buf[b], -999.0, "tail band {b} must be untouched");
    }
}

/// K12: all 12 rates × long/short structural sweep (table-driven, no
/// hardcoded 48 kHz / 19293 assumption). Operates over every production
/// bandwidth profile with Nyquist clamping; records per-config maxima.
#[test]
fn m44_kernel_all_rates_all_bandwidths_structural_sweep() {
    let rates = [
        8000u32, 11025, 12000, 16000, 22050, 24000, 32000, 44100, 48000, 64000, 88200, 96000,
    ];
    // Production bandwidth profiles (distinct): VBR-1..VBR-6.
    let bandwidths = [13_000u32, 15_750, 16_500, 19_293, 20_000];
    let mut configs = 0usize;
    let mut global_max: f64 = 0.0;
    for &rate in &rates {
        for kind in [BlockKind::Long, BlockKind::Short] {
            for &bw in &bandwidths {
                let eff = bw.min(rate / 2);
                let cfg = SfbConfig::new(rate, kind, 96000, eff, true, true).unwrap();
                let (hi_f, lo_f) = cfg.mask_factors();
                let n = cfg.sfb_count().min(hi_f.len()).min(lo_f.len());
                assert!(n >= 1, "rate {rate} {kind:?} bw {bw}: active");
                // Structural two-pass DP bound (§6.2): worst path sum of
                // products; computed from tables only (no production code).
                let mut fwd = vec![1.0f64; n];
                for i in 1..n {
                    fwd[i] = (hi_f[i] * fwd[i - 1] + 1.0).max(1.0);
                }
                let mut bwd = vec![1.0f64; n];
                for i in (0..n.saturating_sub(1)).rev() {
                    bwd[i] = (lo_f[i] * bwd[i + 1] + 1.0).max(1.0);
                }
                let local_max = fwd
                    .iter()
                    .zip(bwd.iter())
                    .map(|(a, b)| a.max(*b))
                    .fold(0.0f64, f64::max);
                global_max = global_max.max(local_max);
                configs += 1;
                // Factor-images exactness spot-check on this config.
                let (hi_q, lo_q) = cfg.mask_factors_q31();
                for (i, (&f, &q)) in hi_f.iter().zip(hi_q.iter()).enumerate() {
                    assert_eq!(
                        f.to_bits(),
                        (q as f64 / Q31_DENOM).to_bits(),
                        "rate {rate} {kind:?} bw {bw} hi[{i}]"
                    );
                }
                for (i, (&f, &q)) in lo_f.iter().zip(lo_q.iter()).enumerate() {
                    assert_eq!(
                        f.to_bits(),
                        (q as f64 / Q31_DENOM).to_bits(),
                        "rate {rate} {kind:?} bw {bw} lo[{i}]"
                    );
                }
            }
        }
    }
    println!("M4.4 K12 sweep: {configs} configs, global structural max {global_max:.3}");
    assert_eq!(configs, 12 * 2 * 5);
    assert!(global_max.is_finite() && global_max > 0.0);
    assert!(
        global_max <= 30.0,
        "global structural bound sane (got {global_max})"
    );
}

/// K13: determinism — double-run bit-identity.
#[test]
fn m44_kernel_deterministic_double_run() {
    let cfg = SfbConfig::new(48000, BlockKind::Long, 96000, 19293, true, true).unwrap();
    let (hi_f, lo_f) = cfg.mask_factors();
    let n = 20;
    let seed: Vec<i32> = (0..n)
        .map(|i| (i as i32 * 1234567 + 89) % 1_000_000)
        .collect();
    let a = fpe_spread(&seed, &lo_f[..n], &hi_f[..n]);
    let b = fpe_spread(&seed, &lo_f[..n], &hi_f[..n]);
    assert_eq!(a, b);
}

/// K14: factor provenance — mask_factors() equals exact /2^31 images.
#[test]
fn m44_kernel_factor_provenance_exact_images() {
    for rate in [8000u32, 44100, 48000, 96000] {
        for kind in [BlockKind::Long, BlockKind::Short] {
            let cfg = SfbConfig::new(rate, kind, 96000, 19293, true, true).unwrap();
            let (hi_f, lo_f) = cfg.mask_factors();
            let (hi_q, lo_q) = cfg.mask_factors_q31();
            // Kernel output with mask_factors() equals output with
            // in-test /2^31 images of mask_factors_q31().
            let n = 10.min(hi_f.len());
            let seed = vec![500_000i32; n];
            let a = {
                let mut buf: Vec<f64> = seed.iter().map(|&t| t as f64 / Q31_DENOM).collect();
                spreading_max_f(n, &lo_f[..n], &hi_f[..n], &mut buf);
                buf.iter().map(|&f| stored_of_frac(f)).collect::<Vec<_>>()
            };
            let hi_img: Vec<f64> = hi_q[..n].iter().map(|&q| q as f64 / Q31_DENOM).collect();
            let lo_img: Vec<f64> = lo_q[..n].iter().map(|&q| q as f64 / Q31_DENOM).collect();
            let mut buf: Vec<f64> = seed.iter().map(|&t| t as f64 / Q31_DENOM).collect();
            spreading_max_f(n, &lo_img, &hi_img, &mut buf);
            let b: Vec<i32> = buf.iter().map(|&f| stored_of_frac(f)).collect();
            assert_eq!(a, b, "rate {rate} {kind:?}: consumption proof");
        }
    }
}

// ---------------------------------------------------------------------------
// §5.7 dispatch discriminating inputs (survive the PCM floor)
// ---------------------------------------------------------------------------

/// §5.7 Case A (long, 48 kHz, active=45, seed x[44]=1008): post-spreading
/// Q31 bands 39..43 = 1003..1007, FPE = 1008 each; after delegated floor
/// >>4: Q31 = 62, FPE = 63 at bands 39..43.
#[test]
fn m44_dispatch_case_a_chain_survives_floor() {
    let cfg = SfbConfig::new(48000, BlockKind::Long, 96000, 19293, true, true).unwrap();
    let (hi_f, lo_f) = cfg.mask_factors();
    let (hi_q, lo_q) = cfg.mask_factors_q31();
    let n = 45;
    let mut seed = vec![0i32; n];
    seed[44] = 1008;
    let q = q31_spread(&seed, &lo_q[..n], &hi_q[..n]);
    let f = fpe_spread(&seed, &lo_f[..n], &hi_f[..n]);
    for b in 39..44 {
        assert_eq!(f[b], 1008, "Case A FPE band {b}");
        assert!(
            (1003..=1007).contains(&q[b]),
            "Case A Q31 band {b} = {}",
            q[b]
        );
        assert_eq!(q[b] >> 4, 62, "Case A Q31 post-floor band {b}");
        assert_eq!(f[b] >> 4, 63, "Case A FPE post-floor band {b}");
    }
    assert_eq!(q[44] >> 4, 63);
    assert_eq!(f[44] >> 4, 63);
}

/// §5.7 Case B (seed x[0]=1235): band 1 pre-floor Q31 47 / FPE 48,
/// post-floor (m=4, PCM term 1) Q31 2 / FPE 3 — discriminating.
#[test]
fn m44_dispatch_case_b_single_step_straddles_floor() {
    let cfg = SfbConfig::new(48000, BlockKind::Long, 96000, 19293, true, true).unwrap();
    let (hi_f, lo_f) = cfg.mask_factors();
    let (hi_q, lo_q) = cfg.mask_factors_q31();
    let n = 45;
    let mut seed = vec![0i32; n];
    seed[0] = 1235;
    let q = q31_spread(&seed, &lo_q[..n], &hi_q[..n]);
    let f = fpe_spread(&seed, &lo_f[..n], &hi_f[..n]);
    assert_eq!(q[1], 47);
    assert_eq!(f[1], 48);
    // Delegated floor m=4: max(t>>4, pcm>>24) with pcm[1]>>24 = 1.
    let q_post = (q[1] >> 4).max(1);
    let f_post = (f[1] >> 4).max(1);
    assert_eq!(q_post, 2);
    assert_eq!(f_post, 3);
}

/// §5.7 Case C (short, active=13, seed x[12]=1008): band 11 post-floor
/// Q31 62 vs FPE 63; band 10 masked (both 5 after >>4).
#[test]
fn m44_dispatch_case_c_short() {
    let cfg = SfbConfig::new(48000, BlockKind::Short, 96000, 19293, true, true).unwrap();
    let (hi_f, lo_f) = cfg.mask_factors();
    let (hi_q, lo_q) = cfg.mask_factors_q31();
    let n = 13;
    let mut seed = vec![0i32; n];
    seed[12] = 1008;
    let q = q31_spread(&seed, &lo_q[..n], &hi_q[..n]);
    let f = fpe_spread(&seed, &lo_f[..n], &hi_f[..n]);
    assert_eq!(f[11] >> 4, 62 + 1, "Case C FPE band 11 post-floor 63");
    assert_eq!(q[11] >> 4, 62, "Case C Q31 band 11 post-floor 62");
}

// ---------------------------------------------------------------------------
// §8.2 F3: all-rates factor byte-match (additive; constants.rs untouched)
// ---------------------------------------------------------------------------

/// All 12 rates × long/short threshold tables: exact /2^31 images and
/// [0,1) range (extends the 48 kHz-only gate in constants.rs).
#[test]
fn m44_factor_all_rates_byte_match() {
    let rates = [
        8000u32, 11025, 12000, 16000, 22050, 24000, 32000, 44100, 48000, 64000, 88200, 96000,
    ];
    for &rate in &rates {
        for kind in [BlockKind::Long, BlockKind::Short] {
            let cfg = SfbConfig::new(rate, kind, 96000, 19293, true, true).unwrap();
            let (hi, lo) = cfg.mask_factors();
            let (hi_st, lo_st) = cfg.mask_factors_q31();
            for (name, f, st) in [("hi", hi, hi_st), ("lo", lo, lo_st)] {
                assert_eq!(f.len(), st.len(), "{rate} {kind:?} {name} len");
                for (i, (&v, &q)) in f.iter().zip(st.iter()).enumerate() {
                    assert_eq!(
                        v.to_bits(),
                        (q as f64 / Q31_DENOM).to_bits(),
                        "{rate} {kind:?} {name}[{i}]"
                    );
                    assert!((0.0..1.0).contains(&v), "{rate} {kind:?} {name}[{i}] range");
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// §8.5 Execution proof (dispatch D1–D6)
// ---------------------------------------------------------------------------

/// Drive the FPE mirror and the Q31 composite on **identical** state and
/// return `(fpe thresholds, Q31 thresholds, FPE spread lane, Q31 spread
/// lane)` for one channel frame. `n_win` windows are seeded identically.
fn run_both_engines(
    cfg: &SfbConfig,
    active: usize,
    mdct_scale: i32,
    short: bool,
    seq: WindowSequence,
    n_win: usize,
    seed: &[i32],
    is_lfe: bool,
) -> (Vec<Vec<i32>>, Vec<Vec<i32>>, Vec<Vec<i32>>, Vec<Vec<i32>>) {
    use crate::aac_enc::fpe::thresholds::advance_thresholds as mirror;
    use crate::aac_enc::psy::advance_thresholds as q31;
    let mut pre_f = FpePreEchoState::new_from_stored_pcm(cfg.pcm_quant_q31());
    let mut pre_q = PreEchoState::new(cfg.pcm_quant_q31());
    let mut thr_f = vec![seed.to_vec(); n_win];
    let mut thr_q = vec![seed.to_vec(); n_win];
    let mut spr_f = vec![vec![300i32; 64]; n_win];
    let mut spr_q = vec![vec![300i32; 64]; n_win];
    let en = vec![vec![300i32; 64]; n_win];
    mirror(
        &mut pre_f, &mut thr_f, &mut spr_f, &en, cfg, active, mdct_scale, short, seq, is_lfe,
    );
    q31(
        &mut pre_q, &mut thr_q, &mut spr_q, &en, cfg, active, mdct_scale, short, seq, is_lfe,
    );
    (thr_f, thr_q, spr_f, spr_q)
}

/// D1: exact per-window call accounting with the §8.5 **multipliers** —
/// mono long = 1, stereo long = 2, mono short = 8, stereo short = 16 —
/// and D5: the counter matches the *threshold* window count exactly, so no
/// `spreading_max_f` call is attributable to the spread-energy stage, whose
/// lane stays bit-exact against the Q31 composite.
///
/// The Gate 10 review (H-5) found the previous version used `n_win = 1`
/// only, which cannot separate threshold windows from spread windows.
#[test]
fn m44_dispatch_per_window_call_accounting() {
    use crate::aac_enc::fpe::thresholds::advance_thresholds as mirror;
    let long = SfbConfig::new(48000, BlockKind::Long, 96000, 19293, true, true).unwrap();
    let short = SfbConfig::new(48000, BlockKind::Short, 96000, 19293, true, true).unwrap();
    // D1: (cfg, active, short, seq, n_win, channels) → expected calls.
    let cases: [(
        String,
        &SfbConfig,
        usize,
        bool,
        WindowSequence,
        usize,
        usize,
        u64,
    ); 4] = [
        (
            "mono long".to_string(),
            &long,
            45,
            false,
            WindowSequence::Long,
            1,
            1,
            1,
        ),
        (
            "stereo long".to_string(),
            &long,
            45,
            false,
            WindowSequence::Long,
            1,
            2,
            2,
        ),
        (
            "mono short".to_string(),
            &short,
            13,
            true,
            WindowSequence::Short,
            8,
            1,
            8,
        ),
        (
            "stereo short".to_string(),
            &short,
            13,
            true,
            WindowSequence::Short,
            8,
            2,
            16,
        ),
    ];
    for (tag, cfg, active, is_short, seq, n_win, channels, want) in cases {
        let seed = vec![1000i32; 64];
        let mut pre = FpePreEchoState::new_from_stored_pcm(cfg.pcm_quant_q31());
        let mut thr = vec![seed.clone(); n_win];
        let mut spread = vec![vec![500i32; 64]; n_win];
        let energies = vec![vec![500i32; 64]; n_win];
        let _ = test_hooks::take_spreading_f_calls();
        let _ = test_hooks::take_advance_calls();
        for _ in 0..channels {
            mirror(
                &mut pre,
                &mut thr,
                &mut spread,
                &energies,
                cfg,
                active,
                12,
                is_short,
                seq,
                false,
            );
        }
        assert_eq!(
            test_hooks::take_advance_calls(),
            channels as u64,
            "{tag}: one mirror call per channel frame (D3)"
        );
        assert_eq!(
            test_hooks::take_spreading_f_calls(),
            want,
            "{tag}: spreading_max_f calls = channels × windows (D1)"
        );
        assert_eq!(
            want,
            channels as u64 * n_win as u64,
            "{tag}: multiplier arithmetic"
        );
        // D5: the spread lane is bit-exact against the Q31 composite on the
        // same inputs, and the counter above counted threshold windows only
        // (a spread-stage FPE call would double it).
        let (_tf, _tq, spr_f, spr_q) = {
            use crate::aac_enc::psy::advance_thresholds as q31;
            let mut pre_q = PreEchoState::new(cfg.pcm_quant_q31());
            let mut thr_q = vec![seed.clone(); n_win];
            let mut spr_q = vec![vec![500i32; 64]; n_win];
            q31(
                &mut pre_q, &mut thr_q, &mut spr_q, &energies, cfg, active, 12, is_short, seq,
                false,
            );
            (thr, thr_q, spread, spr_q)
        };
        assert_eq!(spr_f, spr_q, "{tag}: spread lane stays Q31 bit-exact (D5)");
        let _ = (spr_f, spr_q);
    }
}

/// **B-1 (BLOCKER, D4/Gate 5):** the §5.7 Case A discriminating input
/// driven through the **production mirror**, asserting the exact
/// hand-derived FPE stored values *and* the differing Q31 composite value
/// on identical state.
///
/// Case A: 48 kHz long, `active = 45`, seed `x[44] = 1008`, `m = 4`, LFE
/// (pre-echo skipped, `energyShift = 24`, PCM floor `t = (t>>4).max(pcm>>24)`).
/// §5.7: post-floor bands 39..=43 are **63** for FPE and **62** for Q31
/// (band 38 = 30 both, band 44 = 63 both). An identical Q31 delegation
/// cannot produce 63 here, so a delegation at the call site fails this test
/// numerically — not merely on a call counter.
#[test]
fn m44_dispatch_float_kernel_produces_threshold_lane() {
    let cfg = SfbConfig::new(48000, BlockKind::Long, 96000, 19293, true, true).unwrap();
    let active = 45;
    let mut seed = vec![0i32; 64];
    seed[44] = 1008;
    let _ = test_hooks::take_spreading_f_calls();
    let (tf, tq, _, _) =
        run_both_engines(&cfg, active, 4, false, WindowSequence::Long, 1, &seed, true);
    assert_eq!(
        test_hooks::take_spreading_f_calls(),
        1,
        "the mirror entered the float kernel once"
    );
    // Exact FPE law (the §5.7 Case A hand values).
    assert_eq!(
        tf[0][38..=44],
        [30, 63, 63, 63, 63, 63, 63],
        "Case A FPE post-floor stored thresholds"
    );
    // The Q31 composite on identical state differs exactly where the
    // pre-floor chains differ: Q31 62 vs FPE 63 at bands 39..=43.
    assert_eq!(
        tq[0][38..=44],
        [30, 62, 62, 62, 62, 62, 63],
        "Case A Q31 composite post-floor stored thresholds"
    );
    for b in 39..=43 {
        assert_ne!(tf[0][b], tq[0][b], "band {b}: FPE and Q31 must differ");
        assert_eq!(tf[0][b], 63, "band {b}: FPE law value");
        assert_eq!(tq[0][b], 62, "band {b}: Q31 law value");
    }
}

/// §5.7 **Case B** (single-step round, seed `x[0] = 1235`) through the
/// production mirror: band 1 post-floor **3** (FPE) vs **2** (Q31), because
/// `hi[1]·1235/2^31 = 47.7519` floors to 47 in Q31 and rounds to 48 in FPE,
/// and both survive the `>>4` floor (PCM term at band 1 is 1).
#[test]
fn m44_dispatch_mirror_case_b_single_step() {
    let cfg = SfbConfig::new(48000, BlockKind::Long, 96000, 19293, true, true).unwrap();
    let mut seed = vec![0i32; 64];
    seed[0] = 1235;
    let (tf, tq, _, _) = run_both_engines(&cfg, 45, 4, false, WindowSequence::Long, 1, &seed, true);
    assert_eq!(tf[0][1], 3, "Case B FPE band 1 post-floor");
    assert_eq!(tq[0][1], 2, "Case B Q31 band 1 post-floor");
    assert_eq!(tf[0][0], seed[0] >> 4, "Case B seed band unaffected");
    assert_eq!(tf[0][0], 77, "1235 >> 4");
    // Band 2 is the only other band with a pre-floor difference (Q31 1 /
    // FPE 2), and `apply_pcm_floor` masks it: both give `max(t>>4, pcm>>24)
    // = max(0, 1) = 1`. Asserted so the floor interaction is explicit
    // rather than assumed (the Rev 1 Case-B error in §5.7).
    assert_eq!(tf[0][2], 1, "Case B band 2 = PCM term");
    assert_eq!(tq[0][2], 1, "Case B band 2 = PCM term");
}

/// §5.7 **Case C** (short, `active = 13`, seed `x[12] = 1008`) through the
/// production mirror: band 11 post-floor **63** (FPE) vs **62** (Q31);
/// pre-M5 band 10's +1 was masked by the floor (5 both).
///
/// **M5 re-record (owner movement disposition, 2026-12-01 — explicit owner
/// statement in the project conversation, recorded per the OD-4
/// precedent).** Law at this site: band 10's post-spreading stored value has
/// `st mod 16 ≥ 8`, so the Q31 `>> 4` truncates to 5 while the FPE floor's
/// `fraction_to_stored(st/16)` rounds to nearest — **6** — at the single
/// `05` §7 boundary (Q31 truncation vs FPE round). Old assertion, retained
/// verbatim: `assert_eq!(tf[0][10], 5, "Case C band 10 masked by the floor (FPE)");`
///
/// **C1 seam-cleanup re-record (owner disposition, 2026-12-06 — the project
/// conversation instruction "I follow your recommendations here", recorded
/// per the OD-4 precedent).** Band 10's +1 was itself an artefact of the
/// **intermediate** re-quantization: the post-spreading store rounded the
/// lane to `st` with `st mod 16 ≥ 8`, and the floor then rounded
/// `st/16` up. With one boundary per band the floor sees the continuous
/// lane value, whose `/16` rounds to **5** — the same stored value as the
/// Q31 `>> 4` — so the band-level `+1` no longer exists; band 11 keeps the
/// FPE/Q31 discrimination (63 vs 62) that this case exists to prove. Old
/// assertions, retained verbatim:
/// `assert_eq!(tf[0][10], 6, "Case C band 10 FPE: round(st/16) at the §7 boundary, st mod 16 >= 8 (old 5)");`
/// `assert_eq!(tf[0][10] - tq[0][10], 1, "Case C band 10: exactly +1");`
#[test]
fn m44_dispatch_mirror_case_c_short() {
    let cfg = SfbConfig::new(48000, BlockKind::Short, 96000, 19293, true, true).unwrap();
    assert_eq!(cfg.sfb_active(), 13, "short active band count");
    let mut seed = vec![0i32; 64];
    seed[12] = 1008;
    let (tf, tq, _, _) = run_both_engines(&cfg, 13, 4, true, WindowSequence::Short, 1, &seed, true);
    assert_eq!(tf[0][11], 63, "Case C FPE band 11 post-floor");
    assert_eq!(tq[0][11], 62, "Case C Q31 band 11 post-floor");
    assert_ne!(
        tf[0][11], tq[0][11],
        "Case C: the float call site still diverges from Q31 on values"
    );
    assert_eq!(
        tf[0][10], 5,
        "Case C band 10 FPE: round(continuous/16) at the single §7 boundary (old 6)"
    );
    assert_eq!(
        tq[0][10], 5,
        "Case C band 10 Q31: st>>4 truncation (unchanged)"
    );
    assert_eq!(
        tf[0][10], tq[0][10],
        "Case C band 10: the intermediate-rounding +1 is gone (old delta 1)"
    );
    assert_eq!(tf[0][12], 63);
    assert_eq!(tq[0][12], 63);
}

/// **D2:** the Q31 path never enters the FPE kernel. Driving
/// `psy::advance_thresholds` (the Q31 composite, the selectable
/// numerical reference)
/// must leave both FPE counters at zero. The Gate 10 review (H-5) found the
/// previous D2 docstring claimed this while the body asserted only the
/// mirror count.
#[test]
fn m44_dispatch_q31_path_never_enters_float_kernel() {
    use crate::aac_enc::psy::advance_thresholds as q31;
    let cfg = SfbConfig::new(48000, BlockKind::Long, 96000, 19293, true, true).unwrap();
    let mut pre = PreEchoState::new(cfg.pcm_quant_q31());
    let mut thr = vec![vec![1000i32; 64]; 1];
    let mut spread = vec![vec![500i32; 64]; 1];
    let energies = vec![vec![500i32; 64]; 1];
    let _ = test_hooks::take_spreading_f_calls();
    let _ = test_hooks::take_advance_calls();
    for _ in 0..3 {
        q31(
            &mut pre,
            &mut thr,
            &mut spread,
            &energies,
            &cfg,
            45,
            4,
            false,
            WindowSequence::Long,
            false,
        );
    }
    assert_eq!(
        test_hooks::take_spreading_f_calls(),
        0,
        "Q31 path must never enter spreading_max_f (D2)"
    );
    assert_eq!(
        test_hooks::take_advance_calls(),
        0,
        "Q31 path must never enter the FPE mirror (D2)"
    );
}

/// **D6:** the Q31 kernels carry no FPE instrumentation. Calling the Q31
/// `spreading_max` kernel and the Q31 composite directly leaves every FPE
/// hook at zero, which is the executable part of D6; the textual
/// "`git diff` empty for all Q31 paths" check remains review-time work and
/// is not claimed here.
#[test]
fn m44_dispatch_q31_kernels_carry_no_fpe_instrumentation() {
    let cfg = SfbConfig::new(48000, BlockKind::Long, 96000, 19293, true, true).unwrap();
    let (hi_q, lo_q) = cfg.mask_factors_q31();
    let mut x = vec![1000i32; 45];
    let _ = test_hooks::take_spreading_f_calls();
    let _ = test_hooks::take_advance_calls();
    spreading_max(45, &lo_q[..45], &hi_q[..45], &mut x);
    assert_eq!(
        test_hooks::take_spreading_f_calls(),
        0,
        "Q31 spreading_max records no FPE call (D6)"
    );
    assert_eq!(test_hooks::take_advance_calls(), 0);
    // The Q31 kernel is unchanged by M4.4: constant vectors map to
    // themselves (§5.6: fmult(h, c) ≤ c−1 < c).
    assert_eq!(x, vec![1000i32; 45], "Q31 constant vector invariance");
}

/// **H-3 (mask direction at the production call site):** drive the mirror
/// with a seed at band 20 whose **forward** (`hi`) and **backward** (`lo`)
/// chains differ by ~7x (hi[21] = 0.1541, lo[21] = 0.0222; hi[19] = 0.1266,
/// lo[19] = 0.0260) and assert **exact stored threshold values** at bands
/// 18..=23.
///
/// The 48 kHz long tables are strongly direction-asymmetric in the interior
/// (`hi ≈ 0.10–0.20`, `lo ≈ 0.01–0.10`), while the top bands 40..=44 are
/// `MAXVAL` in *both* masks — which is exactly why the §5.3/§5.7 near-unity
/// patterns saturate and cannot see a factor swap. The input below can:
/// swapping `mask_hi`/`mask_lo` at the call site moves band 22 from 2870 to
/// 64 and band 18 from 52 to 1480 (post-floor), so the exact assertions
/// fail. The discrimination is also asserted below through the two
/// factor orders, so the test documents *why* it can see the swap.
#[test]
fn m44_mirror_mask_direction_asymmetric_exact_stored() {
    let cfg = SfbConfig::new(48000, BlockKind::Long, 96000, 19293, true, true).unwrap();
    let (hi_f, lo_f) = cfg.mask_factors();
    let active = 45;
    assert_eq!(cfg.sfb_active(), active);
    let mut seed = vec![0i32; 64];
    seed[20] = 2_000_000;
    // Clip is inert here (m = 4 ⇒ cap = CLIP_ENERGY>>4 = 124,999,999), so
    // the kernel input is the seed itself and the hand law is exact.
    assert!(2_000_000 < (crate::aac_enc::sfb::CLIP_ENERGY_Q31 >> 4));

    // Discrimination proof (input property, not production behaviour): the
    // correct factor order and the swapped order give different envelopes.
    let correct_law = fpe_spread(&seed[..active], &lo_f[..active], &hi_f[..active]);
    let swapped_law = fpe_spread(&seed[..active], &hi_f[..active], &lo_f[..active]);
    for b in [18usize, 19, 21, 22, 23] {
        assert_ne!(
            correct_law[b], swapped_law[b],
            "band {b}: input must discriminate a hi/lo swap ({} vs {})",
            correct_law[b], swapped_law[b]
        );
    }

    let (tf, tq, _, _) =
        run_both_engines(&cfg, active, 4, false, WindowSequence::Long, 1, &seed, true);
    // Post-floor exact stored values from the hand law.
    //
    // **M5 re-record (owner movement disposition, 2026-12-01 — explicit owner
    // statement in the project conversation, recorded per the OD-4
    // precedent).** Law at this site: Q31 truncation vs FPE round at the
    // single `05` §7 boundary — the FPE floor stores `round(st/16)` where
    // Q31 stores `st >> 4`, so a band with `st mod 16 ≥ 8` sits exactly +1
    // above the Q31 image: 52010/16 = 3250.625 → 3251 (old 3250),
    // 308204/16 = 19262.75 → 19263 (old 19262), 7020/16 = 438.75 → 439
    // (old 438); bands with `st mod 16 < 8` are unchanged (833/16 = 52.0625
    // → 52, 2_000_000/16 = 125_000 exactly, 45925/16 = 2870.3125 → 2870).
    //
    // Old hand law and old assertion, retained verbatim:
    //   // Post-floor (>>4) exact stored values from the hand law:
    //   // band 18: 833>>4   = 52      band 21: 308204>>4 = 19262
    //   // band 19: 52010>>4 = 3250    band 22: 45925>>4  = 2870
    //   // band 20: seed     = 125000  band 23: 7020>>4   = 438
    //   assert_eq!(
    //       tf[0][18..=23],
    //       [52, 3250, 125_000, 19_262, 2870, 438],
    //       "direction-asymmetric stored thresholds through the production mirror"
    //   );
    assert_eq!(
        tf[0][18..=23],
        [52, 3_251, 125_000, 19_263, 2_870, 439],
        "direction-asymmetric stored thresholds through the production mirror \
         (FPE round(st/16) at the §7 boundary)"
    );
    // Per-band FPE−Q31 deltas: +1 exactly on the `st mod 16 ≥ 8` bands
    // (19, 21, 23), 0 elsewhere.
    //
    // Old assertion, retained verbatim:
    //   assert_eq!(
    //       tf[0][18..=23],
    //       tq[0][18..=23],
    //       "this pattern isolates factor order, not the floor/round difference"
    //   );
    for (i, b) in (18..=23usize).enumerate() {
        let want_d = [0i64, 1, 0, 1, 0, 1][i];
        assert_eq!(
            tf[0][b] as i64 - tq[0][b] as i64,
            want_d,
            "band {b}: FPE−Q31 = {want_d} per the §7 round-vs-shift law"
        );
    }
}

// ---------------------------------------------------------------------------
// §8.3 Mirror characterization (FPE mirror vs Q31 composite)
// ---------------------------------------------------------------------------

/// Threshold pattern families of the §8.3 matrix (chain-exercising patterns
/// are required: a constant vector spreads to itself in both engines, §5.6,
/// which is why the earlier `max |Δ| = 0` matrix measured nothing).
const PATTERN_NAMES: [&str; 8] = [
    "zeros",
    "above-cap constant",
    "lcg",
    "below-cap constant",
    "top-band impulse",
    "decreasing ramp",
    "increasing ramp",
    "knife-edge pair",
];

fn matrix_pattern(idx: usize, active: usize, clip_cap_stored: i32) -> Vec<i32> {
    (0..active)
        .map(|b| match idx {
            0 => 0,
            1 => clip_cap_stored.saturating_mul(2),
            2 => (b as i32 * 37 + 11) % 2000,
            3 => 1000,
            4 => {
                if b + 1 == active {
                    1008
                } else {
                    0
                }
            }
            5 => (active as i32 - b as i32) * 1000,
            6 => (b as i32 + 1) * 1000,
            7 => {
                if b == 0 {
                    1000
                } else if b + 1 == active {
                    996
                } else {
                    0
                }
            }
            _ => unreachable!("pattern index"),
        })
        .collect()
}

/// Per-class realized statistics (recorded, not a tolerance).
#[derive(Default)]
struct ClassStats {
    cases: usize,
    max_abs: i64,
    max_abs_tag: String,
    bands_positive: usize,
    bands_negative: usize,
    cases_nonzero: usize,
    /// Chain-length census over |Δ| buckets: 0, 1..=2, 3..=5, 6..=10, >10.
    census: [usize; 5],
}

impl ClassStats {
    fn record(&mut self, tag: String, deltas: &[i64]) {
        self.cases += 1;
        let mut worst: i64 = 0;
        for &d in deltas {
            let a = d.abs();
            if a > 0 {
                self.cases_nonzero += 1;
                if d > 0 {
                    self.bands_positive += 1;
                } else {
                    self.bands_negative += 1;
                }
            }
            self.census[match a {
                0 => 0,
                1..=2 => 1,
                3..=5 => 2,
                6..=10 => 3,
                _ => 4,
            }] += 1;
            worst = worst.max(a);
        }
        if worst > self.max_abs {
            self.max_abs = worst;
            self.max_abs_tag = tag;
        }
    }
}

/// Realized-maxima bounds (post-floor stored LSB), derived from the
/// measurement this test performs. They are **characterization bounds, not
/// tolerances**: no gate, threshold or audit tolerance is read or changed
/// here.
///
/// Recorded realization (reference platform, this commit — 7,680 cases,
/// 440,640 band comparisons):
///
/// | class | cases | realized max abs Δ | positive bands | negative bands | census [0, 1..=2, 3..=5, 6..=10, >10] |
/// |---|---|---|---|---|---|
/// | LFE (pure spreading) | 3,840 | **1 LSB** (unchanged) | pre-M5 3,228 → M5 **88,428** | 0 | pre-M5 `[217092, 3228, 0, 0, 0]` → M5 `[131892, 88428, 0, 0, 0]` |
/// | non-LFE (after pre-echo) | 3,840 | pre-M5 **1 LSB** → M5 **2 LSB** | pre-M5 2,303 → M5 **90,798** | 0 | pre-M5 `[218017, 2303, 0, 0, 0]` → M5 `[129522, 90798, 0, 0, 0]` |
///
/// A 1-LSB post-floor maximum was the pre-M5 expected scale: the §6.2
/// structural bound is ~12.2 LSB *pre-floor* at 48 kHz long, and the
/// delegated `>>4` PCM floor divided it, so no chain term larger than 1
/// survived into the stored lane. **M5 re-record (owner movement
/// disposition, 2026-12-01 — explicit owner statement in the project
/// conversation, recorded per the OD-4 precedent; re-characterized in place
/// per the M4.5 precedent):** the float floor stores `round(max(T_f/16,
/// pcm_f·2^(∓es)))` at the single `05` §7 boundary where the Q31 `>>4`
/// truncated, so an M4.4 pre-floor +1 now survives into the stored lane:
/// the non-LFE realized maximum grows **1 → 2 LSB** (at `48000 Long a45
/// Long m0 decreasing ramp v1`, census `[129522, 90798, 0, 0, 0]`) and the
/// LFE maximum stays at 1 LSB with its census shifted into the 1..=2 bucket.
/// Old values are retained in this table. The pre-floor chain structure is
/// asserted exactly by the §5.3/§5.4 kernel cases and by the §5.7 A/B/C
/// mirror cases instead.
// Bounds deliberately unchanged by the M5 re-record (no tripwire widening):
// both stay at 2, so the non-LFE recorded maximum now sits exactly at its
// bound and any drift beyond +2 fails both assertions below.
const REALIZED_MAX_BOUND_MARGIN: i64 = 1;
const REALIZED_LFE_BOUND: i64 = 1 + REALIZED_MAX_BOUND_MARGIN;
const REALIZED_NON_LFE_BOUND: i64 = 1 + REALIZED_MAX_BOUND_MARGIN;
const REALIZED_LFE_RECORDED: i64 = 1;
// Old recorded value, retained verbatim: const REALIZED_NON_LFE_RECORDED: i64 = 1;
const REALIZED_NON_LFE_RECORDED: i64 = 2;

/// **§8.3 mirror characterization matrix** (Gate 10 H-1: the previous
/// version used one config, one `active`, two sequences and three seeds and
/// measured `max |Δ| = 0`, so its `max_abs <= 20` assertion was vacuous).
///
/// Matrix implemented: both rates (48 kHz, 44.1 kHz) × long/short ×
/// `active` full and half+1 × all four sequences × an `m` sweep over the
/// proven clip range × eight threshold patterns (including the
/// chain-exercising top-band impulse, ramps and knife-edge pair) × three
/// pre-echo variants (fresh / driven / reset) × LFE on/off.
///
/// Recorded per class (LFE lane = pure spreading, non-LFE lane = after the
/// delegated pre-echo control): case count, realized maximum |Δ| with its
/// case tag, positive/negative band counts (the winner-flip/attenuation
/// census), the number of cases with nonzero divergence, and a
/// chain-length census over |Δ| buckets. The spread lane is asserted
/// bit-exact in every case (D5).
#[test]
fn m44_mirror_characterization_matrix_realized_maxima() {
    use crate::aac_enc::fpe::thresholds::advance_thresholds as mirror;
    use crate::aac_enc::psy::advance_thresholds as q31;
    let mut lfe = ClassStats::default();
    let mut non_lfe = ClassStats::default();
    let mut expected_cases = 0usize;
    let mut spread_mismatches = 0usize;
    let mut chain_cases = 0usize;

    for rate in [48000u32, 44100] {
        for kind in [BlockKind::Long, BlockKind::Short] {
            let cfg = SfbConfig::new(rate, kind, 96000, 19293, true, true).unwrap();
            let full = cfg.sfb_active();
            let is_short = kind == BlockKind::Short;
            let clip_stored = if is_short {
                crate::aac_enc::sfb::CLIP_ENERGY_Q31 >> 6
            } else {
                crate::aac_enc::sfb::CLIP_ENERGY_Q31
            };
            let n_win = if is_short { 8 } else { 1 };
            // Window length = the configuration's SFB count, exactly as the
            // engine allocates its threshold windows: the delegated
            // `PreEchoState::control` copies `thr.len()` bands into its
            // 51-entry `prev`, so a 64-band synthetic window would exceed
            // `MAX_SFB` (production never does that).
            let total = cfg.pcm_quant_q31().len();
            assert!(total <= 51, "MAX_SFB bound at {rate} {kind:?}");
            for active in [full, (full / 2 + 1).max(1)] {
                assert!(active <= total, "active bands fit the window");
                for seq in [
                    WindowSequence::Long,
                    WindowSequence::Start,
                    WindowSequence::Stop,
                    WindowSequence::Short,
                ] {
                    for m in [-3i32, 0, 4, 12, 17] {
                        for pat in 0..PATTERN_NAMES.len() {
                            for variant in 0..3 {
                                for is_lfe in [false, true] {
                                    let mut seed = matrix_pattern(pat, active, clip_stored);
                                    seed.resize(total, 0);
                                    let mut pre_f =
                                        FpePreEchoState::new_from_stored_pcm(cfg.pcm_quant_q31());
                                    let mut pre_q = PreEchoState::new(cfg.pcm_quant_q31());
                                    // Pre-echo variants: 0 = fresh, 1 = driven
                                    // (one prior frame at the same scale and
                                    // sequence), 2 = reset (one prior STOP
                                    // transition, which disables the control so
                                    // the next frame only memorizes).
                                    if variant == 1 || variant == 2 {
                                        let warm_seq = if variant == 1 {
                                            seq
                                        } else {
                                            WindowSequence::Stop
                                        };
                                        let mut tf = vec![vec![300i32; total]; n_win];
                                        let mut tq = vec![vec![300i32; total]; n_win];
                                        let mut sf = vec![vec![300i32; total]; n_win];
                                        let mut sq = vec![vec![300i32; total]; n_win];
                                        let en = vec![vec![300i32; total]; n_win];
                                        mirror(
                                            &mut pre_f, &mut tf, &mut sf, &en, &cfg, active, m,
                                            is_short, warm_seq, is_lfe,
                                        );
                                        q31(
                                            &mut pre_q, &mut tq, &mut sq, &en, &cfg, active, m,
                                            is_short, warm_seq, is_lfe,
                                        );
                                    }
                                    let mut tf = vec![seed.clone(); n_win];
                                    let mut tq = vec![seed.clone(); n_win];
                                    let mut sf = vec![vec![300i32; total]; n_win];
                                    let mut sq = vec![vec![300i32; total]; n_win];
                                    let en = vec![vec![300i32; total]; n_win];
                                    mirror(
                                        &mut pre_f, &mut tf, &mut sf, &en, &cfg, active, m,
                                        is_short, seq, is_lfe,
                                    );
                                    q31(
                                        &mut pre_q, &mut tq, &mut sq, &en, &cfg, active, m,
                                        is_short, seq, is_lfe,
                                    );
                                    if sf != sq {
                                        spread_mismatches += 1;
                                    }
                                    let mut deltas = Vec::with_capacity(active * n_win);
                                    for w in 0..n_win {
                                        for b in 0..active {
                                            deltas.push(tf[w][b] as i64 - tq[w][b] as i64);
                                        }
                                    }
                                    let tag = format!(
                                        "{rate} {kind:?} a{active} {seq:?} m{m} {} v{variant}",
                                        PATTERN_NAMES[pat]
                                    );
                                    if is_lfe {
                                        lfe.record(tag, &deltas);
                                    } else {
                                        non_lfe.record(tag, &deltas);
                                    }
                                    expected_cases += 1;
                                    if pat == 4 || pat == 7 {
                                        chain_cases += 1;
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    // Matrix size floor (no silent coverage loss).
    assert_eq!(
        expected_cases,
        2 * 2 * 2 * 4 * 5 * 8 * 3 * 2,
        "§8.3 matrix case count"
    );
    assert_eq!(lfe.cases + non_lfe.cases, expected_cases);
    assert_eq!(
        spread_mismatches, 0,
        "spread lane must be bit-exact in every matrix case (D5)"
    );
    // Non-vacuity (H-1): the chain patterns must actually diverge, so the
    // realized maxima below measure something instead of trivially passing.
    assert_eq!(
        chain_cases,
        expected_cases / 4,
        "chain-pattern share (2 of 8 patterns)"
    );
    assert!(
        lfe.cases_nonzero > 0 && non_lfe.cases_nonzero > 0,
        "chain patterns must produce nonzero divergence in both classes \
         (LFE {} of {}, non-LFE {} of {})",
        lfe.cases_nonzero,
        lfe.cases,
        non_lfe.cases_nonzero,
        non_lfe.cases
    );

    // Realized maxima, per class, within the measured bound + margin.
    assert_eq!(
        lfe.max_abs, REALIZED_LFE_RECORDED,
        "LFE realized maximum is a recorded value, not a bound: any drift \
         (at `{}`, census {:?}) must be re-recorded deliberately",
        lfe.max_abs_tag, lfe.census
    );
    assert_eq!(
        non_lfe.max_abs, REALIZED_NON_LFE_RECORDED,
        "non-LFE realized maximum is a recorded value, not a bound: any drift \
         (at `{}`, census {:?}) must be re-recorded deliberately",
        non_lfe.max_abs_tag, non_lfe.census
    );
    assert!(
        lfe.max_abs <= REALIZED_LFE_BOUND,
        "LFE realized max |Δ| = {} LSB at `{}` exceeds the recorded bound {} \
         (cases {}, positive bands {}, negative bands {}, nonzero cases {}, \
         census {:?})",
        lfe.max_abs,
        lfe.max_abs_tag,
        REALIZED_LFE_BOUND,
        lfe.cases,
        lfe.bands_positive,
        lfe.bands_negative,
        lfe.cases_nonzero,
        lfe.census,
    );
    assert!(
        non_lfe.max_abs <= REALIZED_NON_LFE_BOUND,
        "non-LFE realized max |Δ| = {} LSB at `{}` exceeds the recorded bound {} \
         (cases {}, positive bands {}, negative bands {}, nonzero cases {}, \
         census {:?}, LFE max {})",
        non_lfe.max_abs,
        non_lfe.max_abs_tag,
        REALIZED_NON_LFE_BOUND,
        non_lfe.cases,
        non_lfe.bands_positive,
        non_lfe.bands_negative,
        non_lfe.cases_nonzero,
        non_lfe.census,
        lfe.max_abs,
    );
}

// ---------------------------------------------------------------------------
// §8.7 Integration and state tests
// ---------------------------------------------------------------------------

/// Multi-frame differential accounting exact; consecutive-frames law;
/// no new persistent scratch (mirror uses fixed [f64; 64] per window).
#[test]
fn m44_integration_multi_frame_accounting_exact() {
    use crate::aac_enc::fpe::thresholds::advance_thresholds as mirror;
    let cfg = SfbConfig::new(48000, BlockKind::Long, 96000, 19293, true, true).unwrap();
    let active = 10;
    let mut pre = FpePreEchoState::new_from_stored_pcm(cfg.pcm_quant_q31());
    let mut thr = vec![vec![1000i32; 64]; 1];
    let mut spread = vec![vec![500i32; 64]; 1];
    let energies = vec![vec![500i32; 64]; 1];
    let _ = test_hooks::take_advance_calls();
    let _ = test_hooks::take_spreading_f_calls();
    for _ in 0..3 {
        mirror(
            &mut pre,
            &mut thr,
            &mut spread,
            &energies,
            &cfg,
            active,
            12,
            false,
            WindowSequence::Long,
            false,
        );
    }
    assert_eq!(test_hooks::take_advance_calls(), 3);
    assert_eq!(test_hooks::take_spreading_f_calls(), 3);
}

/// Input provenance: spreading consumes the stored post-clip lane
/// (no access to fraction energies); inactive tail passes through to the
/// delegated PCM floor exactly as in Q31 (M4.3 pattern: tail equals the
/// Q31 composite tail, not the poison value).
#[test]
fn m44_integration_input_provenance_and_inactive_tail() {
    use crate::aac_enc::fpe::thresholds::advance_thresholds as mirror;
    use crate::aac_enc::psy::advance_thresholds as q31;
    let cfg = SfbConfig::new(48000, BlockKind::Long, 96000, 19293, true, true).unwrap();
    let active = 10;
    let total = 64;
    let mut pre = FpePreEchoState::new_from_stored_pcm(cfg.pcm_quant_q31());
    let mut thr = vec![vec![0i32; total]; 1];
    for b in 0..total {
        thr[0][b] = if b < active { 5000 } else { -12345 };
    }
    let mut spread = vec![vec![0i32; total]; 1];
    let energies = vec![vec![0i32; total]; 1];
    mirror(
        &mut pre,
        &mut thr,
        &mut spread,
        &energies,
        &cfg,
        active,
        12,
        false,
        WindowSequence::Long,
        true,
    );
    // Q31 composite on identical state: inactive tail handling identical.
    let mut pre_q = PreEchoState::new(cfg.pcm_quant_q31());
    let mut thr_q = vec![vec![0i32; total]; 1];
    for b in 0..total {
        thr_q[0][b] = if b < active { 5000 } else { -12345 };
    }
    let mut spread_q = vec![vec![0i32; total]; 1];
    q31(
        &mut pre_q,
        &mut thr_q,
        &mut spread_q,
        &energies,
        &cfg,
        active,
        12,
        false,
        WindowSequence::Long,
        true,
    );
    for b in active..total {
        assert_eq!(
            thr[0][b], thr_q[0][b],
            "inactive tail band {b} == Q31 composite"
        );
    }
    assert_eq!(spread, spread_q, "spread lane identical");
}

/// Determinism: double-run byte-identity of the mirror advance.
#[test]
fn m44_integration_deterministic_double_run() {
    use crate::aac_enc::fpe::thresholds::advance_thresholds as mirror;
    let cfg = SfbConfig::new(48000, BlockKind::Long, 96000, 19293, true, true).unwrap();
    let active = 20;
    let seed: Vec<i32> = (0..64).map(|i| (i as i32 * 7919 + 13) % 5000).collect();
    let run = || {
        let mut pre = FpePreEchoState::new_from_stored_pcm(cfg.pcm_quant_q31());
        let mut thr = vec![seed.clone()];
        let mut spread = vec![vec![300i32; 64]];
        let en = vec![vec![300i32; 64]];
        mirror(
            &mut pre,
            &mut thr,
            &mut spread,
            &en,
            &cfg,
            active,
            12,
            false,
            WindowSequence::Long,
            false,
        );
        (thr, spread)
    };
    assert_eq!(run(), run());
}
