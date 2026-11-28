//! Ferrite: part of a Third-Party Modified Version of the Fraunhofer FDK AAC
//! Codec Library for Android. Modifications and Rust implementation copyright
//! © 2025–2026 Jeroen Steenvoorde. Modification notice date: 2026-11-16.
//! Package: ferrite-aac (package license FDK-AAC); see rust/NOTICE for the full license text.
//! FPE float threshold chain — M4.1 threshold initialization implemented.
//!
//! **M4.1 (FPE-4.1a):** [`init_threshold_f`] replaces the Q31
//! `fmult(E_st, C_RATIO_Q31)` at the rescale site with the native f64
//! fraction product `T_f = E_f·C_RATIO_F` (`docs/fpe/05` §6.3), consuming
//! the M3 float band energies. The stored `i32` threshold is produced only
//! at the `05` §7 boundary ([`super::output::fraction_to_stored`]) — no Q31
//! intermediate is computed.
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
//!   the absence). **Only the init kernel is implemented at M4.1**; clip
//!   and spreading remain Q31-delegated until their stages.
//! - **M5 (FPE-5.1):** float PCM quantization floor with the accumulating
//!   per-window `energyShift` (start 2m, +16/window, cap 31, sign
//!   branches), `max(T_f/16, pcm_f·2^(∓shift))` (`docs/fpe/05` §6.4).
//!   The PCM floor is FDK's absolute floor; no ATH table is invented
//!   (`docs/fpe/03` §4.5).
//!
//! Upstream: `psy_main.cpp:702-703/926-939/955-971/1009-1017`,
//! `spreading.cpp:105-125`. Q31 mirrors (read-only):
//! `thresholds.rs:130/137/149/167`.

use super::constants::C_RATIO_F;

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
