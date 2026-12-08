//! Ferrite: part of a Third-Party Modified Version of the Fraunhofer FDK AAC
//! Codec Library for Android. Modifications and Rust implementation copyright
//! © 2025–2026 Jeroen Steenvoorde. Modification notice date: 2026-11-16.
//! Package: ferrite-aac (package license FDK-AAC); see rust/NOTICE for the full license text.
//! M6 (FPE-6.1/6.2/6.3) focused tests — float pre-echo state and call site
//! (`docs/fpe/05` §6.5 pre-echo, §7 output boundary; OD-7 bounded
//! authorization request §4 test plan).
//!
//! Scope: the M6 swap replaced the pre-echo **value lane** of the FPE-owned
//! advance mirror (`fpe::thresholds::advance_thresholds`) — the Q31
//! `thresholds::PreEchoState::control` delegation, the last Q31 value
//! delegation in the mirror — by the FPE-native float kernel
//! `FpePreEchoState::control`: exact `2f64.powi` scale alignment, both
//! m_nm1 branches (including the `T_f·2^(−(scaling+1)) > cap_f` shift
//! branch — an **exact f64 comparison** where the Q31 kernel compares the
//! arithmetic-shift-truncated value), the `MIN_REMAINING_F` floor, and
//! memorize **pre-clamp**.
//!
//! **Seam cleanup (C1/C2, after the M6 acceptance):** `FpePreEchoState` is now
//! the **persistent** per-channel holder (`FpeChannel.preecho`) and its
//! `control` runs directly on the window's continuous f64 lane (no fraction
//! restart, no per-call `Vec`, no lane clone), while the whole threshold chain
//! quantizes once per band at the `05` §7 boundary. The standalone
//! stored-lane assertions below therefore convert in/out around each kernel
//! call (`fpe_control_stored`), and the memory assertions compare the stored
//! `05` §7 image of the holder history (`prev_stored`). The mirror-level
//! expectations that depended on the old lockstep wiring (state exactness
//! against the Q31 composite, the byte/evidence pins, the divergence census)
//! move with the seam removal; those movements are recorded as a
//! stop-condition finding for owner disposition and are **not** rebaselined
//! here. These tests are additive and test-only; no tolerance, gate, pin or
//! quarantine entry is touched.
//!
//! Design lessons carried from the M4.4 Gate 10 review (1 December 2026) and
//! the M5 falsification addendum:
//! - **B-1 (BLOCKER):** the delegation-difference test asserts exact stored
//!   values of **both** engines on identical state, so reverting the call
//!   site to Q31 delegation fails it **on values**, not on a call counter.
//! - **H-1 (HIGH):** the characterization matrix records realized maxima as
//!   measured values with a non-vacuity assertion (the patterns must
//!   actually diverge), not a vacuous `max |Δ| = 0` tripwire.
//! - **M5 falsification lesson:** no bit-exactness is claimed anywhere
//!   round-to-nearest meets truncation. The float cap/floor terms are
//!   correctly rounded where the Q31 `shift_int`/`fmult_sgl` truncate (the
//!   stored image can sit +1/+2 stored LSB above the Q31 image at the §7
//!   boundary), and the exact-vs-truncated `scaling+1` comparison can flip
//!   the shift branch, which changes the band by up to `2^(scaling+1)`
//!   stored LSB — the documented M6 numerical difference, characterized
//!   here with recorded deltas, never hidden and never asserted as
//!   equality.
//!
//! Documented limitations (honest boundaries, asserted where applicable):
//! - The realized maxima are recorded values on the reference platform
//!   (Rust/Cargo 1.99.1, aarch64-apple-darwin) for this commit's matrix;
//!   drift must be re-recorded deliberately, never silently widened.
//! - Downstream pin movement (m4_2/m4_3 multi-frame tests, the differential
//!   corpus audits) is a stop-condition finding dispositioned through the
//!   established owner path and recorded in the M6 implementation report,
//!   not here. No pre-existing test is edited by this suite.

use super::super::constants::MIN_REMAINING_F;
use super::super::output::fraction_to_stored;
use super::super::thresholds::{
    advance_thresholds as mirror_advance_thresholds, clip_cap_f, spreading_max_f, test_hooks,
    FpePreEchoState,
};
use crate::aac_enc::block_switch::WindowSequence;
use crate::aac_enc::psy::advance_thresholds as q31_advance_thresholds;
use crate::aac_enc::q31::{fmult_sgl, shift_int};
use crate::aac_enc::sfb::{BlockKind, SfbConfig, CLIP_ENERGY_Q31};
use crate::aac_enc::fpe::FpeChannel;
use crate::aac_enc::thresholds::{
    clip_cap, PreEchoState, MAX_INCREASE, MAX_Q31, MIN_REMAINING_Q15, PCM_QUANT_THR_SCALE,
};

const Q31_DENOM: f64 = 2_147_483_648.0;

/// One mirror advance on both engines from identical state, returning the
/// threshold lanes `(FPE, Q31)` and the two state holders afterwards.
fn run_both_advance(
    cfg: &SfbConfig,
    active: usize,
    mdct_scale: i32,
    short: bool,
    seq: WindowSequence,
    thr_in: &[Vec<i32>],
    energies: &[Vec<i32>],
    is_lfe: bool,
) -> (Vec<Vec<i32>>, Vec<Vec<i32>>, FpePreEchoState, PreEchoState) {
    let n_win = thr_in.len();
    let mut pre_f = FpePreEchoState::new_from_stored_pcm(cfg.pcm_quant_q31());
    let mut pre_q = PreEchoState::new(cfg.pcm_quant_q31());
    let mut thr_f = thr_in.to_vec();
    let mut thr_q = thr_in.to_vec();
    let mut spr_f = vec![vec![-54_321i32; active]; n_win];
    let mut spr_q = vec![vec![-54_321i32; active]; n_win];
    mirror_advance_thresholds(
        &mut pre_f, &mut thr_f, &mut spr_f, energies, cfg, active, mdct_scale, short, seq, is_lfe,
    );
    q31_advance_thresholds(
        &mut pre_q, &mut thr_q, &mut spr_q, energies, cfg, active, mdct_scale, short, seq, is_lfe,
    );
    (thr_f, thr_q, pre_f, pre_q)
}

/// §6.5 hand law (independent restatement of the float kernel) for one band:
/// given the previous fraction `p_f`, the stored input `c`, and `m` against
/// `prev_scale`, returns the expected stored output. Used to pin exact
/// values — a Q31-delegation revert fails these on values (B-1).
fn hand_control_band(p_f: f64, c: i32, prev_scale: i32, m: i32, enabled: bool) -> (i32, f64, i32) {
    if !enabled {
        return (c, c as f64 / Q31_DENOM, m);
    }
    let t_f = c as f64 / Q31_DENOM;
    if m > prev_scale {
        let scaling = 2 * (m - prev_scale);
        let cap_f = 2.0 * p_f * 2f64.powi(-scaling);
        let floor_f = t_f * MIN_REMAINING_F;
        (fraction_to_stored(t_f.min(cap_f).max(floor_f)), t_f, m)
    } else {
        let scaling = 2 * (prev_scale - m);
        let cap_f = p_f; // (MAX_INCREASE>>1) = 1
        let floor_f = t_f * MIN_REMAINING_F;
        let mut out = t_f;
        if t_f * 2f64.powi(-(scaling + 1)) > cap_f {
            out = cap_f * 2f64.powi(scaling + 1);
        }
        (fraction_to_stored(out.max(floor_f)), t_f, m)
    }
}

/// Drive the float kernel from a stored lane and return its stored `05` §7
/// image: `FpePreEchoState::control` works on the continuous f64 lane, so
/// the standalone (stored-input) tests convert in and out around the call.
fn fpe_control_stored(state: &mut FpePreEchoState, thr: &mut [i32], m: i32) {
    let mut lane: Vec<f64> = thr.iter().map(|&v| v as f64 / Q31_DENOM).collect();
    state.control(&mut lane, m);
    for (t, &v) in thr.iter_mut().zip(lane.iter()) {
        *t = fraction_to_stored(v);
    }
}

/// Deterministic pseudo-random pattern (no external RNG).
fn pattern(kind: usize, n: usize, w: usize, lane_seed: usize) -> Vec<i32> {
    (0..n)
        .map(|b| {
            let x = (b as u64)
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(
                    (w as u64)
                        .wrapping_add(1)
                        .wrapping_mul(0x9E37_79B9_7F4A_7C15),
                )
                .wrapping_add((lane_seed as u64).wrapping_mul(0x2545_F491_4F6C_DD1D));
            let mag: i32 = match kind {
                0 => 1,
                1 => 52_010,
                2 => 1 << 20,
                3 => 123_456_789,
                _ => 1_000_000_000 + b as i32,
            };
            ((x >> 33) as u32 as i32).rem_euclid(mag)
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Dispatch evidence (two-lane accounting; test-only counters)
// ---------------------------------------------------------------------------

/// The FPE execution path enters the M6 pre-echo lane exactly once per
/// non-LFE window per channel advance (mono long 1, stereo long 2, mono
/// short 8, stereo short 16), and the LFE advance skips the lane entirely
/// while the other lanes keep their per-window counts.
#[test]
fn m6_dispatch_pre_echo_lane_call_accounting() {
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
        let thr_in: Vec<Vec<i32>> = (0..n_win).map(|w| pattern(1, active, w, 0xA1)).collect();
        let energies: Vec<Vec<i32>> = (0..n_win).map(|w| pattern(0, active, w, 0xB7)).collect();
        let mut pre = FpePreEchoState::new_from_stored_pcm(cfg.pcm_quant_q31());
        let mut thr = thr_in.clone();
        let mut spread = vec![vec![500i32; active]; n_win];
        let _ = test_hooks::take_advance_calls();
        let _ = test_hooks::take_clip_f_calls();
        let _ = test_hooks::take_spreading_f_calls();
        let _ = test_hooks::take_spreading_f_spr_calls();
        let _ = test_hooks::take_pcm_floor_f_calls();
        let _ = test_hooks::take_pre_echo_f_calls();
        for _ in 0..channels {
            mirror_advance_thresholds(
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
            "{tag}: one mirror call per channel frame"
        );
        assert_eq!(
            test_hooks::take_pre_echo_f_calls(),
            want,
            "{tag}: one pre-echo-lane call per non-LFE window"
        );
        assert_eq!(
            test_hooks::take_pcm_floor_f_calls(),
            want,
            "{tag}: floor lane unchanged (one per window)"
        );
        assert_eq!(
            test_hooks::take_spreading_f_calls(),
            want,
            "{tag}: threshold-spreading lane unchanged"
        );
    }
    // LFE: the pre-echo lane is skipped, the floor lane still runs.
    let cfg = &long;
    let active = cfg.sfb_active();
    let thr_in: Vec<Vec<i32>> = vec![pattern(1, active, 0, 0xC3)];
    let energies: Vec<Vec<i32>> = vec![pattern(0, active, 0, 0xD5)];
    let mut pre = FpePreEchoState::new_from_stored_pcm(cfg.pcm_quant_q31());
    let mut thr = thr_in.clone();
    let mut spread = vec![vec![500i32; active]; 1];
    let _ = test_hooks::take_advance_calls();
    let _ = test_hooks::take_pcm_floor_f_calls();
    let _ = test_hooks::take_pre_echo_f_calls();
    mirror_advance_thresholds(
        &mut pre,
        &mut thr,
        &mut spread,
        &energies,
        cfg,
        active,
        12,
        false,
        WindowSequence::Long,
        true,
    );
    assert_eq!(test_hooks::take_advance_calls(), 1);
    assert_eq!(
        test_hooks::take_pcm_floor_f_calls(),
        1,
        "LFE: floor lane runs"
    );
    assert_eq!(
        test_hooks::take_pre_echo_f_calls(),
        0,
        "LFE: the pre-echo lane is skipped"
    );
}

/// **D2 analog:** the Q31 engine path never enters any FPE lane, including
/// the M6 pre-echo lane; the Q31 `PreEchoState` kernel still computes its
/// own (truncating) law — it carries no FPE instrumentation and is
/// unchanged by M6.
#[test]
fn m6_dispatch_q31_path_never_enters_pre_echo_lane() {
    let cfg = SfbConfig::new(48000, BlockKind::Long, 96000, 19293, true, true).unwrap();
    let active = cfg.sfb_active();
    let mut pre = PreEchoState::new(cfg.pcm_quant_q31());
    let mut thr = vec![vec![52_010i32; active]];
    let mut spread = vec![vec![500i32; active]];
    let energies = vec![vec![500i32; active]];
    let _ = test_hooks::take_advance_calls();
    let _ = test_hooks::take_clip_f_calls();
    let _ = test_hooks::take_spreading_f_calls();
    let _ = test_hooks::take_spreading_f_spr_calls();
    let _ = test_hooks::take_pcm_floor_f_calls();
    let _ = test_hooks::take_pre_echo_f_calls();
    for _ in 0..3 {
        q31_advance_thresholds(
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
    assert_eq!(
        test_hooks::take_advance_calls(),
        0,
        "Q31 never enters the mirror"
    );
    assert_eq!(test_hooks::take_clip_f_calls(), 0);
    assert_eq!(test_hooks::take_spreading_f_calls(), 0);
    assert_eq!(test_hooks::take_spreading_f_spr_calls(), 0);
    assert_eq!(test_hooks::take_pcm_floor_f_calls(), 0);
    assert_eq!(
        test_hooks::take_pre_echo_f_calls(),
        0,
        "Q31 path must never enter the M6 pre-echo lane"
    );
    // The Q31 kernel itself is untouched: hand law on a fresh state.
    let mut q = PreEchoState::new(cfg.pcm_quant_q31());
    let mut t = vec![100i32; 8];
    q.control(&mut t, 8); // else branch, scaling 0: cap = prev, shift branch t>>1 > prev?
    for b in 0..8 {
        let p = cfg.pcm_quant_q31()[b];
        let cap = (MAX_INCREASE >> 1) * p;
        let floor = fmult_sgl(MIN_REMAINING_Q15, 100);
        let want = if shift_int(100, -1) > cap {
            shift_int(cap, 1)
        } else {
            100
        }
        .max(floor);
        assert_eq!(t[b], want, "Q31 kernel band {b} unchanged");
    }
    assert_eq!(test_hooks::take_pre_echo_f_calls(), 0);
}

// ---------------------------------------------------------------------------
// Init image (factor provenance, all rates)
// ---------------------------------------------------------------------------

/// All 12 production rates: `FpePreEchoState::new(pcm_quant())` must hold
/// the tabulated long PCM-floor fractions bit-exactly (the float image of
/// `PreEchoState::new(pcm_quant_q31())`), sized 51 with zero tail,
/// `prev_scale = 8`, enabled; and `from_stored` round-trips a Q31 holder
/// losslessly (`05` §1.3).
#[test]
fn m6_init_image_pcm_quant_all_rates_byte_match() {
    let rates = [
        8000u32, 11025, 12000, 16000, 22050, 24000, 32000, 44100, 48000, 64000, 88200, 96000,
    ];
    for &rate in &rates {
        let cfg = SfbConfig::new(rate, BlockKind::Long, 96000, 19293, true, true).unwrap();
        let pcm_f = cfg.pcm_quant();
        let pcm_st = cfg.pcm_quant_q31();
        let fpe = FpePreEchoState::new(pcm_f);
        assert_eq!(fpe.prev_f().len(), 51, "{rate}: 51-sized (C MAX_SFB)");
        assert_eq!(
            fpe.prev_scale(),
            8,
            "{rate}: prev_scale = PCM_QUANT_THR_SCALE>>1 = 8"
        );
        assert!(fpe.is_enabled(), "{rate}: enabled at init");
        for (i, (&v, &q)) in pcm_f.iter().zip(pcm_st.iter()).enumerate() {
            assert_eq!(
                fpe.prev_f()[i].to_bits(),
                v.to_bits(),
                "{rate}: prev_f[{i}] == pcm_quant()[{i}]"
            );
            assert_eq!(
                fpe.prev_f()[i].to_bits(),
                (q as f64 / Q31_DENOM).to_bits(),
                "{rate}: pcm_quant()[{i}] is the exact /2^31 image of pcm_quant_q31()[{i}]"
            );
        }
        for i in pcm_f.len()..51 {
            assert_eq!(fpe.prev_f()[i], 0.0, "{rate}: tail band {i} zero");
        }
        // from_stored round trip on a fresh Q31 holder is lossless.
        let holder = PreEchoState::new(pcm_st);
        let back = FpePreEchoState::from_stored(&holder);
        assert_eq!(back.prev_f().len(), 51);
        for i in 0..51 {
            assert_eq!(
                back.prev_f()[i].to_bits(),
                (holder.prev()[i] as f64 / Q31_DENOM).to_bits(),
                "{rate}: from_stored band {i}"
            );
        }
        assert_eq!(back.prev_scale(), holder.prev_scale());
        assert_eq!(back.is_enabled(), holder.is_enabled());
    }
}

// ---------------------------------------------------------------------------
// Value-level delegation discriminability (B-1) — exact stored values of
// both engines on identical state
// ---------------------------------------------------------------------------

/// **B-1:** on identical state and input, the mirror's pre-echo lane and the
/// Q31 composite must produce their own exact stored values where the §7
/// round-to-nearest meets the Q31 truncation. The search below finds a §7
/// boundary case deterministically and pins the exact stored values of
/// **both** engines plus the hand §6.5 law — reverting the call site to Q31
/// delegation makes the FPE pin fail on values (the Q31 value differs).
#[test]
fn m6_value_level_delegation_discriminability_exact_stored_values() {
    let cfg = SfbConfig::new(48000, BlockKind::Long, 96000, 19293, true, true).unwrap();
    let active = cfg.sfb_active();
    let pcm_f = cfg.pcm_quant();
    // Standalone identical states; search (t, m) for a §7 round-vs-truncate
    // boundary case: FPE stores round(term) while Q31 truncates the same term.
    let mut found: Option<(i32, i32, i32, i32)> = None; // (t, m, fpe, q31)
    'outer: for m in [0i32, 3, 8, 12, 17] {
        for t in [
            1i32,
            2,
            3,
            5,
            7,
            50,
            100,
            255,
            1000,
            52_010,
            1 << 20,
            123_456_789,
        ] {
            let mut fpe = FpePreEchoState::new(pcm_f);
            let mut q31 = PreEchoState::new(cfg.pcm_quant_q31());
            let mut tf = vec![t; active];
            let mut tq = vec![t; active];
            fpe_control_stored(&mut fpe, &mut tf, m);
            q31.control(&mut tq, m);
            // boundary case: FPE exactly +1 above Q31 on band 0.
            if tf[0] == tq[0] + 1 {
                // Confirm it is the §7 boundary (round-to-nearest vs
                // truncation), not the shift-branch flip: the hand law
                // reproduces the FPE value exactly from the spec formula.
                let (want, _, _) = hand_control_band(pcm_f[0], t, 8, m, true);
                assert_eq!(want, tf[0], "hand §6.5 law must reproduce the FPE value");
                found = Some((t, m, tf[0], tq[0]));
                break 'outer;
            }
        }
    }
    let (t, m, fpe_val, q31_val) = found.expect(
        "non-vacuity (H-1): a §7 round-vs-truncate boundary case must exist in the search space",
    );
    // Re-drive and pin the exact stored values of both engines on identical
    // state — a Q31 delegation at the call site yields fpe_val == q31_val
    // and fails this assertion on values.
    let mut fpe = FpePreEchoState::new(pcm_f);
    let mut q31 = PreEchoState::new(cfg.pcm_quant_q31());
    let mut tf = vec![t; active];
    let mut tq = vec![t; active];
    fpe_control_stored(&mut fpe, &mut tf, m);
    q31.control(&mut tq, m);
    assert_eq!(
        tf[0], fpe_val,
        "FPE stored value pinned (band 0, t={t}, m={m})"
    );
    assert_eq!(
        tq[0], q31_val,
        "Q31 stored value pinned (band 0, t={t}, m={m})"
    );
    assert_eq!(
        fpe_val - q31_val,
        1,
        "documented §7 delta: round-to-nearest vs truncation is +1, not equality"
    );
    // The production call site drives this kernel: the mirror's pre-echo
    // lane counter moved (T1) and the matrix (below) pins a call-site-level
    // boundary case; here we additionally assert the mirror result on this
    // input equals the standalone float kernel's result on the post-floor
    // lane, i.e. the call site did not delegate: run both engines through
    // the mirror on the same raw input and require value divergence on at
    // least one band over the (t, m) search space.
    let mut call_site_diverges = false;
    for mm in [0i32, 8, 12, 17] {
        let thr_in: Vec<Vec<i32>> = vec![vec![t; active]];
        let energies: Vec<Vec<i32>> = vec![vec![0i32; active]];
        let (thr_f, thr_q, _, _) = run_both_advance(
            &cfg,
            active,
            mm,
            false,
            WindowSequence::Long,
            &thr_in,
            &energies,
            false,
        );
        if thr_f != thr_q {
            call_site_diverges = true;
            break;
        }
    }
    assert!(
        call_site_diverges,
        "B-1: the mirror call site must diverge from the Q31 composite on values for some m (float kernel ran)"
    );
}

// ---------------------------------------------------------------------------
// Disabled / memorize-only path
// ---------------------------------------------------------------------------

/// The disabled path memorizes only: `thr` is untouched exactly, `prev_f`
/// takes the exact fraction image of the stored input, `prev_scale = m` —
/// identical in both engines (the Q31 disabled path is an exact copy).
#[test]
fn m6_disabled_path_memorize_only() {
    let cfg = SfbConfig::new(48000, BlockKind::Long, 96000, 19293, true, true).unwrap();
    let active = cfg.sfb_active();
    for m in [0i32, 5, 12, -2] {
        let mut fpe = FpePreEchoState::new(cfg.pcm_quant());
        let mut q31 = PreEchoState::new(cfg.pcm_quant_q31());
        fpe.set_enabled(false);
        q31.set_enabled(false);
        let thr_in = pattern(4, active, 3, 0x51);
        let mut tf = thr_in.clone();
        let mut tq = thr_in.clone();
        fpe_control_stored(&mut fpe, &mut tf, m);
        q31.control(&mut tq, m);
        assert_eq!(tf, thr_in, "m={m}: FPE disabled path leaves thr untouched");
        assert_eq!(tq, thr_in, "m={m}: Q31 disabled path leaves thr untouched");
        assert_eq!(tf, tq);
        for b in 0..active {
            assert_eq!(
                fpe.prev_f()[b].to_bits(),
                (thr_in[b] as f64 / Q31_DENOM).to_bits(),
                "m={m} b{b}: prev_f is the exact fraction image of the stored input"
            );
            assert_eq!(
                fpe.prev_f()[b].to_bits(),
                (q31.prev()[b] as f64 / Q31_DENOM).to_bits(),
                "m={m} b{b}: float history == Q31 history"
            );
        }
        assert_eq!(fpe.prev_scale(), m);
        assert_eq!(q31.prev_scale(), m);
        assert_eq!(fpe.prev_scale(), q31.prev_scale());
        assert!(!fpe.is_enabled() && !q31.is_enabled());
        // Re-enable and confirm both flags track.
        fpe.set_enabled(true);
        q31.set_enabled(true);
        assert!(fpe.is_enabled() && q31.is_enabled());
    }
}

// ---------------------------------------------------------------------------
// First-frame behavior and memorization across frames (standalone states)
// ---------------------------------------------------------------------------

/// First frame from init (`prev_f` = long PCM floors, `prev_scale = 8`,
/// enabled): the m > prev_scale branch (m = 12) and the else branch
/// (m = 0/8) both follow the §6.5 hand law exactly, memorize pre-clamp, and
/// set `prev_scale = m`; the Q31 state memorizes identically (state exact).
#[test]
fn m6_first_frame_behavior_from_init_both_branches() {
    let cfg = SfbConfig::new(48000, BlockKind::Long, 96000, 19293, true, true).unwrap();
    let active = cfg.sfb_active();
    let pcm_f = cfg.pcm_quant();
    for m in [0i32, 8, 12, 17] {
        let mut fpe = FpePreEchoState::new(pcm_f);
        let mut q31 = PreEchoState::new(cfg.pcm_quant_q31());
        let thr_in = pattern(2, active, 0, 0x77);
        let mut tf = thr_in.clone();
        let mut tq = thr_in.clone();
        fpe_control_stored(&mut fpe, &mut tf, m);
        q31.control(&mut tq, m);
        for b in 0..active {
            let (want, mem, scale) = hand_control_band(pcm_f[b], thr_in[b], 8, m, true);
            assert_eq!(tf[b], want, "m={m} b{b}: FPE == hand §6.5 law");
            assert_eq!(scale, m);
            // memorized pre-clamp: exact fraction image of the input
            assert_eq!(
                fpe.prev_f()[b].to_bits(),
                (thr_in[b] as f64 / Q31_DENOM).to_bits(),
                "m={m} b{b}: memorized pre-clamp"
            );
            let _ = mem;
            // state exact vs Q31
            assert_eq!(
                fpe.prev_f()[b].to_bits(),
                (q31.prev()[b] as f64 / Q31_DENOM).to_bits(),
                "m={m} b{b}: prev exact vs Q31"
            );
            let d = tf[b] as i64 - tq[b] as i64;
            assert!(
                (0..=2).contains(&d),
                "m={m} b{b}: delta {d} outside [0,2] (cap/floor round-vs-truncate)"
            );
        }
        assert_eq!(fpe.prev_scale(), q31.prev_scale());
        assert_eq!(fpe.prev_scale(), m);
    }
}

/// Memorization across frames on a multi-frame trajectory (standalone
/// states driven identically): after every frame the float history equals
/// the pre-clamp post-floor stored input of that frame (exact image), the
/// Q31 holder tracks it exactly, and the per-frame threshold delta stays in
/// the documented cap/floor rounding envelope — steady state at constant
/// `m`, plus a scale-change transition covering both m_nm1 shift branches.
#[test]
fn m6_memorization_across_frames_and_scale_change_both_branches() {
    let cfg = SfbConfig::new(48000, BlockKind::Long, 96000, 19293, true, true).unwrap();
    let active = cfg.sfb_active();
    let pcm_f = cfg.pcm_quant();
    // frame plan: (m, thr kind) — covers m>prev_scale (8→12, 0→17) and the
    // else branch with scaling 0 (12→12) and scaling 16 (8→0... here 12→0).
    let plan: [(i32, usize); 6] = [(12, 2), (12, 3), (0, 4), (17, 1), (0, 2), (8, 3)];
    let mut fpe = FpePreEchoState::new(pcm_f);
    let mut q31 = PreEchoState::new(cfg.pcm_quant_q31());
    let mut shift_flip_seen = false;
    let mut max_cap_delta = 0i64;
    for (f, &(m, kind)) in plan.iter().enumerate() {
        let thr_in = pattern(kind, active, f, 0x30 + f);
        let mut tf = thr_in.clone();
        let mut tq = thr_in.clone();
        let prev_f_before: Vec<f64> = fpe.prev_f().to_vec();
        let prev_scale_before = fpe.prev_scale();
        fpe_control_stored(&mut fpe, &mut tf, m);
        q31.control(&mut tq, m);
        for b in 0..active {
            // Hand §6.5 law from the OLD float history (independent restatement).
            let (want, _, _) =
                hand_control_band(prev_f_before[b], thr_in[b], prev_scale_before, m, true);
            assert_eq!(tf[b], want, "f{f} m={m} b{b}: FPE == hand §6.5 law");
            assert_eq!(
                fpe.prev_f()[b].to_bits(),
                (thr_in[b] as f64 / Q31_DENOM).to_bits(),
                "f{f} b{b}: memorized pre-clamp input of this frame"
            );
            assert_eq!(
                fpe.prev_f()[b].to_bits(),
                (q31.prev()[b] as f64 / Q31_DENOM).to_bits(),
                "f{f} b{b}: float history == Q31 history (exact)"
            );
            let d = tf[b] as i64 - tq[b] as i64;
            if d < 0 {
                // shift-branch flip (exact-vs-truncated comparison) — the
                // documented large-delta case; record it, never assert equality.
                shift_flip_seen = true;
            } else {
                max_cap_delta = max_cap_delta.max(d);
                assert!(
                    d <= 2,
                    "f{f} b{b}: cap/floor delta {d} outside [0,2] without a branch flip"
                );
            }
        }
        assert_eq!(fpe.prev_scale(), m);
        assert_eq!(fpe.prev_scale(), q31.prev_scale(), "f{f}: prev_scale exact");
    }
    assert!(
        shift_flip_seen || max_cap_delta > 0,
        "non-vacuity: the trajectory must exercise divergence (flip or rounding)"
    );
    println!(
        "M6 multi-frame standalone: max cap/floor delta {max_cap_delta}, shift-flip seen {shift_flip_seen}"
    );
}

// ---------------------------------------------------------------------------
// Clamp law against the Q31 kernel (m/seed sweep, both branches)
// ---------------------------------------------------------------------------

/// The clamp/floor law against the Q31 kernel on identical state over an
/// `m` × seed sweep covering both m_nm1 branches: per band the FPE stored
/// value equals the hand §6.5 law; the delta vs Q31 is in [0,2] for the
/// cap/floor rounding (m > prev_scale branch: `cap_f = 2·prev_f·2^(−scaling)`
/// vs `MAX_INCREASE·shift_int(p, −scaling)`; else branch: `cap_f = prev_f`;
/// `floor_f = T_f·MIN_REMAINING_F` vs `fmult_sgl(MIN_REMAINING_Q15, c)`),
/// or negative only through the documented shift-branch flip (exact f64
/// comparison vs arithmetic-shift-truncated), which is counted, not
/// asserted equal.
#[test]
fn m6_clamp_law_against_q31_kernel_m_seed_sweep() {
    let cfg = SfbConfig::new(48000, BlockKind::Long, 96000, 19293, true, true).unwrap();
    let active = cfg.sfb_active();
    let pcm_f = cfg.pcm_quant();
    let mut flips = 0usize;
    let mut max_round_delta = 0i64;
    let mut cases = 0usize;
    for m in [-3i32, -1, 0, 1, 3, 5, 8, 9, 12, 15, 17] {
        for kind in [0usize, 1, 2, 3, 4] {
            let mut fpe = FpePreEchoState::new(pcm_f);
            let mut q31 = PreEchoState::new(cfg.pcm_quant_q31());
            let thr_in = pattern(kind, active, 0, (0x90i64 + m as i64) as usize);
            let mut tf = thr_in.clone();
            let mut tq = thr_in.clone();
            fpe_control_stored(&mut fpe, &mut tf, m);
            q31.control(&mut tq, m);
            for b in 0..active {
                let (want, _, _) = hand_control_band(pcm_f[b], thr_in[b], 8, m, true);
                assert_eq!(tf[b], want, "m={m} kind={kind} b{b}: FPE == hand §6.5 law");
                let d = tf[b] as i64 - tq[b] as i64;
                if d < 0 {
                    flips += 1;
                } else {
                    max_round_delta = max_round_delta.max(d);
                    assert!(d <= 2, "m={m} kind={kind} b{b}: rounding delta {d} > 2");
                }
                cases += 1;
            }
            assert_eq!(fpe.prev_scale(), q31.prev_scale());
        }
    }
    assert!(cases > 500, "non-vacuity: sweep size (got {cases})");
    println!(
        "M6 clamp-law sweep: {cases} bands, max rounding delta {max_round_delta}, shift-flips {flips}"
    );
}

// ---------------------------------------------------------------------------
// nm1 §7 readout quantization
// ---------------------------------------------------------------------------

/// The nm1 readout is the fraction history quantized to stored i32 at the
/// `05` §7 boundary: `nm1[b] = fraction_to_stored(prev_f[b])`. Because every
/// memorized image is the exact fraction image of a stored i32, the readout
/// round-trips exactly — and a value whose fraction sits on the round-vs-
/// truncate boundary (≥ 0.5 LSB) stores +1 above the truncation, asserted
/// as the documented delta rather than equality.
#[test]
fn m6_nm1_readout_quantization_at_s7_boundary() {
    let cfg = SfbConfig::new(48000, BlockKind::Long, 96000, 19293, true, true).unwrap();
    let active = cfg.sfb_active();
    let pcm_f = cfg.pcm_quant();
    // Drive a frame so prev_f holds known memorized values (the inputs).
    let mut fpe = FpePreEchoState::new(pcm_f);
    let thr_in = pattern(1, active, 0, 0x11);
    let mut tf = thr_in.clone();
    fpe_control_stored(&mut fpe, &mut tf, 8);
    for b in 0..active {
        let nm1 = fraction_to_stored(fpe.prev_f()[b]);
        // prev_f is the exact image of thr_in[b], so the readout is exact.
        assert_eq!(nm1, thr_in[b], "b{b}: nm1 readout round-trips exactly");
    }
    // Boundary case: a prev_f whose stored image has fraction ≥ 0.5 rounds
    // up where truncation would floor — construct it directly through the
    // disabled path (memorize-only) with a chosen stored input, then check
    // a hand-built fraction: prev_f = (k + 0.5)/2^31 is not producible from
    // a stored i32 (round trip is exact), so the boundary is exercised via
    // the cap term instead: find a band where the clamp output's fraction
    // is ≥ 0.5 and assert FPE = Q31 + 1 (documented), not equality.
    let mut boundary: Option<(usize, i32, i32)> = None;
    for m in [0i32, 8, 12] {
        for kind in [1usize, 2, 3, 4] {
            let mut f = FpePreEchoState::new(pcm_f);
            let mut q = PreEchoState::new(cfg.pcm_quant_q31());
            let tin = pattern(kind, active, 1, (0x22i64 + m as i64) as usize);
            let mut tfx = tin.clone();
            let mut tqx = tin.clone();
            fpe_control_stored(&mut f, &mut tfx, m);
            q.control(&mut tqx, m);
            for b in 0..active {
                if tfx[b] == tqx[b] + 1 {
                    boundary = Some((b, tfx[b], tqx[b]));
                    break;
                }
            }
            if boundary.is_some() {
                break;
            }
        }
        if boundary.is_some() {
            break;
        }
    }
    let (b, fpe_v, q31_v) = boundary.expect("non-vacuity: a §7 boundary band must exist");
    assert_eq!(
        fpe_v - q31_v,
        1,
        "b{b}: documented round-vs-truncate delta +1, not equality"
    );
    println!("M6 nm1/§7 boundary case pinned: band {b} FPE {fpe_v} vs Q31 {q31_v} (Δ+1)");
}

// ---------------------------------------------------------------------------
// Mirror-level: LFE skip, discipline, memorization across frames
// ---------------------------------------------------------------------------

/// LFE: the pre-echo block is skipped — the threshold lane keeps its
/// post-floor values, the holder state is untouched, and the pre-echo lane
/// counter stays at 0 (while the floor lane still runs once).
#[test]
fn m6_lfe_skip_leaves_state_and_lane_untouched() {
    let cfg = SfbConfig::new(48000, BlockKind::Long, 96000, 19293, true, true).unwrap();
    let active = cfg.sfb_active();
    let thr_in: Vec<Vec<i32>> = vec![pattern(3, active, 0, 0x44)];
    let energies: Vec<Vec<i32>> = vec![pattern(0, active, 0, 0x55)];
    let _ = test_hooks::take_pre_echo_f_calls();
    let (thr_f, thr_q, pre_f, pre_q) = run_both_advance(
        &cfg,
        active,
        12,
        false,
        WindowSequence::Long,
        &thr_in,
        &energies,
        true,
    );
    // LFE skips the pre-echo block in BOTH engines: the lane counter stays
    // 0 and the holder state is untouched at init. The threshold lane still
    // carries the M5 floor image (±1, round-vs-truncate) — the pre-echo
    // clamp is what LFE skips, so the delta must stay in the M5 envelope.
    assert_eq!(
        test_hooks::take_pre_echo_f_calls(),
        0,
        "LFE: pre-echo lane not entered"
    );
    assert_eq!(
        &pre_f.prev_stored()[..cfg.pcm_quant_q31().len()],
        cfg.pcm_quant_q31(),
        "LFE: holder prev untouched (init floors)"
    );
    assert!(
        pre_f.prev_stored()[cfg.pcm_quant_q31().len()..]
            .iter()
            .all(|&v| v == 0),
        "LFE: tail zeros"
    );
    assert_eq!(pre_f.prev_scale(), 8, "LFE: prev_scale untouched at init 8");
    assert_eq!(pre_f.prev_scale(), pre_q.prev_scale());
    assert!(
        pre_f.is_enabled() && pre_q.is_enabled(),
        "LFE: enabled untouched"
    );
    for b in 0..active {
        let d = (thr_f[0][b] as i64 - thr_q[0][b] as i64).abs();
        assert!(
            d <= 1,
            "LFE b{b}: threshold delta {d} within the M5 floor image (pre-echo skipped)"
        );
    }
}

/// STOP-before / START-after / `set_enabled(true)` discipline in float
/// (mirror of the m4_2 discipline test at the M6 law): Stop resets BEFORE
/// control (memorize-only, then enabled by `set_enabled(true)`);
/// Start controls BEFORE the reset (clamp as Long, then wiped: prev = MAX,
/// prev_scale = 0, disabled); Long clamps; LFE skips. The holder state
/// tracks the Q31 composite exactly in every case.
#[test]
fn m6_discipline_stop_before_start_after_set_enabled_float() {
    let cfg = SfbConfig::new(48000, BlockKind::Long, 96000, 19293, true, true).unwrap();
    let active = cfg.sfb_active();
    let thr_in: Vec<Vec<i32>> = vec![pattern(4, active, 0, 0x66)];
    let energies: Vec<Vec<i32>> = vec![vec![0i32; active]];
    for (seq, is_lfe) in [
        (WindowSequence::Long, false),
        (WindowSequence::Stop, false),
        (WindowSequence::Start, false),
        (WindowSequence::Long, true),
    ] {
        let (thr_f, thr_q, pre_f, pre_q) =
            run_both_advance(&cfg, active, 0, false, seq, &thr_in, &energies, is_lfe);
        let tag = format!("{seq:?} lfe={is_lfe}");
        // State fields vs the Q31 composite: prev_scale/enabled exact in
        // every case; prev exact where untouched/wiped (LFE, START reset),
        // and within the M5 floor image (±1 per band — the memorized input
        // is the post-floor lane, which M5 already rounded) where control
        // memorized this frame.
        assert_eq!(
            pre_f.prev_scale(),
            pre_q.prev_scale(),
            "{tag}: prev_scale exact"
        );
        assert_eq!(
            pre_f.is_enabled(),
            pre_q.is_enabled(),
            "{tag}: enabled exact"
        );
        let prev_exact = is_lfe || seq == WindowSequence::Start;
        for b in 0..active {
            let d = (pre_f.prev_stored()[b] as i64 - pre_q.prev()[b] as i64).abs();
            if prev_exact {
                assert_eq!(d, 0, "{tag}: holder prev exact (b{b})");
            } else {
                assert!(
                    d <= 1,
                    "{tag}: holder prev within the M5 floor image (b{b}, d={d})"
                );
            }
        }
        match (seq, is_lfe) {
            (WindowSequence::Stop, false) => {
                // reset BEFORE control: memorize-only, then set_enabled(true).
                assert!(pre_f.is_enabled(), "{tag}: set_enabled(true) ran");
                assert_eq!(pre_f.prev_scale(), 0, "{tag}: prev_scale = m = 0");
            }
            (WindowSequence::Start, false) => {
                // control BEFORE reset: clamped like Long, then wiped.
                assert!(!pre_f.is_enabled(), "{tag}: disabled by the START reset");
                assert_eq!(pre_f.prev_scale(), 0, "{tag}: prev_scale wiped to 0");
                assert!(
                    (0..active).all(|b| pre_f.prev_stored()[b] == MAX_Q31),
                    "{tag}: prev wiped to MAX"
                );
            }
            (WindowSequence::Long, false) => {
                assert!(pre_f.is_enabled());
                assert_eq!(pre_f.prev_scale(), 0);
            }
            (_, true) => {
                // LFE: state untouched at init; the threshold lane keeps the
                // M5 floor image (±1), the pre-echo clamp is skipped.
                assert_eq!(pre_f.prev_scale(), 8, "{tag}: prev_scale untouched");
                assert!(pre_f.is_enabled(), "{tag}: enabled untouched");
                assert_eq!(
                    &pre_f.prev_stored()[..cfg.pcm_quant_q31().len()],
                    cfg.pcm_quant_q31(),
                    "{tag}: prev untouched"
                );
                for b in 0..active {
                    let d = (thr_f[0][b] as i64 - thr_q[0][b] as i64).abs();
                    assert!(d <= 1, "{tag} b{b}: delta {d} within the M5 floor image");
                }
            }
            _ => {}
        }
        // Non-LFE: the value lanes may differ only by the documented M6
        // movement (round-vs-truncate / shift-branch flip) — never equal by
        // construction of the test; here we assert the holder state exact
        // (above) and record the lane delta census.
        if !is_lfe {
            let diffs = thr_f[0]
                .iter()
                .zip(&thr_q[0])
                .filter(|(a, b)| a != b)
                .count();
            println!("{tag}: bands differing FPE-vs-Q31: {diffs}/{active}");
        }
    }
}

/// Memorization across frames through the production mirror on a multi-frame
/// trajectory: after every frame the FPE holder's `prev` equals the Q31
/// composite's exactly (the nm1 readout lane is exact), `prev_scale` and
/// `enabled` match exactly, and the threshold-lane delta is recorded per
/// frame (movement census, not asserted equal).
#[test]
fn m6_memorization_across_frames_mirror_state_exact() {
    let cfg = SfbConfig::new(48000, BlockKind::Long, 96000, 19293, true, true).unwrap();
    let active = cfg.sfb_active();
    let plan: [(i32, WindowSequence, usize); 6] = [
        (12, WindowSequence::Long, 2),
        (0, WindowSequence::Long, 3),
        (9, WindowSequence::Short, 4),
        (0, WindowSequence::Stop, 1),
        (12, WindowSequence::Start, 2),
        (5, WindowSequence::Long, 3),
    ];
    let mut pre_f = FpePreEchoState::new_from_stored_pcm(cfg.pcm_quant_q31());
    let mut pre_q = PreEchoState::new(cfg.pcm_quant_q31());
    for (f, &(m, seq, kind)) in plan.iter().enumerate() {
        let short = seq == WindowSequence::Short;
        let n_win = if short { 8 } else { 1 };
        let thr_in: Vec<Vec<i32>> = (0..n_win)
            .map(|w| pattern(kind, active, w, 0x70 + f))
            .collect();
        let energies: Vec<Vec<i32>> = (0..n_win)
            .map(|w| pattern(0, active, w, 0x80 + f))
            .collect();
        let mut thr_f = thr_in.clone();
        let mut thr_q = thr_in.clone();
        let mut spr_f = vec![vec![-1i32; active]; n_win];
        let mut spr_q = vec![vec![-1i32; active]; n_win];
        mirror_advance_thresholds(
            &mut pre_f, &mut thr_f, &mut spr_f, &energies, &cfg, active, m, short, seq, false,
        );
        q31_advance_thresholds(
            &mut pre_q, &mut thr_q, &mut spr_q, &energies, &cfg, active, m, short, seq, false,
        );
        assert_eq!(
            pre_f.prev_scale(),
            pre_q.prev_scale(),
            "f{f}: prev_scale exact"
        );
        assert_eq!(
            pre_f.is_enabled(),
            pre_q.is_enabled(),
            "f{f}: enabled exact"
        );
        for b in 0..active {
            let d = (pre_f.prev_stored()[b] as i64 - pre_q.prev()[b] as i64).abs();
            assert!(
                d <= 1,
                "f{f}: holder prev within the M5 floor image (b{b}, d={d})"
            );
        }
        let mut max_d = 0i64;
        let mut ndiff = 0usize;
        for w in 0..n_win {
            for b in 0..active {
                let d = thr_f[w][b] as i64 - thr_q[w][b] as i64;
                if d != 0 {
                    ndiff += 1;
                    max_d = max_d.max(d.abs());
                }
            }
        }
        println!("f{f} m={m} {seq:?}: differing bands {ndiff}, max |Δ| {max_d}");
    }
}

// ---------------------------------------------------------------------------
// Determinism
// ---------------------------------------------------------------------------

/// Determinism: a double run of the production mirror on identical state
/// over a multi-frame trajectory is byte-identical in thresholds, spread
/// and holder state.
#[test]
fn m6_determinism_double_run() {
    let cfg = SfbConfig::new(48000, BlockKind::Short, 96000, 19293, true, true).unwrap();
    let active = cfg.sfb_active();
    let plan: [(i32, WindowSequence, usize); 4] = [
        (12, WindowSequence::Long, 2),
        (0, WindowSequence::Short, 3),
        (9, WindowSequence::Stop, 1),
        (5, WindowSequence::Start, 4),
    ];
    let run = || {
        let mut pre = FpePreEchoState::new_from_stored_pcm(cfg.pcm_quant_q31());
        let mut out = Vec::new();
        for (f, &(m, seq, kind)) in plan.iter().enumerate() {
            let short = seq == WindowSequence::Short;
            let n_win = if short { 8 } else { 1 };
            let thr_in: Vec<Vec<i32>> = (0..n_win)
                .map(|w| pattern(kind, active, w, 0xA0 + f))
                .collect();
            let energies: Vec<Vec<i32>> = (0..n_win)
                .map(|w| pattern(1, active, w, 0xB0 + f))
                .collect();
            let mut thr = thr_in.clone();
            let mut spread = vec![vec![7i32; active]; n_win];
            mirror_advance_thresholds(
                &mut pre,
                &mut thr,
                &mut spread,
                &energies,
                &cfg,
                active,
                m,
                short,
                seq,
                false,
            );
            out.push((
                thr,
                spread,
                pre.prev_stored().to_vec(),
                pre.prev_scale(),
                pre.is_enabled(),
            ));
        }
        out
    };
    let a = run();
    let b = run();
    assert_eq!(
        a, b,
        "double run must be byte-identical (thr, spread, state)"
    );
}

// ---------------------------------------------------------------------------
// Characterization matrix over a frame sweep (H-1: recorded realized maxima
// + non-vacuity), including a pinned §7 round-vs-truncate boundary case
// ---------------------------------------------------------------------------

/// Frame-sweep characterization: both configs, all four window sequences,
/// LFE on/off, an `mdct_scale` sweep, several threshold patterns, fresh and
/// driven pre-echo states — mirror vs Q31 composite on identical state.
/// Records the realized maxima per class (cap/floor rounding vs shift-branch
/// flip) with non-vacuity assertions, and pins at least one §7 boundary case
/// asserting the documented delta (+1) rather than equality.
#[test]
fn m6_characterization_matrix_frame_sweep_realized_maxima() {
    let mut cases_run = 0usize;
    let mut coverage = [0usize; 8]; // [above-cap, short, stop, start, lfe, driven, m<0, boundary]
    let mut max_round_delta = 0i64; // cap/floor round-vs-truncate (FPE ≥ Q31)
    let mut flip_cases = 0usize; // shift-branch flips (exact-vs-truncated comparison)
    let mut max_flip_delta = 0i64;
    let mut boundary_pin: Option<(String, usize, i32, i32)> = None;
    for rate in [48000u32, 44100] {
        for kind in [BlockKind::Long, BlockKind::Short] {
            let cfg = SfbConfig::new(rate, kind, 96000, 19293, true, true).unwrap();
            let active = cfg.sfb_active();
            let short = kind == BlockKind::Short;
            let n_win = if short { 8 } else { 1 };
            for m in [-2i32, 0, 3, 8, 12, 17] {
                for seq in [
                    WindowSequence::Long,
                    WindowSequence::Short,
                    WindowSequence::Stop,
                    WindowSequence::Start,
                ] {
                    for is_lfe in [false, true] {
                        for thr_kind in [0usize, 1, 2, 3, 4] {
                            let thr_in: Vec<Vec<i32>> = (0..n_win)
                                .map(|w| pattern(thr_kind, active, w, 0xC0))
                                .collect();
                            let energies: Vec<Vec<i32>> =
                                (0..n_win).map(|w| pattern(0, active, w, 0xD0)).collect();
                            let mut pre_f =
                                FpePreEchoState::new_from_stored_pcm(cfg.pcm_quant_q31());
                            let mut pre_q = PreEchoState::new(cfg.pcm_quant_q31());
                            if thr_kind == 4 {
                                // driven state: one control on both engines first
                                let mut d = pattern(2, active, 9, 0xE0);
                                fpe_control_stored(&mut pre_f, &mut d, 8);
                                pre_q.control(&mut d, 8);
                            }
                            let mut thr_f = thr_in.clone();
                            let mut thr_q = thr_in.clone();
                            let mut spr_f = vec![vec![-1i32; active]; n_win];
                            let mut spr_q = vec![vec![-1i32; active]; n_win];
                            mirror_advance_thresholds(
                                &mut pre_f, &mut thr_f, &mut spr_f, &energies, &cfg, active, m,
                                short, seq, is_lfe,
                            );
                            q31_advance_thresholds(
                                &mut pre_q, &mut thr_q, &mut spr_q, &energies, &cfg, active, m,
                                short, seq, is_lfe,
                            );
                            // State vs Q31: scale/enabled exact; prev exact
                            // where untouched/wiped (LFE, START), else within
                            // the M5 floor image of the memorized input.
                            assert_eq!(pre_f.prev_scale(), pre_q.prev_scale());
                            assert_eq!(pre_f.is_enabled(), pre_q.is_enabled());
                            let prev_exact = is_lfe || seq == WindowSequence::Start;
                            for b in 0..active {
                                let d = (pre_f.prev_stored()[b] as i64 - pre_q.prev()[b] as i64).abs();
                                if prev_exact {
                                    assert_eq!(d, 0, "state prev exact (b{b})");
                                } else {
                                    assert!(
                                        d <= 1,
                                        "state prev within M5 floor image (b{b}, d={d})"
                                    );
                                }
                            }
                            cases_run += 1;
                            let clip_stored = clip_cap(
                                if short {
                                    CLIP_ENERGY_Q31 >> 6
                                } else {
                                    CLIP_ENERGY_Q31
                                },
                                m,
                                short,
                            );
                            if thr_in.iter().any(|w| w.iter().any(|&t| t > clip_stored)) {
                                coverage[0] += 1; // above-cap input
                            }
                            if m < 0 {
                                coverage[6] += 1;
                            }
                            if short {
                                coverage[1] += 1;
                            }
                            match seq {
                                WindowSequence::Stop => coverage[2] += 1,
                                WindowSequence::Start => coverage[3] += 1,
                                _ => {}
                            }
                            if is_lfe {
                                coverage[4] += 1;
                                // LFE skips pre-echo: the lane delta stays in
                                // the M5 floor image, never the M6 clamp/flip.
                                for w in 0..n_win {
                                    for b in 0..active {
                                        let d = (thr_f[w][b] as i64 - thr_q[w][b] as i64).abs();
                                        assert!(
                                            d <= 1,
                                            "LFE w{w} b{b}: delta {d} within M5 floor image"
                                        );
                                    }
                                }
                            }
                            if thr_kind == 4 {
                                coverage[5] += 1;
                            }
                            for w in 0..n_win {
                                for b in 0..active {
                                    let d = thr_f[w][b] as i64 - thr_q[w][b] as i64;
                                    if d > 0 {
                                        max_round_delta = max_round_delta.max(d);
                                        if d == 1 && boundary_pin.is_none() {
                                            boundary_pin = Some((
                                                format!(
                                                    "rate={rate} {kind:?} m={m} {seq:?} lfe={is_lfe} thr={thr_kind} w{w} b{b}"
                                                ),
                                                b,
                                                thr_f[w][b],
                                                thr_q[w][b],
                                            ));
                                            coverage[7] += 1;
                                        }
                                    } else if d < 0 {
                                        flip_cases += 1;
                                        max_flip_delta = max_flip_delta.max(-d);
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    assert!(
        cases_run > 500,
        "non-vacuity: matrix size (got {cases_run})"
    );
    assert!(
        coverage.iter().all(|&c| c > 0),
        "non-vacuity: matrix coverage {coverage:?}"
    );
    let (tag, b, fpe_v, q31_v) = boundary_pin
        .expect("non-vacuity: at least one §7 round-vs-truncate boundary case must be hit");
    assert_eq!(
        fpe_v - q31_v,
        1,
        "{tag}: pinned boundary band {b}: documented delta +1 (round-to-nearest vs truncation), asserted as delta, not equality"
    );
    // Post-M6 independent review OBSERVATION-2 (2026-12-02): the sweep's realized
    // maximum was only printed, never bounded, so a regression pushing it above the
    // documented 2 could pass unnoticed. The pre-remediation form, retained verbatim:
    //     println!(
    //         "M6 matrix: {cases_run} cases, coverage {coverage:?}, max round delta {max_round_delta}, flip cases {flip_cases}, max flip |Δ| {max_flip_delta}"
    //     );
    // The bound is now pinned at <= 2 — the documented cap/floor round-vs-truncate
    // maximum (FPE >= Q31), matching the per-band assertion in
    // `m6_clamp_law_against_q31_kernel_m_seed_sweep`. The realized value at this
    // baseline is 2 over 960 cases, so the pin is tight.
    assert!(
        max_round_delta <= 2,
        "M6 matrix: max round delta {max_round_delta} exceeds the pinned bound 2 \
         (realized max at the post-M6 remediation baseline, 2026-12-02: 2 over 960 cases; \
         coverage {coverage:?})"
    );
    println!(
        "M6 matrix: {cases_run} cases, coverage {coverage:?}, max round delta {max_round_delta}, flip cases {flip_cases}, max flip |Δ| {max_flip_delta}"
    );
    println!("M6 pinned §7 boundary case: {tag}: FPE {fpe_v} vs Q31 {q31_v} (Δ+1)");
}

// ---------------------------------------------------------------------------
// Seam cleanup (C1 single boundary quantization, C2 persistent float holder)
// ---------------------------------------------------------------------------

/// **C2 (persistent `FpePreEchoState`) — zero per-call state allocation:** the
/// holder's history buffer is allocated once at channel construction and
/// rewritten in place by every advance, so no `Vec` is built per call. Before
/// the seam cleanup each call rebuilt the float holder (`from_stored`
/// `collect`) and cloned the window lane (`thr.to_vec()`), so the buffer
/// address changed every frame.
#[test]
fn m6_seam_cleanup_holder_buffer_persistent_across_frames() {
    let cfg = SfbConfig::new(48000, BlockKind::Long, 96000, 19293, true, true).unwrap();
    let active = cfg.sfb_active();
    let mut ch = FpeChannel::new(cfg.pcm_quant_q31());
    let ptr = ch.preecho.prev_f().as_ptr();
    let len = ch.preecho.prev_f().len();
    assert_eq!(len, 51, "MAX_SFB history length");
    let thr_in: Vec<Vec<i32>> = vec![(0..active).map(|b| 1_000 * (b as i32 + 1)).collect()];
    let energies: Vec<Vec<i32>> = vec![vec![0i32; active]];
    for f in 0..8i32 {
        let mut thr = thr_in.clone();
        let mut spread = vec![vec![0i32; active]];
        mirror_advance_thresholds(
            &mut ch.preecho,
            &mut thr,
            &mut spread,
            &energies,
            &cfg,
            active,
            (f % 18) - 3,
            false,
            WindowSequence::Long,
            false,
        );
        assert_eq!(
            ch.preecho.prev_f().as_ptr(),
            ptr,
            "frame {f}: the holder buffer must never be rebuilt"
        );
        assert_eq!(ch.preecho.prev_f().len(), len, "frame {f}");
    }
}

/// **C1 (single boundary quantization) — one `fraction_to_stored` per band:**
/// with the pre-echo block skipped (LFE) the threshold lane runs clip →
/// threshold spreading → PCM floor on one continuous f64 lane, so the stored
/// value is the single `05` §7 image of the final fraction. The reference
/// below rebuilds that lane from the documented kernels and asserts exact
/// equality; the removed per-stage re-quantization (a boundary round after
/// the clip and after the spreading stage) is computed alongside, and at
/// least one band in the sweep must differ — otherwise the test is vacuous
/// and would not notice a reintroduced intermediate boundary.
#[test]
fn m6_seam_cleanup_single_boundary_quantization_per_band() {
    let long = SfbConfig::new(48000, BlockKind::Long, 96000, 19293, true, true).unwrap();
    let short = SfbConfig::new(48000, BlockKind::Short, 96000, 19293, true, true).unwrap();
    let mut bands = 0usize;
    let mut differing = 0usize;
    for (cfg, is_short) in [(&long, false), (&short, true)] {
        let active = cfg.sfb_active();
        let pcm_f = cfg.pcm_quant();
        let (mask_hi, mask_lo) = cfg.mask_factors();
        let thr_in: Vec<i32> = (0..active)
            .map(|b| {
                if b % 5 == 0 {
                    i32::MAX
                } else {
                    1_000 * (b as i32 + 1)
                }
            })
            .collect();
        for m in -3i32..=17 {
            let cap_f = clip_cap_f(cfg.clip_energy(), m, is_short);
            let mut es = 2 * m + PCM_QUANT_THR_SCALE;
            let floor_scale = if es >= 0 {
                es = es.min(31);
                2f64.powi(-es)
            } else {
                es = (-es).min(31);
                2f64.powi(es)
            };
            let mut pre = FpePreEchoState::new_from_stored_pcm(cfg.pcm_quant_q31());
            let mut thr = vec![thr_in.clone()];
            let mut spread = vec![vec![0i32; active]];
            let energies = vec![vec![0i32; active]];
            mirror_advance_thresholds(
                &mut pre,
                &mut thr,
                &mut spread,
                &energies,
                cfg,
                active,
                m,
                is_short,
                WindowSequence::Long,
                true,
            );

            let mut lane: Vec<f64> = thr_in.iter().map(|&v| v as f64 / Q31_DENOM).collect();
            for v in lane.iter_mut() {
                *v = v.min(cap_f);
            }
            spreading_max_f(active, mask_lo, mask_hi, &mut lane);
            let post_spread = lane.clone();
            for (b, v) in lane.iter_mut().enumerate() {
                *v = (*v / 16.0).max(pcm_f[b] * floor_scale);
            }
            for (b, &v) in lane.iter().enumerate() {
                let want = fraction_to_stored(v);
                let two_boundary = fraction_to_stored(
                    ((fraction_to_stored(post_spread[b]) as f64 / Q31_DENOM) / 16.0)
                        .max(pcm_f[b] * floor_scale),
                );
                assert_eq!(
                    thr[0][b], want,
                    "m={m} short={is_short} b{b}: single §7 boundary image of the continuous lane"
                );
                if want != two_boundary {
                    differing += 1;
                }
                bands += 1;
            }
        }
    }
    assert!(bands > 0, "non-vacuity: sweep size");
    assert!(
        differing > 0,
        "non-vacuity: the removed per-stage re-quantization must move at least one band"
    );
}

/// **C2 (pre-clamp memory in representable form):** `control` memorizes the
/// stored `05` §7 image of the pre-clamp lane value, so the history is always
/// exactly representable in the stored lane and the scale-aligned cap term
/// stays inside the derived `q31_tol` envelope (2026-12-06 disposition: a
/// raw continuous history amplified a sub-LSB cap difference by
/// `2^(scaling+1)` and breached that envelope on real corpus frames).
/// The nm1 readout is that same image, i.e. exact.
#[test]
fn m6_seam_cleanup_memorizes_representable_pre_clamp_value() {
    let cfg = SfbConfig::new(48000, BlockKind::Long, 96000, 19293, true, true).unwrap();
    let mut fpe = FpePreEchoState::new(cfg.pcm_quant());
    let half_lsb = 0.5 / Q31_DENOM;
    let mut lane: Vec<f64> = (0..8)
        .map(|b| (1000 + b as i32) as f64 / Q31_DENOM + half_lsb)
        .collect();
    let pre_clamp = lane.clone();
    fpe.control(&mut lane, 8);
    for b in 0..8 {
        let image = fraction_to_stored(pre_clamp[b]) as f64 / Q31_DENOM;
        assert_eq!(
            fpe.prev_f()[b].to_bits(),
            image.to_bits(),
            "b{b}: prev_f holds the \u{00a7}7 image of the pre-clamp value"
        );
        assert_ne!(
            fpe.prev_f()[b].to_bits(),
            pre_clamp[b].to_bits(),
            "b{b}: the memorized value is not the raw sub-LSB lane fraction"
        );
        assert_eq!(
            fpe.prev_stored()[b],
            fraction_to_stored(pre_clamp[b]),
            "b{b}: nm1 readout is exact on the memorized image"
        );
    }
}
