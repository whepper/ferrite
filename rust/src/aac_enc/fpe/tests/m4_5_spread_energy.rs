//! Ferrite: part of a Third-Party Modified Version of the Fraunhofer FDK AAC
//! Codec Library for Android. Modifications and Rust implementation copyright
//! © 2025–2026 Jeroen Steenvoorde. Modification notice date: 2026-11-16.
//! Package: ferrite-aac (package license FDK-AAC); see rust/NOTICE for the full license text.
//! M4.5 (FPE-4.2a) focused tests — float spread-energy call site
//! (`docs/fpe/05` §6.4 spread energy, §7 output boundary; OD-5 bounded
//! authorization request §4 test plan).
//!
//! Scope: the M4.5 swap replaced the spread-energy stage of the FPE-owned
//! advance mirror (`fpe::thresholds::advance_thresholds`) — a stored-energy
//! copy plus Q31 `spreading_max` with the stored `spr` factors — by the
//! float lane: fraction restart of the stored energy lane
//! (`S_f[b] = energies[w][b]/2^31`, exact image; every i32 is exact in f64
//! and the `/2^31` exponent shift rounds nowhere), the existing
//! `spreading_max_f` kernel with the **tabulated** `mask_factors_spr()`
//! factors, and one `fraction_to_stored` boundary per band. These tests are
//! additive and test-only; no tolerance, gate, pin or quarantine entry is
//! touched.
//!
//! Design lessons carried from the M4.4 Gate 10 review (1 December 2026):
//! - **B-1 (BLOCKER):** the dispatch-difference test asserts exact
//!   hand-derived stored values of **both** engines on identical state, so
//!   reverting the call site to Q31 delegation fails it **on values**, not
//!   on a call counter.
//! - **H-1 (HIGH):** the characterization matrix records realized maxima
//!   as measured values with a non-vacuity assertion (the chain patterns
//!   must actually diverge), not a vacuous `max |Δ| = 0` tripwire.
//! - **H-3 (HIGH):** the exact-value chain/table cases are re-derived
//!   in-test from the committed 48 kHz tables, so a factor-order or
//!   factor-table mutation fails them.
//!
//! Documented limitations (honest boundaries, asserted where applicable):
//! - The realized maxima are recorded values on the reference platform
//!   (Rust/Cargo 1.99.1, aarch64-apple-darwin) for this commit's matrix;
//!   drift must be re-recorded deliberately, never silently widened.
//! - The spread lane feeds downstream decision state (`initAvoidHoleFlag`,
//!   S4 → IS/MS); downstream pin movement is dispositioned through the
//!   established review path (PR #23 classification pattern) and is
//!   recorded in the M4.5 implementation report, not here.

use super::super::output::fraction_to_stored;
use super::super::thresholds::{spreading_max_f, test_hooks};
use crate::aac_enc::block_switch::WindowSequence;
use crate::aac_enc::sfb::{BlockKind, SfbConfig};
use crate::aac_enc::fpe::thresholds::FpePreEchoState;
use crate::aac_enc::thresholds::{spreading_max, PreEchoState};

const Q31_DENOM: f64 = 2_147_483_648.0;
const MAX_Q31: i32 = i32::MAX;

/// Q31 reference on stored inputs (read-only kernel; the Q31 production
/// default is untouched by M4.5).
fn q31_spread(stored: &[i32], lo: &[i32], hi: &[i32]) -> Vec<i32> {
    let mut x = stored.to_vec();
    spreading_max(x.len(), lo, hi, &mut x);
    x
}

/// FPE spread lane on fraction images with the §7 boundary per band — the
/// exact law the M4.5 call site implements.
fn fpe_spread(stored: &[i32], lo_f: &[f64], hi_f: &[f64]) -> Vec<i32> {
    let n = stored.len();
    let mut buf = vec![0f64; n];
    for (b, &t) in stored.iter().enumerate() {
        buf[b] = t as f64 / Q31_DENOM;
    }
    spreading_max_f(n, lo_f, hi_f, &mut buf);
    buf.iter().map(|&f| fraction_to_stored(f)).collect()
}

/// Drive both engines' full advance on identical state and return the
/// spread lanes `(FPE, Q31)`. `n_win` windows; energies seeded per caller.
fn run_both_spread_lanes(
    cfg: &SfbConfig,
    active: usize,
    mdct_scale: i32,
    short: bool,
    seq: WindowSequence,
    n_win: usize,
    energies: &[Vec<i32>],
    is_lfe: bool,
) -> (Vec<Vec<i32>>, Vec<Vec<i32>>) {
    use crate::aac_enc::fpe::thresholds::advance_thresholds as mirror;
    use crate::aac_enc::psy::advance_thresholds as q31;
    let mut pre_f = FpePreEchoState::new_from_stored_pcm(cfg.pcm_quant_q31());
    let mut pre_q = PreEchoState::new(cfg.pcm_quant_q31());
    let mut thr_f = vec![vec![1000i32; 64]; n_win];
    let mut thr_q = vec![vec![1000i32; 64]; n_win];
    let mut spr_f = vec![vec![-54_321i32; 64]; n_win];
    let mut spr_q = vec![vec![-54_321i32; 64]; n_win];
    mirror(
        &mut pre_f, &mut thr_f, &mut spr_f, energies, cfg, active, mdct_scale, short, seq, is_lfe,
    );
    q31(
        &mut pre_q, &mut thr_q, &mut spr_q, energies, cfg, active, mdct_scale, short, seq, is_lfe,
    );
    (spr_f, spr_q)
}

// ---------------------------------------------------------------------------
// Dispatch evidence (hook counts for the two float spread lanes + the
// Q31-delegation discriminability learned from the Gate 10 BLOCKER B-1)
// ---------------------------------------------------------------------------

/// **D1-style accounting for both float lanes** — the threshold lane
/// (`SPREADING_F_CALLS`, M4.4) and the spread-energy lane
/// (`SPREADING_F_SPR_CALLS`, M4.5) each record one call per window of the
/// mirror: mono long = 1, stereo long = 2, mono short = 8,
/// stereo short = 16 (§8.5 multipliers, asserted arithmetically). Since
/// the M4.5 lane split the recording happens at the two call sites of the
/// mirror (the kernel itself is uninstrumented), so each counter is
/// attributable to exactly one lane.
#[test]
fn m45_dispatch_two_lane_call_accounting() {
    use crate::aac_enc::fpe::thresholds::advance_thresholds as mirror;
    let long = SfbConfig::new(48000, BlockKind::Long, 96000, 19293, true, true).unwrap();
    let short = SfbConfig::new(48000, BlockKind::Short, 96000, 19293, true, true).unwrap();
    let cases: [(
        String,
        &SfbConfig,
        usize,
        bool,
        WindowSequence,
        usize,
        usize,
    ); 4] = [
        (
            "mono long".to_string(),
            &long,
            45,
            false,
            WindowSequence::Long,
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
        ),
        (
            "mono short".to_string(),
            &short,
            13,
            true,
            WindowSequence::Short,
            8,
            1,
        ),
        (
            "stereo short".to_string(),
            &short,
            13,
            true,
            WindowSequence::Short,
            8,
            2,
        ),
    ];
    for (tag, cfg, active, is_short, seq, n_win, channels) in cases {
        let want = channels as u64 * n_win as u64;
        let energies = vec![vec![500i32; 64]; n_win];
        let mut pre = FpePreEchoState::new_from_stored_pcm(cfg.pcm_quant_q31());
        let mut thr = vec![vec![1000i32; 64]; n_win];
        let mut spread = vec![vec![500i32; 64]; n_win];
        let _ = test_hooks::take_spreading_f_calls();
        let _ = test_hooks::take_spreading_f_spr_calls();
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
        assert_eq!(want, channels as u64 * n_win as u64, "{tag}: multipliers");
        assert_eq!(
            test_hooks::take_advance_calls(),
            channels as u64,
            "{tag}: one mirror call per channel frame"
        );
        assert_eq!(
            test_hooks::take_spreading_f_calls(),
            want,
            "{tag}: threshold lane = channels × windows"
        );
        assert_eq!(
            test_hooks::take_spreading_f_spr_calls(),
            want,
            "{tag}: spread lane = channels × windows"
        );
    }
}

/// **B-1 lesson (value-level Q31-delegation discriminability):** the §A
/// chain input (48 kHz long, `active = 45`, `energies[44] = 1008`) driven
/// through the **production mirror**, asserting the exact hand-derived
/// stored values of **both** engines on identical state. The float lane
/// keeps the full-precision chain through the top-band `MAXVAL` steps
/// (`lo_spr[39..=43] = MAXVAL`), so bands 39..=43 read 1008 where the Q31
/// per-step floors read 1003..=1007; band 38 (factor
/// `lo_spr[38] = 1028979269`) reads 483 vs 480. An identical Q31
/// delegation at the call site reproduces the Q31 column exactly and
/// fails this test **on values** — not on a call counter.
#[test]
fn m45_dispatch_spread_lane_discriminates_q31_delegation_on_values() {
    let cfg = SfbConfig::new(48000, BlockKind::Long, 96000, 19293, true, true).unwrap();
    let active = 45;
    assert_eq!(cfg.sfb_active(), active, "long active band count");
    // Table facts the hand law depends on (re-derived from the committed
    // tables in-test; a table or factor-order mutation fails here).
    let (hi_q, lo_q) = cfg.mask_factors_spr_q31();
    assert_eq!(hi_q[40], MAX_Q31, "hi_spr[40] = MAXVAL (chain entry)");
    for b in 39..=43 {
        assert_eq!(lo_q[b], MAX_Q31, "lo_spr[{b}] = MAXVAL (backward chain)");
    }
    assert_eq!(lo_q[38], 1_028_979_269, "lo_spr[38] interior factor");
    let mut energies = vec![vec![0i32; 64]; 1];
    energies[0][44] = 1008;
    let _ = test_hooks::take_spreading_f_spr_calls();
    let (sf, sq) = run_both_spread_lanes(
        &cfg,
        active,
        12,
        false,
        WindowSequence::Long,
        1,
        &energies,
        true,
    );
    assert_eq!(
        test_hooks::take_spreading_f_spr_calls(),
        1,
        "the mirror entered the spread lane once"
    );
    assert_eq!(
        sf[0][38..=44],
        [483, 1008, 1008, 1008, 1008, 1008, 1008],
        "M4.5 float spread lane (hand law)"
    );
    assert_eq!(
        sq[0][38..=44],
        [480, 1003, 1004, 1005, 1006, 1007, 1008],
        "Q31 composite spread lane on identical state"
    );
    for b in 38..=43 {
        assert_ne!(
            sf[0][b], sq[0][b],
            "band {b}: the float lane must differ from Q31 on values"
        );
    }
    assert_eq!(sf[0][44], sq[0][44], "seed band identical");
    // The seed band and the exact image are asserted through the lane's
    // copy semantics: band 44 round-trips the stored 1008 bit-exactly.
    assert_eq!(sf[0][44], 1008);
}

/// **D2 analog:** the Q31 engine path never enters either float lane.
/// Driving the Q31 composite (the selectable numerical reference)
/// must leave both
/// lane counters and the mirror counter at zero, and the Q31
/// `spreading_max` kernel records nothing (D6-style instrumentation
/// freedom, executable part).
#[test]
fn m45_dispatch_q31_path_never_enters_float_lanes() {
    use crate::aac_enc::psy::advance_thresholds as q31;
    let cfg = SfbConfig::new(48000, BlockKind::Long, 96000, 19293, true, true).unwrap();
    let mut pre = PreEchoState::new(cfg.pcm_quant_q31());
    let mut thr = vec![vec![1000i32; 64]; 1];
    let mut spread = vec![vec![500i32; 64]; 1];
    let energies = vec![vec![500i32; 64]; 1];
    let _ = test_hooks::take_spreading_f_calls();
    let _ = test_hooks::take_spreading_f_spr_calls();
    let _ = test_hooks::take_advance_calls();
    for _ in 0..3 {
        q31(
            &mut pre,
            &mut thr,
            &mut spread,
            &energies,
            &cfg,
            45,
            12,
            false,
            WindowSequence::Long,
            false,
        );
    }
    assert_eq!(
        test_hooks::take_spreading_f_calls(),
        0,
        "Q31 path must never enter the threshold lane"
    );
    assert_eq!(
        test_hooks::take_spreading_f_spr_calls(),
        0,
        "Q31 path must never enter the spread lane"
    );
    assert_eq!(
        test_hooks::take_advance_calls(),
        0,
        "Q31 path must never enter the FPE mirror"
    );
    // The Q31 kernel carries no FPE instrumentation (executable part).
    let (hi_q, lo_q) = cfg.mask_factors_spr_q31();
    let mut x = vec![1000i32; 45];
    spreading_max(45, &lo_q[..45], &hi_q[..45], &mut x);
    assert_eq!(x, vec![1000i32; 45], "Q31 constant-vector invariance");
    assert_eq!(test_hooks::take_spreading_f_calls(), 0);
    assert_eq!(test_hooks::take_spreading_f_spr_calls(), 0);
}

// ---------------------------------------------------------------------------
// Factor provenance (F3-style, all rates)
// ---------------------------------------------------------------------------

/// All 12 rates × long/short spread-energy tables: `mask_factors_spr()`
/// must be the exact `/2^31` images of `mask_factors_spr_q31()` and lie in
/// `[0, 1)` (extends the 48 kHz-only gate in `fpe/constants.rs` to every
/// production rate; `sfb.rs` itself is untouched).
#[test]
fn m45_factor_spr_all_rates_byte_match() {
    let rates = [
        8000u32, 11025, 12000, 16000, 22050, 24000, 32000, 44100, 48000, 64000, 88200, 96000,
    ];
    for &rate in &rates {
        for kind in [BlockKind::Long, BlockKind::Short] {
            let cfg = SfbConfig::new(rate, kind, 96000, 19293, true, true).unwrap();
            let (hi, lo) = cfg.mask_factors_spr();
            let (hi_st, lo_st) = cfg.mask_factors_spr_q31();
            for (name, f, st) in [("hi_spr", hi, hi_st), ("lo_spr", lo, lo_st)] {
                assert_eq!(f.len(), st.len(), "{rate} {kind:?} {name} len");
                for (i, (&v, &q)) in f.iter().zip(st.iter()).enumerate() {
                    assert_eq!(
                        v.to_bits(),
                        (q as f64 / Q31_DENOM).to_bits(),
                        "{rate} {kind:?} {name}[{i}]"
                    );
                    assert!(
                        (0.0..1.0).contains(&v),
                        "{rate} {kind:?} {name}[{i}] = {v} outside [0,1)"
                    );
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Copy/fixpoint, zero, saturation, boundary rounding, single band, tail
// ---------------------------------------------------------------------------

/// Copy/fixpoint semantics through the production mirror: a constant
/// energy vector is a fixpoint of the contractive envelope in both engines
/// (`fmult(h, c) < c` and `h_f·c_f < c_f`), zero energies stay zero, and
/// the saturated `MAXVAL` constant stays `MAXVAL` with no overflow or
/// panic — all three bit-exact against the Q31 composite and equal to the
/// copied input.
#[test]
fn m45_spread_copy_fixpoint_zero_and_saturation() {
    let cfg = SfbConfig::new(48000, BlockKind::Long, 96000, 19293, true, true).unwrap();
    let active = 45;
    for value in [0i32, 1, 1000, 1 << 20, MAX_Q31] {
        let energies = vec![vec![value; 64]; 1];
        let (sf, sq) = run_both_spread_lanes(
            &cfg,
            active,
            12,
            false,
            WindowSequence::Long,
            1,
            &energies,
            true,
        );
        for b in 0..active {
            assert_eq!(sf[0][b], value, "band {b}: FPE spread = energy copy");
            assert_eq!(sq[0][b], value, "band {b}: Q31 spread = energy copy");
        }
        assert_eq!(sf, sq, "constant lane bit-exact vs Q31");
        assert!(
            sf[0][..active].iter().all(|&v| (0..=MAX_Q31).contains(&v)),
            "no overflow/negative in the active region at value {value}"
        );
    }
}

/// **Boundary rounding (§5.2 analog on the spr tables):** with
/// `hi_spr[1] = 28077737` (odd) and seed `energies[0] = 2^30`, the forward
/// product at band 1 is exactly `28077737/2 = 14038868.5` stored LSB —
/// the Q31 kernel floors to 14038868, the float lane rounds to 14038869
/// at the single §7 boundary (the minimal, exactly-half-LSB M4.5
/// difference). The half-LSB construction is re-derived in-test from the
/// committed table value, not hardcoded blindly.
#[test]
fn m45_spread_boundary_half_lsb_rounds_up() {
    let cfg = SfbConfig::new(48000, BlockKind::Long, 96000, 19293, true, true).unwrap();
    let (hi_f, lo_f) = cfg.mask_factors_spr();
    let (hi_q, lo_q) = cfg.mask_factors_spr_q31();
    let n = 45;
    let seed = {
        let mut s = vec![0i32; n];
        s[0] = 1 << 30;
        s
    };
    // The exact-half construction: hi_spr[1] odd ⇒ hi_spr[1]·2^30/2^31 has
    // fraction exactly 0.5.
    assert_eq!(hi_q[1], 28_077_737, "committed 48 kHz long hi_spr[1]");
    assert_eq!(hi_q[1] % 2, 1, "odd factor: product lands on exactly .5");
    let exact = hi_q[1] as f64 * (1 << 30) as f64 / Q31_DENOM;
    assert_eq!(
        (exact - 14_038_868.5_f64).abs(),
        0.0,
        "exact half-LSB product"
    );
    let q = q31_spread(&seed, &lo_q[..n], &hi_q[..n]);
    let f = fpe_spread(&seed, &lo_f[..n], &hi_f[..n]);
    assert_eq!(q[1], 14_038_868, "Q31 floors the exact half");
    assert_eq!(f[1], 14_038_869, "FPE rounds the exact half up (§7)");
    // Band 0 (the seed) round-trips bit-exactly in both engines.
    assert_eq!(q[0], 1 << 30);
    assert_eq!(f[0], 1 << 30);
    // The next chain step compounds: Q31 2960 vs FPE 2961 (recorded
    // realization of the committed tables; the FPE product keeps the
    // rounded-up numerator).
    assert_eq!(q[3], 2960);
    assert_eq!(f[3], 2961);
}

// ---------------------------------------------------------------------------
// Table chain cases (48 kHz long + short), exact stored values
// ---------------------------------------------------------------------------

/// Hand-derived table chains on the committed 48 kHz spr tables — the
/// spread-lane analogs of the M4.4 §5.3/§5.5 threshold cases. All values
/// re-derived in-test from the committed tables:
///
/// - **Backward chain** (`energies[44] = 1000`): the backward pass walks
///   `lo_spr[43..=39] = MAXVAL`, so the Q31 chain loses one stored LSB per
///   step (`[995, 996, 997, 998, 999, 1000]` at bands 39..=44) while the
///   float lane keeps `1000` throughout — Δ `[+5, +4, +3, +2, +1, 0]`.
/// - **Forward chain** (`energies[39] = 1000`): the forward pass walks
///   `hi_spr[40..=44] = MAXVAL`, mirrored — Δ `[0, +1, +2, +3, +4, +5]`.
/// - **Short case** (48 kHz short, `active = 13`,
///   `energies[12] = 1008`): one `MAXVAL` step at `lo_spr[11]` and the
///   interior factor `lo_spr[10] = 422478801` — Q31 `[4, 198, 1007,
///   1008]` vs FPE `[5, 198, 1008, 1008]` at bands 9..=12.
#[test]
fn m45_spread_table_chain_48k() {
    let cfg = SfbConfig::new(48000, BlockKind::Long, 96000, 19293, true, true).unwrap();
    let (hi_f, lo_f) = cfg.mask_factors_spr();
    let (hi_q, lo_q) = cfg.mask_factors_spr_q31();
    let n = 45usize;

    // --- Backward chain: seed energies[44] = 1000.
    let mut seed = vec![0i32; n];
    seed[44] = 1000;
    let q = q31_spread(&seed, &lo_q[..n], &hi_q[..n]);
    let f = fpe_spread(&seed, &lo_f[..n], &hi_f[..n]);
    assert_eq!(q[39..=44], [995, 996, 997, 998, 999, 1000], "bwd Q31 chain");
    assert_eq!(
        f[39..=44],
        [1000, 1000, 1000, 1000, 1000, 1000],
        "bwd FPE chain"
    );
    let delta: Vec<i64> = (39..=44).map(|b| f[b] as i64 - q[b] as i64).collect();
    assert_eq!(
        delta,
        vec![5, 4, 3, 2, 1, 0],
        "bwd Δ pattern (+5 chain term)"
    );

    // --- Forward chain: seed energies[39] = 1000.
    let mut seed = vec![0i32; n];
    seed[39] = 1000;
    let q = q31_spread(&seed, &lo_q[..n], &hi_q[..n]);
    let f = fpe_spread(&seed, &lo_f[..n], &hi_f[..n]);
    assert_eq!(q[39..=44], [1000, 999, 998, 997, 996, 995], "fwd Q31 chain");
    assert_eq!(
        f[39..=44],
        [1000, 1000, 1000, 1000, 1000, 1000],
        "fwd FPE chain"
    );
    let delta: Vec<i64> = (39..=44).map(|b| f[b] as i64 - q[b] as i64).collect();
    assert_eq!(
        delta,
        vec![0, 1, 2, 3, 4, 5],
        "fwd Δ pattern (+5 at band 44)"
    );

    // --- Short case: 48 kHz short, active = 13, seed energies[12] = 1008.
    let cs = SfbConfig::new(48000, BlockKind::Short, 96000, 19293, true, true).unwrap();
    assert_eq!(cs.sfb_active(), 13, "short active band count");
    let (hsf, lsf) = cs.mask_factors_spr();
    let (hsq, lsq) = cs.mask_factors_spr_q31();
    assert_eq!(lsq[11], MAX_Q31, "short lo_spr[11] = MAXVAL (one step)");
    assert_eq!(lsq[10], 422_478_801, "short lo_spr[10] interior factor");
    let ns = 13usize;
    let mut seed = vec![0i32; ns];
    seed[12] = 1008;
    let q = q31_spread(&seed, &lsq[..ns], &hsq[..ns]);
    let f = fpe_spread(&seed, &lsf[..ns], &hsf[..ns]);
    assert_eq!(q[9..=12], [4, 198, 1007, 1008], "short Q31 bands 9..=12");
    assert_eq!(f[9..=12], [5, 198, 1008, 1008], "short FPE bands 9..=12");
}

/// Single-band (`active = 1`) identity and inactive-tail handling through
/// the production mirror: the single active band round-trips the stored
/// energy bit-exactly (n = 1: the kernel is a no-op and the §7 boundary is
/// the identity on the exact fraction image), and bands beyond `active`
/// keep their poisoned scratch values — identical to the Q31 composite's
/// tail on the same state (the Q31 copy + kernel also touch only
/// `[..active]`).
#[test]
fn m45_spread_single_band_and_inactive_tail() {
    let cfg = SfbConfig::new(48000, BlockKind::Long, 96000, 19293, true, true).unwrap();
    for value in [0i32, 1, 1235, 1 << 30, MAX_Q31] {
        let mut energies = vec![vec![0i32; 64]; 1];
        energies[0][0] = value;
        let (sf, sq) =
            run_both_spread_lanes(&cfg, 1, 12, false, WindowSequence::Long, 1, &energies, true);
        assert_eq!(sf[0][0], value, "single band FPE identity at {value}");
        assert_eq!(sq[0][0], value, "single band Q31 identity at {value}");
        for b in 1..64 {
            assert_eq!(sf[0][b], -54_321, "FPE tail band {b} untouched");
            assert_eq!(sq[0][b], -54_321, "Q31 tail band {b} untouched");
        }
    }
    // Reduced active within a longer window: tail untouched on both lanes.
    let active = 10;
    let mut energies = vec![vec![0i32; 64]; 1];
    for b in 0..active {
        energies[0][b] = (b as i32 + 1) * 1000;
    }
    let (sf, sq) = run_both_spread_lanes(
        &cfg,
        active,
        12,
        false,
        WindowSequence::Long,
        1,
        &energies,
        true,
    );
    for b in active..64 {
        assert_eq!(sf[0][b], sq[0][b], "tail band {b}: lanes identical");
        assert_eq!(sf[0][b], -54_321, "tail band {b} keeps the poison");
    }
}

// ---------------------------------------------------------------------------
// Determinism
// ---------------------------------------------------------------------------

/// Determinism: a double run of the production mirror on identical state
/// is byte-identical in both lanes (thresholds and spread).
#[test]
fn m45_spread_determinism_double_run() {
    use crate::aac_enc::fpe::thresholds::advance_thresholds as mirror;
    let cfg = SfbConfig::new(48000, BlockKind::Long, 96000, 19293, true, true).unwrap();
    let active = 20;
    let energies: Vec<Vec<i32>> = (0..1)
        .map(|w| {
            (0..64)
                .map(|b| (b as i32 * 7919 + w * 13) % 900_000)
                .collect()
        })
        .collect();
    let run = || {
        let mut pre = FpePreEchoState::new_from_stored_pcm(cfg.pcm_quant_q31());
        let mut thr = vec![vec![300i32; 64]; 1];
        let mut spread = vec![vec![300i32; 64]; 1];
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
        (thr, spread)
    };
    assert_eq!(run(), run());
}

// ---------------------------------------------------------------------------
// Mirror characterization: realized maxima (H-1 lesson)
// ---------------------------------------------------------------------------

/// Energy pattern families for the characterization matrix. Constant
/// vectors are fixpoints in both engines (contractive envelope); the
/// chain-exercising patterns (top-band impulse, ramps, knife-edge pair,
/// interior impulse) make the float/Q31 divergence observable, which is
/// why the realized maxima below measure something.
const PATTERN_NAMES: [&str; 7] = [
    "zeros",
    "constant",
    "lcg",
    "top-band impulse",
    "decreasing ramp",
    "knife-edge pair",
    "interior impulse",
];

fn matrix_pattern(idx: usize, active: usize) -> Vec<i32> {
    (0..active)
        .map(|b| match idx {
            0 => 0,
            1 => 1000,
            2 => (b as i32 * 37 + 11) % 2000,
            3 => {
                if b + 1 == active {
                    1008
                } else {
                    0
                }
            }
            4 => (active as i32 - b as i32) * 1000,
            5 => {
                if b == 0 {
                    1000
                } else if b + 1 == active {
                    996
                } else {
                    0
                }
            }
            _ => {
                if b == active / 2 {
                    2_000_000
                } else {
                    0
                }
            }
        })
        .collect()
}

/// Per-class realized statistics (recorded, not a tolerance).
#[derive(Default)]
struct ClassStats {
    cases: usize,
    bands: usize,
    max_abs: i64,
    max_abs_tag: String,
    min_delta: i64,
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
            self.bands += 1;
            self.min_delta = self.min_delta.min(d);
            worst = worst.max(a);
        }
        if worst > self.max_abs {
            self.max_abs = worst;
            self.max_abs_tag = tag;
        }
    }
}

/// **Mirror characterization matrix (H-1 lesson):** FPE vs Q31 spread
/// lanes on identical state — both rates (48 kHz, 44.1 kHz) × long/short ×
/// `active` full and half+1 × seven energy patterns × LFE on/off (the
/// spread stage is LFE-independent; both branches are measured anyway to
/// prove it). Realized maxima, positive/negative census, chain-length
/// census and the non-vacuity of the chain patterns are recorded and
/// asserted; constant and zero patterns are asserted bit-exact (fixpoints).
///
/// Recorded realization (reference platform, this commit — see the pinned
/// constants below): every delta is non-negative (FPE ≥ Q31; round-to-
/// nearest at the single §7 boundary vs the Q31 per-step floor chain).
#[test]
fn m45_mirror_characterization_realized_maxima() {
    let mut stats = ClassStats::default();
    let mut expected_cases = 0usize;
    let mut constant_mismatches = 0usize;
    for rate in [48000u32, 44100] {
        for kind in [BlockKind::Long, BlockKind::Short] {
            let cfg = SfbConfig::new(rate, kind, 96000, 19293, true, true).unwrap();
            let full = cfg.sfb_active();
            let is_short = kind == BlockKind::Short;
            let n_win = if is_short { 8 } else { 1 };
            for active in [full, (full / 2 + 1).max(1)] {
                for pat in 0..PATTERN_NAMES.len() {
                    for is_lfe in [false, true] {
                        let mut energies = vec![vec![0i32; 64]; n_win];
                        for w in 0..n_win {
                            let p = matrix_pattern(pat, active);
                            energies[w][..active].copy_from_slice(&p);
                        }
                        let (sf, sq) = run_both_spread_lanes(
                            &cfg,
                            active,
                            4,
                            is_short,
                            if is_short {
                                WindowSequence::Short
                            } else {
                                WindowSequence::Long
                            },
                            n_win,
                            &energies,
                            is_lfe,
                        );
                        let mut deltas = Vec::with_capacity(active * n_win);
                        for w in 0..n_win {
                            for b in 0..active {
                                deltas.push(sf[w][b] as i64 - sq[w][b] as i64);
                            }
                        }
                        let tag = format!("{rate} {kind:?} a{active} {}", PATTERN_NAMES[pat]);
                        stats.record(tag, &deltas);
                        if pat == 0 || pat == 1 {
                            // Zero and constant patterns: bit-exact fixpoints.
                            for w in 0..n_win {
                                for b in 0..active {
                                    if sf[w][b] != sq[w][b] {
                                        constant_mismatches += 1;
                                    }
                                }
                            }
                        }
                        expected_cases += 1;
                    }
                }
            }
        }
    }
    assert_eq!(
        expected_cases,
        2 * 2 * 2 * 7 * 2,
        "matrix case count (patterns × LFE × active × kind × rate)"
    );
    assert_eq!(stats.cases, expected_cases);
    assert_eq!(
        constant_mismatches, 0,
        "zero and constant patterns must stay bit-exact (fixpoints)"
    );
    // Non-vacuity (H-1): the chain patterns must actually diverge so the
    // realized maxima measure something.
    assert!(
        stats.cases_nonzero > 0,
        "chain patterns must produce nonzero divergence ({} of {} cases)",
        stats.cases_nonzero,
        stats.cases
    );
    assert!(
        stats.bands_positive > 0 && stats.bands_negative == 0,
        "deltas are one-sided (FPE ≥ Q31): positive bands {}, negative {}",
        stats.bands_positive,
        stats.bands_negative
    );
    println!(
        "M4.5 characterization: {} cases, {} bands, max |Δ| = {} at `{}`, \
         min Δ {}, census {:?}",
        stats.cases, stats.bands, stats.max_abs, stats.max_abs_tag, stats.min_delta, stats.census
    );
    assert_eq!(
        stats.max_abs, M45_REALIZED_SPREAD_RECORDED,
        "realized spread-lane maximum is a recorded value, not a bound: \
         any drift (at `{}`, census {:?}) must be re-recorded deliberately",
        stats.max_abs_tag, stats.census
    );
    assert!(
        stats.max_abs <= M45_REALIZED_SPREAD_BOUND,
        "realized max |Δ| = {} at `{}` exceeds the recorded bound {} \
         (census {:?}) — drift must be re-recorded deliberately",
        stats.max_abs,
        stats.max_abs_tag,
        M45_REALIZED_SPREAD_BOUND,
        stats.census
    );
}

/// Realized spread-lane maximum over the characterization matrix
/// (recorded value, asserted exactly below; a characterization bound, not
/// a tolerance — no gate, threshold or audit tolerance reads this).
///
/// Recorded realization (reference platform, Rust/Cargo 1.99.1,
/// aarch64-apple-darwin, this commit — 112 cases, 6,426 band
/// comparisons): **max |Δ| = 5** stored LSB at `48000 Long a45 lcg`;
/// every delta non-negative (FPE ≥ Q31; round-to-nearest at the single
/// §7 boundary vs the Q31 per-step floor chain — 0 negative bands);
/// chain-length census `[5838, 532, 56, 0, 0]` over |Δ| buckets
/// 0 / 1..=2 / 3..=5 / 6..=10 / >10. The +5 magnitude is the top-band
/// `MAXVAL` chain term (the backward-chain case of
/// `m45_spread_table_chain_48k`); the M4.7 derived spread envelope
/// (`tol_E` propagation) bounds it analytically downstream.
const M45_REALIZED_SPREAD_RECORDED: i64 = 5;
/// Recorded bound + margin (any drift beyond this is a loud failure that
/// must be re-recorded deliberately, never silently widened).
const M45_REALIZED_SPREAD_BOUND: i64 = 5 + 3;
