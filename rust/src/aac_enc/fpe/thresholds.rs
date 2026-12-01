//! Ferrite: part of a Third-Party Modified Version of the Fraunhofer FDK AAC
//! Codec Library for Android. Modifications and Rust implementation copyright
//! © 2025–2026 Jeroen Steenvoorde. Modification notice date: 2026-11-16.
//! Package: ferrite-aac (package license FDK-AAC); see rust/NOTICE for the full license text.
//! FPE float threshold chain — M4.1 threshold initialization, M4.2
//! advance-stage composite orchestration mirror, M4.3 clip cap, M4.4
//! threshold spreading, M4.5 spread energy and M5 PCM floor implemented.
//! M4.4 swapped the threshold-spreading kernel; M4.5 swapped the
//! spread-energy call site; M5 swapped the PCM-floor call site; the
//! pre-echo control remains Q31-delegated (M6).
//!
//! **M4.1 (FPE-4.1a):** [`init_threshold_f`] replaces the Q31
//! `fmult(E_st, C_RATIO_Q31)` at the rescale site with the native f64
//! fraction product `T_f = E_f·C_RATIO_F` (`docs/fpe/05` §6.3), consuming
//! the M3 float band energies. The stored `i32` threshold is produced only
//! at the `05` §7 boundary ([`super::output::fraction_to_stored`]) — no Q31
//! intermediate is computed.
//!
//! **M4.2 (A-13 seam stage):** [`advance_thresholds`] is the FPE-owned
//! composite orchestration mirror of `psy::advance_thresholds`
//! (`psy.rs:1256-1292`). It owns the sequencing and integration boundary
//! only — per-window clip → threshold spreading → PCM floor → pre-echo
//! control with the STOP-before/START-after resets and `set_enabled(true)`
//! → spread-energy copy + spreading — while the value stages that have
//! not yet been migrated still delegate to the unchanged Q31 kernels
//! (`thresholds::PreEchoState`). M4 plan §3.2/§6; M4.3 swapped the clip
//! call site, M4.4 swapped the threshold-spreading call site, M4.5
//! swapped the spread-energy call site, M5 swapped the PCM-floor call
//! site and M6 the pre-echo state type, one call site each.
//!
//! **M4.3 (FPE-4.1b):** [`clip_cap_f`] is the FPE-native clip cap
//! (`docs/fpe/05` §6.3) and the mirror's clip stage uses it: the stored
//! threshold is restarted as its exact Q31 fraction (`05` §1.3),
//! `T'_f = min(T_f, C_cap)`, and the result is re-quantized at the single
//! `05` §7 boundary ([`super::output::fraction_to_stored`]) — the Q31
//! `clip_cap` delegation is removed from the FPE path (the Q31 kernel
//! itself is unchanged and remains the production default). Uncapped
//! bands round-trip bit-exactly; a capped band can differ from the Q31
//! arithmetic-shift floor by one stored LSB (round-to-nearest at the
//! boundary) — the documented and characterized M4.3 numerical
//! difference, bounded by the retained `q31_tol` gate and the M4.7
//! envelope to come.
//!
//! **M4.5 (FPE-4.2a, spread energy):** the mirror's spread-energy stage
//! no longer delegates to the Q31 `spreading_max` with the stored `spr`
//! factors: the stored per-window energies are restarted as their
//! exact fraction image (`05` §1.3; every `i32` is exact in f64 and the
//! `/2^31` exponent shift rounds nowhere; `05` §6.4 `S_f[b] = E_f[b]`),
//! spread with the existing float kernel [`spreading_max_f`] consuming
//! the **tabulated** float `spr` factors
//! ([`SfbConfig::mask_factors_spr`], never recomputed in float), and
//! re-quantized at the single `05` §7 boundary
//! ([`super::output::fraction_to_stored`], round-to-nearest,
//! saturating) per band — the Q31 `spreading_max` delegation is removed
//! from the FPE path (the Q31 kernel itself is unchanged and remains the
//! production default, as do the Q31 composite and `sfb.rs`). An
//! envelope term that is not an exact integer can sit one stored LSB
//! above the Q31 arithmetic-shift chain (round-to-nearest at the
//! boundary, no in-kernel rounding) — the documented and characterized
//! M4.5 numerical difference, bounded by the retained derived spread
//! envelope and to be dispositioned with the M4.7 chain terms.
//!
//! **M5 (FPE-5.1, PCM floor):** the mirror's PCM-floor stage no longer
//! delegates to the Q31 `apply_pcm_floor`: each stored post-spreading
//! threshold is restarted as its exact fraction image (`05` §1.3), the
//! `energyShift` accumulator keeps its exact integer semantics inside the
//! float kernel [`apply_pcm_floor_f`] (start `2·m`, `+= PCM_QUANT_THR_SCALE`
//! per window, the `min(31, …)` caps and sign branches of `05` §6.4), and
//! the floor value is computed in f64 from the **tabulated**
//! [`SfbConfig::pcm_quant`] fractions with exact power-of-two scaling
//! (`2f64.powi`, as in [`clip_cap_f`]): `T_f[b] = max(T_f[b]/16.0,
//! pcm_f[b]·2^(∓es))`, then a single `05` §7 boundary per band
//! ([`super::output::fraction_to_stored`]). The fraction `/16.0` keeps the
//! sub-LSB bits the C `>> THR_SHIFTBITS` truncates, so a band whose stored
//! threshold is `≥ 8 (mod 16)` reads `round(st/16) = (st>>4) + 1` — one
//! stored LSB above the Q31 `>> 4`; the floor term's round-to-nearest at
//! the boundary can add another +1 against the Q31 arithmetic-shift floor
//! — the documented and characterized M5 numerical difference, bounded by
//! the retained `q31_tol` gate. The Q31 kernel itself is unchanged and
//! remains the production default, as do the Q31 composite and `sfb.rs`.
//!
//! Planned content (roadmap `09`, one kernel group per milestone, each
//! gated by the Q31↔FPE differential harness):
//!
//! - **M4 (FPE-4.1/4.2):** float threshold init (`T_f = E_f·C_RATIO_f`)
//!   and clip cap with the identical shift/headroom branch logic
//!   (`docs/fpe/05` §6.3); float two-pass max-envelope spreading for
//!   thresholds and spread energy, consuming the **tabulated** f64
//!   factors (`SfbConfig::mask_factors()`/`mask_factors_spr()`, never
//!   recomputed in float — `docs/fpe/03` §4.3). Tonality is not
//!   implemented (PNS-gated upstream, absent in Ferrite; FPE-4.3 asserts
//!   the absence). **M4.1 swapped the init kernel; M4.2 added the
//!   orchestration mirror; M4.3 swapped the clip kernel; M4.4 swapped the
//!   threshold-spreading kernel; M4.5 swapped the spread-energy call
//!   site; M5 swapped the PCM-floor call site.**
//! - **M5 (FPE-5.1):** float PCM quantization floor with the accumulating
//!   per-window `energyShift` (start 2m, +16/window, cap 31, sign
//!   branches), `max(T_f/16, pcm_f·2^(∓shift))` (`docs/fpe/05` §6.4) —
//!   implemented as [`apply_pcm_floor_f`]. The PCM floor is FDK's
//!   absolute floor; no ATH table is invented (`docs/fpe/03` §4.5).
//!
//! Upstream: `psy_main.cpp:702-703/926-939/955-971/1009-1017`,
//! `spreading.cpp:105-125`. Q31 mirrors (read-only):
//! `thresholds.rs:130/137/149/167`, `psy.rs:1256-1292`.

use super::constants::{C_RATIO_F, MAXVAL_F};
use super::output::fraction_to_stored;
use crate::aac_enc::block_switch::WindowSequence;
use crate::aac_enc::sfb::SfbConfig;
use crate::aac_enc::thresholds::{PreEchoState, PCM_QUANT_THR_SCALE, THR_SHIFTBITS};

/// Float threshold initialization (`docs/fpe/05` §6.3; FPE-4.1a).
///
/// `T_f = E_f · C_RATIO_F`, one f64 product in the Q31-fraction domain on
/// the native float band energy from [`super::energy`]. The product is
/// correctly rounded by IEEE-754 and is **not** a Q31 result converted back
/// to floating point: the Q31 `fmult` floor is never performed. The
/// orchestration converts the returned fraction threshold to the stored
/// `i32` at the established `05` §7 boundary
/// ([`super::output::fraction_to_stored`], round-to-nearest, saturating).
///
/// Upstream: `psy_main.cpp:702-703` (`fMult(E, C_RATIO)`). Q31 mirror
/// (read-only): [`crate::aac_enc::thresholds::init_threshold`].
pub(super) fn init_threshold_f(energy_f: f64) -> f64 {
    energy_f * C_RATIO_F
}

/// Proven reachable `mdctScale` range at the clip call sites (M4.3
/// runtime range proof, verified against the production call path in
/// `psy.rs` / `fpe/orchestrate.rs` — the only suppliers of `advance_thresholds`'
/// `mdct_scale`):
///
/// - **Lower bound `-3`:** the initial scale is `MDCT_SCALE_LONG = 12` /
///   `MDCT_SCALE_SHORT = 9` (the all-zero element path pins `m = 0`), and
///   the rescale subtracts `finalShift = min(minSpecShift, nrgShift)`
///   which C asserts `>= 0` and clamps `<= m + 3`, so `m >= m0 - (m0 + 3)
///   = -3`; the TNS/rescale increments are non-negative.
/// - **Upper bound `17` (long only):** `12` + 1 (TNS pre-encode halving,
///   long windows only) + `tnsSpecShift <= 4` (the
///   `band_energy_long_into` Ld `shiftBits` loop, `k = ceil(maxLd·32)`
///   with `maxLd < 8/64` for reachable inputs; short windows never
///   accumulate it — an element is pure-short or pure-long after
///   block-switch synchronization). Short windows stay `<= 9`.
///
/// Hence `shift = 2m - THR_SHIFTBITS ∈ [-10, 30]` and the Q31
/// `shift_int` right-shift clamp at 31 bits is **unreachable**. If this
/// range is ever widened, the Q31 `min(shift, 31)` clamp semantics and
/// the exact float `2^(−shift)` equivalence must be explicitly
/// reconsidered; the release-active `assert!` in [`clip_cap_f`] makes a
/// silent divergence impossible in every build (M43-R2).
pub(super) const MIN_MDCT_SCALE: i32 = -3;
pub(super) const MAX_MDCT_SCALE: i32 = 17;

/// FPE-native clip cap (M4.3, FPE-4.1b; `docs/fpe/05` §6.3) — the float
/// image of the Q31 [`crate::aac_enc::thresholds::clip_cap`].
///
/// `clip_f` is the configuration's clipping-energy fraction
/// (`SfbConfig::clip_energy()`); the short-window configuration already
/// carries its `>> 6` adjustment, which is never applied again. With
/// `s = 2m − THR_SHIFTBITS` and short-window headroom `h = 6`:
///
/// ```text
/// C_cap = clip_f · 2^(−s)   if s ≥ −h     (exact power-of-two scaling)
/// C_cap = MAXVAL_F          otherwise     (the uncapped branch)
/// ```
///
/// Both Q31 shift branches (left and right of `s`) are the same exact
/// power-of-two scaling in the fraction domain (`05` §4) — the branch
/// matters in Q31 only for its overflow/uncapped behaviour — and the
/// short-window flag enters only through the headroom condition. The
/// `2f64.powi` scaling is bit-exact for every exponent in the proven
/// range above. The stored image of a scaled cap is `round(clip·2^(−s))`
/// at the §7 boundary, which can sit one stored LSB above the Q31
/// arithmetic-shift floor (the documented M4.3 rounding difference).
///
/// Upstream: `psy_main.cpp:926-939`. Q31 mirror (read-only):
/// [`crate::aac_enc::thresholds::clip_cap`].
pub(super) fn clip_cap_f(clip_f: f64, mdct_scale: i32, short_window: bool) -> f64 {
    #[cfg(test)]
    test_hooks::record_clip_f_call();
    // Release-active range guard (M43-R2): the proven production
    // invariant is rechecked against the `mdct_scale` derivation
    // (initial scale 12/9 or 0 on the all-zero path, `final_shift`
    // clamped `<= m0 + 3` and `>= 0`, long-only TNS `+1`,
    // `tns_spec_shift <= 4`), so no valid encoder input can reach this
    // panic. The check is a single integer range comparison per call
    // (one clip evaluation per channel frame) — no other behaviour or
    // performance impact.
    assert!(
        (MIN_MDCT_SCALE..=MAX_MDCT_SCALE).contains(&mdct_scale),
        "FPE clip_cap_f: mdct_scale {mdct_scale} outside the proven range \
         [{MIN_MDCT_SCALE}, {MAX_MDCT_SCALE}] — the Q31 min(shift, 31) clamp \
         semantics must be reconsidered before the range is widened"
    );
    let shift = 2 * mdct_scale - THR_SHIFTBITS;
    let headroom = if short_window { 6 } else { 0 };
    if shift >= -headroom {
        clip_f * 2f64.powi(-shift)
    } else {
        MAXVAL_F
    }
}

/// FPE-native two-pass max-envelope threshold spreading (M4.4, FPE-4.2a;
/// `docs/fpe/05` §6.4). Identical traversal to the Q31
/// `thresholds::spreading_max`; f64 multiplies with the tabulated fraction
/// factors; no rounding inside the kernel (boundary round at the call site).
/// Since M4.5 the kernel serves both float spread lanes of the mirror
/// (thresholds and spread energy); dispatch evidence is recorded at the
/// two call sites, not in the kernel.
pub(super) fn spreading_max_f(n: usize, mask_lo: &[f64], mask_hi: &[f64], x: &mut [f64]) {
    debug_assert!(n >= 1 && mask_lo.len() >= n && mask_hi.len() >= n && x.len() >= n);
    let mut d = x[0];
    for i in 1..n {
        d = x[i].max(mask_hi[i] * d);
        x[i] = d;
    }
    d = x[n - 1];
    for i in (0..n - 1).rev() {
        d = x[i].max(mask_lo[i] * d);
        x[i] = d;
    }
}

/// FPE-native PCM quantization floor (M5, FPE-5.1; `docs/fpe/05` §6.4) —
/// the float image of the Q31
/// [`crate::aac_enc::thresholds::apply_pcm_floor`] (read-only; the Q31
/// kernel, the Q31 composite and `sfb.rs` remain the production default
/// and numerical reference).
///
/// **Fraction restart:** each stored post-spreading threshold is read as
/// its exact Q31 fraction image (`05` §1.3; every `i32` is exact in f64
/// and the `/2^31` exponent shift rounds nowhere) — not re-derived in
/// float. **Floor law:** the accumulating per-channel `energy_shift` is
/// owned by the mirror exactly as in the Q31 composite (start `2·m`) and
/// keeps its exact integer semantics inside this float kernel — the same
/// `+= PCM_QUANT_THR_SCALE` per window, the same `min(31, …)` caps at the
/// same points and the same sign branches (`05` §6.4) — while the floor
/// **value** is computed in f64 from the tabulated fraction accessor
/// [`SfbConfig::pcm_quant`] (never recomputed in float):
///
/// ```text
/// es += PCM_QUANT_THR_SCALE
/// if es >= 0 { es = min(31, es); floor_f = pcm_f[b]·2^(−es) }
/// else       { es = min(31, −es); floor_f = pcm_f[b]·2^(+es) }
/// T_f[b] = max(T_f[b]/16.0, floor_f)
/// stored[b] = fraction_to_stored(T_f[b])   // single §7 boundary per band
/// ```
///
/// The `2f64.powi` scaling is bit-exact for every reachable integer
/// shift, as in [`clip_cap_f`]. The fraction `/16.0` keeps the sub-LSB
/// bits the C `>> THR_SHIFTBITS` truncates: where the stored threshold's
/// value mod 16 is ≥ 8, `round(st/16) = (st>>4) + 1` — the documented ≤
/// +1 stored-LSB difference at the single `05` §7 boundary (e.g. 52010 →
/// 3250.625 → FPE 3251 vs Q31 3250); the floor term's round-to-nearest
/// can add another +1 against the Q31 arithmetic-shift floor.
/// **Full-window iteration preserved:** the kernel runs over the whole `thr`
/// slice (inactive tail included), zipped against the pcm table exactly
/// as the Q31 kernel does — the inactive tail stays floor-driven exactly
/// as in Q31.
///
/// Upstream: `psy_main.cpp:955-971`. Q31 mirror (read-only):
/// [`crate::aac_enc::thresholds::apply_pcm_floor`].
pub(super) fn apply_pcm_floor_f(thr: &mut [i32], pcm_f: &[f64], energy_shift: &mut i32) {
    *energy_shift += PCM_QUANT_THR_SCALE;
    let floor_scale = if *energy_shift >= 0 {
        *energy_shift = (*energy_shift).min(31);
        2f64.powi(-*energy_shift)
    } else {
        *energy_shift = (-*energy_shift).min(31);
        2f64.powi(*energy_shift)
    };
    for (t, &p) in thr.iter_mut().zip(pcm_f.iter()) {
        // Fraction restart (`05` §1.3): the stored post-spreading
        // threshold is read as its exact Q31 fraction image.
        let t_f = *t as f64 / 2_147_483_648.0;
        // Floor law (`05` §6.4): the /16.0 keeps the sub-LSB bits the C
        // >>THR_SHIFTBITS truncates; single §7 boundary per band out.
        *t = fraction_to_stored((t_f / 16.0).max(p * floor_scale));
    }
}

/// FPE-owned threshold-advance composite mirror (M4.2 seam stage, A-13
/// disposition; M4 plan §3.2/§6, `docs/fpe/05` §6.3/§6.4).
///
/// Stage-for-stage mirror of [`crate::aac_enc::psy::advance_thresholds`]
/// (`psy.rs:1256-1292`, upstream `psy_main.cpp:922-1019` minus MS),
/// operating on FPE-owned state and scratch. **M4.2 owns the
/// sequencing and integration boundary**: identical per-channel
/// factors/headroom setup, identical `active` band indexing, LFE
/// handling, `energyShift` accumulation, window iteration order, and the
/// pre-echo STOP-before/START-after reset discipline with
/// `set_enabled(true)` between them. **M4.3 owns the clip stage**
/// ([`clip_cap_f`] with the per-band fraction restart and the `05` §7
/// boundary round). **M4.4 owns the threshold-spreading stage**
/// ([`spreading_max_f`] with the per-window fraction restart and the `05`
/// §7 boundary round). **M4.5 owns the spread-energy stage** (the same
/// fraction-restart → float kernel → boundary law on the stored energy
/// lane, with the tabulated `mask_factors_spr()` factors). **M5 owns the
/// PCM-floor stage** ([`apply_pcm_floor_f`]: per-window fraction restart
/// from the post-spreading stored lane, the float floor law on the
/// tabulated `pcm_quant()` fractions, the exact integer `energyShift`
/// accumulation — which lives here exactly as in the Q31 composite —
/// and the single `05` §7 boundary per band). **The remaining value
/// stage delegates to the unchanged Q31 kernel**: the pre-echo control
/// (`thresholds::PreEchoState::{control, reset_for_transition,
/// set_enabled}`). No other arithmetic is introduced or altered; the
/// next milestone replaces a single call site here (M6 pre-echo state
/// type), one call site each.
///
/// Upstream: `psy_main.cpp:922-1019`. Q31 mirror (read-only):
/// [`crate::aac_enc::psy::advance_thresholds`].
#[allow(clippy::too_many_arguments)]
pub(super) fn advance_thresholds(
    preecho: &mut PreEchoState,
    thr: &mut [Vec<i32>],
    spread: &mut [Vec<i32>],
    energies: &[Vec<i32>],
    conf: &SfbConfig,
    active: usize,
    mdct_scale: i32,
    short_window: bool,
    seq: WindowSequence,
    is_lfe: bool,
) {
    #[cfg(test)]
    test_hooks::record_advance_call();
    let (mask_hi, mask_lo) = conf.mask_factors();
    let (spr_hi_f, spr_lo_f) = conf.mask_factors_spr();
    let cap_f = clip_cap_f(conf.clip_energy(), mdct_scale, short_window);
    let mut energy_shift = 2 * mdct_scale;
    for w in 0..thr.len() {
        for t in thr[w][..active].iter_mut() {
            // M4.3 clip stage (FPE-4.1b, `05` §6.3): fraction restart —
            // the stored threshold is read as its exact Q31 fraction
            // (`05` §1.3; every i32 is exact in f64 and the /2^31
            // exponent shift rounds nowhere), capped in f64, and
            // re-quantized at the single `05` §7 boundary. Uncapped
            // bands round-trip bit-exactly; a capped band can sit one
            // stored LSB above the Q31 arithmetic-shift floor — the
            // documented M4.3 rounding difference.
            let t_f = *t as f64 / 2_147_483_648.0;
            *t = fraction_to_stored(t_f.min(cap_f));
        }
        // M4.4 threshold-spreading stage (FPE-4.2a, `05` §6.4): fraction restart
        // from the post-clip stored lane (exact image, §5.1.4), f64 two-pass
        // envelope with tabulated factors, single `05` §7 boundary per band.
        #[cfg(test)]
        test_hooks::record_spreading_f_call();
        let mut buf = [0f64; 64];
        for (b, &t) in thr[w][..active].iter().enumerate() {
            buf[b] = t as f64 / 2_147_483_648.0;
        }
        spreading_max_f(active, mask_lo, mask_hi, &mut buf[..active]);
        for (b, t) in thr[w][..active].iter_mut().enumerate() {
            *t = fraction_to_stored(buf[b]);
        }
        // M5 PCM-floor stage (FPE-5.1, `05` §6.4): fraction restart from
        // the post-spreading stored lane (exact image, §1.3), the float
        // floor law on the tabulated `pcm_quant()` fractions with the
        // exact integer `energyShift` semantics (owned above exactly as in
        // the Q31 composite), single `05` §7 boundary per band. The
        // fraction /16.0 keeps the sub-LSB bits the C >>THR_SHIFTBITS
        // truncates, so a band with stored value mod 16 ≥ 8 can sit one
        // stored LSB above the Q31 `>> 4` — the documented M5 rounding
        // difference.
        #[cfg(test)]
        test_hooks::record_pcm_floor_f_call();
        apply_pcm_floor_f(&mut thr[w], conf.pcm_quant(), &mut energy_shift);
        if !is_lfe {
            if seq == WindowSequence::Stop {
                preecho.reset_for_transition(active);
            }
            preecho.control(&mut thr[w], mdct_scale);
            preecho.set_enabled(true);
            if seq == WindowSequence::Start {
                preecho.reset_for_transition(active);
            }
        }
        // M4.5 spread-energy stage (FPE-4.2a, `05` §6.4): fraction restart
        // from the stored energy lane — the stored per-window energies are
        // read as their exact Q31 fraction image (`05` §1.3; every i32 is
        // exact in f64 and the /2^31 exponent shift rounds nowhere;
        // `05` §6.4 `S_f[b] = E_f[b]`, not a re-derived float energy) —
        // f64 two-pass envelope with the tabulated spr factors, single
        // `05` §7 boundary per band. An envelope term that is not an exact
        // integer can sit one stored LSB above the Q31 arithmetic-shift
        // chain — the documented M4.5 rounding difference.
        let mut spr_buf = [0f64; 64];
        for (b, &e) in energies[w][..active].iter().enumerate() {
            spr_buf[b] = e as f64 / 2_147_483_648.0;
        }
        #[cfg(test)]
        test_hooks::record_spreading_f_spr_call();
        spreading_max_f(active, spr_lo_f, spr_hi_f, &mut spr_buf[..active]);
        for (b, s) in spread[w][..active].iter_mut().enumerate() {
            *s = fraction_to_stored(spr_buf[b]);
        }
    }
}

/// Test-only dispatch evidence (M4.2 advance mirror, M4.3 clip kernel,
/// M4.4 spreading kernel, M4.5 spread-energy lane, M5 PCM-floor lane;
/// production never reads this).
#[cfg(test)]
pub(super) mod test_hooks {
    use std::cell::Cell;

    std::thread_local! {
        /// Number of times the FPE-owned [`advance_thresholds`] mirror was
        /// entered on this thread. Thread-local so the M4.2 dispatch tests
        /// stay exact under the test binary's parallel test threads: each
        /// test drives the engines on its own thread. Lets them prove the
        /// FPE execution path reaches the FPE-owned orchestration (mono
        /// 1 / stereo 2 per frame, multi-frame accounting exact) and the
        /// Q31 engine does not (0). No production observability is added:
        /// the counter exists only under `cfg(test)`.
        static ADVANCE_MIRROR_CALLS: Cell<u64> = const { Cell::new(0) };

        /// Number of times the FPE-native [`clip_cap_f`] kernel was
        /// entered on this thread (M4.3 dispatch evidence; the mirror
        /// calls it exactly once per channel frame). Same thread-local
        /// discipline as `ADVANCE_MIRROR_CALLS`.
        static CLIP_F_CALLS: Cell<u64> = const { Cell::new(0) };

        /// Number of times the mirror's **threshold-spreading call site**
        /// (M4.4 lane) entered [`super::spreading_max_f`] on this thread.
        /// Since the M4.5 lane split the recording happens at the two
        /// call sites of the mirror — once per window each — so this
        /// counter keeps its M4.4 meaning (one threshold-window call per
        /// window) and the spread-energy lane is counted separately by
        /// `SPREADING_F_SPR_CALLS`. Same thread-local discipline as
        /// `ADVANCE_MIRROR_CALLS`. No production observability is added:
        /// the counter exists only under `cfg(test)`.
        static SPREADING_F_CALLS: Cell<u64> = const { Cell::new(0) };

        /// Number of times the mirror's **spread-energy call site**
        /// (M4.5 lane) entered [`super::spreading_max_f`] on this thread
        /// (once per window). Same thread-local discipline as
        /// `ADVANCE_MIRROR_CALLS`; production never reads this.
        static SPREADING_F_SPR_CALLS: Cell<u64> = const { Cell::new(0) };

        /// Number of times the mirror's **PCM-floor call site** (M5 lane)
        /// entered [`super::apply_pcm_floor_f`] on this thread (once per
        /// window). Same thread-local discipline as `ADVANCE_MIRROR_CALLS`;
        /// production never reads this.
        static PCM_FLOOR_F_CALLS: Cell<u64> = const { Cell::new(0) };
    }

    pub(crate) fn record_advance_call() {
        ADVANCE_MIRROR_CALLS.set(ADVANCE_MIRROR_CALLS.get() + 1);
    }

    /// Take (and reset) the per-thread mirror call count.
    pub(crate) fn take_advance_calls() -> u64 {
        ADVANCE_MIRROR_CALLS.take()
    }

    pub(crate) fn record_clip_f_call() {
        CLIP_F_CALLS.set(CLIP_F_CALLS.get() + 1);
    }

    /// Take (and reset) the per-thread FPE clip-kernel call count.
    pub(crate) fn take_clip_f_calls() -> u64 {
        CLIP_F_CALLS.take()
    }

    pub(crate) fn record_spreading_f_call() {
        SPREADING_F_CALLS.set(SPREADING_F_CALLS.get() + 1);
    }

    /// Take (and reset) the per-thread FPE spreading-kernel call count.
    pub(crate) fn take_spreading_f_calls() -> u64 {
        SPREADING_F_CALLS.take()
    }

    pub(crate) fn record_spreading_f_spr_call() {
        SPREADING_F_SPR_CALLS.set(SPREADING_F_SPR_CALLS.get() + 1);
    }

    /// Take (and reset) the per-thread spread-energy-lane call count.
    pub(crate) fn take_spreading_f_spr_calls() -> u64 {
        SPREADING_F_SPR_CALLS.take()
    }

    pub(crate) fn record_pcm_floor_f_call() {
        PCM_FLOOR_F_CALLS.set(PCM_FLOOR_F_CALLS.get() + 1);
    }

    /// Take (and reset) the per-thread PCM-floor-lane call count.
    pub(crate) fn take_pcm_floor_f_calls() -> u64 {
        PCM_FLOOR_F_CALLS.take()
    }
}
