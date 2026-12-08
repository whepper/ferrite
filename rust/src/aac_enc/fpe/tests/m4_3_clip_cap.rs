//! Ferrite: part of a Third-Party Modified Version of the Fraunhofer FDK AAC
//! Codec Library for Android. Modifications and Rust implementation copyright
//! © 2025–2026 Jeroen Steenvoorde. Modification notice date: 2026-11-16.
//! Package: ferrite-aac (package license FDK-AAC); see rust/NOTICE for the full license text.
//! M4.3 (FPE-4.1b) focused tests — FPE-native float clip cap.
//!
//! Scope (roadmap `09` M4.3, M4 plan §6 stage table, `docs/fpe/05` §6.3):
//! the f64 clip kernel `fpe::thresholds::clip_cap_f`, the mirror clip-stage
//! swap (fraction restart per `05` §1.3, `min` in f64, single `05` §7
//! boundary round), the runtime scale-range guard, dispatch evidence, and
//! the Q31↔FPE numerical characterization of the clip contribution.
//!
//! Evidence groups:
//!
//! - **Kernel branch matrix**: every `mdct_scale` in the proven range
//!   `[-3, 17]` on both window kinds against the unchanged Q31
//!   `clip_cap` — the stored FPE cap is never below the Q31
//!   arithmetic-shift floor and never more than one stored LSB above it;
//!   hand-computed branch/boundary values; power-of-two scaling bit
//!   patterns over the whole supported exponent range (executed and
//!   asserted on the platform running this test; cross-platform
//!   determinism is not claimed here).
//! - **Rounding difference**: the documented +1-LSB difference (Q31
//!   floors, the §7 boundary rounds to nearest) is exercised with a
//!   genuine production-config case (`CLIP = 0x773593ff`, `m = 3`)
//!   and a synthetic minimal case, including a case whose difference
//!   survives the PCM floor's `>> THR_SHIFTBITS`.
//! - **Dispatch evidence**: a test-only call counter in `clip_cap_f`
//!   (M4.2 `test_hooks` convention) proves the FPE execution path
//!   enters the FPE-native kernel and the Q31 path never does; a
//!   discriminating input (`m = 4`, above-cap thresholds) produces a
//!   value only the FPE kernel can produce.
//! - **Mirror characterization**: over the window/sequence/LFE/scale/
//!   pattern matrix the FPE mirror is compared with the Q31 composite on
//!   identical state — exact equality when no band is capped, elementwise
//!   `0/+1` at the clip stage for LFE, measured deltas elsewhere; the
//!   spread lane (no clip involvement) is characterized under the M4.5
//!   law since the M4.5 spread-energy call-site swap (1 December 2026,
//!   owner-dispositioned OD-5 scope extension): FPE at or above the Q31
//!   floor chain, recorded maximum +3 stored LSB over the matrix.
//! - **Integration**: engine-level mono/stereo/LFE paths, active/inactive
//!   bands, first-frame-after-init clipping, consecutive frames, hand-law
//!   verification of capped frames, and the existing differential
//!   harness's multi-frame scenario corpus.
//!
//! The clip stage consumes the stored threshold lane only. The mirror
//! signature has no access to `ws.ef_*` (those fraction energies can be
//! stale after the TNS recompute), so the stale-lane hazard is excluded
//! structurally; the engine tests consume `ChannelOutput.mdct_scale` —
//! the scale of the stored lane the engine actually clipped.
//!
//! These tests do not widen any tolerance, do not rebaseline any
//! historical pin (M4.2 corpus pins are immutable per D4), and do not
//! touch spreading/PCM-floor/pre-echo behaviour (M4.4/M4.5, M5, M6).

use super::*;
use crate::aac_enc::fpe::constants::MAXVAL_F;
use crate::aac_enc::fpe::output::fraction_to_stored;
use crate::aac_enc::fpe::thresholds::{
    advance_thresholds as mirror_advance_thresholds, clip_cap_f, test_hooks, FpePreEchoState,
    MAX_MDCT_SCALE,
    MIN_MDCT_SCALE,
};
use crate::aac_enc::psy::advance_thresholds as q31_advance_thresholds;
use crate::aac_enc::sfb::CLIP_ENERGY_Q31;
use crate::aac_enc::thresholds::{clip_cap, PreEchoState, MAX_Q31, THR_SHIFTBITS};

const Q31_DENOM: f64 = 2_147_483_648.0;

// ---------------------------------------------------------------------------
// Kernel-level: branch matrix over the proven mdct_scale range
// ---------------------------------------------------------------------------

/// The stored image of an FPE cap: the `05` §7 boundary round of the
/// fraction cap. This is exactly the production clip-stage law applied to
/// an above-cap threshold (`min` then boundary).
fn stored_cap(clip_f: f64, mdct_scale: i32, short_window: bool) -> i32 {
    fraction_to_stored(clip_cap_f(clip_f, mdct_scale, short_window).min(MAXVAL_F))
}

/// Every `mdct_scale` in the proven range `[-3, 17]`, both window kinds,
/// against the unchanged Q31 `clip_cap` on the production clip energies.
///
/// - Uncapped branch (`shift < -headroom`): the FPE `MAXVAL_F` and the Q31
///   `MAX_Q31` have the same stored image (`i32::MAX`).
/// - Scaled branches: the stored FPE cap is never below the Q31
///   arithmetic-shift floor and at most one stored LSB above it
///   (round-to-nearest at the boundary vs the Q31 floor); the count and
///   the `m` values of the genuine +1 cases are recorded.
#[test]
fn m43_clip_cap_f_matches_q31_within_one_lsb_over_the_proven_range() {
    let mut plus_one = 0usize;
    let mut plus_one_ms: Vec<i32> = Vec::new();
    let mut scaled = 0usize;
    let mut uncapped = 0usize;
    for short_window in [false, true] {
        let clip_q31 = if short_window {
            CLIP_ENERGY_Q31 >> 6
        } else {
            CLIP_ENERGY_Q31
        };
        let clip_f = clip_q31 as f64 / Q31_DENOM;
        for m in MIN_MDCT_SCALE..=MAX_MDCT_SCALE {
            let fpe = stored_cap(clip_f, m, short_window);
            let q31 = clip_cap(clip_q31, m, short_window);
            let shift = 2 * m - THR_SHIFTBITS;
            let headroom = if short_window { 6 } else { 0 };
            let tag = format!("m={m} short={short_window} shift={shift}");
            if shift < -headroom {
                assert_eq!(fpe, i32::MAX, "{tag}: MAXVAL_F stored image");
                assert_eq!(q31, MAX_Q31, "{tag}: Q31 uncapped branch");
                uncapped += 1;
            } else {
                scaled += 1;
                assert!(
                    fpe >= q31,
                    "{tag}: FPE {fpe} below Q31 floor {q31} (round must not undershoot)"
                );
                let d = i64::from(fpe) - i64::from(q31);
                assert!(
                    d <= 1,
                    "{tag}: FPE {fpe} exceeds Q31 {q31} by {d} LSBs (documented bound is 1)"
                );
                if d == 1 {
                    plus_one += 1;
                    plus_one_ms.push(m);
                }
            }
        }
    }
    println!(
        "M4.3 kernel vs Q31 over the proven range: {scaled} scaled, {uncapped} uncapped, \
         {plus_one} genuine +1-LSB cases at m={plus_one_ms:?}"
    );
    assert!(plus_one > 0, "the +1 rounding difference must be exercised");
    assert!(
        plus_one_ms.contains(&3),
        "m=3 (production long config) must be a +1 case"
    );
    assert!(
        plus_one_ms.contains(&17),
        "m=17 (maximum supported scale) must be a +1 case"
    );
}

/// Hand-computed branch and boundary values. `CLIP_ENERGY_Q31 =
/// 0x773593ff = 1_999_999_999`; the short configuration is `>> 6` =
/// `31_249_999` (the adjustment is in the configuration and must not be
/// applied again).
#[test]
fn m43_clip_cap_f_hand_computed_branch_and_boundary_values() {
    // Enabling bit properties, so every literal below is verifiable:
    // 1_999_999_999 = 0b111_0111_0011_0101_1001_0011_1111_1111.
    assert_eq!(CLIP_ENERGY_Q31, 1_999_999_999);
    assert_eq!(CLIP_ENERGY_Q31 & 0b11, 0b11, "m=3 (+1) enabling property");
    assert_eq!(
        CLIP_ENERGY_Q31 >> 4 & 0b1111,
        0b1111,
        "m=4 (+1 surviving the PCM floor) enabling property"
    );
    let long_f = CLIP_ENERGY_Q31 as f64 / Q31_DENOM;
    let short_q31 = CLIP_ENERGY_Q31 >> 6;
    let short_f = short_q31 as f64 / Q31_DENOM;

    // Long window, shift = 0 (m = 2): cap passes through unchanged and the
    // restart round-trips the integer exactly.
    assert_eq!(stored_cap(long_f, 2, false), 1_999_999_999);
    assert_eq!(clip_cap(1_999_999_999, 2, false), 1_999_999_999);

    // Long window, right shift by 2 (m = 3): Q31 floors to 499_999_999,
    // the FPE boundary rounds 499_999_999.75 up to 500_000_000 (+1).
    assert_eq!(clip_cap(1_999_999_999, 3, false), 499_999_999);
    assert_eq!(stored_cap(long_f, 3, false), 500_000_000);

    // Long window, right shift by 20 (m = 12, the typical un-rescaled long
    // frame): 1907.348… — floor and round agree (documented no-delta case).
    assert_eq!(clip_cap(1_999_999_999, 12, false), 1907);
    assert_eq!(stored_cap(long_f, 12, false), 1907);

    // Long window, maximum shift by 30 (m = 17): 1.8626… — Q31 floors to
    // 1, the FPE boundary rounds to 2 (+1 at the range maximum).
    assert_eq!(clip_cap(1_999_999_999, 17, false), 1);
    assert_eq!(stored_cap(long_f, 17, false), 2);

    // Long window, negative shift (m <= 1) is beyond the (zero) headroom:
    // uncapped — the FPE MAXVAL_F image equals the Q31 MAX_Q31.
    for m in [MIN_MDCT_SCALE, -2, -1, 0, 1] {
        let shift = 2 * m - THR_SHIFTBITS;
        assert!(shift < 0, "m={m} must be a negative-shift case");
        assert_eq!(clip_cap_f(long_f, m, false).to_bits(), MAXVAL_F.to_bits());
        assert_eq!(clip_cap(1_999_999_999, m, false), MAX_Q31);
    }

    // Short window, left shifts inside the headroom (m in {-1, 0, 1}): the
    // >>6-adjusted clip energy scaled back up is an exact integer, so FPE
    // and Q31 agree exactly — (31_249_999 << 6, << 4, << 2).
    assert_eq!(stored_cap(short_f, -1, true), 31_249_999 * 64);
    assert_eq!(clip_cap(short_q31, -1, true), 31_249_999 * 64);
    assert_eq!(stored_cap(short_f, 0, true), 31_249_999 * 16);
    assert_eq!(clip_cap(short_q31, 0, true), 31_249_999 * 16);
    assert_eq!(stored_cap(short_f, 1, true), 31_249_999 * 4);
    assert_eq!(clip_cap(short_q31, 1, true), 31_249_999 * 4);

    // Short window, right shift by 2 (m = 3): 7_812_499.75 — Q31 floors to
    // 7_812_499, FPE rounds to 7_812_500 (genuine short-window +1).
    assert_eq!(clip_cap(short_q31, 3, true), 7_812_499);
    assert_eq!(stored_cap(short_f, 3, true), 7_812_500);

    // Short window, maximum reachable shift by 14 (m = 9): 1907.348… —
    // floor and round agree.
    assert_eq!(clip_cap(short_q31, 9, true), 1907);
    assert_eq!(stored_cap(short_f, 9, true), 1907);

    // Short window beyond the headroom (m <= -2): uncapped on both sides.
    for m in [MIN_MDCT_SCALE, -2] {
        assert_eq!(clip_cap_f(short_f, m, true).to_bits(), MAXVAL_F.to_bits());
        assert_eq!(clip_cap(short_q31, m, true), MAX_Q31);
    }
}

/// The documented synthetic +1-LSB demonstrations. The first uses the
/// production configuration; the second is a minimal synthetic clip
/// energy that shows the Q31 floor dropping a cap to zero where the FPE
/// boundary rounds the exact half up to one.
#[test]
fn m43_synthetic_one_lsb_difference_is_demonstrated() {
    // Production long config, m = 3: exactly +1.
    let long_f = CLIP_ENERGY_Q31 as f64 / Q31_DENOM;
    let fpe = stored_cap(long_f, 3, false);
    let q31 = clip_cap(CLIP_ENERGY_Q31, 3, false);
    assert_eq!(i64::from(fpe) - i64::from(q31), 1);

    // Synthetic clip energy 2 at m = 3 (shift 2): the real cap is 0.5
    // stored LSB — the exact half-LSB conversion boundary. Q31's
    // arithmetic right shift floors to 0; the `05` §7 boundary rounds
    // away from zero to 1.
    let synth_f = 2.0 / Q31_DENOM;
    assert_eq!(clip_cap(2, 3, false), 0, "Q31 floor of the half-LSB cap");
    assert_eq!(stored_cap(synth_f, 3, false), 1, "FPE round-half-up");

    // Sub-LSB synthetic cap 1 at m = 3: 0.25 — both round/floor to 0.
    assert_eq!(clip_cap(1, 3, false), 0);
    assert_eq!(stored_cap(1.0 / Q31_DENOM, 3, false), 0);

    // A cap difference of one stored LSB applied by the clip stage to an
    // above-cap threshold (the exact production loop law).
    let above = i32::MAX as f64 / Q31_DENOM;
    assert_eq!(
        fraction_to_stored(above.min(clip_cap_f(long_f, 3, false))),
        500_000_000
    );
    assert_eq!(500_000_000 - 499_999_999, 1);
}

/// Power-of-two scaling bit patterns across the supported exponent range.
/// The expected values are constructed independently of the kernel (integer
/// floor + fraction decomposition for right shifts, exact integer scaling
/// for left shifts) and compared by exact bit pattern. `2f64.powi` is exact
/// for every exponent here, so the kernel output is the exact real scaling.
/// These assertions run on the platform executing the test (recorded in the
/// implementation report); cross-platform determinism is not claimed.
#[test]
fn m43_power_of_two_scaling_bit_patterns_over_the_supported_range() {
    let check = |got: f64, want: f64, tag: &str| {
        assert_eq!(
            got.to_bits(),
            want.to_bits(),
            "{tag}: got {got:e} (bits {:#x}) want {want:e} (bits {:#x})",
            got.to_bits(),
            want.to_bits()
        );
    };
    for short_window in [false, true] {
        let clip_q31 = if short_window {
            CLIP_ENERGY_Q31 >> 6
        } else {
            CLIP_ENERGY_Q31
        };
        let clip_f = clip_q31 as f64 / Q31_DENOM;
        for m in MIN_MDCT_SCALE..=MAX_MDCT_SCALE {
            let shift = 2 * m - THR_SHIFTBITS;
            let headroom = if short_window { 6 } else { 0 };
            let tag = format!("m={m} short={short_window}");
            if shift < -headroom {
                check(clip_cap_f(clip_f, m, short_window), MAXVAL_F, &tag);
                continue;
            }
            let want = if shift > 0 {
                // Right shift: floor + exact fraction decomposition,
                // built from integers without calling the kernel.
                let floor = (clip_q31 >> shift) as f64;
                let frac = f64::from(clip_q31 & ((1i32 << shift) - 1)) / 2f64.powi(shift);
                (floor + frac) / Q31_DENOM
            } else {
                // Left (or zero) shift: an exact integer scaling in i64
                // (no 32-bit wrap occurs inside the proven range).
                let scaled = i64::from(clip_q31) * (1i64 << -shift);
                scaled as f64 / Q31_DENOM
            };
            check(clip_cap_f(clip_f, m, short_window), want, &tag);
        }
    }
}

/// The runtime scale-range guard: boundary values of the proven range pass
/// through the kernel, and values outside it are rejected loudly instead
/// of silently diverging from the Q31 `min(shift, 31)` clamp semantics.
/// The guard is release-active (`assert!`, M43-R2), so this test runs in
/// every profile — debug and release alike.
#[test]
fn m43_clip_cap_f_guard_rejects_out_of_proven_range() {
    let clip_f = CLIP_ENERGY_Q31 as f64 / Q31_DENOM;
    for m in [MIN_MDCT_SCALE, MAX_MDCT_SCALE] {
        // In-range boundaries must not panic.
        let _ = clip_cap_f(clip_f, m, false);
        let _ = clip_cap_f(clip_f, m, true);
    }
    // m = 18 makes shift = 32: the Q31 right-shift clamp at 31 bits becomes
    // reachable and the float equivalence would silently diverge.
    let result = std::panic::catch_unwind(|| clip_cap_f(clip_f, MAX_MDCT_SCALE + 1, false));
    assert!(
        result.is_err(),
        "mdct_scale 18 must trip the proven-range guard"
    );
    // m = -4 is below the proven lower bound.
    let result = std::panic::catch_unwind(|| clip_cap_f(clip_f, MIN_MDCT_SCALE - 1, true));
    assert!(
        result.is_err(),
        "mdct_scale -4 must trip the proven-range guard"
    );
}

// ---------------------------------------------------------------------------
// Clip-stage application law (restart → min → boundary) on stored values
// ---------------------------------------------------------------------------

/// The production clip-stage law on one stored threshold: fraction restart,
/// f64 `min`, single boundary round. Uncapped values round-trip bit-exactly.
#[test]
fn m43_clip_stage_round_trip_and_boundary_values() {
    let long_f = CLIP_ENERGY_Q31 as f64 / Q31_DENOM;
    let cap = clip_cap_f(long_f, 2, false); // shift 0: cap_f == CLIP/2^31
    let apply = |t: i32| fraction_to_stored((t as f64 / Q31_DENOM).min(cap));

    // Zero threshold and sub-LSB values round-trip exactly.
    assert_eq!(apply(0), 0);
    assert_eq!(apply(1), 1);
    assert_eq!(apply(2), 2);

    // Full-scale and near-full-scale values round-trip exactly when the
    // cap cannot bind (uncapped branch).
    let uncapped = clip_cap_f(long_f, 1, false); // MAXVAL_F
    assert_eq!(
        fraction_to_stored((i32::MAX as f64 / Q31_DENOM).min(uncapped)),
        i32::MAX
    );
    assert_eq!(
        fraction_to_stored(((i32::MAX - 1) as f64 / Q31_DENOM).min(uncapped)),
        i32::MAX - 1
    );

    // Immediately below / at / above the cap.
    let cap_stored = fraction_to_stored(cap);
    assert_eq!(apply(cap_stored - 1), cap_stored - 1, "below-cap preserved");
    assert_eq!(apply(cap_stored), cap_stored, "at-cap preserved");
    assert_eq!(apply(i32::MAX), cap_stored, "above-cap clipped");

    // Half-LSB conversion boundary at the stored image: a threshold is an
    // exact integer fraction (the restart is exact), so the only
    // half-LSB events happen on the cap value itself — covered by the
    // synthetic 0.5-LSB cap in the +1 test above.
    assert_eq!(cap_stored, CLIP_ENERGY_Q31, "shift-0 cap round-trips");
}

// ---------------------------------------------------------------------------
// Dispatch evidence (test-only counter in the kernel; discriminating input)
// ---------------------------------------------------------------------------

/// The FPE execution path enters the FPE-native clip kernel exactly once
/// per channel frame (the mirror computes the cap once per call), and the
/// Q31 engine path never does. Thread-local counters, M4.2 convention.
#[test]
fn m43_dispatch_fpe_path_enters_clip_cap_f_q31_never() {
    let tables = tables_48k();
    let pcm = tables.long_cfg.pcm_quant_q31();

    // Mono FPE frame: one mirror call → one clip_cap_f call.
    let mut fpe = FpeChannel::new(pcm);
    let mut ws = FpeScratch::without_perceptual_models();
    let mut spec = [0.5f64; 1024];
    let lin = ChannelInput {
        spectrum: &mut spec,
        seq: WindowSequence::Long,
        grouping: (1, [1, 0, 0, 0]),
        is_lfe: false,
    };
    test_hooks::take_clip_f_calls();
    crate::aac_enc::fpe::process_pair_reuse(&mut fpe, None, lin, None, &tables, &mut ws);
    assert_eq!(
        test_hooks::take_clip_f_calls(),
        1,
        "mono frame: 1 FPE clip-kernel call"
    );

    // Stereo FPE frame: left + right call sites → two calls.
    let mut fpe_l = FpeChannel::new(pcm);
    let mut fpe_r = FpeChannel::new(pcm);
    let mut ws = FpeScratch::without_perceptual_models();
    let mut spec_l = [0.5f64; 1024];
    let mut spec_r = [0.05f64; 1024];
    let lin = ChannelInput {
        spectrum: &mut spec_l,
        seq: WindowSequence::Long,
        grouping: (1, [1, 0, 0, 0]),
        is_lfe: true,
    };
    let rin = ChannelInput {
        spectrum: &mut spec_r,
        seq: WindowSequence::Long,
        grouping: (1, [1, 0, 0, 0]),
        is_lfe: true,
    };
    test_hooks::take_clip_f_calls();
    crate::aac_enc::fpe::process_pair_reuse(
        &mut fpe_l,
        Some(&mut fpe_r),
        lin,
        Some(rin),
        &tables,
        &mut ws,
    );
    assert_eq!(
        test_hooks::take_clip_f_calls(),
        2,
        "stereo frame: L+R clip-kernel calls"
    );

    // Q31 engine frame: the FPE kernel is not on the Q31 path.
    let mut q31 = PsyChannel::new(pcm);
    let mut wsq = PsyScratch::default();
    let mut spec = [0.5f64; 1024];
    let lin = ChannelInput {
        spectrum: &mut spec,
        seq: WindowSequence::Long,
        grouping: (1, [1, 0, 0, 0]),
        is_lfe: false,
    };
    test_hooks::take_clip_f_calls();
    psy::process_pair_reuse(&mut q31, None, lin, None, &tables, &mut wsq);
    assert_eq!(
        test_hooks::take_clip_f_calls(),
        0,
        "Q31 path must not enter the FPE clip kernel"
    );
}

/// Dispatch proof with a discriminating input. At `m = 4` (shift 4) the
/// Q31 cap floors to 124_999_999 and the FPE boundary rounds to 125_000_000;
/// the Q31 cap is `15 mod 16`, so the +1 survives the PCM floor's
/// `>> THR_SHIFTBITS`: the FPE post-floor threshold is 7_812_500 where the
/// Q31 composite produces 7_812_499. Only the FPE-native kernel can produce
/// the FPE value — an identical delegation could not.
#[test]
fn m43_clip_dispatch_discriminating_input() {
    let tables = tables_48k();
    let conf = &tables.long_cfg;
    let active = conf.sfb_active();
    let m = 4;

    // Enabling properties (hand-checkable): CLIP >> 4 == 15 mod 16 and
    // CLIP mod 16 >= 8, so round = floor + 1 and the +1 crosses the
    // PCM floor's >>4 boundary.
    let q31_cap = clip_cap(conf.clip_energy_q31(), m, false);
    assert_eq!(q31_cap, 124_999_999);
    assert_eq!(q31_cap % 16, 15);
    let fpe_cap = stored_cap(conf.clip_energy(), m, false);
    assert_eq!(fpe_cap, 125_000_000);
    assert_eq!(fpe_cap - q31_cap, 1);

    // Both composites on identical state: above-cap constant thresholds,
    // LFE (pre-echo skipped so the clip delta is not masked), zero
    // energies. Spreading of a constant is the constant, so the stored
    // post-floor value is max((cap >> 4), pcm >> es), es = 2m + 16 = 24.
    let thr_in = vec![vec![i32::MAX; active]];
    let energies = vec![vec![0i32; active]];
    let mut preecho_m = FpePreEchoState::new_from_stored_pcm(conf.pcm_quant_q31());
    let mut thr_fpe = thr_in.clone();
    let mut spread_fpe: Vec<Vec<i32>> = vec![vec![-54_321i32; active]];
    mirror_advance_thresholds(
        &mut preecho_m,
        &mut thr_fpe,
        &mut spread_fpe,
        &energies,
        conf,
        active,
        m,
        false,
        WindowSequence::Long,
        true,
    );
    let mut preecho_q = PreEchoState::new(conf.pcm_quant_q31());
    let mut thr_q31 = thr_in.clone();
    let mut spread_q31: Vec<Vec<i32>> = vec![vec![-54_321i32; active]];
    q31_advance_thresholds(
        &mut preecho_q,
        &mut thr_q31,
        &mut spread_q31,
        &energies,
        conf,
        active,
        m,
        false,
        WindowSequence::Long,
        true,
    );

    // The FPE clip stage dispatched to the float kernel: the hand-derived
    // FPE law (cap 125_000_000, floor >>4 → 7_812_500, above every PCM
    // floor term pcm >> 24) — and exactly one stored LSB above the Q31
    // composite everywhere.
    for b in 0..active {
        assert_eq!(thr_fpe[0][b], 7_812_500, "band {b}: FPE hand law");
        assert_eq!(thr_q31[0][b], 7_812_499, "band {b}: Q31 hand law");
        assert_eq!(thr_fpe[0][b] - thr_q31[0][b], 1, "band {b}: exactly +1");
    }
    // The spread lane has no clip involvement and stays bit-exact.
    assert_eq!(spread_fpe, spread_q31);

    // Uncapped branch control (m = 1 long → beyond headroom). Pre-M5 the
    // thresholds were identical on both engines — the +1 above is the clip
    // kernel, not some other stage.
    //
    // **M5 re-record (owner movement disposition, 2026-12-01 — explicit owner
    // statement in the project conversation, recorded per the OD-4
    // precedent).** Law at this site: with the clip uncapped the stored
    // `i32::MAX` reaches the floor as `T_f/16` against the Q31 `>> 4`;
    // the FPE floor stores `fraction_to_stored(max(T_f/16, pcm_f·2^(−es)))` —
    // round-to-nearest at the single `05` §7 boundary where the Q31 kernel
    // truncates (`>> THR_SHIFTBITS`). `i32::MAX mod 16 = 15 ≥ 8`, so every
    // band sits exactly +1 above the Q31 image.
    //
    // Old assertion, retained verbatim:
    //   assert_eq!(t1, t2, "uncapped branch: zero delta");
    let mut p1 = FpePreEchoState::new_from_stored_pcm(conf.pcm_quant_q31());
    let mut t1 = vec![vec![i32::MAX; active]];
    let mut s1 = vec![vec![-1i32; active]];
    mirror_advance_thresholds(
        &mut p1,
        &mut t1,
        &mut s1,
        &energies,
        conf,
        active,
        1,
        false,
        WindowSequence::Long,
        true,
    );
    let mut p2 = PreEchoState::new(conf.pcm_quant_q31());
    let mut t2 = vec![vec![i32::MAX; active]];
    let mut s2 = vec![vec![-1i32; active]];
    q31_advance_thresholds(
        &mut p2,
        &mut t2,
        &mut s2,
        &energies,
        conf,
        active,
        1,
        false,
        WindowSequence::Long,
        true,
    );
    for b in 0..active {
        assert_eq!(
            t1[0][b], 134_217_728,
            "uncapped w0 b{b}: FPE round(MAX/16) at the §7 boundary (old 134_217_727)"
        );
        assert_eq!(
            t2[0][b], 134_217_727,
            "uncapped w0 b{b}: Q31 MAX>>4 truncation (old pinned value)"
        );
        assert_eq!(
            t1[0][b] - t2[0][b],
            1,
            "uncapped w0 b{b}: exactly +1 (MAX mod 16 = 15 >= 8)"
        );
    }
}

// ---------------------------------------------------------------------------
// Mirror characterization: FPE vs the Q31 composite on identical state
// ---------------------------------------------------------------------------

fn tables_48k() -> PsyTables {
    let ((lcfg, _), (scfg, _)) = testdata::load_cfg(48_000, 96_000);
    PsyTables::for_rate(
        48_000,
        96_000,
        192_000,
        19_293,
        lcfg.min_snr_ld,
        scfg.min_snr_ld,
    )
    .expect("tables")
}

/// Deterministic per-window band pattern. Kind 0: zeros, 1: above-clip
/// constant (`i32::MAX`), 2: LCG in `[0, 2^30)`, 3: below-cap constant 100.
fn band_pattern(kind: usize, len: usize, window: usize, seed: u64) -> Vec<i32> {
    match kind {
        0 => vec![0i32; len],
        1 => vec![i32::MAX; len],
        2 => {
            let mut s = 0x243F_6A88_85A3_08D3u64 ^ seed ^ ((window as u64) << 32);
            (0..len)
                .map(|_| {
                    s = s
                        .wrapping_mul(6_364_136_223_846_793_005)
                        .wrapping_add(1_442_695_040_888_963_407);
                    ((s >> 33) as i32) & ((1 << 30) - 1)
                })
                .collect()
        }
        _ => vec![100i32; len],
    }
}

/// Pre-echo state variant. Kind 0: fresh (production init). Kind 1: driven
/// (one Q31 `control` on an LCG threshold vector at scale 0). Kind 2:
/// transition-reset (memorize-only state).
fn preecho_variant(kind: usize, seed: &[i32], active: usize) -> PreEchoState {
    match kind {
        0 => PreEchoState::new(seed),
        1 => {
            let mut p = PreEchoState::new(seed);
            let mut t = band_pattern(2, active, 7, 99);
            p.control(&mut t, 0);
            p
        }
        _ => {
            let mut p = PreEchoState::new(seed);
            p.reset_for_transition(active);
            p
        }
    }
}

/// FPE-side counterpart of [`preecho_variant`] on the persistent fraction
/// holder (fraction restart of the same stored lanes, which is exact).
fn fpe_preecho_variant(kind: usize, seed: &[i32], active: usize) -> FpePreEchoState {
    let mut p = FpePreEchoState::new_from_stored_pcm(seed);
    match kind {
        0 => p,
        1 => {
            let mut t: Vec<f64> = band_pattern(2, active, 7, 99)
                .iter()
                .map(|&v| v as f64 / 2_147_483_648.0)
                .collect();
            p.control(&mut t, 0);
            p
        }
        _ => {
            p.reset_for_transition(active);
            p
        }
    }
}

/// The mirror vs the Q31 composite on identical state over the
/// window/sequence/LFE/scale/pattern matrix, under the M4.3 law:
///
/// - **Spread lane** (no clip involvement): characterized under the M4.5
///   law since the M4.5 spread-energy call-site swap (fraction restart of
///   the stored energies, f64 envelope with the tabulated spr factors, one
///   `05` §7 boundary per band) — elementwise FPE ≥ Q31 and at most the
///   recorded maximum +3 stored LSB above it (round-to-nearest at the
///   single boundary vs the Q31 per-step floor chain; recorded
///   realization over this matrix: min 0 / max +3, 20,160 nonzero bands
///   of 328,320, all positive).
/// - **Below-cap patterns** (clipping never binds): pre-M5 thresholds were
///   bit-exact — the remaining delegated stages reproduced the Q31 composite
///   exactly. **M5 re-characterization in place (owner movement disposition,
///   2026-12-01 — explicit owner statement in the project conversation,
///   recorded per the OD-4 precedent; exact M4.5 §4.1 precedent):** the
///   authorized M5 PCM-floor call-site swap necessarily supersedes that
///   contract — the FPE floor stores `fraction_to_stored(max(T_f/16,
///   pcm_f·2^(∓es)))` (round-to-nearest at the single `05` §7 boundary)
///   where the Q31 kernel stores `max(T >> 4, pcm >> es)` (truncation), so a
///   below-cap band sits **0, +1 or +2 stored LSB above** the Q31 image: the
///   M4.4 float spreading can add ≤ +1 pre-floor (which the old `>> 4`
///   truncation masked and the new round preserves), and the floor's own
///   round-vs-shift adds ≤ +1 more. The recorded realization over this
///   matrix is **max +2** (asserted as a recorded value below; old
///   "bit-exact" contract retained verbatim at the assertion site). The
///   test stays active.
/// - **LFE threshold lane** (pre-echo skipped): elementwise FPE >= Q31 and
///   at most one stored LSB above it — the pure clip contribution through
///   the delegated spreading and PCM floor.
/// - **Non-LFE threshold lane** (pre-echo control active): signed deltas
///   measured and reported. The pre-echo clamp's scale-aligned shifts can
///   in principle amplify a one-LSB difference (the clamp comparison can
///   flip between the engines); the measured extremes are recorded as
///   input to the M4.7 derived envelope and tripwired at a small
///   empirical bound so any surprise is loud.
#[test]
fn m43_mirror_vs_q31_composite_the_clip_contribution_is_bounded() {
    let tables = tables_48k();
    // M4.5 spread-lane characterization accumulators (recorded values,
    // asserted at the end of the matrix).
    let mut m45_spread_max = 0i64;
    let mut m45_spread_nonzero = 0usize;
    let configs: [(&crate::aac_enc::sfb::SfbConfig, bool, usize); 2] =
        [(&tables.long_cfg, false, 1), (&tables.short_cfg, true, 8)];
    // m sampling: every branch class and both range extremes.
    let scales = [-3, -2, -1, 0, 1, 2, 3, 4, 5, 9, 10, 12, 13, 16, 17];
    let mut cases = 0usize;
    let mut capped_cases = 0usize;
    let mut below_cap_cases = 0usize;
    let mut max_lfe_delta = 0i64;
    // M5 below-cap law accumulators (recorded values, asserted at the end of
    // the matrix).
    let mut below_cap_max = 0i64;
    let mut below_cap_nonzero = 0usize;
    let (mut min_preecho_delta, mut max_preecho_delta) = (0i64, 0i64);
    for (conf, short, n_win) in configs {
        let active_full = conf.sfb_active();
        for active in [active_full, active_full / 2 + 1] {
            for seq in [
                WindowSequence::Long,
                WindowSequence::Start,
                WindowSequence::Short,
                WindowSequence::Stop,
            ] {
                for is_lfe in [false, true] {
                    for m in scales {
                        for preecho_kind in [0usize, 1, 2] {
                            for thr_kind in [0usize, 1, 2, 3] {
                                let thr_in: Vec<Vec<i32>> = (0..n_win)
                                    .map(|w| band_pattern(thr_kind, active, w, 0xA1))
                                    .collect();
                                let energies: Vec<Vec<i32>> = (0..n_win)
                                    .map(|w| band_pattern(2, active, w, 0xB7))
                                    .collect();
                                let spread_in: Vec<Vec<i32>> =
                                    (0..n_win).map(|_| vec![-12_345i32; active]).collect();
                                let seed = conf.pcm_quant_q31();
                                let mut p_m = fpe_preecho_variant(preecho_kind, seed, active);
                                let mut p_q = preecho_variant(preecho_kind, seed, active);
                                let mut thr_m = thr_in.clone();
                                let mut thr_q = thr_in.clone();
                                let mut spread_m = spread_in.clone();
                                let mut spread_q = spread_in.clone();
                                let tag = format!(
                                    "conf={} seq={:?} lfe={} m={m} active={active} \
                                     preecho={preecho_kind} thr={thr_kind}",
                                    if short { "short" } else { "long" },
                                    seq,
                                    is_lfe
                                );
                                mirror_advance_thresholds(
                                    &mut p_m,
                                    &mut thr_m,
                                    &mut spread_m,
                                    &energies,
                                    conf,
                                    active,
                                    m,
                                    short,
                                    seq,
                                    is_lfe,
                                );
                                q31_advance_thresholds(
                                    &mut p_q,
                                    &mut thr_q,
                                    &mut spread_q,
                                    &energies,
                                    conf,
                                    active,
                                    m,
                                    short,
                                    seq,
                                    is_lfe,
                                );
                                cases += 1;
                                // Spread lane (M4.5 law — re-characterized 1
                                // December 2026 under the owner-dispositioned
                                // OD-5 scope extension, replacing the M4.3
                                // "bit-exact everywhere" contract that the
                                // authorized M4.5 spread-energy call-site
                                // swap necessarily supersedes): the
                                // mirror's spread-energy stage is
                                // FPE-native since M4.5 — fraction restart
                                // of the stored energies, f64 envelope
                                // with the tabulated spr factors, one
                                // `05` §7 boundary per band. With no
                                // in-kernel rounding the float lane sits
                                // at or above the Q31 per-step floor chain
                                // and never below it; the recorded
                                // realization over this matrix (5,760
                                // cases, 328,320 band comparisons) is
                                // min 0 / max +3 stored LSB, all deltas
                                // non-negative. The maximum is asserted
                                // as a recorded value so any drift must be
                                // re-recorded deliberately.
                                for w in 0..n_win {
                                    for b in 0..active {
                                        let f = spread_m[w][b];
                                        let q = spread_q[w][b];
                                        let ds = i64::from(f) - i64::from(q);
                                        assert!(
                                            ds >= 0,
                                            "{tag} w{w} b{b}: spread lane FPE {f} below Q31 {q}"
                                        );
                                        assert!(
                                            ds <= 3,
                                            "{tag} w{w} b{b}: spread lane delta {ds} exceeds \
                                             the recorded M4.5 maximum (+3)"
                                        );
                                        m45_spread_max = m45_spread_max.max(ds);
                                        m45_spread_nonzero += usize::from(ds != 0);
                                    }
                                }
                                // Threshold lane.
                                let cap_q = clip_cap(conf.clip_energy_q31(), m, short);
                                let binds = thr_in.iter().any(|w| w.iter().any(|&t| t > cap_q));
                                for w in 0..n_win {
                                    for b in 0..active {
                                        let f = thr_m[w][b];
                                        let q = thr_q[w][b];
                                        let d = i64::from(f) - i64::from(q);
                                        if !binds {
                                            // M5 re-characterization in place
                                            // (owner movement disposition,
                                            // 2026-12-01, OD-4-precedent
                                            // record; M4.5 §4.1 precedent).
                                            // Law: Q31 truncation vs FPE
                                            // round at the §7 boundary —
                                            // the FPE floor stores
                                            // round(max(T_f/16,
                                            // pcm_f·2^(∓es))) where Q31
                                            // stores max(T>>4, pcm>>es), so
                                            // a below-cap band sits 0 or +1
                                            // stored LSB above the Q31
                                            // image.
                                            // Old assertion, retained verbatim:
                                            //   assert_eq!(
                                            //       f, q,
                                            //       "{tag} w{w} b{b}: below-cap must be exact"
                                            //   );
                                            assert!(
                                                d >= 0,
                                                "{tag} w{w} b{b}: below-cap FPE {f} below Q31 {q}"
                                            );
                                            assert!(
                                                d <= 2,
                                                "{tag} w{w} b{b}: below-cap delta {d} exceeds \
                                                 the recorded M5 maximum (+2)"
                                            );
                                            below_cap_max = below_cap_max.max(d);
                                            below_cap_nonzero += usize::from(d != 0);
                                        } else if is_lfe {
                                            assert!(
                                                d >= 0,
                                                "{tag} w{w} b{b}: FPE {f} below Q31 {q}"
                                            );
                                            assert!(
                                                d <= 1,
                                                "{tag} w{w} b{b}: LFE delta {d} exceeds 1"
                                            );
                                            max_lfe_delta = max_lfe_delta.max(d);
                                        } else {
                                            min_preecho_delta = min_preecho_delta.min(d);
                                            max_preecho_delta = max_preecho_delta.max(d);
                                            assert!(
                                                d.abs() <= 4,
                                                "{tag} w{w} b{b}: pre-echo path delta {d} \
                                                 exceeds the empirical tripwire"
                                            );
                                        }
                                    }
                                }
                                if binds {
                                    capped_cases += 1;
                                } else if thr_kind == 3 {
                                    below_cap_cases += 1;
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    assert!(cases > 4000, "matrix size (got {cases})");
    assert!(capped_cases > 1000, "capped coverage (got {capped_cases})");
    assert!(
        below_cap_cases > 100,
        "below-cap law coverage (got {below_cap_cases})"
    );
    assert_eq!(
        below_cap_max, 2,
        "recorded M5 below-cap maximum over this matrix (+2 = M4.4 spreading ≤ +1 pre-floor \
         preserved by the §7 round, plus the floor's own round-vs-shift ≤ +1; was bit-exact 0 \
         pre-M5); any drift must be re-recorded deliberately"
    );
    assert!(
        below_cap_nonzero > 0,
        "the matrix must exercise the M5 below-cap +1 divergence"
    );
    assert_eq!(max_lfe_delta, 1, "the LFE +1 case must be exercised");
    assert_eq!(
        m45_spread_max, 3,
        "recorded M4.5 spread-lane maximum over this matrix (+3); \
         any drift must be re-recorded deliberately"
    );
    assert!(
        m45_spread_nonzero > 0,
        "the matrix must exercise the M4.5 spread-lane divergence"
    );
    println!(
        "M4.3 mirror vs composite: {cases} cases, {capped_cases} with clipping bound \
         ({below_cap_cases} below-cap law, max +{below_cap_max}, {below_cap_nonzero} nonzero), \
         max LFE delta {max_lfe_delta}, \
         pre-echo-path deltas [{min_preecho_delta}, {max_preecho_delta}], \
         M4.5 spread-lane max delta {m45_spread_max} ({m45_spread_nonzero} nonzero bands)"
    );
}

/// The clip stage touches only the active region. Bands beyond `active`
/// are still processed by the delegated PCM floor and pre-echo stages
/// exactly as in the Q31 composite (the floor runs on the full slice),
/// but the **clip** must not touch them: poisoned above-cap thresholds
/// beyond `active` must keep their pre-clip `>> 4` floor image, not the
/// clipped cap image. The whole advance is also compared with the Q31
/// composite on identical state — inactive handling identical, active
/// handling under the M4.3 law.
#[test]
fn m43_clip_stage_leaves_inactive_bands_untouched() {
    let tables = tables_48k();
    for (conf, short, n_win) in [
        (&tables.long_cfg, false, 1usize),
        (&tables.short_cfg, true, 8usize),
    ] {
        let active = conf.sfb_active() / 2 + 1;
        let total = conf.sfb_active();
        // Poison above the cap at m = 12 (cap = 1907): if the clip stage
        // touched an inactive band it would store 1907 there and the
        // floor image would be 1907 >> 4 = 119, not 123456 >> 4 = 7716.
        let mut preecho = FpePreEchoState::new_from_stored_pcm(conf.pcm_quant_q31());
        let mut thr: Vec<Vec<i32>> = (0..n_win).map(|_| vec![123_456i32; total]).collect();
        let mut spread: Vec<Vec<i32>> = (0..n_win).map(|_| vec![-234_567i32; total]).collect();
        let energies: Vec<Vec<i32>> = (0..n_win).map(|_| vec![0i32; total]).collect();
        mirror_advance_thresholds(
            &mut preecho,
            &mut thr,
            &mut spread,
            &energies,
            conf,
            active,
            12,
            short,
            WindowSequence::Short,
            true,
        );
        // LFE + es = min(31, 2*12+16) = 31: the PCM floor term is
        // pcm >> 31 = 0, so an untouched-by-clip inactive band keeps
        // exactly (123456 >> 4).max(0) = 7716.
        for w in 0..n_win {
            for b in active..total {
                assert_eq!(
                    thr[w][b], 7_716,
                    "inactive thr w{w} b{b}: clip must not touch it"
                );
                assert_eq!(
                    spread[w][b], -234_567,
                    "inactive spread w{w} b{b} untouched"
                );
            }
        }
        // Identical Q31 composite: identical inactive handling and
        // identical spread lane; the active region follows the M4.3 law.
        let mut preecho_q = PreEchoState::new(conf.pcm_quant_q31());
        let mut thr_q: Vec<Vec<i32>> = (0..n_win).map(|_| vec![123_456i32; total]).collect();
        let mut spread_q: Vec<Vec<i32>> = (0..n_win).map(|_| vec![-234_567i32; total]).collect();
        q31_advance_thresholds(
            &mut preecho_q,
            &mut thr_q,
            &mut spread_q,
            &energies,
            conf,
            active,
            12,
            short,
            WindowSequence::Short,
            true,
        );
        assert_eq!(spread, spread_q, "spread lane identical");
        for w in 0..n_win {
            for b in active..total {
                assert_eq!(
                    thr[w][b], thr_q[w][b],
                    "inactive w{w} b{b} == Q31 composite"
                );
            }
            for b in 0..active {
                let d = i64::from(thr[w][b]) - i64::from(thr_q[w][b]);
                assert!(
                    (0..=1).contains(&d),
                    "active w{w} b{b}: M4.3 law (delta {d})"
                );
            }
        }
    }
}

/// The clip result depends only on the stored threshold lane and the cap —
/// not on the energy lane (the production mirror has no access to the
/// fraction-energy lane at all; `ws.ef_*` cannot be consumed here).
#[test]
fn m43_clip_stage_input_is_the_stored_threshold_lane() {
    let tables = tables_48k();
    let conf = &tables.long_cfg;
    let active = conf.sfb_active();
    let run = |energies: Vec<Vec<i32>>| {
        let mut preecho = FpePreEchoState::new_from_stored_pcm(conf.pcm_quant_q31());
        let mut thr = vec![vec![i32::MAX; active]];
        let mut spread = vec![vec![-1i32; active]];
        mirror_advance_thresholds(
            &mut preecho,
            &mut thr,
            &mut spread,
            &energies,
            conf,
            active,
            4,
            false,
            WindowSequence::Long,
            true,
        );
        (thr, spread)
    };
    let (thr_a, spread_a) = run(vec![vec![0i32; active]]);
    let (thr_b, spread_b) = run(vec![vec![i32::MAX; active]]);
    // Identical clipped thresholds regardless of the energy lane (the
    // energies only feed the spread copy, which legitimately differs).
    assert_eq!(thr_a, thr_b, "thresholds independent of the energy lane");
    assert_ne!(spread_a, spread_b, "spread lane does consume energies");
    assert!(
        thr_a[0].iter().all(|&t| t == 7_812_500),
        "every band: hand law at m=4 (got {:?})",
        thr_a[0]
    );
}

// ---------------------------------------------------------------------------
// Integration: engine-level paths, frames, and the differential harness
// ---------------------------------------------------------------------------

/// One engine frame through `process_pair_reuse` with a large constant
/// spectrum on the **LFE path** (no TNS, no pre-echo control, so the
/// stored threshold after the advance is exactly the hand-derived FPE
/// law `max((cap_stored >> 4), pcm >> es)` with `es = min(31, 2m + 16)`,
/// evaluated at the engine's own `mdct_scale` — the stored lane's scale
/// after rescale). Every active band's threshold exceeds the clip cap at
/// loud full-scale content, so every band must sit at the clipped value. This
/// verifies the whole integration: initialization → rescale → threshold
/// init → FPE clip at the engine-supplied scale → delegated
/// spreading/floor. The non-LFE engine paths are covered by the dispatch
/// and multi-frame differential tests (pre-echo control legitimately
/// reshapes thresholds after the clip).
#[test]
fn m43_integration_engine_first_frame_clipping_matches_hand_law() {
    let tables = tables_48k();
    let conf = &tables.long_cfg;
    let mut fpe = FpeChannel::new(conf.pcm_quant_q31());
    let mut ws = FpeScratch::without_perceptual_models();
    let mut spec = [100.0f64; 1024];
    let lin = ChannelInput {
        spectrum: &mut spec,
        seq: WindowSequence::Long,
        grouping: (1, [1, 0, 0, 0]),
        is_lfe: true,
    };
    let (out, _, _) =
        crate::aac_enc::fpe::process_pair_reuse(&mut fpe, None, lin, None, &tables, &mut ws);
    let m = out.mdct_scale;
    assert!(
        (MIN_MDCT_SCALE..=MAX_MDCT_SCALE).contains(&m),
        "engine mdct_scale {m} inside the proven range"
    );
    let cap_stored = fraction_to_stored(clip_cap_f(conf.clip_energy(), m, false));
    let es = (2 * m + 16).min(31);
    assert_eq!(out.thresholds.len(), 1, "long frame: one window");
    let active = out.thresholds[0].len();
    assert!(active > 0, "active bands exist");
    // **M5 re-record (owner movement disposition, 2026-12-01 — explicit owner
    // statement in the project conversation, recorded per the OD-4
    // precedent).** Law at this site: the clipped band's stored value reaches
    // the floor as `cap_stored`; the Q31 composite stores
    // `max(cap_stored >> 4, pcm >> es)` (truncation) while the FPE floor
    // stores `fraction_to_stored(max(cap_f/16, pcm_f·2^(−es)))` —
    // round-to-nearest at the single `05` §7 boundary where the Q31 kernel
    // truncates. `cap_stored mod 16 ≥ 8` here (m = 8), so the cap image is
    // `round(cap_stored/16) = (cap_stored >> 4) + 1 = 30_518` (old 30_517).
    //
    // Old computation, retained verbatim:
    //   let want = (cap_stored >> THR_SHIFTBITS)
    //       .max(crate::aac_enc::q31::shift_int(conf.pcm_quant_q31()[b], -es));
    let cap_f = cap_stored as f64 / Q31_DENOM;
    let cap_image = fraction_to_stored(cap_f / 16.0);
    assert_eq!(
        cap_image, 30_518,
        "recorded M5 cap image round(cap/16) (old cap>>4 = 30_517), m={m}"
    );
    let pcm_f = conf.pcm_quant();
    for b in 0..active {
        let want = fraction_to_stored((cap_f / 16.0).max(pcm_f[b] * 2f64.powi(-es)));
        assert_eq!(
            out.thresholds[0][b], want,
            "band {b}: engine threshold == FPE floor law round(max(cap/16, pcm·2^-es)) (m={m})"
        );
    }
    // Clipping visibly bound: every band sits at the clipped cap value
    // (the pre-clipping thresholds at loud full-scale content far exceed the cap,
    // and the cap floor dominates the PCM floor at this scale).
    //
    // Old assertion, retained verbatim:
    //   assert!(out.thresholds[0].iter().all(|&t| t == cap_stored >> THR_SHIFTBITS), ...)
    assert!(
        out.thresholds[0].iter().all(|&t| t == cap_image),
        "every band sits at the clipped cap image {} (m={m})",
        cap_image
    );
}

/// Multi-frame integration through the existing differential harness:
/// a transition-rich stereo fixture (long/short/START/STOP windows,
/// pre-echo disable/reset paths) with the full audit envelope active —
/// FPE stays within the retained working gates with the float clip in
/// place — and the FPE clip-kernel call accounting is exact over the
/// sequence (frames × channels).
#[test]
fn m43_integration_multi_frame_differential_and_clip_accounting() {
    test_hooks::take_clip_f_calls();
    let s = DiffStream::run_checked("onset-stereo");
    let calls = test_hooks::take_clip_f_calls();
    assert_eq!(
        calls as usize,
        s.frames_compared * s.channels,
        "clip-kernel call accounting over the sequence"
    );
    assert_eq!(s.channels, 2, "stereo sequence");
    assert!(s.frames_compared >= 10, "multi-frame coverage");
    assert!(s.seen(WindowSequence::Long), "long coverage");
    assert!(s.seen(WindowSequence::Short), "short coverage");
    assert!(s.seen(WindowSequence::Start), "START coverage");
    assert!(s.seen(WindowSequence::Stop), "STOP coverage");
    assert!(
        s.preecho_disabled_frames >= 1,
        "pre-echo disable/reset coverage"
    );
}

/// Consecutive frames keep satisfying the cap law (no cross-frame state
/// leaks into the clip): the same engine driven over three frames obeys
/// the hand law on every frame.
#[test]
fn m43_integration_consecutive_frames_cap_law() {
    let tables = tables_48k();
    let conf = &tables.long_cfg;
    let mut fpe = FpeChannel::new(conf.pcm_quant_q31());
    let mut ws = FpeScratch::without_perceptual_models();
    for frame in 0..3u32 {
        let mut spec = [100.0f64; 1024];
        let lin = ChannelInput {
            spectrum: &mut spec,
            seq: WindowSequence::Long,
            grouping: (1, [1, 0, 0, 0]),
            is_lfe: true,
        };
        let (out, _, _) =
            crate::aac_enc::fpe::process_pair_reuse(&mut fpe, None, lin, None, &tables, &mut ws);
        let m = out.mdct_scale;
        let cap_stored = fraction_to_stored(clip_cap_f(conf.clip_energy(), m, false));
        let es = (2 * m + 16).min(31);
        // **M5 re-record (owner movement disposition, 2026-12-01 — explicit
        // owner statement in the project conversation, recorded per the
        // OD-4 precedent).** Law at this site: Q31 truncation (`>> 4`,
        // `>> es`) vs FPE round at the single `05` §7 boundary
        // (`fraction_to_stored(max(cap_f/16, pcm_f·2^(−es)))`); frame 0
        // band 0 (m=8) records 30_518 where the old law pinned 30_517.
        //
        // Old computation, retained verbatim:
        //   let want = (cap_stored >> THR_SHIFTBITS)
        //       .max(crate::aac_enc::q31::shift_int(conf.pcm_quant_q31()[b], -es));
        let cap_f = cap_stored as f64 / Q31_DENOM;
        let pcm_f = conf.pcm_quant();
        for b in 0..out.thresholds[0].len() {
            let want = fraction_to_stored((cap_f / 16.0).max(pcm_f[b] * 2f64.powi(-es)));
            assert_eq!(
                out.thresholds[0][b], want,
                "frame {frame} band {b}: FPE floor law round(max(cap/16, pcm·2^-es)) (m={m})"
            );
        }
        if frame == 0 {
            assert_eq!(
                out.thresholds[0][0], 30_518,
                "frame 0 band 0 (m=8): recorded M5 value (old 30_517)"
            );
        }
    }
}

/// Determinism of the clip stage: the same mirror call on identically
/// initialized state produces bit-identical thresholds and spread.
#[test]
fn m43_clip_stage_is_deterministic_across_runs() {
    let tables = tables_48k();
    let conf = &tables.long_cfg;
    let active = conf.sfb_active();
    let run = || {
        let mut preecho = FpePreEchoState::new_from_stored_pcm(conf.pcm_quant_q31());
        let mut thr: Vec<Vec<i32>> = (0..1).map(|_| band_pattern(2, active, 0, 0xA1)).collect();
        let mut spread: Vec<Vec<i32>> = vec![vec![-1i32; active]];
        let energies: Vec<Vec<i32>> = (0..1).map(|_| band_pattern(2, active, 0, 0xB7)).collect();
        mirror_advance_thresholds(
            &mut preecho,
            &mut thr,
            &mut spread,
            &energies,
            conf,
            active,
            4,
            false,
            WindowSequence::Long,
            false,
        );
        (thr, spread)
    };
    let a = run();
    let b = run();
    assert_eq!(a, b, "double-run byte-identity of the advance");
}

// ---------------------------------------------------------------------------
// Corpus census (Q31 production engine): where clipping binds, and where
// the FPE +1 law applies — the M4.3 successor-evidence input (D4)
// ---------------------------------------------------------------------------

/// Corpus census on the Q31 production engine (the production default
/// when this M4.3 evidence was recorded; Q31 is the selectable numerical
/// reference since OD-12, 2 December 2026):
/// for every frame of a representative fixture set, record the
/// `mdct_scale`, whether the clip cap visibly binds (a band sits at the
/// cap's post-floor image `cap >> 4`), and whether the FPE boundary round
/// differs from the Q31 floor at that scale (the genuine +1 law, computed
/// by comparing the two kernels — never assumed). This is the
/// "corpus maxima at capped bands recorded" evidence: it identifies where
/// the M4.3 float clip is scale-exposed to diverge, for the owner's D4
/// successor-pin decision. No pin is rebaselined here.
#[test]
fn m43_corpus_clip_bind_and_plus_one_census() {
    let names = [
        "sine-stereo",
        "sweep-stereo",
        "noise-mono",
        "onset-stereo",
        "stress-stereo",
        "fpe-fullscale-square-stereo",
        "fpe-max-headroom-stereo",
        "fpe-pow2-boundary-stereo",
        "music-stereo",
        "speech-pauses-stereo",
    ];
    let mut totals = (0usize, 0usize, 0usize, 0usize); // frames, bind, +1-exposed, +1-cap-image
    for name in names {
        let fixture = testdata::fixture_samples(name);
        let channels = fixture.len();
        let sr = testdata::fixture_sample_rate(name);
        let (ch_br, tns_br) = if channels == 1 {
            (112_000, 112_000)
        } else {
            (96_000, 192_000)
        };
        let ((lcfg, _), (scfg, _)) = testdata::load_cfg(sr, ch_br);
        let tables =
            PsyTables::for_rate(sr, ch_br, tns_br, 19_293, lcfg.min_snr_ld, scfg.min_snr_ld)
                .expect("tables build");
        let mut switches: Vec<BlockSwitch> = (0..channels).map(|_| BlockSwitch::new()).collect();
        let mut transforms: Vec<ChannelTransform> =
            (0..channels).map(|_| ChannelTransform::new()).collect();
        let mut ch: Vec<PsyChannel> = (0..channels)
            .map(|_| PsyChannel::new(tables.long_cfg.pcm_quant_q31()))
            .collect();
        let mut ws = PsyScratch::default();
        let n = fixture[0].len().div_ceil(1024) + 2;
        let mut frames = 0usize;
        let mut bind_frames = 0usize;
        let mut plus_one_frames = 0usize;
        let mut cap_image_divergence_frames = 0usize;
        let mut m_hist = std::collections::BTreeMap::new();
        for f in 0..n {
            let fresh: Vec<[i16; 1024]> = (0..channels)
                .map(|c| {
                    let mut block = [0i16; 1024];
                    for (i, v) in block.iter_mut().enumerate() {
                        let t = f * 1024 + i;
                        *v = if t < fixture[c].len() {
                            fixture[c][t]
                        } else {
                            0
                        };
                    }
                    block
                })
                .collect();
            for (sw, fr) in switches.iter_mut().zip(fresh.iter()) {
                sw.process(fr, false);
            }
            if channels == 2 {
                let (l, r) = switches.split_at_mut(1);
                BlockSwitch::synchronize_pair(&mut l[0], &mut r[0]);
            } else {
                switches[0].synchronize_mono();
            }
            let mut specs: Vec<[f64; 1024]> = Vec::with_capacity(channels);
            let mut seqs = Vec::with_capacity(channels);
            let mut groupings = Vec::with_capacity(channels);
            for (c, (tr, sw)) in transforms.iter_mut().zip(switches.iter()).enumerate() {
                let out = tr
                    .process(&fresh[c], sw.sequence(), sw.shape())
                    .expect("mdct");
                let mut spec = [0.0f64; 1024];
                for (d, s) in spec.iter_mut().zip(out.iter()) {
                    *d = *s as f64;
                }
                specs.push(spec);
                seqs.push(sw.sequence());
                groupings.push(sw.grouping());
            }
            let (head, tail) = specs.split_at_mut(1);
            let lin = ChannelInput {
                spectrum: &mut head[0],
                seq: seqs[0],
                grouping: groupings[0],
                is_lfe: false,
            };
            let outs = if channels == 2 {
                let rin = ChannelInput {
                    spectrum: &mut tail[0],
                    seq: seqs[1],
                    grouping: groupings[1],
                    is_lfe: false,
                };
                let (pl, pr) = ch.split_at_mut(1);
                let (ol, or, _) = psy::process_pair_reuse(
                    &mut pl[0],
                    Some(&mut pr[0]),
                    lin,
                    Some(rin),
                    &tables,
                    &mut ws,
                );
                vec![ol, or.expect("stereo out")]
            } else {
                let (ol, _, _) =
                    psy::process_pair_reuse(&mut ch[0], None, lin, None, &tables, &mut ws);
                vec![ol]
            };
            frames += 1;
            let mut frame_bind = false;
            let mut frame_plus_one = false;
            let mut frame_cap_diverges = false;
            for out in &outs {
                let m = out.mdct_scale;
                let short = out.thresholds.len() > 1;
                let conf: &crate::aac_enc::sfb::SfbConfig = if short {
                    &tables.short_cfg
                } else {
                    &tables.long_cfg
                };
                let clip_q31 = conf.clip_energy_q31();
                let cap_q31 = clip_cap(clip_q31, m, short);
                // The FPE +1 law at this scale (kernel comparison, not a
                // hardcoded table).
                let cap_fpe =
                    fraction_to_stored(clip_cap_f(conf.clip_energy(), m, short).min(MAXVAL_F));
                let plus_one_scale = cap_fpe > cap_q31;
                // The capped band's own post-floor image differs only when
                // the two caps land on different `>> 4` values (Q31 cap
                // ≡ 15 mod 16). This is a **conservative** divergence
                // indicator: the spreading envelope propagates the +1 to
                // other band values, where it survives at any value sitting
                // on a `>> 4` boundary — the empirical per-fixture truth is
                // the psy-boundary digest comparison.
                let cap_image_diverges = (cap_fpe >> THR_SHIFTBITS) != (cap_q31 >> THR_SHIFTBITS);
                *m_hist.entry(m).or_insert(0usize) += 1;
                // Visible binding: a band sitting exactly at the cap's
                // post-floor image (the PCM floor cannot produce it at
                // these scales — the cap image dominates).
                let cap_floor = cap_q31 >> THR_SHIFTBITS;
                if out.thresholds.iter().any(|w| w.contains(&cap_floor)) {
                    frame_bind = true;
                    if plus_one_scale {
                        frame_plus_one = true;
                    }
                    if plus_one_scale && cap_image_diverges {
                        frame_cap_diverges = true;
                    }
                }
            }
            if frame_bind {
                bind_frames += 1;
            }
            if frame_plus_one {
                plus_one_frames += 1;
            }
            if frame_cap_diverges {
                cap_image_divergence_frames += 1;
            }
        }
        println!(
            "CENSUS {name}: frames={frames} bind_frames={bind_frames} \
             plus_one_exposed_frames={plus_one_frames} \
             cap_image_divergence_frames={cap_image_divergence_frames} m_hist={m_hist:?}"
        );
        totals.0 += frames;
        totals.1 += bind_frames;
        totals.2 += plus_one_frames;
        totals.3 += cap_image_divergence_frames;
    }
    println!(
        "M4.3 census totals: {totals:?} \
         (frames, clip-bind frames, +1-exposed frames, +1-cap-image-divergence frames)"
    );
    assert!(totals.1 > 0, "clipping must bind somewhere in the corpus");
    assert!(
        totals.2 > 0,
        "the +1 law must be corpus-exposed (matches the sweep-stereo pin divergence)"
    );
    assert!(
        totals.3 > 0,
        "the +1 must survive the PCM floor somewhere (the observed pin divergences)"
    );
}
