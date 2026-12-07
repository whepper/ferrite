//! Ferrite: part of a Third-Party Modified Version of the Fraunhofer FDK AAC
//! Codec Library for Android. Modifications and Rust implementation copyright
//! © 2025–2026 Jeroen Steenvoorde. Modification notice date: 2026-11-16.
//! Package: ferrite-aac (package license FDK-AAC); see rust/NOTICE for the full license text.
//! M5 (FPE-5.1) focused tests — float PCM-floor call site
//! (`docs/fpe/05` §6.4 PCM floor, §7 output boundary; OD-6 bounded
//! authorization request §4 test plan).
//!
//! Scope: the M5 swap replaced the PCM-floor stage of the FPE-owned
//! advance mirror (`fpe::thresholds::advance_thresholds`) — the Q31
//! `thresholds::apply_pcm_floor` delegation — by the FPE-native float
//! kernel `apply_pcm_floor_f`: fraction restart of the stored
//! post-spreading thresholds (`T_f[b] = thr[b]/2^31`, exact image; every
//! i32 is exact in f64 and the `/2^31` exponent shift rounds nowhere),
//! the exact integer `energyShift` semantics (start `2·m`, `+= 16` per
//! window, `min(31, …)` caps, sign branches per `05` §6.4) owned inside
//! the float kernel, the floor value computed in f64 from the
//! **tabulated** `SfbConfig::pcm_quant()` fractions with exact
//! power-of-two scaling (`2f64.powi`), the law
//! `T_f[b] = max(T_f[b]/16.0, pcm_f[b]·2^(∓es))`, and one
//! `fraction_to_stored` boundary per band over the full window slice
//! (inactive tail included, zipped against the pcm table exactly as the
//! Q31 kernel does). These tests are additive and test-only; no
//! tolerance, gate, pin or quarantine entry is touched.
//!
//! Design lessons carried from the M4.4 Gate 10 review (1 December 2026):
//! - **B-1 (BLOCKER):** the dispatch-difference test asserts exact
//!   hand-derived stored values of **both** engines on identical state, so
//!   reverting the call site to Q31 delegation fails it **on values**, not
//!   on a call counter.
//! - **H-1 (HIGH):** the characterization matrix records realized maxima
//!   as measured values with a non-vacuity assertion (the patterns must
//!   actually diverge), not a vacuous `max |Δ| = 0` tripwire.
//!
//! Documented numerical difference (characterized, not hidden): the
//! fraction `/16.0` keeps the sub-LSB bits the C `>> THR_SHIFTBITS`
//! truncates, so where the stored threshold's value mod 16 is ≥ 8,
//! `round(st/16) = (st>>4) + 1`; and the floor term's round-to-nearest at
//! the single §7 boundary can sit +1 above the Q31 arithmetic-shift floor
//! (`round(p·2^(−es))` vs `p >> es`). Per band the max picks one term, so
//! the total is ≤ +1 stored LSB per stage boundary term.
//!
//! Documented limitations (honest boundaries, asserted where applicable):
//! - The realized maxima are recorded values on the reference platform
//!   (Rust/Cargo 1.99.1, aarch64-apple-darwin) for this commit's matrix;
//!   drift must be re-recorded deliberately, never silently widened.
//! - The floor lane feeds downstream state (pre-echo memorization, S4 →
//!   IS/MS); downstream pin movement is dispositioned through the
//!   established review path and recorded in the M5 implementation report,
//!   not here. No pre-existing test is edited by this suite.

use super::super::output::fraction_to_stored;
use super::super::thresholds::{apply_pcm_floor_f, test_hooks, FpePreEchoState};
use crate::aac_enc::block_switch::WindowSequence;
use crate::aac_enc::q31::shift_int;
use crate::aac_enc::sfb::{BlockKind, SfbConfig};
use crate::aac_enc::thresholds::{apply_pcm_floor, PreEchoState};

const Q31_DENOM: f64 = 2_147_483_648.0;

/// Drive both engines' full advance on identical state and return the
/// threshold lanes `(FPE, Q31)`. `n_win` windows; thresholds/energies
/// seeded per caller.
fn run_both_advance(
    cfg: &SfbConfig,
    active: usize,
    mdct_scale: i32,
    short: bool,
    seq: WindowSequence,
    thr_in: &[Vec<i32>],
    energies: &[Vec<i32>],
    is_lfe: bool,
) -> (Vec<Vec<i32>>, Vec<Vec<i32>>) {
    use crate::aac_enc::fpe::thresholds::advance_thresholds as mirror;
    use crate::aac_enc::psy::advance_thresholds as q31;
    let n_win = thr_in.len();
    let mut pre_f = FpePreEchoState::new_from_stored_pcm(cfg.pcm_quant_q31());
    let mut pre_q = PreEchoState::new(cfg.pcm_quant_q31());
    let mut thr_f = thr_in.to_vec();
    let mut thr_q = thr_in.to_vec();
    let mut spr_f = vec![vec![-54_321i32; 64]; n_win];
    let mut spr_q = vec![vec![-54_321i32; 64]; n_win];
    mirror(
        &mut pre_f, &mut thr_f, &mut spr_f, energies, cfg, active, mdct_scale, short, seq, is_lfe,
    );
    q31(
        &mut pre_q, &mut thr_q, &mut spr_q, energies, cfg, active, mdct_scale, short, seq, is_lfe,
    );
    (thr_f, thr_q)
}

/// Q31 kernel on stored inputs (read-only kernel; the Q31 production
/// default is untouched by M5), returning the last window's result and
/// the final accumulator. Each window gets a fresh copy of `thr` as its
/// floor input — as in the mirror, the floor output is not fed back into
/// the next window.
fn q31_floor_run(thr: &[i32], pcm_st: &[i32], es0: i32, windows: usize) -> (Vec<i32>, i32) {
    let mut t = thr.to_vec();
    let mut es = es0;
    for _ in 0..windows {
        t = thr.to_vec();
        apply_pcm_floor(&mut t, pcm_st, &mut es);
    }
    (t, es)
}

/// FPE floor kernel on the fraction image of the same inputs — the exact
/// law the M5 call site implements — returning the last window's result
/// and the final accumulator (fresh per-window input, as above).
fn fpe_floor_run(thr: &[i32], pcm_f: &[f64], es0: i32, windows: usize) -> (Vec<i32>, i32) {
    let mut t = thr.to_vec();
    let mut es = es0;
    for _ in 0..windows {
        let mut t_f: Vec<f64> = thr.iter().map(|&v| v as f64 / Q31_DENOM).collect();
        apply_pcm_floor_f(&mut t_f, pcm_f, &[], &mut es);
        t = t_f.iter().map(|&v| fraction_to_stored(v)).collect();
    }
    (t, es)
}

/// The exact integer `energyShift` law of `05` §6.4 / the Q31 kernel:
/// `+= 16` per window, then `min(31, es)` on the non-negative branch and
/// `min(31, −es)` on the negative branch.
fn es_law(mut es: i32) -> i32 {
    es += 16;
    if es >= 0 {
        es.min(31)
    } else {
        (-es).min(31)
    }
}

// ---------------------------------------------------------------------------
// Dispatch evidence (hook counts for the M5 floor lane + the Q31-
// delegation discriminability learned from the Gate 10 BLOCKER B-1)
// ---------------------------------------------------------------------------

/// **D1-style two-lane dispatch accounting** — the M5 floor lane records
/// one call per window of the mirror (`PCM_FLOOR_F_CALLS`), alongside the
/// unchanged M4.2/M4.3/M4.4/M4.5 lanes: mono long = 1 window, stereo long
/// = 2, mono short = 8, stereo short = 16 (§8.5 multipliers, asserted
/// arithmetically). The floor lane is recorded at its call site (the
/// kernel itself is uninstrumented), so the counter is attributable to
/// exactly one lane and a Q31 delegation at the call site reads 0.
#[test]
fn m5_dispatch_floor_lane_call_accounting() {
    use crate::aac_enc::fpe::thresholds::advance_thresholds as mirror;
    let long = SfbConfig::new(48000, BlockKind::Long, 96000, 19293, true, true).unwrap();
    let short = SfbConfig::new(48000, BlockKind::Short, 96000, 19293, true, true).unwrap();
    let cases: [(&str, &SfbConfig, usize, bool, WindowSequence, usize, usize); 4] = [
        ("mono long", &long, 45, false, WindowSequence::Long, 1, 1),
        ("stereo long", &long, 45, false, WindowSequence::Long, 1, 2),
        ("mono short", &short, 13, true, WindowSequence::Short, 8, 1),
        (
            "stereo short",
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
        let thr_in = vec![vec![52_010i32; 64]; n_win];
        let energies = vec![vec![500i32; 64]; n_win];
        let mut pre = FpePreEchoState::new_from_stored_pcm(cfg.pcm_quant_q31());
        let mut thr = thr_in.clone();
        let mut spread = vec![vec![500i32; 64]; n_win];
        let _ = test_hooks::take_advance_calls();
        let _ = test_hooks::take_clip_f_calls();
        let _ = test_hooks::take_spreading_f_calls();
        let _ = test_hooks::take_spreading_f_spr_calls();
        let _ = test_hooks::take_pcm_floor_f_calls();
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
                true,
            );
        }
        assert_eq!(
            test_hooks::take_advance_calls(),
            channels as u64,
            "{tag}: one mirror call per channel frame"
        );
        assert_eq!(
            test_hooks::take_clip_f_calls(),
            channels as u64,
            "{tag}: clip lane unchanged (one per channel frame)"
        );
        assert_eq!(
            test_hooks::take_spreading_f_calls(),
            want,
            "{tag}: threshold lane = channels × windows (unchanged)"
        );
        assert_eq!(
            test_hooks::take_spreading_f_spr_calls(),
            want,
            "{tag}: spread lane = channels × windows (unchanged)"
        );
        assert_eq!(
            test_hooks::take_pcm_floor_f_calls(),
            want,
            "{tag}: floor lane = channels × windows"
        );
    }
}

/// **B-1 lesson (value-level Q31-delegation discriminability):** the
/// constant `st = 52010` input (48 kHz short, `active = 13`, `m = 0`,
/// LFE so the pre-echo stage is skipped) driven through the **production
/// mirror**, asserting the exact hand-derived stored values of **both**
/// engines on identical state. `52010 mod 16 = 10 ≥ 8`, so
/// `round(st/16) = (st>>4) + 1 = 3251` at the single §7 boundary where
/// the Q31 `>> THR_SHIFTBITS` truncates to 3250 — and the floor term
/// (≤ 1351 stored LSB for the short table at `es = 16`) does not
/// dominate. An identical Q31 delegation at the call site reproduces the
/// Q31 column exactly and fails this test **on values** — not on a call
/// counter.
#[test]
fn m5_dispatch_floor_lane_discriminates_q31_delegation_on_values() {
    let cfg = SfbConfig::new(48000, BlockKind::Short, 96000, 19293, true, true).unwrap();
    let active = 13;
    assert_eq!(cfg.sfb_active(), active, "short active band count");
    let pcm_st = cfg.pcm_quant_q31();
    assert_eq!(pcm_st.len(), 14, "short pcm table length");
    // The B-1 input's arithmetic, re-derived in-test:
    let st = 52_010i32;
    assert_eq!(st % 16, 10, "st mod 16 ≥ 8 (the round-vs-shift branch)");
    assert_eq!(st >> 4, 3250, "Q31 >> THR_SHIFTBITS");
    assert_eq!(
        fraction_to_stored((st as f64 / Q31_DENOM) / 16.0),
        3251,
        "FPE round(st/16) = (st>>4) + 1"
    );
    // The floor term does not dominate any band of the short table at the
    // first window's shift (es = 2·0 + 16 = 16).
    let es_w0 = es_law(0);
    assert_eq!(es_w0, 16);
    for b in 0..pcm_st.len() {
        assert!(
            shift_int(pcm_st[b], -es_w0) < (st >> 4),
            "band {b}: floor term below the /16 term at w0"
        );
    }
    let n_win = 8;
    let thr_in = vec![vec![st; 64]; n_win];
    let energies = vec![vec![0i32; 64]; n_win];
    let _ = test_hooks::take_pcm_floor_f_calls();
    let (tf, tq) = run_both_advance(
        &cfg,
        active,
        0,
        true,
        WindowSequence::Short,
        &thr_in,
        &energies,
        true,
    );
    assert_eq!(
        test_hooks::take_pcm_floor_f_calls(),
        n_win as u64,
        "the mirror entered the float floor lane once per window"
    );
    // Cross-check the Q31 column window-by-window against the Q31 kernel
    // directly on the same post-spreading state (the constant seed
    // survives clip at m=0 and spreading bit-exactly; each window's floor
    // input is a fresh seed, as in the mirror).
    let mut es_w = 0i32;
    for w in 0..n_win {
        let mut tq_w = vec![st; 14];
        apply_pcm_floor(&mut tq_w, pcm_st, &mut es_w);
        for b in 0..pcm_st.len() {
            assert_eq!(tf[w][b], 3251, "w{w} b{b}: FPE float floor lane");
            assert_eq!(
                tq[w][b], 3250,
                "w{w} b{b}: Q31 composite on identical state"
            );
            assert_eq!(
                tq[w][b], tq_w[b],
                "w{w} b{b}: Q31 column = Q31 kernel (es={es_w})"
            );
            assert_ne!(tf[w][b], tq[w][b], "w{w} b{b}: must differ on values");
        }
        // The zip runs against the pcm table only: bands beyond the table
        // keep the seed on both lanes.
        for b in pcm_st.len()..64 {
            assert_eq!(tf[w][b], st, "w{w} tail b{b}: FPE untouched");
            assert_eq!(tq[w][b], st, "w{w} tail b{b}: Q31 untouched");
        }
    }
}

/// **D2 analog:** the Q31 engine path never enters the M5 floor lane.
/// Driving the Q31 composite (the selectable numerical reference)
/// must leave every
/// FPE lane counter — mirror, clip, both spreading lanes, floor — at
/// zero, and the Q31 `apply_pcm_floor` kernel records nothing
/// (D6-style instrumentation freedom, executable part).
#[test]
fn m5_dispatch_q31_path_never_enters_floor_lane() {
    use crate::aac_enc::psy::advance_thresholds as q31;
    let cfg = SfbConfig::new(48000, BlockKind::Long, 96000, 19293, true, true).unwrap();
    let mut pre = PreEchoState::new(cfg.pcm_quant_q31());
    let mut thr = vec![vec![52_010i32; 64]; 1];
    let mut spread = vec![vec![500i32; 64]; 1];
    let energies = vec![vec![500i32; 64]; 1];
    let _ = test_hooks::take_advance_calls();
    let _ = test_hooks::take_clip_f_calls();
    let _ = test_hooks::take_spreading_f_calls();
    let _ = test_hooks::take_spreading_f_spr_calls();
    let _ = test_hooks::take_pcm_floor_f_calls();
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
        test_hooks::take_advance_calls(),
        0,
        "Q31 never enters the mirror"
    );
    assert_eq!(
        test_hooks::take_clip_f_calls(),
        0,
        "Q31 never enters clip_f"
    );
    assert_eq!(test_hooks::take_spreading_f_calls(), 0);
    assert_eq!(test_hooks::take_spreading_f_spr_calls(), 0);
    assert_eq!(
        test_hooks::take_pcm_floor_f_calls(),
        0,
        "Q31 path must never enter the M5 floor lane"
    );
    // The Q31 kernel carries no FPE instrumentation (executable part).
    let pcm_st = cfg.pcm_quant_q31();
    let (t, es) = q31_floor_run(&vec![52_010i32; 49], pcm_st, 24, 1);
    assert_eq!(es, 31, "cap reached");
    assert_eq!(t[0], (52_010 >> 4).max(shift_int(pcm_st[0], -31)));
    assert_eq!(test_hooks::take_pcm_floor_f_calls(), 0);
}

// ---------------------------------------------------------------------------
// Factor provenance (F3-style, all rates)
// ---------------------------------------------------------------------------

/// All 12 rates × long/short PCM-floor tables: `pcm_quant()` must be the
/// exact `/2^31` image of `pcm_quant_q31()` (extends the 48 kHz-only gate
/// in `fpe/constants.rs` — `pcm_noise_constant_reproduces_per_band_floors_exactly`
/// — to every production rate; `sfb.rs` itself is untouched).
#[test]
fn m5_factor_pcm_quant_all_rates_byte_match() {
    let rates = [
        8000u32, 11025, 12000, 16000, 22050, 24000, 32000, 44100, 48000, 64000, 88200, 96000,
    ];
    for &rate in &rates {
        for kind in [BlockKind::Long, BlockKind::Short] {
            let cfg = SfbConfig::new(rate, kind, 96000, 19293, true, true).unwrap();
            let pcm_f = cfg.pcm_quant();
            let pcm_st = cfg.pcm_quant_q31();
            assert_eq!(pcm_f.len(), cfg.sfb_count(), "{rate} {kind:?} pcm len");
            assert_eq!(pcm_f.len(), pcm_st.len(), "{rate} {kind:?} len match");
            for (i, (&v, &q)) in pcm_f.iter().zip(pcm_st.iter()).enumerate() {
                assert_eq!(
                    v.to_bits(),
                    (q as f64 / Q31_DENOM).to_bits(),
                    "{rate} {kind:?} pcm_f[{i}]"
                );
                assert!(q >= 0, "{rate} {kind:?} pcm_st[{i}] = {q} negative");
                assert!(
                    (0.0..1.0).contains(&v),
                    "{rate} {kind:?} pcm_f[{i}] = {v} outside [0,1)"
                );
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Shift-branch / cap / cross-window accumulation law vs the Q31 kernel
// ---------------------------------------------------------------------------

/// **The `energyShift` law against the Q31 kernel on identical
/// accumulator trajectories:** over an `es0` sweep covering both sign
/// branches and the 31 cap, both kernels start from the same accumulator
/// and run the same number of windows; after **every** window the float
/// kernel's accumulator must equal the Q31 kernel's exactly and the
/// hand-derived `es_law` (the `+= 16`, the `min(31, …)` caps and the
/// sign-branch normalization `es → min(31, −es)` are integer-exact in
/// the float kernel). Per band, both engines' stored values are asserted
/// against their hand-derived laws (`>> 4`/`>> es` truncation vs the
/// fraction `/16.0`/round law); the delta is 0 or +1, never negative.
/// The custom table is kept small so the negative-branch left shifts stay
/// below the Q31 wrapping point (that wrap-vs-saturate corner is
/// unreachable in the proven `mdct_scale` range — see `clip_cap_f`'s
/// range guard — and is not exercised here).
#[test]
fn m5_shift_branch_cap_accumulation_law_vs_q31() {
    let pcm_st: Vec<i32> = vec![1, 3, 7, 15, 31, 63, 100, 127];
    let pcm_f: Vec<f64> = pcm_st.iter().map(|&q| q as f64 / Q31_DENOM).collect();
    let thr_seed: Vec<i32> = vec![0, 52_010, 52_008, 1, 16, 17, 1 << 20, 123_456_789];
    for es0 in [-20i32, -16, -12, -10, -9, -4, 0, 8, 16, 30, 44] {
        let windows = 10;
        let mut es_hand = es0;
        let (mut t_q, mut es_q) = (thr_seed.clone(), es0);
        let (mut t_f, mut es_f) = (thr_seed.clone(), es0);
        for w in 0..windows {
            let pre = es_q; // pre-branch accumulator, identical on both lanes
                            // Fresh per-window floor input (as in the mirror, the floor
                            // output is not fed back into the next window).
            t_q = thr_seed.clone();
            t_f = thr_seed.clone();
            apply_pcm_floor(&mut t_q, &pcm_st, &mut es_q);
            let mut t_f64: Vec<f64> = t_f.iter().map(|&v| v as f64 / Q31_DENOM).collect();
            apply_pcm_floor_f(&mut t_f64, &pcm_f, &[], &mut es_f);
            es_hand = es_law(es_hand);
            assert_eq!(
                es_f, es_q,
                "es0={es0} w{w}: float accumulator == Q31 accumulator"
            );
            assert_eq!(es_f, es_hand, "es0={es0} w{w}: accumulator == hand law");
            assert!(
                (0..=31).contains(&es_f),
                "es0={es0} w{w}: post-branch es in [0,31] (got {es_f})"
            );
            for b in 0..pcm_st.len() {
                // Hand-derived laws of each engine on the pre-floor state.
                // The pre-floor stored state is the seed (the kernels are
                // run directly, one stage only). The sign branch is taken
                // on the post-increment accumulator (pre + 16), exactly as
                // the Q31 kernel does.
                let post = pre + 16;
                let (want_q, want_f) = if post >= 0 {
                    (
                        (thr_seed[b] >> 4).max(shift_int(pcm_st[b], -es_f)),
                        fraction_to_stored(
                            ((thr_seed[b] as f64 / Q31_DENOM) / 16.0)
                                .max(pcm_f[b] * 2f64.powi(-es_f)),
                        ),
                    )
                } else {
                    (
                        (thr_seed[b] >> 4).max(shift_int(pcm_st[b], es_f)),
                        fraction_to_stored(
                            ((thr_seed[b] as f64 / Q31_DENOM) / 16.0)
                                .max(pcm_f[b] * 2f64.powi(es_f)),
                        ),
                    )
                };
                assert_eq!(
                    t_q[b], want_q,
                    "es0={es0} w{w} b{b}: Q31 hand law (pre={pre}, es={es_f})"
                );
                assert_eq!(
                    fraction_to_stored(t_f64[b]),
                    want_f,
                    "es0={es0} w{w} b{b}: FPE hand law (pre={pre}, es={es_f})"
                );
                let d = fraction_to_stored(t_f64[b]) as i64 - t_q[b] as i64;
                assert!(
                    (0..=1).contains(&d),
                    "es0={es0} w{w} b{b}: delta {d} outside [0,1] (pre={pre}, es={es_f})"
                );
            }
        }
        // The 31 cap is actually reached on the positive side of the sweep.
        if es0 >= 0 {
            assert_eq!(es_f, 31, "es0={es0}: cap reached after {windows} windows");
        }
    }
}

// ---------------------------------------------------------------------------
// Exact-half-fraction boundary
// ---------------------------------------------------------------------------

/// **The exact-half-fraction boundary (§7):** two half-LSB constructions,
/// both re-derived in-test:
///
/// - **`/16` term exact half:** `st = 52008` (`st mod 16 = 8`) gives
///   `st/16 = 3250.5` exactly; the Q31 `>> 4` truncates to 3250, the FPE
///   boundary rounds half away from zero to 3251.
/// - **floor term exact half:** `pcm = 1` stored LSB at `es = 1` gives
///   `pcm_f·2^(−1) = 2^(−32)`, whose §7 image is exactly `0.5` stored LSB
///   → rounds to 1; the Q31 `shift_int(1, −1)` truncates to 0.
#[test]
fn m5_floor_exact_half_fraction_boundary() {
    // (a) /16 term exact half, floor term negligible.
    let st = 52_008i32;
    assert_eq!(st % 16, 8, "st mod 16 == 8: st/16 lands on exactly .5");
    assert_eq!(st / 16, 3250);
    assert!(
        ((st as f64) / 16.0 - 3250.5).abs() == 0.0,
        "exact half in f64"
    );
    let pcm_st = [1i32];
    let pcm_f = [1.0f64 / Q31_DENOM];
    let (tq, es_q) = q31_floor_run(&[st], &pcm_st, 0, 1); // es: 0 -> 16
    let (tf, es_f) = fpe_floor_run(&[st], &pcm_f, 0, 1);
    assert_eq!((es_q, es_f), (16, 16));
    assert_eq!(tq[0], (st >> 4).max(shift_int(1, -16)), "Q31 law");
    assert_eq!(tq[0], 3250, "Q31 truncates the /16 term");
    assert_eq!(
        tf[0], 3251,
        "FPE: round(3250.5) = 3251 (half away from zero)"
    );
    // (b) floor term exact half: preset accumulator so es = 1 after += 16.
    let (tq, es_q) = q31_floor_run(&[0], &pcm_st, -15, 1); // es: -15 -> 1
    let (tf, es_f) = fpe_floor_run(&[0], &pcm_f, -15, 1);
    assert_eq!((es_q, es_f), (1, 1));
    assert_eq!(shift_int(1, -1), 0, "Q31 truncates the exact half down");
    assert_eq!(tq[0], 0);
    assert_eq!(
        fraction_to_stored(1.0 / Q31_DENOM * 2f64.powi(-1)),
        1,
        "FPE rounds the exact half up"
    );
    assert_eq!(tf[0], 1);
}

// ---------------------------------------------------------------------------
// Full-window / inactive-tail handling
// ---------------------------------------------------------------------------

/// **Full-window iteration preserved, inactive tail included:** through
/// the production mirror with a 64-band window, `active = 10` and the
/// 48 kHz long pcm table (49 entries): the floor zip covers bands
/// `0..49` (exactly as the Q31 kernel's zip), so the inactive bands
/// `10..49` are floor-driven too, and bands `49..64` beyond the table
/// keep their poisoned seed on both lanes. Every processed band is
/// asserted against the hand-derived per-band law of each engine.
#[test]
fn m5_floor_full_window_inactive_tail() {
    let cfg = SfbConfig::new(48000, BlockKind::Long, 96000, 19293, true, true).unwrap();
    let active = 10;
    let pcm_st = cfg.pcm_quant_q31();
    let pcm_f = cfg.pcm_quant();
    let n_pcm = pcm_st.len();
    assert_eq!(n_pcm, 49, "48 kHz long pcm table length");
    let seed = 52_010i32;
    let mut thr_in = vec![vec![seed; 64]; 1];
    for b in n_pcm..64 {
        thr_in[0][b] = -777; // poison beyond the pcm table
    }
    let energies = vec![vec![0i32; 64]; 1];
    let (tf, tq) = run_both_advance(
        &cfg,
        active,
        0,
        false,
        WindowSequence::Long,
        &thr_in,
        &energies,
        true,
    );
    let es = es_law(0);
    assert_eq!(es, 16);
    for b in 0..n_pcm {
        // The constant seed survives clip (no clip at m=0) and spreading
        // bit-exactly in both engines, so the post-spreading state is the
        // seed; the floor then applies the per-band law.
        let want_q = (seed >> 4).max(shift_int(pcm_st[b], -es));
        let want_f =
            fraction_to_stored(((seed as f64 / Q31_DENOM) / 16.0).max(pcm_f[b] * 2f64.powi(-es)));
        assert_eq!(tq[0][b], want_q, "Q31 band {b}");
        assert_eq!(tf[0][b], want_f, "FPE band {b}");
        let d = tf[0][b] as i64 - tq[0][b] as i64;
        assert!(
            (0..=1).contains(&d),
            "band {b}: delta {d} outside [0,1] (the max picks one term)"
        );
    }
    for b in n_pcm..64 {
        assert_eq!(
            tf[0][b], -777,
            "FPE tail band {b} untouched (beyond pcm table)"
        );
        assert_eq!(
            tq[0][b], -777,
            "Q31 tail band {b} untouched (beyond pcm table)"
        );
    }
    // The inactive-but-tabulated region 10..49 was floored (not skipped):
    // it differs from the untouched seed.
    for b in active..n_pcm {
        assert_ne!(tf[0][b], seed, "inactive band {b}: floor-driven in FPE");
        assert_ne!(tq[0][b], seed, "inactive band {b}: floor-driven in Q31");
    }
}

// ---------------------------------------------------------------------------
// P3.2 absolute-threshold term (ADR-0006 §3.4)
// ---------------------------------------------------------------------------

/// **P3.2 default-off is the pre-Phase-3 kernel, bit for bit:** an empty `ath_f`
/// slice reproduces the floor law exactly over a sweep of thresholds, PCM
/// fractions and accumulators. This is the property that keeps every committed
/// pin valid while the model is disabled.
#[test]
fn p3_2_empty_ath_lane_is_the_identity() {
    let cases: [(f64, f64, i32); 6] = [
        (0.0, 1e-11, 0),
        (1e-9, 2.5e-3, 4),
        (8e-7, 1e-5, -3),
        (0.25, 1e-2, 31),
        (3e-10, 0.0, -20),
        (f64::MIN_POSITIVE, 4.6e-3, 12),
    ];
    for (ci, &(t, p, es0)) in cases.iter().enumerate() {
        let mut with_empty = [t];
        let mut with_none = [t];
        let (mut es_a, mut es_b) = (es0, es0);
        apply_pcm_floor_f(&mut with_empty, &[p], &[], &mut es_a);
        // The pre-Phase-3 law, spelled out.
        es_b += 16;
        let floor_scale = if es_b >= 0 {
            es_b = es_b.min(31);
            2f64.powi(-es_b)
        } else {
            es_b = (-es_b).min(31);
            2f64.powi(es_b)
        };
        with_none[0] = (t / 16.0).max(p * floor_scale);
        assert_eq!(with_empty[0], with_none[0], "case {ci}: identity");
        assert_eq!(es_a, es_b, "case {ci}: accumulator untouched by the ATH");
    }
}

/// **The ATH term is a third `max`, and it is applied unscaled.** Both halves
/// matter: (a) it wins only where it exceeds `T_f/16` and the PCM term, and
/// (b) its value does not move with `energy_shift`, unlike the PCM term which
/// is multiplied by `2^(∓es)`. A scaled ATH would show up here as a
/// shift-dependent floor.
#[test]
fn p3_2_ath_term_is_unscaled_and_third_max() {
    let ath = [3e-6f64];
    // (a) Below both other terms ⇒ no effect.
    let mut t = [1e-3f64];
    let mut es = 0;
    apply_pcm_floor_f(&mut t, &[1e-11], &ath, &mut es);
    assert_eq!(t[0], 1e-3 / 16.0, "ATH below the threshold: untouched");
    // (b) Above both ⇒ binds.
    let mut t = [1e-20f64];
    let mut es = 0;
    apply_pcm_floor_f(&mut t, &[1e-11], &ath, &mut es);
    assert_eq!(t[0], 3e-6, "ATH above both terms: binds exactly");
    // (c) The same inputs at a different accumulator ⇒ the same ATH floor,
    // even though the PCM term moved by 2^(∓es). Uses a threshold and PCM
    // fraction far below the ATH so it is the binding term in every case.
    for es0 in [-14i32, -8, 0, 6, 12] {
        let mut t = [0.0f64];
        let mut es = es0;
        apply_pcm_floor_f(&mut t, &[1e-30], &ath, &mut es);
        assert_eq!(t[0], 3e-6, "es0={es0}: ATH floor is shift-independent");
    }
    // (d) A shorter ATH slice floors only its own prefix (positional zip).
    let mut t = [0.0f64; 3];
    let mut es = 0;
    apply_pcm_floor_f(&mut t, &[1e-30; 3], &[1e-5, 2e-5], &mut es);
    assert_eq!(t[0], 1e-5);
    assert_eq!(t[1], 2e-5);
    assert_eq!(
        t[2],
        1e-30 * 2f64.powi(-16),
        "band past the ATH slice keeps the other terms"
    );
}

// ---------------------------------------------------------------------------
// Determinism
// ---------------------------------------------------------------------------

/// Determinism: a double run of the production mirror on identical state
/// is byte-identical in both lanes (thresholds and spread).
#[test]
fn m5_floor_determinism_double_run() {
    use crate::aac_enc::fpe::thresholds::advance_thresholds as mirror;
    let cfg = SfbConfig::new(48000, BlockKind::Short, 96000, 19293, true, true).unwrap();
    let active = 13;
    let n_win = 8;
    let thr_in: Vec<Vec<i32>> = (0..n_win)
        .map(|w| {
            (0..64)
                .map(|b| (b as i32 * 7919 + w * 13 + 52_008) % 900_000)
                .collect()
        })
        .collect();
    let energies: Vec<Vec<i32>> = (0..n_win)
        .map(|w| {
            (0..64)
                .map(|b| (b as i32 * 104_729 + w * 7) % 500_000)
                .collect()
        })
        .collect();
    let run = || {
        let mut pre = FpePreEchoState::new_from_stored_pcm(cfg.pcm_quant_q31());
        let mut thr = thr_in.clone();
        let mut spread = vec![vec![300i32; 64]; n_win as usize];
        mirror(
            &mut pre,
            &mut thr,
            &mut spread,
            &energies,
            &cfg,
            active,
            2,
            true,
            WindowSequence::Short,
            true,
        );
        (thr, spread)
    };
    assert_eq!(run(), run());
}

// ---------------------------------------------------------------------------
// Floor-term value law (zero thresholds: round vs shift per band)
// ---------------------------------------------------------------------------

/// **Floor-dominated value law:** with zero thresholds the result is the
/// pure floor term: the Q31 stores `p >> es` (truncation), the FPE stores
/// `round(p·2^(−es))` at the §7 boundary — per band a 0/+1 delta over
/// the whole accumulator trajectory. This is the term-level law on top of
/// which the `/16` term adds its own ≤ +1; it is also the exact surface
/// of the pre-existing `m42` accumulation pin (its movement under the M5
/// law is recorded as a finding in the M5 implementation report, not
/// edited here).
#[test]
fn m5_floor_term_round_vs_shift_per_band() {
    let cfg = SfbConfig::new(48000, BlockKind::Short, 96000, 19293, true, true).unwrap();
    let pcm_st = cfg.pcm_quant_q31();
    let pcm_f = cfg.pcm_quant();
    let n = pcm_st.len();
    let mut nonzero = 0usize;
    for es0 in [0i32, 4, -12] {
        let windows = 4;
        // Window-by-window so every accumulator trajectory point is
        // checked; all es_raw values here are ≥ 0 (positive branch).
        let (mut es_q_w, mut es_f_w) = (es0, es0);
        let mut es_hand = es0;
        let (mut tq_w, mut tf_w) = (vec![0i32; n], vec![0f64; n]);
        for _ in 0..windows {
            let pre = es_q_w;
            assert!(
                pre + 16 >= 0,
                "es0={es0}: this sweep stays on the positive branch"
            );
            // Fresh zero thresholds each window (floor output not fed back).
            tq_w = vec![0i32; n];
            tf_w = vec![0f64; n];
            apply_pcm_floor(&mut tq_w, pcm_st, &mut es_q_w);
            apply_pcm_floor_f(&mut tf_w, pcm_f, &[], &mut es_f_w);
            es_hand = es_law(es_hand);
            assert_eq!(es_q_w, es_f_w, "es0={es0}: accumulators identical");
            assert_eq!(es_q_w, es_hand, "es0={es0}: accumulator == hand law");
            for b in 0..n {
                let want_q = shift_int(pcm_st[b], -es_q_w);
                let want_f = fraction_to_stored(pcm_f[b] * 2f64.powi(-es_q_w));
                assert_eq!(tq_w[b], want_q, "es0={es0} b{b}: Q31 truncation law");
                assert_eq!(
                    fraction_to_stored(tf_w[b]),
                    want_f,
                    "es0={es0} b{b}: FPE rounding law"
                );
                let d = fraction_to_stored(tf_w[b]) as i64 - tq_w[b] as i64;
                assert!(
                    (0..=1).contains(&d),
                    "es0={es0} b{b}: floor-term delta {d} outside [0,1]"
                );
                if d != 0 {
                    nonzero += 1;
                }
            }
        }
        // And the batch runs agree with the window-by-window runs.
        let (tq, es_q) = q31_floor_run(&vec![0i32; n], pcm_st, es0, windows);
        let (tf, es_f) = fpe_floor_run(&vec![0i32; n], pcm_f, es0, windows);
        assert_eq!((tq, es_q), (tq_w, es_q_w));
        let tf_w_stored: Vec<i32> = tf_w.iter().map(|&v| fraction_to_stored(v)).collect();
        assert_eq!((tf, es_f), (tf_w_stored, es_f_w));
    }
    assert!(
        nonzero > 0,
        "non-vacuity: the round-vs-shift term must actually move some bands"
    );
}

// ---------------------------------------------------------------------------
// Mirror characterization: realized maxima over an m sweep (H-1 lesson)
// ---------------------------------------------------------------------------

/// Threshold pattern families for the characterization matrix.
const PATTERN_NAMES: [&str; 4] = ["zeros", "constant 52010", "lcg", "top-band impulse"];

fn matrix_pattern(idx: usize, len: usize, seed: u64) -> Vec<i32> {
    (0..len)
        .map(|b| match idx {
            0 => 0,
            1 => 52_010,
            2 => {
                let mut s = 0x243F_6A88_85A3_08D3u64 ^ seed ^ ((b as u64) << 32);
                s = s
                    .wrapping_mul(6_364_136_223_846_793_005)
                    .wrapping_add(1_442_695_040_888_963_407);
                ((s >> 33) as i32) & ((1 << 30) - 1)
            }
            _ => {
                if b + 1 == len {
                    52_010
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
    /// Census over |Δ| buckets: 0, 1, 2, >2.
    census: [usize; 4],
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
                1 => 1,
                2 => 2,
                _ => 3,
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

/// **Mirror characterization matrix over an `m` sweep (H-1 lesson):**
/// FPE vs Q31 threshold lanes on identical state.
///
/// - **Mirror-level** (integration): both rates (48 kHz, 44.1 kHz) ×
///   long/short × `m ∈ {−3, 0, 2, 8, 12, 17}` (the proven `clip_cap_f`
///   range; the 31 cap is reached at the larger `m`/later windows) ×
///   `active` full and half+1 × four threshold patterns, LFE so the
///   floor lane is measured pre-pre-echo.
/// - **Kernel-level accumulator sweep** (the sign branches the mirror's
///   `m ≥ −3` guard cannot reach): `es0 = 2m` for
///   `m ∈ {−20, −16, −12, −10, −9, −3, 0, 5, 12, 17}` over 8 windows on a
///   small custom table (negative-branch left shifts kept below the Q31
///   wrapping point), asserting the accumulator law and recording
///   deltas.
///
/// Realized maxima, one-sidedness, census and the non-vacuity of the
/// patterns are recorded and asserted; the realized maximum is pinned as
/// a recorded value with a margin bound (any drift beyond the bound is a
/// loud failure to be re-recorded deliberately, never silently widened).
#[test]
fn m5_mirror_characterization_realized_maxima() {
    let mut stats = ClassStats::default();
    let mut expected_cases = 0usize;

    // --- Mirror-level sweep.
    for rate in [48000u32, 44100] {
        for kind in [BlockKind::Long, BlockKind::Short] {
            let cfg = SfbConfig::new(rate, kind, 96000, 19293, true, true).unwrap();
            let full = cfg.sfb_active();
            let is_short = kind == BlockKind::Short;
            let n_win = if is_short { 8 } else { 1 };
            let seq = if is_short {
                WindowSequence::Short
            } else {
                WindowSequence::Long
            };
            for m in [-3i32, 0, 2, 8, 12, 17] {
                for active in [full, (full / 2 + 1).max(1)] {
                    for pat in 0..PATTERN_NAMES.len() {
                        let mut thr_in = vec![vec![0i32; 64]; n_win];
                        for w in 0..n_win {
                            let p = matrix_pattern(pat, 64, w as u64 + 1);
                            thr_in[w].copy_from_slice(&p);
                        }
                        let energies = vec![vec![0i32; 64]; n_win];
                        let (tf, tq) = run_both_advance(
                            &cfg, active, m, is_short, seq, &thr_in, &energies, true,
                        );
                        let mut deltas: Vec<i64> = Vec::with_capacity(n_win * 64);
                        for w in 0..n_win {
                            for b in 0..64 {
                                deltas.push(tf[w][b] as i64 - tq[w][b] as i64);
                            }
                        }
                        let tag = format!(
                            "mirror {rate} {kind:?} m{m} a{active} {}",
                            PATTERN_NAMES[pat]
                        );
                        stats.record(tag, &deltas);
                        expected_cases += 1;
                    }
                }
            }
        }
    }

    // --- Kernel-level accumulator sweep covering both sign branches.
    let pcm_st: Vec<i32> = vec![1, 3, 7, 15, 31, 63, 100, 127];
    let pcm_f: Vec<f64> = pcm_st.iter().map(|&q| q as f64 / Q31_DENOM).collect();
    for m in [-20i32, -16, -12, -10, -9, -3, 0, 5, 12, 17] {
        for pat in 0..PATTERN_NAMES.len() {
            let thr_seed = matrix_pattern(pat, pcm_st.len(), 7);
            let (tq, es_q) = q31_floor_run(&thr_seed, &pcm_st, 2 * m, 8);
            let (tf, es_f) = fpe_floor_run(&thr_seed, &pcm_f, 2 * m, 8);
            assert_eq!(es_q, es_f, "m={m} pat{pat}: accumulator law");
            let deltas: Vec<i64> = (0..pcm_st.len())
                .map(|b| tf[b] as i64 - tq[b] as i64)
                .collect();
            let tag = format!("kernel m{m} es0={} {}", 2 * m, PATTERN_NAMES[pat]);
            stats.record(tag, &deltas);
            expected_cases += 1;
        }
    }

    assert_eq!(stats.cases, expected_cases);
    assert_eq!(
        expected_cases,
        2 * 2 * 6 * 2 * 4 + 10 * 4,
        "matrix case count (mirror sweep + kernel accumulator sweep)"
    );
    // Non-vacuity (H-1): the patterns must actually diverge so the
    // realized maxima measure something.
    assert!(
        stats.cases_nonzero > 0,
        "patterns must produce nonzero divergence ({} of {} cases)",
        stats.cases_nonzero,
        stats.cases
    );
    assert!(
        stats.bands_negative == 0,
        "deltas are one-sided (FPE ≥ Q31; round-to-nearest vs truncation): \
         positive bands {}, negative {}",
        stats.bands_positive,
        stats.bands_negative
    );
    assert!(
        stats.bands_positive > 0,
        "at least one band must move (non-vacuity)"
    );
    println!(
        "M5 characterization: {} cases, {} bands, max |Δ| = {} at `{}`, \
         min Δ {}, census {:?}",
        stats.cases, stats.bands, stats.max_abs, stats.max_abs_tag, stats.min_delta, stats.census
    );
    assert_eq!(
        stats.max_abs, M5_REALIZED_FLOOR_RECORDED,
        "realized floor-lane maximum is a recorded value, not a bound: \
         any drift (at `{}`, census {:?}) must be re-recorded deliberately",
        stats.max_abs_tag, stats.census
    );
    assert!(
        stats.max_abs <= M5_REALIZED_FLOOR_BOUND,
        "realized max |Δ| = {} at `{}` exceeds the recorded bound {} \
         (census {:?}) — drift must be re-recorded deliberately",
        stats.max_abs,
        stats.max_abs_tag,
        M5_REALIZED_FLOOR_BOUND,
        stats.census
    );
}

/// Realized floor-lane maximum over the characterization matrix
/// (recorded value, asserted exactly above; a characterization bound, not
/// a tolerance — no gate, threshold or audit tolerance reads this).
///
/// Recorded realization (reference platform, Rust/Cargo 1.99.1,
/// aarch64-apple-darwin, this commit — see the pinned constant below):
/// every delta is non-negative (FPE ≥ Q31; round-to-nearest at the single
/// §7 boundary vs the Q31 `>> 4` / `>> es` truncations — 0 negative
/// bands). The mirror-level cases also carry the M4.3 clip / M4.4
/// spreading chain terms on top of the M5 floor term.
/// Recorded realization (reference platform, Rust/Cargo 1.99.1,
/// aarch64-apple-darwin, this commit — 232 cases, 55,616 band
/// comparisons): **max |Δ| = 1** stored LSB at `mirror 48000 Long m-3
/// a45 zeros`; every delta non-negative (FPE ≥ Q31; round-to-nearest at
/// the single §7 boundary vs the Q31 `>> 4` / `>> es` truncations — 0
/// negative bands); census `[49689, 5927, 0, 0]` over |Δ| buckets
/// 0 / 1 / 2 / >2; min Δ 0. The mirror-level cases also carry the M4.3
/// clip / M4.4 spreading chain terms on top of the M5 floor term.
const M5_REALIZED_FLOOR_RECORDED: i64 = 1;
/// Recorded bound + margin (any drift beyond this is a loud failure that
/// must be re-recorded deliberately, never silently widened).
const M5_REALIZED_FLOOR_BOUND: i64 = 1 + 3;
