//! Ferrite: part of a Third-Party Modified Version of the Fraunhofer FDK AAC
//! Codec Library for Android. Modifications and Rust implementation copyright
//! © 2025–2026 Jeroen Steenvoorde. Modification notice date: 2026-11-16.
//! Package: ferrite-aac (package license FDK-AAC); see rust/NOTICE for the full license text.
//! FPE float threshold chain — M4.1 threshold initialization, M4.2
//! advance-stage composite orchestration mirror, M4.3 clip cap, M4.4
//! threshold spreading, M4.5 spread energy, M5 PCM floor and M6 pre-echo
//! control implemented. M4.4 swapped the threshold-spreading kernel; M4.5
//! swapped the spread-energy call site; M5 swapped the PCM-floor call site;
//! M6 swapped the pre-echo control call site — the last Q31 value delegation
//! in the mirror.
//!
//! **Default-engine status (OD-12, 2 December 2026):** FPE is the production
//! default; Q31 remains fully functional, byte-identical, and the selectable
//! numerical reference. Milestone paragraphs below that describe Q31 as "the
//! production default" record the pre-OD-12 state at that milestone.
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
//! not yet been migrated still delegate to the unchanged Q31 kernels.
//! M4 plan §3.2/§6; M4.3 swapped the clip call site, M4.4 swapped the
//! threshold-spreading call site, M4.5 swapped the spread-energy call site,
//! M5 swapped the PCM-floor call site and M6 the pre-echo control call
//! site, one call site each — no Q31 value stage remains delegated in the
//! mirror.
//!
//! **M4.3 (FPE-4.1b):** [`clip_cap_f`] is the FPE-native clip cap
//! (`docs/fpe/05` §6.3) and the mirror's clip stage uses it: the stored
//! threshold is read once as its exact Q31 fraction (`05` §1.3) and
//! capped in f64, `T'_f = min(T_f, C_cap)`; since the seam cleanup the cap
//! performs **no** boundary round of its own — the lane is quantized once
//! at the end of the chain. The Q31 `clip_cap` delegation is removed from
//! the FPE path (the Q31 kernel itself is unchanged and remains the
//! selectable numerical reference). A capped band can differ from the Q31
//! arithmetic-shift floor by one stored LSB (round-to-nearest at the single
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
//! selectable numerical reference, as do the Q31 composite and
//! `sfb.rs`). An
//! envelope term that is not an exact integer can sit one stored LSB
//! above the Q31 arithmetic-shift chain (round-to-nearest at the
//! boundary, no in-kernel rounding) — the documented and characterized
//! M4.5 numerical difference, bounded by the retained derived spread
//! envelope and to be dispositioned with the M4.7 chain terms.
//!
//! **M5 (FPE-5.1, PCM floor):** the mirror's PCM-floor stage no longer
//! delegates to the Q31 `apply_pcm_floor`: it runs on the continuous f64
//! window lane (`05` §1.3), the `energyShift` accumulator keeps its exact
//! integer semantics inside the float kernel [`apply_pcm_floor_f`] (start
//! `2·m`, `+= PCM_QUANT_THR_SCALE` per window, the `min(31, …)` caps and
//! sign branches of `05` §6.4), and the floor value is computed in f64
//! from the **tabulated** [`SfbConfig::pcm_quant`] fractions with exact
//! power-of-two scaling (`2f64.powi`, as in [`clip_cap_f`]):
//! `T_f[b] = max(T_f[b]/16.0, pcm_f[b]·2^(∓es))`, with no boundary round of
//! its own. The fraction `/16.0` keeps the
//! sub-LSB bits the C `>> THR_SHIFTBITS` truncates, so a band whose stored
//! threshold is `≥ 8 (mod 16)` reads `round(st/16) = (st>>4) + 1` — one
//! stored LSB above the Q31 `>> 4`; the floor term's round-to-nearest at
//! the boundary can add another +1 against the Q31 arithmetic-shift floor
//! — the documented and characterized M5 numerical difference, bounded by
//! the retained `q31_tol` gate. The Q31 kernel itself is unchanged and
//! remains the selectable numerical reference, as do the Q31 composite
//! and `sfb.rs`.
//!
//! **M6 (FPE-6.1/6.2/6.3, pre-echo float temporal masking):** the mirror's
//! pre-echo stage no longer delegates the value lane to the Q31
//! `thresholds::PreEchoState::control`: [`FpePreEchoState::control`] runs
//! the `docs/fpe/05` §6.5 float law on the continuous f64 lane — exact
//! `2f64.powi` scale alignment, memorize **pre-clamp** (the f64 value
//! itself), both m_nm1 branches (including the
//! `T_f·2^(−(scaling+1)) > cap_f` shift branch), the `MIN_REMAINING_F`
//! floor — with no boundary round of its own. **Seam cleanup (C2):**
//! [`FpePreEchoState`] is the **persistent** per-channel holder
//! (`FpeChannel.preecho`), advanced in place by the mirror; there is no Q31
//! `PreEchoState` shadow state, no per-call `Vec` rebuild and no lane clone.
//! The memorized pre-clamp history is the stored `05` §7 image of the lane
//! value ([`stored_image_f`]) — the M6-accepted law — so the cap term stays
//! inside the derived `q31_tol` envelope. The nm1 / m_nm1 / calc_pre_echo
//! readout is taken from the holder by
//! [`super::output::assemble_channel`], where `nm1[b]` is that same image.
//! The STOP-before/START-after
//! discipline, `set_enabled(true)`, the LFE skip and the window iteration
//! order are unchanged. **Documented numerical difference (M5
//! falsification lesson applied): no bit-exactness is claimed anywhere
//! round-to-nearest meets truncation** — the float cap/floor terms are
//! correctly rounded where the Q31 `shift_int`/`fmult_sgl` truncate, so the
//! stored image can sit +1 stored LSB above the Q31 image at the §7
//! boundary, and the truncated-vs-exact `scaling+1` comparison can flip a
//! branch by one truncated LSB. The realized magnitudes of these movements
//! are what the differential corpus audit reports; they are characterized by
//! the M6 suite, not hidden.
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
//! - **M6 (FPE-6.1/6.2/6.3):** float pre-echo temporal masking
//!   (`docs/fpe/05` §6.5) — implemented as the persistent
//!   [`FpePreEchoState`] holder advanced by [`FpePreEchoState::control`]; the
//!   last Q31 value delegation in the mirror is removed.
//!
//! Upstream: `psy_main.cpp:702-703/926-939/955-971/1009-1017`,
//! `spreading.cpp:105-125`. Q31 mirrors (read-only):
//! `thresholds.rs:130/137/149/167`, `psy.rs:1256-1292`.

use super::constants::{C_RATIO_F, MAXVAL_F, MAX_INCREASE_F, MIN_REMAINING_F};
use super::output::fraction_to_stored;
use crate::aac_enc::block_switch::WindowSequence;
use crate::aac_enc::sfb::SfbConfig;
#[cfg(test)]
use crate::aac_enc::thresholds::PreEchoState;
use crate::aac_enc::thresholds::{PCM_QUANT_THR_SCALE, THR_SHIFTBITS};

/// The `prev_scale` a holder carries before any frame has run
/// (`thresholds.rs:199`, `PCM_QUANT_THR_SCALE >> 1`). At that point
/// `prev_f`/`prev` hold the **absolute** `pcm_quant` table, not an
/// exponent-relative image, so it is the one lane that must not be lifted by
/// an exponent offset (see `output::FpeChannelOutput::to_stored_at_offset`).
#[allow(dead_code)]
pub(super) const PRE_ECHO_SEED_SCALE: i32 = PCM_QUANT_THR_SCALE >> 1;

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

/// Tonality-modulated threshold init (P3.1, ADR-0006 §2.3).
///
/// `init_threshold_f` applies the flat `C_RATIO_F` masking ratio; this variant
/// multiplies that base by [`TonalityParams::gain`] so tonal bands get a
/// tighter threshold and noise-like bands a looser one.
///
/// **Bit-identical when disabled.** With `params.enabled()` false this returns
/// `init_threshold_f(energy_f)` unchanged, and the caller skips the tonality
/// measurement entirely, so the default path performs exactly the arithmetic it
/// did before Phase 3 (no extra multiply, no extra load).
///
/// Upstream: no counterpart — FDK's tonality is PNS-gated (`tonality.cpp:129`,
/// `docs/fpe/03` §4.2). The base law remains `psy_main.cpp:702-703`.
pub(super) fn init_threshold_tonal_f(
    energy_f: f64,
    params: &super::tonality::TonalityParams,
    tau: f64,
) -> f64 {
    let base = init_threshold_f(energy_f);
    if !params.enabled() {
        return base;
    }
    base * params.gain(tau)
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
/// kernel, the Q31 composite and `sfb.rs` remain the selectable numerical
/// reference).
///
/// **Fraction domain:** the kernel operates directly on the window's
/// continuous f64 threshold lane (Q31 fractions, `05` §1.3) — no stored
/// image is read back and no boundary conversion happens here; the mirror
/// quantizes the whole window lane once, after every stage, at the single
/// `05` §7 boundary. **Floor law:** the accumulating per-channel
/// `energy_shift` is owned by the mirror exactly as in the Q31 composite
/// (start `2·m`) and keeps its exact integer semantics inside this float
/// kernel — the same `+= PCM_QUANT_THR_SCALE` per window, the same
/// `min(31, …)` caps at the same points and the same sign branches
/// (`05` §6.4) — while the floor **value** is computed in f64 from the
/// tabulated fraction accessor [`SfbConfig::pcm_quant`] (never recomputed
/// in float):
///
/// ```text
/// es += PCM_QUANT_THR_SCALE
/// if es >= 0 { es = min(31, es); floor_f = pcm_f[b]·2^(−es) }
/// else       { es = min(31, −es); floor_f = pcm_f[b]·2^(+es) }
/// T_f[b] = max(T_f[b]/16.0, floor_f)
/// ```
///
/// The `2f64.powi` scaling is bit-exact for every reachable integer
/// shift, as in [`clip_cap_f`]. The fraction `/16.0` keeps the sub-LSB
/// bits the C `>> THR_SHIFTBITS` truncates: where the threshold's value
/// mod 16 is ≥ 8, `round(T_f/16) = (st>>4) + 1` — the documented ≤ +1
/// stored-LSB difference at the single `05` §7 boundary (e.g. 52010 →
/// 3250.625 → FPE 3251 vs Q31 3250); the floor term's round-to-nearest
/// can add another +1 against the Q31 arithmetic-shift floor.
/// **Full-window iteration preserved:** the kernel runs over the whole `thr`
/// slice (inactive tail included), zipped against the pcm table exactly
/// as the Q31 kernel does — the inactive tail stays floor-driven exactly
/// as in Q31.
///
/// **P3.2 absolute threshold of hearing (ADR-0006 §3.4):** `ath_f` raises the
/// same floor with the per-band ISO 226 curve image, one term per active band
/// (empty when the model is off, which reproduces the pre-Phase-3 law exactly):
///
/// ```text
/// T_f[b] = max(T_f[b]/16.0, floor_f[b], ath_f[b])
/// ```
///
/// The ATH term is applied **unscaled** — deliberately not multiplied by the
/// `2^(∓es)` factor the `pcm_f` term inherits. That factor exists because
/// `pcm_quant` models quantizer noise in the stored domain; the ATH is a
/// property of the ear and must not inherit block-exponent bookkeeping
/// (decision A-2). The kernel zips `ath_f` positionally, so an empty slice is
/// the identity and a shorter one floors fewer bands; the orchestration sizes
/// it to `active` and passes exactly that prefix.
///
/// Upstream: `psy_main.cpp:955-971`. Q31 mirror (read-only):
/// [`crate::aac_enc::thresholds::apply_pcm_floor`].
pub(super) fn apply_pcm_floor_f(
    thr: &mut [f64],
    pcm_f: &[f64],
    ath_f: &[f64],
    energy_shift: &mut i32,
) {
    // Note (Phase A.2): this kernel zips `thr` against `pcm_f` and processes
    // min(len) bands, exactly as the Q31 `apply_pcm_floor` does. There is no
    // length invariant to assert here — a shorter pcm table (or a longer thr
    // lane) simply floors fewer bands in both engines identically, so no
    // divergence is introduced. The production call site in
    // `advance_thresholds` passes `thr[w]` (length `active`) against
    // `conf.pcm_quant()` (length `sfb_count`), with `active <= sfb_count`
    // by construction (`active` comes from `conf.sfb_active()`).
    *energy_shift += PCM_QUANT_THR_SCALE;
    let floor_scale = if *energy_shift >= 0 {
        *energy_shift = (*energy_shift).min(31);
        2f64.powi(-*energy_shift)
    } else {
        *energy_shift = (-*energy_shift).min(31);
        2f64.powi(*energy_shift)
    };
    // Characterization-only band accounting (report-only probe, `cfg(test)`;
    // production takes neither the binding nor the local). The group key is the
    // window's band count, which identifies the long/short layout of the
    // calling configuration without threading a flag through the kernel.
    #[cfg(test)]
    let probe_bands = thr.len();
    #[cfg(test)]
    let mut probe_saw_ath = false;
    for (i, (t, &p)) in thr.iter_mut().zip(pcm_f.iter()).enumerate() {
        // `ath_f` is empty when the model is off; `unwrap_or(0.0)` keeps that
        // the identity rather than a branch on the whole loop.
        let a = ath_f.get(i).copied().unwrap_or(0.0);
        #[cfg(test)]
        {
            if a > 0.0 {
                probe_saw_ath = true;
                let own = (*t / 16.0).max(p * floor_scale);
                ath_probe::record_band(probe_bands, i, own, a);
                ath_probe::record_floor_call(i, a > own);
            }
        }
        *t = (*t / 16.0).max(p * floor_scale).max(a);
    }
    #[cfg(test)]
    if probe_saw_ath {
        ath_probe::record_window(probe_bands);
    }
}

/// **Characterization-only probe (P3.2 ATH matrix, report-only, never a
/// gate).**
///
/// The ATH matrix needs "how many bands did the model floor, on which bands,
/// and by how much" per encode. Reproducing the frontend outside the encoder
/// would measure a re-implementation, not the shipped chain, so the accounting
/// is taken at the one site that actually applies the term
/// ([`apply_pcm_floor_f`]) and is compiled only under `cfg(test)`.
///
/// Thread-local for the same reason as [`test_hooks`]: the test binary drives
/// tests on parallel threads, and only the thread that called [`start`] may
/// accumulate. Production never reaches this module.
#[cfg(test)]
pub(crate) mod ath_probe {
    use std::cell::RefCell;

    /// Band-index bound for the per-band accumulators (`MAX_SFB_BANDS` is 51;
    /// the short layouts are smaller, so 64 leaves headroom and costs nothing).
    pub(crate) const MAX_BANDS: usize = 64;
    /// Distinct band counts a single encode can present: long plus short
    /// layouts, with room for a left/right mismatch in a long/short pair.
    const MAX_GROUPS: usize = 4;

    /// Accumulated ATH evidence for one window layout (one band count).
    #[derive(Clone, Copy)]
    pub(crate) struct Group {
        /// Band count of the accumulating windows (`thr.len()` in the kernel).
        pub(crate) active: usize,
        /// Windows observed with at least one non-zero ATH term.
        pub(crate) windows: u64,
        /// Bands in which the ATH term was the binding term of the floor.
        pub(crate) binds: u64,
        /// Largest threshold raise (dB) the model induced on this layout.
        pub(crate) raise_max_db: f64,
        /// Binding count per band index.
        pub(crate) band_binds: [u64; MAX_BANDS],
        /// Summed threshold raise (dB) per band index, over binding bands only.
        pub(crate) band_raise_db_sum: [f64; MAX_BANDS],
    }

    const EMPTY_GROUP: Group = Group {
        active: 0,
        windows: 0,
        binds: 0,
        raise_max_db: 0.0,
        band_binds: [0; MAX_BANDS],
        band_raise_db_sum: [0.0; MAX_BANDS],
    };

    #[derive(Clone, Copy)]
    struct Data {
        active: bool,
        groups: [Group; MAX_GROUPS],
    }

    const EMPTY: Data = Data {
        active: false,
        groups: [EMPTY_GROUP; MAX_GROUPS],
    };

    std::thread_local! {
        static PROBE: RefCell<Data> = const { RefCell::new(EMPTY) };
    }

    /// Start (and reset) accumulation on this thread.
    pub(crate) fn start() {
        PROBE.with(|p| {
            *p.borrow_mut() = Data {
                active: true,
                ..EMPTY
            }
        });
    }

    /// Stop accumulation and return the layouts observed since [`start`].
    pub(crate) fn stop() -> Vec<Group> {
        PROBE.with(|p| {
            let mut d = p.borrow_mut();
            let out: Vec<Group> = d.groups.iter().copied().filter(|g| g.active > 0).collect();
            *d = EMPTY;
            out
        })
    }

    fn group_for(d: &mut Data, active: usize) -> &mut Group {
        if let Some(i) = d.groups.iter().position(|g| g.active == active) {
            return &mut d.groups[i];
        }
        let i = d
            .groups
            .iter()
            .position(|g| g.active == 0)
            .expect("ath probe: layout capacity");
        d.groups[i].active = active;
        &mut d.groups[i]
    }

    /// One band with a non-zero ATH term. `own` is the post-`/16` band
    /// threshold the kernel would keep without the model
    /// (`max(T_f/16, pcm_f·2^(−es))`), so `ath > own` is exactly "the ATH
    /// is the binding floor" and `10·log10(ath/own)` is the raise in dB.
    pub(crate) fn record_band(active: usize, band: usize, own: f64, ath: f64) {
        if band >= MAX_BANDS {
            return;
        }
        PROBE.with(|p| {
            let mut d = p.borrow_mut();
            if !d.active {
                return;
            }
            let binding = ath > own;
            // A band whose own threshold is exactly zero has an unbounded
            // raise; record a sentinel instead of an infinity so the summary
            // stays finite and the case is visible.
            let gain = if !binding {
                0.0
            } else if own > 0.0 {
                10.0 * (ath / own).log10()
            } else {
                999.0
            };
            let g = group_for(&mut d, active);
            if binding {
                g.binds += 1;
                g.band_binds[band] += 1;
                g.band_raise_db_sum[band] += gain;
            }
            if gain > g.raise_max_db {
                g.raise_max_db = gain;
            }
        });
    }

    /// One window that carried at least one non-zero ATH term.
    pub(crate) fn record_window(active: usize) {
        PROBE.with(|p| {
            let mut d = p.borrow_mut();
            if !d.active {
                return;
            }
            group_for(&mut d, active).windows += 1;
        });
    }

    /// Per-band binding tally for the **frame currently being analysed**:
    /// `binds(band)` counts the visits on which the ATH was the binding floor,
    /// `calls(band)` counts every visit. Consumed once per stereo M/S decision
    /// ([`take_floor`]), so it always describes exactly the frame that decision
    /// sees.
    #[derive(Clone, Default)]
    pub(crate) struct Floor {
        binds: Vec<u16>,
        calls: Vec<u16>,
    }

    impl Floor {
        /// Visits to `band` (`0` when the band never reached the floor kernel).
        pub(crate) fn calls(&self, band: usize) -> u16 {
            self.calls.get(band).copied().unwrap_or(0)
        }

        /// Visits to `band` on which the ATH was the binding floor.
        pub(crate) fn binds(&self, band: usize) -> u16 {
            self.binds.get(band).copied().unwrap_or(0)
        }
    }

    std::thread_local! {
        static FRAME_FLOOR: RefCell<Floor> = const {
            RefCell::new(Floor {
                binds: Vec::new(),
                calls: Vec::new(),
            })
        };
    }

    /// One visit to band `band` of the floor kernel with a non-zero ATH term.
    pub(crate) fn record_floor_call(band: usize, bound: bool) {
        FRAME_FLOOR.with(|f| {
            let mut f = f.borrow_mut();
            if f.calls.len() <= band {
                f.calls.resize(band + 1, 0);
                f.binds.resize(band + 1, 0);
            }
            f.calls[band] = f.calls[band].saturating_add(1);
            if bound {
                f.binds[band] = f.binds[band].saturating_add(1);
            }
        });
    }

    /// Take the frame's binding tally and reset it.
    pub(crate) fn take_floor() -> Floor {
        FRAME_FLOOR.with(|f| std::mem::take(&mut *f.borrow_mut()))
    }
}

/// Stored-image form of a lane fraction: `round(v_f·2^31)/2^31`
/// (`05` §7 round-to-nearest). The pre-echo history is kept in this form so
/// every memorized value is exactly representable in the stored lane: the
/// scale-aligned cap term derived from it then stays inside the derived
/// `q31_tol` envelope instead of amplifying a sub-LSB difference by
/// `2^(scaling+1)` across the m_nm1 shift branch.
fn stored_image_f(v_f: f64) -> f64 {
    fraction_to_stored(v_f) as f64 / 2_147_483_648.0
}

/// Float pre-echo state (M6, FPE-6.1/6.2/6.3; `docs/fpe/05` §6.5) — the
/// fraction image of the Q31 [`PreEchoState`], mirroring its public surface
/// (`new` / `control` / `reset_for_transition` / `set_enabled` /
/// `prev_scale` / `is_enabled`, with [`prev_f`](Self::prev_f) as the float
/// analog of `prev`). Since the seam cleanup it is the **persistent**
/// per-channel holder ([`super::FpeChannel::preecho`]): the mirror advances
/// it directly on the continuous f64 window lane, with no Q31 shadow state
/// and no per-call conversion.
///
/// `prev_f` holds the memorized thresholds as Q31 fractions at `prev_scale`
/// (the nm1 history); `prev_scale` is m_nm1; `enabled` is calc_pre_echo.
/// **Init** mirrors `PreEchoState::new` (`thresholds.rs:194-202`): `prev_f` =
/// the long PCM floors as fractions — the tabulated
/// [`SfbConfig::pcm_quant`] long table (already `/2^31`), sized 51 per C
/// `MAX_SFB` — `prev_scale = 8` (`PCM_QUANT_THR_SCALE >> 1`), `enabled =
/// true`.
///
/// Upstream: `pre_echo_control.cpp:106-176`. Q31 mirror (read-only):
/// [`crate::aac_enc::thresholds::PreEchoState`].
pub(super) struct FpePreEchoState {
    prev_f: Vec<f64>,
    prev_scale: i32,
    enabled: bool,
}

impl FpePreEchoState {
    /// `InitPreEchoControl` float image (`pre_echo_control.cpp:106-115`):
    /// previous scale 8, previous thresholds = the long PCM floor
    /// fractions, control enabled. `pcm_f_long` is the tabulated
    /// [`SfbConfig::pcm_quant`] long table (fraction, already `/2^31`).
    pub(super) fn new(pcm_f_long: &[f64]) -> Self {
        // Invariant (Phase A.2): the pcm floor table must fit in the fixed
        // 51-element (MAX_SFB) history; Q31 uses the same bound.
        debug_assert!(
            pcm_f_long.len() <= 51,
            "FPE M6: pcm_f_long length {} exceeds MAX_SFB 51",
            pcm_f_long.len()
        );
        let mut prev_f = vec![0f64; 51];
        prev_f[..pcm_f_long.len()].copy_from_slice(pcm_f_long);
        Self {
            prev_f,
            prev_scale: PCM_QUANT_THR_SCALE >> 1,
            enabled: true,
        }
    }

    /// Init from the stored long PCM floor table (`PreEchoState::new`'s
    /// input) as its **exact** fraction image (`05` §1.3: every `i32` is
    /// exact in f64 and the `/2^31` exponent shift rounds nowhere).
    /// `sfb.rs` derives the tabulated [`SfbConfig::pcm_quant`] table as
    /// exactly this image (`pcm_quant[b] = pcm_quant_q31[b]/2^31`), so this
    /// initializes the same state as [`Self::new`] with that table; the
    /// stored form is kept because the production constructor
    /// ([`super::FpeChannel::new`]) is called with the Q31 table from
    /// outside this module tree.
    pub(super) fn new_from_stored_pcm(pcm_q31_long: &[i32]) -> Self {
        debug_assert!(
            pcm_q31_long.len() <= 51,
            "FPE M6: pcm_q31_long length {} exceeds MAX_SFB 51",
            pcm_q31_long.len()
        );
        let mut buf = [0f64; 51];
        let n = pcm_q31_long.len();
        for (dst, &v) in buf[..n].iter_mut().zip(pcm_q31_long.iter()) {
            *dst = v as f64 / 2_147_483_648.0;
        }
        Self::new(&buf[..n])
    }

    /// Test-only: exact float image of a Q31 [`PreEchoState`] holder (`05`
    /// §1.3: every `i32` is exact in f64 and the `/2^31` exponent shift
    /// rounds nowhere). Production no longer holds Q31 pre-echo shadow
    /// state, so this constructor exists only for the M6 comparative suite.
    #[cfg(test)]
    pub(super) fn from_stored(preecho: &PreEchoState) -> Self {
        // Invariant (M6 lockstep sync, see the plan Phase A.1): every value
        // memorized into `prev_f` must be the exact fraction image of a stored
        // i32, so the Q31 holder and the float holder round-trip losslessly.
        // `from_stored` is the only entry point that converts stored -> float,
        // so verify the round trip here in debug builds.
        for &v in preecho.prev() {
            let f = v as f64 / 2_147_483_648.0;
            debug_assert!(
                (f * 2_147_483_648.0 - v as f64).abs() < 0.5,
                "FPE M6 lockstep: stored value {v} does not round-trip through \
                 the fraction image ({f})"
            );
        }
        Self {
            prev_f: preecho
                .prev()
                .iter()
                .map(|&v| v as f64 / 2_147_483_648.0)
                .collect(),
            prev_scale: preecho.prev_scale(),
            enabled: preecho.is_enabled(),
        }
    }

    /// STOP-before / START-after reset float image
    /// (`thresholds.rs:207-213`; `05` §6.5): previous thresholds to
    /// [`MAXVAL_F`], scale to 0, control disabled so the next frame only
    /// memorizes.
    pub(super) fn reset_for_transition(&mut self, active: usize) {
        for v in self.prev_f.iter_mut().take(active) {
            *v = MAXVAL_F;
        }
        self.prev_scale = 0;
        self.enabled = false;
    }

    /// `PreEchoControl` float image (`pre_echo_control.cpp:117-176`;
    /// `05` §6.5:312-325) — memorize/clamp/floor order preserved exactly.
    ///
    /// The kernel operates directly on the window's continuous f64
    /// threshold lane (Q31 fractions, `05` §1.3) and writes the clamped
    /// float value straight back — the lane itself carries no boundary
    /// round. **Memorization is pre-clamp** and stores the stored `05` §7
    /// image of that value ([`stored_image_f`]), so the history is always
    /// exactly representable in the stored lane: a cap term derived from it
    /// then compares against the Q31 cap at the same precision the M6
    /// acceptance characterized. Keeping the raw continuous fraction here
    /// instead makes the cap term differ from the Q31 cap by a sub-LSB
    /// amount that the m_nm1 shift branch multiplies by `2^(scaling+1)`,
    /// which breaches the derived `q31_tol` envelope on real corpus frames
    /// (recorded 2026-12-06: up to 518 stored LSB, 38 corpus bands) without
    /// any gain in psychoacoustic fidelity — so the representable history
    /// is the disposition. The whole `thr` slice is iterated, zipped against
    /// `prev_f` exactly as the Q31 kernel zips `prev` against `thr`. The
    /// `2f64.powi` scale alignments are bit-exact (as in [`clip_cap_f`] /
    /// [`apply_pcm_floor_f`]); where round-to-nearest meets the Q31
    /// truncating `shift_int`/`fmult_sgl`, the stored image can sit +1
    /// stored LSB above the Q31 image — the documented M6 numerical
    /// difference (no bit-exactness is claimed there).
    pub(super) fn control(&mut self, thr: &mut [f64], mdct_scale: i32) {
        // Note (Phase A.1): this kernel zips `prev_f` against `thr` and
        // processes min(len) bands, exactly as the Q31 `PreEchoState::control`
        // does. There is no length invariant to assert — callers (including
        // tests) may pass thr slices larger than the 51-element history; the
        // excess bands are simply not memorized in either engine.
        if !self.enabled {
            // Memorize only (Q31 disabled path): prev_f = §7 image of T_f.
            for (p, &t) in self.prev_f.iter_mut().zip(thr.iter()) {
                *p = stored_image_f(t);
            }
            self.prev_scale = mdct_scale;
            return;
        }
        if mdct_scale > self.prev_scale {
            let scaling = 2 * (mdct_scale - self.prev_scale);
            let cap_scale = 2f64.powi(-scaling);
            for (p, c) in self.prev_f.iter_mut().zip(thr.iter_mut()) {
                let t_f = *c;
                // cap_f = MAX_INCREASE(2)·prev_f·2^(−scaling) — exact pow2.
                let cap_f = MAX_INCREASE_F * *p * cap_scale;
                let floor_f = t_f * MIN_REMAINING_F;
                *p = stored_image_f(t_f); // memorize PRE-clamp
                *c = t_f.min(cap_f).max(floor_f);
            }
        } else {
            let scaling = 2 * (self.prev_scale - mdct_scale);
            let down = 2f64.powi(-(scaling + 1));
            let up = 2f64.powi(scaling + 1);
            for (p, c) in self.prev_f.iter_mut().zip(thr.iter_mut()) {
                let t_f = *c;
                let cap_f = (MAX_INCREASE_F / 2.0) * *p; // (MAX_INCREASE>>1) = 1
                let floor_f = t_f * MIN_REMAINING_F;
                *p = stored_image_f(t_f); // memorize
                let mut out = t_f;
                // m_nm1 shift branch — an exact f64 comparison where the Q31
                // kernel compares the arithmetic-shift-truncated value.
                if t_f * down > cap_f {
                    out = cap_f * up;
                }
                *c = out.max(floor_f);
            }
        }
        self.prev_scale = mdct_scale;
    }

    /// Set the enabled flag (mirrors `calcPreEcho = 1` after each call).
    pub(super) fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    /// Memorized thresholds as fractions (float analog of Q31 `prev()`).
    pub(super) fn prev_f(&self) -> &[f64] {
        &self.prev_f
    }

    /// Memorized thresholds as their stored `05` §7 image — the nm1
    /// readout lane (test inspection only).
    #[cfg(test)]
    pub(super) fn prev_stored(&self) -> Vec<i32> {
        self.prev_f
            .iter()
            .map(|&v| fraction_to_stored(v))
            .collect()
    }

    /// Previous scale (m_nm1).
    pub(super) fn prev_scale(&self) -> i32 {
        self.prev_scale
    }

    /// Whether control is enabled (calc_pre_echo).
    pub(super) fn is_enabled(&self) -> bool {
        self.enabled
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
/// ([`clip_cap_f`]). **M4.4 owns the threshold-spreading stage**
/// ([`spreading_max_f`]). **M4.5 owns the spread-energy stage** (the same
/// float kernel on the band-energy lane, with the tabulated
/// `mask_factors_spr()` factors, its own single `05` §7 boundary write).
/// **M5 owns the PCM-floor stage** ([`apply_pcm_floor_f`]: the float floor
/// law on the tabulated `pcm_quant()` fractions and the exact integer
/// `energyShift` accumulation, which lives here exactly as in the Q31
/// composite). **P3.2 owns the absolute-threshold term** layered onto that
/// floor (the per-band ISO 226 `ath_f` image is computed once per element by
/// the orchestration and passed in; empty when the model is off). **M6 owns the pre-echo stage**
/// ([`FpePreEchoState::control`], `05` §6.5) on the persistent float state
/// that [`super::FpeChannel::preecho`] holds.
///
/// **Single boundary quantization (seam cleanup):** the threshold lane is
/// read out of its stored `i32` form once per window (`05` §1.3, exact
/// fraction image) and stays in the continuous f64 domain through clip →
/// threshold spreading → PCM floor → pre-echo; the stored lane is written
/// back with exactly **one** [`super::output::fraction_to_stored`] per band
/// at the end of the chain. Intermediate stages introduce no rounding of
/// their own. The spread-energy lane keeps its own single boundary write
/// (it is a different stored lane).
///
/// Upstream: `psy_main.cpp:922-1019`. Q31 mirror (read-only):
/// [`crate::aac_enc::psy::advance_thresholds`].
#[allow(clippy::too_many_arguments)]
pub(super) fn advance_thresholds_f(
    preecho: &mut FpePreEchoState,
    thr: &mut [Vec<i32>],
    thr_f: &mut [Vec<f64>],
    spread: &mut [Vec<i32>],
    spread_f: &mut [Vec<f64>],
    energies: &[Vec<i32>],
    ath_f: &[f64],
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
    let mut buf = [0f64; 64];
    for w in 0..thr.len() {
        // Single §1.3 readout of the stored threshold lane (exact fraction
        // image): from here on the window is one continuous f64 lane.
        let n = thr[w].len();
        for (b, &t) in thr[w].iter().enumerate() {
            buf[b] = t as f64 / 2_147_483_648.0;
        }
        // M4.3 clip stage (FPE-4.1b, `05` §6.3): f64 cap on the continuous
        // lane, no boundary round.
        for t_f in buf[..active].iter_mut() {
            *t_f = t_f.min(cap_f);
        }
        // M4.4 threshold-spreading stage (FPE-4.2a, `05` §6.4): f64 two-pass
        // envelope with tabulated factors, no boundary round.
        #[cfg(test)]
        test_hooks::record_spreading_f_call();
        spreading_max_f(active, mask_lo, mask_hi, &mut buf[..active]);
        // M5 PCM-floor stage (FPE-5.1, `05` §6.4): the float floor law on the
        // tabulated `pcm_quant()` fractions with the exact integer
        // `energyShift` semantics (owned above exactly as in the Q31
        // composite), no boundary round. The fraction /16.0 keeps the
        // sub-LSB bits the C >>THR_SHIFTBITS truncates, so a band with value
        // mod 16 ≥ 8 can sit one stored LSB above the Q31 `>> 4` — the
        // documented M5 rounding difference. P3.2 raises the same floor with
        // the per-band ISO 226 image (`ath_f`, empty when the model is off).
        #[cfg(test)]
        test_hooks::record_pcm_floor_f_call();
        apply_pcm_floor_f(&mut buf[..n], conf.pcm_quant(), ath_f, &mut energy_shift);
        if !is_lfe {
            if seq == WindowSequence::Stop {
                preecho.reset_for_transition(active);
            }
            // M6 pre-echo stage (FPE-6.1/6.2, `05` §6.5): the persistent
            // float state runs the §6.5 law on the continuous lane and
            // memorizes pre-clamp f64 values; no boundary round.
            // STOP-before/START-after, `set_enabled(true)`, the LFE skip and
            // the window iteration order are unchanged.
            #[cfg(test)]
            test_hooks::record_pre_echo_f_call();
            preecho.control(&mut buf[..n], mdct_scale);
            preecho.set_enabled(true);
            if seq == WindowSequence::Start {
                preecho.reset_for_transition(active);
            }
        }
        // Float lane readout (Phase 2, P2.1): the continuous pre-boundary
        // threshold in the fraction domain, i.e. exactly the value the §7
        // conversion below scales by `2^31` and rounds. Downstream consumes
        // this instead of the rounded int once it is migrated.
        for (o, &v) in thr_f[w].iter_mut().zip(buf[..n].iter()) {
            *o = v;
        }
        // Single §7 boundary write of the whole threshold lane: one
        // `fraction_to_stored` per band per window.
        for (t, &v) in thr[w].iter_mut().zip(buf[..n].iter()) {
            *t = fraction_to_stored(v);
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
        // Float lane readout (Phase 2, P2.1): the continuous pre-boundary
        // spread energy in the fraction domain.
        for (b, o) in spread_f[w][..active].iter_mut().enumerate() {
            *o = spr_buf[b];
        }
    }
}

/// P2.1 compatibility wrapper: the stored-only form of
/// [`advance_thresholds_f`] (the float readouts are discarded). Test-only, so
/// the threshold-chain suites keep exercising the same entry point; the
/// orchestration calls [`advance_thresholds_f`] directly.
#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub(super) fn advance_thresholds(
    preecho: &mut FpePreEchoState,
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
    let mut thr_f: Vec<Vec<f64>> = thr.iter().map(|w| vec![0.0f64; w.len()]).collect();
    let mut spread_f: Vec<Vec<f64>> = spread.iter().map(|w| vec![0.0f64; w.len()]).collect();
    advance_thresholds_f(
        preecho,
        thr,
        &mut thr_f,
        spread,
        &mut spread_f,
        energies,
        &[],
        conf,
        active,
        mdct_scale,
        short_window,
        seq,
        is_lfe,
    );
}

/// Test-only dispatch evidence (M4.2 advance mirror, M4.3 clip kernel,
/// M4.4 spreading kernel, M4.5 spread-energy lane, M5 PCM-floor lane, M6
/// pre-echo lane; production never reads this).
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

        /// Number of times the mirror's **pre-echo call site** (M6 lane)
        /// entered [`super::FpePreEchoState::control`] on this thread (once
        /// per window, non-LFE windows only). Same thread-local discipline as
        /// `ADVANCE_MIRROR_CALLS`; production never reads this.
        static PRE_ECHO_F_CALLS: Cell<u64> = const { Cell::new(0) };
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

    pub(crate) fn record_pre_echo_f_call() {
        PRE_ECHO_F_CALLS.set(PRE_ECHO_F_CALLS.get() + 1);
    }

    /// Take (and reset) the per-thread pre-echo-lane call count.
    pub(crate) fn take_pre_echo_f_calls() -> u64 {
        PRE_ECHO_F_CALLS.take()
    }
}
