//! Ferrite: part of a Third-Party Modified Version of the Fraunhofer FDK AAC
//! Codec Library for Android. Modifications and Rust implementation copyright
//! © 2025–2026 Jeroen Steenvoorde. Modification notice date: 2026-11-16.
//! Package: ferrite-aac (package license FDK-AAC); see rust/NOTICE for the full license text.
//! FPE float threshold chain — M4.1 threshold initialization and M4.2
//! advance-stage composite orchestration mirror implemented.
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
//! → spread-energy copy + spreading — while **every value stage still
//! delegates to the unchanged Q31 kernels** (`thresholds::clip_cap`,
//! `thresholds::spreading_max`, `thresholds::apply_pcm_floor`,
//! `thresholds::PreEchoState`). Zero value change by construction (M4
//! plan §3.2/§6); M4.3–M4.5 swap the clip/spreading call sites, M5 the
//! PCM-floor call site and M6 the pre-echo state type, one call site each.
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
//!   orchestration mirror; clip and both spreadings remain Q31-delegated
//!   until their stages.**
//! - **M5 (FPE-5.1):** float PCM quantization floor with the accumulating
//!   per-window `energyShift` (start 2m, +16/window, cap 31, sign
//!   branches), `max(T_f/16, pcm_f·2^(∓shift))` (`docs/fpe/05` §6.4).
//!   The PCM floor is FDK's absolute floor; no ATH table is invented
//!   (`docs/fpe/03` §4.5).
//!
//! Upstream: `psy_main.cpp:702-703/926-939/955-971/1009-1017`,
//! `spreading.cpp:105-125`. Q31 mirrors (read-only):
//! `thresholds.rs:130/137/149/167`, `psy.rs:1256-1292`.

use super::constants::C_RATIO_F;
use crate::aac_enc::block_switch::WindowSequence;
use crate::aac_enc::sfb::SfbConfig;
use crate::aac_enc::thresholds::{apply_pcm_floor, clip_cap, spreading_max, PreEchoState};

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

/// FPE-owned threshold-advance composite mirror (M4.2 seam stage, A-13
/// disposition; M4 plan §3.2/§6, `docs/fpe/05` §6.3/§6.4).
///
/// Stage-for-stage mirror of [`crate::aac_enc::psy::advance_thresholds`]
/// (`psy.rs:1256-1292`, upstream `psy_main.cpp:922-1019` minus MS),
/// operating on FPE-owned state and scratch. **M4.2 owns only the
/// sequencing and integration boundary**: identical per-channel
/// factors/headroom setup, identical `active` band indexing, LFE
/// handling, `energyShift` accumulation, window iteration order, and the
/// pre-echo STOP-before/START-after reset discipline with
/// `set_enabled(true)` between them. **Every value stage delegates to the
/// unchanged Q31 kernels**: the clip cap (`thresholds::clip_cap` and the
/// per-band `min`), threshold spreading (`thresholds::spreading_max`),
/// the PCM floor (`thresholds::apply_pcm_floor`, whose `energyShift`
/// accumulation lives here exactly as in the Q31 composite), the
/// pre-echo control (`thresholds::PreEchoState::{control,
/// reset_for_transition, set_enabled}`) and the spread-energy copy +
/// spreading. No arithmetic is introduced or altered; the delegated
/// implementation and operation order are those of the Q31 composite, so
/// the M4.2 swap is zero value change. Later milestones replace single
/// call sites here (M4.3 clip, M4.4 spreading, M4.5 spread energy, M5
/// PCM floor, M6 pre-echo state).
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
    let (mask_hi, mask_lo) = conf.mask_factors_q31();
    let (spr_hi, spr_lo) = conf.mask_factors_spr_q31();
    let clip = clip_cap(conf.clip_energy_q31(), mdct_scale, short_window);
    let mut energy_shift = 2 * mdct_scale;
    for w in 0..thr.len() {
        for t in thr[w][..active].iter_mut() {
            *t = (*t).min(clip);
        }
        spreading_max(active, mask_lo, mask_hi, &mut thr[w]);
        apply_pcm_floor(&mut thr[w], conf.pcm_quant_q31(), &mut energy_shift);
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
        spread[w][..active].copy_from_slice(&energies[w][..active]);
        spreading_max(active, spr_lo, spr_hi, &mut spread[w]);
    }
}

/// Test-only dispatch evidence (M4.2; production never reads this).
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
    }

    pub(crate) fn record_advance_call() {
        ADVANCE_MIRROR_CALLS.set(ADVANCE_MIRROR_CALLS.get() + 1);
    }

    /// Take (and reset) the per-thread mirror call count.
    pub(crate) fn take_advance_calls() -> u64 {
        ADVANCE_MIRROR_CALLS.take()
    }
}
