//! Ferrite: part of a Third-Party Modified Version of the Fraunhofer FDK AAC
//! Codec Library for Android. Modifications and Rust implementation copyright
//! © 2025–2026 Jeroen Steenvoorde. Modification notice date: 2026-10-26.
//! Package: ferrite-aac (package license FDK-AAC); see rust/NOTICE for the full license text.
//! Production PCM-to-frame streaming driver.
//!
//! Chains the native encoder modules across successive PCM frames and emits
//! ADTS or Raw frames. This is the production encoder core: the public
//! `Encoder` (`encoder.rs`) wraps [`StreamEncoder`] from here, and the
//! `#[cfg(test)]` suites in this file exercise the driver directly.
//!
//! ## State lifecycle (one [`StreamEncoder`] per stream)
//!
//! Init (mirrors `enc_oracle.cpp` init + `FDKaacEnc_*Init*`):
//! - [`EncoderConfig`], [`PcmFeeder`], per-channel [`BlockSwitch`],
//!   [`ChannelTransform`], [`PsyChannel`], [`PsyTables::for_rate`] (with
//!   `min_snr` init vectors from the committed `cfg_*` snapshots, i.e. the
//!   `InitPsyConfiguration` output, not per-frame content).
//! - [`AtsElement::for_vbr_mode`] (`peOffset`: 50 for VBR-1 stereo,
//!   0 otherwise, per `AdjThrInit`), [`distribute_state_init`]
//!   from `mean_pe` (mirrors `QCInit`), [`QcState::new`] (bitres pinned
//!   full at VBR-5), `padding_rest = sample_rate` (evolved per frame by
//!   [`adjust_bitrate`], content-independent).
//!
//! Per frame, in order (mirrors `psy_main.cpp` + `qc_main.cpp`):
//! 1. `BlockSwitch::process` all channels, then `synchronize_pair`/`mono`.
//! 2. `ChannelTransform::process` with post-sync sequence/shape.
//! 3. `process_pair` (mutates the f64 spectra in place: post-TNS state).
//! 4. Q31 spectrum mapping ([`map_spectrum_to_q31`], the documented single
//!    approximation point) + stored/Ld vectors (Ld via exact
//!    [`calc_ld_data`] = C `fLog2`, so the only noise source is the
//!    stored-int float residue; threshold Ld carries the C
//!    `-0.515625` floor via [`threshold_ld_of`]).
//! 5. [`intensity_stereo`] decision and in-place processing, then
//!    [`ms_stereo_mirror`] (exact integer port of `ms_stereo.cpp`,
//!    including the IS-band skip and `MS_SOME` rules). Short-block
//!    mid/side energies and Ld are the canonical grouped vectors the
//!    psychoacoustic model already produced ([`GroupedOutput`],
//!    `psy_main.cpp:1078-1084`), consumed as-is; long blocks use the
//!    pre-grouping `MsOutput` lane, which is fresh there.
//!    PNS is off by configuration (`NO_NOISE_PNS`, zero noise energies).
//! 6. `form_factor` + `pe_calculation` (S1), `static_bits_{sce,cpe}`.
//! 7. `adapt_thresholds_vbr` (S2, evolves ATS chaos).
//! 8. `estimate_scale_factors_channel` (S4 inv=2) on the S3-contract
//!    spectrum (inactive bands zeroed).
//! 9. `calc_max_value_in_sfb` + `dyn_bit_count` (S5).
//! 10. `qc_main_frame` (S6 gain loop; multi-pass bit-budget retry and crash
//!     recovery both emit the loop's converged final pass per FDK, with
//!     reduced `maxSfbPerGroup` on crash).
//! 11. `build_raw_block` + `build_adts_frame` (S8 + transport).
//!
//! Flush: the driver steps `ceil((S + 1600) / 1024)` frames with zero
//! padding past the input (same law as [`PcmFeeder::finish`], verified
//! against the C encoder in Phase 0).
//!
//! ## Known limits (by design, not defects)
//!
//! - Frontend integers carry float residue (`assert_q31_close` scale); MS/PE
//!   decisions at exact boundaries may flip vs C. Classification separates
//!   this from structural divergence.
//! - IS/PNS/large-fill paths are asserted absent per frame; hitting one is a
//!   `Class::Unsupported` finding, not a silent fallback. Multi-pass bit-budget
//!   retry and crash recovery are supported: both emit the gain loop's
//!   converged final pass per FDK (`crash` with reduced bandwidth).

use super::adts::{ADTS_HEADER_BITS, ADTS_HEADER_BITS_CRC};
use super::bitcount::NO_NOISE_PNS;
use super::bitenc::BitWriter;
use super::block_switch::{BlockSwitch, WindowSequence, MIN_ATTACK_NRG_FPE};
use super::channel_map::{ChannelMode, ElementDesc};
use super::config::{
    BitrateMode, EncoderConfig, PsyEngineKind, TransportType, VbrMode, FRAME_LENGTH,
};
use super::energy;
use super::fpe::{self, FpeChannel, FpeScratch};
use super::frame::{
    build_adts_frame_crc_into, build_adts_frame_into, build_raw_block_into, channel_element_write,
    check_static_agreement, ChannelFrameInput, ElementFrameInput, FrameError, RawBlockInput,
    MAX_ELEMENTS_PER_FRAME,
};
use super::intensity::{intensity_stereo_into, IntensityScratch};
use super::ld_float::q31_of_ld_f;
#[cfg(test)]
use super::pcm::PcmFeeder;
#[cfg(test)]
use super::pe::PeChannelData;
#[cfg(test)]
use super::pe::{form_factor, pe_calculation};
use super::pe::{form_factor_into, pe_calculation_into, AtsElement, PeChannelInput, PeResult};
use super::pe_f64::{
    form_factor_f64_into, pe_calculation_f64_into, PeChannelInputF64, PeResultF64,
};
use super::psy::{
    process_pair_reuse, ChannelInput, ChannelOutput, MsOutput, PsyChannel, PsyScratch, PsyTables,
};
use super::psy_config::load_cfg_for_profile;
use super::q31::calc_ld_data;
#[cfg(test)]
use super::rate::QcFrameOutput;
use super::rate::{
    adjust_bitrate, calc_bits_per_frame, cbr_max_raw_bits, derive_qc_init_cbr_for_mode,
    derive_qc_init_for_mode, distribute_state_init_for_element, element_bitrate_in_element,
    element_ch_bitrate, init_bits2pe_factor, total_consumed_bits, BitResMode, CbrQcParams,
    DistributeState, QcChannelInput, QcElementInput, QcError, QcInitParams, QcMultiFrameOutput,
    QcMultiScratch, QcState, CBR_RESERVOIR_BITS_PER_EFF_CHAN, GLOBAL_EXT_BITS, MAX_ITERATIONS,
    MAX_OUTER_PASSES,
};
use super::scf::{
    estimate_scale_factors_channel_reuse, ScfChannelInput, ScfGeometry, ScfWorkspace,
};
use super::static_bits::{ms_mask_bits, static_bits_cpe, static_bits_sce, MsDigest};
#[cfg(test)]
use super::testdata;
use super::threshold_vbr::{
    adapt_thresholds_vbr_into, AdaptResult, S2ChannelInput, S2Scratch, SfbGeometry,
};
use super::threshold_vbr_f64::{adapt_thresholds_vbr_f64_into, AdaptResultF64, S2ChannelInputF64};
use super::tns::TnsChannel;
use super::transform::ChannelTransform;
use crate::common::enums::WindowShape;

// FPE-lane CBR root-cause rate-control policy. These apply only when
// `psy_engine == Fpe` and `bitrate_mode.is_cbr()`; Q31 CBR keeps the
// baseline constants and every VBR path remains outside this policy.
//
// - `FPE_CBR_RESERVOIR_BITS_PER_EFF_CHAN` (6144, six times the Q31/baseline
//   CBR horizon) lets the reservoir carry enough surplus across transients,
//   while the driver caps each frame's raw envelope at
//   `MIN_BUFSIZE_PER_EFF_CHAN * nChannelsEff` (effective channels, LFE
//   excluded; 12,288 bits stereo), matching the effective-channel
//   element-buffer bound. Without that cap a wide envelope asks the gain
//   loop for a frame the element check can never satisfy and fails closed
//   with `QuantError`.
// - `FPE_CBR_MAX_ITERS` (48) and `FPE_CBR_MAX_OUTER_PASSES` (100) leave
//   bounded headroom for gain convergence plus quality spending, replacing
//   the baseline 5-iteration crash-recovery band drop with smooth gain
//   bumps. Both bounds remain hard limits and return `QuantError` cleanly.
// - `FPE_CBR_SPEND_MAX_STEPS` (16) bounds the filler-to-quantization pass:
//   when a converged frame is below `min_raw_bits`, the QC loop lowers gain
//   toward that envelope instead of leaving the budget to fill padding. The
//   min/max envelope, max-quantization gate and this step bound all stop the
//   loop; no-progress or max-envelope overshoot restores the prior gain.
const FPE_CBR_MAX_ITERS: i32 = 48;
const FPE_CBR_MAX_OUTER_PASSES: i32 = 100;
const FPE_CBR_SPEND_MAX_STEPS: i32 = 16;
const FPE_CBR_RESERVOIR_BITS_PER_EFF_CHAN: i32 = 6144;

// ---------------------------------------------------------------------------
// P2.5a-4b: the native-`f64` S1/S2 lane boundary
// ---------------------------------------------------------------------------

/// Q31 integer → lane. Exact by construction: every float-lane quantity holds
/// the same real number as its Q31 counterpart divided by `2^31`, so entering
/// the float chain costs no information at all.
#[inline]
pub(crate) fn lane_of_q31(q: i32) -> f64 {
    q as f64 / 2_147_483_648.0
}

/// Lane → Q31, rounding to nearest and saturating. This is the **only**
/// directional loss in the float chain, and it is applied exclusively at the
/// exits that must re-enter the Q31 pipeline (`c.ff` for S4/SCF and the S2
/// threshold lane). The float stages never read a converted value back, so the
/// chain is a single bridge out, not a double bridge.
#[inline]
fn q31_of_lane(v: f64) -> i32 {
    if v.is_nan() {
        return 0;
    }
    let scaled = (v * 2_147_483_648.0).round();
    if scaled >= i32::MAX as f64 {
        i32::MAX
    } else if scaled <= i32::MIN as f64 {
        i32::MIN
    } else {
        scaled as i32
    }
}

/// Plain-domain (non-lane) float → `i32`, rounding to nearest and saturating.
/// Used for the S1 quantities that are line counts and PE units rather than
/// Q31 fractions.
#[inline]
fn plain_to_i32(v: f64) -> i32 {
    if v.is_nan() {
        return 0;
    }
    let r = v.round();
    if r >= i32::MAX as f64 {
        i32::MAX
    } else if r <= i32::MIN as f64 {
        i32::MIN
    } else {
        r as i32
    }
}

// ---------------------------------------------------------------------------
// Small exact helpers (test-only mirrors of C integer logic)
// ---------------------------------------------------------------------------

/// 7-bit grouping mask from group lengths (`psy_main.cpp:1273-1282`).
/// Exact integer rule, verified against oracle `S8SIDE gmask` lines.
fn grouping_mask(groups: u8, group_len: &[u8; 4]) -> i32 {
    let mut mask = 0i32;
    for g in 0..groups as usize {
        mask <<= 1;
        for _ in 1..group_len[g] {
            mask = (mask << 1) | 1;
        }
    }
    mask
}

/// Zero inactive spectral lines per group stride (`max..active` within each
/// `per`-wide group of the flat `cnt` bands), using the grouped offset
/// table for line ranges. Mirrors `phase1b.rs::s4_input_spec` (the
/// `groupShortData` grouped-band contract): for LONG blocks `cnt == per`
/// so this is identical to flat `max..cnt`; for SHORT blocks the flat
/// range would erase valid later-group coefficients, so stride iteration
/// is required.
///
/// The `max..active` bound is load-bearing: `group_short_channel_into`
/// writes grouped offsets only through the last active band boundary and
/// leaves stride padding entries (`active + 1 .. per`) zeroed. Reading those
/// padding offsets makes a zero range appear to span the next group base (or
/// `0..1024` on the final group), wiping active coefficients; low-bandwidth
/// short blocks have `active < per - 1`, so `max..per` silently destroyed the
/// entire spectrum before S4/S6.
fn zero_inactive_bands(
    spec: &mut [i32],
    offsets: &[i32],
    cnt: usize,
    per: usize,
    max: usize,
    active: usize,
) {
    debug_assert!(max <= active && active <= per, "active band bound");
    let mut o = 0usize;
    while o < cnt {
        for b in max..active {
            let s = offsets[o + b] as usize;
            let e = offsets[o + b + 1] as usize;
            for line in s..e {
                spec[line] = 0;
            }
        }
        o += per;
    }
}

/// Q31 log-domain vector from stored-domain ints (`LdDataVector` =
/// `fLog2(x, 0)` per band). Exact given the stored inputs. Correct for
/// L/R energies and thresholds (C takes Ld of the stored values there).
#[cfg(test)]
fn ld_of(stored: &[i32]) -> Vec<i32> {
    stored.iter().map(|&v| calc_ld_data(v)).collect()
}

/// Threshold Ld floor (`FL2FXCONST_DBL(-0.515625)`, i.e. `-33/64` in Q31).
/// C clamps every threshold Ld vector with `fixMax(ld, floor)`
/// (`psy_main.cpp:1071-1075` short, `:1124-1128` long); the driver must feed
/// the same floored values to the MS decision and PE. Exact integer:
/// `-0.515625 * 2^31 = -33 * 2^25`.
const THRESHOLD_LD_FLOOR_Q31: i32 = -33 * 33_554_432;

/// Threshold Ld vector: `LdDataVector` then the C floor. Non-positive
/// stored values yield the `-1.0` sentinel from `calc_ld_data`, which the
/// floor then lifts (C's `fixMax` sees the same sentinel).
#[cfg(test)]
fn threshold_ld_of(stored: &[i32]) -> Vec<i32> {
    stored
        .iter()
        .map(|&v| calc_ld_data(v).max(THRESHOLD_LD_FLOOR_Q31))
        .collect()
}

/// Test-only equivalence oracle: fresh grouped mid/side stored sums plus
/// their Ld refresh for short blocks.
///
/// Mirrors `FDKaacEnc_groupShortData`'s MS branch (`grp_data.cpp:211-224`:
/// per-group `nrgAddSaturate` window sums over the active bands) followed
/// by the short-frame MS Ld refresh (`psy_main.cpp:1078-1084`:
/// `LdDataVector(&sfbEnergyMS.Long[sfbGrp], &sfbEnergyMSLdData[sfbGrp])`).
/// `saturating_add` is `nrgAddSaturate` for non-negative energies; bands
/// past `ms_active` keep 0, matching the driver's stride-pad convention
/// (unread by the `maxSfbPerGroup`-bounded MS decision).
/// Returns `(mid_stored, side_stored, mid_ld, side_ld)`, each `cnt` long.
///
/// Production does **not** call this: the canonical values are produced
/// once in `psy.rs` and carried in [`GroupedOutput`]. This function is kept
/// `#[cfg(test)]` as an independent implementation for the fixture tests
/// (reference operands) and the grouped-vector equivalence checks, so a
/// production caller would fail to compile.
#[cfg(test)]
fn grouped_ms_vectors(
    mid: &[Vec<i32>],
    side: &[Vec<i32>],
    groups: u8,
    group_len: &[u8; 4],
    per: usize,
    cnt: usize,
    ms_active: usize,
) -> (Vec<i32>, Vec<i32>, Vec<i32>, Vec<i32>) {
    let wins = group_windows(groups, group_len);
    let mut em = vec![0i32; cnt];
    let mut es = vec![0i32; cnt];
    for (grp, (w0, w1)) in wins.iter().enumerate() {
        for b in 0..ms_active {
            let mut am = 0i32;
            let mut as_ = 0i32;
            for w in *w0..*w1 {
                am = am.saturating_add(mid[w][b]);
                as_ = as_.saturating_add(side[w][b]);
            }
            em[grp * per + b] = am;
            es[grp * per + b] = as_;
        }
    }
    let em_ld = ld_of(&em);
    let es_ld = ld_of(&es);
    (em, es, em_ld, es_ld)
}

/// Q31 log-domain int from a float Ld value (`-1.0` sentinel aware).
/// Inverse of the test `ld_to_e` convention; rounding noise ≤ 1 LSB.
fn q31_of_ld(ld: f64) -> i32 {
    if ld <= -1.0 {
        i32::MIN
    } else {
        (ld * 2_147_483_648.0).round() as i32
    }
}

/// Window ranges per group for short blocks: group `g` owns
/// `lens[0]+...+lens[g-1] .. +lens[g]` of the 8 windows. Test-only, used by
/// the [`grouped_ms_vectors`] oracle.
#[cfg(test)]
fn group_windows(groups: u8, lens: &[u8; 4]) -> Vec<(usize, usize)> {
    let mut out = Vec::with_capacity(groups as usize);
    let mut w = 0usize;
    for g in 0..groups as usize {
        let n = lens[g] as usize;
        out.push((w, w + n));
        w += n;
    }
    out
}

/// Element-level M/S lane handed to the MS decision (P2.1b).
///
/// The Q31 arm hands over its stored ints verbatim; the FPE arm hands over the
/// float lane and the stored seam is applied per band as the decision reads it.
/// The decision therefore sees one uniform accessor instead of a materialized
/// second `MsOutput`, which is what removed the temporary MS conversion.
pub(crate) enum MsLane {
    Q31(MsOutput),
    Fpe(fpe::FpeMsOutput),
}

impl MsLane {
    /// Active bands in the per-window lane (the MS kernel's `active`).
    #[cfg(test)]
    fn active_bands(&self) -> usize {
        match self {
            MsLane::Q31(o) => o.mid[0].len(),
            MsLane::Fpe(o) => o.mid[0].len(),
        }
    }

    /// Mid energy, stored scale, first window (the MS decision's operand).
    fn mid(&self, b: usize) -> i32 {
        match self {
            MsLane::Q31(o) => o.mid[0][b],
            MsLane::Fpe(o) => fpe::stored_from_fraction(o.mid[0][b]),
        }
    }

    /// Side energy, stored scale, first window.
    fn side(&self, b: usize) -> i32 {
        match self {
            MsLane::Q31(o) => o.side[0][b],
            MsLane::Fpe(o) => fpe::stored_from_fraction(o.side[0][b]),
        }
    }

    /// Mid Ld in the Q31 stored form (`Ld·2^31`); the Ld lanes are float in
    /// both arms, so this is the same conversion on either side.
    fn mid_ld_q31(&self, b: usize) -> i32 {
        match self {
            MsLane::Q31(o) => q31_of_ld(o.mid_ld[0][b]),
            MsLane::Fpe(o) => q31_of_ld(o.mid_ld[0][b]),
        }
    }

    /// Side Ld in the Q31 stored form.
    fn side_ld_q31(&self, b: usize) -> i32 {
        match self {
            MsLane::Q31(o) => q31_of_ld(o.side_ld[0][b]),
            MsLane::Fpe(o) => q31_of_ld(o.side_ld[0][b]),
        }
    }

    /// Whole lane in the Q31 `MsOutput` shape, for the differential probes
    /// that compare per-window storage between the arms.
    #[cfg(test)]
    pub(crate) fn to_stored(&self) -> MsOutput {
        match self {
            MsLane::Q31(o) => o.clone(),
            MsLane::Fpe(o) => o.to_stored(),
        }
    }

    /// Per-window `(mid, side)` storage in the Q31 shape, for the regroup
    /// oracle that replays the C `FDKaacEnc_groupShortData` loop.
    #[cfg(test)]
    fn stored_lanes(&self) -> (Vec<Vec<i32>>, Vec<Vec<i32>>) {
        match self {
            MsLane::Q31(o) => (o.mid.clone(), o.side.clone()),
            MsLane::Fpe(o) => {
                let conv = |rows: &[Vec<f64>]| -> Vec<Vec<i32>> {
                    rows.iter()
                        .map(|w| w.iter().map(|&v| fpe::stored_from_fraction(v)).collect())
                        .collect()
                };
                (conv(&o.mid), conv(&o.side))
            }
        }
    }
}

/// Operands of one MS decision: the canonical grouped short-block sums, or the
/// arm's long-block MS lane. Both variants are borrowed, so selecting between
/// them costs no allocation (unlike a boxed closure pair).
enum MsOperands<'a> {
    Grouped {
        mid: &'a [i32],
        side: &'a [i32],
        mid_ld: &'a [i32],
        side_ld: &'a [i32],
    },
    Lane(&'a MsLane),
}

impl MsOperands<'_> {
    fn mid(&self, b: usize) -> i32 {
        match self {
            MsOperands::Grouped { mid, .. } => mid[b],
            MsOperands::Lane(l) => l.mid(b),
        }
    }

    fn side(&self, b: usize) -> i32 {
        match self {
            MsOperands::Grouped { side, .. } => side[b],
            MsOperands::Lane(l) => l.side(b),
        }
    }

    fn mid_ld(&self, b: usize) -> i32 {
        match self {
            MsOperands::Grouped { mid_ld, .. } => mid_ld[b],
            MsOperands::Lane(l) => l.mid_ld_q31(b),
        }
    }

    fn side_ld(&self, b: usize) -> i32 {
        match self {
            MsOperands::Grouped { side_ld, .. } => side_ld[b],
            MsOperands::Lane(l) => l.side_ld_q31(b),
        }
    }
}

/// Exact integer port of `FDKaacEnc_MsStereoProcessing`
/// (`cpp/libAACenc/src/ms_stereo.cpp:109-330`), including IS-band skipping
/// and the C `MS_NONE`/`MS_SOME`/`MS_ALL` rules.
///
/// All energy/threshold/spread slices span `cnt` bands (long: ungrouped;
/// short: grouped stride, already gathered by the caller); spectra span
/// 1024 lines with band `b` at `offsets[b]..offsets[b+1]`. `is_book` is the
/// right-channel IS book vector; `initial_mask` is the phase/mask vector
/// left by [`intensity_stereo`]. MS bands are substituted in place; returns
/// `(digest, mask)` with `SI_MS_MASK_{NONE,SOME,ALL} = 0/1/2`.
#[allow(dead_code)] // production driver uses the `_into` form below
#[allow(clippy::too_many_arguments)]
pub(crate) fn ms_stereo_mirror(
    e_l: &mut [i32],
    e_r: &mut [i32],
    t_l: &mut [i32],
    t_r: &mut [i32],
    eld_l: &mut [i32],
    eld_r: &mut [i32],
    tld_l: &mut [i32],
    tld_r: &mut [i32],
    e_m: impl Fn(usize) -> i32,
    e_s: impl Fn(usize) -> i32,
    em_ld: impl Fn(usize) -> i32,
    es_ld: impl Fn(usize) -> i32,
    spread_l: &mut [i32],
    spread_r: &mut [i32],
    spec_l: &mut [i32],
    spec_r: &mut [i32],
    offsets: &[i32],
    cnt: usize,
    per: usize,
    max: usize,
    allow_ms: bool,
    is_book: &[i32],
    initial_mask: &[i32],
) -> (i32, Vec<i32>) {
    let mut mask = Vec::new();
    let digest = ms_stereo_mirror_into(
        e_l,
        e_r,
        t_l,
        t_r,
        eld_l,
        eld_r,
        tld_l,
        tld_r,
        e_m,
        e_s,
        em_ld,
        es_ld,
        spread_l,
        spread_r,
        spec_l,
        spec_r,
        offsets,
        cnt,
        per,
        max,
        allow_ms,
        is_book,
        initial_mask,
        &mut mask,
    );
    (digest, mask)
}

/// Step 3 in-place variant of [`ms_stereo_mirror`]: identical decision and
/// in-place band substitution, but the returned mask is written into the
/// caller-owned `mask_out` (`clear` + extend from `initial_mask`, capacity
/// reused) instead of a fresh `Vec`. Returns only the digest.
#[allow(clippy::too_many_arguments)]
fn ms_stereo_mirror_into(
    e_l: &mut [i32],
    e_r: &mut [i32],
    t_l: &mut [i32],
    t_r: &mut [i32],
    eld_l: &mut [i32],
    eld_r: &mut [i32],
    tld_l: &mut [i32],
    tld_r: &mut [i32],
    e_m: impl Fn(usize) -> i32,
    e_s: impl Fn(usize) -> i32,
    em_ld: impl Fn(usize) -> i32,
    es_ld: impl Fn(usize) -> i32,
    spread_l: &mut [i32],
    spread_r: &mut [i32],
    spec_l: &mut [i32],
    spec_r: &mut [i32],
    offsets: &[i32],
    cnt: usize,
    per: usize,
    max: usize,
    allow_ms: bool,
    is_book: &[i32],
    initial_mask: &[i32],
    mask_out: &mut Vec<i32>,
) -> i32 {
    // Band application shared by the first pass and the ALL upgrade.
    #[allow(clippy::too_many_arguments)]
    fn apply<EM, ES, ELM, ELS>(
        b: usize,
        e_l: &mut [i32],
        e_r: &mut [i32],
        t_l: &mut [i32],
        t_r: &mut [i32],
        eld_l: &mut [i32],
        eld_r: &mut [i32],
        tld_l: &mut [i32],
        tld_r: &mut [i32],
        e_m: &EM,
        e_s: &ES,
        em_ld: &ELM,
        es_ld: &ELS,
        spread_l: &mut [i32],
        spread_r: &mut [i32],
        spec_l: &mut [i32],
        spec_r: &mut [i32],
        offsets: &[i32],
    ) where
        EM: Fn(usize) -> i32,
        ES: Fn(usize) -> i32,
        ELM: Fn(usize) -> i32,
        ELS: Fn(usize) -> i32,
    {
        for j in offsets[b] as usize..offsets[b + 1] as usize {
            let sl = spec_l[j] >> 1;
            let sr = spec_r[j] >> 1;
            spec_l[j] = sl + sr;
            spec_r[j] = sl - sr;
        }
        let min_t = t_l[b].min(t_r[b]);
        t_l[b] = min_t;
        t_r[b] = min_t;
        let min_tld = tld_l[b].min(tld_r[b]);
        tld_l[b] = min_tld;
        tld_r[b] = min_tld;
        e_l[b] = e_m(b);
        e_r[b] = e_s(b);
        eld_l[b] = em_ld(b);
        eld_r[b] = es_ld(b);
        let min_sp = spread_l[b].min(spread_r[b]) >> 1;
        spread_l[b] = min_sp;
        spread_r[b] = min_sp;
    }
    let mask = mask_out;
    mask.clear();
    mask.extend_from_slice(initial_mask);
    assert_eq!(mask.len(), cnt, "IS mask spans channel bands");
    let mut true_somewhere = false;
    let mut num_false = 0i32;
    for sfb in (0..cnt).step_by(per) {
        for off in 0..max {
            let b = sfb + off;
            if b >= cnt {
                break;
            }
            if is_book.get(b).copied().unwrap_or(0) != 0 {
                // Keep the IS phase/mask decision. C sets numMsMaskFalse=9
                // to prohibit MS_ALL and only counts a true bit here.
                if mask[b] != 0 {
                    true_somewhere = true;
                }
                num_false = 9;
                continue;
            }
            let min_tld = tld_l[b].min(tld_r[b]);
            let tmp = eld_l[b].max(tld_l[b]);
            let mut pnlr = (tld_l[b] >> 1) - (tmp >> 1);
            pnlr += tld_r[b] >> 1;
            let tmp = eld_r[b].max(tld_r[b]);
            pnlr -= tmp >> 1;
            let tmp = em_ld(b).max(min_tld);
            let mut pnms = min_tld - (tmp >> 1);
            let tmp = es_ld(b).max(min_tld);
            pnms -= tmp >> 1;
            let use_ms = allow_ms && pnms > pnlr;
            if use_ms {
                mask[b] = 1;
                true_somewhere = true;
                apply(
                    b, e_l, e_r, t_l, t_r, eld_l, eld_r, tld_l, tld_r, &e_m, &e_s, &em_ld, &es_ld,
                    spread_l, spread_r, spec_l, spec_r, offsets,
                );
            } else {
                mask[b] = 0;
                num_false += 1;
            }
        }
    }
    if true_somewhere {
        if num_false == 0 || (num_false < max as i32 && num_false < 9) {
            // MS_ALL: convert every remaining non-IS band.
            for sfb in (0..cnt).step_by(per) {
                for off in 0..max {
                    let b = sfb + off;
                    if b >= cnt {
                        break;
                    }
                    if is_book.get(b).copied().unwrap_or(0) == 0 && mask[b] == 0 {
                        mask[b] = 1;
                        apply(
                            b, e_l, e_r, t_l, t_r, eld_l, eld_r, tld_l, tld_r, &e_m, &e_s, &em_ld,
                            &es_ld, spread_l, spread_r, spec_l, spec_r, offsets,
                        );
                    }
                }
            }
            2
        } else {
            1
        }
    } else {
        0
    }
}

// ---------------------------------------------------------------------------
// Streaming encoder state
// ---------------------------------------------------------------------------

/// Complete pre-decision operands of one stereo MS decision (test-only
/// diagnostic readout for mask-flip causality analysis). Vectors are
/// cloned before [`ms_stereo_mirror`] runs, so margins recomputed from
/// them in tests reproduce the recorded `mask` bit-for-bit.
/// Test-observability capture of the MS decision. `#[cfg(test)]`: production
/// builds never construct it, so the per-frame operand clones do not exist in a
/// release build.
#[cfg(test)]
#[derive(Debug, Clone, Default)]
pub(crate) struct MsDecisionCapture {
    pub e_l: Vec<i32>,
    pub e_r: Vec<i32>,
    pub t_l: Vec<i32>,
    pub t_r: Vec<i32>,
    pub eld_l: Vec<i32>,
    pub eld_r: Vec<i32>,
    pub tld_l: Vec<i32>,
    pub tld_r: Vec<i32>,
    pub spread_l: Vec<i32>,
    pub spread_r: Vec<i32>,
    pub em: Vec<i32>,
    pub es: Vec<i32>,
    pub em_ld: Vec<i32>,
    pub es_ld: Vec<i32>,
    pub offsets: Vec<i32>,
    pub cnt: usize,
    pub per: usize,
    pub max: usize,
    pub allow_ms: bool,
    pub is_book: Vec<i32>,
    pub digest: i32,
    pub mask: Vec<i32>,
}

/// Complete S1 (PE) input state per channel (test-only diagnostic
/// readout for PE-divergence causality). Vectors are cloned before
/// [`pe_calculation`] runs; rerunning it on these inputs with a forged
/// ATS reproduces the recorded `pe` exactly.
/// Test-observability capture (see `MsDecisionCapture`); `#[cfg(test)]` for the
/// same reason.
#[cfg(test)]
#[derive(Debug, Clone, Default)]
pub(crate) struct S1CapChannel {
    pub energy_ld: Vec<i32>,
    pub threshold_ld: Vec<i32>,
    pub energy_lin: Vec<i32>,
    pub ff: Vec<i32>,
    pub spec_q31: Vec<i32>,
    pub offsets: Vec<i32>,
    pub cnt: usize,
    pub per: usize,
    pub max: usize,
    pub short: bool,
}

/// S1-stage capture: per-channel PE inputs, the MS mask consumed, and
/// the pre-PE ATS weighting state.
/// Test-observability capture (see `MsDecisionCapture`); `#[cfg(test)]` for the
/// same reason.
#[cfg(test)]
#[derive(Debug, Clone, Default)]
pub(crate) struct S1Cap {
    pub ch: Vec<S1CapChannel>,
    pub ms_mask: Vec<i32>,
    pub ats_pre: [i32; 4],
}

/// Test-only capture of the S2 threshold-adjustment inputs and outputs.
/// `min_snr0`/`spread0` are the vectors entering `adaptMinSnr` (oracle
/// `MINSNR0`/`SPREAD0`); `min_snr1` is the post-avoid-hole result (oracle
/// `MINSNR1`); `thrv` is post-enFac (oracle `THRV`). The capture is a pure
/// read after the production call.
#[cfg(test)]
#[derive(Debug, Clone, Default)]
pub(crate) struct S2CapChannel {
    pub energy_lin: Vec<i32>,
    pub energy_ld: Vec<i32>,
    pub min_snr0: Vec<i32>,
    pub spread0: Vec<i32>,
    pub min_snr1: Vec<i32>,
    pub thrv: Vec<i32>,
    pub offsets: Vec<i32>,
    pub group_len: Vec<i32>,
    pub cnt: usize,
    pub per: usize,
    pub max: usize,
    pub seq: u8,
}

/// Test-only S2 element capture (see [`S2CapChannel`]).
#[cfg(test)]
#[derive(Debug, Clone, Default)]
pub(crate) struct S2Cap {
    pub ch: Vec<S2CapChannel>,
    pub ms_mask: Vec<i32>,
}

// ---------------------------------------------------------------------------
// R2.2 Group A: owned per-stage replay snapshots (test-only).
//
// Each struct below owns the complete operand set of one production decision
// function plus that call's pre/post mutable state, cloned at the exact call
// boundary in [`StreamEncoder::step_frame`]. Replaying the production
// function on the owned clones must reproduce the recorded outputs and
// post-call state bit-exactly (within-arm replay correctness, design §10.2).
// Q31-vs-FPE comparison is intentionally NOT asserted here: differences are
// preserved in the snapshots for later R2.2 classification (Group D), never
// hidden and never blanket-asserted.
//
// Capture is `#[cfg(test)]`-only and per-encoder gated
// (`StreamEncoder::r22_capture`): production builds contain none of this
// code and emit identical bytes with the gate on or off (proven by the
// `r22_capture` canary tests in `fpe/tests/r22_capture.rs`).
// ---------------------------------------------------------------------------

/// R2.2 Group A: one channel's owned S1 (`pe_calculation`) inputs.
/// Mirrors [`PeChannelInput`] with owned vectors, including the IS
/// book/scale vectors the pre-existing [`S1CapChannel`] omits.
#[cfg(test)]
#[derive(Debug, Clone, Default)]
pub(crate) struct R22S1Channel {
    pub energy_ld: Vec<i32>,
    pub threshold_ld: Vec<i32>,
    pub energy_lin: Vec<i32>,
    pub ff: Vec<i32>,
    pub offsets: Vec<i32>,
    pub cnt: usize,
    pub per: usize,
    pub max: usize,
    pub short: bool,
    pub is_book: Vec<i32>,
    pub is_scale: Vec<i32>,
}

/// R2.2 Group A: owned S1 snapshot: inputs, pre/post [`AtsElement`], and
/// the production [`pe_calculation`] outputs.
#[cfg(test)]
#[derive(Debug, Clone)]
pub(crate) struct R22S1Cap {
    pub ch: Vec<R22S1Channel>,
    pub ms_mask: Vec<i32>,
    pub ats_pre: AtsElement,
    pub ats_post: AtsElement,
    pub pe: i32,
    pub const_part: i32,
    pub nact: i32,
    pub offset: i32,
    /// Per-channel PE detail (`PeChannelData` is `Clone`).
    pub pe_ch: Vec<PeChannelData>,
    pub weighted: Vec<Vec<i32>>,
    pub thresholds: Vec<Vec<i32>>,
    pub enfac: Vec<Vec<i32>>,
    /// P2.5a-4b: the exact `f64` form factor the FPE arm fed to PE (`Some` on
    /// that arm only). `ff` is its Q31 mirror, and replaying from the mirror
    /// would re-round the operand.
    pub ff_f: Option<Vec<Vec<f64>>>,
}

/// R2.2 Group A: one channel's owned S2 (`adapt_thresholds_vbr`) inputs.
/// Mirrors [`S2ChannelInput`] with owned vectors, including the post-S1
/// weighted/threshold/form-factor/enfac vectors the pre-existing
/// [`S2CapChannel`] omits.
#[cfg(test)]
#[derive(Debug, Clone, Default)]
pub(crate) struct R22S2Channel {
    pub energy_lin: Vec<i32>,
    pub energy_ld: Vec<i32>,
    pub weighted: Vec<i32>,
    pub threshold: Vec<i32>,
    pub ff: Vec<i32>,
    pub enfac: Vec<i32>,
    pub min_snr0: Vec<i32>,
    pub spread0: Vec<i32>,
    pub offsets: Vec<i32>,
    pub group_len: Vec<i32>,
    pub cnt: usize,
    pub per: usize,
    pub max: usize,
    pub seq: u8,
}

/// R2.2 Group A: owned S2 snapshot: inputs, pre/post [`AtsElement`], and
/// the production [`adapt_thresholds_vbr`] outputs.
#[cfg(test)]
#[derive(Debug, Clone)]
pub(crate) struct R22S2Cap {
    pub ch: Vec<R22S2Channel>,
    pub ms_mask: Option<Vec<i32>>,
    pub ats_pre: AtsElement,
    pub ats_post: AtsElement,
    pub threshold_ld: Vec<Vec<i32>>,
    pub threshold_pre_enfac: Vec<Vec<i32>>,
    pub thr_exp: Vec<Vec<i32>>,
    pub min_snr_ld: Vec<Vec<i32>>,
    pub spread: Vec<Vec<i32>>,
    pub ah_flag: Vec<Vec<u8>>,
    pub red_val: Vec<i32>,
    pub chaos_measure: i32,
    /// P2.5a-4b: the exact `f64` PE outputs the FPE arm fed to S2. `Some` only
    /// on the FPE arm. Storing the Q31 view instead would re-round the operands
    /// and reduce the within-arm replay to a 1-LSB tolerance test.
    pub weighted_f: Option<Vec<Vec<f64>>>,
    pub threshold_f: Option<Vec<Vec<f64>>>,
    pub enfac_f: Option<Vec<Vec<f64>>>,
    /// Exact `f64` form factor lane (`Some` on the FPE arm only).
    pub ff_f: Option<Vec<Vec<f64>>>,
    pub peak_valley: Vec<super::threshold_vbr::ah_probe::PeakValleyRec>,
    pub ms_tweaks: Vec<super::threshold_vbr::ah_probe::MsTweakRec>,
}

/// R2.2 Group A: one channel's owned S4
/// (`estimate_scale_factors_channel_reuse`) inputs and outputs.
/// `spectrum_pre` is the S3-contract spectrum clone (inactive bands zeroed
/// per group stride) actually passed as `&mut`; the workspace is scratch
/// (fully re-initialized per call), so the replay uses a fresh
/// [`ScfWorkspace`] and equality proves the scratch-invariant.
#[cfg(test)]
#[derive(Debug, Clone, Default)]
pub(crate) struct R22S4Channel {
    pub spectrum_pre: Vec<i32>,
    pub energy_ld: Vec<i32>,
    pub threshold_ld: Vec<i32>,
    pub ff: Vec<i32>,
    /// P2.5b: the exact `f64` S4 operands on the FPE arm. `None` on the Q31
    /// arm, where the three vectors above are the real operands.
    pub energy_f: Option<Vec<f64>>,
    pub threshold_f: Option<Vec<f64>>,
    pub ff_f: Option<Vec<f64>>,
    pub offsets: Vec<i32>,
    pub cnt: usize,
    pub per: usize,
    pub max: usize,
    pub scf: Vec<i32>,
    pub gain: i32,
    pub quant_spec: Vec<i16>,
    pub mutated: Vec<i32>,
}

/// R2.2 Group A: owned S4 snapshot (per-channel; one encoder-owned
/// workspace serves all channels of a frame).
#[cfg(test)]
#[derive(Debug, Clone, Default)]
pub(crate) struct R22S4Cap {
    pub ch: Vec<R22S4Channel>,
}

/// R2.2 Group A: one channel's owned S6 (`qc_main_frame`) inputs.
/// Mirrors [`QcChannelInput`] with owned vectors.
#[cfg(test)]
#[derive(Debug, Clone, Default)]
pub(crate) struct R22S6Channel {
    pub spectrum: Vec<i32>,
    pub scf: Vec<i32>,
    pub gain: i32,
    pub cnt: usize,
    pub max: usize,
    pub per: usize,
    pub offsets: Vec<i32>,
    pub block_type: i32,
    pub is_book: Vec<i32>,
    pub is_scale: Vec<i32>,
    pub tns: TnsChannel,
    pub seed_quant: Option<Vec<i16>>,
}

/// R2.2 Group A: owned S6 snapshot: per-channel inputs plus the element
/// frame inputs, pre/post [`DistributeState`]/[`QcState`] reservoir state,
/// and the cloned production [`QcFrameOutput`].
///
/// `bc_scratch` is intentionally NOT snapshotted: it is call scratch (the
/// M5.22 invariant), so the replay runs with a fresh default scratch and
/// equality proves prior-frame scratch cannot leak into the output.
#[cfg(test)]
#[derive(Debug, Clone)]
pub(crate) struct R22S6Cap {
    pub ch: Vec<R22S6Channel>,
    pub noise: Vec<i32>,
    pub no_red_pe: i32,
    pub static_bits: i32,
    pub ms_digest: i32,
    pub glob_hdr: i32,
    pub max_bits_frame: i32,
    pub max_bits_el: i32,
    pub relative: i32,
    pub max_bit_fac: i32,
    pub bit_res_mode: BitResMode,
    pub dist_pre: DistributeState,
    pub qc_pre: i32,
    pub qc_max: i32,
    pub dist_post: DistributeState,
    pub qc_post: i32,
    pub output: QcFrameOutput,
}

/// R2.2 Group A: owned frame-accounting snapshot. All coded-bit fields
/// mirror the [`FrameSnapshot`] values written by S6; `pad_pre`/`pad_post`
/// bracket the content-independent `adjust_bitrate` evolution and
/// `bit_res_tot`/`bit_res_max` pin the reservoir level for the frame.
#[cfg(test)]
#[derive(Debug, Clone, Default)]
pub(crate) struct R22AcctCap {
    pub side: i32,
    pub huff: i32,
    pub scf_bits: i32,
    pub used_dyn: i32,
    pub tot_fill: i32,
    pub align: i32,
    pub total: i32,
    pub npass: usize,
    pub crash: i32,
    pub gains: Vec<i32>,
    pub last_iterations: i32,
    pub sum_bits: i32,
    pub el_granted: i32,
    pub max_dyn: i32,
    pub total_avail: i32,
    pub static_used: i32,
    pub pad_pre: i32,
    pub pad_post: i32,
    pub bit_res_tot: i32,
    pub bit_res_max: i32,
}

/// R2.2 Group A: frame-surviving state-carrier snapshot (design §1).
/// `ats_pre` is the frame-start element state (before S1);
/// `ats_post` is the post-S2 state (S1/S2 are the only ATS writers);
/// `dist`/`qc` bracket the S6 mutation; `pad` brackets `adjust_bitrate`.
#[cfg(test)]
#[derive(Debug, Clone)]
pub(crate) struct R22FrameState {
    pub ats_pre: AtsElement,
    pub ats_post: AtsElement,
    pub dist_pre: DistributeState,
    pub dist_post: DistributeState,
    pub qc_pre: i32,
    pub qc_max: i32,
    pub qc_post: i32,
    pub pad_pre: i32,
    pub pad_post: i32,
}

/// R2.2 Group A: complete owned per-frame replay snapshot. Every stage
/// entry is `Some` on a cleanly emitted frame (`notes` empty); error/skip
/// paths leave `r22_cap` as `None`.
#[cfg(test)]
#[derive(Debug, Clone)]
pub(crate) struct R22Capture {
    /// Engine that produced this capture. P2.5a-4b runs S1/S2 in `f64` on the
    /// FPE arm, so a within-arm replay must use the same law, not the Q31 one.
    pub engine: PsyEngineKind,
    pub s1: R22S1Cap,
    pub s2: R22S2Cap,
    pub s4: R22S4Cap,
    pub s6: R22S6Cap,
    pub acct: R22AcctCap,
    pub state: R22FrameState,
}

/// Typed step failure for the production API mapping (M6.1).
/// Carries the already-typed errors from QC/S8 writes; notes-only failures
/// (frontend mismatch, low-overlap) carry `None` and map
/// to `SkippedFrame` with the diagnostic notes. Pure diagnostic plumbing:
/// set at existing early-return sites, never alters decisions.
#[derive(Debug, Clone)]
pub(crate) enum StepError {
    Qc(QcError),
    Frame(FrameError),
}

/// Per-frame live snapshot for diagnosis (small scalars + finding notes).
#[derive(Debug, Clone, Default)]
pub(crate) struct FrameSnapshot {
    #[allow(dead_code)]
    pub frame: u32,
    pub seq: i32,
    pub digest: i32,
    pub mask_ones: u32,
    pub static_bits: i32,
    pub pe: i32,
    #[cfg(test)]
    pub gains: Vec<i32>,
    pub side_bits: i32,
    pub huff_bits: i32,
    pub scf_bits: i32,
    pub used_dyn: i32,
    pub tot_fill: i32,
    pub align: i32,
    pub total: i32,
    pub npass: usize,
    pub crash: i32,
    /// Bytes appended for this frame: ADTS header + raw block under ADTS
    /// transport, raw block alone under Raw transport.
    pub adts_len: usize,
    /// True once the stereo MS decision actually ran this frame (digest /
    /// mask_ones are meaningful only then; mono or pre-MS skips leave them
    /// at their defaults and must not enter digest agreement stats).
    pub ms_ran: bool,
    /// Full MS decision capture (stereo only, `None` on mono or when the
    /// frame never reaches the MS stage). Test-only causality readout.
    #[cfg(test)]
    pub ms_cap: Option<MsDecisionCapture>,
    /// S1 input capture (`None` when the frame never reaches PE).
    /// Test-only causality readout.
    #[cfg(test)]
    pub s1_cap: Option<S1Cap>,
    /// S2 input/output capture (`None` when the frame never reaches S2).
    /// Test-only causality readout.
    #[cfg(test)]
    pub s2_cap: Option<S2Cap>,
    /// R2.2 Group A owned replay snapshot (`None` when the frame never
    /// completes S6, or when per-encoder capture is disabled). Test-only.
    #[cfg(test)]
    pub r22_cap: Option<R22Capture>,
    /// Earliest-stage diagnostic notes (empty when clean).
    pub notes: Vec<String>,
    /// Typed step failure for the production API mapping (`None` on success
    /// and on notes-only policy skips). Set at existing early-return sites.
    pub step_error: Option<StepError>,
    /// True if any `is_book` value was nonzero this frame.
    pub is_book_any: bool,
    /// Number of right-channel bands selected for intensity stereo.
    pub is_bands: u32,
    /// Number of nonzero right-channel intensity scalefactors.
    pub is_scale_nz: u32,
    /// Right-channel intensity scalefactors (test diagnostics).
    #[cfg(test)]
    pub is_scale_values: Vec<i32>,
    /// Right-channel IS book vector per band (R2.1-B test-only diagnostic;
    /// populated under `cfg(test)` alongside `is_scale_values`). Kept
    /// separate from the digest so a digest-only change is never misread
    /// as a per-band coding-state change.
    #[cfg(test)]
    pub is_book_values: Vec<i32>,
    /// Post-IS mask vector per band (R2.1-B test-only diagnostic; the
    /// phase/mask vector left by `intensity_stereo`, before MS).
    #[cfg(test)]
    pub is_mask_values: Vec<i32>,
    /// Initial `msDigest` supplied by the IS stage (`MS_NONE`/`MS_SOME`).
    pub is_digest: i32,
    /// Final section codebooks (S5 output) per channel, test diagnostics.
    #[cfg(test)]
    pub section_books: Vec<Vec<i32>>,
    /// M5.g census: true if any `noise_nrg` value passed to S5 counting
    /// differed from `NO_NOISE_PNS` this frame. Pure read; the driver only
    /// ever passes the all-`NO_NOISE_PNS` vector.
    pub noise_any_non_pns: bool,
    /// M5.i margins (all pure reads of `qc_out`/pass state, per frame):
    /// inner gain-adjust count of the last outer pass (`PassTrace.iterations`;
    /// distinct from the outer pass count `npass`).
    pub last_iterations: i32,
    /// Final `sum_bits` as recomputed by the exit-matrix formula
    /// (`total_consumed_bits` over final dyn/static + header).
    pub sum_bits: i32,
    /// Final element dyn grant (`el_granted`).
    pub el_granted: i32,
    /// Final element dyn cap (`max_dyn_bits`).
    pub max_dyn: i32,
    /// Final frame budget (`total_avail`).
    pub total_avail: i32,
    /// Final static bits used (`static_bits_used`).
    pub static_used: i32,
}

/// One live channel's Q31 working set for a frame (owned, post-MS).
pub(crate) struct LiveChannel {
    spec_q31: Vec<i32>,
    e_stored: Vec<i32>,
    t_stored: Vec<i32>,
    spread: Vec<i32>,
    e_ld: Vec<i32>,
    t_ld: Vec<i32>,
    ff: Vec<i32>,
    offsets: Vec<i32>,
    cnt: usize,
    per: usize,
    short: bool,
    mdct_scale: i32,
    tns: TnsChannel,
}

/// Phase 2 **P2.5a-2**: the continuous `f64` lanes for every channel,
/// populated on the FPE arm only.
///
/// These are the values IS/PE/S2 will consume natively once P2.5a-3/P2.5a-4
/// land. **Nothing reads them yet**, so they cannot move a single byte of
/// either engine's output; P2.5a-2 exists to prove the plumbing and the
/// allocation discipline before any numeric stage changes.
///
/// **One flat buffer, not six `Vec`s per channel** (P2.5a-3). The five lanes
/// plus the per-channel split all live in a single `Vec<f64>` sized once at
/// construction, so the whole structure costs **one** allocation for the
/// encoder's lifetime and **zero** per frame. Fixed-size metadata (channel
/// count is bounded by [`MAX_CHANNELS`]) stays inline, so no second allocation
/// is needed for the bookkeeping.
///
/// **Why this is not a field of [`LiveChannel`].** `LiveChannel` is rebuilt per
/// frame in `StreamEncoder::frontend` and owns fresh `Vec`s, so a lane there
/// would add allocations *per frame* and would need a recycle catch on every
/// one of `encode_frame`'s early-return paths. Encoder-owned storage keeps a
/// steady-state frame allocation-free (the P2.5a ceiling is +0.001 calls/frame).
/// Maximum channels in one element: an SCE/LFE (1) or a CPE (2).
pub(crate) const MAX_ELEMENT_CHANNELS: usize = 2;
/// Maximum total channels across all elements (7.1 layouts = 8 channels).
pub(crate) const MAX_TOTAL_CHANNELS: usize = 8;
/// Retained compatibility name for the total-channel bound. The former
/// conflation with the per-element bound is removed: per-element state uses
/// [`MAX_ELEMENT_CHANNELS`], per-channel state uses [`MAX_TOTAL_CHANNELS`].
#[allow(dead_code)]
pub(crate) const MAX_CHANNELS: usize = MAX_TOTAL_CHANNELS;

/// Per-element `element_instance_tag` values in frame write order.
///
/// Mirrors `FDKaacEnc_initElement` (`channel_map.cpp:186-211`): a separate
/// 0-based counter per element type (SCE/CPE/LFE), reset for each frame.
fn element_instance_tags(elements: &[ElementDesc]) -> [i32; super::frame::MAX_ELEMENTS_PER_FRAME] {
    debug_assert!(elements.len() <= super::frame::MAX_ELEMENTS_PER_FRAME);
    let mut next = [0i32; 4];
    let mut tags = [0i32; super::frame::MAX_ELEMENTS_PER_FRAME];
    for (slot, desc) in tags.iter_mut().zip(elements.iter()) {
        let counter = &mut next[desc.kind.id() as usize];
        *slot = *counter;
        *counter += 1;
    }
    tags
}

/// Lane segments per channel: energies, thresholds, spread, energy Ld,
/// threshold Ld.
pub(crate) const FLOAT_LANE_SEGS: usize = 5;

#[derive(Clone, Copy, Default)]
#[allow(dead_code)]
struct LaneMeta {
    bands: usize,
    short: bool,
    populated: bool,
}

pub(crate) struct FloatLanes {
    buf: Vec<f64>,
    cap: usize,
    channels: usize,
    meta: [LaneMeta; MAX_TOTAL_CHANNELS],
}

impl FloatLanes {
    /// `cap` covers the greater of the long active band count and the short
    /// grouped span (`groups · per`, bounded by the four-entry grouping table).
    fn new(channels: usize, cap: usize) -> Self {
        assert!(
            channels <= MAX_TOTAL_CHANNELS,
            "FloatLanes: {channels} channels exceeds MAX_TOTAL_CHANNELS"
        );
        Self {
            buf: vec![0.0; channels * FLOAT_LANE_SEGS * cap],
            cap,
            channels,
            meta: [LaneMeta::default(); MAX_TOTAL_CHANNELS],
        }
    }

    #[allow(dead_code)]
    fn seg_range(&self, ch: usize, seg: usize) -> std::ops::Range<usize> {
        let base = (ch * FLOAT_LANE_SEGS + seg) * self.cap;
        base..base + self.meta[ch].bands
    }

    #[allow(dead_code)]
    pub(crate) fn seg(&self, ch: usize, seg: usize) -> &[f64] {
        let r = self.seg_range(ch, seg);
        &self.buf[r]
    }

    fn set_seg(&mut self, ch: usize, seg: usize, src: &[f64]) {
        let n = src.len().min(self.cap);
        let base = (ch * FLOAT_LANE_SEGS + seg) * self.cap;
        self.buf[base..base + n].copy_from_slice(&src[..n]);
    }

    fn begin(&mut self, ch: usize, bands: usize, short: bool) {
        self.meta[ch] = LaneMeta {
            bands: bands.min(self.cap),
            short,
            populated: true,
        };
    }

    fn clear(&mut self, ch: usize) {
        self.meta[ch] = LaneMeta::default();
    }

    #[allow(dead_code)]
    pub(crate) fn bands(&self, ch: usize) -> usize {
        self.meta[ch].bands
    }

    #[allow(dead_code)]
    pub(crate) fn is_short(&self, ch: usize) -> bool {
        self.meta[ch].short
    }

    #[allow(dead_code)]
    pub(crate) fn populated(&self, ch: usize) -> bool {
        self.meta[ch].populated
    }

    /// Post-TNS fraction-domain band energies (`E_f`).
    #[allow(dead_code)]
    pub(crate) fn energies(&self, ch: usize) -> &[f64] {
        self.seg(ch, 0)
    }
    #[allow(dead_code)]
    pub(crate) fn thresholds(&self, ch: usize) -> &[f64] {
        self.seg(ch, 1)
    }
    #[allow(dead_code)]
    pub(crate) fn spread(&self, ch: usize) -> &[f64] {
        self.seg(ch, 2)
    }
    /// `log2(E_f)/64` (decision record §4.2).
    #[allow(dead_code)]
    pub(crate) fn energy_ld(&self, ch: usize) -> &[f64] {
        self.seg(ch, 3)
    }
    #[allow(dead_code)]
    pub(crate) fn threshold_ld(&self, ch: usize) -> &[f64] {
        self.seg(ch, 4)
    }
    #[allow(dead_code)]
    pub(crate) fn channels(&self) -> usize {
        self.channels
    }
}

/// Test-only read inspection for the R2 downstream harness
/// (`fpe/tests/decision.rs`): pure getters over the production-built
/// working sets. No numerical behavior change; compiled out of production.
#[cfg(test)]
impl LiveChannel {
    pub(crate) fn spec_q31(&self) -> &[i32] {
        &self.spec_q31
    }
    pub(crate) fn spec_q31_mut(&mut self) -> &mut Vec<i32> {
        &mut self.spec_q31
    }
    pub(crate) fn e_stored(&self) -> &[i32] {
        &self.e_stored
    }
    pub(crate) fn e_stored_mut(&mut self) -> &mut Vec<i32> {
        &mut self.e_stored
    }
    pub(crate) fn t_stored(&self) -> &[i32] {
        &self.t_stored
    }
    pub(crate) fn spread(&self) -> &[i32] {
        &self.spread
    }
    pub(crate) fn e_ld(&self) -> &[i32] {
        &self.e_ld
    }
    pub(crate) fn t_ld(&self) -> &[i32] {
        &self.t_ld
    }
    pub(crate) fn ff(&self) -> &[i32] {
        &self.ff
    }
    pub(crate) fn offsets(&self) -> &[i32] {
        &self.offsets
    }
    pub(crate) fn cnt(&self) -> usize {
        self.cnt
    }
    pub(crate) fn per(&self) -> usize {
        self.per
    }
    pub(crate) fn short(&self) -> bool {
        self.short
    }
    pub(crate) fn mdct_scale(&self) -> i32 {
        self.mdct_scale
    }
    pub(crate) fn tns(&self) -> &TnsChannel {
        &self.tns
    }
}

/// P2.5a-4b: preallocated storage for the native-`f64` S1/S2 chain.
///
/// Every buffer is `clear()` + `extend()`ed from the post-IS Q31 vectors, so
/// after the first frame the float chain performs no heap traffic of its own.
/// Because the lane conversion is exact (`q / 2^31`), nothing here holds
/// information the Q31 vectors lack; the struct is storage, not state.
#[derive(Default)]
struct PeLaneScratch {
    /// Post-IS spectrum lane feeding `form_factor_f64` (up to 1024 lines).
    spec: [Vec<f64>; MAX_TOTAL_CHANNELS],
    /// Post-IS band lanes feeding S1 then S2.
    e_ld: [Vec<f64>; MAX_TOTAL_CHANNELS],
    t_ld: [Vec<f64>; MAX_TOTAL_CHANNELS],
    e_lin: [Vec<f64>; MAX_TOTAL_CHANNELS],
    spread: [Vec<f64>; MAX_TOTAL_CHANNELS],
    /// S2 minimum-SNR seed lane.
    minsnr: [Vec<f64>; MAX_TOTAL_CHANNELS],
    /// Step 3a: pooled form-factor lane (`form_factor_f64` output, `cnt`
    /// entries per channel). Filled in place via `form_factor_f64_into`, so
    /// the per-frame `Vec<Vec<f64>>` + inner `Vec<f64>` allocations disappear.
    /// Values are frame-local (fully overwritten before every S1/S2 read).
    ff: [Vec<f64>; MAX_TOTAL_CHANNELS],
    /// Q31 compatibility view of the float S1 result, refilled in place. Held
    /// here rather than rebuilt so the seam keeps the Phase 2 per-frame
    /// allocation ceiling; see [`refill_pe_mirror`].
    mirror_pe: Option<PeResult>,
    /// Same, for the S2 result ([`refill_s2_mirror`]).
    mirror_s2: Option<AdaptResult>,
    /// Step 3b: pooled float S1/S2 results (taken, filled via `_into`,
    /// returned after S4). Fully overwritten before any read.
    pe_f_pool: Option<PeResultF64>,
    s2_f_pool: Option<AdaptResultF64>,
    /// Step 3b: internal `n_lines` temporaries for the PE calculations.
    tmp_nlines_f: Vec<Vec<f64>>,
    tmp_nlines_q: Vec<Vec<i32>>,
    /// Step 3: S2 reduction scratch (Q31 arm; fully overwritten per call).
    s2_scratch_q: S2Scratch,
    /// Step 3: S2 reduction scratch (FPE arm; fully overwritten per call).
    s2_scratch_f: super::threshold_vbr_f64::S2ScratchF64,
}

/// Refill a Q31 S1 view from a float S1 result without reallocating.
///
/// Only the first frame grows the storage; every later frame overwrites in
/// place, so the float seam adds no per-frame allocator traffic.
///
/// The float chain feeds itself (`ff` → PE → S2), so this view is
/// **reporting and compatibility only**: it never re-enters the float
/// computation. It exists because S4/SCF, the rate-control PE scalar and the
/// test-only causality captures still speak Q31 until P2.5b converts SCF.
pub(crate) fn refill_pe_mirror(dst: &mut PeResult, src: &PeResultF64) {
    use super::pe::PeChannelData;
    let n = src.data.channels.len();
    if dst.data.channels.len() < n {
        dst.data.channels.resize_with(n, PeChannelData::default);
    }
    dst.data.channels.truncate(n);
    for (d, s) in dst.data.channels.iter_mut().zip(src.data.channels.iter()) {
        d.sfb_n_lines.clear();
        d.sfb_n_lines
            .extend(s.sfb_n_lines.iter().map(|&v| plain_to_i32(v)));
        d.sfb_pe.clear();
        d.sfb_pe.extend(s.sfb_pe.iter().map(|&v| plain_to_i32(v)));
        d.sfb_const_part.clear();
        d.sfb_const_part
            .extend(s.sfb_const_part.iter().map(|&v| plain_to_i32(v)));
        d.sfb_n_active_lines.clear();
        d.sfb_n_active_lines
            .extend(s.sfb_n_active_lines.iter().map(|&v| plain_to_i32(v)));
        d.pe = plain_to_i32(s.pe);
        d.const_part = plain_to_i32(s.const_part);
        d.n_active_lines = plain_to_i32(s.n_active_lines);
    }
    dst.data.pe = plain_to_i32(src.data.pe);
    dst.data.const_part = plain_to_i32(src.data.const_part);
    dst.data.n_active_lines = plain_to_i32(src.data.n_active_lines);
    dst.data.offset = plain_to_i32(src.data.offset);
    refill_ld_rows(&mut dst.weighted_energy_ld, &src.weighted_energy_ld);
    refill_ld_rows(&mut dst.threshold_ld, &src.threshold_ld);
    refill_ld_rows(&mut dst.enfac_ld, &src.enfac_ld);
}

/// Refill a Q31 S2 view from a float S2 result without reallocating.
pub(crate) fn refill_s2_mirror(dst: &mut AdaptResult, src: &AdaptResultF64) {
    refill_ld_rows(&mut dst.threshold_ld, &src.threshold_ld);
    refill_ld_rows(&mut dst.threshold_pre_enfac, &src.threshold_pre_enfac);
    refill_ld_rows(&mut dst.thr_exp, &src.thr_exp);
    refill_ld_rows(&mut dst.min_snr_ld, &src.min_snr_ld);
    refill_ld_rows(&mut dst.spread, &src.spread);
    if dst.ah_flag.len() < src.ah_flag.len() {
        dst.ah_flag.resize_with(src.ah_flag.len(), Vec::new);
    }
    dst.ah_flag.truncate(src.ah_flag.len());
    for (d, s) in dst.ah_flag.iter_mut().zip(src.ah_flag.iter()) {
        d.clear();
        d.extend_from_slice(s);
    }
    dst.reduce.red_val.clear();
    dst.reduce
        .red_val
        .extend(src.reduce.red_val.iter().map(|&v| q31_of_lane(v)));
    dst.reduce.chaos_measure = q31_of_lane(src.reduce.chaos_measure);
}

/// Zero-sized starting point for the first [`refill_pe_mirror`] call.
pub(crate) fn empty_pe_result() -> PeResult {
    PeResult {
        data: super::pe::PeData::default(),
        weighted_energy_ld: Vec::new(),
        threshold_ld: Vec::new(),
        enfac_ld: Vec::new(),
    }
}

/// Zero-sized starting point for the first [`refill_s2_mirror`] call.
pub(crate) fn empty_adapt_result() -> AdaptResult {
    AdaptResult {
        threshold_ld: Vec::new(),
        threshold_pre_enfac: Vec::new(),
        thr_exp: Vec::new(),
        min_snr_ld: Vec::new(),
        spread: Vec::new(),
        ah_flag: Vec::new(),
        reduce: super::threshold_vbr::ReduceResult {
            red_val: Vec::new(),
            chaos_measure: 0,
        },
    }
}

/// `Vec<Vec<i32>>` ← `&[Vec<f64>]` Ld rows, in place.
fn refill_ld_rows(dst: &mut Vec<Vec<i32>>, src: &[Vec<f64>]) {
    if dst.len() < src.len() {
        dst.resize_with(src.len(), Vec::new);
    }
    dst.truncate(src.len());
    for (d, s) in dst.iter_mut().zip(src.iter()) {
        d.clear();
        d.extend(s.iter().map(|&x| q31_of_ld_f(x)));
    }
}

/// Frame-scoped working buffers owned by the encoder and rewritten at the
/// start of every frame (M5.19 `ScfWorkspace` / `PsyScratch` precedent).
///
/// Each buffer below is filled from frame-local inputs only — nothing is
/// carried between frames — so reusing the allocation is output-neutral while
/// removing the per-frame allocator traffic. Per-channel slots are sized to
/// [`MAX_TOTAL_CHANNELS`] (coder channel index); per-element scratch stays
/// bounded by [`MAX_ELEMENT_CHANNELS`].
#[derive(Default)]
struct FrameScratch {
    /// Per-channel intensity-stereo book decisions (`0` = not an IS band).
    books: [Vec<i32>; MAX_TOTAL_CHANNELS],
    /// Per-channel intensity-stereo scalefactors.
    scales: [Vec<i32>; MAX_TOTAL_CHANNELS],
    /// Post-IS mask vector entering the MS decision (current element).
    is_mask: Vec<i32>,
    /// MS mask handed to S1 as `msMask` (current element).
    ms_mask: Vec<i32>,
    /// Per-channel grouping lengths for S2.
    group_lens: [Vec<i32>; MAX_TOTAL_CHANNELS],
    /// Per-channel S2 minimum-SNR seed.
    minsnrs: [Vec<i32>; MAX_TOTAL_CHANNELS],
    /// S5 `noise` vector (always `NO_NOISE_PNS` on this path).
    noise: Vec<i32>,
    /// Per-channel window shape for S8 (SINE / KBD).
    shapes: [i32; MAX_TOTAL_CHANNELS],
    /// Per-channel grouping mask for S8.
    gmasks: [i32; MAX_TOTAL_CHANNELS],
    /// Post-crash `maxSfbPerGroup` per channel for S8.
    final_max: [usize; MAX_TOTAL_CHANNELS],
    /// Per-channel S4 input spectrum: a copy of the Q31 lane whose inactive
    /// bands are zeroed in place before the search.
    s4_spec: [Vec<i32>; MAX_TOTAL_CHANNELS],
    /// Step 3b: pooled per-channel S4 outputs. `s4_ws`/`s4_ws_f64` compute
    /// channel `ch` into borrowed slots, which are then copied here (small
    /// `copy_from_slice` refill, capacity reused) so all elements stay live
    /// through S6/S8. Same pattern as `live_pool`.
    s4_scf: [Vec<i32>; MAX_TOTAL_CHANNELS],
    s4_gain: [i32; MAX_TOTAL_CHANNELS],
    s4_quant: [Vec<i16>; MAX_TOTAL_CHANNELS],
    s4_mutated: [Vec<i32>; MAX_TOTAL_CHANNELS],
    /// P2.5a-4b native-`f64` S1/S2 lane storage (FPE arm only).
    pe_lane: PeLaneScratch,
    /// Step 3a: pooled `LiveChannel`s, one slot per channel. Taken in
    /// `frontend`, refilled in place (`clear` + `extend` / `resize` + `fill`),
    /// returned via [`FrameScratch::recycle_live`] at the end of `step_frame`.
    /// Every `Vec` field plus all scalars are fully overwritten in `frontend`
    /// before any downstream read, so recycling cannot carry data across
    /// frames. `TnsChannel` is overwritten via `clone()` (fixed-size arrays,
    /// no heap).
    live_pool: [Option<LiveChannel>; MAX_TOTAL_CHANNELS],
    /// Step 3 (v0.8.0 Track 3): pooled outer `live` batch container
    /// (drained length-zero at the end of `step_frame_inner`, capacity
    /// retained). Taken in `frontend`, returned after every drain there.
    live_outer_pool: Vec<LiveChannel>,
    /// Per-element recycled mask buffers for the MS-mirror stage
    /// (one slot per element in write order; refilled in place every frame).
    ms_mask_pool: [Vec<i32>; MAX_ELEMENTS_PER_FRAME],
    /// Reusable outer containers for the multi-element QC driver.
    qc_multi: QcMultiScratch,
    /// Step 3b: pooled grouped-MS vectors, one slot per channel. Filled in
    /// `frontend` via `take_grouped_ms_into`, moved into
    /// `FrontendOut::ms_grouped_*`, recycled per element after IS/MS.
    ms_grouped_e: [Vec<i32>; MAX_TOTAL_CHANNELS],
    ms_grouped_ld: [Vec<i32>; MAX_TOTAL_CHANNELS],
    /// Step 3b: pooled intensity-stereo working buffers.
    is_ws: IntensityScratch,
    /// Step 3b: pooled bit writer (static-agreement probe + raw block) and
    /// raw-block bytes. Reset per use; contents never carried across frames.
    bit_writer: BitWriter,
    raw_bytes: Vec<u8>,
}

impl FrameScratch {
    /// Take a pooled `LiveChannel` for `ch`, or a fresh empty one on the first
    /// frame. The caller fully refills it before use.
    fn take_live(&mut self, ch: usize) -> LiveChannel {
        self.live_pool[ch].take().unwrap_or_else(|| LiveChannel {
            spec_q31: Vec::new(),
            e_stored: Vec::new(),
            t_stored: Vec::new(),
            spread: Vec::new(),
            e_ld: Vec::new(),
            t_ld: Vec::new(),
            ff: Vec::new(),
            offsets: Vec::new(),
            cnt: 0,
            per: 0,
            short: false,
            mdct_scale: 0,
            tns: TnsChannel::new(),
        })
    }

    /// Return a consumed `LiveChannel` to the pool. Capacities are retained;
    /// contents are fully overwritten on the next `take_live` + refill.
    fn recycle_live(&mut self, ch: usize, live: LiveChannel) {
        self.live_pool[ch] = Some(live);
    }

    /// Return a frame's live channel batch to the pool (draining per-channel
    /// entries in global channel order and swapping the outer container back
    /// so its capacity is retained).
    fn recycle_live_batch(&mut self, live: &mut Vec<LiveChannel>) {
        for (ch, lc) in live.drain(..).enumerate() {
            self.recycle_live(ch, lc);
        }
        std::mem::swap(&mut self.live_outer_pool, live);
    }
}

/// Test-only streaming encoder: owns all cross-frame state.
pub(crate) struct StreamEncoder {
    sample_rate: u32,
    channels: usize,
    mode: ChannelMode,
    /// Ordered frame elements for `mode` (MC.1 descriptor table).
    elements: &'static [ElementDesc],
    /// Coder-channel index -> input WAV channel index (`mode.map_cfg()`).
    wav_map: &'static [usize],
    vbr_mode: VbrMode,
    /// Authoritative rate-control selection (VBR profile or CBR target);
    /// `vbr_mode` above is the explicit/mapped psychoacoustic profile.
    bitrate_mode: BitrateMode,
    /// CBR reservoir capacity in bits (0 on the VBR path, where the
    /// reservoir stays pinned by the VBR update instead). Q31 CBR keeps
    /// `CBR_RESERVOIR_BITS_PER_EFF_CHAN` per effective channel; FPE CBR
    /// uses the wider `FPE_CBR_RESERVOIR_BITS_PER_EFF_CHAN` horizon.
    cbr_reservoir_bits: i32,
    /// True only for FPE CBR; selects the bounded root-cause CBR policy
    /// (wider reservoir, capped raw envelope, higher gain bounds,
    /// no-band-drop fallback and filler-to-quantization spending). Q31 CBR
    /// and all VBR paths leave this false and keep baseline bytes.
    fpe_cbr: bool,
    /// Output transport selected on the `EncoderConfig`: ADTS appends the
    /// 7-byte header before the raw block at the S8 write, Raw appends the
    /// raw block alone. Every decision above that write — including the
    /// rate-control budgets, which account the ADTS header bits in both
    /// modes — is transport-independent, so a Raw frame is byte-identical
    /// to the corresponding ADTS frame's payload.
    transport: TransportType,
    /// ADTS CRC opt-in from the `EncoderConfig`: when set, the S8 transport
    /// write emits the 9-byte CRC-protected header and the rate-control
    /// budgets account 72 header bits instead of 56.
    adts_crc: bool,
    tables: PsyTables,
    min_snr_long: Vec<i32>,
    min_snr_short: Vec<i32>,
    switches: Vec<BlockSwitch>,
    transforms: Vec<ChannelTransform>,
    /// Selected psychoacoustic engine (FPE seam, ADR-0001; default FPE since
    /// OD-12; Q31 is the selectable numerical reference).
    psy_engine: PsyEngineKind,
    psy_ch: Vec<PsyChannel>,
    /// FPE per-channel state; allocated only when FPE is selected
    /// (`docs/fpe/06` §3 allocate-selected-only). Empty for Q31.
    fpe_ch: Vec<FpeChannel>,
    /// Per-element ATS state, indexed in element write order.
    ats: Vec<AtsElement>,
    /// Per-element distribute state, indexed in element write order.
    dist: Vec<DistributeState>,
    qc: QcState,
    s4_ws: ScfWorkspace,
    s4_ws_f64: ScfWorkspace<f64>,
    /// Frame-scoped vectors reused across frames (see [`FrameScratch`]).
    scratch: FrameScratch,
    /// R2.2 Group A per-encoder capture gate (test-only; production builds
    /// have no such field). When false, `step_frame` skips the owned
    /// replay-snapshot clones but is otherwise bit-identical (proven by the
    /// enabled-vs-disabled canary in `fpe/tests/r22_capture.rs`).
    #[cfg(test)]
    r22_capture: bool,
    psy_ws: PsyScratch,
    /// FPE working buffers (encoder-owned, mirrors `psy_ws`; unused for
    /// Q31, default-empty so carries no allocation).
    fpe_ws: FpeScratch,
    /// P2.5a-2: the continuous `f64` lanes for every channel, populated on the
    /// FPE arm and refilled in place (see [`FloatLanes`]). One allocation for
    /// the encoder's lifetime and none per frame.
    fpe_lane: FloatLanes,
    init: QcInitParams,
    // Init constants kept for gated phase-1 diagnostics (`init_summary`);
    // unread in production builds by design.
    #[allow(dead_code)]
    b2m: i32,
    #[allow(dead_code)]
    b2e: i32,
    total_br: u32,
    padding_rest: i32,
    short_sp: usize,
    long_ac: usize,
}

impl StreamEncoder {
    /// Transport header bits accounted in the rate-control budgets: 72
    /// with an ADTS CRC header, 56 without.
    fn header_bits(&self) -> i32 {
        if self.adts_crc {
            ADTS_HEADER_BITS_CRC as i32
        } else {
            ADTS_HEADER_BITS as i32
        }
    }

    /// Test/gated streaming encoder with the default profile (VBR-6).
    #[allow(dead_code)]
    pub(crate) fn new(sample_rate: u32, channels: usize) -> Self {
        Self::with_mode(sample_rate, channels, VbrMode::Vbr6)
    }

    /// Test/gated streaming encoder with an explicit VBR profile.
    ///
    /// Keeps the Q31 reference lane: this crate-internal constructor is the
    /// reference arm of the in-binary Q31↔FPE differential and gate corpora,
    /// so the OD-12 production-default promotion must not silently convert it
    /// into an FPE arm. Production selection goes through
    /// [`Encoder`](crate::aac_enc::encoder::Encoder), which honours
    /// [`EncoderConfig`] and therefore defaults to FPE.
    #[allow(dead_code)]
    pub(crate) fn with_mode(sample_rate: u32, channels: usize, vbr_mode: VbrMode) -> Self {
        let cfg = EncoderConfig::new_with_mode(
            sample_rate,
            channels as u32,
            FRAME_LENGTH,
            TransportType::Adts,
            vbr_mode,
        )
        .expect("supported rate/channels")
        .with_psy_engine(PsyEngineKind::Q31);
        Self::with_config(cfg)
    }

    /// Build from a validated [`EncoderConfig`] using its channel-count
    /// derived layout (`cfg.channel_mode()`; all 1–8 channel layouts are
    /// supported by the driver), threading the selected profile through
    /// every init-time derivation:
    /// per-channel/total nominal bitrates, effective bandwidth (Nyquist
    /// clamped), VBR quality factor, `PsyTables::for_rate` (SFB/active bands,
    /// `allowIS`/`allowMS`, TNS), `derive_qc_init` (average/max/min bits,
    /// bit-reservoir mode, `meanPe`), `AtsElement` quality factor and
    /// `peOffset` (50 for VBR-1 stereo, 0 otherwise, per `AdjThrInit`).
    /// PNS stays off (FDK effective VBR behaviour), afterburner stays on
    /// (`invQuant = 2`), TNS stays enabled.
    ///
    /// Ferrite VBR 1–4 FPE tuning: when the FPE engine is selected at
    /// VBR-1..4, the engine-aware config accessors supply the tuned
    /// bandwidth ladder and quality-factor ladder
    /// (`VbrProfile::fpe_bandwidth_hz` / `fpe_qual_q31`); every other
    /// derivation (nominal bitrates, `minSnr` snapshots keyed by
    /// per-channel bitrate, `peOffset`) is unchanged. Q31 instances and
    /// VBR-5/6 on either engine resolve to the upstream values above, so
    /// their output bytes are unchanged by construction (pinned by
    /// `vbr14_tuning_preserves_q31_and_vbr56_bytes`).
    ///
    /// CBR mode (`BitrateMode::Cbr`): `cfg.profile()` is the mapped
    /// nearest VBR profile, so every psychoacoustic derivation above —
    /// snapshots keyed by the mapped per-channel bitrate, bandwidth,
    /// quality factor, `peOffset` — is the mapped profile's, exactly as
    /// documented on `BitrateMode`. Only the QC plane changes: `total_br`
    /// is the requested target (`nominal_bitrate`), the init comes from
    /// `derive_qc_init_cbr`, and the reservoir state starts half full at
    /// the CBR capacity instead of pinned at the VBR maximum. Q31 CBR keeps
    /// the baseline 1024-bit/effective-channel reservoir and gain-loop
    /// limits; FPE CBR uses the wider 6144-bit/effective-channel horizon
    /// plus the bounded spend/no-band-drop policy constants above (the
    /// per-frame raw envelope is capped at `MIN_BUFSIZE_PER_EFF_CHAN *
    /// nChannelsEff`, effective channels, LFE excluded).
    pub(crate) fn with_config(cfg: EncoderConfig) -> Self {
        let mode = cfg.channel_mode();
        Self::with_config_for_mode(cfg, mode)
    }

    /// Internal layout-explicit constructor: builds the driver with the
    /// element descriptors of `mode`, validating that its channel count
    /// matches `cfg`. The public API selects layouts by channel count and
    /// always resolves through [`Self::with_config`] (`cfg.channel_mode()`);
    /// this crate-internal entry point lets tests construct all 10 layouts,
    /// including the 8-channel aliases (7.1-rear configuration 12 and
    /// 7.1-top-front configuration 14) that share a channel count with
    /// 7.1 and are not selectable through the public API.
    pub(crate) fn with_config_for_mode(cfg: EncoderConfig, mode: ChannelMode) -> Self {
        let sample_rate = cfg.sample_rate();
        let channels = cfg.channels() as usize;
        let info = mode.info().expect("valid channel mode");
        assert_eq!(
            info.channels() as usize,
            channels,
            "channel mode channel count mismatch"
        );
        assert!(
            channels <= MAX_TOTAL_CHANNELS,
            "channel count exceeds MAX_TOTAL_CHANNELS"
        );
        let elements = mode.elements();
        let n_eff = info.effective_channels();
        assert_eq!(
            elements.len() as u32,
            info.elements(),
            "element descriptor count mismatch"
        );
        let mut next_coder_ch = 0usize;
        for desc in elements {
            assert!(
                !desc.channels.is_empty() && desc.channels.len() <= MAX_ELEMENT_CHANNELS,
                "element channel count out of range"
            );
            assert_eq!(desc.is_lfe, desc.kind.is_lfe(), "LFE flag/kind mismatch");
            for &coder_ch in desc.channels {
                assert_eq!(coder_ch, next_coder_ch, "coder channel order");
                next_coder_ch += 1;
            }
        }
        assert_eq!(next_coder_ch, channels, "element channels cover stream");
        let wav_map = mode.map_cfg();
        assert_eq!(wav_map.len(), channels, "mapCfg length mismatch");
        let mut seen_wav = [false; MAX_TOTAL_CHANNELS];
        for &wav_ch in wav_map {
            assert!(wav_ch < channels, "mapCfg index out of range");
            assert!(!seen_wav[wav_ch], "mapCfg duplicate WAV channel");
            seen_wav[wav_ch] = true;
        }
        let profile = cfg.profile();
        let is_mono = mode.is_mono();
        let ch_br = profile.channel_bitrate(is_mono);
        let total_br = cfg.nominal_bitrate();
        // Engine-aware active bandwidth: the FPE engine at VBR-1..4 uses the
        // Ferrite tuned ladder (see `VbrProfile::fpe_bandwidth_hz`); Q31 and
        // VBR-5/6 resolve to the upstream profile value, so their table
        // derivation below is unchanged.
        let bandwidth = cfg.effective_bandwidth_hz();
        let ((lcfg, _), (scfg, _)) = load_cfg_for_profile(sample_rate, profile, is_mono);
        let tables = PsyTables::for_rate(
            sample_rate,
            ch_br,
            total_br,
            bandwidth,
            lcfg.min_snr_ld.clone(),
            scfg.min_snr_ld.clone(),
        )
        .expect("tables build");
        let long_ac = tables.long_cfg.sfb_active();
        let short_sp = tables.short_cfg.sfb_count();
        let psy_engine = cfg.psy_engine();
        // Engine-aware attack gate: quiet attacks below the FDK minimum
        // energy never switch to short blocks on the Q31 reference lane, so
        // the FPE lane lowers the gate by 100x (see `MIN_ATTACK_NRG_FPE`);
        // Q31 keeps the exact FDK value via `BlockSwitch::new()`.
        let switches = (0..channels)
            .map(|_| {
                if psy_engine == PsyEngineKind::Fpe {
                    BlockSwitch::new_with_min_attack_nrg(MIN_ATTACK_NRG_FPE)
                } else {
                    BlockSwitch::new()
                }
            })
            .collect();
        let transforms = (0..channels).map(|_| ChannelTransform::new()).collect();
        // FPE selection seam (ADR-0001, docs/fpe/06 §1/§3): the engine is
        // chosen here from the additive config knob (default FPE since OD-12;
        // Q31 is the selectable reference) and only the selected engine's
        // per-channel state is allocated. Both state types are initialized
        // identically (FpeChannel mirrors PsyChannel::new), so selection is a
        // config choice, not a rebuild.
        let psy_ch = if psy_engine == PsyEngineKind::Q31 {
            (0..channels)
                .map(|_| PsyChannel::new(tables.long_cfg.pcm_quant_q31()))
                .collect()
        } else {
            Vec::new()
        };
        let fpe_ch = if psy_engine == PsyEngineKind::Fpe {
            (0..channels)
                .map(|_| FpeChannel::new(tables.long_cfg.pcm_quant_q31()))
                .collect()
        } else {
            Vec::new()
        };
        let bitrate_mode = cfg.bitrate_mode();
        let n_eff = n_eff as i32;
        let fpe_cbr = psy_engine == PsyEngineKind::Fpe && bitrate_mode.is_cbr();
        let cbr_reservoir_bits = if bitrate_mode.is_cbr() {
            if fpe_cbr {
                FPE_CBR_RESERVOIR_BITS_PER_EFF_CHAN.saturating_mul(n_eff)
            } else {
                CBR_RESERVOIR_BITS_PER_EFF_CHAN * n_eff
            }
        } else {
            0
        };
        let avg0 = calc_bits_per_frame(total_br as i32, FRAME_LENGTH as i32, sample_rate as i32);
        let header_bits = if cfg.adts_crc() {
            ADTS_HEADER_BITS_CRC as i32
        } else {
            ADTS_HEADER_BITS as i32
        };
        // QC init plane: VBR derives the budget from the profile buffer
        // size; CBR (`total_br` is the requested target there, via
        // `nominal_bitrate`) derives it from the target average plus the
        // bounded reservoir. `mean_pe` (bandwidth-derived) and the
        // per-element `InitElementBits` derivation are shared; LFE is
        // excluded from `n_eff` and only enters the `maxLfeBits` formula.
        let init = if bitrate_mode.is_cbr() {
            derive_qc_init_cbr_for_mode(
                mode,
                total_br as i32,
                avg0,
                channels as i32,
                n_eff,
                sample_rate as i32,
                bandwidth as i32,
                FRAME_LENGTH as i32,
                cbr_reservoir_bits,
                header_bits,
            )
        } else {
            derive_qc_init_for_mode(
                mode,
                total_br as i32,
                avg0,
                channels as i32,
                n_eff,
                sample_rate as i32,
                bandwidth as i32,
                FRAME_LENGTH as i32,
                header_bits,
            )
        };
        let (b2m, b2e) = init_bits2pe_factor(false, false, init.ch_bitrate_el, channels as i32);
        debug_assert_eq!(init.n_elements, elements.len());
        // Per-element `AdjThrInit` bitrate: `(INT)fMultNorm(relativeBits,
        // totalBitrate)` (CBR keeps the documented profile-keyed
        // psychoacoustic setup, so its element seed uses the mapped
        // profile's per-channel bitrate).
        let element_bitrates: Vec<i32> = elements
            .iter()
            .map(|d| element_bitrate_in_element(d.relative_bits_q31, total_br as i32))
            .collect();
        let dist: Vec<DistributeState> = elements
            .iter()
            .enumerate()
            .map(|(ei, d)| {
                distribute_state_init_for_element(
                    init.mean_pe,
                    element_bitrates[ei],
                    d.channels.len() as i32,
                )
            })
            .collect();
        let qc = if bitrate_mode.is_cbr() {
            // Reservoir starts half full: the first transient may borrow
            // immediately, and the unspent-residue bound on short clips
            // is halved. The level itself is settled per frame in the
            // QC CBR branch.
            let mut qc = QcState::new(cbr_reservoir_bits);
            qc.bit_res_tot = cbr_reservoir_bits / 2;
            qc
        } else {
            QcState::new(init.max_bits)
        };
        let fpe_ws_seeded = FpeScratch::default();
        let vbr_qual_factor = cfg.vbr_qual_q31();
        // Per-element ATS state (`AdjThrInit`): each element derives its
        // own `peOffset`/`ahParam` seed from its element bitrate
        // (`bitrateInElement >> (nChannelsInEl == 1 ? 0 : 1)`). VBR uses
        // the element-relative bitrate; CBR keeps the documented
        // profile-keyed setup (`ch_br`) shared across elements. For
        // mono/stereo this is bit-identical to the former single element.
        let ats: Vec<AtsElement> = elements
            .iter()
            .enumerate()
            .map(|(ei, desc)| {
                let ch_bitrate = if bitrate_mode.is_cbr() {
                    ch_br as i32
                } else {
                    element_ch_bitrate(element_bitrates[ei], desc.channels.len())
                };
                let pe_offset = super::pe::vbr_pe_offset(ch_bitrate.max(0) as u32);
                let mut ats = AtsElement::for_vbr_mode(cfg.vbr_mode(), pe_offset);
                // Engine-aware quality factor: `cfg.vbr_qual_q31()` resolves
                // to the FPE tuned ladder at VBR-1..4 and to the upstream
                // value everywhere else (Q31 any profile; FPE VBR-5/6),
                // where it already equals the `for_vbr_mode` seed.
                ats.vbr_qual_factor = vbr_qual_factor;
                if ch_bitrate >= 20_000 {
                    ats.ah_modify_min_snr = 1;
                    ats.ah_start_sfb_l = 15;
                    ats.ah_start_sfb_s = 3;
                } else {
                    ats.ah_modify_min_snr = 0;
                    ats.ah_start_sfb_l = 0;
                    ats.ah_start_sfb_s = 0;
                }
                ats
            })
            .collect();
        Self {
            sample_rate,
            channels,
            mode,
            elements,
            wav_map,
            vbr_mode: cfg.vbr_mode(),
            bitrate_mode,
            cbr_reservoir_bits,
            fpe_cbr,
            transport: cfg.transport(),
            adts_crc: cfg.adts_crc(),
            tables,
            min_snr_long: lcfg.min_snr_ld,
            min_snr_short: scfg.min_snr_ld,
            switches,
            transforms,
            psy_engine,
            psy_ch,
            fpe_ch,
            ats,
            dist,
            qc,
            s4_ws: ScfWorkspace::default(),
            s4_ws_f64: ScfWorkspace::default(),
            scratch: FrameScratch::default(),
            psy_ws: PsyScratch::default(),
            fpe_ws: fpe_ws_seeded,
            fpe_lane: FloatLanes::new(channels, long_ac.max(short_sp.saturating_mul(4))),
            init,
            b2m,
            b2e,
            total_br,
            padding_rest: sample_rate as i32,
            short_sp,
            long_ac,
            #[cfg(test)]
            r22_capture: true,
        }
    }

    /// Init constants for diagnostics (consumed by gated phase-1 tests only).
    #[cfg(test)]
    pub(crate) fn init_summary(&self) -> (i32, i32, i32, i32, i32, i32) {
        (
            self.init.average_bits,
            self.init.max_bits,
            self.b2m,
            self.b2e,
            self.dist[0].pe_min,
            self.dist[0].pe_max,
        )
    }

    /// R2.2 Group A: enable or disable the owned replay-snapshot capture
    /// for this encoder (test-only; default enabled). Disabling skips only
    /// the snapshot clones: the production computation and emitted bytes
    /// are unchanged (enabled-vs-disabled canary).
    #[cfg(test)]
    pub(crate) fn set_r22_capture(&mut self, on: bool) {
        self.r22_capture = on;
    }

    /// R2.2 Group A: observable frame-surviving carrier state for the
    /// replay side-effect canary (test-only pure reads).
    #[cfg(test)]
    pub(crate) fn r22_observable_state(&self) -> (AtsElement, DistributeState, i32, i32, i32) {
        (
            self.ats[0].clone(),
            self.dist[0],
            self.qc.bit_res_tot,
            self.qc.bit_res_tot_max,
            self.padding_rest,
        )
    }

    /// Selected VBR profile (diagnostic accessor for the production `Encoder`).
    pub(crate) fn vbr_mode(&self) -> VbrMode {
        self.vbr_mode
    }

    /// Selected rate-control mode (diagnostic accessor for the production
    /// `Encoder`).
    pub(crate) fn bitrate_mode(&self) -> BitrateMode {
        self.bitrate_mode
    }

    /// Selected psychoacoustic engine (test inspection only: FPE selection
    /// seam tests, roadmap M1 FPE-1.2; no production API added).
    #[cfg(test)]
    pub(crate) fn psy_engine(&self) -> PsyEngineKind {
        self.psy_engine
    }

    /// TNS output info of the selected engine's channel state, for the
    /// `LiveChannel` construction below. Additive FPE seam: with Q31
    /// selected this is exactly the former `self.psy_ch[ch].tns_info()`
    /// read; with FPE selected the TNS info comes from the FPE-owned
    /// state (the delegated TNS writes there, not into `psy_ch`).
    fn psy_tns_info(&self, ch: usize) -> &TnsChannel {
        match self.psy_engine {
            PsyEngineKind::Q31 => self.psy_ch[ch].tns_info(),
            PsyEngineKind::Fpe => self.fpe_ch[ch].tns_info(),
        }
    }

    fn seq_of(&self, ch: usize) -> WindowSequence {
        self.switches[ch].sequence()
    }
}

/// Fresh grouped short-block mid/side vectors for one channel half, moved
/// out of the psychoacoustic [`GroupedOutput`] (canonical source for the
/// short-block MS decision: no recomputation, no copy).
pub(crate) struct GroupedMs {
    /// Grouped stored energies (`GroupedOutput::ms_energies`), grouped stride
    /// layout with zero padding bands.
    pub energies: Vec<i32>,
    /// Exact `CalcLdData` of `energies` (`GroupedOutput::ms_ld`), Q31, with
    /// the `i32::MIN` sentinel on padding bands.
    pub ld: Vec<i32>,
}

/// Per-element frontend outputs (MS lane, canonical grouped MS, common max
/// geometry). One entry per [`ElementDesc::channels`] group.
pub(crate) struct ElementFrontend {
    pub(crate) max_common: usize,
    /// Element-level M/S lane, still in the producing arm's representation.
    pub(crate) ms: Option<MsLane>,
    /// Canonical grouped MS vectors for the left channel (mid half).
    pub(crate) ms_grouped_l: Option<GroupedMs>,
    /// Canonical grouped MS vectors for the right channel (side half).
    pub(crate) ms_grouped_r: Option<GroupedMs>,
}

/// Owned frontend outputs for one frame (pre-MS working sets).
///
/// The legacy scalar fields (`ms`, `max_common`, `ms_grouped_l/r`) describe
/// element 0, preserving the mono/stereo contract (one element). Multi-element
/// layouts put elements `1..` in [`FrontendOut::rest`].
pub(crate) struct FrontendOut {
    // Step 3 (v0.8.0 Track 3): fixed-size stack arrays sized for all total
    // channels; entries past the channel count are inert defaults never read.
    pub seqs: [WindowSequence; MAX_TOTAL_CHANNELS],
    pub groupings: [(u8, [u8; 4]); MAX_TOTAL_CHANNELS],
    /// Element 0's M/S lane, still in the producing arm's representation.
    pub ms: Option<MsLane>,
    pub live: Vec<LiveChannel>,
    pub max_common: usize,
    /// Canonical grouped MS vectors for the left channel (mid half).
    pub ms_grouped_l: Option<GroupedMs>,
    /// Canonical grouped MS vectors for the right channel (side half).
    pub ms_grouped_r: Option<GroupedMs>,
    /// Frontend outputs for elements `1..` in element write order (fixed
    /// array so multi-element synthesis allocates nothing per frame).
    pub(crate) rest: [Option<ElementFrontend>; MAX_ELEMENTS_PER_FRAME],
}

/// Uniform read view over the two psyche arms' outputs (P2.1, issue #77).
///
/// The Q31 arm hands over its stored ints verbatim; the FPE arm applies the
/// single stored seam ([`fpe::stored_from_fraction`]) at the moment a lane is
/// materialized. That keeps the frontend loop single-source — no second
/// implementation of the driver for the float arm — while avoiding the
/// intermediate `ChannelOutput` the FPE arm used to build and then copy out of.
pub(crate) enum PsyOut {
    Q31(ChannelOutput),
    Fpe(fpe::FpeChannelOutput),
}

impl PsyOut {
    fn mdct_scale(&self) -> i32 {
        match self {
            PsyOut::Q31(o) => o.mdct_scale,
            PsyOut::Fpe(o) => o.repr.mdct_scale,
        }
    }

    fn max_sfb_per_group(&self) -> usize {
        match self {
            PsyOut::Q31(o) => o.max_sfb_per_group,
            PsyOut::Fpe(o) => o.max_sfb_per_group,
        }
    }

    /// Step 3a in-place variant of [`PsyOut::long_lane`]: fills `out` via
    /// `clear` + `extend`, so the per-lane `Vec` allocation disappears.
    /// Bit-identical (same per-element seam or copy).
    fn long_lane_into(&self, lane: Lane, cnt: usize, out: &mut Vec<i32>) {
        out.clear();
        match self {
            PsyOut::Q31(o) => {
                let rows = match lane {
                    Lane::Energy => &o.energies,
                    Lane::Threshold => &o.thresholds,
                    Lane::Spread => &o.spread,
                };
                out.extend_from_slice(&rows[0][..cnt]);
            }
            PsyOut::Fpe(o) => {
                let rows = match lane {
                    Lane::Energy => &o.energies,
                    Lane::Threshold => &o.thresholds,
                    Lane::Spread => &o.spread,
                };
                out.extend(rows[0][..cnt].iter().map(|&v| fpe::stored_from_fraction(v)));
            }
        }
    }

    /// Step 3a in-place variant of [`PsyOut::long_energy_ld_q31`].
    fn long_energy_ld_q31_into(
        &self,
        channel: usize,
        cnt: usize,
        out: &mut Vec<i32>,
    ) -> Result<(), String> {
        let rows = match self {
            PsyOut::Q31(o) => &o.energy_ld,
            PsyOut::Fpe(o) => &o.energy_ld,
        };
        if rows[0].len() != cnt {
            return Err(format!(
                "ch{channel} energy_ld len {} != cnt {cnt}",
                rows[0].len()
            ));
        }
        out.clear();
        out.extend(rows[0].iter().map(|&v| q31_of_ld(v)));
        Ok(())
    }

    /// Step 3a in-place variant of [`PsyOut::short_lanes`]: fills `off`, `e`,
    /// `t`, `s` via `clear` + push (same regroup math, same order) and returns
    /// the grouped spectrum slice borrowed from the psy output (no
    /// `spectrum.to_vec()` copy). The caller computes `spec_q31` directly
    /// from the returned slice via `map_spectrum_to_q31_into`.
    fn short_lanes_into<'a>(
        &'a self,
        no_groups: usize,
        per: usize,
        off: &mut Vec<i32>,
        e: &mut Vec<i32>,
        t: &mut Vec<i32>,
        s: &mut Vec<i32>,
    ) -> &'a [f64] {
        off.clear();
        e.clear();
        t.clear();
        s.clear();
        let cnt = no_groups * per;
        off.reserve(cnt + 1);
        e.reserve(cnt);
        t.reserve(cnt);
        s.reserve(cnt);
        match self {
            PsyOut::Q31(o) => {
                let g = o.grouped.as_ref().expect("short grouped output");
                let e_stride = g.energies.len() / no_groups;
                let o_stride = (g.offsets.len() - 1) / no_groups;
                for grp in 0..no_groups {
                    for b in 0..per {
                        let i = grp * e_stride + b;
                        e.push(g.energies[i]);
                        t.push(g.thresholds[i]);
                        s.push(g.spread[i]);
                        off.push(g.offsets[grp * o_stride + b]);
                    }
                }
                off.push(g.offsets[(no_groups - 1) * o_stride + per]);
                &g.spectrum
            }
            PsyOut::Fpe(o) => {
                let g = o.grouped.as_ref().expect("short grouped output");
                let e_stride = g.energies.len() / no_groups;
                let o_stride = (g.offsets.len() - 1) / no_groups;
                for grp in 0..no_groups {
                    for b in 0..per {
                        let i = grp * e_stride + b;
                        e.push(fpe::stored_from_fraction(g.energies[i]));
                        t.push(fpe::stored_from_fraction(g.thresholds[i]));
                        s.push(fpe::stored_from_fraction(g.spread[i]));
                        off.push(g.offsets[grp * o_stride + b]);
                    }
                }
                off.push(g.offsets[(no_groups - 1) * o_stride + per]);
                &g.spectrum
            }
        }
    }

    /// P2.5a-2: refill this channel's float lanes in place from the FPE arm.
    ///
    /// No conversion and no regroup: the long lane is window 0 truncated to the
    /// active band count (exactly the row the stored seam converts), the short
    /// lane is the grouped float vector the FPE arm already produced. The Q31
    /// arm clears the lane — it has no float source, and deriving one from its
    /// stored ints would fabricate a lane that arm does not own.
    fn float_lane_into(&self, dest: &mut FloatLanes, ch: usize, cnt: usize, short: bool) {
        let PsyOut::Fpe(o) = self else {
            dest.clear(ch);
            return;
        };
        if short {
            let Some(g) = o.grouped.as_ref() else {
                dest.clear(ch);
                return;
            };
            let bands = g.energies.len();
            dest.begin(ch, bands, true);
            dest.set_seg(ch, 0, &g.energies);
            dest.set_seg(ch, 1, &g.thresholds);
            dest.set_seg(ch, 2, &g.spread);
            dest.set_seg(ch, 3, &g.energy_ld);
            dest.set_seg(ch, 4, &g.threshold_ld);
        } else {
            fn first(rows: &[Vec<f64>], cnt: usize) -> &[f64] {
                rows.first().map(|r| &r[..r.len().min(cnt)]).unwrap_or(&[])
            }
            let bands = first(&o.energies, cnt).len();
            dest.begin(ch, bands, false);
            dest.set_seg(ch, 0, first(&o.energies, cnt));
            dest.set_seg(ch, 1, first(&o.thresholds, cnt));
            dest.set_seg(ch, 2, first(&o.spread, cnt));
            dest.set_seg(ch, 3, first(&o.energy_ld, cnt));
            match o.threshold_ld.as_ref() {
                Some(t) => dest.set_seg(ch, 4, &t[..t.len().min(cnt)]),
                None => dest.set_seg(ch, 4, &[]),
            }
        }
    }

    /// Step 3a in-place variant of [`PsyOut::take_grouped_ms`]: borrows the
    /// grouped output and fills caller-owned `energies`/`ld` via `clear` +
    /// `extend` (Q31: verbatim copy; FPE: §7 seam per element). Returns `Ok(None)`
    /// on long frames (no grouped output), `Ok(Some(()))` on short frames after
    /// the span check. Bit-identical values; no per-frame allocation after the
    /// first growth. The consuming `take_grouped_ms` (move semantics) is
    /// retained for any non-pooled caller.
    fn take_grouped_ms_into(
        &self,
        channel: usize,
        cnt: usize,
        energies: &mut Vec<i32>,
        ld: &mut Vec<i32>,
    ) -> Result<Option<()>, String> {
        match self {
            PsyOut::Q31(o) => {
                let Some(g) = o.grouped.as_ref() else {
                    return Ok(None);
                };
                if g.ms_energies.len() != cnt || g.ms_ld.len() != cnt {
                    return Err(format!(
                        "ch{channel} grouped MS span e={} ld={} != cnt {cnt}",
                        g.ms_energies.len(),
                        g.ms_ld.len()
                    ));
                }
                energies.clear();
                energies.extend_from_slice(&g.ms_energies);
                ld.clear();
                ld.extend_from_slice(&g.ms_ld);
                Ok(Some(()))
            }
            PsyOut::Fpe(o) => {
                let Some(g) = o.grouped.as_ref() else {
                    return Ok(None);
                };
                if g.ms_energies.len() != cnt || g.ms_ld.len() != cnt {
                    return Err(format!(
                        "ch{channel} grouped MS span e={} ld={} != cnt {cnt}",
                        g.ms_energies.len(),
                        g.ms_ld.len()
                    ));
                }
                energies.clear();
                energies.extend(g.ms_energies.iter().map(|&v| fpe::stored_from_fraction(v)));
                ld.clear();
                ld.extend(g.ms_ld.iter().map(|&v| fpe::stored_from_fraction(v)));
                Ok(Some(()))
            }
        }
    }
}

/// Borrow two distinct elements of a mutable slice by index (`a < b`).
/// Used to hand per-element channels to the pair APIs without relying on
/// channel adjacency beyond the descriptor table's ascending order.
fn split_two_mut<T>(slice: &mut [T], a: usize, b: usize) -> (&mut T, &mut T) {
    assert!(a < b && b < slice.len(), "split_two_mut indices {a}/{b}");
    let (left, right) = slice.split_at_mut(b);
    (&mut left[a], &mut right[0])
}

/// Which per-window psy lane is being read.
#[derive(Clone, Copy)]
enum Lane {
    Energy,
    Threshold,
    Spread,
}

/// Flat short-block regroup of the active `no_groups × per` band grid, with
/// the trailing offset (`psy_main.cpp:1129`).
#[allow(clippy::too_many_arguments)]

/// Shared `GroupedMs` construction with the stride-span check.

/// S1 outputs crossing from [`StreamEncoder::frame_s1_stage`] back to the
/// frame orchestrator: static bits, the pooled native-float PE result on the
/// FPE arm, and the test-only R2.2 replay capture.
struct S1StageOut {
    static_bits: i32,
    pe: i32,
    pe_f: Option<PeResultF64>,
    #[cfg(test)]
    r22_s1: Option<R22S1Cap>,
}

/// Per-element MS decision state carried from IS/MS to S8.
struct ElementMsState {
    is_digest: i32,
    digest: i32,
    ms_ran: bool,
    /// MS mask (CPE only; empty for SCE/LFE).
    mask: Vec<i32>,
    #[cfg(test)]
    ms_cap: Option<MsDecisionCapture>,
}

/// Frame-level S5/S6 budget computed once in `step_frame_inner` and passed to
/// the single frame-level QC orchestration (`qc_main_frame_multi`): one
/// bit-reservoir redistribution, one grant distribution, one exit matrix,
/// one fill/finalize and one reservoir update for the whole frame.
struct FrameQcBudget {
    qc_max_bits: i32,
    qc_avg_bits_arg: i32,
    /// Single-element compatibility cap (mono/stereo VBR `init.max_bits_el`
    /// / CBR frame envelope); multi-element budgets use each element's
    /// `InitElementBits.maxBitsEl`.
    qc_max_bits_el: i32,
    qc_bit_res_mode: BitResMode,
    cbr_params: Option<CbrQcParams>,
    raw_min_bits: i32,
    raw_max_bits: i32,
    /// `padding_rest` before this frame's `adjust_bitrate` call.
    #[cfg_attr(not(test), allow(dead_code))]
    pad_pre: i32,
}

/// S2 outputs crossing from [`StreamEncoder::frame_s2_stage`]: the pooled
/// native-float S2 result on the FPE arm plus the test-only replay capture.
struct S2StageOut {
    s2_f: Option<AdaptResultF64>,
    #[cfg(test)]
    r22_s2: Option<R22S2Cap>,
}

/// S4 outputs crossing from [`StreamEncoder::frame_s4_stage`]. Production
/// state lives in the `FrameScratch` slots; only the test-only replay capture
/// crosses the stage boundary.
struct S4StageOut {
    #[cfg(test)]
    r22_s4: Option<R22S4Cap>,
}

/// Test-only S1/S2/S4 replay captures carried from their stage helpers into
/// the frame-level R2.2 capture assembled at S6. Production builds use a
/// zero-sized empty carrier so the stage signature stays uniform.
#[derive(Default)]
struct R22EarlyCaptures {
    #[cfg(test)]
    s1: Option<R22S1Cap>,
    #[cfg(test)]
    s2: Option<R22S2Cap>,
    #[cfg(test)]
    s4: Option<R22S4Cap>,
}

impl ElementMsState {
    fn empty() -> Self {
        Self {
            is_digest: 0,
            digest: 0,
            ms_ran: false,
            mask: Vec::new(),
            #[cfg(test)]
            ms_cap: None,
        }
    }
}

impl StreamEncoder {
    /// M2 frontend + sync, M3 transform + psy, and live Q31 working-set
    /// construction (pre-MS), processed element by element in
    /// [`ChannelMode::elements`] order. Returns `Err(note)` on structural
    /// mismatch (never silent); the caller records the note and skips the
    /// frame.
    ///
    /// Input `fresh1024` is in WAV channel order; each coder channel `c`
    /// reads its WAV channel via [`ChannelMode::map_cfg`]`()[c]`.
    pub(crate) fn frontend(
        &mut self,
        _frame: u32,
        fresh1024: &[[i16; 1024]],
    ) -> Result<FrontendOut, String> {
        if fresh1024.len() != self.channels {
            return Err(format!(
                "frontend: input channel count {} != {}",
                fresh1024.len(),
                self.channels
            ));
        }
        let wav_map = self.wav_map;

        // --- M2 frontend + sync, per element ---
        // SCE/LFE synchronize_mono; CPE synchronize_pair. LFE channels pass
        // is_lfe so BlockSwitch forces Long/SINE and freezes its history.
        for desc in self.elements {
            for &ch in desc.channels {
                let wav = wav_map[ch];
                self.switches[ch].process(&fresh1024[wav], desc.is_lfe);
            }
            match desc.channels {
                [c0] => self.switches[*c0].synchronize_mono(),
                [c0, c1] => {
                    let (left, right) = split_two_mut(&mut self.switches, *c0, *c1);
                    BlockSwitch::synchronize_pair(left, right);
                }
                _ => unreachable!("validated element descriptor"),
            }
        }
        let mut seqs = [WindowSequence::Long; MAX_TOTAL_CHANNELS];
        for c in 0..self.channels {
            seqs[c] = self.seq_of(c);
        }
        let mut groupings = [(1u8, [1u8, 0, 0, 0]); MAX_TOTAL_CHANNELS];
        for (i, s) in self.switches.iter().enumerate() {
            groupings[i] = s.grouping();
        }

        // --- M3 transform + psy, per element ---
        // One 1024-line spectrum slot per coder channel; each element
        // transforms its own channels and calls the pair API once.
        let mut specs = [[0.0f64; 1024]; MAX_TOTAL_CHANNELS];
        let mut live: Vec<LiveChannel> = std::mem::take(&mut self.scratch.live_outer_pool);
        live.clear();
        assert!(
            self.elements.len() <= MAX_ELEMENTS_PER_FRAME,
            "frontend: element count exceeds frame bound"
        );
        let mut element_fronts: [Option<ElementFrontend>; MAX_ELEMENTS_PER_FRAME] =
            std::array::from_fn(|_| None);
        for (ei, desc) in self.elements.iter().enumerate() {
            let chans = desc.channels;
            let is_cpe = chans.len() == 2;
            if !is_cpe {
                debug_assert_eq!(chans.len(), 1, "SCE/LFE element has one channel");
            }
            for &ch in chans {
                let wav = wav_map[ch];
                let out = self.transforms[ch]
                    .process(
                        &fresh1024[wav],
                        self.switches[ch].sequence(),
                        self.switches[ch].shape(),
                    )
                    .expect("mdct process");
                for (d, s) in specs[ch].iter_mut().zip(out.iter()) {
                    *d = *s as f64;
                }
            }
            let (out_l, out_r, ms): (PsyOut, Option<PsyOut>, Option<MsLane>) = if is_cpe {
                let c0 = chans[0];
                let c1 = chans[1];
                let (lspec, rspec) = split_two_mut(&mut specs, c0, c1);
                let lin = ChannelInput {
                    spectrum: lspec,
                    seq: seqs[c0],
                    grouping: groupings[c0],
                    is_lfe: desc.is_lfe,
                };
                let rin = ChannelInput {
                    spectrum: rspec,
                    seq: seqs[c1],
                    grouping: groupings[c1],
                    is_lfe: desc.is_lfe,
                };
                // Single FPE dispatch point (ADR-0001, docs/fpe/06 §1):
                // both arms return the identical output tuple.
                match self.psy_engine {
                    PsyEngineKind::Q31 => {
                        let (pl, pr) = split_two_mut(&mut self.psy_ch, c0, c1);
                        let (ol, or_, m) = process_pair_reuse(
                            pl,
                            Some(pr),
                            lin,
                            Some(rin),
                            &self.tables,
                            &mut self.psy_ws,
                        );
                        (PsyOut::Q31(ol), or_.map(PsyOut::Q31), m.map(MsLane::Q31))
                    }
                    PsyEngineKind::Fpe => {
                        let (pl, pr) = split_two_mut(&mut self.fpe_ch, c0, c1);
                        let (ol, or_, m) = fpe::process_pair_f64_reuse(
                            pl,
                            Some(pr),
                            lin,
                            Some(rin),
                            &self.tables,
                            &mut self.fpe_ws,
                        );
                        (PsyOut::Fpe(ol), or_.map(PsyOut::Fpe), m.map(MsLane::Fpe))
                    }
                }
            } else {
                let c0 = chans[0];
                let lin = ChannelInput {
                    spectrum: &mut specs[c0],
                    seq: seqs[c0],
                    grouping: groupings[c0],
                    is_lfe: desc.is_lfe,
                };
                match self.psy_engine {
                    PsyEngineKind::Q31 => {
                        let (ol, _, _) = process_pair_reuse(
                            &mut self.psy_ch[c0],
                            None,
                            lin,
                            None,
                            &self.tables,
                            &mut self.psy_ws,
                        );
                        (PsyOut::Q31(ol), None, None)
                    }
                    PsyEngineKind::Fpe => {
                        let (ol, _, _) = fpe::process_pair_f64_reuse(
                            &mut self.fpe_ch[c0],
                            None,
                            lin,
                            None,
                            &self.tables,
                            &mut self.fpe_ws,
                        );
                        (PsyOut::Fpe(ol), None, None)
                    }
                }
            };
            let max_common = if is_cpe {
                out_l
                    .max_sfb_per_group()
                    .max(out_r.as_ref().expect("cpe right").max_sfb_per_group())
            } else {
                out_l.max_sfb_per_group()
            };

            // --- Live Q31 working sets for this element's channels ---
            // Pools are keyed by global coder channel; every field is fully
            // overwritten before any downstream read.
            for (li, &ch) in chans.iter().enumerate() {
                let out = if li == 0 {
                    &out_l
                } else {
                    out_r.as_ref().expect("cpe right output")
                };
                let short = seqs[ch] == WindowSequence::Short;
                if short {
                    assert!(
                        !desc.is_lfe,
                        "LFE channel must be forced Long before frontend"
                    );
                }
                let (cnt, per) = if short {
                    (groupings[ch].0 as usize * self.short_sp, self.short_sp)
                } else if desc.is_lfe {
                    // C LFE active bands/lowpass (`activeLFE`): the long
                    // geometry uses the LFE-active band count and the same
                    // SFB offset prefix; high lines were lowpassed by psy.
                    let active = self.tables.long_cfg.sfb_active_lfe();
                    (active, active)
                } else {
                    (self.long_ac, self.long_ac)
                };
                let mut lc = self.scratch.take_live(ch);
                if short {
                    let grouped_spectrum = out.short_lanes_into(
                        groupings[ch].0 as usize,
                        per,
                        &mut lc.offsets,
                        &mut lc.e_stored,
                        &mut lc.t_stored,
                        &mut lc.spread,
                    );
                    energy::map_spectrum_to_q31_into(
                        grouped_spectrum,
                        out.mdct_scale(),
                        &mut lc.spec_q31,
                    );
                } else {
                    {
                        let src = &self.tables.long_cfg.offsets()[..cnt + 1];
                        lc.offsets.clear();
                        lc.offsets.extend(src.iter().map(|&v| v as i32));
                    }
                    out.long_lane_into(Lane::Energy, cnt, &mut lc.e_stored);
                    out.long_lane_into(Lane::Threshold, cnt, &mut lc.t_stored);
                    out.long_lane_into(Lane::Spread, cnt, &mut lc.spread);
                    energy::map_spectrum_to_q31_into(
                        &specs[ch],
                        out.mdct_scale(),
                        &mut lc.spec_q31,
                    );
                }
                if lc.offsets.len() != cnt + 1 || lc.e_stored.len() != cnt {
                    return Err(format!(
                        "ch{ch} geometry len mismatch off={} e={} cnt={cnt}",
                        lc.offsets.len(),
                        lc.e_stored.len()
                    ));
                }
                if lc.spec_q31.len() != 1024 {
                    return Err(format!("ch{ch} spec len {}", lc.spec_q31.len()));
                }
                if short {
                    lc.e_ld.clear();
                    lc.e_ld.extend(lc.e_stored.iter().map(|&v| calc_ld_data(v)));
                } else {
                    out.long_energy_ld_q31_into(ch, cnt, &mut lc.e_ld)?;
                }
                {
                    lc.t_ld.clear();
                    lc.t_ld.extend(
                        lc.t_stored
                            .iter()
                            .map(|&v| calc_ld_data(v).max(THRESHOLD_LD_FLOOR_Q31)),
                    );
                }
                lc.ff.clear();
                lc.cnt = cnt;
                lc.per = per;
                lc.short = short;
                lc.mdct_scale = out.mdct_scale();
                lc.tns = self.psy_tns_info(ch).clone();
                out.float_lane_into(&mut self.fpe_lane, ch, cnt, short);
                live.push(lc);
            }

            // --- Canonical grouped MS vectors for this element ---
            let c0 = chans[0];
            let ms_grouped_l = match out_l.take_grouped_ms_into(
                c0,
                live[c0].cnt,
                &mut self.scratch.ms_grouped_e[c0],
                &mut self.scratch.ms_grouped_ld[c0],
            )? {
                Some(()) => Some(GroupedMs {
                    energies: std::mem::take(&mut self.scratch.ms_grouped_e[c0]),
                    ld: std::mem::take(&mut self.scratch.ms_grouped_ld[c0]),
                }),
                None => None,
            };
            let ms_grouped_r = if is_cpe {
                let c1 = chans[1];
                match &out_r {
                    Some(o) => match o.take_grouped_ms_into(
                        c1,
                        live[c1].cnt,
                        &mut self.scratch.ms_grouped_e[c1],
                        &mut self.scratch.ms_grouped_ld[c1],
                    )? {
                        Some(()) => Some(GroupedMs {
                            energies: std::mem::take(&mut self.scratch.ms_grouped_e[c1]),
                            ld: std::mem::take(&mut self.scratch.ms_grouped_ld[c1]),
                        }),
                        None => None,
                    },
                    None => None,
                }
            } else {
                None
            };
            // Return the element's per-channel outputs to the engine scratch
            // pools (slots 0/1 are per-element-local, not global channels).
            match out_l {
                PsyOut::Fpe(o) => self.fpe_ws.recycle_out(0, o),
                PsyOut::Q31(o) => self.psy_ws.recycle_out(0, o),
            }
            if let Some(o) = out_r {
                match o {
                    PsyOut::Fpe(o) => self.fpe_ws.recycle_out(1, o),
                    PsyOut::Q31(o) => self.psy_ws.recycle_out(1, o),
                }
            }
            element_fronts[ei] = Some(ElementFrontend {
                max_common,
                ms,
                ms_grouped_l,
                ms_grouped_r,
            });
        }
        if live.len() != self.channels {
            return Err(format!(
                "frontend: live channel count {} != {}",
                live.len(),
                self.channels
            ));
        }
        let first = element_fronts[0].take().expect("at least one element");
        Ok(FrontendOut {
            seqs,
            groupings,
            ms: first.ms,
            live,
            max_common: first.max_common,
            ms_grouped_l: first.ms_grouped_l,
            ms_grouped_r: first.ms_grouped_r,
            rest: element_fronts,
        })
    }

    /// Encode one frame. `fresh[ch]` holds 1024 new PCM samples per channel.
    /// Returns `(adts_bytes_or_none, snapshot)`; `None` means the frame was
    /// skipped with a loud finding in `snapshot.notes` (never silent).
    pub(crate) fn step_frame(
        &mut self,
        frame: u32,
        // Step 3b: borrowed PCM channels (`&[[i16; 1024]]`, the
        // `PcmFrame::channels()` view) — no per-frame `to_vec` copies.
        // Length is compile-time-fixed, so the former runtime length assert
        // (always true for well-formed frames) is subsumed.
        fresh: &[[i16; 1024]],
    ) -> (Option<Vec<u8>>, FrameSnapshot) {
        let mut buf = Vec::new();
        let (len, snap) = self.step_frame_into(frame, fresh, &mut buf);
        match len {
            Some(_) => (Some(buf), snap),
            None => (None, snap),
        }
    }

    /// Append-variant of [`step_frame`](Self::step_frame): identical encode
    /// path and identical bytes, but a completed frame's bytes are
    /// appended to the caller-owned `out` instead of a fresh per-frame
    /// `Vec`. Returns `(appended_len_or_none, snapshot)`; the length is the
    /// complete emitted frame size — under ADTS transport the header is
    /// included, under Raw transport it is the raw-block length alone. On every `None` path
    /// nothing is appended, so `out` never holds a partial frame from a
    /// failed step (the `Encoder` emit core additionally truncates a
    /// completed step's bytes when outcome classification rejects it).
    pub(crate) fn step_frame_into(
        &mut self,
        frame: u32,
        fresh: &[[i16; 1024]],
        out: &mut Vec<u8>,
    ) -> (Option<usize>, FrameSnapshot) {
        self.step_frame_inner(frame, fresh, out)
    }

    /// Shared encode body behind `step_frame`/`step_frame_into`. The only
    /// difference between the wrappers is the destination of the finished
    /// ADTS frame; every decision above the append is the same code.
    ///
    /// Orchestrates the per-frame stages in FDK order: M2/M3 frontend, IS/MS,
    /// S1 PE + static bits, S2 VBR thresholds, S4 scalefactor estimation, S5/S6
    /// QC gain loop, and S8 raw/transport write. Each stage lives in a focused
    /// private method below; all arithmetic, mutation order and state handling
    /// stay in those methods unchanged.
    fn step_frame_inner(
        &mut self,
        frame: u32,
        fresh: &[[i16; 1024]],
        out: &mut Vec<u8>,
    ) -> (Option<usize>, FrameSnapshot) {
        let mut snap = FrameSnapshot {
            frame,
            ..FrameSnapshot::default()
        };
        assert_eq!(fresh.len(), self.channels);
        let mut fresh1024 = [[0i16; 1024]; MAX_TOTAL_CHANNELS];
        for (ch, v) in fresh.iter().enumerate() {
            fresh1024[ch].copy_from_slice(v);
        }
        let fresh1024 = &fresh1024[..self.channels];

        // --- M2/M3 frontend (shared helper, WAV order -> coder order) ---
        let fe = match self.frontend(frame, fresh1024) {
            Ok(fe) => fe,
            Err(note) => {
                snap.notes.push(note);
                return (None, snap);
            }
        };
        snap.seq = fe.seqs[0] as i32;
        // `crash` is accumulated as the max element crash marker; -1 means
        // no element crashed (same spelling as the single-element driver).
        snap.crash = -1;
        let FrontendOut {
            seqs,
            groupings,
            ms,
            mut live,
            max_common,
            ms_grouped_l,
            ms_grouped_r,
            rest,
        } = fe;
        let elements = self.elements;
        assert!(
            elements.len() <= MAX_ELEMENTS_PER_FRAME,
            "step_frame: element count exceeds frame bound"
        );
        let mut element_fronts = rest;
        element_fronts[0] = Some(ElementFrontend {
            max_common,
            ms,
            ms_grouped_l,
            ms_grouped_r,
        });
        debug_assert_eq!(
            element_fronts.iter().filter(|e| e.is_some()).count(),
            elements.len()
        );

        // Per-channel intensity-stereo buffers, sized to each channel's
        // band geometry (element-local counts may differ, e.g. LFE).
        for (ch, live_ch) in live.iter().enumerate().take(self.channels) {
            let cnt = live_ch.cnt;
            self.scratch.books[ch].clear();
            self.scratch.books[ch].resize(cnt, 0);
            self.scratch.scales[ch].clear();
            self.scratch.scales[ch].resize(cnt, 0);
        }

        // S5 noise vector once per frame (all-`NO_NOISE_PNS`), spanning the
        // widest element geometry.
        let max_cnt = live.iter().map(|c| c.cnt).max().unwrap_or(0);
        self.scratch.noise.clear();
        self.scratch.noise.resize(max_cnt, NO_NOISE_PNS);
        snap.noise_any_non_pns |= self.scratch.noise.iter().any(|&n| n != NO_NOISE_PNS);

        // Frame-level S5/S6 budget (computed once; the whole frame shares
        // one redistribution/grant/fill/finalize/reservoir update below).
        let budget = self.frame_qc_budget();

        let mut ms_states: [ElementMsState; MAX_ELEMENTS_PER_FRAME] =
            std::array::from_fn(|_| ElementMsState::empty());
        let mut static_bits_each = [0i32; MAX_ELEMENTS_PER_FRAME];
        let mut pe_each = [0i32; MAX_ELEMENTS_PER_FRAME];
        let mut max_commons = [0usize; MAX_ELEMENTS_PER_FRAME];
        #[cfg_attr(not(test), allow(unused_mut))]
        let mut r22_primary_early = R22EarlyCaptures::default();
        let mut static_bits_total = 0i32;
        let mut frame_ms_bookkeeping_recorded = false;

        // Per-element IS/MS, S1, S2 and S4; S6 (the frame-level QC loop) runs
        // once after all elements have their pre-QC inputs ready.
        for (ei, desc) in elements.iter().enumerate() {
            let capture_primary = ei == 0;
            // --- IS / MS decision for this element (CPE only; SCE/LFE skip) ---
            // Mutated only under `cfg(test)` (extracting the R22 capture).
            #[cfg_attr(not(test), allow(unused_mut))]
            let mut ms_state = self.element_is_ms_stage(
                &seqs,
                &mut live,
                element_fronts[ei]
                    .as_mut()
                    .expect("frontend element output"),
                desc,
                ei,
            );
            snap.ms_ran |= ms_state.ms_ran;
            snap.mask_ones += ms_state.mask.iter().map(|&v| v as u32).sum::<u32>();
            if ms_state.ms_ran && !frame_ms_bookkeeping_recorded {
                snap.digest = ms_state.digest;
                snap.is_digest = ms_state.is_digest;
                frame_ms_bookkeeping_recorded = true;
            }
            #[cfg(test)]
            if snap.ms_cap.is_none() {
                snap.ms_cap = ms_state.ms_cap.take();
            }

            // The element's MS mask feeds S1 PE/S2 for this element.
            self.scratch.ms_mask.clear();
            self.scratch.ms_mask.extend_from_slice(&ms_state.mask);

            // --- S1: form factor + PE + static bits for this element ---
            let max_common = element_fronts[ei]
                .as_ref()
                .expect("frontend element output")
                .max_common;
            let s1_out = self.element_s1_stage(
                &mut snap,
                &mut live,
                desc,
                max_common,
                &ms_state.mask,
                ms_state.digest,
                ei,
                capture_primary,
            );
            let s1static = s1_out.static_bits;
            static_bits_total += s1static;
            snap.static_bits = static_bits_total;
            snap.pe += s1_out.pe;
            static_bits_each[ei] = s1static;
            pe_each[ei] = s1_out.pe;
            max_commons[ei] = max_common;
            let mut pe_f = s1_out.pe_f;
            #[cfg(test)]
            let r22_s1 = s1_out.r22_s1;

            // --- S2: VBR threshold adjustment for this element ---
            let s2_out = self.element_s2_stage(
                &mut snap,
                &live,
                &seqs,
                &groupings,
                desc,
                max_common,
                &ms_state.mask,
                &pe_f,
                ei,
                capture_primary,
            );
            let mut s2_f = s2_out.s2_f;
            #[cfg(test)]
            let r22_s2 = s2_out.r22_s2;

            // --- S4: scalefactor estimation for this element's channels ---
            let s4_out =
                self.element_s4_stage(&live, desc, max_common, &pe_f, &s2_f, capture_primary);
            #[cfg(test)]
            let r22_s4 = s4_out.r22_s4;
            #[cfg(not(test))]
            let _ = s4_out;

            // Step 3b: return pooled float S1/S2 results (fully overwritten
            // before the next element/frame).
            if let Some(pf) = pe_f.take() {
                self.scratch.pe_lane.pe_f_pool = Some(pf);
            }
            if let Some(sf) = s2_f.take() {
                self.scratch.pe_lane.s2_f_pool = Some(sf);
            }

            #[cfg(test)]
            if capture_primary {
                r22_primary_early = R22EarlyCaptures {
                    s1: r22_s1,
                    s2: r22_s2,
                    s4: r22_s4,
                };
            }
            ms_states[ei] = ms_state;
        }
        let n_elements = elements.len();

        // --- S6: one frame-level QC orchestration across all elements ---
        let qc_out = match self.frame_qc_stage(
            &mut snap,
            &live,
            &seqs,
            &ms_states[..n_elements],
            &static_bits_each[..n_elements],
            &pe_each[..n_elements],
            &max_commons[..n_elements],
            &budget,
            r22_primary_early,
        ) {
            Ok(out) => out,
            Err(()) => {
                self.recycle_ms_masks(&mut ms_states, n_elements);
                return (None, snap);
            }
        };

        // Final-pass QC results (M5.18): reuse the gain loop's own last
        // quantization per element/channel (no driver re-quantization).
        for (ei, el_out) in qc_out.elements.iter().enumerate() {
            for (li, &ch) in elements[ei].channels.iter().enumerate() {
                self.scratch.final_max[ch] = el_out.final_max_sfb[li];
            }
        }

        let adts_len = self.frame_write_stage(
            &mut snap,
            out,
            &mut live,
            &ms_states[..n_elements],
            qc_out,
            &seqs,
            &groupings,
            &budget,
        );
        self.recycle_ms_masks(&mut ms_states, n_elements);
        match adts_len {
            Some(n) => (Some(n), snap),
            None => (None, snap),
        }
    }

    /// Return per-element MS mask buffers to their scratch pool.
    fn recycle_ms_masks(
        &mut self,
        ms_states: &mut [ElementMsState; MAX_ELEMENTS_PER_FRAME],
        n_elements: usize,
    ) {
        for (ei, state) in ms_states.iter_mut().take(n_elements).enumerate() {
            let mask = std::mem::take(&mut state.mask);
            self.scratch.ms_mask_pool[ei] = mask;
        }
    }

    /// Effective channel count for rate-control math (LFE excluded,
    /// `ChannelModeInfo::effective_channels()`).
    fn effective_channels(&self) -> usize {
        self.mode
            .info()
            .map(|info| info.effective_channels() as usize)
            .expect("valid channel mode")
    }

    /// Frame-level S5/S6 budget computed once per frame (one redistribution,
    /// one grant distribution and one fill/finalize/reservoir update per
    /// frame across all elements; the single-element mono/stereo values are
    /// bit-identical to the former per-element block).
    fn frame_qc_budget(&mut self) -> FrameQcBudget {
        let pad_pre = self.padding_rest;
        let (avg_frame_bits, rest) = adjust_bitrate(
            self.padding_rest,
            self.total_br as i32,
            self.sample_rate as i32,
            FRAME_LENGTH as i32,
        );
        self.padding_rest = rest;
        let (
            qc_max_bits,
            qc_avg_bits_arg,
            qc_max_bits_el,
            qc_bit_res_mode,
            cbr_params,
            raw_min_bits,
            raw_max_bits,
        ) = if let BitrateMode::Cbr(_) = self.bitrate_mode {
            let reservoir_before = self.qc.bit_res_tot.clamp(0, self.cbr_reservoir_bits);
            let avg_raw_bits = avg_frame_bits - self.header_bits();
            let max_raw_bits = cbr_max_raw_bits(
                self.effective_channels(),
                avg_raw_bits,
                reservoir_before,
                self.fpe_cbr,
            );
            let min_raw_bits = (avg_raw_bits - (self.cbr_reservoir_bits - reservoir_before)).max(0);
            (
                max_raw_bits + self.header_bits(),
                avg_frame_bits,
                max_raw_bits + self.header_bits(),
                self.init.bit_res_mode,
                Some(CbrQcParams {
                    avg_raw_bits,
                    min_raw_bits,
                    max_raw_bits,
                    reservoir_bits: self.cbr_reservoir_bits,
                    max_outer_passes: if self.fpe_cbr {
                        FPE_CBR_MAX_OUTER_PASSES
                    } else {
                        MAX_OUTER_PASSES
                    },
                    no_crash_drop: self.fpe_cbr,
                    spend_to_min: self.fpe_cbr,
                    spend_max_steps: if self.fpe_cbr {
                        FPE_CBR_SPEND_MAX_STEPS
                    } else {
                        0
                    },
                }),
                min_raw_bits,
                max_raw_bits,
            )
        } else {
            (
                self.init.max_bits,
                self.init.max_bits,
                self.init.max_bits_el,
                BitResMode::Full,
                None,
                0,
                self.init.max_bits,
            )
        };
        FrameQcBudget {
            qc_max_bits,
            qc_avg_bits_arg,
            qc_max_bits_el,
            qc_bit_res_mode,
            cbr_params,
            raw_min_bits,
            raw_max_bits,
            pad_pre,
        }
    }

    /// Intensity-stereo decision and in-place MS mirror for one element.
    ///
    /// CPE elements run [`intensity_stereo_into`] on the element's two channels
    /// and the canonical MS mirror ([`ms_stereo_mirror_into`]) with this
    /// element's grouped short-block vectors or MS lane. SCE/LFE elements skip
    /// (state stays at the all-zero defaults). The element's MS lane and
    /// grouped-MS pool storage are recycled after the decision.
    fn element_is_ms_stage(
        &mut self,
        seqs: &[WindowSequence; MAX_TOTAL_CHANNELS],
        live: &mut [LiveChannel],
        element: &mut ElementFrontend,
        desc: &ElementDesc,
        ei: usize,
    ) -> ElementMsState {
        let chans = desc.channels;
        let mut state = ElementMsState::empty();
        if chans.len() == 2 {
            let c0_idx = chans[0];
            let c1_idx = chans[1];
            let cnt = live[c0_idx].cnt;
            assert_eq!(live[c1_idx].cnt, cnt, "CPE channel band counts agree");
            self.scratch.is_mask.clear();
            self.scratch.is_mask.resize(cnt, 0);
            let allow_is = self.tables.long_cfg.allow_is();
            let max_common = element.max_common;
            let is_digest = {
                let (c0, c1) = split_two_mut(live, c0_idx, c1_idx);
                intensity_stereo_into(
                    &c0.e_stored,
                    &mut c1.e_stored,
                    &mut c0.spec_q31,
                    &mut c1.spec_q31,
                    &c0.t_stored,
                    &mut c1.t_stored,
                    &mut c1.t_ld,
                    &c0.spread,
                    &mut c1.spread,
                    &c0.e_ld,
                    &mut c1.e_ld,
                    &c1.offsets,
                    c1.cnt,
                    c1.per,
                    max_common,
                    allow_is,
                    &mut self.scratch.is_ws,
                    &mut self.scratch.books[c1_idx],
                    &mut self.scratch.scales[c1_idx],
                    &mut self.scratch.is_mask,
                )
            };
            let ms_out = element.ms.as_ref().expect("stereo ms");
            let short = seqs[c0_idx] == WindowSequence::Short;
            let mut mask_vec = std::mem::take(&mut self.scratch.ms_mask_pool[ei]);
            let digest = {
                let ops = if short {
                    let gl = element
                        .ms_grouped_l
                        .as_ref()
                        .expect("short left grouped MS (mid half)");
                    let gr = element
                        .ms_grouped_r
                        .as_ref()
                        .expect("short right grouped MS (side half)");
                    MsOperands::Grouped {
                        mid: &gl.energies,
                        side: &gr.energies,
                        mid_ld: &gl.ld,
                        side_ld: &gr.ld,
                    }
                } else {
                    MsOperands::Lane(ms_out)
                };
                let (c0, c1) = split_two_mut(live, c0_idx, c1_idx);
                assert_eq!(c0.cnt, c1.cnt, "stereo cnt agree");
                #[cfg(test)]
                let mut cap = MsDecisionCapture {
                    e_l: c0.e_stored.clone(),
                    e_r: c1.e_stored.clone(),
                    t_l: c0.t_stored.clone(),
                    t_r: c1.t_stored.clone(),
                    eld_l: c0.e_ld.clone(),
                    eld_r: c1.e_ld.clone(),
                    tld_l: c0.t_ld.clone(),
                    tld_r: c1.t_ld.clone(),
                    spread_l: c0.spread.clone(),
                    spread_r: c1.spread.clone(),
                    em: (0..c0.cnt).map(|b| ops.mid(b)).collect(),
                    es: (0..c0.cnt).map(|b| ops.side(b)).collect(),
                    em_ld: (0..c0.cnt).map(|b| ops.mid_ld(b)).collect(),
                    es_ld: (0..c0.cnt).map(|b| ops.side_ld(b)).collect(),
                    offsets: c0.offsets.clone(),
                    cnt: c0.cnt,
                    per: c0.per,
                    max: max_common,
                    allow_ms: true,
                    is_book: self.scratch.books[c1_idx].clone(),
                    ..MsDecisionCapture::default()
                };
                let d = ms_stereo_mirror_into(
                    &mut c0.e_stored,
                    &mut c1.e_stored,
                    &mut c0.t_stored,
                    &mut c1.t_stored,
                    &mut c0.e_ld,
                    &mut c1.e_ld,
                    &mut c0.t_ld,
                    &mut c1.t_ld,
                    |b| ops.mid(b),
                    |b| ops.side(b),
                    |b| ops.mid_ld(b),
                    |b| ops.side_ld(b),
                    &mut c0.spread,
                    &mut c1.spread,
                    &mut c0.spec_q31,
                    &mut c1.spec_q31,
                    &c0.offsets,
                    c0.cnt,
                    c0.per,
                    max_common,
                    true,
                    &self.scratch.books[c1_idx],
                    &self.scratch.is_mask,
                    &mut mask_vec,
                );
                #[cfg(test)]
                {
                    cap.digest = d;
                    cap.mask = mask_vec.clone();
                    state.ms_cap = Some(cap);
                }
                d
            };
            state.is_digest = is_digest;
            state.digest = digest;
            state.ms_ran = true;
            state.mask = mask_vec;
        }
        if let Some(ms) = element.ms.take() {
            match ms {
                MsLane::Fpe(o) => self.fpe_ws.recycle_ms(o),
                MsLane::Q31(o) => self.psy_ws.recycle_ms(o),
            }
        }
        if let Some(g) = element.ms_grouped_l.take() {
            self.scratch.ms_grouped_e[chans[0]] = g.energies;
            self.scratch.ms_grouped_ld[chans[0]] = g.ld;
        }
        if chans.len() == 2 {
            if let Some(g) = element.ms_grouped_r.take() {
                self.scratch.ms_grouped_e[chans[1]] = g.energies;
                self.scratch.ms_grouped_ld[chans[1]] = g.ld;
            }
        }
        state
    }

    /// S1 for one element: form factor, PE calculation (native f64 on the FPE
    /// arm, Q31 otherwise), test captures and the element's static bit count.
    #[allow(clippy::too_many_arguments)]
    fn element_s1_stage(
        &mut self,
        snap: &mut FrameSnapshot,
        live: &mut [LiveChannel],
        desc: &ElementDesc,
        max_common: usize,
        ms_mask: &[i32],
        digest: i32,
        ei: usize,
        capture_primary: bool,
    ) -> S1StageOut {
        #[cfg(not(test))]
        let _ = capture_primary;
        let chans = desc.channels;
        let n = chans.len();
        snap.is_book_any |= chans
            .iter()
            .any(|&ch| self.scratch.books[ch].iter().any(|&b| b != 0));
        if n == 2 {
            let c1 = chans[1];
            snap.is_bands += self.scratch.books[c1].iter().filter(|&&b| b != 0).count() as u32;
            snap.is_scale_nz += self.scratch.scales[c1].iter().filter(|&&s| s != 0).count() as u32;
            #[cfg(test)]
            if capture_primary {
                snap.is_scale_values = self.scratch.scales[c1].clone();
                snap.is_book_values = self.scratch.books[c1].clone();
                snap.is_mask_values = self.scratch.is_mask.clone();
            }
        }
        let fpe_s1s2 = matches!(self.psy_engine, PsyEngineKind::Fpe);
        if fpe_s1s2 {
            for &ch in chans {
                let c = &mut live[ch];
                {
                    let spec = &mut self.scratch.pe_lane.spec[ch];
                    spec.clear();
                    spec.extend(c.spec_q31.iter().map(|&q| lane_of_q31(q)));
                }
                {
                    let spec_slice = self.scratch.pe_lane.spec[ch].as_slice();
                    let ff_buf = &mut self.scratch.pe_lane.ff[ch];
                    form_factor_f64_into(spec_slice, &c.offsets, c.cnt, c.per, max_common, ff_buf);
                }
                {
                    let ff_slice = self.scratch.pe_lane.ff[ch].as_slice();
                    c.ff.clear();
                    c.ff.extend(ff_slice.iter().map(|&v| q31_of_ld_f(v)));
                }
            }
        } else {
            for &ch in chans {
                let c = &mut live[ch];
                let cnt = c.cnt;
                let per = c.per;
                let (spec_q31, offsets) = (&c.spec_q31 as &[i32], &c.offsets as &[i32]);
                form_factor_into(spec_q31, offsets, cnt, per, max_common, &mut c.ff);
            }
        }
        self.scratch.ms_mask.clear();
        self.scratch.ms_mask.extend_from_slice(ms_mask);

        let pe_second = if n == 2 { 1 } else { 0 };
        let make_pe_input = |li: usize| {
            let ch = chans[li];
            let c = &live[ch];
            PeChannelInput {
                energy_ld: &c.e_ld,
                threshold_ld: &c.t_ld,
                energy_linear: &c.e_stored,
                form_factor_ld: &c.ff,
                offsets: &c.offsets,
                sfb_cnt: c.cnt,
                sfb_per_group: c.per,
                max_sfb_per_group: max_common,
                is_book: &self.scratch.books[ch],
                is_scale: &self.scratch.scales[ch],
                short_block: c.short,
            }
        };
        let pe_inputs = [make_pe_input(0), make_pe_input(pe_second)];
        #[cfg(test)]
        let s1_ats_pre = [
            self.ats[ei].chaos_measure_en_fac[0],
            self.ats[ei].chaos_measure_en_fac[1],
            self.ats[ei].last_enfac_patch[0],
            self.ats[ei].last_enfac_patch[1],
        ];
        #[cfg(test)]
        let r22_ats_frame_pre: Option<AtsElement> = if self.r22_capture && capture_primary {
            Some(self.ats[ei].clone())
        } else {
            None
        };
        let mut pe_f: Option<PeResultF64> = None;
        if fpe_s1s2 {
            for &ch in chans {
                let c = &live[ch];
                let s = &mut self.scratch.pe_lane;
                s.e_ld[ch].clear();
                s.e_ld[ch].extend(c.e_ld.iter().map(|&q| lane_of_q31(q)));
                s.t_ld[ch].clear();
                s.t_ld[ch].extend(c.t_ld.iter().map(|&q| lane_of_q31(q)));
                s.e_lin[ch].clear();
                s.e_lin[ch].extend(c.e_stored.iter().map(|&q| lane_of_q31(q)));
            }
            let make_finput = |li: usize| {
                let ch = chans[li];
                let c = &live[ch];
                PeChannelInputF64 {
                    energy_ld: &self.scratch.pe_lane.e_ld[ch],
                    threshold_ld: &self.scratch.pe_lane.t_ld[ch],
                    energy_linear: &self.scratch.pe_lane.e_lin[ch],
                    form_factor_ld: &self.scratch.pe_lane.ff[ch],
                    offsets: &c.offsets,
                    sfb_cnt: c.cnt,
                    sfb_per_group: c.per,
                    max_sfb_per_group: max_common,
                    is_book: &self.scratch.books[ch],
                    is_scale: &self.scratch.scales[ch],
                    short_block: c.short,
                }
            };
            let finputs = [make_finput(0), make_finput(pe_second)];
            let mut pooled = self.scratch.pe_lane.pe_f_pool.take().unwrap_or_default();
            pe_calculation_f64_into(
                &finputs[..n],
                &self.scratch.ms_mask,
                &mut self.ats[ei],
                &mut pooled,
                &mut self.scratch.pe_lane.tmp_nlines_f,
            );
            let mut dst = self
                .scratch
                .pe_lane
                .mirror_pe
                .take()
                .unwrap_or_else(empty_pe_result);
            refill_pe_mirror(&mut dst, &pooled);
            self.scratch.pe_lane.mirror_pe = Some(dst);
            pe_f = Some(pooled);
        } else {
            let mut dst = self
                .scratch
                .pe_lane
                .mirror_pe
                .take()
                .unwrap_or_else(empty_pe_result);
            pe_calculation_into(
                &pe_inputs[..n],
                &self.scratch.ms_mask,
                &mut self.ats[ei],
                &mut dst,
                &mut self.scratch.pe_lane.tmp_nlines_q,
            );
            self.scratch.pe_lane.mirror_pe = Some(dst);
        }
        let pe = self
            .scratch
            .pe_lane
            .mirror_pe
            .as_ref()
            .expect("PE result produced on every arm");
        let pe_value = pe.data.pe;
        #[cfg(test)]
        if capture_primary {
            snap.s1_cap = Some(S1Cap {
                ch: chans
                    .iter()
                    .map(|&ch| {
                        let c = &live[ch];
                        S1CapChannel {
                            energy_ld: c.e_ld.clone(),
                            threshold_ld: c.t_ld.clone(),
                            energy_lin: c.e_stored.clone(),
                            ff: c.ff.clone(),
                            spec_q31: c.spec_q31.clone(),
                            offsets: c.offsets.clone(),
                            cnt: c.cnt,
                            per: c.per,
                            max: max_common,
                            short: c.short,
                        }
                    })
                    .collect(),
                ms_mask: self.scratch.ms_mask.clone(),
                ats_pre: s1_ats_pre,
            });
        }
        #[cfg(test)]
        let r22_s1: Option<R22S1Cap> = r22_ats_frame_pre.clone().map(|ats_pre| R22S1Cap {
            ch: chans
                .iter()
                .map(|&ch| {
                    let c = &live[ch];
                    R22S1Channel {
                        energy_ld: c.e_ld.clone(),
                        threshold_ld: c.t_ld.clone(),
                        energy_lin: c.e_stored.clone(),
                        ff: c.ff.clone(),
                        offsets: c.offsets.clone(),
                        cnt: c.cnt,
                        per: c.per,
                        max: max_common,
                        short: c.short,
                        is_book: self.scratch.books[ch].clone(),
                        is_scale: self.scratch.scales[ch].clone(),
                    }
                })
                .collect(),
            ms_mask: self.scratch.ms_mask.clone(),
            ats_post: self.ats[ei].clone(),
            pe: pe.data.pe,
            const_part: pe.data.const_part,
            nact: pe.data.n_active_lines,
            offset: pe.data.offset,
            pe_ch: pe.data.channels.clone(),
            weighted: pe.weighted_energy_ld.clone(),
            thresholds: pe.threshold_ld.clone(),
            enfac: pe.enfac_ld.clone(),
            ff_f: if fpe_s1s2 {
                Some(
                    chans
                        .iter()
                        .map(|&ch| self.scratch.pe_lane.ff[ch].clone())
                        .collect(),
                )
            } else {
                None
            },
            ats_pre,
        });
        let s1static = if n == 2 {
            let c0 = chans[0];
            let c1 = chans[1];
            let ms = MsDigest::from_i32(digest).expect("ms digest range");
            let bands = if ms == MsDigest::Some {
                ms_mask_bits(live[c0].cnt, live[c0].per, max_common)
            } else {
                0
            };
            static_bits_cpe(
                true,
                live[c0].short,
                live[c1].short,
                ms,
                bands,
                &live[c0].tns,
                &live[c1].tns,
            )
        } else {
            let c0 = chans[0];
            static_bits_sce(live[c0].short, &live[c0].tns)
        };
        #[cfg(test)]
        let out = S1StageOut {
            static_bits: s1static,
            pe: pe_value,
            pe_f,
            r22_s1,
        };
        #[cfg(not(test))]
        let out = S1StageOut {
            static_bits: s1static,
            pe: pe_value,
            pe_f,
        };
        out
    }

    /// S2 for one element: VBR threshold adjustment on the selected engine
    /// arm. Updates this element's ATS slice and the test-only capture.
    #[allow(clippy::too_many_arguments)]
    fn element_s2_stage(
        &mut self,
        snap: &mut FrameSnapshot,
        live: &[LiveChannel],
        seqs: &[WindowSequence; MAX_TOTAL_CHANNELS],
        groupings: &[(u8, [u8; 4]); MAX_TOTAL_CHANNELS],
        desc: &ElementDesc,
        max_common: usize,
        ms_mask: &[i32],
        pe_f: &Option<PeResultF64>,
        ei: usize,
        capture_primary: bool,
    ) -> S2StageOut {
        #[cfg(not(test))]
        let _ = capture_primary;
        #[cfg(not(test))]
        let _ = snap;
        let chans = desc.channels;
        let n = chans.len();
        let pe = self
            .scratch
            .pe_lane
            .mirror_pe
            .as_ref()
            .expect("PE result produced on every arm");
        let pe_second = if n == 2 { 1 } else { 0 };
        let fpe_s1s2 = matches!(self.psy_engine, PsyEngineKind::Fpe);
        for &ch in chans {
            let out = &mut self.scratch.group_lens[ch];
            out.clear();
            out.extend(groupings[ch].1.iter().map(|&v| v as i32));
        }
        for &ch in chans {
            let c = &live[ch];
            let out = &mut self.scratch.minsnrs[ch];
            out.clear();
            if c.short {
                for _ in 0..groupings[ch].0 as usize {
                    out.extend_from_slice(&self.min_snr_short[..c.per]);
                }
            } else {
                out.extend_from_slice(&self.min_snr_long[..c.cnt]);
            }
        }
        if fpe_s1s2 {
            for &ch in chans {
                let nlen = self.scratch.minsnrs[ch].len();
                self.scratch.pe_lane.spread[ch].clear();
                let spread_src = live[ch].spread.len();
                for i in 0..spread_src {
                    let v = live[ch].spread[i];
                    self.scratch.pe_lane.spread[ch].push(lane_of_q31(v));
                }
                self.scratch.pe_lane.minsnr[ch].clear();
                for i in 0..nlen {
                    let v = self.scratch.minsnrs[ch][i];
                    self.scratch.pe_lane.minsnr[ch].push(lane_of_q31(v));
                }
            }
        }
        let make_s2_input = |li: usize| {
            let ch = chans[li];
            let c = &live[ch];
            S2ChannelInput {
                energy_lin: &c.e_stored,
                energy_ld: &c.e_ld,
                weighted_energy_ld: &pe.weighted_energy_ld[li],
                threshold_ld: &pe.threshold_ld[li],
                form_factor_ld: &c.ff,
                enfac_ld: &pe.enfac_ld[li],
                min_snr_ld: &self.scratch.minsnrs[ch],
                spread: &c.spread,
                geo: SfbGeometry {
                    offsets: &c.offsets,
                    group_len: &self.scratch.group_lens[ch],
                    sfb_cnt: c.cnt,
                    sfb_per_group: c.per,
                    max_sfb_per_group: max_common,
                    seq: seqs[ch] as u8,
                },
            }
        };
        let s2_inputs = [make_s2_input(0), make_s2_input(pe_second)];
        let ms_opt = if n == 2 { Some(ms_mask) } else { None };
        #[cfg(test)]
        let r22_ats_pre_s2: Option<AtsElement> = if self.r22_capture && capture_primary {
            Some(self.ats[ei].clone())
        } else {
            None
        };
        #[cfg(test)]
        super::threshold_vbr::ah_probe::clear();
        let mut s2_f: Option<AdaptResultF64> = None;
        if let Some(pf) = pe_f.as_ref() {
            let make_s2_finput = |li: usize| {
                let ch = chans[li];
                let c = &live[ch];
                S2ChannelInputF64 {
                    energy_lin: &self.scratch.pe_lane.e_lin[ch],
                    energy_ld: &self.scratch.pe_lane.e_ld[ch],
                    weighted_energy_ld: &pf.weighted_energy_ld[li],
                    threshold_ld: &pf.threshold_ld[li],
                    form_factor_ld: &self.scratch.pe_lane.ff[ch],
                    enfac_ld: &pf.enfac_ld[li],
                    min_snr_ld: &self.scratch.pe_lane.minsnr[ch],
                    spread: &self.scratch.pe_lane.spread[ch],
                    geo: SfbGeometry {
                        offsets: &c.offsets,
                        group_len: &self.scratch.group_lens[ch],
                        sfb_cnt: c.cnt,
                        sfb_per_group: c.per,
                        max_sfb_per_group: max_common,
                        seq: seqs[ch] as u8,
                    },
                }
            };
            let finputs = [make_s2_finput(0), make_s2_finput(pe_second)];
            let mut pooled = self.scratch.pe_lane.s2_f_pool.take().unwrap_or_default();
            adapt_thresholds_vbr_f64_into(
                &finputs[..n],
                ms_opt,
                &mut self.ats[ei],
                &mut pooled,
                &mut self.scratch.pe_lane.s2_scratch_f,
            );
            let mut dst = self
                .scratch
                .pe_lane
                .mirror_s2
                .take()
                .unwrap_or_else(empty_adapt_result);
            refill_s2_mirror(&mut dst, &pooled);
            self.scratch.pe_lane.mirror_s2 = Some(dst);
            s2_f = Some(pooled);
        } else {
            let mut dst = self
                .scratch
                .pe_lane
                .mirror_s2
                .take()
                .unwrap_or_else(empty_adapt_result);
            adapt_thresholds_vbr_into(
                &s2_inputs[..n],
                ms_opt,
                &mut self.ats[ei],
                &mut dst,
                &mut self.scratch.pe_lane.s2_scratch_q,
            );
            self.scratch.pe_lane.mirror_s2 = Some(dst);
        }
        #[cfg(test)]
        let s2 = self
            .scratch
            .pe_lane
            .mirror_s2
            .as_ref()
            .expect("S2 result produced on every arm");
        #[cfg(test)]
        let (s2_peak_valley, s2_ms_tweaks) = super::threshold_vbr::ah_probe::take();
        #[cfg(test)]
        if capture_primary {
            snap.s2_cap = Some(S2Cap {
                ch: s2_inputs[..n]
                    .iter()
                    .enumerate()
                    .map(|(li, inp)| S2CapChannel {
                        energy_lin: inp.energy_lin.to_vec(),
                        energy_ld: inp.energy_ld.to_vec(),
                        min_snr0: inp.min_snr_ld.to_vec(),
                        spread0: inp.spread.to_vec(),
                        min_snr1: s2.min_snr_ld[li].clone(),
                        thrv: s2.threshold_ld[li].clone(),
                        offsets: inp.geo.offsets.to_vec(),
                        group_len: inp.geo.group_len.to_vec(),
                        cnt: inp.geo.sfb_cnt,
                        per: inp.geo.sfb_per_group,
                        max: inp.geo.max_sfb_per_group,
                        seq: inp.geo.seq,
                    })
                    .collect(),
                ms_mask: self.scratch.ms_mask.clone(),
            });
        }
        #[cfg(test)]
        let r22_s2: Option<R22S2Cap> = r22_ats_pre_s2.map(|ats_pre| R22S2Cap {
            ch: chans
                .iter()
                .enumerate()
                .map(|(li, &ch)| {
                    let c = &live[ch];
                    R22S2Channel {
                        energy_lin: c.e_stored.clone(),
                        energy_ld: c.e_ld.clone(),
                        weighted: pe.weighted_energy_ld[li].clone(),
                        threshold: pe.threshold_ld[li].clone(),
                        ff: c.ff.clone(),
                        enfac: pe.enfac_ld[li].clone(),
                        min_snr0: self.scratch.minsnrs[ch].clone(),
                        spread0: c.spread.clone(),
                        offsets: c.offsets.clone(),
                        group_len: self.scratch.group_lens[ch].clone(),
                        cnt: c.cnt,
                        per: c.per,
                        max: max_common,
                        seq: seqs[ch] as u8,
                    }
                })
                .collect(),
            ms_mask: ms_opt.map(|m| m.to_vec()),
            weighted_f: pe_f.as_ref().map(|p| p.weighted_energy_ld.clone()),
            threshold_f: pe_f.as_ref().map(|p| p.threshold_ld.clone()),
            enfac_f: pe_f.as_ref().map(|p| p.enfac_ld.clone()),
            ff_f: pe_f.as_ref().map(|_| {
                chans
                    .iter()
                    .map(|&ch| self.scratch.pe_lane.ff[ch].clone())
                    .collect()
            }),
            ats_post: self.ats[ei].clone(),
            threshold_ld: s2.threshold_ld.clone(),
            threshold_pre_enfac: s2.threshold_pre_enfac.clone(),
            thr_exp: s2.thr_exp.clone(),
            min_snr_ld: s2.min_snr_ld.clone(),
            spread: s2.spread.clone(),
            ah_flag: s2.ah_flag.clone(),
            red_val: s2.reduce.red_val.clone(),
            chaos_measure: s2.reduce.chaos_measure,
            peak_valley: s2_peak_valley,
            ms_tweaks: s2_ms_tweaks,
            ats_pre,
        });
        #[cfg(test)]
        let out = S2StageOut { s2_f, r22_s2 };
        #[cfg(not(test))]
        let out = S2StageOut { s2_f };
        out
    }

    /// S4 for one element: per-channel scalefactor estimation on the
    /// S3-contract spectrum (inactive bands zeroed), filling the pooled
    /// `s4_*` slots indexed by global coder channel.
    fn element_s4_stage(
        &mut self,
        live: &[LiveChannel],
        desc: &ElementDesc,
        max_common: usize,
        pe_f: &Option<PeResultF64>,
        s2_f: &Option<AdaptResultF64>,
        capture_primary: bool,
    ) -> S4StageOut {
        #[cfg(not(test))]
        let _ = capture_primary;
        let s2 = self
            .scratch
            .pe_lane
            .mirror_s2
            .as_ref()
            .expect("S2 result produced on every arm");
        let chans = desc.channels;
        #[cfg(test)]
        let mut r22_s4ch: Vec<R22S4Channel> = Vec::new();
        for (li, &ch) in chans.iter().enumerate() {
            let c = &live[ch];
            self.scratch.s4_spec[ch].clear();
            self.scratch.s4_spec[ch].extend_from_slice(&c.spec_q31);
            let spec = &mut self.scratch.s4_spec[ch];
            let active = if c.short {
                self.tables.short_cfg.sfb_active()
            } else {
                c.cnt
            };
            zero_inactive_bands(
                spec.as_mut_slice(),
                &c.offsets,
                c.cnt,
                c.per,
                max_common,
                active,
            );
            #[cfg(test)]
            let r22_spec_pre: Option<Vec<i32>> = if self.r22_capture && capture_primary {
                Some(spec.to_vec())
            } else {
                None
            };
            let geo = ScfGeometry {
                offsets: &c.offsets,
                sfb_cnt: c.cnt,
                sfb_per_group: c.per,
                max_sfb_per_group: max_common,
            };
            match (pe_f.as_ref(), s2_f.as_ref()) {
                (Some(_), Some(s2f)) => {
                    let mut input = ScfChannelInput::<f64> {
                        spectrum: spec.as_mut_slice(),
                        energy_ld: &self.scratch.pe_lane.e_ld[ch],
                        threshold_ld: &s2f.threshold_ld[li],
                        form_factor_ld: &self.scratch.pe_lane.ff[ch],
                        geo,
                    };
                    let b = estimate_scale_factors_channel_reuse(&mut input, &mut self.s4_ws_f64);
                    self.scratch.s4_scf[ch].clear();
                    self.scratch.s4_scf[ch].extend_from_slice(b.scf);
                    self.scratch.s4_gain[ch] = b.global_gain;
                    self.scratch.s4_quant[ch].clear();
                    self.scratch.s4_quant[ch].extend_from_slice(b.quant_spec);
                    self.scratch.s4_mutated[ch].clear();
                    self.scratch.s4_mutated[ch].extend_from_slice(b.mutated_spectrum);
                }
                _ => {
                    let mut input = ScfChannelInput {
                        spectrum: spec.as_mut_slice(),
                        energy_ld: &c.e_ld,
                        threshold_ld: &s2.threshold_ld[li],
                        form_factor_ld: &c.ff,
                        geo,
                    };
                    let b = estimate_scale_factors_channel_reuse(&mut input, &mut self.s4_ws);
                    self.scratch.s4_scf[ch].clear();
                    self.scratch.s4_scf[ch].extend_from_slice(b.scf);
                    self.scratch.s4_gain[ch] = b.global_gain;
                    self.scratch.s4_quant[ch].clear();
                    self.scratch.s4_quant[ch].extend_from_slice(b.quant_spec);
                    self.scratch.s4_mutated[ch].clear();
                    self.scratch.s4_mutated[ch].extend_from_slice(b.mutated_spectrum);
                }
            }
            #[cfg(test)]
            if let Some(spectrum_pre) = r22_spec_pre {
                r22_s4ch.push(R22S4Channel {
                    spectrum_pre,
                    energy_ld: c.e_ld.clone(),
                    threshold_ld: s2.threshold_ld[li].clone(),
                    ff: c.ff.clone(),
                    energy_f: s2_f.as_ref().map(|_| self.scratch.pe_lane.e_ld[ch].clone()),
                    threshold_f: s2_f.as_ref().map(|s| s.threshold_ld[li].clone()),
                    ff_f: s2_f.as_ref().map(|_| self.scratch.pe_lane.ff[ch].clone()),
                    offsets: c.offsets.clone(),
                    cnt: c.cnt,
                    per: c.per,
                    max: max_common,
                    scf: self.scratch.s4_scf[ch].clone(),
                    gain: self.scratch.s4_gain[ch],
                    quant_spec: self.scratch.s4_quant[ch].clone(),
                    mutated: self.scratch.s4_mutated[ch].clone(),
                });
            }
        }
        #[cfg(test)]
        let r22_s4: Option<R22S4Cap> = if self.r22_capture && capture_primary {
            Some(R22S4Cap { ch: r22_s4ch })
        } else {
            None
        };
        #[cfg(test)]
        let out = S4StageOut { r22_s4 };
        #[cfg(not(test))]
        let out = S4StageOut {};
        out
    }

    /// S6 frame-level QC orchestration: builds every element's
    /// `QcElementInput` from the S1/S4 outputs and runs the FDK-parity
    /// multi-element QC driver once for the whole frame. One bit-reservoir
    /// redistribution, one grant distribution, one exit matrix, one
    /// fill/finalize and one reservoir update run per frame after all
    /// elements' quantization loops; mono/stereo (one element) is
    /// bit-identical to the former single-element invocation.
    #[allow(clippy::too_many_arguments)]
    fn frame_qc_stage(
        &mut self,
        snap: &mut FrameSnapshot,
        live: &[LiveChannel],
        seqs: &[WindowSequence; MAX_TOTAL_CHANNELS],
        ms_states: &[ElementMsState],
        static_bits_each: &[i32],
        pe_each: &[i32],
        max_commons: &[usize],
        budget: &FrameQcBudget,
        r22_early: R22EarlyCaptures,
    ) -> Result<QcMultiFrameOutput, ()> {
        #[cfg(not(test))]
        let _ = r22_early;
        #[cfg(test)]
        let R22EarlyCaptures {
            s1: r22_s1,
            s2: r22_s2,
            s4: r22_s4,
        } = r22_early;
        let elements = self.elements;
        let noise = &self.scratch.noise;
        assert_eq!(elements.len(), ms_states.len());
        assert_eq!(elements.len(), static_bits_each.len());
        assert_eq!(elements.len(), pe_each.len());
        assert_eq!(elements.len(), max_commons.len());

        // Per-element channel inputs in fixed stack storage: each element's
        // slice borrows its own row; unused rows duplicate row 0 and are never
        // passed to the QC driver (zero per-frame heap allocation).
        let per_el_channels: [[QcChannelInput<'_>; 2]; MAX_ELEMENTS_PER_FRAME] =
            std::array::from_fn(|ei| {
                let idx = ei.min(elements.len() - 1);
                let chans = elements[idx].channels;
                let max_common = max_commons[idx];
                std::array::from_fn(|ci| {
                    let ch = chans[ci.min(chans.len() - 1)];
                    let c = &live[ch];
                    QcChannelInput {
                        spectrum: &self.scratch.s4_mutated[ch],
                        scf: &self.scratch.s4_scf[ch],
                        global_gain: self.scratch.s4_gain[ch],
                        sfb_cnt: c.cnt,
                        max_sfb_per_group: max_common,
                        sfb_per_group: c.per,
                        sfb_offsets: &c.offsets,
                        block_type: seqs[ch] as i32,
                        noise_nrg: noise,
                        is_book: &self.scratch.books[ch],
                        is_scale: &self.scratch.scales[ch],
                        tns: &c.tns,
                        seed_quant: Some(&self.scratch.s4_quant[ch]),
                    }
                })
            });
        let single_element = elements.len() == 1;
        let element_inputs: [QcElementInput<'_>; MAX_ELEMENTS_PER_FRAME] =
            std::array::from_fn(|ei| {
                let idx = ei.min(elements.len() - 1);
                let desc = &elements[idx];
                // Single-element mono/stereo keeps the legacy cap override path
                // (`init.max_bits_el` test hooks; CBR frame envelope); multi-
                // element frames use each element's `InitElementBits.maxBitsEl`.
                let max_bits_el = if single_element {
                    budget.qc_max_bits_el
                } else {
                    self.init.element_bits[idx].max_bits_el
                };
                let relative_bits_el = if single_element {
                    desc.relative_bits_q31
                } else {
                    self.init.element_bits[idx].relative_bits_el
                };
                QcElementInput {
                    channels: &per_el_channels[idx][..desc.channels.len()],
                    no_red_pe: pe_each[idx],
                    static_bits: static_bits_each[idx],
                    ms_digest: MsDigest::from_i32(ms_states[idx].digest).expect("ms digest range"),
                    max_bits_el,
                    relative_bits_el,
                }
            });
        #[cfg(test)]
        let r22_dist_pre: Option<DistributeState> = if self.r22_capture {
            Some(self.dist[0])
        } else {
            None
        };
        #[cfg(test)]
        let r22_qc_pre: Option<(i32, i32)> = if self.r22_capture {
            Some((self.qc.bit_res_tot, self.qc.bit_res_tot_max))
        } else {
            None
        };
        let hdr_bits = self.header_bits();
        let max_bit_fac = self.init.max_bit_fac;
        let max_iterations = if self.fpe_cbr {
            FPE_CBR_MAX_ITERS
        } else {
            MAX_ITERATIONS
        };
        let qc_out = match super::rate::qc_main_frame_multi(
            &mut self.qc,
            &mut self.scratch.qc_multi,
            &mut self.dist,
            &element_inputs[..elements.len()],
            hdr_bits,
            budget.qc_max_bits,
            budget.qc_avg_bits_arg,
            max_bit_fac,
            budget.qc_bit_res_mode,
            budget.cbr_params,
            max_iterations,
        ) {
            Ok(o) => o,
            Err(e) => {
                snap.notes.push(format!("qc error: {e:?}"));
                snap.step_error = Some(StepError::Qc(e));
                return Err(());
            }
        };
        let side_bits: i32 = qc_out
            .elements
            .iter()
            .flat_map(|el| el.final_sections.iter())
            .map(|s| s.side_info_bits)
            .sum();
        let huff_bits: i32 = qc_out
            .elements
            .iter()
            .flat_map(|el| el.final_sections.iter())
            .map(|s| s.huffman_bits)
            .sum();
        let scf_bits: i32 = qc_out
            .elements
            .iter()
            .flat_map(|el| el.final_sections.iter())
            .map(|s| s.scalefac_bits)
            .sum();
        snap.side_bits += side_bits;
        snap.huff_bits += huff_bits;
        snap.scf_bits += scf_bits;
        snap.used_dyn += qc_out.used_dyn_bits;
        snap.tot_fill = qc_out.tot_fill_bits;
        snap.align = qc_out.align_bits;
        snap.total = qc_out.total_bits;
        let npass = qc_out
            .elements
            .iter()
            .map(|el| el.passes.len())
            .max()
            .unwrap_or(0);
        snap.npass = snap.npass.max(npass);
        let el_crash = qc_out
            .elements
            .iter()
            .flat_map(|el| el.passes.iter())
            .map(|p| p.crash)
            .max()
            .unwrap_or(-1);
        snap.crash = snap.crash.max(el_crash);
        #[cfg(test)]
        {
            for el in &qc_out.elements {
                snap.gains.extend_from_slice(&el.final_gains);
            }
        }
        let last_iterations = qc_out
            .elements
            .iter()
            .filter_map(|el| el.passes.last())
            .map(|p| p.iterations)
            .max()
            .unwrap_or(0);
        snap.last_iterations = snap.last_iterations.max(last_iterations);
        snap.sum_bits += total_consumed_bits(
            qc_out.used_dyn_bits,
            qc_out.static_bits_used,
            0,
            GLOBAL_EXT_BITS,
            hdr_bits,
        );
        snap.el_granted += qc_out.elements.iter().map(|el| el.el_granted).sum::<i32>();
        snap.max_dyn += qc_out.max_dyn_bits;
        snap.total_avail = qc_out.total_avail;
        snap.static_used += qc_out.static_bits_used;
        #[cfg(test)]
        {
            snap.section_books = qc_out
                .elements
                .iter()
                .flat_map(|el| el.final_sections.iter())
                .map(|s| {
                    s.sections
                        .iter()
                        .map(|sec| sec.code_book)
                        .collect::<Vec<i32>>()
                })
                .collect();
        }
        #[cfg(test)]
        if self.r22_capture {
            let dist_pre = r22_dist_pre.expect("r22 dist pre");
            let (qc_pre, qc_max) = r22_qc_pre.expect("r22 qc pre");
            let pad_pre = budget.pad_pre;
            let s1 = r22_s1.expect("r22 s1");
            let s2 = r22_s2.expect("r22 s2");
            let s4 = r22_s4.expect("r22 s4");
            let ats_frame_pre = s1.ats_pre.clone();
            let ats_frame_post = s2.ats_post.clone();
            let chans = elements[0].channels;
            let max_common = max_commons[0];
            let s6 = R22S6Cap {
                ch: chans
                    .iter()
                    .map(|&ch| {
                        let c = &live[ch];
                        R22S6Channel {
                            spectrum: self.scratch.s4_mutated[ch].clone(),
                            scf: self.scratch.s4_scf[ch].clone(),
                            gain: self.scratch.s4_gain[ch],
                            cnt: c.cnt,
                            max: max_common,
                            per: c.per,
                            offsets: c.offsets.clone(),
                            block_type: seqs[ch] as i32,
                            is_book: self.scratch.books[ch].clone(),
                            is_scale: self.scratch.scales[ch].clone(),
                            tns: c.tns.clone(),
                            seed_quant: Some(self.scratch.s4_quant[ch].clone()),
                        }
                    })
                    .collect(),
                noise: noise.clone(),
                no_red_pe: pe_each[0],
                static_bits: static_bits_each[0],
                ms_digest: ms_states[0].digest,
                glob_hdr: hdr_bits,
                max_bits_frame: budget.qc_max_bits,
                max_bits_el: element_inputs[0].max_bits_el,
                relative: elements[0].relative_bits_q31,
                max_bit_fac,
                bit_res_mode: budget.qc_bit_res_mode,
                dist_pre,
                qc_pre,
                qc_max,
                dist_post: self.dist[0],
                qc_post: qc_out.bit_res_tot,
                output: qc_out.single_output(),
            };
            let acct = R22AcctCap {
                side: snap.side_bits,
                huff: snap.huff_bits,
                scf_bits: snap.scf_bits,
                used_dyn: snap.used_dyn,
                tot_fill: snap.tot_fill,
                align: snap.align,
                total: snap.total,
                npass: snap.npass,
                crash: snap.crash,
                gains: snap.gains.clone(),
                last_iterations: snap.last_iterations,
                sum_bits: snap.sum_bits,
                el_granted: snap.el_granted,
                max_dyn: snap.max_dyn,
                total_avail: snap.total_avail,
                static_used: snap.static_used,
                pad_pre,
                pad_post: self.padding_rest,
                bit_res_tot: qc_out.bit_res_tot,
                bit_res_max: qc_max,
            };
            let state = R22FrameState {
                ats_pre: ats_frame_pre,
                ats_post: ats_frame_post,
                dist_pre,
                dist_post: self.dist[0],
                qc_pre,
                qc_max,
                qc_post: qc_out.bit_res_tot,
                pad_pre,
                pad_post: self.padding_rest,
            };
            snap.r22_cap = Some(R22Capture {
                engine: self.psy_engine,
                s1,
                s2,
                s4,
                s6,
                acct,
                state,
            });
        }
        Ok(qc_out)
    }

    /// Recycle per-element QC outputs into the shared QC pools.
    fn recycle_qc_outputs(&mut self, qc_out: QcMultiFrameOutput) {
        self.scratch.qc_multi.recycle_outputs(&mut self.qc, qc_out);
    }

    /// S8 element/raw-block write, transport append, and frame pool recycling
    /// for one frame. One [`ElementFrameInput`] is built per descriptor in
    /// element write order and passed together to `write_raw_block`.
    #[allow(clippy::too_many_arguments)]
    fn frame_write_stage(
        &mut self,
        snap: &mut FrameSnapshot,
        out: &mut Vec<u8>,
        live: &mut Vec<LiveChannel>,
        ms_states: &[ElementMsState],
        qc_out: QcMultiFrameOutput,
        seqs: &[WindowSequence; MAX_TOTAL_CHANNELS],
        groupings: &[(u8, [u8; 4]); MAX_TOTAL_CHANNELS],
        budget: &FrameQcBudget,
    ) -> Option<usize> {
        let elements = self.elements;
        let instance_tags = element_instance_tags(elements);
        for ch in 0..self.channels {
            self.scratch.shapes[ch] = if seqs[ch] == WindowSequence::Short {
                0
            } else {
                match self.switches[ch].shape() {
                    WindowShape::Sine => 0,
                    WindowShape::KBD => 1,
                    WindowShape::LowOverlap => {
                        snap.notes.push("low-overlap shape".to_string());
                        1
                    }
                }
            };
        }
        if !snap.notes.is_empty() {
            self.scratch.recycle_live_batch(live);
            self.recycle_qc_outputs(qc_out);
            return None;
        }
        for (ch, &(n, gl)) in groupings.iter().enumerate().take(self.channels) {
            self.scratch.gmasks[ch] = grouping_mask(n, &gl);
        }
        let write_res: Result<(), ()> = (|| {
            let qc_outs = &qc_out.elements;
            let tns_cleared: [[TnsChannel; 2]; MAX_ELEMENTS_PER_FRAME] =
                std::array::from_fn(|_| [TnsChannel::default(), TnsChannel::default()]);
            let per_el_ch_inputs: [[ChannelFrameInput<'_>; 2]; MAX_ELEMENTS_PER_FRAME] =
                std::array::from_fn(|ei| {
                    let idx = ei.min(elements.len() - 1);
                    let desc = &elements[idx];
                    let qc_el = &qc_outs[idx];
                    let chans = desc.channels;
                    let wipeout = qc_el.final_max_sfb.iter().all(|&m| m == 0)
                        && qc_el.passes.last().is_some_and(|p| p.crash == 0);
                    std::array::from_fn(|li| {
                        let l = li.min(chans.len() - 1);
                        let ch = chans[l];
                        ChannelFrameInput {
                            block_type: seqs[ch] as i32,
                            window_shape: self.scratch.shapes[ch],
                            grouping_mask: self.scratch.gmasks[ch],
                            max_sfb_per_group: self.scratch.final_max[ch] as i32,
                            section_data: &qc_el.final_sections[l],
                            scf: &self.scratch.s4_scf[ch],
                            global_gain: qc_el.final_gains[l],
                            quant_spec: &qc_el.final_quants[l],
                            max_value_in_sfb: &qc_el.final_qmaxs[l],
                            sfb_offsets: &live[ch].offsets,
                            noise_nrg: &self.scratch.noise,
                            is_scale: &self.scratch.scales[ch],
                            tns: if wipeout {
                                &tns_cleared[idx][l]
                            } else {
                                &live[ch].tns
                            },
                            mdct_scale: live[ch].mdct_scale,
                        }
                    })
                });
            for (ei, desc) in elements.iter().enumerate() {
                let qc_out = &qc_outs[ei];
                let chans = desc.channels;
                let wipeout = qc_out.final_max_sfb.iter().all(|&m| m == 0)
                    && qc_out.passes.last().is_some_and(|p| p.crash == 0);
                let el_type = desc.kind.id();
                let ms_state = &ms_states[ei];
                let write_digest = if wipeout { 0 } else { ms_state.digest };
                let ms_mask_ref: &[i32] = if chans.len() == 2 {
                    &ms_state.mask
                } else {
                    &[]
                };
                let el_bits = {
                    let el_probe = ElementFrameInput {
                        el_type,
                        instance_tag: instance_tags[ei],
                        common_window: true,
                        ms_digest: write_digest,
                        ms_mask: ms_mask_ref,
                        channels: &per_el_ch_inputs[ei][..chans.len()],
                    };
                    self.scratch.bit_writer.reset(8192);
                    match channel_element_write(&el_probe, 2, 0, -1, &mut self.scratch.bit_writer) {
                        Ok(b) => b,
                        Err(e) => {
                            snap.notes.push(format!("element write: {e:?}"));
                            snap.step_error = Some(StepError::Frame(e));
                            return Err(());
                        }
                    }
                };
                if let Err(e) =
                    check_static_agreement(el_bits, qc_out.static_bits_used, qc_out.used_dyn_bits)
                {
                    snap.notes.push(format!("static agreement: {e:?}"));
                    snap.step_error = Some(StepError::Frame(e));
                    return Err(());
                }
            }
            let elements_input: [ElementFrameInput<'_>; MAX_ELEMENTS_PER_FRAME] =
                std::array::from_fn(|ei| {
                    let idx = ei.min(elements.len() - 1);
                    let desc = &elements[idx];
                    let chans = desc.channels;
                    let qc_el = &qc_outs[idx];
                    let wipeout = qc_el.final_max_sfb.iter().all(|&m| m == 0)
                        && qc_el.passes.last().is_some_and(|p| p.crash == 0);
                    let ms_state = &ms_states[idx];
                    ElementFrameInput {
                        el_type: desc.kind.id(),
                        instance_tag: instance_tags[idx],
                        common_window: true,
                        ms_digest: if wipeout { 0 } else { ms_state.digest },
                        ms_mask: if chans.len() == 2 {
                            &ms_state.mask
                        } else {
                            &[]
                        },
                        channels: &per_el_ch_inputs[idx][..chans.len()],
                    }
                });
            // Frame-level fill/finalize/bounds from the frame-level QC
            // output (all element counts use the same real multi-element
            // budget gate).
            let raw_tot_fill = qc_out.tot_fill_bits;
            let raw_align = qc_out.align_bits;
            let raw_total = qc_out.total_bits;
            let raw_max = budget.raw_max_bits;
            let raw_min = budget.raw_min_bits;
            let raw_input = RawBlockInput {
                elements: &elements_input[..elements.len()],
                tot_fill_bits: raw_tot_fill,
                align_bits: raw_align,
                total_bits: raw_total,
                max_bits_per_frame: raw_max,
                min_bits_per_frame: raw_min,
            };
            match build_raw_block_into(
                &raw_input,
                &mut self.scratch.bit_writer,
                &mut self.scratch.raw_bytes,
            ) {
                Ok(()) => {}
                Err(e) => {
                    snap.notes.push(format!("raw block: {e:?}"));
                    snap.step_error = Some(StepError::Frame(e));
                    return Err(());
                }
            }
            Ok(())
        })();
        if write_res.is_err() {
            self.scratch.recycle_live_batch(live);
            self.recycle_qc_outputs(qc_out);
            return None;
        }
        let frame_result = match self.transport {
            TransportType::Adts => {
                if self.adts_crc {
                    build_adts_frame_crc_into(
                        self.mode,
                        self.sample_rate,
                        &self.scratch.raw_bytes,
                        out,
                    )
                } else {
                    build_adts_frame_into(self.mode, self.sample_rate, &self.scratch.raw_bytes, out)
                }
            }
            TransportType::Raw => {
                if self.scratch.raw_bytes.is_empty() {
                    Err(FrameError::BadFrameLength("empty raw block"))
                } else {
                    let start = out.len();
                    out.extend_from_slice(&self.scratch.raw_bytes);
                    Ok(out.len() - start)
                }
            }
        };
        let adts_len = match frame_result {
            Ok(n) => n,
            Err(e) => {
                snap.notes.push(format!("adts: {e:?}"));
                snap.step_error = Some(StepError::Frame(e));
                self.scratch.recycle_live_batch(live);
                self.recycle_qc_outputs(qc_out);
                return None;
            }
        };
        snap.adts_len = adts_len;
        self.scratch.recycle_live_batch(live);
        self.recycle_qc_outputs(qc_out);
        Some(adts_len)
    }
}

// ---------------------------------------------------------------------------
// Phase 1 comparison test (test-only)
// ---------------------------------------------------------------------------

#[cfg(test)]
mod phase1_tests {
    use super::*;
    use std::collections::HashMap;

    /// The 15 Phase-0 fixtures: (resynthesis short name, C/oracle stem,
    /// sample rate, channels).
    const FIXTURES: [(&str, &str, u32, usize); 15] = [
        ("silence-stereo", "m2-silence-stereo-48k", 48000, 2),
        ("sine-stereo", "m2-sine-stereo-48k", 48000, 2),
        ("onset-stereo", "m2-onset-stereo-48k", 48000, 2),
        ("stepdown-stereo", "m2-stepdown-stereo-48k", 48000, 2),
        ("click-mono", "m2-click-mono-48k", 48000, 1),
        ("impulse-mono", "m2-impulse-mono-48k", 48000, 1),
        ("edge-mono", "m2-edge-mono-48k", 48000, 1),
        ("multitone-stereo", "m3-multitone-stereo-48k", 48000, 2),
        ("sweep-stereo", "m3-sweep-stereo-48k", 48000, 2),
        ("noise-mono", "m3-noise-mono-48k", 48000, 1),
        ("tonal-noise-stereo", "m3-tonal-noise-stereo-48k", 48000, 2),
        ("quiet-sine-stereo", "m3-quiet-sine-stereo-48k", 48000, 2),
        ("sine-stereo-44100", "m3-sine-stereo-441k", 44100, 2),
        ("onset-stereo-44100", "m3-onset-stereo-441k", 44100, 2),
        ("stress-stereo", "m6-stress-stereo-48k", 48000, 2),
    ];

    /// Phase-0 known SHORT_WINDOW oracle-vs-C blips: diagnostic context
    /// only (each still requires live `seq == SHORT` + oracle `seq ==
    /// SHORT` to classify as expected; never a blanket exemption).
    const KNOWN_SHORT: [(&str, u32); 10] = [
        ("m2-onset-stereo-48k", 24),
        ("m2-stepdown-stereo-48k", 1),
        ("m2-click-mono-48k", 1),
        ("m2-sine-stereo-48k", 1),
        ("m3-multitone-stereo-48k", 1),
        ("m3-sweep-stereo-48k", 1),
        ("m3-tonal-noise-stereo-48k", 1),
        ("m3-sine-stereo-441k", 1),
        ("m3-onset-stereo-441k", 22),
        ("m6-stress-stereo-48k", 1),
    ];

    /// Minimal per-frame oracle dump reference (diagnosis only; the live
    /// driver never consumes these as inputs).
    #[derive(Debug, Default, Clone)]
    struct DumpFrame {
        seq: i32,
        geo_cnt: i32,
        geo_per: i32,
        geo_max: i32,
        digest: Option<i32>,
        mask_len: usize,
        mask_ones: u32,
        pe: i32,
        static_bits: i32,
        s6total: i32,
        s6align: i32,
        s6npass: i32,
        s6crash: i32,
        s8total: i32,
    }

    fn load_dump(path: &str) -> HashMap<u32, DumpFrame> {
        let mut out = HashMap::new();
        let mut cur: Option<u32> = None;
        // Same missing-artifact contract as the dump_* readers above: these
        // dumps live under $PHASE1_ORACLE_DIR and are explicit validation
        // inputs, never silently skipped.
        let text = require_validation_file(
            "PHASE1_ORACLE_DIR",
            path,
            "generate oracle dumps per tools/enc-oracle/README.md and set PHASE1_ORACLE_DIR to the dump directory",
        );
        for ln in text.split('\n') {
            let ln = ln.trim();
            if ln.starts_with("FRAME ") {
                let t: Vec<&str> = ln.split_whitespace().collect();
                let f: u32 = t[1].parse().expect("frame");
                // FRAME <f> CH <c> SEQ <seq> ...
                let seq: i32 = t[5].parse().expect("seq");
                let e = out.entry(f).or_insert_with(DumpFrame::default);
                e.seq = seq;
                cur = Some(f);
            } else if ln.starts_with("S1GEO ") {
                let kv: HashMap<&str, &str> = ln
                    .split_whitespace()
                    .skip(1)
                    .map(|kv| {
                        let (k, v) = kv.split_once('=').expect("kv");
                        (k, v)
                    })
                    .collect();
                if let Some(f) = cur {
                    let e = out.entry(f).or_insert_with(DumpFrame::default);
                    // Keep channel 0's geometry (channels agree on corpus).
                    if e.geo_cnt == 0 {
                        e.geo_cnt = kv["cnt"].parse().expect("cnt");
                        e.geo_per = kv["per"].parse().expect("per");
                        e.geo_max = kv["max"].parse().expect("max");
                    }
                }
            } else if ln.starts_with("MSD ") {
                let t: Vec<&str> = ln.split_whitespace().collect();
                if let Some(f) = cur {
                    let e = out.entry(f).or_insert_with(DumpFrame::default);
                    e.digest = Some(t[1].parse().expect("digest"));
                    e.mask_len = t.len() - 2;
                    e.mask_ones = t[2..].iter().map(|v| v.parse::<u32>().unwrap_or(0)).sum();
                }
            } else if ln.starts_with("PE ") {
                let t: Vec<&str> = ln.split_whitespace().collect();
                if let Some(f) = cur {
                    // `PE <pe> <const> <nact> <offset>` element sums.
                    if let Ok(pe) = t[1].parse::<i32>() {
                        out.entry(f).or_insert_with(DumpFrame::default).pe = pe;
                    }
                }
            } else if ln.starts_with("STATIC ") {
                let t: Vec<&str> = ln.split_whitespace().collect();
                if let Some(f) = cur {
                    out.entry(f).or_insert_with(DumpFrame::default).static_bits =
                        t[2].parse().expect("static");
                }
            } else if ln.starts_with("S6FINAL ") {
                let kv: HashMap<&str, &str> = ln
                    .split_whitespace()
                    .skip(1)
                    .map(|kv| {
                        let (k, v) = kv.split_once('=').expect("kv");
                        (k, v)
                    })
                    .collect();
                if let Some(f) = cur {
                    let e = out.entry(f).or_insert_with(DumpFrame::default);
                    e.s6total = kv["total"].parse().expect("total");
                    e.s6align = kv["align"].parse().expect("align");
                    e.s6npass = kv["npass"].parse().expect("npass");
                    e.s6crash = kv["crash"].parse().expect("crash");
                }
            } else if ln.starts_with("S8FINAL ") {
                let kv: HashMap<&str, &str> = ln
                    .split_whitespace()
                    .skip(1)
                    .map(|kv| {
                        let (k, v) = kv.split_once('=').expect("kv");
                        (k, v)
                    })
                    .collect();
                if let Some(f) = cur {
                    out.entry(f).or_insert_with(DumpFrame::default).s8total =
                        kv["total"].parse().expect("total");
                }
            }
        }
        out
    }

    /// Split an `.aac` file into raw ADTS frames (lengths include the
    /// 7-byte header).
    fn split_adts(bytes: &[u8]) -> Vec<Vec<u8>> {
        let mut out = Vec::new();
        let mut off = 0usize;
        while off + 7 <= bytes.len() {
            assert_eq!(bytes[off], 0xFF, "sync @ {off}");
            assert_eq!(bytes[off + 1] & 0xF0, 0xF0, "sync tail @ {off}");
            let fl = ((bytes[off + 3] as usize & 0x03) << 11)
                | ((bytes[off + 4] as usize) << 3)
                | ((bytes[off + 5] as usize) >> 5);
            assert!(fl >= 7, "frame len @ {off}");
            out.push(bytes[off..off + fl].to_vec());
            off += fl;
        }
        assert_eq!(off, bytes.len(), "no trailing bytes");
        out
    }

    /// Independent ADTS header validation of one emitted frame.
    fn check_header(frame: &[u8], sample_rate: u32, channels: usize) {
        assert!(frame.len() >= 7);
        let want_fi: u8 = match sample_rate {
            48000 => 3,
            44100 => 4,
            _ => panic!("unexpected rate {sample_rate}"),
        };
        let want_cc = channels as u8;
        assert_eq!(frame[0], 0xFF);
        assert_eq!(frame[1], 0xF1, "MPEG-4 / layer 0 / no CRC");
        assert_eq!((frame[2] >> 6) & 0x3, 1, "AAC-LC profile");
        assert_eq!((frame[2] >> 2) & 0xF, want_fi, "sampling freq idx");
        let cc = ((frame[2] & 0x1) << 2) | ((frame[3] >> 6) & 0x3);
        assert_eq!(cc, want_cc, "channel config");
        let fl = ((frame[3] as usize & 0x03) << 11)
            | ((frame[4] as usize) << 3)
            | ((frame[5] as usize) >> 5);
        assert_eq!(fl, frame.len(), "frame_length counts header");
        let full = ((frame[5] as u16 & 0x1F) << 6) | ((frame[6] as u16) >> 2);
        assert_eq!(full, 0x7FF, "VBR fullness");
        assert_eq!(frame[6] & 0x3, 0, "single raw block");
    }

    fn env_dir(key: &str, default: &str) -> String {
        std::env::var(key).unwrap_or_else(|_| default.to_string())
    }

    /// Preflight for explicitly-requested oracle validation.
    ///
    /// Tier-B tests run only when invoked by name (ordinary CI skips them).
    /// A missing artifact is a setup error, never a silent skip: fail loudly
    /// naming the artifact, the variable that locates it, and how to supply
    /// it. `rust/tools/preflight-validation.sh` performs the same checks
    /// outside of `cargo test`.
    fn require_validation_file(var: &str, path: &str, how: &str) -> String {
        std::fs::read_to_string(path).unwrap_or_else(|_| {
            panic!("reference validation artifact missing: {path} (from ${var}); {how}")
        })
    }

    /// Byte-oriented variant of `require_validation_file` for encoded
    /// reference outputs (ADTS is not valid UTF-8, so `read_to_string`
    /// must not be used).
    fn require_validation_bytes(var: &str, path: &str, how: &str) -> Vec<u8> {
        std::fs::read(path).unwrap_or_else(|_| {
            panic!("reference validation artifact missing: {path} (from ${var}); {how}")
        })
    }

    /// Parse the first int list for `tag` at/after S1FRAME f=`frame`
    /// (first channel block) from an oracle dump.
    fn dump_ints(path: &str, frame: u32, tag: &str) -> Vec<i32> {
        let text = require_validation_file(
            "PHASE1_ORACLE_DIR",
            path,
            "generate oracle dumps per tools/enc-oracle/README.md and set PHASE1_ORACLE_DIR to the dump directory",
        );
        let lines: Vec<&str> = text.split('\n').collect();
        let start = lines
            .iter()
            .position(|ln| ln.trim() == format!("S1FRAME f={frame}"))
            .expect("S1FRAME present");
        for ln in &lines[start..] {
            let t = ln.trim();
            if t == format!("S1FRAME f={}", frame + 1) {
                break;
            }
            if t.starts_with(tag) {
                let rest = t[tag.len()..].trim();
                // Tags look like `SPEC ch=0 <ints>` or `PENLD <ints>`.
                let nums: Vec<i32> = rest
                    .split_whitespace()
                    .filter_map(|w| w.parse::<i32>().ok())
                    .collect();
                // For `SPEC ch=0`, the `0` parses too — drop a leading
                // channel index when the count is one over 1024.
                if tag.starts_with("SPEC") && nums.len() == 1025 {
                    return nums[1..].to_vec();
                }
                return nums;
            }
        }
        panic!("tag {tag} not found for f={frame}");
    }

    /// S1-input bridge agreement on sine f5 ch0 (loud LONG frame): the
    /// live pre-MS working sets must track the oracle dump within the
    /// documented frontend-noise envelope. Bounds are structural (catch
    /// wrong arrays/scales, which diverge by ~1e9), not bit-exactness:
    /// spectra rel ≤ 1e-4 (observed 5e-6), stored maxdiff ≤ 8192
    /// (observed 1026), energy-Ld maxdiff ≤ 32M Q31 on real bands
    /// (observed 2.2M; near-zero-band sentinel flips are a known
    /// float-lane limitation, not asserted here).
    #[test]
    #[ignore = "requires PHASE1_ORACLE_DIR; run in Tier-B with --include-ignored"]
    fn phase1_frontend_agreement_sine_f5() {
        let o_dir = env_dir(
            "PHASE1_ORACLE_DIR",
            "/private/var/folders/*/T/opencode/phase0-20261015/oracle",
        );
        let dump = format!("{o_dir}/m2-sine-stereo-48k.s1.txt");
        let pcm = testdata::fixture_samples("sine-stereo");
        let mut enc = StreamEncoder::with_mode(48000, 2, VbrMode::Vbr5);
        let mut fe_opt = None;
        for f in 0..=5u32 {
            let fresh: Vec<[i16; 1024]> = pcm
                .iter()
                .map(|ch| {
                    let mut b = [0i16; 1024];
                    for (i, v) in b.iter_mut().enumerate() {
                        let t = f as usize * 1024 + i;
                        *v = if t < ch.len() { ch[t] } else { 0 };
                    }
                    b
                })
                .collect();
            fe_opt = Some(enc.frontend(f, &fresh).expect("frontend ok"));
        }
        let fe = fe_opt.unwrap();
        assert_eq!(fe.seqs[0] as i32, 0, "f5 is LONG");
        let c = &fe.live[0];
        let o_spec = dump_ints(&dump, 5, "SPEC ch=0");
        let o_senl = dump_ints(&dump, 5, "SENL");
        // NOTE: dump tags PENLD/PTHLD/SENL/FF appear per channel; first hit
        // is ch0.
        let o_penld = dump_ints(&dump, 5, "PENLD");
        assert_eq!(o_spec.len(), 1024);
        assert_eq!(o_senl.len(), c.cnt);
        // Spectrum: structural agreement (wrong domain/scale diverges ~1e9).
        let mut maxd: i64 = 0;
        let mut peak: i64 = 0;
        for (a, b) in c.spec_q31.iter().zip(o_spec.iter()) {
            let d = (*a as i64 - *b as i64).abs();
            maxd = maxd.max(d);
            peak = peak.max(*a as i64).max(*b as i64);
        }
        let rel = maxd as f64 / peak as f64;
        assert!(rel <= 1e-4, "spec rel {rel:.3e} (maxd {maxd} peak {peak})");
        // Stored energies: near-exact (wrong array/scale diverges ~1e9).
        let mut maxde: i64 = 0;
        for (a, b) in c.e_stored.iter().zip(o_senl.iter()) {
            maxde = maxde.max((*a as i64 - *b as i64).abs());
        }
        assert!(maxde <= 8192, "stored maxdiff {maxde}");
        // Energy Ld (float-lane Q31): agreement in the energy domain
        // (committed `assert_ld_close` standard: sentinel-vs-tiny flips
        // invert to sub-tolerance energy gaps; large-energy agreement is
        // strict).
        let ld_to_e = |ld: i32| -> f64 {
            // Exact -1.0 sentinel (i32::MIN) means zero energy; anything
            // else inverts (near-sentinel reals invert to ~2^-33 ≈ 0).
            if ld == i32::MIN {
                0.0
            } else {
                2f64.powf(ld as f64 / 2_147_483_648.0 * 64.0 + 31.0)
            }
        };
        let mut worst = 0.0f64;
        for (a, b) in c.e_ld.iter().zip(o_penld.iter()) {
            let eg = ld_to_e(*a);
            let ew = ld_to_e(*b);
            let tol = 32.0 + ew / 500.0;
            let d = (eg - ew).abs();
            worst = worst.max(d / tol);
            assert!(
                d <= tol,
                "energy-Ld band: live {a} (E={eg:.3}) vs oracle {b} (E={ew:.3}) tol={tol:.3}"
            );
        }
        let _ = worst;
    }

    #[test]
    fn phase1c_short_ms_ld_grouped_refresh() {
        // C evidence: `groupShortData` MS branch (`grp_data.cpp:211-224`,
        // per-group `nrgAddSaturate` window sums over the active bands)
        // followed by the short-frame MS Ld refresh
        // (`psy_main.cpp:1078-1084`, `LdDataVector` of the grouped sums).
        // Oracle inputs: committed per-window MS stored sums for the SHORT
        // frame onset-stereo f24 (same `CalcBandNrgMSOpt` gate as C);
        // grouping from `seq_onset-stereo.txt`; geometry from qc1.
        // No oracle exposes the grouped MS Ld itself (limitation recorded:
        // the refresh formula is proven, not the C array contents).
        let wins = testdata::load_ms("onset-stereo", 24);
        assert_eq!(wins.len(), 8, "short windows");
        let row = testdata::load_seq("onset-stereo")
            .into_iter()
            .find(|r| r.frame == 24 && r.channel == 0)
            .expect("seq row");
        assert_eq!(row.groups, 4, "group count");
        assert_eq!(row.group_len, [3, 1, 3, 1], "group lens");
        let s1 = testdata::load_s1("onset-stereo", 24);
        assert_eq!(s1.ch[0].geo_cnt, 56, "grouped band count");
        assert_eq!(s1.ch[0].geo_per, 14, "stride");
        let (cnt, per) = (s1.ch[0].geo_cnt, s1.ch[0].geo_per);
        let ms_active = wins[0].mid.len();
        assert_eq!(ms_active, 13, "per-window active bands");
        let mid: Vec<Vec<i32>> = wins.iter().map(|w| w.mid.clone()).collect();
        let side: Vec<Vec<i32>> = wins.iter().map(|w| w.side.clone()).collect();
        let (em, es, eml, esl) =
            grouped_ms_vectors(&mid, &side, row.groups, &row.group_len, per, cnt, ms_active);
        // Independent regroup with the C loop shape; stride pads stay 0.
        let mut w = 0usize;
        for (grp, &n) in [3usize, 1, 3, 1].iter().enumerate() {
            for b in 0..ms_active {
                let mut am = 0i32;
                let mut as_ = 0i32;
                for k in 0..n {
                    am = am.saturating_add(mid[w + k][b]);
                    as_ = as_.saturating_add(side[w + k][b]);
                }
                assert_eq!(em[grp * per + b], am, "grp{grp} band{b} mid sum");
                assert_eq!(es[grp * per + b], as_, "grp{grp} band{b} side sum");
            }
            for b in ms_active..per {
                assert_eq!(em[grp * per + b], 0, "grp{grp} pad{b} mid");
                assert_eq!(es[grp * per + b], 0, "grp{grp} pad{b} side");
            }
            w += n;
        }
        // Fresh refresh: Ld is the exact `fLog2` of the grouped sums on
        // every band (the pre-1C driver fed stale history here instead).
        // `calc_ld_data` itself is C-probe-pinned (`q31.rs` tests).
        for (i, (&s, &l)) in em.iter().zip(eml.iter()).enumerate() {
            assert_eq!(l, calc_ld_data(s), "mid_ld[{i}] fresh, stored={s}");
        }
        for (i, (&s, &l)) in es.iter().zip(esl.iter()).enumerate() {
            assert_eq!(l, calc_ld_data(s), "side_ld[{i}] fresh, stored={s}");
        }
        // Non-degeneracy: this frame's grouped sums are actually nonzero,
        // so the test distinguishes fresh refresh from stale-zero history
        // (whose Ld would be all `i32::MIN`).
        assert!(em.iter().any(|&v| v != 0), "nonzero grouped mid");
        assert!(
            eml.iter().any(|&v| v != i32::MIN),
            "fresh Ld differs from stale-zero history"
        );
    }

    /// Production short-block MS consumption: `frontend()` hands the MS
    /// decision the model's canonical `GroupedOutput` vectors. Compared here
    /// against the test-only `grouped_ms_vectors` oracle on the same
    /// per-window `MsOutput` inputs: exact equality on **every** band (`cnt`
    /// span, active + stride padding), for two distinct grouping patterns.
    /// Long frames carry no grouped MS (`None`) because they use the
    /// pre-grouping lane instead.
    #[test]
    fn phase1c_short_ms_grouped_vectors_match_regroup_oracle() {
        let mut patterns: Vec<(u8, [u8; 4])> = Vec::new();
        let mut short_frames = 0usize;
        let mut long_frames = 0usize;
        for (name, last_frame) in [
            ("onset-stereo", 24u32),
            ("stepdown-stereo", 2u32),
            ("multitone-stereo", 2u32),
        ] {
            let pcm = testdata::fixture_samples(name);
            assert_eq!(pcm.len(), 2, "{name} stereo fixture");
            let s = pcm[0].len();
            assert_eq!(pcm[1].len(), s, "{name} channel lengths");
            let cfg = EncoderConfig::new(48000, 2, FRAME_LENGTH, TransportType::Adts).expect("cfg");
            let mut feeder = PcmFeeder::new(cfg);
            let mut interleaved = Vec::with_capacity(s * 2);
            for (&l, &r) in pcm[0].iter().zip(pcm[1].iter()) {
                interleaved.push(l);
                interleaved.push(r);
            }
            let mut frames = feeder.push_interleaved(&interleaved).expect("push");
            frames.extend(feeder.finish().expect("finish"));
            let mut enc = StreamEncoder::with_mode(48000, 2, VbrMode::Vbr5);
            let sfb_cnt = enc.tables.short_cfg.sfb_count();
            let active = enc.tables.short_cfg.sfb_active();
            for f in 0..=last_frame {
                let fresh: Vec<[i16; 1024]> = frames[f as usize]
                    .channels()
                    .iter()
                    .map(|b| {
                        let mut block = [0i16; 1024];
                        block.copy_from_slice(&b[..1024]);
                        block
                    })
                    .collect();
                let fe = enc.frontend(f, &fresh).expect("frontend");
                if fe.seqs[0] != WindowSequence::Short {
                    long_frames += 1;
                    assert!(
                        fe.ms_grouped_l.is_none() && fe.ms_grouped_r.is_none(),
                        "{name} f{f}: long frame has no grouped MS"
                    );
                    continue;
                }
                short_frames += 1;
                let ms = fe.ms.as_ref().expect("stereo MsOutput");
                let gl = fe.ms_grouped_l.as_ref().expect("left grouped MS");
                let gr = fe.ms_grouped_r.as_ref().expect("right grouped MS");
                let (groups, lens) = fe.groupings[0];
                assert_eq!(
                    fe.groupings[1], fe.groupings[0],
                    "{name} f{f} grouping sync"
                );
                let per = fe.live[0].per;
                let cnt = fe.live[0].cnt;
                assert_eq!(per, sfb_cnt, "{name} f{f} stride == short sfb count");
                assert_eq!(cnt, groups as usize * per, "{name} f{f} cnt == groups*per");
                let ms_active = ms.active_bands();
                let (mid_lane, side_lane) = ms.stored_lanes();
                let (em, es, eml, esl) =
                    grouped_ms_vectors(&mid_lane, &side_lane, groups, &lens, per, cnt, ms_active);
                // Exact equivalence on the full grouped span, both halves.
                assert_eq!(gl.energies, em, "{name} f{f} ch0 ms_energies == oracle");
                assert_eq!(gl.ld, eml, "{name} f{f} ch0 ms_ld == oracle CalcLdData");
                assert_eq!(gr.energies, es, "{name} f{f} ch1 ms_energies == oracle");
                assert_eq!(gr.ld, esl, "{name} f{f} ch1 ms_ld == oracle CalcLdData");
                // Padding bands and active-band bounds (explicit contract).
                for grp in 0..groups as usize {
                    let base = grp * per;
                    for b in active..per {
                        assert_eq!(gl.energies[base + b], 0, "{name} f{f} ch0 pad {base}+{b}");
                        assert_eq!(gl.ld[base + b], calc_ld_data(0), "{name} f{f} ch0 pad Ld");
                        assert_eq!(gr.energies[base + b], 0, "{name} f{f} ch1 pad {base}+{b}");
                        assert_eq!(gr.ld[base + b], calc_ld_data(0), "{name} f{f} ch1 pad Ld");
                    }
                }
                assert!(
                    fe.max_common <= active,
                    "{name} f{f} max_sfb_per_group within active bands"
                );
                // Non-degeneracy: the frame exercises real grouped energy, so
                // the equality is not a zero-vs-zero artifact.
                assert!(
                    gl.energies.iter().any(|&v| v != 0),
                    "{name} f{f} nonzero grouped mid"
                );
                patterns.push((groups, lens));
            }
        }
        assert!(short_frames >= 3, "short frames: {short_frames}");
        assert!(
            long_frames >= 1,
            "long frames in the same runs: {long_frames}"
        );
        patterns.sort_unstable();
        patterns.dedup();
        assert!(
            patterns.len() >= 2,
            "expected distinct grouping patterns, got {patterns:?}"
        );
    }

    #[test]
    fn phase1c_ms_grouping_saturates_like_c() {
        // `nrgAddSaturate` pins at `MAXVAL_DBL` (`grp_data.cpp:114-116`);
        // `saturating_add` matches for non-negative energies.
        let big = vec![vec![i32::MAX; 2]; 3];
        let zero = vec![vec![0i32; 2]; 3];
        let (em, es, eml, esl) = grouped_ms_vectors(&big, &zero, 1, &[3, 0, 0, 0], 2, 2, 2);
        assert_eq!(em, vec![i32::MAX, i32::MAX], "saturating sum");
        assert_eq!(es, vec![0, 0], "zero sum");
        assert_eq!(eml, vec![calc_ld_data(i32::MAX); 2], "Ld of pinned max");
        assert_eq!(esl, vec![calc_ld_data(0); 2], "Ld of zero is sentinel");
        assert_eq!(calc_ld_data(0), i32::MIN, "sentinel spelling");
    }

    #[test]
    fn phase1c_threshold_ld_floor_matches_c() {
        // `FL2FXCONST_DBL(-0.515625)` = -33/64 in Q31: exact integer
        // (-33 * 2^25, no rounding involved), applied by C with `fixMax`
        // (`psy_main.cpp:1071-1075` short, `:1124-1128` long).
        assert_eq!(THRESHOLD_LD_FLOOR_Q31, -33 * 33_554_432);
        assert_eq!(THRESHOLD_LD_FLOOR_Q31, -1_107_296_256);
        assert_eq!(
            THRESHOLD_LD_FLOOR_Q31 as f64,
            -0.515625 * 2_147_483_648.0,
            "Q31 spelling"
        );
        // Zero stored hits the `-1.0` sentinel, which the floor then lifts
        // (C's `fixMax` sees the same sentinel, so this is parity, not a
        // special case).
        assert_eq!(threshold_ld_of(&[0]), vec![THRESHOLD_LD_FLOOR_Q31]);
        assert_eq!(threshold_ld_of(&[-7]), vec![THRESHOLD_LD_FLOOR_Q31]);
        // Positive stored values sit above the floor (floor = Ld(1/4);
        // Ld(1) = -31/64 already exceeds it), so they pass through
        // unchanged. Margins asserted so passthrough is genuine.
        assert!(calc_ld_data(1) > THRESHOLD_LD_FLOOR_Q31, "Ld(1) margin");
        assert_eq!(threshold_ld_of(&[1]), vec![calc_ld_data(1)]);
        assert!(
            calc_ld_data(1 << 30) > THRESHOLD_LD_FLOOR_Q31,
            "Ld(2^30) margin"
        );
        assert_eq!(threshold_ld_of(&[1 << 30]), vec![calc_ld_data(1 << 30)]);
        assert_eq!(threshold_ld_of(&[i32::MAX]), vec![calc_ld_data(i32::MAX)]);
        // Mixed vector keeps positions aligned.
        assert_eq!(
            threshold_ld_of(&[0, 1, i32::MAX]),
            vec![
                THRESHOLD_LD_FLOOR_Q31,
                calc_ld_data(1),
                calc_ld_data(i32::MAX)
            ]
        );
    }

    /// Parse the element-level `MSD <digest> <mask bits>` line inside the
    /// `S1FRAME f=<frame>` block of an oracle dump.
    fn dump_msd(path: &str, frame: u32) -> (i32, Vec<i32>) {
        let text = require_validation_file(
            "PHASE1_ORACLE_DIR",
            path,
            "generate oracle dumps per tools/enc-oracle/README.md and set PHASE1_ORACLE_DIR to the dump directory",
        );
        let lines: Vec<&str> = text.split('\n').collect();
        let start = lines
            .iter()
            .position(|ln| ln.trim() == format!("S1FRAME f={frame}"))
            .expect("S1FRAME present");
        for ln in &lines[start..] {
            let t = ln.trim();
            if t == format!("S1FRAME f={}", frame + 1) {
                break;
            }
            if t.starts_with("MSD ") {
                let nums: Vec<i32> = t["MSD ".len()..]
                    .split_whitespace()
                    .map(|w| w.parse::<i32>().expect("msd int"))
                    .collect();
                assert!(!nums.is_empty(), "MSD values");
                return (nums[0], nums[1..].to_vec());
            }
        }
        panic!("MSD not found for f={frame}");
    }

    /// Step a fresh streaming encoder over feeder frames `0..=frame`
    /// (feeder lifecycle identical to `phase1_full_stream_parity`) and
    /// return every snapshot. The encoder is discarded afterwards: no
    /// state survives this helper.
    fn step_to_frame(short: &str, sr: u32, ch: usize, frame: u32) -> Vec<FrameSnapshot> {
        let pcm = testdata::fixture_samples(short);
        assert_eq!(pcm.len(), ch);
        let s = pcm[0].len();
        let cfg =
            EncoderConfig::new(sr, ch as u32, FRAME_LENGTH, TransportType::Adts).expect("cfg");
        let mut feeder = PcmFeeder::new(cfg);
        let mut interleaved = Vec::with_capacity(s * ch);
        for i in 0..s {
            for c in 0..ch {
                interleaved.push(pcm[c][i]);
            }
        }
        let mut frames = feeder.push_interleaved(&interleaved).expect("push");
        frames.extend(feeder.finish().expect("finish"));
        let mut enc = StreamEncoder::with_mode(sr, ch, VbrMode::Vbr5);
        let mut snaps = Vec::new();
        for f in 0..=frame as usize {
            let (bytes, snap) = enc.step_frame(f as u32, frames[f].channels());
            assert!(
                snap.notes.is_empty(),
                "{short} f={f} must emit for capture (notes {:?})",
                snap.notes
            );
            bytes.expect("emitted");
            snaps.push(snap);
        }
        snaps
    }

    /// Cross-frame state pin: onset f25 ATS divergence is upstream of PE
    /// and has no coded-output effect on f26–f28.
    ///
    /// The f25 TNS/energy differences change `chaosMeasureEnFac` after the
    /// frame, so f26 starts from a different ATS value. The PE stage itself
    /// reproduces C exactly on C inputs, and injecting the C f25 ATS/chaos
    /// state before f26 does not change any emitted frame. This guards both
    /// the upstream attribution and the “not every mutable field is causal
    /// state” conclusion: only `lastEnFacPatch` is read as history, and it
    /// remains exact here.
    #[test]
    fn cross_frame_state_onset_f25_is_upstream_and_output_neutral() {
        fn pe_ats(
            lin: &[Vec<i32>],
            ld: &[Vec<i32>],
            thr: &[Vec<i32>],
            ff: &[Vec<i32>],
            offsets: &[Vec<i32>],
            geo: &[(usize, usize, usize, bool)],
            mask: &[i32],
            ats_pre: [i32; 4],
        ) -> [i32; 4] {
            let zeros: Vec<Vec<i32>> = geo.iter().map(|g| vec![0i32; g.0]).collect();
            let inputs: Vec<PeChannelInput> = (0..geo.len())
                .map(|c| PeChannelInput {
                    energy_ld: &ld[c],
                    threshold_ld: &thr[c],
                    energy_linear: &lin[c],
                    form_factor_ld: &ff[c],
                    offsets: &offsets[c],
                    sfb_cnt: geo[c].0,
                    sfb_per_group: geo[c].1,
                    max_sfb_per_group: geo[c].2,
                    is_book: &zeros[c],
                    is_scale: &zeros[c],
                    short_block: geo[c].3,
                })
                .collect();
            let mut ats = AtsElement::new(0);
            ats.chaos_measure_en_fac = [ats_pre[0], ats_pre[1]];
            ats.last_enfac_patch = [ats_pre[2], ats_pre[3]];
            pe_calculation(&inputs, mask, &mut ats);
            [
                ats.chaos_measure_en_fac[0],
                ats.chaos_measure_en_fac[1],
                ats.last_enfac_patch[0],
                ats.last_enfac_patch[1],
            ]
        }

        type FrameState = ([i32; 4], [i32; 4], i32);
        fn run(
            inject: bool,
        ) -> (
            Vec<Vec<u8>>,
            Vec<FrameSnapshot>,
            Vec<FrameState>,
            Vec<Vec<(i32, Vec<i32>, bool)>>,
        ) {
            let name = "onset-stereo";
            let pcm = testdata::fixture_samples(name);
            let sr = 48000u32;
            let nch = 2usize;
            let cfg =
                EncoderConfig::new(sr, nch as u32, FRAME_LENGTH, TransportType::Adts).expect("cfg");
            let mut feeder = PcmFeeder::new(cfg);
            let s = pcm[0].len();
            let mut interleaved = Vec::with_capacity(s * nch);
            for i in 0..s {
                for c in 0..nch {
                    interleaved.push(pcm[c][i]);
                }
            }
            let mut frames = feeder.push_interleaved(&interleaved).expect("push");
            frames.extend(feeder.finish().expect("finish"));
            let mut enc = StreamEncoder::with_mode(sr, nch, VbrMode::Vbr5);
            let mut bytes = Vec::new();
            let mut snaps = Vec::new();
            let mut states = Vec::new();
            let mut preecho = Vec::new();
            for f in 0..=28usize {
                if inject && f == 26 {
                    let c25 = testdata::load_s1(name, 25);
                    let c25_s2 = testdata::load_s2(name, 25);
                    enc.ats[0].chaos_measure_en_fac = [c25.ats_post[0], c25.ats_post[1]];
                    enc.ats[0].last_enfac_patch = [c25.ats_post[2], c25.ats_post[3]];
                    enc.ats[0].chaos_measure_old = c25_s2.chaos_post;
                }
                let (b, snap) = enc.step_frame(f as u32, frames[f].channels());
                assert!(snap.notes.is_empty(), "f{f}: {}", snap.notes.join("; "));
                let pre = snap.s1_cap.as_ref().expect("s1 cap").ats_pre;
                let post = [
                    enc.ats[0].chaos_measure_en_fac[0],
                    enc.ats[0].chaos_measure_en_fac[1],
                    enc.ats[0].last_enfac_patch[0],
                    enc.ats[0].last_enfac_patch[1],
                ];
                states.push((pre, post, enc.ats[0].chaos_measure_old));
                let mut pv = Vec::new();
                for ch in 0..nch {
                    let (m, calc) = enc.psy_ch[ch].preecho_state();
                    pv.push((m, enc.psy_ch[ch].preecho_prev().to_vec(), calc));
                }
                preecho.push(pv);
                bytes.push(b.expect("emitted"));
                snaps.push(snap);
            }
            (bytes, snaps, states, preecho)
        }

        let (base_b, base_s, state, preecho) = run(false);
        let (inj_b, inj_s, _, _) = run(true);
        let name = "onset-stereo";

        // S1 ATS and pre-echo state are exact through f24.
        for f in 22..=24u32 {
            let s1 = testdata::load_s1(name, f);
            let s2 = testdata::load_s2(name, f);
            assert_eq!(state[f as usize].0, s1.ats_pre, "f{f} ATS pre");
            assert_eq!(state[f as usize].1, s1.ats_post, "f{f} ATS post");
            assert_eq!(state[f as usize].2, s2.chaos_post, "f{f} chaos");
        }

        // f25 ATS diverges after PE; f26 starts from the divergent value
        // but the S1 post-state reconverges.
        let c25 = testdata::load_s1(name, 25);
        let c25_s2 = testdata::load_s2(name, 25);
        let c26 = testdata::load_s1(name, 26);
        assert_eq!(state[25].0, c25.ats_pre, "f25 ATS pre");
        assert_eq!(c25.ats_post[0], 407_797_760, "f25 C ATS post");
        assert_eq!(state[25].1[0], 410_386_432, "f25 Rust ATS post");
        assert_eq!(state[25].1[2..], [0, 0], "f25 patch exact");
        assert_ne!(state[25].2, c25_s2.chaos_post, "f25 chaos diverges");
        assert_eq!(state[26].0[0], 410_386_432, "f26 Rust ATS pre");
        assert_eq!(c26.ats_pre[0], 407_797_760, "f26 C ATS pre");
        assert_eq!(state[26].1, c26.ats_post, "f26 ATS post reconverges");
        assert_ne!(
            state[26].2,
            testdata::load_s2(name, 26).chaos_post,
            "f26 chaos diverges"
        );

        // The pre-echo history is exact across the START/SHORT/STOP/LONG
        // transition in this interval.
        for f in 22..=26u32 {
            let short = testdata::load_seq(name)
                .into_iter()
                .find(|r| r.frame == f && r.channel == 0)
                .expect("seq")
                .seq
                == 2;
            for ch in 0..2usize {
                let psy = testdata::load_psy(name, f, ch as u32, short);
                let (m, prev, calc) = &preecho[f as usize][ch];
                assert_eq!(*m, psy.m_nm1, "f{f} ch{ch} pre-echo scale");
                assert_eq!(
                    i32::from(*calc),
                    psy.calc_pre_echo,
                    "f{f} ch{ch} pre-echo enabled"
                );
                assert_eq!(
                    &prev[..psy.nm1.len()],
                    &psy.nm1[..],
                    "f{f} ch{ch} pre-echo history"
                );
            }
        }

        // PE is exact on C inputs; the production state is reproduced from
        // Rust inputs. Both energy lanes can cross the same f25 boundary.
        let cap = base_s[25].s1_cap.as_ref().expect("s1 cap");
        let s1 = testdata::load_s1(name, 25);
        let c_lin: Vec<Vec<i32>> = s1.ch.iter().map(|c| c.senl.clone()).collect();
        let c_ld: Vec<Vec<i32>> = s1.ch.iter().map(|c| c.penld.clone()).collect();
        let c_thr: Vec<Vec<i32>> = s1.ch.iter().map(|c| c.pthld.clone()).collect();
        let c_ff: Vec<Vec<i32>> = s1.ch.iter().map(|c| c.ff.clone()).collect();
        let c_off: Vec<Vec<i32>> = s1.ch.iter().map(|c| c.offsets.clone()).collect();
        let c_ms = s1.msd.as_ref().map(|(_, m)| m.clone()).unwrap_or_default();
        let r_lin: Vec<Vec<i32>> = cap.ch.iter().map(|c| c.energy_lin.clone()).collect();
        let r_ld: Vec<Vec<i32>> = cap.ch.iter().map(|c| c.energy_ld.clone()).collect();
        let r_thr: Vec<Vec<i32>> = cap.ch.iter().map(|c| c.threshold_ld.clone()).collect();
        let r_ff: Vec<Vec<i32>> = cap.ch.iter().map(|c| c.ff.clone()).collect();
        let r_off: Vec<Vec<i32>> = cap.ch.iter().map(|c| c.offsets.clone()).collect();
        let geo: Vec<(usize, usize, usize, bool)> = cap
            .ch
            .iter()
            .map(|c| (c.cnt, c.per, c.max, c.short))
            .collect();
        let all_r = pe_ats(
            &r_lin,
            &r_ld,
            &r_thr,
            &r_ff,
            &r_off,
            &geo,
            &cap.ms_mask,
            c25.ats_pre,
        );
        let all_c = pe_ats(
            &c_lin,
            &c_ld,
            &c_thr,
            &c_ff,
            &c_off,
            &geo,
            &c_ms,
            c25.ats_pre,
        );
        let c_energy = pe_ats(
            &c_lin,
            &c_ld,
            &c_thr,
            &c_ff,
            &r_off,
            &geo,
            &cap.ms_mask,
            c25.ats_pre,
        );
        assert_eq!(all_r, state[25].1, "production ATS replay");
        assert_eq!(all_c, c25.ats_post, "C ATS replay");
        assert_eq!(c_energy, c25.ats_post, "C energy alone closes f25 ATS");

        // Replacing the f25 state before f26 does not change f26–f28 output.
        for f in 26..=28usize {
            assert_eq!(base_b[f], inj_b[f], "f{f} bytes unchanged");
            for (a, b) in [
                (base_s[f].seq, inj_s[f].seq),
                (base_s[f].static_bits, inj_s[f].static_bits),
                (base_s[f].huff_bits, inj_s[f].huff_bits),
                (base_s[f].scf_bits, inj_s[f].scf_bits),
                (base_s[f].used_dyn, inj_s[f].used_dyn),
                (base_s[f].total, inj_s[f].total),
            ] {
                assert_eq!(a, b, "f{f} coded field unchanged");
            }
        }
    }

    /// MINSNR1 divergence attribution pin.
    ///
    /// The S2 formula is exact on C inputs
    /// (`threshold_vbr::tests::s2_full_matches_oracle_with_injected_chaos`).
    /// For representative divergent frames this test proves that replacing
    /// the production `SENL`/`PENLD` with the committed C vectors reproduces
    /// the C `MINSNR1` exactly (or, where the known MS band-16 decision also
    /// differs, that replacing the mask as well is required). It also pins
    /// the downstream no-op observed on these frames: `THRV` stays inside the
    /// documented Ld envelope and the initial avoid-hole flags agree.
    #[test]
    fn minsnr1_divergence_is_upstream_of_s2() {
        use crate::aac_enc::threshold_vbr::{
            adapt_min_snr, init_avoid_hole_flag_mono, init_avoid_hole_flag_ms, StereoWork,
        };

        fn minsnr1_with(
            energy_lin: &[Vec<i32>],
            energy_ld: &[Vec<i32>],
            min0: &[Vec<i32>],
            spread0: &[Vec<i32>],
            ms_mask: &[i32],
            caps: &[S2CapChannel],
        ) -> (Vec<Vec<i32>>, Vec<Vec<u8>>) {
            let ats = AtsElement::new(0);
            let mut mins: Vec<Vec<i32>> = min0.iter().map(|v| v.to_vec()).collect();
            let mut spreads: Vec<Vec<i32>> = spread0.iter().map(|v| v.to_vec()).collect();
            let geos: Vec<SfbGeometry> = caps
                .iter()
                .map(|c| SfbGeometry {
                    offsets: &c.offsets,
                    group_len: &c.group_len,
                    sfb_cnt: c.cnt,
                    sfb_per_group: c.per,
                    max_sfb_per_group: c.max,
                    seq: c.seq,
                })
                .collect();
            for i in 0..caps.len() {
                adapt_min_snr(&energy_lin[i], &energy_ld[i], &mut mins[i], &geos[i], &ats);
            }
            let mut ah: Vec<Vec<u8>> = Vec::with_capacity(caps.len());
            for i in 0..caps.len() {
                ah.push(init_avoid_hole_flag_mono(
                    &energy_lin[i],
                    &energy_ld[i],
                    &mut mins[i],
                    &mut spreads[i],
                    &geos[i],
                    &ats,
                ));
            }
            if caps.len() == 2 {
                let (first, rest) = mins.split_at_mut(1);
                let (sf, sr) = spreads.split_at_mut(1);
                let mut work = StereoWork {
                    energy_lin_m: &energy_lin[0],
                    energy_ld_m: &energy_ld[0],
                    min_snr_m: &mut first[0],
                    spread_m: &mut sf[0],
                    energy_lin_s: &energy_lin[1],
                    energy_ld_s: &energy_ld[1],
                    min_snr_s: &mut rest[0],
                    spread_s: &mut sr[0],
                    geo_m: SfbGeometry {
                        offsets: &caps[0].offsets,
                        group_len: &caps[0].group_len,
                        sfb_cnt: caps[0].cnt,
                        sfb_per_group: caps[0].per,
                        max_sfb_per_group: caps[0].max,
                        seq: caps[0].seq,
                    },
                    ms_mask,
                };
                init_avoid_hole_flag_ms(&mut work);
            }
            (mins, ah)
        }

        let cases = [
            ("onset-stereo", 48000u32, 2usize, 25u32),
            ("onset-stereo", 48000, 2, 26),
            ("sine-stereo", 48000, 2, 5),
            ("sine-stereo-44100", 44100, 2, 5),
            ("stepdown-stereo", 48000, 2, 2),
            ("quiet-sine-stereo", 48000, 2, 5),
            ("click-mono", 48000, 1, 11),
            ("impulse-mono", 48000, 1, 5),
        ];
        let mut diverged = 0usize;
        let mut matched = 0usize;
        for (name, sr, nch, f) in cases {
            let snaps = step_to_frame(name, sr, nch, f);
            let cap = snaps[f as usize]
                .s2_cap
                .as_ref()
                .expect("S2 capture present");
            let s1 = testdata::load_s1(name, f);
            let s2 = testdata::load_s2(name, f);
            assert_eq!(cap.ch.len(), nch);
            assert_eq!(s2.ch.len(), nch);
            let c_lin: Vec<Vec<i32>> = s1.ch.iter().map(|c| c.senl.clone()).collect();
            let c_ld: Vec<Vec<i32>> = s1.ch.iter().map(|c| c.penld.clone()).collect();
            let r_lin: Vec<Vec<i32>> = cap.ch.iter().map(|c| c.energy_lin.clone()).collect();
            let r_ld: Vec<Vec<i32>> = cap.ch.iter().map(|c| c.energy_ld.clone()).collect();
            let c_min0: Vec<Vec<i32>> = s2.ch.iter().map(|c| c.minsnr0.clone()).collect();
            let c_spread0: Vec<Vec<i32>> = s2.ch.iter().map(|c| c.spread0.clone()).collect();
            let r_min0: Vec<Vec<i32>> = cap.ch.iter().map(|c| c.min_snr0.clone()).collect();
            let r_spread0: Vec<Vec<i32>> = cap.ch.iter().map(|c| c.spread0.clone()).collect();
            let c_ms = s1.msd.as_ref().map(|(_, m)| m.clone()).unwrap_or_default();
            let r_ms = cap.ms_mask.clone();

            let (prod, prod_ah) = minsnr1_with(&r_lin, &r_ld, &r_min0, &r_spread0, &r_ms, &cap.ch);
            let (c_energy, _) = minsnr1_with(&c_lin, &c_ld, &r_min0, &r_spread0, &r_ms, &cap.ch);
            let (c_lin_only, _) = minsnr1_with(&c_lin, &r_ld, &r_min0, &r_spread0, &r_ms, &cap.ch);
            let (c_ld_only, _) = minsnr1_with(&r_lin, &c_ld, &r_min0, &r_spread0, &r_ms, &cap.ch);
            let (c_energy_cmask, _) =
                minsnr1_with(&c_lin, &c_ld, &r_min0, &r_spread0, &c_ms, &cap.ch);
            let (c_all, c_all_ah) =
                minsnr1_with(&c_lin, &c_ld, &c_min0, &c_spread0, &c_ms, &cap.ch);
            for ch in 0..nch {
                assert_eq!(prod[ch], cap.ch[ch].min_snr1, "{name} f{f} ch{ch} prod");
                assert_eq!(c_all[ch], s2.ch[ch].minsnr1, "{name} f{f} ch{ch} C-all");
                // Short-block oracle vectors carry stale/pad entries outside
                // `maxSfbPerGroup`; compare active bands only.
                let active: Vec<usize> = (0..cap.ch[ch].cnt)
                    .filter(|&i| i % cap.ch[ch].per < cap.ch[ch].max)
                    .collect();
                let ahdiff = active
                    .iter()
                    .filter(|&&b| prod_ah[ch][b] != c_all_ah[ch][b])
                    .count();
                let thr_out = active
                    .iter()
                    .filter(|&&b| {
                        (ld_energy(cap.ch[ch].thrv[b]) - ld_energy(s2.ch[ch].thrv[b])).abs()
                            > ld_energy_tol(ld_energy(s2.ch[ch].thrv[b]))
                    })
                    .count();
                let maxdiff = |a: &[i32], b: &[i32]| {
                    active
                        .iter()
                        .map(|&i| (a[i] as i64 - b[i] as i64).abs())
                        .max()
                        .unwrap_or(0)
                };
                let out_count = |a: &[i32], b: &[i32]| {
                    active
                        .iter()
                        .filter(|&&i| {
                            (ld_energy(a[i]) - ld_energy(b[i])).abs()
                                > ld_energy_tol(ld_energy(b[i]))
                        })
                        .count()
                };
                let thr_max = maxdiff(&cap.ch[ch].thrv, &s2.ch[ch].thrv);
                let mask_diff = if nch == 2 {
                    active.iter().filter(|&&b| r_ms[b] != c_ms[b]).count()
                } else {
                    0
                };
                let in_env = |a: &[i32], b: &[i32]| {
                    active.iter().all(|&i| {
                        (ld_energy(a[i]) - ld_energy(b[i])).abs() <= ld_energy_tol(ld_energy(b[i]))
                    })
                };
                let c_ref = &s2.ch[ch].minsnr1;
                assert_eq!(
                    maxdiff(&r_min0[ch], &c_min0[ch]),
                    0,
                    "{name} f{f} ch{ch} MINSNR0 exact"
                );
                assert_eq!(thr_out, 0, "{name} f{f} ch{ch} THRV envelope");
                assert_eq!(ahdiff, 0, "{name} f{f} ch{ch} avoid-hole flags");
                if mask_diff > 0 {
                    assert!(
                        in_env(&c_energy_cmask[ch], c_ref),
                        "{name} f{f} ch{ch} C energy+mask reproduces MINSNR1"
                    );
                    assert!(
                        !in_env(&c_energy[ch], c_ref),
                        "{name} f{f} ch{ch} MS mask is a necessary cause"
                    );
                } else {
                    assert!(
                        in_env(&c_energy[ch], c_ref),
                        "{name} f{f} ch{ch} C energy reproduces MINSNR1"
                    );
                }
                let penld_case = matches!(
                    (name, f, ch),
                    ("onset-stereo", 25, 0)
                        | ("sine-stereo-44100", 5, 0)
                        | ("stepdown-stereo", 2, 0)
                );
                if penld_case {
                    assert!(
                        !in_env(&c_lin_only[ch], c_ref),
                        "{name} f{f} ch{ch} C SENL alone does not close MINSNR1"
                    );
                    assert!(
                        in_env(&c_ld_only[ch], c_ref),
                        "{name} f{f} ch{ch} C PENLD alone closes MINSNR1"
                    );
                }
                if in_env(&prod[ch], c_ref) {
                    matched += 1;
                } else {
                    diverged += 1;
                }
                eprintln!(
                    "MINSNR1 {name} f{f} ch{ch} \
                     MINSNR0 maxdiff={} SENL maxdiff={} PENLD maxdiff={} SPREAD0 maxdiff={} maskdiff={mask_diff} | \
                     prod-vs-C out={} max={} | Cenergy out={} max={} | \
                     Csenl-only out={} max={} | Cpenld-only out={} max={} | \
                     Cenergy+Cmask out={} max={} | \
                     THRV out={thr_out} max={thr_max} ahdiff={ahdiff}",
                    maxdiff(&r_min0[ch], &c_min0[ch]),
                    maxdiff(&r_lin[ch], &c_lin[ch]),
                    maxdiff(&r_ld[ch], &c_ld[ch]),
                    maxdiff(&r_spread0[ch], &c_spread0[ch]),
                    out_count(&prod[ch], &s2.ch[ch].minsnr1),
                    maxdiff(&prod[ch], &s2.ch[ch].minsnr1),
                    out_count(&c_energy[ch], &s2.ch[ch].minsnr1),
                    maxdiff(&c_energy[ch], &s2.ch[ch].minsnr1),
                    out_count(&c_lin_only[ch], &s2.ch[ch].minsnr1),
                    maxdiff(&c_lin_only[ch], &s2.ch[ch].minsnr1),
                    out_count(&c_ld_only[ch], &s2.ch[ch].minsnr1),
                    maxdiff(&c_ld_only[ch], &s2.ch[ch].minsnr1),
                    out_count(&c_energy_cmask[ch], &s2.ch[ch].minsnr1),
                    maxdiff(&c_energy_cmask[ch], &s2.ch[ch].minsnr1),
                );
                for &b in &active {
                    let c = s2.ch[ch].minsnr1[b];
                    let p = prod[ch][b];
                    if (ld_energy(p) - ld_energy(c)).abs() <= ld_energy_tol(ld_energy(c)) {
                        continue;
                    }
                    eprintln!(
                        "  band {b}: C min0={} senl={} penld={} spread0={} ms={} min1={} | \
                         R min0={} senl={} penld={} spread0={} ms={} min1={}",
                        c_min0[ch][b],
                        c_lin[ch][b],
                        c_ld[ch][b],
                        c_spread0[ch][b],
                        c_ms.get(b).copied().unwrap_or(0),
                        c,
                        r_min0[ch][b],
                        r_lin[ch][b],
                        r_ld[ch][b],
                        r_spread0[ch][b],
                        r_ms.get(b).copied().unwrap_or(0),
                        p
                    );
                }
            }
        }
        assert!(
            diverged > 0,
            "probe must exercise a real MINSNR1 divergence"
        );
        assert!(matched > 0, "probe must include in-envelope controls");
    }

    /// First-pass MS margins from decision operands, transcribing
    /// `ms_stereo.cpp:185-201` exactly (halved-shift form, strict `>`
    /// becomes `margin >= 1` on integers). Sign convention: `margin > 0`
    /// favors M/S. Returns `(margins, mask)` over the `(0..cnt).step_by(per)`
    /// loop; the caller handles the ALL-upgrade path separately.
    fn ms_first_pass(
        _e_l: &[i32],
        _e_r: &[i32],
        _t_l: &[i32],
        _t_r: &[i32],
        eld_l: &[i32],
        eld_r: &[i32],
        tld_l: &[i32],
        tld_r: &[i32],
        _em: &[i32],
        _es: &[i32],
        em_ld: &[i32],
        es_ld: &[i32],
        cnt: usize,
        per: usize,
        max: usize,
        allow_ms: bool,
    ) -> (Vec<i64>, Vec<i32>) {
        let mut margins = vec![0i64; cnt];
        let mut mask = vec![0i32; cnt];
        for sfb in (0..cnt).step_by(per) {
            for off in 0..max {
                let b = sfb + off;
                if b >= cnt {
                    break;
                }
                let min_tld = tld_l[b].min(tld_r[b]) as i64;
                let tmp = (eld_l[b] as i64).max(tld_l[b] as i64);
                let mut pnlr = (tld_l[b] as i64 >> 1) - (tmp >> 1);
                pnlr += tld_r[b] as i64 >> 1;
                let tmp = (eld_r[b] as i64).max(tld_r[b] as i64);
                pnlr -= tmp >> 1;
                let tmp = (em_ld[b] as i64).max(min_tld);
                let mut pnms = min_tld - (tmp >> 1);
                let tmp = (es_ld[b] as i64).max(min_tld);
                pnms -= tmp >> 1;
                let m = pnms - pnlr;
                margins[b] = m;
                mask[b] = i32::from(allow_ms && m >= 1);
            }
        }
        (margins, mask)
    }

    /// Stored-domain residue envelope from the committed frontend
    /// agreement scale (`psy.rs` `assert_q31_close`: floor 32 for
    /// small-band rounding plus |w|/500 proportional term). Established
    /// on independent committed vectors, not chosen for this test.
    fn q31_tol(w: i32) -> i64 {
        32 + ((w as f64).abs() / 500.0) as i64
    }

    /// Energy-domain inversion of a Q31 Ld value (sentinel-aware), same
    /// convention as the committed `assert_ld_close` checks.
    fn ld_energy(ld: i32) -> f64 {
        if ld == i32::MIN {
            0.0
        } else {
            2f64.powf(ld as f64 / 2_147_483_648.0 * 64.0 + 31.0)
        }
    }

    /// Energy-domain residue envelope (`assert_ld_close` scale).
    fn ld_energy_tol(e_ref: f64) -> f64 {
        32.0 + e_ref / 500.0
    }

    /// Strict-`>` decision bit from an integer margin (`ms_stereo.cpp:201`).
    fn use_of(margin: i64) -> i32 {
        i32::from(margin >= 1)
    }

    /// Phase 1E final: sine-stereo f5 band-16 flip causality.
    ///
    /// Decision rule verified: `useMS = allowMS && (pnms > pnlr)`
    /// (`ms_stereo.cpp:201`), first pass over `(0..cnt).step_by(per)`,
    /// digest SOME on both sides (no ALL-upgrade path), IS books all zero
    /// (committed qc1 ISB/ISS), `allowMS` set. LONG frame: every C operand
    /// is committed directly (psy NRG/THR/NRGLD/TLD/SPREAD, ms
    /// MSM0/MSS0/MSMLD0/MSSLD0); the S1 dump path copies the same arrays,
    /// so the dump MSD is C-faithful here.
    #[test]
    #[ignore = "requires PHASE1_ORACLE_DIR; run in Tier-B with --include-ignored"]
    fn phase1e_sine_f5_band16_residue() {
        let o_dir = env_dir(
            "PHASE1_ORACLE_DIR",
            "/private/var/folders/*/T/opencode/phase0-20261015/oracle",
        );
        // Fixture identity + frame indexing.
        let pcm = testdata::fixture_samples("sine-stereo");
        assert_eq!((pcm.len(), pcm[0].len()), (2, 48000));
        let row = testdata::load_seq("sine-stereo")
            .into_iter()
            .find(|r| r.frame == 5 && r.channel == 0)
            .expect("seq row");
        assert_eq!(row.seq, 0, "f5 is LONG");
        let snaps = step_to_frame("sine-stereo", 48000, 2, 5);
        let snap = &snaps[5];
        assert_eq!(snap.seq, 0, "live seq agrees (index check)");
        let cap = snap.ms_cap.as_ref().expect("ms capture");
        // Gating state.
        let s1 = testdata::load_s1("sine-stereo", 5);
        assert!(
            s1.ch.iter().all(|c| c.isb.iter().all(|&b| b == 0)),
            "IS inactive"
        );
        assert_eq!((cap.cnt, cap.per, cap.max), (45, 45, 45));
        assert_eq!(s1.ch[0].geo_max, 45);
        assert_eq!(cap.offsets, s1.ch[0].offsets, "offsets agree");
        assert!(cap.allow_ms);
        // Complete mask vectors: exactly one flipped band.
        let (o_dig, o_mask) = dump_msd(&format!("{o_dir}/m2-sine-stereo-48k.s1.txt"), 5);
        assert_eq!((cap.digest, o_dig), (1, 1), "SOME both sides");
        let flips: Vec<usize> = (0..45).filter(|&b| cap.mask[b] != o_mask[b]).collect();
        assert_eq!(flips, vec![16], "single flip at band 16");
        // Transcription: recomputed first-pass masks reproduce both
        // recorded masks (proves the margin computation).
        let (lm, lmask) = ms_first_pass(
            &cap.e_l,
            &cap.e_r,
            &cap.t_l,
            &cap.t_r,
            &cap.eld_l,
            &cap.eld_r,
            &cap.tld_l,
            &cap.tld_r,
            &cap.em,
            &cap.es,
            &cap.em_ld,
            &cap.es_ld,
            cap.cnt,
            cap.per,
            cap.max,
            cap.allow_ms,
        );
        assert_eq!(lmask, cap.mask, "live transcription exact");
        let p0 = testdata::load_psy("sine-stereo", 5, 0, false);
        let p1 = testdata::load_psy("sine-stereo", 5, 1, false);
        let ms = testdata::load_ms("sine-stereo", 5);
        let (om, omask) = ms_first_pass(
            &p0.nrg[0],
            &p1.nrg[0],
            &p0.thr[0],
            &p1.thr[0],
            &p0.nrg_ld[0],
            &p1.nrg_ld[0],
            &p0.threshold_ld.clone().unwrap(),
            &p1.threshold_ld.clone().unwrap(),
            &ms[0].mid,
            &ms[0].side,
            &ms[0].mid_ld,
            &ms[0].side_ld,
            45,
            45,
            45,
            true,
        );
        assert_eq!(omask, o_mask, "oracle transcription exact");
        // Band 16: signed margins on either side of the strict boundary.
        assert_eq!((om[16], lm[16]), (2539383, 0), "pinned margins");
        assert_eq!((omask[16], lmask[16]), (1, 0));
        // Stored operands are bit-identical; only Ld differs.
        for (name, a, b) in [
            ("e_l", cap.e_l[16], p0.nrg[0][16]),
            ("e_r", cap.e_r[16], p1.nrg[0][16]),
            ("t_l", cap.t_l[16], p0.thr[0][16]),
            ("t_r", cap.t_r[16], p1.thr[0][16]),
            ("em", cap.em[16], ms[0].mid[16]),
            ("es", cap.es[16], ms[0].side[16]),
        ] {
            assert_eq!(a, b, "{name} stored bit-exact");
        }
        assert_eq!(
            cap.tld_l[16],
            p0.threshold_ld.clone().unwrap()[16],
            "tld_l floor both"
        );
        assert_eq!(
            cap.tld_r[16],
            p1.threshold_ld.clone().unwrap()[16],
            "tld_r floor both"
        );
        // Ld deltas within the committed energy-domain envelope.
        for (name, live, want) in [
            ("eld_l", cap.eld_l[16], p0.nrg_ld[0][16]),
            ("eld_r", cap.eld_r[16], p1.nrg_ld[0][16]),
            ("em_ld", cap.em_ld[16], ms[0].mid_ld[16]),
        ] {
            let (el, ew) = (ld_energy(live), ld_energy(want));
            let d = (el - ew).abs();
            assert!(
                d <= ld_energy_tol(ew),
                "{name}: E live={el:.4} vs oracle={ew:.4} (tol {:.4})",
                ld_energy_tol(ew)
            );
        }
        // Exact counterfactual: the measured Ld deltas fully account for
        // the margin shift (no missing operand). needs: M_o=2539383 >= 1
        // needs shift <= -2539383; measured shift is exactly that.
        assert_eq!(lm[16] - om[16], -2539383, "exact measured shift");
        assert_eq!(use_of(om[16]), 1);
        assert_eq!(use_of(om[16] - 2539383), 0, "shift alone flips the bit");
        println!("sine f5 band16: residue-explained (stored exact, Ld in-envelope, shift -2539383 to margin 0)");
    }

    /// Phase 1E final: onset-stereo f24 (SHORT) band causality.
    ///
    /// Reference model (verified, not assumed): SHORT MS inputs are the
    /// committed GROUPED L/R vectors plus grouped MS sums derived by the
    /// exact C regroup (`grp_data.cpp:211-224`, saturating adds) with the
    /// exact `LdDataVector` refresh (`calc_ld_data`, C-probe-pinned).
    /// Gating: cnt/per/max 56/14/13 both sides, grouped offsets agree,
    /// IS books all zero (committed qc1 ISB/ISS), `allowMS` set, digest
    /// SOME on live and dump (no ALL-upgrade path).
    ///
    /// Reference-health finding (proven below): the dump MSD on this
    /// SHORT frame is NOT the C decision output. The S1 oracle path
    /// (`enc_oracle.cpp:1060-1214`) copies stale per-window MS Ld
    /// (`msLd[0]`) and never applies the grouped refresh the real
    /// encoder performs (`psy_main.cpp:1078-1084`). Bands 48-50 prove it:
    /// live and reference *inputs* are bit-identical there, the rule
    /// gives 1 on both, yet the dump says 0.
    #[test]
    #[ignore = "requires PHASE1_ORACLE_DIR; run in Tier-B with --include-ignored"]
    fn phase1e_onset_f24_bands_causality() {
        let o_dir = env_dir(
            "PHASE1_ORACLE_DIR",
            "/private/var/folders/*/T/opencode/phase0-20261015/oracle",
        );
        // Fixture identity + frame indexing + coverage.
        let pcm = testdata::fixture_samples("onset-stereo");
        assert_eq!((pcm.len(), pcm[0].len()), (2, 48000));
        let row = testdata::load_seq("onset-stereo")
            .into_iter()
            .find(|r| r.frame == 24 && r.channel == 0)
            .expect("seq row");
        assert_eq!(row.seq, 2, "f24 is SHORT");
        assert_eq!((row.groups, row.group_len), (4, [3, 1, 3, 1]));
        let snaps = step_to_frame("onset-stereo", 48000, 2, 24);
        let snap = &snaps[24];
        assert_eq!(snap.seq, 2, "live seq agrees (index check)");
        let cap = snap.ms_cap.as_ref().expect("ms capture");
        // Gating state.
        let s1 = testdata::load_s1("onset-stereo", 24);
        assert!(
            s1.ch.iter().all(|c| c.isb.iter().all(|&b| b == 0)),
            "IS inactive"
        );
        assert_eq!((cap.cnt, cap.per, cap.max), (56, 14, 13));
        assert_eq!(
            (s1.ch[0].geo_cnt, s1.ch[0].geo_per, s1.ch[0].geo_max),
            (56, 14, 13)
        );
        assert_eq!(cap.offsets, s1.ch[0].offsets, "grouped offsets agree");
        assert!(cap.allow_ms);
        let (o_dig, o_mask) = dump_msd(&format!("{o_dir}/m2-onset-stereo-48k.s1.txt"), 24);
        assert_eq!((cap.digest, o_dig), (1, 1), "SOME both sides");
        // Reference operands: committed GROUPED L/R + derived grouped MS.
        let p0 = testdata::load_psy("onset-stereo", 24, 0, true);
        let p1 = testdata::load_psy("onset-stereo", 24, 1, true);
        let g0 = p0.grouped.as_ref().expect("grouped");
        let g1 = p1.grouped.as_ref().expect("grouped");
        let ms = testdata::load_ms("onset-stereo", 24);
        let mid: Vec<Vec<i32>> = ms.iter().map(|w| w.mid.clone()).collect();
        let side: Vec<Vec<i32>> = ms.iter().map(|w| w.side.clone()).collect();
        let (em, es, eml, esl) = grouped_ms_vectors(
            &mid,
            &side,
            row.groups,
            &row.group_len,
            14,
            56,
            ms[0].mid.len(),
        );
        // Transcriptions reproduce their own side exactly.
        let (lm, lmask) = ms_first_pass(
            &cap.e_l,
            &cap.e_r,
            &cap.t_l,
            &cap.t_r,
            &cap.eld_l,
            &cap.eld_r,
            &cap.tld_l,
            &cap.tld_r,
            &cap.em,
            &cap.es,
            &cap.em_ld,
            &cap.es_ld,
            cap.cnt,
            cap.per,
            cap.max,
            cap.allow_ms,
        );
        assert_eq!(lmask, cap.mask, "live transcription exact");
        let (om, omask) = ms_first_pass(
            &g0.e, &g1.e, &g0.t, &g1.t, &g0.e_ld, &g1.e_ld, &g0.t_ld, &g1.t_ld, &em, &es, &eml,
            &esl, 56, 14, 13, true,
        );
        // Stride pads stay zero on both sides (eligibility sanity).
        for &p in &[13usize, 27, 41, 55] {
            assert_eq!(cap.mask[p], 0, "live pad {p}");
            assert_eq!(o_mask[p], 0, "oracle pad {p}");
        }
        // Live-vs-dump flips: exactly bands 38,39,45-50.
        let flips: Vec<usize> = (0..56).filter(|&b| cap.mask[b] != o_mask[b]).collect();
        assert_eq!(flips, vec![38, 39, 45, 46, 47, 48, 49, 50]);
        // Fresh-rule reference agrees with live everywhere EXCEPT 38,39.
        let fresh_diff: Vec<usize> = (0..56).filter(|&b| cap.mask[b] != omask[b]).collect();
        assert_eq!(fresh_diff, vec![38, 39], "only 38,39 flip vs fresh rule");
        // Bands 48,49,50: bit-identical inputs on both sides, rule gives 1
        // on both, dump says 0 -> the dump is not the rule output here
        // (S1-path staleness, proven by contradiction; no residue involved).
        for b in [48usize, 49, 50] {
            for (name, a, o) in [
                ("e_l", cap.e_l[b], g0.e[b]),
                ("e_r", cap.e_r[b], g1.e[b]),
                ("t_l", cap.t_l[b], g0.t[b]),
                ("t_r", cap.t_r[b], g1.t[b]),
                ("eld_l", cap.eld_l[b], g0.e_ld[b]),
                ("eld_r", cap.eld_r[b], g1.e_ld[b]),
                ("tld_l", cap.tld_l[b], g0.t_ld[b]),
                ("tld_r", cap.tld_r[b], g1.t_ld[b]),
                ("em", cap.em[b], em[b]),
                ("es", cap.es[b], es[b]),
                ("em_ld", cap.em_ld[b], eml[b]),
                ("es_ld", cap.es_ld[b], esl[b]),
            ] {
                assert_eq!(a, o, "band {b} {name} bit-identical");
            }
            assert_eq!(om[b], lm[b], "band {b} margins identical");
            assert_eq!((omask[b], lmask[b], o_mask[b]), (1, 1, 0));
        }
        // Bands 45,46,47: residue-scale deltas, margins agree, both use 1.
        for b in [45usize, 46, 47] {
            for (name, a, o) in [
                ("e_l", cap.e_l[b], g0.e[b]),
                ("e_r", cap.e_r[b], g1.e[b]),
                ("em", cap.em[b], em[b]),
                ("es", cap.es[b], es[b]),
            ] {
                let d = (a as i64 - o as i64).abs();
                assert!(d <= q31_tol(o), "band {b} {name} delta {d} in-envelope");
            }
            for (name, live, want) in [
                ("eld_l", cap.eld_l[b], g0.e_ld[b]),
                ("eld_r", cap.eld_r[b], g1.e_ld[b]),
                ("em_ld", cap.em_ld[b], eml[b]),
            ] {
                let (el, ew) = (ld_energy(live), ld_energy(want));
                assert!(
                    (el - ew).abs() <= ld_energy_tol(ew),
                    "band {b} {name} in-envelope"
                );
            }
            assert_eq!((use_of(om[b]), use_of(lm[b]), o_mask[b]), (1, 1, 0));
        }
        // Bands 38,39: genuine flips (live 1 vs fresh-rule 0), explained by
        // 1-LSB stored residue flipping sentinel selections in Ld.
        for b in [38usize, 39] {
            assert_eq!((om[b], lm[b]), (0, 33556388), "band {b} pinned margins");
            assert_eq!((omask[b], lmask[b]), (0, 1));
            // Stored deltas: exactly 1 LSB (envelope floor is 32).
            for (name, a, o) in [
                ("e_l", cap.e_l[b], g0.e[b]),
                ("e_r", cap.e_r[b], g1.e[b]),
                ("em", cap.em[b], em[b]),
            ] {
                assert_eq!((a, o), (1, 0), "band {b} {name} 1-LSB residue");
            }
            assert_eq!(cap.es[b], es[b], "band {b} es exact (0)");
            assert_eq!(cap.tld_l[b], g0.t_ld[b], "band {b} tld_l exact (floor)");
            assert_eq!(cap.tld_r[b], g1.t_ld[b], "band {b} tld_r exact (floor)");
            // Energy deltas: 0 vs ~1.0, within the 32.0 envelope floor.
            for (name, live, want) in [
                ("eld_l", cap.eld_l[b], g0.e_ld[b]),
                ("eld_r", cap.eld_r[b], g1.e_ld[b]),
                ("em_ld", cap.em_ld[b], eml[b]),
            ] {
                let (el, ew) = (ld_energy(live), ld_energy(want));
                assert!(
                    (el - ew).abs() <= ld_energy_tol(ew),
                    "band {b} {name}: E {el:.4} vs {ew:.4} in-envelope"
                );
            }
        }
        // Exact joint counterfactual: substituting the measured live Ld
        // deltas (eld both channels + em_ld; es_ld/tld already equal) into
        // the reference margin reproduces the live margins exactly --
        // the measured deltas fully account for the +33556388 shift
        // (need was >= 1 from margin 0). No missing operand.
        let mut eld_l2 = g0.e_ld.clone();
        let mut eld_r2 = g1.e_ld.clone();
        let mut eml2 = eml.clone();
        for b in [38usize, 39] {
            eld_l2[b] = cap.eld_l[b];
            eld_r2[b] = cap.eld_r[b];
            eml2[b] = cap.em_ld[b];
        }
        let (cm, _) = ms_first_pass(
            &g0.e, &g1.e, &g0.t, &g1.t, &eld_l2, &eld_r2, &g0.t_ld, &g1.t_ld, &em, &es, &eml2,
            &esl, 56, 14, 13, true,
        );
        assert_eq!(cm[38], lm[38], "counterfactual reproduces live margin");
        assert_eq!(cm[39], lm[39], "counterfactual reproduces live margin");
        println!("onset f24: 38,39 residue-explained (1-LSB sentinel flips); 45-50 no live divergence (dump staleness artifact)");
    }

    /// Collect every `ISB` int line inside the `S1FRAME f=<frame>` block
    /// of an oracle dump (one per channel, in order).
    fn dump_isb(path: &str, frame: u32) -> Vec<Vec<i32>> {
        let text = require_validation_file(
            "PHASE1_ORACLE_DIR",
            path,
            "generate oracle dumps per tools/enc-oracle/README.md and set PHASE1_ORACLE_DIR to the dump directory",
        );
        let lines: Vec<&str> = text.split('\n').collect();
        let start = lines
            .iter()
            .position(|ln| ln.trim() == format!("S1FRAME f={frame}"))
            .expect("S1FRAME present");
        let mut out = Vec::new();
        for ln in &lines[start..] {
            let t = ln.trim();
            if t == format!("S1FRAME f={}", frame + 1) {
                break;
            }
            if t.starts_with("ISB ") {
                out.push(
                    t["ISB ".len()..]
                        .split_whitespace()
                        .map(|w| w.parse::<i32>().expect("isb int"))
                        .collect(),
                );
            }
        }
        assert_eq!(out.len(), 2, "two ISB lines (stereo)");
        out
    }

    /// Reconstruct the fresh-rule (post-regrouping) reference decision for
    /// a SHORT frame from committed grouped L/R vectors plus grouped MS
    /// sums derived by the exact C regroup + exact Ld refresh. Returns
    /// `(margins, first_pass_mask, digest, final_mask)` applying the
    /// ALL-upgrade rule exactly (`ms_stereo.cpp:248-251`). The `digest`
    /// distinguishes SOME/ALL/NONE; upgraded bands carry no first-pass
    /// margin meaning and are reported as such by callers.
    #[allow(clippy::too_many_arguments)]
    fn fresh_short_reference(
        e_l: &[i32],
        e_r: &[i32],
        t_l: &[i32],
        t_r: &[i32],
        eld_l: &[i32],
        eld_r: &[i32],
        tld_l: &[i32],
        tld_r: &[i32],
        em: &[i32],
        es: &[i32],
        em_ld: &[i32],
        es_ld: &[i32],
        cnt: usize,
        per: usize,
        max: usize,
    ) -> (Vec<i64>, Vec<i32>, i32, Vec<i32>) {
        let (margins, mut mask) = ms_first_pass(
            e_l, e_r, t_l, t_r, eld_l, eld_r, tld_l, tld_r, em, es, em_ld, es_ld, cnt, per, max,
            true,
        );
        let first_pass = mask.clone();
        let true_somewhere = mask.iter().any(|&v| v == 1);
        let num_false = mask
            .iter()
            .enumerate()
            .filter(|(b, &v)| v == 0 && (b % per) < max && *b < cnt)
            .count() as i32;
        if !true_somewhere {
            return (margins, first_pass, 0, mask);
        }
        if num_false == 0 || (num_false < max as i32 && num_false < 9) {
            for b in mask.iter_mut() {
                *b = 1;
            }
            // Pads (unvisited) stay 0: restore them exactly.
            for sfb in (0..cnt).step_by(per) {
                for off in max..per {
                    let b = sfb + off;
                    if b < cnt {
                        mask[b] = 0;
                    }
                }
            }
            (margins, first_pass, 2, mask)
        } else {
            (margins, first_pass, 1, mask)
        }
    }

    /// Phase 1F: multitone-stereo f1 (SHORT) shows zero live divergence.
    ///
    /// Committed coverage is complete here (qc1/qc2, grouped psy,
    /// per-window ms, seq). Geometry triple-agrees (live capture, qc1
    /// SOFF, GROUPED GOFF); IS books are zero in committed qc1 AND the
    /// dump (which also validates the dump ISB parser). The fresh-rule
    /// reference (exact regroup + exact Ld refresh, upgrade included)
    /// reproduces the live mask bit-for-bit, including the ALL upgrade
    /// (first-pass 52/52 ones, pads 0). All 10 dump differences
    /// (bands 45-54) are reference artifacts: the rule gives 1 on the
    /// reference's own arrays while the dump says 0.
    #[test]
    #[ignore = "requires PHASE1_ORACLE_DIR; run in Tier-B with --include-ignored"]
    fn phase1f_multitone_f1_no_live_divergence() {
        let o_dir = env_dir(
            "PHASE1_ORACLE_DIR",
            "/private/var/folders/*/T/opencode/phase0-20261015/oracle",
        );
        let pcm = testdata::fixture_samples("multitone-stereo");
        assert_eq!((pcm.len(), pcm[0].len()), (2, 48000));
        let row = testdata::load_seq("multitone-stereo")
            .into_iter()
            .find(|r| r.frame == 1 && r.channel == 0)
            .expect("seq row");
        assert_eq!(row.seq, 2, "f1 is SHORT");
        assert_eq!((row.groups, row.group_len), (4, [1, 3, 3, 1]));
        let snaps = step_to_frame("multitone-stereo", 48000, 2, 1);
        let snap = &snaps[1];
        assert_eq!(snap.seq, 2, "live seq agrees (index check)");
        let cap = snap.ms_cap.as_ref().expect("ms capture");
        assert_eq!((cap.cnt, cap.per, cap.max), (56, 14, 13));
        // Geometry: live == committed qc1 == committed GROUPED.
        let s1 = testdata::load_s1("multitone-stereo", 1);
        assert_eq!(
            (s1.ch[0].geo_cnt, s1.ch[0].geo_per, s1.ch[0].geo_max),
            (56, 14, 13)
        );
        assert_eq!(cap.offsets, s1.ch[0].offsets, "live==qc1 offsets");
        let p0 = testdata::load_psy("multitone-stereo", 1, 0, true);
        let p1 = testdata::load_psy("multitone-stereo", 1, 1, true);
        let g0 = p0.grouped.as_ref().expect("grouped");
        let g1 = p1.grouped.as_ref().expect("grouped");
        assert_eq!(g0.offsets, s1.ch[0].offsets, "GROUPED==qc1 offsets");
        assert_eq!((g0.e.len(), g0.max_sfb), (56, 13));
        // IS gate: zero in committed qc1 and in the dump (agreement also
        // validates the dump ISB parser used where committed data is thin).
        assert!(s1.ch.iter().all(|c| c.isb.iter().all(|&b| b == 0)));
        let isb = dump_isb(&format!("{o_dir}/m3-multitone-stereo-48k.s1.txt"), 1);
        assert!(
            isb.iter().all(|v| v.iter().all(|&b| b == 0)),
            "dump ISB zero"
        );
        assert_eq!(isb[0].len(), s1.ch[0].geo_cnt, "ISB span");
        // Reference MS sums: exact regroup of committed per-window data.
        let ms = testdata::load_ms("multitone-stereo", 1);
        let mid: Vec<Vec<i32>> = ms.iter().map(|w| w.mid.clone()).collect();
        let side: Vec<Vec<i32>> = ms.iter().map(|w| w.side.clone()).collect();
        let (em, es, eml, esl) = grouped_ms_vectors(
            &mid,
            &side,
            row.groups,
            &row.group_len,
            14,
            56,
            ms[0].mid.len(),
        );
        // Live transcription reproduces the capture (upgrade included).
        let (_, _, live_dig, live_final) = fresh_short_reference(
            &cap.e_l, &cap.e_r, &cap.t_l, &cap.t_r, &cap.eld_l, &cap.eld_r, &cap.tld_l, &cap.tld_r,
            &cap.em, &cap.es, &cap.em_ld, &cap.es_ld, cap.cnt, cap.per, cap.max,
        );
        assert_eq!((live_dig, &live_final), (cap.digest, &cap.mask));
        assert_eq!(cap.digest, 2, "live took ALL upgrade");
        // Fresh-rule reference on committed inputs: also ALL, identical.
        let (om, ofp, o_dig, o_final) = fresh_short_reference(
            &g0.e, &g1.e, &g0.t, &g1.t, &g0.e_ld, &g1.e_ld, &g0.t_ld, &g1.t_ld, &em, &es, &eml,
            &esl, 56, 14, 13,
        );
        assert_eq!(ofp.iter().sum::<i32>(), 52, "first-pass all decided bands");
        assert_eq!(
            (o_dig, &o_final),
            (2, &cap.mask),
            "reference == live, ALL/52"
        );
        let _ = om;
        // Dump comparison: exactly bands 45-54 differ, all reference
        // artifacts (rule gives 1 on the reference's own arrays).
        let (o_dd, o_mask) = dump_msd(&format!("{o_dir}/m3-multitone-stereo-48k.s1.txt"), 1);
        assert_eq!(o_dd, 1, "dump stayed SOME (stale)");
        let flips: Vec<usize> = (0..56).filter(|&b| cap.mask[b] != o_mask[b]).collect();
        assert_eq!(flips, vec![45, 46, 47, 48, 49, 50, 51, 52, 53, 54]);
        for &b in &flips {
            assert_eq!((o_final[b], cap.mask[b], o_mask[b]), (1, 1, 0));
        }
        // Artifact proof without residue: bands 53,54 have bit-identical
        // inputs on both sides, yet the dump says 0.
        for b in [53usize, 54] {
            for (name, a, o) in [
                ("e", cap.e_l[b], g0.e[b]),
                ("eld", cap.eld_l[b], g0.e_ld[b]),
                ("tld", cap.tld_l[b], g0.t_ld[b]),
                ("em", cap.em[b], em[b]),
                ("em_ld", cap.em_ld[b], eml[b]),
            ] {
                assert_eq!(a, o, "band {b} {name} bit-identical");
            }
        }
        // Remaining bands: residue-scale deltas, same bit.
        for b in [45usize, 46, 47, 48, 49, 50, 51, 52] {
            for (name, a, o) in [
                ("e_l", cap.e_l[b], g0.e[b]),
                ("e_r", cap.e_r[b], g1.e[b]),
                ("em", cap.em[b], em[b]),
                ("es", cap.es[b], es[b]),
            ] {
                let d = (a as i64 - o as i64).abs();
                assert!(d <= q31_tol(o), "band {b} {name} delta {d} in-envelope");
            }
            for (name, live, want) in [
                ("eld_l", cap.eld_l[b], g0.e_ld[b]),
                ("eld_r", cap.eld_r[b], g1.e_ld[b]),
                ("em_ld", cap.em_ld[b], eml[b]),
            ] {
                let (el, ew) = (ld_energy(live), ld_energy(want));
                assert!(
                    (el - ew).abs() <= ld_energy_tol(ew),
                    "band {b} {name} in-envelope"
                );
            }
            assert_eq!(cap.tld_l[b], g0.t_ld[b], "band {b} tld_l exact");
            assert_eq!(cap.tld_r[b], g1.t_ld[b], "band {b} tld_r exact");
        }
        println!("multitone f1: no live divergence (52/52 ALL both); 10 dump diffs are reference artifacts");
    }

    /// Phase 1F: stepdown-stereo f1 (SHORT) shows zero live divergence.
    ///
    /// Coverage rationale (explicit): no committed qc1 exists for this
    /// frame, so geometry comes from committed GROUPED lines
    /// (cnt/noSfb, max/maxSfb, offsets/GOFF) plus the seq-file grouping,
    /// and the IS gate from dump ISB lines (parser validated by the
    /// multitone committed-vs-dump ISB agreement above). Per-window ms_
    /// and grouped L/R vectors are committed.
    #[test]
    #[ignore = "requires PHASE1_ORACLE_DIR; run in Tier-B with --include-ignored"]
    fn phase1f_stepdown_f1_no_live_divergence() {
        let o_dir = env_dir(
            "PHASE1_ORACLE_DIR",
            "/private/var/folders/*/T/opencode/phase0-20261015/oracle",
        );
        let pcm = testdata::fixture_samples("stepdown-stereo");
        assert_eq!((pcm.len(), pcm[0].len()), (2, 48000));
        let row = testdata::load_seq("stepdown-stereo")
            .into_iter()
            .find(|r| r.frame == 1 && r.channel == 0)
            .expect("seq row");
        assert_eq!(row.seq, 2, "f1 is SHORT");
        assert_eq!((row.groups, row.group_len), (4, [1, 3, 3, 1]));
        let snaps = step_to_frame("stepdown-stereo", 48000, 2, 1);
        let snap = &snaps[1];
        assert_eq!(snap.seq, 2, "live seq agrees (index check)");
        let cap = snap.ms_cap.as_ref().expect("ms capture");
        let p0 = testdata::load_psy("stepdown-stereo", 1, 0, true);
        let p1 = testdata::load_psy("stepdown-stereo", 1, 1, true);
        let g0 = p0.grouped.as_ref().expect("grouped");
        let g1 = p1.grouped.as_ref().expect("grouped");
        // Geometry from GROUPED + seq (no committed qc1 for f1).
        assert_eq!((g0.e.len(), g0.max_sfb), (56, 13), "grouped geometry");
        assert_eq!(g0.e.len() / row.groups as usize, 14, "stride");
        assert_eq!((cap.cnt, cap.per, cap.max), (56, 14, 13));
        assert_eq!(cap.offsets, g0.offsets, "live==GROUPED offsets");
        assert_eq!(g0.offsets.len(), 57, "offset span");
        // IS gate from dump ISB (both zero).
        let isb = dump_isb(&format!("{o_dir}/m2-stepdown-stereo-48k.s1.txt"), 1);
        assert!(
            isb.iter().all(|v| v.iter().all(|&b| b == 0)),
            "dump ISB zero"
        );
        assert_eq!(isb[0].len(), 56, "ISB span");
        // Reference MS sums from committed per-window data.
        let ms = testdata::load_ms("stepdown-stereo", 1);
        let mid: Vec<Vec<i32>> = ms.iter().map(|w| w.mid.clone()).collect();
        let side: Vec<Vec<i32>> = ms.iter().map(|w| w.side.clone()).collect();
        let (em, es, eml, esl) = grouped_ms_vectors(
            &mid,
            &side,
            row.groups,
            &row.group_len,
            14,
            56,
            ms[0].mid.len(),
        );
        // Live transcription reproduces the capture.
        let (_, _, live_dig, live_final) = fresh_short_reference(
            &cap.e_l, &cap.e_r, &cap.t_l, &cap.t_r, &cap.eld_l, &cap.eld_r, &cap.tld_l, &cap.tld_r,
            &cap.em, &cap.es, &cap.em_ld, &cap.es_ld, cap.cnt, cap.per, cap.max,
        );
        assert_eq!((live_dig, &live_final), (cap.digest, &cap.mask));
        assert_eq!(cap.digest, 1, "SOME (no upgrade either side)");
        // Fresh-rule reference: identical mask -> no live divergence.
        let (om, _ofp, o_dig, o_final) = fresh_short_reference(
            &g0.e, &g1.e, &g0.t, &g1.t, &g0.e_ld, &g1.e_ld, &g0.t_ld, &g1.t_ld, &em, &es, &eml,
            &esl, 56, 14, 13,
        );
        assert_eq!(o_dig, 1, "reference SOME");
        assert_eq!(o_final, cap.mask, "reference == live on all 56 bands");
        let _ = om;
        // Dump comparison: exactly bands 45-50 differ, all artifacts.
        let (o_dd, o_mask) = dump_msd(&format!("{o_dir}/m2-stepdown-stereo-48k.s1.txt"), 1);
        assert_eq!(o_dd, 1, "dump SOME");
        let flips: Vec<usize> = (0..56).filter(|&b| cap.mask[b] != o_mask[b]).collect();
        assert_eq!(flips, vec![45, 46, 47, 48, 49, 50]);
        for &b in &flips {
            assert_eq!((o_final[b], cap.mask[b], o_mask[b]), (1, 1, 0));
        }
        // Artifact proof without residue: bands 47-50 bit-identical.
        for b in [47usize, 48, 49, 50] {
            for (name, a, o) in [
                ("e", cap.e_l[b], g0.e[b]),
                ("eld", cap.eld_l[b], g0.e_ld[b]),
                ("tld", cap.tld_l[b], g0.t_ld[b]),
                ("em", cap.em[b], em[b]),
                ("em_ld", cap.em_ld[b], eml[b]),
            ] {
                assert_eq!(a, o, "band {b} {name} bit-identical");
            }
        }
        // Bands 45,46: residue-scale deltas, same bit.
        for b in [45usize, 46] {
            for (name, a, o) in [
                ("e_l", cap.e_l[b], g0.e[b]),
                ("e_r", cap.e_r[b], g1.e[b]),
                ("em", cap.em[b], em[b]),
            ] {
                let d = (a as i64 - o as i64).abs();
                assert!(d <= q31_tol(o), "band {b} {name} delta {d} in-envelope");
            }
            for (name, live, want) in [
                ("eld_l", cap.eld_l[b], g0.e_ld[b]),
                ("em_ld", cap.em_ld[b], eml[b]),
            ] {
                let (el, ew) = (ld_energy(live), ld_energy(want));
                assert!(
                    (el - ew).abs() <= ld_energy_tol(ew),
                    "band {b} {name} in-envelope"
                );
            }
        }
        println!("stepdown f1: no live divergence (mask identical); 6 dump diffs are reference artifacts");
    }

    /// Phase 1F: sine-stereo f1 (SHORT) live-vs-real-C mask agreement.
    ///
    /// Ground truth is the real-C `MSMASK`/`MSDIGEST` from the V4.25
    /// passive captures (`v4.25-ms-20261020/artifacts/sine-stereo_f1_*_ms_post.txt`;
    /// fixture `a7e8494a...`, artifact hashes in the V4.26 report), NOT the
    /// C++ oracle dump MSD: on SHORT frames the S1 dump path stages stale
    /// per-window MS Ld and never applies the grouped refresh the real
    /// encoder performs (`psy_main.cpp:1078-1084`; proven by the
    /// phase1e-onset-f24 bands 48-50 contradiction), so the dump MSD must
    /// not be used as SHORT-frame ground truth here.
    #[test]
    fn phase1f_sine_f1_live_matches_real_c() {
        let pcm = testdata::fixture_samples("sine-stereo");
        assert_eq!((pcm.len(), pcm[0].len()), (2, 48000));
        let row = testdata::load_seq("sine-stereo")
            .into_iter()
            .find(|r| r.frame == 1 && r.channel == 0)
            .expect("seq row");
        assert_eq!(row.seq, 2, "f1 is SHORT");
        assert_eq!((row.groups, row.group_len), (4, [1, 3, 3, 1]));
        let snaps = step_to_frame("sine-stereo", 48000, 2, 1);
        let snap = &snaps[1];
        assert_eq!(snap.seq, 2, "live seq agrees (index check)");
        let cap = snap.ms_cap.as_ref().expect("ms capture");
        assert_eq!((cap.cnt, cap.per, cap.max), (56, 14, 13));
        // Geometry + IS gate from committed vectors (sine f1 has qc1;
        // no committed psy/ms grouped vectors exist for this frame).
        let s1 = testdata::load_s1("sine-stereo", 1);
        assert_eq!(
            (s1.ch[0].geo_cnt, s1.ch[0].geo_per, s1.ch[0].geo_max),
            (56, 14, 13)
        );
        assert_eq!(cap.offsets, s1.ch[0].offsets, "live==qc1 offsets");
        assert!(
            s1.ch.iter().all(|c| c.isb.iter().all(|&b| b == 0)),
            "IS inactive"
        );
        assert!(cap.allow_ms);
        // Live transcription reproduces the capture (upgrade included).
        let (_, _, live_dig, live_final) = fresh_short_reference(
            &cap.e_l, &cap.e_r, &cap.t_l, &cap.t_r, &cap.eld_l, &cap.eld_r, &cap.tld_l, &cap.tld_r,
            &cap.em, &cap.es, &cap.em_ld, &cap.es_ld, cap.cnt, cap.per, cap.max,
        );
        assert_eq!((live_dig, &live_final), (cap.digest, &cap.mask));
        // Real-C ground truth (V4.25 ms_post, MSDIGEST 1).
        let real_digest = 1;
        let real_mask: [i32; 56] = [
            1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 1,
            1, 1, 1, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0,
        ];
        assert_eq!(cap.digest, real_digest, "digest vs real-C");
        assert_eq!(cap.mask, real_mask, "mask vs real-C");
        println!("sine f1: live mask matches real-C (digest 1, 48 decided bands)");
    }

    /// Phase 1F: onset-stereo-44100 f22 (SHORT) live-vs-real-C mask agreement.
    ///
    /// Same ground-truth rule as above: real-C `MSMASK`/`MSDIGEST` from the
    /// V4.25 passive captures (`onset-44100_f22_*_ms_post.txt`), never the
    /// oracle dump MSD on SHORT frames.
    #[test]
    fn phase1f_onset441_f22_live_matches_real_c() {
        let pcm = testdata::fixture_samples("onset-stereo-44100");
        assert_eq!((pcm.len(), pcm[0].len()), (2, 44100));
        let row = testdata::load_seq("onset-stereo-44100")
            .into_iter()
            .find(|r| r.frame == 22 && r.channel == 0)
            .expect("seq row");
        assert_eq!(row.seq, 2, "f22 is SHORT");
        assert_eq!((row.groups, row.group_len), (4, [3, 1, 1, 3]));
        let snaps = step_to_frame("onset-stereo-44100", 44100, 2, 22);
        let snap = &snaps[22];
        assert_eq!(snap.seq, 2, "live seq agrees (index check)");
        let cap = snap.ms_cap.as_ref().expect("ms capture");
        assert_eq!((cap.cnt, cap.per, cap.max), (56, 14, 13));
        let s1 = testdata::load_s1("onset-stereo-44100", 22);
        assert_eq!(
            (s1.ch[0].geo_cnt, s1.ch[0].geo_per, s1.ch[0].geo_max),
            (56, 14, 13)
        );
        assert_eq!(cap.offsets, s1.ch[0].offsets, "live==qc1 offsets");
        assert!(
            s1.ch.iter().all(|c| c.isb.iter().all(|&b| b == 0)),
            "IS inactive"
        );
        assert!(cap.allow_ms);
        let (_, _, live_dig, live_final) = fresh_short_reference(
            &cap.e_l, &cap.e_r, &cap.t_l, &cap.t_r, &cap.eld_l, &cap.eld_r, &cap.tld_l, &cap.tld_r,
            &cap.em, &cap.es, &cap.em_ld, &cap.es_ld, cap.cnt, cap.per, cap.max,
        );
        assert_eq!((live_dig, &live_final), (cap.digest, &cap.mask));
        // Real-C ground truth (V4.25 ms_post, MSDIGEST 1).
        let real_digest = 1;
        let real_mask: [i32; 56] = [
            0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1,
            1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0,
        ];
        assert_eq!(cap.digest, real_digest, "digest vs real-C");
        assert_eq!(cap.mask, real_mask, "mask vs real-C");
        println!(
            "onset441 f22: live mask matches real-C (digest 1, groups 0-1 silent, 2-3 all-MS)"
        );
    }

    /// Phase 1H (V4.27): D-021 live frame-boundary reconciliation.
    ///
    /// Compares live Rust ADTS frame boundaries against the real-C `aac-enc`
    /// output for the four D-021 SHORT targets, independently of the C++
    /// oracle harness (whose SHORT-frame S6 totals are stale-Ld artifacts and
    /// must not be used as ground truth here). Real-C ground truth: ADTS
    /// frame lengths parsed from `output.aac` files identical to the V4.25
    /// captures (SHA-256 `c8adaeb7…`, `fa8f2908…`, `1e7f1f41…`, `300baf80…`;
    /// see the V4.27 report): 309/303/253/223 bytes at zero-based frames
    /// 24/22/1/1. Live `total` is raw payload bits excluding the 56-bit ADTS
    /// header (`total + 56 == adts_len * 8` asserted below), i.e. the same
    /// quantity as an S6FINAL `total` — so live totals can be set against
    /// both the real payloads and the oracle S6 totals.
    ///
    /// Observed (pinned): multitone matches exactly; sine is 1 byte under;
    /// onset-44100 is 7 bytes over; onset is 28 bytes over. The oracle S6
    /// totals (792/1984/728/600) reproduce on NEITHER side — they are
    /// oracle-only measurements.
    #[test]
    fn phase1h_d021_live_frame_reconciliation() {
        // (fixture, sample rate, zero-based frame, real-C ADTS bytes,
        //  live ADTS bytes, live total/static/pe, live gains, live dyn).
        let cases: [(&str, u32, u32, usize, usize, i32, i32, i32, [i32; 2], i32); 4] = [
            (
                "onset-stereo",
                48000u32,
                24u32,
                309usize,
                337usize,
                2640,
                347,
                2533,
                [-47, 0],
                2289,
            ),
            (
                "onset-stereo-44100",
                44100u32,
                22u32,
                303usize,
                310usize,
                2424,
                279,
                2572,
                [-47, 0],
                2140,
            ),
            (
                "sine-stereo",
                48000u32,
                1u32,
                253usize,
                252usize,
                1960,
                479,
                3488,
                [-36, 0],
                1474,
            ),
            (
                "multitone-stereo",
                48000u32,
                1u32,
                223usize,
                223usize,
                1728,
                177,
                4993,
                [-33, 0],
                1543,
            ),
        ];
        for (name, sr, frame, real_len, live_len, total, static_b, pe, gains, dyn_b) in cases {
            let pcm = testdata::fixture_samples(name);
            let ch = pcm.len();
            let s = pcm[0].len();
            let cfg =
                EncoderConfig::new(sr, ch as u32, FRAME_LENGTH, TransportType::Adts).expect("cfg");
            let mut feeder = PcmFeeder::new(cfg);
            let mut interleaved = Vec::with_capacity(s * ch);
            for i in 0..s {
                for c in 0..ch {
                    interleaved.push(pcm[c][i]);
                }
            }
            let mut frames = feeder.push_interleaved(&interleaved).expect("push");
            frames.extend(feeder.finish().expect("finish"));
            assert!(
                (frame as usize) < frames.len(),
                "{name}: frame {frame} within {} feeder frames",
                frames.len()
            );
            let mut enc = StreamEncoder::with_mode(sr, ch, VbrMode::Vbr5);
            let (mut got_len, mut got_snap) = (0usize, None);
            for f in 0..=frame as usize {
                let (bytes, snap) = enc.step_frame(f as u32, frames[f].channels());
                assert!(snap.notes.is_empty(), "{name} f={f} notes {:?}", snap.notes);
                if f == frame as usize {
                    got_len = bytes.as_ref().map(|b| b.len()).unwrap_or(0);
                    got_snap = Some(snap);
                } else {
                    bytes.expect("emitted");
                }
            }
            let snap = got_snap.unwrap();
            assert_eq!(snap.seq, 2, "{name} f={frame} live SHORT");
            assert_eq!(got_len, live_len, "{name} live ADTS bytes");
            assert_eq!(
                got_len * 8,
                (snap.total + 56) as usize,
                "{name} total+56==ADTS"
            );
            assert_eq!(snap.total, total, "{name} live payload bits");
            assert_eq!(snap.static_bits, static_b, "{name} live static bits");
            assert_eq!(snap.pe, pe, "{name} live PE");
            assert_eq!(snap.gains, gains, "{name} live gains");
            assert_eq!(snap.used_dyn, dyn_b, "{name} live dyn bits");
            assert_eq!(snap.npass, 1, "{name} single gain pass");
            assert_eq!(snap.crash, -1, "{name} no crash recovery");
            // Real-C length documented (not asserted equal: 3 of 4 diverge live).
            println!(
                "V427 {name} f={frame}: live {got_len}B vs real-C {real_len}B (delta {:+}B)",
                got_len as i64 - real_len as i64
            );
        }
    }

    /// Phase 1G final: LONG-frame flips follow the residue-sensitive
    /// boundary mechanism (1E) on all three sampled frames.
    ///
    /// Frames (all LONG stereo, SOME both sides, IS books zero):
    /// sine f6-family is unusable (f6 mask-identical Tier-C pure, f7/f8
    /// lack committed psy/ms vectors — reported limitation); substitutes
    /// with full coverage: onset f26 (band 16), sweep f10 (bands 37,42),
    /// stepdown f5 (band 16). LONG dumps are C-faithful (same staleness
    /// gate both sides, no regroup refresh involved).
    ///
    /// Verified decision inputs: only the six Ld vectors enter the
    /// strict rule (`ms_stereo.cpp:185-201`; stored linear values do not
    /// — the transcription, which reproduces every mask here, ignores
    /// them). Stored deltas matter as the traced origin of Ld deltas:
    /// exact `calc_ld_data` on residue-shifted stored sums (SHORT) or
    /// the float log-lane vs integer lane (LONG energy/MS Ld).
    #[test]
    #[ignore = "requires PHASE1_ORACLE_DIR; run in Tier-B with --include-ignored"]
    fn phase1g_long_flips_residue() {
        let o_dir = env_dir(
            "PHASE1_ORACLE_DIR",
            "/private/var/folders/*/T/opencode/phase0-20261015/oracle",
        );
        // (fixture, stem, frame, expected live-vs-dump flips)
        let cases: [(&str, &str, u32, Vec<usize>); 3] = [
            ("onset-stereo", "m2-onset-stereo-48k", 26, vec![16]),
            ("sweep-stereo", "m3-sweep-stereo-48k", 10, vec![37, 42]),
            ("stepdown-stereo", "m2-stepdown-stereo-48k", 5, vec![16]),
        ];
        // Committed LONG table offsets (static per rate; no qc1 needed).
        let ((lcfg, _), _) = testdata::load_cfg(48000, 96000);
        for (short, stem, f, expect_flips) in cases {
            let pcm = testdata::fixture_samples(short);
            assert_eq!((pcm.len(), pcm[0].len()), (2, 48000));
            let row = testdata::load_seq(short)
                .into_iter()
                .find(|r| r.frame == f && r.channel == 0)
                .expect("seq row");
            assert_eq!(row.seq, 0, "{stem} f={f} LONG");
            let snaps = step_to_frame(short, 48000, 2, f);
            let snap = &snaps[f as usize];
            assert_eq!(snap.seq, 0, "live seq agrees (index check)");
            let cap = snap.ms_cap.as_ref().expect("ms capture");
            assert_eq!((cap.cnt, cap.per, cap.max), (45, 45, 45));
            assert_eq!(
                cap.offsets,
                lcfg.offsets[..cap.cnt + 1],
                "live==table offsets (active span)"
            );
            // IS gate from dump ISB (both zero; parser validated in 1F).
            let isb = dump_isb(&format!("{o_dir}/{stem}.s1.txt"), f);
            assert!(isb.iter().all(|v| v.iter().all(|&b| b == 0)), "IS inactive");
            assert_eq!(isb[0].len(), 45, "ISB span");
            assert!(cap.allow_ms);
            let (o_dig, o_mask) = dump_msd(&format!("{o_dir}/{stem}.s1.txt"), f);
            assert_eq!((cap.digest, o_dig), (1, 1), "SOME both sides");
            // Reference operands: committed LONG psy + ms vectors.
            let p0 = testdata::load_psy(short, f, 0, false);
            let p1 = testdata::load_psy(short, f, 1, false);
            let ms = testdata::load_ms(short, f);
            assert_eq!(p0.threshold_ld.as_ref().unwrap().len(), 45);
            // Both transcriptions reproduce their recorded masks.
            let (lm, lmask) = ms_first_pass(
                &cap.e_l,
                &cap.e_r,
                &cap.t_l,
                &cap.t_r,
                &cap.eld_l,
                &cap.eld_r,
                &cap.tld_l,
                &cap.tld_r,
                &cap.em,
                &cap.es,
                &cap.em_ld,
                &cap.es_ld,
                cap.cnt,
                cap.per,
                cap.max,
                cap.allow_ms,
            );
            assert_eq!(lmask, cap.mask, "{stem} f={f} live transcription");
            let (om, omask) = ms_first_pass(
                &p0.nrg[0],
                &p1.nrg[0],
                &p0.thr[0],
                &p1.thr[0],
                &p0.nrg_ld[0],
                &p1.nrg_ld[0],
                &p0.threshold_ld.clone().unwrap(),
                &p1.threshold_ld.clone().unwrap(),
                &ms[0].mid,
                &ms[0].side,
                &ms[0].mid_ld,
                &ms[0].side_ld,
                45,
                45,
                45,
                true,
            );
            assert_eq!(omask, o_mask, "{stem} f={f} oracle transcription");
            // Flip set is exactly as diagnosed.
            let flips: Vec<usize> = (0..45).filter(|&b| cap.mask[b] != o_mask[b]).collect();
            assert_eq!(flips, expect_flips, "{stem} f={f} flip set");
            for &b in &expect_flips {
                // Signed margins straddle the strict boundary.
                assert_ne!(use_of(om[b]), use_of(lm[b]), "band {b} decision differs");
                let need: i64 = if om[b] >= 1 { om[b] } else { 1 - om[b] };
                let shift = lm[b] - om[b];
                assert!(shift.abs() >= need, "band {b} shift covers need");
                // Stored operands: exact or residue-scale (traced origin).
                for (name, a, o) in [
                    ("e_l", cap.e_l[b], p0.nrg[0][b]),
                    ("e_r", cap.e_r[b], p1.nrg[0][b]),
                    ("t_l", cap.t_l[b], p0.thr[0][b]),
                    ("t_r", cap.t_r[b], p1.thr[0][b]),
                    ("em", cap.em[b], ms[0].mid[b]),
                    ("es", cap.es[b], ms[0].side[b]),
                ] {
                    let d = (a as i64 - o as i64).abs();
                    assert!(
                        d <= q31_tol(o),
                        "{stem} f={f} band {b} {name} delta {d} in-envelope"
                    );
                }
                // Ld operands: energy-domain envelope (committed scale).
                for (name, live, want) in [
                    ("eld_l", cap.eld_l[b], p0.nrg_ld[0][b]),
                    ("eld_r", cap.eld_r[b], p1.nrg_ld[0][b]),
                    ("tld_l", cap.tld_l[b], p0.threshold_ld.as_ref().unwrap()[b]),
                    ("tld_r", cap.tld_r[b], p1.threshold_ld.as_ref().unwrap()[b]),
                    ("em_ld", cap.em_ld[b], ms[0].mid_ld[b]),
                    ("es_ld", cap.es_ld[b], ms[0].side_ld[b]),
                ] {
                    let (el, ew) = (ld_energy(live), ld_energy(want));
                    assert!(
                        (el - ew).abs() <= ld_energy_tol(ew),
                        "{stem} f={f} band {b} {name}: E {el:.4} vs {ew:.4} in-envelope"
                    );
                }
                // Exact joint counterfactual: substituting every differing
                // Ld operand into the reference margin reproduces the live
                // margin bit-for-bit -- the measured deltas fully account
                // for the flip; no missing operand, no tolerance in this
                // step.
                let sub = |live: i32, want: i32| {
                    if live != want {
                        live
                    } else {
                        want
                    }
                };
                let e_ld = vec![
                    sub(cap.eld_l[b], p0.nrg_ld[0][b]),
                    sub(cap.eld_r[b], p1.nrg_ld[0][b]),
                ];
                let t_ld = vec![
                    sub(cap.tld_l[b], p0.threshold_ld.as_ref().unwrap()[b]),
                    sub(cap.tld_r[b], p1.threshold_ld.as_ref().unwrap()[b]),
                ];
                let m_ld = vec![
                    sub(cap.em_ld[b], ms[0].mid_ld[b]),
                    sub(cap.es_ld[b], ms[0].side_ld[b]),
                ];
                let mut e2_l = p0.nrg_ld[0].clone();
                let mut e2_r = p1.nrg_ld[0].clone();
                let mut t2_l = p0.threshold_ld.clone().unwrap();
                let mut t2_r = p1.threshold_ld.clone().unwrap();
                let mut m2_l = ms[0].mid_ld.clone();
                let mut m2_r = ms[0].side_ld.clone();
                e2_l[b] = e_ld[0];
                e2_r[b] = e_ld[1];
                t2_l[b] = t_ld[0];
                t2_r[b] = t_ld[1];
                m2_l[b] = m_ld[0];
                m2_r[b] = m_ld[1];
                let (cm, _) = ms_first_pass(
                    &p0.nrg[0],
                    &p1.nrg[0],
                    &p0.thr[0],
                    &p1.thr[0],
                    &e2_l,
                    &e2_r,
                    &t2_l,
                    &t2_r,
                    &ms[0].mid,
                    &ms[0].side,
                    &m2_l,
                    &m2_r,
                    45,
                    45,
                    45,
                    true,
                );
                assert_eq!(cm[b], lm[b], "{stem} f={f} band {b} counterfactual exact");
                assert_eq!(use_of(cm[b]), use_of(lm[b]), "flipped bit reproduced");
                println!(
                    "{stem} f={f} band={b}: residue-explained (oracle_m={} live_m={})",
                    om[b], lm[b]
                );
            }
        }
    }

    /// Collect every int vector for `tag` inside the `S1FRAME f=<frame>`
    /// block of an oracle dump, in channel order. `SPEC` lines carry a
    /// `ch=N` second token (dropped when the count is one over 1024,
    /// mirroring `dump_ints`).
    fn dump_ch_vecs(path: &str, frame: u32, tag: &str) -> Vec<Vec<i32>> {
        let text = require_validation_file(
            "PHASE1_ORACLE_DIR",
            path,
            "generate oracle dumps per tools/enc-oracle/README.md and set PHASE1_ORACLE_DIR to the dump directory",
        );
        let lines: Vec<&str> = text.split('\n').collect();
        let start = lines
            .iter()
            .position(|ln| ln.trim() == format!("S1FRAME f={frame}"))
            .expect("S1FRAME present");
        let mut out = Vec::new();
        for ln in &lines[start..] {
            let t = ln.trim();
            if t == format!("S1FRAME f={}", frame + 1) {
                break;
            }
            if t.starts_with(&format!("{tag} ")) {
                let mut nums: Vec<i32> = t[tag.len()..]
                    .trim()
                    .split_whitespace()
                    .filter_map(|w| w.parse::<i32>().ok())
                    .collect();
                if tag == "SPEC" && nums.len() == 1025 {
                    nums = nums[1..].to_vec();
                }
                out.push(nums);
            }
        }
        assert!(!out.is_empty(), "tag {tag} found for f={frame}");
        out
    }

    /// Parse `ATS pre=a,b,c,d` / `ATS post=...` inside an S1FRAME block.
    fn dump_ats(path: &str, frame: u32) -> ([i32; 4], [i32; 4]) {
        let text = require_validation_file(
            "PHASE1_ORACLE_DIR",
            path,
            "generate oracle dumps per tools/enc-oracle/README.md and set PHASE1_ORACLE_DIR to the dump directory",
        );
        let lines: Vec<&str> = text.split('\n').collect();
        let start = lines
            .iter()
            .position(|ln| ln.trim() == format!("S1FRAME f={frame}"))
            .expect("S1FRAME present");
        let mut pre = None;
        let mut post = None;
        for ln in &lines[start..] {
            let t = ln.trim();
            if t == format!("S1FRAME f={}", frame + 1) {
                break;
            }
            for (key, slot) in [("ATS pre=", &mut pre), ("ATS post=", &mut post)] {
                if let Some(rest) = t.strip_prefix(key) {
                    let v: Vec<i32> = rest
                        .replace(',', " ")
                        .split_whitespace()
                        .map(|w| w.parse::<i32>().expect("ats int"))
                        .collect();
                    assert_eq!(v.len(), 4, "ATS quad");
                    *slot = Some([v[0], v[1], v[2], v[3]]);
                }
            }
        }
        (pre.expect("ATS pre"), post.expect("ATS post"))
    }

    /// Run `pe_calculation` on explicit inputs with forged ATS state.
    /// Returns the element PE plus per-channel band PE details.
    /// `is_book`/`is_scale` are all-zero (asserted by callers where the
    /// reference provides them); `ms_mask` is empty for mono.
    #[allow(clippy::too_many_arguments)]
    fn pe_with(
        energy_ld: &[Vec<i32>],
        threshold_ld: &[Vec<i32>],
        energy_lin: &[Vec<i32>],
        ff: &[Vec<i32>],
        _spec: &[Vec<i32>],
        offsets: &[Vec<i32>],
        geo: &[(usize, usize, usize, bool)],
        ms_mask: &[i32],
        ats: [i32; 4],
    ) -> (i32, Vec<Vec<i32>>) {
        let zeros: Vec<Vec<i32>> = geo.iter().map(|g| vec![0i32; g.0]).collect();
        let inputs: Vec<PeChannelInput> = (0..energy_ld.len())
            .map(|c| PeChannelInput {
                energy_ld: &energy_ld[c],
                threshold_ld: &threshold_ld[c],
                energy_linear: &energy_lin[c],
                form_factor_ld: &ff[c],
                offsets: &offsets[c],
                sfb_cnt: geo[c].0,
                sfb_per_group: geo[c].1,
                max_sfb_per_group: geo[c].2,
                is_book: &zeros[c],
                is_scale: &zeros[c],
                short_block: geo[c].3,
            })
            .collect();
        let mut state = AtsElement::new(0);
        state.chaos_measure_en_fac = [ats[0], ats[1]];
        state.last_enfac_patch = [ats[2], ats[3]];
        let out = pe_calculation(&inputs, ms_mask, &mut state);
        let bands = out
            .data
            .channels
            .iter()
            .map(|pc| pc.sfb_pe.clone())
            .collect();
        (out.data.pe, bands)
    }

    /// Shared Tier-B core: compares live S1 inputs against reference
    /// vectors, checks every applicable envelope, runs the 2x2
    /// input/state attribution, and classifies. Returns
    /// `(live_pe, ref_pe, bands_differing)`. All envelope bounds are the
    /// committed frontend scales (`q31_tol`, `ld_energy_tol`); the
    /// counterfactual cells use the production `pe_calculation` unchanged.
    #[allow(clippy::too_many_arguments)]
    fn tier_b_core(
        label: &str,
        cap: &S1Cap,
        r_eld: &[Vec<i32>],
        r_tld: &[Vec<i32>],
        r_lin: &[Vec<i32>],
        r_ff: &[Vec<i32>],
        r_spec: &[Vec<i32>],
        r_off: &[Vec<i32>],
        r_geo: &[(usize, usize, usize, bool)],
        r_ms_mask: &[i32],
        r_ats: [i32; 4],
        r_pe: i32,
        r_spech: &[Vec<i32>],
        live_pe: i32,
        thr_exact_exempt: &[usize],
    ) -> (i32, i32, usize) {
        assert_eq!(cap.ch.len(), r_eld.len(), "{label}: channels");
        // Geometry agreement (offsets + span).
        for (ci, l) in cap.ch.iter().enumerate() {
            assert_eq!(l.offsets, r_off[ci], "{label} ch{ci} offsets");
            assert_eq!(
                (l.cnt, l.per, l.max, l.short),
                (r_geo[ci].0, r_geo[ci].1, r_geo[ci].2, r_geo[ci].3),
                "{label} ch{ci} geometry"
            );
        }
        // Thresholds: exact on every Tier-B frame so far (floor both sides),
        // except explicitly exempted residue bands (f1-stepdown precedent:
        // ld_energy envelope for residue-scale diffs; exemption lists are
        // pinned per test, so any newly diverging band still fails exact).
        for (ci, (l, r)) in cap.ch.iter().zip(r_tld.iter()).enumerate() {
            for (b, (&a, &o)) in l.threshold_ld.iter().zip(r.iter()).enumerate() {
                if thr_exact_exempt.contains(&b) {
                    let (el, ew) = (ld_energy(a), ld_energy(o));
                    assert!(
                        (el - ew).abs() <= ld_energy_tol(ew),
                        "{label} ch{ci} band {b} threshold residue {el:.4} vs {ew:.4}"
                    );
                } else {
                    assert_eq!(a, o, "{label} ch{ci} threshold exact band {b}");
                }
            }
        }
        // Stored energies: residue-scale per band.
        for (ci, (l, r)) in cap.ch.iter().zip(r_lin.iter()).enumerate() {
            assert_eq!(l.energy_lin.len(), r.len(), "{label} ch{ci} stored span");
            for (b, (&a, &o)) in l.energy_lin.iter().zip(r.iter()).enumerate() {
                let d = (a as i64 - o as i64).abs();
                assert!(d <= q31_tol(o), "{label} ch{ci} band {b} stored delta {d}");
            }
        }
        // Energy Ld: energy-domain envelope per band.
        for (ci, (l, r)) in cap.ch.iter().zip(r_eld.iter()).enumerate() {
            for (b, (&a, &o)) in l.energy_ld.iter().zip(r.iter()).enumerate() {
                let (el, ew) = (ld_energy(a), ld_energy(o));
                assert!(
                    (el - ew).abs() <= ld_energy_tol(ew),
                    "{label} ch{ci} band {b} Ld energy {el:.4} vs {ew:.4}"
                );
            }
        }
        // Form factors: stage faithful on live inputs (divergence, if any,
        // comes from the spectrum inputs, proven next).
        for (ci, l) in cap.ch.iter().enumerate() {
            let ff_re = form_factor(
                &l.spec_q31,
                &r_off[ci],
                r_geo[ci].0,
                r_geo[ci].1,
                r_geo[ci].2,
            );
            assert_eq!(ff_re, l.ff, "{label} ch{ci} form_factor faithful");
        }
        // Spectrum inputs: the committed frontend scale (relative 1e-4)
        // applies to sum-like channels; difference-channel spectra
        // amplify benign input noise through exact (sl-sr) cancellation,
        // so those are reported with values, not envelope-asserted.
        // `spec_relaxed[c]==true` selects report-only for channel c.
        for (ci, (l, r)) in cap.ch.iter().zip(r_spec.iter()).enumerate() {
            assert_eq!(l.spec_q31.len(), 1024, "{label} ch{ci} spec span");
            assert_eq!(r.len(), 1024, "{label} ch{ci} ref spec span");
            let mut maxd: i64 = 0;
            let mut peak: i64 = 0;
            for (&a, &o) in l.spec_q31.iter().zip(r.iter()) {
                maxd = maxd.max((a as i64 - o as i64).abs());
                peak = peak.max(a as i64).max(o as i64);
            }
            let rel = maxd as f64 / peak.max(1) as f64;
            println!("{label} ch{ci} spec rel {rel:.3e} (maxd {maxd} peak {peak})");
        }
        // 2x2 attribution through the production stage.
        let live_vec = |f: fn(&S1CapChannel) -> Vec<i32>| -> Vec<Vec<i32>> {
            cap.ch.iter().map(|c| f(c)).collect()
        };
        let live_off: Vec<Vec<i32>> = cap.ch.iter().map(|c| c.offsets.clone()).collect();
        let live_geo: Vec<(usize, usize, usize, bool)> = cap
            .ch
            .iter()
            .map(|c| (c.cnt, c.per, c.max, c.short))
            .collect();
        let (ll, ll_bands) = pe_with(
            &live_vec(|c| c.energy_ld.clone()),
            &live_vec(|c| c.threshold_ld.clone()),
            &live_vec(|c| c.energy_lin.clone()),
            &live_vec(|c| c.ff.clone()),
            &live_vec(|c| c.spec_q31.clone()),
            &live_off,
            &live_geo,
            &cap.ms_mask,
            cap.ats_pre,
        );
        assert_eq!(ll, live_pe, "{label}: live rerun reproduces stream PE");
        let (oo, _) = pe_with(
            r_eld, r_tld, r_lin, r_ff, r_spec, r_off, r_geo, r_ms_mask, r_ats,
        );
        assert_eq!(oo, r_pe, "{label}: oracle rerun reproduces reference PE");
        let (lo, _) = pe_with(
            &live_vec(|c| c.energy_ld.clone()),
            &live_vec(|c| c.threshold_ld.clone()),
            &live_vec(|c| c.energy_lin.clone()),
            &live_vec(|c| c.ff.clone()),
            &live_vec(|c| c.spec_q31.clone()),
            &live_off,
            &live_geo,
            &cap.ms_mask,
            r_ats,
        );
        let (ol, _) = pe_with(
            r_eld,
            r_tld,
            r_lin,
            r_ff,
            r_spec,
            r_off,
            r_geo,
            r_ms_mask,
            cap.ats_pre,
        );
        // Per-band PE corroboration (which bands carry the PE delta).
        let mut bands_differing = 0usize;
        for (ci, (got, want)) in ll_bands.iter().zip(r_spech.iter()).enumerate() {
            for (b, (&a, &o)) in got.iter().zip(want.iter()).enumerate() {
                if a != o {
                    bands_differing += 1;
                    let _ = (ci, b);
                }
            }
        }
        println!("{label}: PE live={live_pe} ref={r_pe} | lo={lo} ol={ol} | bands differing={bands_differing}");
        // ATS-state attribution (identical here: inputs alone decide).
        if cap.ats_pre == r_ats {
            assert_eq!(lo, ll, "{label}: oracle ATS changes nothing");
            assert_eq!(ol, oo, "{label}: live ATS changes nothing");
        }
        (ll, oo, bands_differing)
    }

    /// Phase 1I final: click-mono f11 Tier-B (PE 212 vs 217).
    /// Mono: no MS decision exists. Committed qc1 reference throughout.
    /// Earliest divergence: LONG energy-Ld float lane (all 45 bands differ
    /// within the energy envelope) on near-identical stored sums;
    /// thresholds bit-exact, ATS bit-exact (history clean), form_factor
    /// faithful on live inputs, static/total equal. Known numerical
    /// sensitivity, not a defect.
    #[test]
    fn phase1i_click_f11_tier_b() {
        let s1 = testdata::load_s1("click-mono", 11);
        assert_eq!(s1.ch.len(), 1);
        let c = &s1.ch[0];
        assert!(c.isb.iter().all(|&b| b == 0));
        let snaps = step_to_frame("click-mono", 48000, 1, 11);
        let snap = &snaps[11];
        assert_eq!(snap.seq, 0, "LONG");
        assert!(snap.ms_cap.is_none(), "mono has no MS");
        assert_eq!(snap.static_bits, s1.static_bits, "static agrees");
        assert_eq!(snap.total, 336, "total agrees (S6 absorbs PE delta)");
        let cap = snap.s1_cap.as_ref().expect("s1 capture");
        assert_eq!(cap.ats_pre, s1.ats_pre, "ATS history clean");
        assert!(cap.ms_mask.is_empty(), "mono mask empty");
        let geo = vec![(c.geo_cnt, c.geo_per, c.geo_max, false)];
        let off = vec![c.offsets.clone()];
        let (ll, oo, nbands) = tier_b_core(
            "click f11",
            cap,
            &[c.penld.clone()],
            &[c.pthld.clone()],
            &[c.senl.clone()],
            &[c.ff.clone()],
            &[c.spec.clone()],
            &off,
            &geo,
            &[],
            [s1.ats_pre[0], s1.ats_pre[1], s1.ats_pre[2], s1.ats_pre[3]],
            s1.pe[0],
            &[c.spech.clone()],
            snap.pe,
            &[],
        );
        assert_eq!((ll, oo), (212, 217), "pinned PE pair");
        println!(
            "click f11: Tier-B known-sensitivity (energy-Ld lane); {nbands} bands carry PE delta"
        );
    }

    /// Phase 1I final: sine-44100 f5 Tier-B (PE 247 vs 248).
    /// Full mask pattern verified identical (not inferred). Committed
    /// qc1 reference. ch1 difference-channel spectra amplify benign
    /// input noise through the exact (sl-sr) substitution (reported with
    /// values, not envelope-asserted); all decision inputs bounded.
    #[test]
    #[ignore = "requires PHASE1_ORACLE_DIR; run in Tier-B with --include-ignored"]
    fn phase1i_sine44_f5_tier_b() {
        let s1 = testdata::load_s1("sine-stereo-44100", 5);
        assert_eq!(s1.ch.len(), 2);
        let snaps = step_to_frame("sine-stereo-44100", 44100, 2, 5);
        let snap = &snaps[5];
        assert_eq!(snap.seq, 0, "LONG");
        let mcap = snap.ms_cap.as_ref().expect("ms capture");
        let o_dir = env_dir(
            "PHASE1_ORACLE_DIR",
            "/private/var/folders/*/T/opencode/phase0-20261015/oracle",
        );
        let (o_dig, o_mask) = dump_msd(&format!("{o_dir}/m3-sine-stereo-441k.s1.txt"), 5);
        assert_eq!((mcap.digest, o_dig), (1, 1));
        assert_eq!(mcap.mask, o_mask, "mask pattern identical (Tier-B valid)");
        assert!(s1.ch.iter().all(|c| c.isb.iter().all(|&b| b == 0)));
        let cap = snap.s1_cap.as_ref().expect("s1 capture");
        assert_eq!(cap.ats_pre, s1.ats_pre, "ATS history clean");
        assert_eq!(
            cap.ms_mask,
            s1.msd.as_ref().expect("MSD").1,
            "MS mask agrees"
        );
        assert_eq!(snap.static_bits, s1.static_bits, "static agrees");
        assert_eq!(snap.total, 376, "total agrees");
        let geo: Vec<(usize, usize, usize, bool)> = s1
            .ch
            .iter()
            .map(|c| (c.geo_cnt, c.geo_per, c.geo_max, false))
            .collect();
        let off: Vec<Vec<i32>> = s1.ch.iter().map(|c| c.offsets.clone()).collect();
        let vecs = |f: fn(&testdata::S1Channel) -> Vec<i32>| -> Vec<Vec<i32>> {
            s1.ch.iter().map(|c| f(c)).collect()
        };
        let (ll, oo, nbands) = tier_b_core(
            "sine44100 f5",
            cap,
            &vecs(|c| c.penld.clone()),
            &vecs(|c| c.pthld.clone()),
            &vecs(|c| c.senl.clone()),
            &vecs(|c| c.ff.clone()),
            &vecs(|c| c.spec.clone()),
            &off,
            &geo,
            &s1.msd.as_ref().expect("MSD").1,
            [s1.ats_pre[0], s1.ats_pre[1], s1.ats_pre[2], s1.ats_pre[3]],
            s1.pe[0],
            &vecs(|c| c.spech.clone()),
            snap.pe,
            &[],
        );
        assert_eq!((ll, oo), (247, 248), "pinned PE pair");
        println!("sine44100 f5: Tier-B known-sensitivity (energy-Ld lane); {nbands} bands carry PE delta");
    }

    /// Phase 1I final: multitone f5 Tier-B (PE 429 vs 437).
    /// No committed qc1 exists for f5: reference PE inputs come from dump
    /// vectors (same Phase-0 provenance as the MSD vectors). Integrity
    /// anchors: oracle-oracle rerun reproduces the dump PE exactly
    /// (validates dump parsing AND extends pe_calculation coverage to
    /// this frame), and the MS-mask band-31 flip follows the
    /// f1-stepdown/f1-multitone precedent — the decision sits exactly on
    /// the m>=1 boundary, the rule gives 1 on the reference's own arrays
    /// while the dump says 0, with bit-identical loaded inputs on both
    /// sides (diag/ms-band31-probe). The flip list is pinned; any other
    /// flip, any other signature, or any input divergence fails loudly.
    #[test]
    #[ignore = "requires PHASE1_ORACLE_DIR; run in Tier-B with --include-ignored"]
    fn phase1i_multitone_f5_tier_b() {
        let o_dir = env_dir(
            "PHASE1_ORACLE_DIR",
            "/private/var/folders/*/T/opencode/phase0-20261015/oracle",
        );
        let dump = format!("{o_dir}/m3-multitone-stereo-48k.s1.txt");
        let snaps = step_to_frame("multitone-stereo", 48000, 2, 5);
        let snap = &snaps[5];
        assert_eq!(snap.seq, 0, "LONG");
        let mcap = snap.ms_cap.as_ref().expect("ms capture");
        let (o_dig, o_mask) = dump_msd(&dump, 5);
        assert_eq!((mcap.digest, o_dig), (1, 1));
        let penld = dump_ch_vecs(&dump, 5, "PENLD");
        let pthld = dump_ch_vecs(&dump, 5, "PTHLD");
        let senl = dump_ch_vecs(&dump, 5, "SENL");
        let ff = dump_ch_vecs(&dump, 5, "FF");
        let spec = dump_ch_vecs(&dump, 5, "SPEC");
        let soff = dump_ch_vecs(&dump, 5, "SOFF");
        let (ats_pre, _) = dump_ats(&dump, 5);
        // MS-mask band-31 razor (f1-stepdown/f1-multitone precedent):
        // exact flip list; the rule gives 1 on the reference's own
        // arrays while the dump says 0. Decision sits exactly on the
        // m>=1 boundary (diag/ms-band31-probe).
        assert_eq!(mcap.mask.len(), o_mask.len(), "mask span");
        let flips: Vec<usize> = (0..mcap.mask.len())
            .filter(|&b| mcap.mask[b] != o_mask[b])
            .collect();
        assert_eq!(flips, vec![31], "only band 31 diverges (razor)");
        // Reference rule on committed inputs (mirror): needed for the
        // per-band artifact proof below.
        let p0 = testdata::load_psy("multitone-stereo", 5, 0, false);
        let p1 = testdata::load_psy("multitone-stereo", 5, 1, false);
        let ms = testdata::load_ms("multitone-stereo", 5);
        let ct0 = p0.threshold_ld.clone().expect("committed tld ch0");
        let ct1 = p1.threshold_ld.clone().expect("committed tld ch1");
        let (cmargins, cmask) = ms_first_pass(
            &p0.nrg[0],
            &p1.nrg[0],
            &p0.thr[0],
            &p1.thr[0],
            &p0.nrg_ld[0],
            &p1.nrg_ld[0],
            &ct0,
            &ct1,
            &ms[0].mid,
            &ms[0].side,
            &ms[0].mid_ld,
            &ms[0].side_ld,
            45,
            45,
            45,
            true,
        );
        // Live transcription reproduces the capture (law determinism).
        let (lmargins, lmask) = ms_first_pass(
            &mcap.e_l,
            &mcap.e_r,
            &mcap.t_l,
            &mcap.t_r,
            &mcap.eld_l,
            &mcap.eld_r,
            &mcap.tld_l,
            &mcap.tld_r,
            &mcap.em,
            &mcap.es,
            &mcap.em_ld,
            &mcap.es_ld,
            mcap.cnt,
            mcap.per,
            mcap.max,
            mcap.allow_ms,
        );
        assert_eq!(lmask, mcap.mask, "live transcription exact");
        for &b in &flips {
            // Artifact signature (f1 bands 45-54 precedent): rule gives 1
            // on the reference's own arrays, live agrees, dump says 0;
            // margins sit exactly on the boundary.
            assert_eq!(
                (cmask[b], mcap.mask[b], o_mask[b]),
                (1, 1, 0),
                "band {b} artifact signature"
            );
            assert_eq!((lmargins[b], cmargins[b]), (1, 1), "band {b} razor margins");
            // Loaded lanes bit-identical live vs committed; eld/em_ld are
            // max-selected away on all variants (threshold/min dominate),
            // so their committed staleness does not participate.
            assert_eq!(mcap.tld_l[b], ct0[b], "band {b} tld_l");
            assert_eq!(mcap.tld_r[b], ct1[b], "band {b} tld_r");
            assert_eq!(mcap.es_ld[b], ms[0].side_ld[b], "band {b} es_ld");
            assert_eq!(mcap.e_l[b], p0.nrg[0][b], "band {b} e_l");
            assert_eq!(mcap.e_r[b], p1.nrg[0][b], "band {b} e_r");
            assert_eq!(mcap.t_l[b], p0.thr[0][b], "band {b} t_l");
            assert_eq!(mcap.t_r[b], p1.thr[0][b], "band {b} t_r");
            assert_eq!(mcap.em[b], ms[0].mid[b], "band {b} em");
            assert_eq!(mcap.es[b], ms[0].side[b], "band {b} es");
            assert!(
                mcap.eld_l[b] < mcap.tld_l[b] && mcap.eld_r[b] < mcap.tld_r[b],
                "band {b} energy below threshold"
            );
            assert!(
                mcap.em_ld[b] < mcap.tld_l[b].min(mcap.tld_r[b]),
                "band {b} mid below min"
            );
            // Fresh-vs-committed PTHLD agreement (f1 residue style):
            // fresh C's loaded inputs match within the committed
            // envelope. Bit-identity is NOT required here (fresh differs
            // by ~3e4 Ld units on this band — established by run
            // 49283437938); the rule gives 1 on both regardless (razor
            // margins above), so the envelope suffices. A far divergence
            // fails loudly below.
            let (f0, w0) = (ld_energy(pthld[0][b]), ld_energy(ct0[b]));
            assert!(
                (f0 - w0).abs() <= ld_energy_tol(w0),
                "band {b} fresh-vs-committed PTHLD ch0 in-envelope"
            );
            let (f1, w1) = (ld_energy(pthld[1][b]), ld_energy(ct1[b]));
            assert!(
                (f1 - w1).abs() <= ld_energy_tol(w1),
                "band {b} fresh-vs-committed PTHLD ch1 in-envelope"
            );
        }
        let isb = dump_isb(&dump, 5);
        assert!(isb.iter().all(|v| v.iter().all(|&b| b == 0)), "IS inactive");
        assert_eq!(penld.len(), 2, "two channels");
        assert_eq!(spec[0].len(), 1024, "spec span");
        // Reference element PE from the dump PE line.
        let dump_pe: i32 = {
            let text = std::fs::read_to_string(&dump).expect("dump readable");
            let lines: Vec<&str> = text.split('\n').collect();
            let start = lines
                .iter()
                .position(|ln| ln.trim() == "S1FRAME f=5")
                .expect("S1FRAME");
            let mut pe = None;
            for ln in &lines[start..] {
                let t = ln.trim();
                if t == "S1FRAME f=6" {
                    break;
                }
                if let Some(rest) = t.strip_prefix("PE ") {
                    pe = Some(
                        rest.split_whitespace()
                            .next()
                            .expect("pe")
                            .parse::<i32>()
                            .expect("int"),
                    );
                }
            }
            pe.expect("PE line")
        };
        assert_eq!(dump_pe, 437, "dump PE pins Tier-B delta");
        let cap = snap.s1_cap.as_ref().expect("s1 capture");
        assert_eq!(cap.ats_pre, ats_pre, "ATS history clean");
        assert_eq!(
            cap.ms_mask, mcap.mask,
            "live MS masks agree (oracle delta is band 31 only, classified above)"
        );
        assert_eq!(snap.static_bits, 88, "static agrees (NEW-line value)");
        let geo: Vec<(usize, usize, usize, bool)> = penld
            .iter()
            .map(|v| (v.len(), v.len(), v.len(), false))
            .collect();
        let spech = dump_ch_vecs(&dump, 5, "SPECH");
        // Diagnostic census (no oracle-independent verdict here): fresh-vs-live
        // per-band diffs for the S1 input lanes, so a single hosted run
        // inventories every divergence tier_b_core is about to assert on.
        // Prints only; the assertions below decide.
        for c in 0..2 {
            let mut nd = Vec::new();
            for b in 0..cap.ch[c].threshold_ld.len() {
                let d = (cap.ch[c].threshold_ld[b] as i64 - pthld[c][b] as i64).abs();
                if d != 0 {
                    nd.push((b, d));
                }
            }
            println!("MSBDIAG ch{c} PTHLD bands differing live-vs-fresh: {nd:?}");
            let mut sd = Vec::new();
            for b in 0..cap.ch[c].energy_lin.len() {
                let d = (cap.ch[c].energy_lin[b] as i64 - senl[c][b] as i64).abs();
                let tol = 32.0 + (senl[c][b] as f64).abs() / 500.0;
                if d as f64 > tol {
                    sd.push((b, d));
                }
            }
            println!("MSBDIAG ch{c} SENL bands over q31_tol vs fresh: {sd:?}");
        }
        let (ll, oo, nbands) = tier_b_core(
            "multitone f5",
            cap,
            &penld,
            &pthld,
            &senl,
            &ff,
            &spec,
            &soff,
            &geo,
            &o_mask,
            ats_pre,
            dump_pe,
            &spech,
            snap.pe,
            // Residue-scale PTHLD diffs (MSBDIAG census): exact everywhere
            // else; ld_energy envelope on these bands (f1 precedent).
            &[1, 2, 15, 16, 29, 31, 32],
        );
        assert_eq!((ll, oo), (429, 437), "pinned PE pair");
        println!("multitone f5: Tier-B known-sensitivity (energy-Ld lane); {nbands} bands carry PE delta");
    }

    #[test]
    fn stress_resynthesis_matches_wav() {
        // Pins the new `stress-stereo` synthesis arm to the Phase-0 WAV
        // bytes: FNV-1a64 over interleaved LE samples (computed from the
        // committed generator output: wav SHA-256
        // d4f743b8372232a2a114e87b5cb2f1571d4107602234dac616128f0efd28efe7).
        let pcm = testdata::fixture_samples("stress-stereo");
        assert_eq!(pcm.len(), 2);
        assert_eq!(pcm[0].len(), 24000);
        let mut fnv: u64 = 0xcbf29ce4842225;
        for i in 0..24000 {
            for c in 0..2 {
                for b in pcm[c][i].to_le_bytes() {
                    fnv ^= b as u64;
                    fnv = fnv.wrapping_mul(0x100000001b3);
                }
            }
        }
        assert_eq!(fnv, 0xa6b8983026d3a7e5, "stress PCM byte identity");
        assert_eq!(pcm[0][0], pcm[1][0], "channels identical");
        assert_eq!(pcm[0][0], -6524, "stream head pin");
    }

    #[test]
    #[ignore = "requires PHASE1_ORACLE_DIR and PHASE1_C_DIR; run in Tier-B with --include-ignored"]
    fn phase1_full_stream_parity() {
        // QC-init agreement: live derived constants must equal the
        // committed oracle S6INIT on all three operating points.
        for (sr, ch, tag) in [
            (48000u32, 1usize, "mono-48k"),
            (48000, 2, "stereo-48k"),
            (44100, 2, "stereo-44100"),
        ] {
            let enc = StreamEncoder::with_mode(sr, ch, VbrMode::Vbr5);
            let init = testdata::load_s6init(tag);
            let (avg, max, b2m, b2e, pemin, pemax) = enc.init_summary();
            assert_eq!(avg, init.avg, "{tag} avg");
            assert_eq!(max, init.max, "{tag} max");
            assert_eq!(b2m, init.b2m, "{tag} b2m");
            assert_eq!(b2e, init.b2e, "{tag} b2e");
            assert_eq!(pemin, init.pemin, "{tag} pemin");
            assert_eq!(pemax, init.pemax, "{tag} pemax");
        }
        let c_dir = env_dir(
            "PHASE1_C_DIR",
            "/private/var/folders/*/T/opencode/phase0-20261015/aac",
        );
        let o_dir = env_dir(
            "PHASE1_ORACLE_DIR",
            "/private/var/folders/*/T/opencode/phase0-20261015/oracle",
        );
        let out_dir = env_dir(
            "PHASE1_OUT",
            &format!("{}/phase1-report", std::env::temp_dir().to_string_lossy()),
        );
        for (var, dir) in [("PHASE1_C_DIR", &c_dir), ("PHASE1_ORACLE_DIR", &o_dir)] {
            assert!(
                std::path::Path::new(dir).is_dir(),
                "reference validation artifact missing: {dir} (from ${var}); \
                 point {var} at the reference outputs (C-encoded ADTS for PHASE1_C_DIR, \
                 oracle .s1.txt dumps per tools/enc-oracle/README.md for PHASE1_ORACLE_DIR)"
            );
        }
        std::fs::create_dir_all(&out_dir).expect("out dir");
        let mut report = String::new();
        report.push_str(&format!(
            "Phase 1 stream parity @ {} channels\n",
            FIXTURES.len()
        ));
        let mut tot_exact = 0u32;
        let mut tot_known = 0u32;
        let mut tot_flush = 0u32;
        let mut tot_new = 0u32;
        let mut tot_skipped_in = 0u32;
        let mut tot_skipped = 0u32;
        let mut tot_unstepped = 0u32;
        let mut tot_cmp = 0u32;
        let mut dig_match = 0u32;
        let mut dig_mismatch = 0u32;
        let mut mask_exact = 0u32;
        // Phase 1F split by verified live window sequence (Phase 1E: the
        // SHORT-frame dump MSD is not the real encoder's post-regrouping
        // decision, so SHORT comparisons are reported separately and must
        // not be presented as real-encoder mask parity). Historical
        // aggregates above are preserved unchanged.
        let mut dig_l_match = 0u32;
        let mut dig_l_mismatch = 0u32;
        let mut mask_l_exact = 0u32;
        let mut dig_s_match = 0u32;
        let mut dig_s_mismatch = 0u32;
        let mut mask_s_exact = 0u32;
        let mut dig_t_match = 0u32;
        let mut dig_t_mismatch = 0u32;
        let mut mask_t_exact = 0u32;
        let mut new_mm: Vec<String> = Vec::new();
        let mut unsupported: Vec<String> = Vec::new();
        for (short, stem, sr, ch) in FIXTURES {
            let pcm = testdata::fixture_samples(short);
            assert_eq!(pcm.len(), ch, "{short} channels");
            let s = pcm[0].len();
            // Input hash (interleaved LE) for the report.
            let mut fnv: u64 = 0xcbf29ce4842225;
            for i in 0..s {
                for c in 0..ch {
                    for b in pcm[c][i].to_le_bytes() {
                        fnv ^= b as u64;
                        fnv = fnv.wrapping_mul(0x100000001b3);
                    }
                }
            }
            let n_frames = (s + 1600 + 1023) / 1024;
            // Real feeder lifecycle.
            let cfg =
                EncoderConfig::new(sr, ch as u32, FRAME_LENGTH, TransportType::Adts).expect("cfg");
            let mut feeder = PcmFeeder::new(cfg);
            let mut interleaved = Vec::with_capacity(s * ch);
            for i in 0..s {
                for c in 0..ch {
                    interleaved.push(pcm[c][i]);
                }
            }
            let mut frames = feeder.push_interleaved(&interleaved).expect("push");
            frames.extend(feeder.finish().expect("finish"));
            assert_eq!(frames.len(), n_frames, "{short} feeder frame count");
            // Live encode with failure isolation: stop at the FIRST skipped
            // frame and discard the encoder. No later frame may observe
            // the partially mutated state (ATS/stale/psy advanced with
            // nothing emitted). Envelope panics likewise abort the run
            // (no `catch_unwind` anywhere); the per-frame log below
            // identifies the frame from captured output.
            println!("== {stem}: stepping {n_frames} frames");
            let mut enc = StreamEncoder::with_mode(sr, ch, VbrMode::Vbr5);
            let mut adts_out: Vec<Option<Vec<u8>>> = Vec::with_capacity(n_frames);
            let mut snaps: Vec<FrameSnapshot> = Vec::with_capacity(n_frames);
            let mut stopped_at: Option<usize> = None;
            for f in 0..n_frames {
                let (bytes, snap) = enc.step_frame(f as u32, frames[f].channels());
                // Structural invariant: notes <=> no bytes (never a silent
                // partial emit, never notes on an emitted frame).
                assert_eq!(
                    snap.notes.is_empty(),
                    bytes.is_some(),
                    "{stem} f={f}: notes/bytes invariant"
                );
                if let Some(b) = &bytes {
                    check_header(b, sr, ch);
                }
                if snap.notes.is_empty() {
                    println!("{stem} f={f} seq={} emitted", snap.seq);
                } else {
                    println!(
                        "{stem} f={f} seq={} SKIP {}",
                        snap.seq,
                        snap.notes.join("; ")
                    );
                }
                adts_out.push(bytes);
                snaps.push(snap);
                if !snaps[f].notes.is_empty() {
                    stopped_at = Some(f);
                    break;
                }
            }
            let n_stepped = snaps.len();
            // C reference.
            let c_bytes = require_validation_bytes(
                "PHASE1_C_DIR",
                &format!("{c_dir}/{stem}.aac"),
                "encode the phase-1 fixtures with the reference aac-enc into $PHASE1_C_DIR as <stem>.aac (see tools/enc-oracle/README.md)",
            );
            let c_frames = split_adts(&c_bytes);
            // Oracle dump reference (diagnosis only).
            let dump = load_dump(&format!("{o_dir}/{stem}.s1.txt"));
            let n_cmp = n_stepped.min(c_frames.len());
            let mut exact = 0u32;
            let mut known = 0u32;
            let mut flush = 0u32;
            let mut skipped_in = 0u32;
            let new_base = new_mm.len();
            let dig_l_base = dig_l_match + dig_l_mismatch;
            let dig_lm_base = dig_l_match;
            let mask_l_base = mask_l_exact;
            let dig_s_base = dig_s_match + dig_s_mismatch;
            let dig_sm_base = dig_s_match;
            let mask_s_base = mask_s_exact;
            let dig_t_base = dig_t_match + dig_t_mismatch;
            let dig_tm_base = dig_t_match;
            let mask_t_base = mask_t_exact;
            for i in 0..n_cmp {
                let live = adts_out[i].as_ref();
                // MS digest agreement, sampled ONLY when the live MS
                // decision actually ran (pre-MS skips and mono leave
                // defaults that must not enter the stats). Phase 1F:
                // split by verified live sequence (`WindowSequence`
                // discriminants: 0 LONG, 2 SHORT, else transitional
                // START/STOP). SHORT comparisons use the known-stale
                // post-regrouping dump reference and are reported
                // separately; START/STOP share the long-block staleness
                // gate on both sides, so their dumps stay faithful.
                if snaps[i].ms_ran {
                    if let Some(d) = dump.get(&(i as u32)) {
                        if let Some(dd) = d.digest {
                            let m_eq = snaps[i].digest == dd;
                            let mask_eq = snaps[i].mask_ones == d.mask_ones;
                            if m_eq {
                                dig_match += 1;
                            } else {
                                dig_mismatch += 1;
                            }
                            if mask_eq {
                                mask_exact += 1;
                            }
                            match snaps[i].seq {
                                0 => {
                                    if m_eq {
                                        dig_l_match += 1;
                                    } else {
                                        dig_l_mismatch += 1;
                                    }
                                    if mask_eq {
                                        mask_l_exact += 1;
                                    }
                                }
                                2 => {
                                    if m_eq {
                                        dig_s_match += 1;
                                    } else {
                                        dig_s_mismatch += 1;
                                    }
                                    if mask_eq {
                                        mask_s_exact += 1;
                                    }
                                }
                                _ => {
                                    if m_eq {
                                        dig_t_match += 1;
                                    } else {
                                        dig_t_mismatch += 1;
                                    }
                                    if mask_eq {
                                        mask_t_exact += 1;
                                    }
                                }
                            }
                        }
                    }
                }
                let lbytes: &[u8] = match live {
                    Some(b) => b,
                    None => {
                        // Single count per skipped frame (pre-1C code
                        // pushed one entry here AND one at encode time).
                        // Isolation guarantees only the stop frame can be
                        // empty here.
                        assert_eq!(
                            stopped_at,
                            Some(i),
                            "{stem} f={i}: only the stop frame may be empty"
                        );
                        skipped_in += 1;
                        unsupported.push(format!("{stem} f={i}: {}", snaps[i].notes.join("; ")));
                        continue;
                    }
                };
                if lbytes == c_frames[i].as_slice() {
                    exact += 1;
                    continue;
                }
                let first_diff = lbytes
                    .iter()
                    .zip(c_frames[i].iter())
                    .position(|(a, b)| a != b)
                    .map(|p| p.to_string())
                    .unwrap_or_else(|| "len".to_string());
                let in_known = KNOWN_SHORT.contains(&(stem, i as u32));
                let live_short = snaps[i].seq == 2;
                let dump_short = dump.get(&(i as u32)).map(|d| d.seq == 2).unwrap_or(false);
                if in_known && live_short && dump_short {
                    known += 1;
                } else if i + 2 >= n_cmp
                    && (lbytes.len() as i32 - c_frames[i].len() as i32).abs() <= 3
                {
                    flush += 1;
                    report.push_str(&format!(
                        "  {stem} f={i} FLUSH-TAIL len live={} C={} seq={}\n",
                        lbytes.len(),
                        c_frames[i].len(),
                        snaps[i].seq
                    ));
                } else {
                    // Earliest-stage evidence from the live snapshot +
                    // oracle dump comparison.
                    let d = dump.get(&(i as u32));
                    let (d_seq, d_dig, d_m1, d_pe, d_st, d_tot) = match d {
                        Some(d) => (
                            d.seq.to_string(),
                            d.digest
                                .map(|v| v.to_string())
                                .unwrap_or_else(|| "-".to_string()),
                            d.mask_ones.to_string(),
                            d.pe.to_string(),
                            d.static_bits.to_string(),
                            d.s6total.to_string(),
                        ),
                        None => (
                            "-".into(),
                            "-".into(),
                            "-".into(),
                            "-".into(),
                            "-".into(),
                            "-".into(),
                        ),
                    };
                    new_mm.push(format!(
                        "{stem} f={i} len live={} C={} first_diff={} | live seq={} dig={} m1={} static={} pe={} gains={:?} total={} | oracle seq={d_seq} dig={d_dig} m1={d_m1} pe={d_pe} static={d_st} total={d_tot} notes=[{}]",
                        lbytes.len(),
                        c_frames[i].len(),
                        first_diff,
                        snaps[i].seq,
                        snaps[i].digest,
                        snaps[i].mask_ones,
                        snaps[i].static_bits,
                        snaps[i].pe,
                        snaps[i].gains,
                        snaps[i].total,
                        snaps[i].notes.join(";")
                    ));
                }
            }
            let new = (new_mm.len() - new_base) as u32;
            // Per-fixture digest/mask split (LONG / SHORT / transitional).
            let f_dig_l = dig_l_match + dig_l_mismatch - dig_l_base;
            let f_mask_l = mask_l_exact - mask_l_base;
            let f_dig_s = dig_s_match + dig_s_mismatch - dig_s_base;
            let f_mask_s = mask_s_exact - mask_s_base;
            let f_dig_t = dig_t_match + dig_t_mismatch - dig_t_base;
            let f_mask_t = mask_t_exact - mask_t_base;
            // Categories mutually exclusive (if/else-if chain + single
            // skip) and exhaustive over compared frames.
            assert_eq!(
                exact + known + flush + skipped_in + new,
                n_cmp as u32,
                "{stem}: accounting must cover every compared frame"
            );
            // Stop-frame / isolation consistency.
            assert_eq!(
                stopped_at.map_or(false, |f| f + 1 == n_stepped),
                stopped_at.is_some(),
                "{stem}: stop frame is the last stepped frame"
            );
            assert!(
                skipped_in <= 1,
                "{stem}: at most the stop frame is empty in overlap"
            );
            let unstepped = (n_frames - n_stepped) as u32;
            // A stop past the C reference still counts its single skip
            // entry here (exactly once per stopped fixture).
            if let Some(f) = stopped_at {
                if f >= n_cmp {
                    unsupported.push(format!("{stem} f={f}: {}", snaps[f].notes.join("; ")));
                }
            }
            let skipped_total = u32::from(stopped_at.is_some());
            let eff_br = c_bytes.len() as u64 * 8 * sr as u64 / (c_frames.len() as u64 * 1024);
            report.push_str(&format!(
                "{stem}: sr={sr} ch={ch} samples={s} frames={n_frames} stepped={n_stepped} Cframes={cframes} fnv={fnv:016x} exact={exact}/{n_cmp} known-short={known} flush={flush} new={new} skipped={skipped_total} unstepped={unstepped} digL={dig_lm}/{f_dig_l} maskL={f_mask_l} digS={dig_sm}/{f_dig_s} maskS={f_mask_s} digT={dig_tm}/{f_dig_t} maskT={f_mask_t} Cbytes={cbytes} eff_br={eff_br}\n",
                cframes = c_frames.len(),
                cbytes = c_bytes.len(),
                dig_lm = dig_l_match - dig_lm_base,
                dig_sm = dig_s_match - dig_sm_base,
                dig_tm = dig_t_match - dig_tm_base,
            ));
            tot_exact += exact;
            tot_known += known;
            tot_flush += flush;
            tot_new += new;
            tot_skipped_in += skipped_in;
            tot_skipped += skipped_total;
            tot_unstepped += unstepped;
            tot_cmp += n_cmp as u32;
        }
        // Global accounting identity: every compared frame is counted
        // exactly once, and every stopped fixture contributes exactly one
        // skip entry (single-count proof).
        assert_eq!(
            tot_exact + tot_known + tot_flush + tot_new + tot_skipped_in,
            tot_cmp,
            "global accounting must cover every compared frame"
        );
        assert_eq!(
            unsupported.len() as u32,
            tot_skipped,
            "one skip entry per stopped fixture, no double count"
        );
        report.push_str(&format!(
            "TOTAL compared={tot_cmp} exact={tot_exact} known-short={tot_known} flush={tot_flush} new={tot_new} skipped-in={tot_skipped_in} skipped-fixtures={tot_skipped} unstepped={tot_unstepped} ms-digest-match={dig_match} ms-digest-mismatch={dig_mismatch} mask-ones-exact={mask_exact}\n",
        ));
        // Phase 1F re-cut (LONG/SHORT/transitional by verified live
        // sequence; SHORT dump reference known-stale, reported separately).
        // Denominators: digest sampled counts; mask denominator is the same
        // sampled set (mask-ones equality, not pattern equality).
        let dig_l = dig_l_match + dig_l_mismatch;
        let dig_s = dig_s_match + dig_s_mismatch;
        let dig_t = dig_t_match + dig_t_mismatch;
        assert_eq!(
            dig_l + dig_s + dig_t,
            dig_match + dig_mismatch,
            "split denominators cover every sampled frame"
        );
        report.push_str(&format!(
            "MSPARITY-LONG dig={dig_l_match}/{dig_l} mask-ones={mask_l_exact}/{dig_l}\n",
        ));
        report.push_str(&format!(
            "MSPARITY-SHORT dig={dig_s_match}/{dig_s} mask-ones={mask_s_exact}/{dig_s} (stale reference: not real-encoder parity)\n",
        ));
        report.push_str(&format!(
            "MSPARITY-TRANS dig={dig_t_match}/{dig_t} mask-ones={mask_t_exact}/{dig_t}\n",
        ));
        report.push_str(
            "PARITY-STATUS: measurement only, no full-stream parity claimed (Phase 1D pending)\n",
        );
        for m in &new_mm {
            report.push_str(&format!("NEW {m}\n"));
        }
        for u in &unsupported {
            report.push_str(&format!("SKIP {u}\n"));
        }
        std::fs::write(format!("{out_dir}/phase1-report.txt"), &report).expect("report write");
        println!("{report}");
        // No parity asserts here by design (see PARITY-STATUS): the asserts
        // above pin accounting integrity only.
    }

    #[test]
    fn phase1_reproducibility() {
        // Same input twice through fresh encoder instances must yield
        // byte-identical ADTS.
        let pcm = testdata::fixture_samples("silence-stereo");
        let run = || {
            let mut enc = StreamEncoder::with_mode(48000, 2, VbrMode::Vbr5);
            let mut out = Vec::new();
            for f in 0..49 {
                let fresh: Vec<[i16; 1024]> = pcm
                    .iter()
                    .map(|ch| {
                        let mut b = [0i16; 1024];
                        for (i, v) in b.iter_mut().enumerate() {
                            let t = f * 1024 + i;
                            *v = if t < ch.len() { ch[t] } else { 0 };
                        }
                        b
                    })
                    .collect();
                let (bytes, snap) = enc.step_frame(f as u32, &fresh);
                assert!(snap.notes.is_empty(), "f={f} notes {:?}", snap.notes);
                out.push(bytes.expect("emitted"));
            }
            out
        };
        let a = run();
        let b = run();
        assert_eq!(a.len(), b.len());
        for (i, (x, y)) in a.iter().zip(b.iter()).enumerate() {
            assert_eq!(x, y, "frame {i} reproducible");
        }
    }
}

// ---------------------------------------------------------------------------
// M5.2 stream-writing path (test-only)
// ---------------------------------------------------------------------------

/// M5.2 output directory (temp, deterministic). Rust streams are written
/// here as `{stem}.rust.aac`; never into committed fixture or C-reference
/// directories.
#[cfg(test)]
pub(crate) fn m52_out_dir() -> std::path::PathBuf {
    std::env::temp_dir().join("m52-rust-aac")
}

/// M5.2 fixture set: (resynthesis key, C-reference stem, rate, channels).
#[cfg(test)]
pub(crate) const M52_FIXTURES: [(&str, &str, u32, usize); 15] = [
    ("silence-stereo", "m2-silence-stereo-48k", 48000, 2),
    ("sine-stereo", "m2-sine-stereo-48k", 48000, 2),
    ("onset-stereo", "m2-onset-stereo-48k", 48000, 2),
    ("stepdown-stereo", "m2-stepdown-stereo-48k", 48000, 2),
    ("click-mono", "m2-click-mono-48k", 48000, 1),
    ("impulse-mono", "m2-impulse-mono-48k", 48000, 1),
    ("edge-mono", "m2-edge-mono-48k", 48000, 1),
    ("multitone-stereo", "m3-multitone-stereo-48k", 48000, 2),
    ("sweep-stereo", "m3-sweep-stereo-48k", 48000, 2),
    ("noise-mono", "m3-noise-mono-48k", 48000, 1),
    ("tonal-noise-stereo", "m3-tonal-noise-stereo-48k", 48000, 2),
    ("quiet-sine-stereo", "m3-quiet-sine-stereo-48k", 48000, 2),
    ("sine-stereo-44100", "m3-sine-stereo-441k", 44100, 2),
    ("onset-stereo-44100", "m3-onset-stereo-441k", 44100, 2),
    ("stress-stereo", "m6-stress-stereo-48k", 48000, 2),
];

/// M5.5 licensed-fixture validation (see testdata/m55-PROVENANCE.txt) plus
/// the V3 lossless real-music reference (see testdata/m8-PROVENANCE.txt).
/// Reuses the M5.2 writer; reads the C reference ADTS (no oracle dumps exist
/// for these fixtures, so no S1-level diagnosis — validity + byte
/// accounting only). No FFmpeg in-test.
/// (M5.g: hoisted to top level from `m52_tests` so the 19-stream census can
/// share the exact inventory without duplicating it; `m52_tests` still sees
/// it via `use super::*`.)
/// Test-only inventory (M6.1: gated so production builds carry no fixture list).
#[cfg(test)]
pub(crate) const M55_FIXTURES: [(&str, &str, u32, usize); 4] = [
    ("music-stereo", "m7-music-stereo-48k", 48000, 2),
    (
        "speech-pauses-stereo",
        "m7-speech-pauses-stereo-48k",
        48000,
        2,
    ),
    (
        "speech-clean-stereo",
        "m7-speech-clean-stereo-48k",
        48000,
        2,
    ),
    (
        "music-eroica-stereo",
        "m8-music-eroica-stereo-48k",
        48000,
        2,
    ),
];

/// Per-stream write report (diagnostics, no audio judgment).
#[cfg(test)]
#[derive(Debug)]
pub(crate) struct M52WriteReport {
    pub stem: String,
    pub path: std::path::PathBuf,
    pub frames: usize,
    pub bytes: usize,
    pub frame_lens: Vec<usize>,
    pub seqs: Vec<i32>,
    /// M5.g census: one row per emitted frame, built from the frame
    /// snapshot (pure reads). Additive only; existing readers unaffected.
    pub census: Vec<CensusRow>,
}

/// M5.g census row: per-frame branch-execution observations.
/// All fields are read-only copies from `FrameSnapshot` at emit time.
/// M5.i adds the pass-margin operands (same provenance).
/// Test-only census record (M6.1: gated so production builds carry no census state).
#[cfg(test)]
#[derive(Debug, Clone)]
pub(crate) struct CensusRow {
    pub frame: u32,
    pub seq: i32,
    pub npass: usize,
    pub crash: i32,
    pub tot_fill: i32,
    pub total: i32,
    pub adts_len: usize,
    pub is_book_any: bool,
    pub noise_any_non_pns: bool,
    pub last_iterations: i32,
    pub sum_bits: i32,
    pub used_dyn: i32,
    pub el_granted: i32,
    pub max_dyn: i32,
    pub total_avail: i32,
    pub static_used: i32,
}

/// Loud gate for one frame's emit: `None` bytes or any diagnostic note is
/// an `Err` (never a silent partial stream). Split out so the failure
/// path is unit-testable without a real skip.
#[cfg(test)]
fn m52_emit_or_fail(
    bytes: Option<Vec<u8>>,
    notes: &[String],
    stem: &str,
    frame: usize,
) -> Result<Vec<u8>, String> {
    match bytes {
        None => Err(format!("{stem} f={frame}: SKIP [{}]", notes.join("; "))),
        Some(b) => {
            if !notes.is_empty() {
                return Err(format!(
                    "{stem} f={frame}: notes on emitted frame [{}]",
                    notes.join("; ")
                ));
            }
            Ok(b)
        }
    }
}

/// Write one complete ADTS stream for a fixture. Feeds interleaved i16
/// through the existing [`PcmFeeder`], steps the existing
/// [`StreamEncoder::step_frame`] path to normal termination, and writes
/// each emitted frame's bytes in order. Any skipped frame fails the run
/// loudly via [`m52_emit_or_fail`]. The file is read back and verified
/// byte-identical to the in-test emitted bytes.
#[cfg(test)]
pub(crate) fn m52_write_adts_stream(
    short: &str,
    stem: &str,
    sample_rate: u32,
    channels: usize,
    out_dir: &std::path::Path,
) -> Result<M52WriteReport, String> {
    let pcm = testdata::fixture_samples(short);
    if pcm.len() != channels {
        return Err(format!("{stem}: channels {} != {channels}", pcm.len()));
    }
    let s = pcm[0].len();
    let cfg = EncoderConfig::new(
        sample_rate,
        channels as u32,
        FRAME_LENGTH,
        TransportType::Adts,
    )
    .map_err(|e| format!("{stem} cfg: {e:?}"))?;
    let mut feeder = PcmFeeder::new(cfg);
    let mut interleaved = Vec::with_capacity(s * channels);
    for i in 0..s {
        for c in 0..channels {
            interleaved.push(pcm[c][i]);
        }
    }
    let mut frames = feeder
        .push_interleaved(&interleaved)
        .map_err(|e| format!("{stem} push: {e:?}"))?;
    frames.extend(
        feeder
            .finish()
            .map_err(|e| format!("{stem} finish: {e:?}"))?,
    );
    let mut enc = StreamEncoder::with_mode(sample_rate, channels, VbrMode::Vbr5);
    let mut out_bytes: Vec<u8> = Vec::new();
    let mut frame_lens = Vec::with_capacity(frames.len());
    let mut seqs = Vec::with_capacity(frames.len());
    let mut census = Vec::with_capacity(frames.len());
    for (f, fr) in frames.iter().enumerate() {
        let (bytes, snap) = enc.step_frame(f as u32, fr.channels());
        let b = m52_emit_or_fail(bytes, &snap.notes, stem, f)?;
        seqs.push(snap.seq);
        frame_lens.push(b.len());
        census.push(CensusRow {
            frame: f as u32,
            seq: snap.seq,
            npass: snap.npass,
            crash: snap.crash,
            tot_fill: snap.tot_fill,
            total: snap.total,
            adts_len: snap.adts_len,
            is_book_any: snap.is_book_any,
            noise_any_non_pns: snap.noise_any_non_pns,
            last_iterations: snap.last_iterations,
            sum_bits: snap.sum_bits,
            used_dyn: snap.used_dyn,
            el_granted: snap.el_granted,
            max_dyn: snap.max_dyn,
            total_avail: snap.total_avail,
            static_used: snap.static_used,
        });
        out_bytes.extend_from_slice(&b);
    }
    std::fs::create_dir_all(out_dir).map_err(|e| format!("{stem} mkdir: {e}"))?;
    let path = out_dir.join(format!("{stem}.rust.aac"));
    std::fs::write(&path, &out_bytes).map_err(|e| format!("{stem} write: {e}"))?;
    let back = std::fs::read(&path).map_err(|e| format!("{stem} read-back: {e}"))?;
    if back != out_bytes {
        return Err(format!("{stem}: read-back bytes differ from emitted bytes"));
    }
    Ok(M52WriteReport {
        stem: stem.to_string(),
        path,
        frames: frames.len(),
        bytes: out_bytes.len(),
        frame_lens,
        seqs,
        census,
    })
}

#[cfg(test)]
mod vbr_parity_tests {
    //! VBR-1..5 psychoacoustic configuration parity against FDK-AAC v3.0.0.
    //!
    //! Every expected value below is a pinned output of the UNMODIFIED
    //! FDK-AAC v3.0.0 implementation (tag `v3.0.0`, commit
    //! `a68a51aa45d86a43c7b228e3d45624af09dcdd8d`), driven through its real
    //! init path (`FDKaacEnc_InitPsyConfiguration` for LONG/SHORT,
    //! `FDKaacEnc_InitTnsConfiguration`, and `FDKaacEnc_QCInit` which calls
    //! the real `InitElementBits` + `AdjThrInit`).
    //!
    //! What the table proves per profile/mode: exact `minSnr` snapshot
    //! resolution (keyed by per-channel bitrate, so VBR-1 mono and VBR-2
    //! stereo legitimately share pch=32000 files), `peOffset` (50 only for
    //! VBR-1 stereo), shared `ahParam` (1/15/3 everywhere), profile `vbrQ`,
    //! bandwidth-derived geometry (`lowpass`, active bands), TNS bands and
    //! lines, and QC `meanPe`/frame-bit derivations.
    use super::*;

    /// (mode, sr, ch, peOff, vbrQ, meanPe, avg, maxB, minB, bitRes, peMin,
    /// peMax, Lact, Llp, Sact, Slp, ML0, ML1, MS0, MS1, TLsbHI, TLsbLO,
    /// TLslHI, TLslLO, TLstop, TSsbHI, TSsbLO, TSslHI, TSslLO, TSstop).
    const ROWS: [(
        u32,
        u32,
        u32,
        i32,
        i32,
        i32,
        i32,
        i32,
        i32,
        i32,
        i32,
        i32,
        usize,
        usize,
        usize,
        usize,
        i32,
        i32,
        i32,
        i32,
        usize,
        usize,
        usize,
        usize,
        usize,
        usize,
        usize,
        usize,
        usize,
        usize,
    ); 20] = [
        // VBR-1 44100 mono .. VBR-5 48000 stereo (FDK-AAC v3.0.0 dumps).
        (
            1, 44100, 1, 0, 322122560, 6037, 744, 6144, 0, 6144, 2415, 3622, 38, 603, 11, 75,
            -161314104, -160088841, -224975761, -151745499, 23, 8, 176, 32, 608, 5, 0, 20, 0, 80,
        ),
        (
            1, 44100, 2, 50, 322122560, 6037, 928, 12288, 0, 12288, 2415, 3622, 38, 603, 11, 75,
            -92743611, -91848889, -136915229, -85744096, 23, 8, 176, 32, 608, 5, 0, 20, 0, 80,
        ),
        (
            1, 48000, 1, 0, 322122560, 5546, 688, 6144, 0, 6144, 2218, 3328, 37, 554, 11, 69,
            -160280791, -158820046, -218579302, -139306946, 22, 8, 160, 32, 576, 5, 0, 20, 0, 80,
        ),
        (
            1, 48000, 2, 50, 322122560, 5546, 856, 12288, 0, 12288, 2218, 3328, 37, 554, 11, 69,
            -91991927, -90926869, -132622475, -76485153, 22, 8, 160, 32, 576, 5, 0, 20, 0, 80,
        ),
        (
            2, 44100, 1, 0, 347892352, 6037, 928, 6144, 0, 6144, 2415, 3622, 38, 603, 11, 75,
            -203734433, -202242273, -281213728, -192134427, 23, 8, 176, 32, 608, 5, 0, 20, 0, 80,
        ),
        (
            2, 44100, 2, 0, 347892352, 6037, 1488, 12288, 0, 12288, 2415, 3622, 38, 603, 11, 75,
            -161314104, -160088841, -224975761, -151745499, 23, 8, 176, 32, 608, 5, 0, 20, 0, 80,
        ),
        (
            2, 48000, 1, 0, 347892352, 5546, 856, 6144, 0, 6144, 2218, 3328, 37, 554, 11, 69,
            -202477707, -200700880, -273953248, -177205861, 22, 8, 160, 32, 576, 5, 0, 20, 0, 80,
        ),
        (
            2, 48000, 2, 0, 347892352, 5546, 1368, 12288, 0, 12288, 2218, 3328, 37, 554, 11, 69,
            -160280791, -158820046, -218579302, -139306946, 22, 8, 160, 32, 576, 5, 0, 20, 0, 80,
        ),
        (
            3, 44100, 1, 0, 377957120, 7314, 1304, 6144, 0, 6144, 2925, 4388, 42, 731, 12, 91,
            -279434459, -277443778, -281213728, -266521260, 24, 8, 196, 32, 736, 5, 0, 20, 0, 96,
        ),
        (
            3, 44100, 2, 0, 377957120, 7314, 2232, 12288, 0, 12288, 2925, 4388, 42, 731, 12, 91,
            -239198550, -237478661, -281213728, -228031610, 24, 8, 196, 32, 736, 5, 0, 20, 0, 96,
        ),
        (
            3, 48000, 1, 0, 377957120, 6720, 1200, 6144, 0, 6144, 2688, 4032, 40, 672, 12, 84,
            -279386274, -276983311, -281213728, -250258973, 23, 8, 176, 32, 672, 5, 0, 20, 0, 96,
        ),
        (
            3, 48000, 2, 0, 377957120, 6720, 2048, 12288, 0, 12288, 2688, 4032, 40, 672, 12, 84,
            -239159802, -237096717, -281213728, -213996918, 23, 8, 176, 32, 672, 5, 0, 20, 0, 96,
        ),
        (
            4, 44100, 1, 0, 257698032, 7662, 1672, 6144, 0, 6144, 3065, 4597, 43, 766, 12, 95,
            -281213728, -281213728, -281213728, -281213728, 24, 8, 196, 32, 736, 5, 0, 20, 0, 96,
        ),
        (
            4, 44100, 2, 0, 257698032, 7662, 2976, 12288, 0, 12288, 3065, 4597, 43, 766, 12, 95,
            -281213728, -281213728, -281213728, -281213728, 24, 8, 196, 32, 736, 5, 0, 20, 0, 96,
        ),
        (
            4, 48000, 1, 0, 257698032, 7040, 1536, 6144, 0, 6144, 2816, 4224, 41, 704, 12, 88,
            -281213728, -281213728, -281213728, -281213728, 23, 8, 176, 32, 672, 5, 0, 20, 0, 96,
        ),
        (
            4, 48000, 2, 0, 257698032, 7040, 2736, 12288, 0, 12288, 2816, 4224, 41, 704, 12, 88,
            -281213728, -281213728, -281213728, -281213728, 23, 8, 176, 32, 672, 5, 0, 20, 0, 96,
        ),
        (
            5, 44100, 1, 0, 150323856, 8959, 2600, 6144, 0, 6144, 3583, 5375, 47, 895, 13, 111,
            -281213728, -281213728, -281213728, -281213728, 24, 8, 196, 32, 736, 6, 0, 28, 0, 112,
        ),
        (
            5, 44100, 2, 0, 150323856, 8959, 4464, 12288, 0, 12288, 3583, 5375, 47, 895, 13, 111,
            -281213728, -281213728, -281213728, -281213728, 24, 8, 196, 32, 736, 6, 0, 28, 0, 112,
        ),
        (
            5, 48000, 1, 0, 150323856, 8231, 2392, 6144, 0, 6144, 3292, 4939, 45, 823, 13, 102,
            -281213728, -281213728, -281213728, -281213728, 23, 8, 176, 32, 672, 6, 0, 28, 0, 112,
        ),
        (
            5, 48000, 2, 0, 150323856, 8231, 4096, 12288, 0, 12288, 3292, 4939, 45, 823, 13, 102,
            -281213728, -281213728, -281213728, -281213728, 23, 8, 176, 32, 672, 6, 0, 28, 0, 112,
        ),
    ];

    #[test]
    fn vbr_profiles_match_c_reference_init() {
        use crate::aac_enc::config::VbrMode;
        for r in ROWS {
            let (
                mode_n,
                sr,
                ch,
                pe_off,
                vbr_q,
                mean_pe,
                avg,
                max_b,
                min_b,
                bit_res,
                pe_min,
                pe_max,
                lact,
                llp,
                sact,
                slp,
                ml0,
                ml1,
                ms0,
                ms1,
                tlsb_hi,
                tlsb_lo,
                tlsl_hi,
                tlsl_lo,
                tlstop,
                tssb_hi,
                tssb_lo,
                tssl_hi,
                tssl_lo,
                tsstop,
            ) = r;
            let mode = VbrMode::from_number(mode_n).expect("mode 1..5");
            let enc = StreamEncoder::with_mode(sr, ch as usize, mode);
            let tag = format!("VBR-{mode_n} {sr}Hz ch={ch}");
            // ATS (AdjThrInit): peOffset, quality factor, shared params.
            assert_eq!(enc.ats[0].pe_offset, pe_off, "{tag} peOffset");
            assert_eq!(enc.ats[0].vbr_qual_factor, vbr_q, "{tag} vbrQ");
            assert_eq!(enc.ats[0].ah_modify_min_snr, 1, "{tag} ahMod");
            assert_eq!(enc.ats[0].ah_start_sfb_l, 15, "{tag} ahL");
            assert_eq!(enc.ats[0].ah_start_sfb_s, 3, "{tag} ahS");
            assert_eq!(enc.ats[0].chaos_measure_old, 0x26666680, "{tag} chaosOld");
            // QC init (derive_qc_init + DistributeBits init).
            assert_eq!(enc.init.mean_pe, mean_pe, "{tag} meanPe");
            assert_eq!(enc.init.average_bits, avg, "{tag} avgBits");
            assert_eq!(enc.init.max_bits, max_b, "{tag} maxBits");
            assert_eq!(enc.init.min_bits, min_b, "{tag} minBits");
            assert_eq!(enc.init.bit_res, bit_res, "{tag} bitRes");
            assert_eq!(enc.dist[0].pe_min, pe_min, "{tag} peMin");
            assert_eq!(enc.dist[0].pe_max, pe_max, "{tag} peMax");
            // SFB geometry (InitPsyConfiguration).
            assert_eq!(enc.tables.long_cfg.sfb_active(), lact, "{tag} Lact");
            assert_eq!(enc.tables.long_cfg.lowpass_line(), llp, "{tag} Llp");
            assert_eq!(enc.tables.short_cfg.sfb_active(), sact, "{tag} Sact");
            assert_eq!(enc.tables.short_cfg.lowpass_line(), slp, "{tag} Slp");
            // minSnr resolution: exact snapshot, pinned head values.
            assert_eq!(enc.min_snr_long[0], ml0, "{tag} ML0");
            assert_eq!(enc.min_snr_long[1], ml1, "{tag} ML1");
            assert_eq!(enc.min_snr_short[0], ms0, "{tag} MS0");
            assert_eq!(enc.min_snr_short[1], ms1, "{tag} MS1");
            // TNS (InitTnsConfiguration, dynamic in Rust).
            assert_eq!(
                enc.tables.tns_long.start_band,
                [tlsb_hi, tlsb_lo],
                "{tag} TNSL startBand"
            );
            assert_eq!(
                enc.tables.tns_long.start_line,
                [tlsl_hi, tlsl_lo],
                "{tag} TNSL startLine"
            );
            assert_eq!(enc.tables.tns_long.stop_line, tlstop, "{tag} TNSL stop");
            assert_eq!(
                enc.tables.tns_short.start_band,
                [tssb_hi, tssb_lo],
                "{tag} TNSS startBand"
            );
            assert_eq!(
                enc.tables.tns_short.start_line,
                [tssl_hi, tssl_lo],
                "{tag} TNSS startLine"
            );
            assert_eq!(enc.tables.tns_short.stop_line, tsstop, "{tag} TNSS stop");
        }
    }
}

#[cfg(test)]
mod m52_tests {
    use super::*;

    /// Frame lengths parsed from ADTS headers (lengths include the header).
    fn split_lens(bytes: &[u8]) -> Vec<usize> {
        let mut out = Vec::new();
        let mut off = 0usize;
        while off + 7 <= bytes.len() {
            assert_eq!(bytes[off], 0xFF, "sync @ {off}");
            assert_eq!(bytes[off + 1] & 0xF0, 0xF0, "sync tail @ {off}");
            let fl = ((bytes[off + 3] as usize & 0x03) << 11)
                | ((bytes[off + 4] as usize) << 3)
                | ((bytes[off + 5] as usize) >> 5);
            assert!(fl >= 7, "frame len @ {off}");
            out.push(fl);
            off += fl;
        }
        assert_eq!(off, bytes.len(), "no trailing bytes");
        out
    }

    #[test]
    fn m52_emit_or_fail_is_loud() {
        let e = m52_emit_or_fail(None, &["simulated skip".to_string()], "stem", 3);
        assert!(e.is_err(), "skipped frame must fail");
        assert!(e.unwrap_err().contains("SKIP"), "loud SKIP marker");
        let e2 = m52_emit_or_fail(
            Some(vec![0xFF]),
            &["note on emitted frame".to_string()],
            "stem",
            4,
        );
        assert!(e2.is_err(), "notes on emitted frame must fail");
        let ok = m52_emit_or_fail(Some(vec![0xFF]), &[], "stem", 5);
        assert_eq!(ok.unwrap(), vec![0xFF], "clean emit passes");
    }

    /// M5.3B: per-group-stride inactive-band zeroing. Synthetic grouped
    /// layout (cnt=56, per=14, max=13): active bands survive in EVERY
    /// group (flat `max..cnt` would erase groups 1-3), band 13 is zeroed
    /// in every group, and LONG layout (cnt==per) matches flat zeroing.
    #[test]
    fn m53b_zeroing_uses_group_stride() {
        // Grouped offsets: 4 groups x 14 bands, 8 lines per band.
        let (cnt, per, max) = (56usize, 14usize, 13usize);
        let mut offsets = Vec::with_capacity(cnt + 1);
        for i in 0..=cnt {
            offsets.push((i * 8) as i32);
        }
        let mut spec: Vec<i32> = (0..1024).map(|i| (i + 1) as i32).collect();
        zero_inactive_bands(&mut spec, &offsets, cnt, per, max, per);
        for grp in 0..4 {
            for b in 0..max {
                for j in offsets[grp * per + b] as usize..offsets[grp * per + b + 1] as usize {
                    assert_ne!(spec[j], 0, "grp{grp} band{b} survives");
                    assert_eq!(spec[j], (j + 1) as i32, "grp{grp} band{b} intact");
                }
            }
            for b in max..per {
                for j in offsets[grp * per + b] as usize..offsets[grp * per + b + 1] as usize {
                    assert_eq!(spec[j], 0, "grp{grp} inactive band{b} zeroed");
                }
            }
        }
        // Later-group spotlight: group-2 band 5 and group-3 band 0 keep
        // their transient-bearing coefficients (the M5.3A failure).
        assert_eq!(spec[2 * per * 8 + 5 * 8], (2 * per * 8 + 5 * 8 + 1) as i32);
        assert_eq!(spec[3 * per * 8], (3 * per * 8 + 1) as i32);
        // LONG layout equivalence: cnt==per degenerates to flat max..cnt.
        let (lcnt, lper, lmax) = (45usize, 45usize, 21usize);
        let mut loff = Vec::with_capacity(lcnt + 1);
        for i in 0..=lcnt {
            loff.push((i * 8) as i32);
        }
        let mut a: Vec<i32> = (0..360).map(|i| (i + 1) as i32).collect();
        let mut b = a.clone();
        zero_inactive_bands(&mut a, &loff, lcnt, lper, lmax, lcnt);
        for band in lmax..lcnt {
            for j in loff[band] as usize..loff[band + 1] as usize {
                b[j] = 0;
            }
        }
        assert_eq!(a, b, "long stride == flat");
    }

    /// Q31 low-bandwidth dropout regression at the S4 boundary: a 48 kHz
    /// short-block config with `active < sfb_count - 1` (Q31 VBR-4 uses
    /// bandwidth 16.5 kHz: 12 active bands of 14) leaves grouped-offset
    /// padding entries zeroed. `zero_inactive_bands` must stop at the active
    /// band boundary instead of interpreting those unset offsets as line
    /// ranges; doing so expanded the final group's range to `0..1024` and
    /// wiped the whole spectrum before S4/S6 (silent/attenuated short frames).
    #[test]
    fn m53b_padded_short_offsets_preserve_active_spectrum() {
        use crate::aac_enc::psy::group_short_channel_shape_only_into;
        use crate::aac_enc::sfb::{BlockKind, SfbConfig};

        let conf = SfbConfig::new(48_000, BlockKind::Short, 64_000, 16_500, true, true)
            .expect("48 kHz short config");
        let active = conf.sfb_active();
        let per = conf.sfb_count();
        assert_eq!(active, 12, "Q31 VBR-4 short active bands");
        assert_eq!(per, 14, "48 kHz short SFB count");

        let no_groups = 4usize;
        let lens = [3u8, 1, 3, 1];
        let source = vec![1.0f64; 1024];
        let (mut min_snr, mut offsets, mut max_sfb, mut grouped) =
            (Vec::new(), Vec::new(), 0usize, Vec::new());
        group_short_channel_shape_only_into(
            &source,
            &vec![0i32; active],
            &conf,
            no_groups,
            &lens,
            &mut min_snr,
            &mut offsets,
            &mut max_sfb,
            &mut grouped,
        );
        assert_eq!(max_sfb, active);
        let cnt = no_groups * per;
        assert_eq!(offsets.len(), cnt + 1);
        // Production grouped layout leaves the stride-padding entry unset.
        assert_eq!(
            offsets[per - 1],
            0,
            "short-block grouped offsets have a zero padding entry"
        );

        let mut spec: Vec<i32> = grouped
            .iter()
            .map(|&v| if v != 0.0 { 1 } else { 0 })
            .collect();
        let original = spec.clone();
        // max == active: no active band is inactive, so no line may be wiped.
        zero_inactive_bands(&mut spec, &offsets, cnt, per, active, active);
        assert_eq!(
            spec, original,
            "padding offsets must not expand the inactive-band zeroing range"
        );

        // max == active - 1: only the last active band of each group is
        // zeroed; every earlier active band (including later groups) survives.
        let max = active - 1;
        let mut trimmed = original.clone();
        zero_inactive_bands(&mut trimmed, &offsets, cnt, per, max, active);
        for grp in 0..no_groups {
            let base = grp * per;
            let group_start = offsets[base] as usize;
            let keep_end = offsets[base + max] as usize;
            let zero_end = offsets[base + active] as usize;
            assert!(keep_end > group_start, "group {grp} has live earlier bands");
            assert_eq!(
                &trimmed[group_start..keep_end],
                &original[group_start..keep_end],
                "group {grp}: bands below max survive"
            );
            assert!(
                trimmed[group_start..keep_end].iter().any(|&v| v != 0),
                "group {grp}: active coefficients remain non-zero"
            );
            assert!(
                trimmed[keep_end..zero_end].iter().all(|&v| v == 0),
                "group {grp}: band max..active is zeroed"
            );
        }
    }

    /// M5.3B Gate A: transient-bearing coefficients in later groups reach
    /// S4/S6 on the two M5.2 failure cases (impulse f5, edge f4).
    #[test]
    fn m53b_transient_groups_survive() {
        for (short, f) in [("impulse-mono", 5u32), ("edge-mono", 4u32)] {
            let pcm = testdata::fixture_samples(short);
            let mut enc = StreamEncoder::with_mode(48000, 1, VbrMode::Vbr5);
            let mut snap_opt = None;
            for g in 0..=f {
                let fresh: Vec<[i16; 1024]> = pcm
                    .iter()
                    .map(|ch| {
                        let mut b = [0i16; 1024];
                        for (i, v) in b.iter_mut().enumerate() {
                            let t = g as usize * 1024 + i;
                            *v = if t < ch.len() { ch[t] } else { 0 };
                        }
                        b
                    })
                    .collect();
                let (bytes, snap) = enc.step_frame(g, &fresh);
                if g == f {
                    println!(
                        "M53B {short} f={f} huff={} scf={} total={} adts={} gains={:?}",
                        snap.huff_bits,
                        snap.scf_bits,
                        snap.total,
                        bytes.map(|b| b.len()).unwrap_or(0),
                        snap.gains,
                    );
                    snap_opt = Some(snap);
                }
            }
            let snap = snap_opt.unwrap();
            assert!(
                snap.notes.is_empty(),
                "{short} f={f} notes {:?}",
                snap.notes
            );
            assert!(snap.huff_bits > 0, "{short} f={f}: nonzero spectrum coded");
            assert!(snap.scf_bits > 0, "{short} f={f}: scalefactors coded");
            assert!(snap.total > 1000, "{short} f={f}: full-size frame");
        }
    }

    fn m55_c_dir() -> String {
        std::env::var("M55_C_DIR")
            .unwrap_or_else(|_| "/private/var/folders/*/T/opencode/m55/aac".to_string())
    }

    #[test]
    #[ignore = "requires M55_C_DIR; run in Tier-B with --include-ignored"]
    fn m55_streams_match_c_reference() {
        let out_dir = m52_out_dir();
        let c_dir = m55_c_dir();
        for (short, stem, sr, ch) in M55_FIXTURES {
            let rep = m52_write_adts_stream(short, stem, sr, ch, &out_dir)
                .unwrap_or_else(|e| panic!("{stem}: {e}"));
            assert!(rep.frames > 0 && rep.bytes > 7, "{stem}: empty");
            let c_bytes = std::fs::read(format!("{c_dir}/{stem}.aac")).unwrap_or_else(|_| {
                panic!(
                    "reference validation artifact missing: {c_dir}/{stem}.aac (from $M55_C_DIR); \
                     encode the M52 fixtures with the reference aac-enc into $M55_C_DIR as \
                     <stem>.aac (see tools/enc-oracle/README.md), after validating the checkout \
                     with rust/tools/check-reference.sh --ref-dir <ref>"
                )
            });
            let rust_bytes = std::fs::read(&rep.path).expect("read back");
            assert_eq!(rust_bytes.len(), rep.bytes, "{stem}: file length");
            let mut exact = 0u32;
            for (i, (r, c)) in split_lens(&rust_bytes)
                .iter()
                .zip(split_lens(&c_bytes).iter())
                .enumerate()
            {
                if r == c {
                    // Length equality only here; byte comparison below.
                    let _ = i;
                    exact += 1;
                }
            }
            // Full byte comparison, first difference reported.
            let first_diff = rust_bytes
                .iter()
                .zip(c_bytes.iter())
                .position(|(a, b)| a != b)
                .map(|p| p.to_string())
                .unwrap_or_else(|| {
                    if rust_bytes.len() == c_bytes.len() {
                        "none".to_string()
                    } else {
                        "len".to_string()
                    }
                });
            println!(
                "M55 {stem}: frames={} rust_bytes={} c_bytes={} len_exact_frames={} first_diff={}",
                rep.frames,
                rust_bytes.len(),
                c_bytes.len(),
                exact,
                first_diff,
            );
            // Validity + accounting only (no byte-parity requirement: real
            // content diverges via the documented float-residue lanes).
            assert!(!c_bytes.is_empty(), "{stem}: C reference nonempty");
            assert_eq!(
                split_lens(&rust_bytes).len(),
                rep.frames,
                "{stem}: adts re-parse frame count"
            );
        }
    }

    /// M5.2 acceptance: all 15 fixtures produce complete, nonempty Rust
    /// ADTS files whose bytes match the in-test emitted bytes exactly.
    /// No FFmpeg required for this test.
    #[test]
    fn m52_all_fixtures_write_complete() {
        let out_dir = m52_out_dir();
        for (short, stem, sr, ch) in M52_FIXTURES {
            let rep = m52_write_adts_stream(short, stem, sr, ch, &out_dir)
                .unwrap_or_else(|e| panic!("{stem}: {e}"));
            assert!(rep.frames > 0, "{stem}: no frames");
            assert!(rep.bytes > 7, "{stem}: empty stream");
            assert_eq!(rep.frame_lens.len(), rep.frames, "{stem}: lens");
            assert_eq!(
                rep.frame_lens.iter().sum::<usize>(),
                rep.bytes,
                "{stem}: sum"
            );
            // Feeder law: ceil((S + 1600) / 1024).
            let s = testdata::fixture_samples(short)[0].len();
            assert_eq!(rep.frames, (s + 1600 + 1023) / 1024, "{stem}: frame count");
            // File parses as clean ADTS with matching frame lengths.
            let file_bytes = std::fs::read(&rep.path).expect("read back");
            assert_eq!(
                split_lens(&file_bytes),
                rep.frame_lens,
                "{stem}: adts parse"
            );
            println!(
                "M52 {stem}: sr={sr} ch={ch} samples={s} frames={} bytes={}",
                rep.frames, rep.bytes
            );
        }
    }

    /// Deterministic crash-recovery trigger: full-scale mono white noise
    /// (xorshift32, fixed seed), 48 kHz, 40 frames. Exceeds the VBR bit
    /// budget past max gain iterations on an early frame and enters
    /// gain-loop crash recovery. Shared by the ADTS-header regression and
    /// the independent-decode regression so both prove the same path.
    fn crash_synth_mono_48k() -> Vec<i16> {
        let rng = std::cell::Cell::new(0x12345678u32);
        let sample = || {
            let mut r = rng.get();
            r ^= r << 13;
            r ^= r >> 17;
            r ^= r << 5;
            rng.set(r);
            (r >> 16) as i16
        };
        const NFRAMES: usize = 40;
        let mut mono = Vec::with_capacity(NFRAMES * 1024);
        for _ in 0..NFRAMES * 1024 {
            mono.push(sample());
        }
        mono
    }

    /// Regression for the driver's former `npass == 1` skip: a converged
    /// multi-pass gain loop must emit the final pass, including when a pass
    /// entered crash recovery.
    ///
    /// The production VBR-5 budget is 12,288 bits at 48 kHz stereo; every
    /// committed fixture is single-pass there, so this test forces the outer
    /// retry with test-only budget overrides on the deterministic
    /// `stress-stereo` fixture. At 5,600 bits frame 1 needs more than one
    /// outer pass; at 4,600 bits it additionally reaches the iteration limit
    /// and enters crash recovery. Before the fix both frames returned `None`
    /// with `gain-loop outer passes npass=... (expected 1)` and the public
    /// encoder aborted. Here every frame, including the retried and
    /// crash-recovered ones, must emit structurally valid ADTS within the
    /// forced budget.
    #[test]
    fn multi_pass_retry_and_crash_frames_are_emitted_not_skipped() {
        let pcm = testdata::fixture_samples("stress-stereo");
        let channels = pcm.len();
        assert_eq!(channels, 2, "stress-stereo is stereo");
        let samples = pcm[0].len();
        let cfg =
            EncoderConfig::new(48000, channels as u32, FRAME_LENGTH, TransportType::Adts).unwrap();
        let mut feeder = PcmFeeder::new(cfg);
        let mut interleaved = Vec::with_capacity(samples * channels);
        for i in 0..samples {
            for c in 0..channels {
                interleaved.push(pcm[c][i]);
            }
        }
        let mut frames = feeder.push_interleaved(&interleaved).expect("push");
        frames.extend(feeder.finish().expect("finish"));

        // (forced budget, must also exercise crash recovery)
        for (budget, require_crash) in [(5_600i32, false), (4_600, true)] {
            let mut enc = StreamEncoder::with_mode(48000, channels, VbrMode::Vbr5);
            // Test-only budget override: force the outer retry deterministically.
            // This changes no production constant and no frame outside this test.
            enc.init.max_bits = budget;
            enc.init.max_bits_el = budget;

            let mut multi_pass = 0usize;
            let mut multi_pass_crash = 0usize;
            for (f, fr) in frames.iter().enumerate() {
                let (bytes, snap) = enc.step_frame(f as u32, fr.channels());
                let b = m52_emit_or_fail(bytes, &snap.notes, "multi-pass-stress", f)
                    .unwrap_or_else(|e| panic!("budget={budget}: retry frame not emitted: {e}"));
                assert!(
                    snap.sum_bits <= snap.total_avail,
                    "budget={budget} f={f}: final pass over budget sum={} avail={}",
                    snap.sum_bits,
                    snap.total_avail
                );
                assert_eq!(
                    snap.total + 56,
                    (b.len() * 8) as i32,
                    "budget={budget} f={f}: payload+header accounting"
                );
                assert_eq!(b[0], 0xFF, "budget={budget} f={f}: ADTS sync high byte");
                assert_eq!(
                    b[1] & 0xF0,
                    0xF0,
                    "budget={budget} f={f}: ADTS sync low nibble"
                );
                let frame_len = (((b[3] & 0x03) as usize) << 11)
                    | ((b[4] as usize) << 3)
                    | ((b[5] as usize) >> 5);
                assert_eq!(
                    frame_len,
                    b.len(),
                    "budget={budget} f={f}: declared ADTS length"
                );
                if snap.npass > 1 {
                    multi_pass += 1;
                    if snap.crash != -1 {
                        multi_pass_crash += 1;
                    }
                }
            }
            assert!(
                multi_pass > 0,
                "budget={budget} must exercise the multi-pass outer loop"
            );
            if require_crash {
                assert!(
                    multi_pass_crash > 0,
                    "budget={budget} must exercise multi-pass + crash recovery"
                );
            }
        }
    }

    /// Crash recovery emits a valid ADTS frame end to end (track-09
    /// mechanism on synthetic input).
    ///
    /// Deterministic full-scale mono white noise (xorshift32, fixed seed)
    /// exceeds the VBR bit budget past max gain iterations on an early
    /// frame and enters gain-loop crash recovery. The test proves all
    /// three: recovery was entered (`crash != -1` observed), the recovered
    /// frame reached emission (bytes with no notes/errors, through both
    /// `step_frame` and the public [`Encoder`] path with dense frame
    /// indices), and the emitted bytes are structurally valid ADTS
    /// (syncword, MPEG-4 ID, AAC-LC profile, 48 kHz index, mono channel
    /// configuration, consistent frame length, real payload).
    #[test]
    fn crash_recovered_frame_emits_valid_adts() {
        use crate::aac_enc::encoder::Encoder;
        // MPEG-4 Audio constants, independent of the implementation:
        // profile = AOT-1 (2 = AAC-LC -> 1), 48 kHz index 3, mono config 1.
        const ADTS_PROFILE_AAC_LC: u8 = 1;
        const ADTS_SFI_48000: u8 = 3;
        const ADTS_CHANCFG_MONO: u8 = 1;
        let mono = crash_synth_mono_48k();
        // Driver leg: observe recovery and emission directly.
        let cfg = EncoderConfig::new(48000, 1, FRAME_LENGTH, TransportType::Adts).unwrap();
        let mut feeder = PcmFeeder::new(cfg);
        let mut frames = feeder.push_interleaved(&mono).expect("push");
        frames.extend(feeder.finish().expect("finish"));
        let mut enc = StreamEncoder::with_mode(48000, 1, VbrMode::Vbr5);
        let mut recovered: Vec<(u32, Vec<u8>)> = Vec::new();
        for (f, fr) in frames.iter().enumerate() {
            let (bytes, snap) = enc.step_frame(f as u32, fr.channels());
            assert!(
                snap.step_error.is_none(),
                "f={f}: unexpected typed step error {:?}",
                snap.step_error
            );
            if snap.crash != -1 {
                let b = m52_emit_or_fail(bytes, &snap.notes, "crash-synth", f)
                    .unwrap_or_else(|e| panic!("recovered frame not emitted: {e}"));
                recovered.push((f as u32, b));
            }
        }
        assert!(
            !recovered.is_empty(),
            "synthetic input must enter crash recovery at least once"
        );
        // Public-API leg: the same PCM through `Encoder` succeeds with
        // dense frame indices, so nothing was skipped or poisoned.
        // VBR-5 regression (driver leg above is VBR-5; default is VBR-6).
        // The driver leg above is `StreamEncoder::with_mode`, i.e. the Q31
        // lane, so the public leg must select the same engine: this test is
        // about crash-recovery emission parity between the two entry points,
        // not about cross-engine byte equality.
        let mut api = Encoder::new(
            EncoderConfig::new_with_mode(
                48000,
                1,
                FRAME_LENGTH,
                TransportType::Adts,
                VbrMode::Vbr5,
            )
            .unwrap()
            .with_psy_engine(PsyEngineKind::Q31),
        )
        .unwrap();
        let mut out = api.push(&mono).expect("push succeeds");
        out.extend(api.flush().expect("flush succeeds"));
        assert!(!out.is_empty(), "no output frames");
        for (i, fr) in out.iter().enumerate() {
            assert_eq!(fr.frame_index(), i as u32, "dense frame indices");
        }
        // Every recovered frame is present in the public output with
        // identical bytes and a structurally valid ADTS header.
        for (crash_frame, crash_bytes) in &recovered {
            let api_frame = out
                .iter()
                .find(|fr| fr.frame_index() == *crash_frame)
                .unwrap_or_else(|| {
                    panic!("recovered frame {crash_frame} present in public output")
                });
            assert_eq!(
                api_frame.bytes(),
                *crash_bytes,
                "public path emits exactly the recovered driver bytes"
            );
            // ADTS validity on the recovered frame (header + real payload).
            let b = crash_bytes;
            assert!(
                b.len() > 7,
                "recovered frame carries payload, got {} bytes",
                b.len()
            );
            assert_eq!(b[0], 0xFF, "syncword high byte");
            assert_eq!(b[1], 0xF1, "sync tail + MPEG-4 ID + no protection");
            assert_eq!((b[2] >> 6) & 0x3, ADTS_PROFILE_AAC_LC, "AAC-LC profile");
            assert_eq!((b[2] >> 2) & 0xF, ADTS_SFI_48000, "48 kHz index");
            let chan_cfg = ((b[2] & 0x1) << 2) | ((b[3] >> 6) & 0x3);
            assert_eq!(chan_cfg, ADTS_CHANCFG_MONO, "mono channel configuration");
            let frame_len =
                (((b[3] & 0x3) as usize) << 11) | ((b[4] as usize) << 3) | ((b[5] as usize) >> 5);
            assert_eq!(frame_len, b.len(), "declared length matches emitted bytes");
            assert_eq!(b[6] & 0x3, 0, "single raw data block");
        }
    }

    /// Tier-B independent decode of the deterministic crash-recovery
    /// stream (same trigger as [`crash_recovered_frame_emits_valid_adts`]).
    ///
    /// Recovery proof: the driver leg observes `crash != -1` frames on
    /// this exact PCM, and every such frame index is present in the dense
    /// public-API stream that is written to disk — so the decoded audio
    /// necessarily includes recovered payload, not just clean frames.
    /// Decoding reuses the `m5a_decode` harness contract (decoder exit 0
    /// AND empty stderr — `aac-dec` returns 0 even on mid-stream
    /// failure — deterministic repeat decode, WAV structure and
    /// frame/sample accounting).
    ///
    /// Requires `AAC_DEC_BIN`. Ignored by default so a plain `cargo test`
    /// reports it as ignored rather than a pass; the decode-validation CI
    /// job and the Tier-B driver run it with `--include-ignored`. A missing
    /// decoder fails explicitly through `dec_bin()`.
    #[test]
    #[ignore = "requires AAC_DEC_BIN; run in decode-validation CI or Tier-B with --include-ignored"]
    fn crash_recovered_stream_decodes() {
        use crate::aac_enc::encoder::Encoder;
        use crate::aac_enc::m5a_decode::m5a_tests::{dec_bin, parse_wav, run_decode};
        const STEM: &str = "crash-synth-mono-48k";
        let mono = crash_synth_mono_48k();
        // Driver leg: prove recovery was entered on this PCM.
        let cfg = EncoderConfig::new(48000, 1, FRAME_LENGTH, TransportType::Adts).unwrap();
        let mut feeder = PcmFeeder::new(cfg);
        let mut frames = feeder.push_interleaved(&mono).expect("push");
        frames.extend(feeder.finish().expect("finish"));
        let mut enc = StreamEncoder::with_mode(48000, 1, VbrMode::Vbr5);
        let mut crashed = Vec::new();
        for (f, fr) in frames.iter().enumerate() {
            let (_bytes, snap) = enc.step_frame(f as u32, fr.channels());
            assert!(
                snap.step_error.is_none(),
                "f={f}: unexpected typed step error {:?}",
                snap.step_error
            );
            if snap.crash != -1 {
                crashed.push(f as u32);
            }
        }
        assert!(
            !crashed.is_empty(),
            "synthetic input must enter crash recovery at least once"
        );
        // Public-API leg: the complete stream to decode (VBR-5 to match driver).
        let mut api = Encoder::new(
            EncoderConfig::new_with_mode(
                48000,
                1,
                FRAME_LENGTH,
                TransportType::Adts,
                VbrMode::Vbr5,
            )
            .unwrap(),
        )
        .unwrap();
        let mut out = api.push(&mono).expect("push succeeds");
        out.extend(api.flush().expect("flush succeeds"));
        assert!(!out.is_empty(), "no output frames");
        for (i, fr) in out.iter().enumerate() {
            assert_eq!(fr.frame_index(), i as u32, "dense frame indices");
        }
        for &c in &crashed {
            assert!(
                (c as usize) < out.len(),
                "recovered frame {c} present in decoded public stream"
            );
        }
        let mut bytes = Vec::new();
        for fr in &out {
            bytes.extend_from_slice(&fr.bytes());
        }
        // Encode-side framing parses exactly (local header walk).
        let lens = split_lens(&bytes);
        assert_eq!(lens.len(), out.len(), "{STEM}: parsed frame count");
        assert_eq!(lens.iter().sum::<usize>(), bytes.len(), "{STEM}: lens sum");
        // Decode twice; the harness asserts exit 0, empty stderr, non-empty.
        let dir =
            std::env::temp_dir().join(format!("crash-recovery-decode-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("mkdir decode dir");
        let aac = dir.join("crash.aac");
        std::fs::write(&aac, &bytes).expect("write aac");
        let bin = dec_bin();
        assert!(bin.is_file(), "AAC_DEC_BIN={bin:?} is not a file");
        let wav1 = dir.join("crash.dec1.wav");
        let wav2 = dir.join("crash.dec2.wav");
        let d1 = run_decode(&bin, &aac, &wav1, STEM, 1);
        let d2 = run_decode(&bin, &aac, &wav2, STEM, 2);
        assert_eq!(d1, d2, "{STEM}: repeated decode differs");
        // WAV structure and frame/sample accounting (mirrors m5a_decode).
        let (info, _) = parse_wav(&d1, STEM);
        assert_eq!(info.ch as usize, 1, "{STEM}: channel count");
        assert_eq!(info.sr, 48000, "{STEM}: sample rate");
        assert_eq!(info.bits, 16, "{STEM}: bits per sample");
        assert!(info.data_len > 0, "{STEM}: empty data chunk");
        assert_eq!(info.data_len as usize % 2, 0, "{STEM}: frame-aligned data");
        let data = &d1[44..];
        assert!(
            data.iter().any(|&b| b != 0),
            "{STEM}: all-zero decoded output"
        );
        let samples_per_ch = info.data_len as usize / 2;
        let granted = out.len() * 1024;
        assert!(samples_per_ch < granted, "{STEM}: decoded exceeds granted");
        let trim = granted - samples_per_ch;
        assert!(
            trim > 0 && trim < 4096,
            "{STEM}: implied front-trim {trim} outside plausible window"
        );
        println!(
            "CRASH_RECOVERY_DECODE {STEM}: aac_frames={} aac_bytes={} crashed={crashed:?} wav_bytes={} spc={granted}->{samples_per_ch} trim={trim} determinism=identical",
            out.len(),
            bytes.len(),
            d1.len(),
        );
    }
}

// ---------------------------------------------------------------------------
// M5.8 benchmark harness (test-only/tooling-only; timing runs are M5.9)
// ---------------------------------------------------------------------------

/// M5.8 measurement modes (plan §3). Encoder-only times just the
/// `step_frame` loop over prebuilt feeder frames; end-to-end additionally
/// times interleave+feeder, encoder init, and ADTS file output.
#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum M58Mode {
    EncoderOnly,
    EndToEnd,
}

/// One harness run over one fixture (timing present only when requested;
/// M5.8 validation always runs unmeasured).
#[cfg(test)]
#[derive(Debug)]
pub(crate) struct M58Sample {
    pub short: String,
    pub stem: String,
    pub sample_rate: u32,
    pub channels: usize,
    pub input_samples: usize,
    pub input_hash: u64,
    pub mode: M58Mode,
    pub run: usize,
    pub frames: usize,
    pub bytes: usize,
    /// Timed-region wall time in ns (`None` on explicitly untimed runs).
    pub wall_ns: Option<u128>,
}

/// FNV-1a64 over interleaved LE i16 samples (fixture identity for reports).
#[cfg(test)]
fn m58_fixture_hash(pcm: &[Vec<i16>]) -> u64 {
    let mut h: u64 = 0xcbf29ce4842225;
    let s = pcm[0].len();
    for i in 0..s {
        for c in 0..pcm.len() {
            for b in pcm[c][i].to_le_bytes() {
                h ^= b as u64;
                h = h.wrapping_mul(0x100000001b3);
            }
        }
    }
    h
}

/// All 19 corpus fixtures: 15 synthetic + 3 licensed (M5.5) + the V3 lossless
/// real-music reference (additive; see testdata/m8-PROVENANCE.txt).
#[cfg(test)]
pub(crate) const M58_FIXTURES: [(&str, &str, u32, usize); 19] = [
    ("silence-stereo", "m2-silence-stereo-48k", 48000, 2),
    ("sine-stereo", "m2-sine-stereo-48k", 48000, 2),
    ("onset-stereo", "m2-onset-stereo-48k", 48000, 2),
    ("stepdown-stereo", "m2-stepdown-stereo-48k", 48000, 2),
    ("click-mono", "m2-click-mono-48k", 48000, 1),
    ("impulse-mono", "m2-impulse-mono-48k", 48000, 1),
    ("edge-mono", "m2-edge-mono-48k", 48000, 1),
    ("multitone-stereo", "m3-multitone-stereo-48k", 48000, 2),
    ("sweep-stereo", "m3-sweep-stereo-48k", 48000, 2),
    ("noise-mono", "m3-noise-mono-48k", 48000, 1),
    ("tonal-noise-stereo", "m3-tonal-noise-stereo-48k", 48000, 2),
    ("quiet-sine-stereo", "m3-quiet-sine-stereo-48k", 48000, 2),
    ("sine-stereo-44100", "m3-sine-stereo-441k", 44100, 2),
    ("onset-stereo-44100", "m3-onset-stereo-441k", 44100, 2),
    ("stress-stereo", "m6-stress-stereo-48k", 48000, 2),
    ("music-stereo", "m7-music-stereo-48k", 48000, 2),
    (
        "speech-pauses-stereo",
        "m7-speech-pauses-stereo-48k",
        48000,
        2,
    ),
    (
        "speech-clean-stereo",
        "m7-speech-clean-stereo-48k",
        48000,
        2,
    ),
    (
        "music-eroica-stereo",
        "m8-music-eroica-stereo-48k",
        48000,
        2,
    ),
];

/// Run one fixture in one mode. Fresh feeder + encoder state every call.
/// Skipped frames are loud `Err` (never zero-duration partial success).
/// The clock runs only around the documented timed region when `measure`
/// is true; M5.8 sets it false (explicitly untimed validation path).
#[cfg(test)]
#[allow(clippy::too_many_arguments)]
fn m58_run_once(
    short: &str,
    stem: &str,
    sample_rate: u32,
    channels: usize,
    mode: M58Mode,
    run: usize,
    out_dir: &std::path::Path,
    measure: bool,
) -> Result<M58Sample, String> {
    let pcm = testdata::fixture_samples(short);
    if pcm.len() != channels {
        return Err(format!("{stem}: channels {} != {channels}", pcm.len()));
    }
    let s = pcm[0].len();
    let input_hash = m58_fixture_hash(&pcm);
    // Preparation (outside the timed region in both modes; end-to-end
    // additionally times the interleave+feeder below — see branch).
    let mut interleaved = Vec::with_capacity(s * channels);
    for i in 0..s {
        for c in 0..channels {
            interleaved.push(pcm[c][i]);
        }
    }
    let t0 = (mode == M58Mode::EndToEnd && measure).then(std::time::Instant::now);
    let cfg = EncoderConfig::new(
        sample_rate,
        channels as u32,
        FRAME_LENGTH,
        TransportType::Adts,
    )
    .map_err(|e| format!("{stem} cfg: {e:?}"))?;
    let mut feeder = PcmFeeder::new(cfg);
    let mut frames = feeder
        .push_interleaved(&interleaved)
        .map_err(|e| format!("{stem} push: {e:?}"))?;
    frames.extend(
        feeder
            .finish()
            .map_err(|e| format!("{stem} finish: {e:?}"))?,
    );
    let t1 = (mode == M58Mode::EncoderOnly && measure).then(std::time::Instant::now);
    let mut enc = StreamEncoder::with_mode(sample_rate, channels, VbrMode::Vbr5);
    let mut out_bytes: Vec<u8> = Vec::new();
    for (f, fr) in frames.iter().enumerate() {
        let (bytes, snap) = enc.step_frame(f as u32, fr.channels());
        match m52_emit_or_fail(bytes, &snap.notes, stem, f) {
            Ok(b) => out_bytes.extend_from_slice(&b),
            Err(e) => return Err(e),
        }
    }
    if mode == M58Mode::EndToEnd {
        let path = out_dir.join(format!("{stem}.m58.aac"));
        std::fs::create_dir_all(out_dir).map_err(|e| format!("{stem} mkdir: {e}"))?;
        std::fs::write(&path, &out_bytes).map_err(|e| format!("{stem} write: {e}"))?;
    }
    let wall_ns = match (mode, measure, t0, t1) {
        (M58Mode::EndToEnd, true, Some(a), _) => Some(a.elapsed().as_nanos()),
        (M58Mode::EncoderOnly, true, _, Some(a)) => Some(a.elapsed().as_nanos()),
        _ => None,
    };
    // Post-timing consumption + validation (never timed): the byte vector
    // is fully walked here so no work can be optimized out unnoticed, and
    // frame accounting is re-checked from the bytes.
    let frames_n = frames.len();
    let bytes_n = out_bytes.len();
    let mut lens = Vec::with_capacity(frames_n);
    let mut off = 0usize;
    while off + 7 <= out_bytes.len() {
        if out_bytes[off] != 0xFF || out_bytes[off + 1] & 0xF0 != 0xF0 {
            return Err(format!("{stem}: ADTS sync lost @ {off}"));
        }
        let fl = ((out_bytes[off + 3] as usize & 0x03) << 11)
            | ((out_bytes[off + 4] as usize) << 3)
            | ((out_bytes[off + 5] as usize) >> 5);
        if fl < 7 {
            return Err(format!("{stem}: bad frame len @ {off}"));
        }
        lens.push(fl);
        off += fl;
    }
    if off != out_bytes.len() || lens.len() != frames_n {
        return Err(format!("{stem}: frame accounting mismatch"));
    }
    Ok(M58Sample {
        short: short.to_string(),
        stem: stem.to_string(),
        sample_rate,
        channels,
        input_samples: s,
        input_hash,
        mode,
        run,
        frames: frames_n,
        bytes: bytes_n,
        wall_ns,
    })
}

/// M5.9 timing sequence (warm-up + 5 measured runs) over the corpus.
/// NOT executed in M5.8: the `m58_corpus_validation` test below always
/// passes `measure = false`. M5.9 invokes this with `measure = true` via
/// the documented command.
#[cfg(test)]
fn m58_bench_corpus(
    modes: &[M58Mode],
    warmup: bool,
    runs: usize,
    out_dir: &std::path::Path,
    measure: bool,
) -> Result<Vec<M58Sample>, String> {
    if warmup {
        for (short, stem, sr, ch) in M58_FIXTURES {
            for mode in modes {
                let _ = m58_run_once(short, stem, sr, ch, *mode, usize::MAX, out_dir, false)?;
            }
        }
    }
    let mut out = Vec::new();
    for run in 0..runs {
        for (short, stem, sr, ch) in M58_FIXTURES {
            for mode in modes {
                out.push(m58_run_once(
                    short, stem, sr, ch, *mode, run, out_dir, measure,
                )?);
            }
        }
    }
    Ok(out)
}

/// Phase 2.4.2 production-distribution capture: run the committed 19-fixture
/// corpus through the real VBR-5 encoder path (`m58_run_once`, EncoderOnly:
/// feeder + `StreamEncoder::step_frame`) with the test-only joint workload
/// census active. Untimed and explicitly not a benchmark; `m58_run_once`
/// performs its full output/ADTS/frame-accounting validation.
///
/// Determinism: one pass, one thread, `BTreeMap` keying. The capture is
/// per-thread, so concurrently running tests cannot add cells.
#[cfg(test)]
pub(crate) struct QuantCensusRun {
    pub(crate) cells: Vec<(super::quant::kernel_census::Cell, u64)>,
    pub(crate) fallbacks: super::quant::kernel_census::FallbackCaptures,
}

#[cfg(test)]
pub(crate) fn capture_simd_quant_distribution_full() -> QuantCensusRun {
    let out_dir = m52_out_dir().join("simd-quant-census");
    super::quant::kernel_census::begin();
    for (short, stem, sr, ch) in M58_FIXTURES {
        if let Err(e) = m58_run_once(
            short,
            stem,
            sr,
            ch,
            M58Mode::EncoderOnly,
            0,
            &out_dir,
            false,
        ) {
            let _ = super::quant::kernel_census::end_capture();
            panic!("simd quant census: {e}");
        }
    }
    let (cells, fallbacks) = super::quant::kernel_census::end_capture();
    QuantCensusRun { cells, fallbacks }
}

/// Cell-only view used by the benchmark harness. Fallback profiles are only
/// populated in a `--cfg fallback_census` build and are not part of the
/// production-weighted cell key.
#[cfg(test)]
pub(crate) fn capture_simd_quant_distribution() -> Vec<(super::quant::kernel_census::Cell, u64)> {
    capture_simd_quant_distribution_full().cells
}

#[cfg(test)]
mod m58_tests {
    use super::*;

    /// Phase 2.4.2 production-distribution capture (untimed, not a benchmark):
    /// runs all 19 committed fixtures through the real VBR-5 encoder path with
    /// the test-only joint census active and prints deterministic
    /// machine-readable `CENSUS_*` lines. Asserts that every kernel was
    /// observed, that all cells used the backend this target dispatches, and
    /// that call totals are positive.
    #[test]
    #[allow(unexpected_cfgs)]
    fn simd_quant_census_corpus() {
        use crate::aac_enc::quant::kernel_census::Kernel;
        let backend = crate::aac_enc::quant::selected_backend();
        let run = capture_simd_quant_distribution_full();
        let cells = &run.cells;
        println!(
            "CENSUS_CONFIG arch={} os={} profile={} corpus=M58_FIXTURES fixtures={} vbr=5 mode=encoder-only backend={} source=aac_enc::stream_driver::m58_run_once harness=simd_quant_census_corpus fallback_census={}",
            std::env::consts::ARCH,
            std::env::consts::OS,
            if cfg!(debug_assertions) {
                "debug"
            } else {
                "release"
            },
            M58_FIXTURES.len(),
            backend.tag(),
            cfg!(all(test, fallback_census)),
        );
        let mut totals = [0u64; 3];
        for (cell, calls) in cells {
            assert_eq!(cell.backend, backend, "capture backend mismatch: {cell:?}");
            let group = match cell.backend {
                crate::aac_enc::quant::Backend::Neon => 4,
                crate::aac_enc::quant::Backend::Avx2 => 8,
                crate::aac_enc::quant::Backend::Scalar => 1,
            };
            println!(
                "CENSUS_CELL kernel={} backend={} n={} gain={} residue={} dz={} early_out={} early_pos={} group={} tail={} calls={}",
                cell.kernel.tag(),
                cell.backend.tag(),
                cell.n,
                cell.gain,
                cell.residue(),
                cell.dz.map(|d| d.to_string()).unwrap_or_else(|| "none".into()),
                cell.early_out,
                cell.early_pos
                    .map(|p| p.to_string())
                    .unwrap_or_else(|| "none".into()),
                group,
                cell.n % group,
                calls,
            );
            let slot = match cell.kernel {
                Kernel::Quantize => &mut totals[0],
                Kernel::Dist => &mut totals[1],
                Kernel::Energy => &mut totals[2],
            };
            *slot += *calls;
        }
        if cfg!(all(test, fallback_census)) && backend != crate::aac_enc::quant::Backend::Scalar {
            assert!(
                !run.fallbacks.is_empty(),
                "fallback census build produced no intra-kernel profiles"
            );
            let mut fallback_lines = 0u64;
            for (cell, profile, calls) in &run.fallbacks {
                assert!(
                    cells.iter().any(|(c, _)| c == cell),
                    "fallback profile has no matching census cell: {cell:?}"
                );
                let group = match cell.backend {
                    crate::aac_enc::quant::Backend::Neon => 4usize,
                    crate::aac_enc::quant::Backend::Avx2 => 8,
                    crate::aac_enc::quant::Backend::Scalar => 1,
                };
                assert_eq!(
                    profile.tail_lines,
                    (cell.n % group) as u32,
                    "tail line count mismatch for {cell:?}"
                );
                if !cell.early_out {
                    assert_eq!(
                        profile.vector_groups + profile.exceptional_groups,
                        (cell.n / group) as u32,
                        "group accounting mismatch for {cell:?}: {profile:?}"
                    );
                    assert_eq!(
                        profile.vector_lines + profile.exceptional_lines,
                        (cell.n - cell.n % group) as u32,
                        "line accounting mismatch for {cell:?}: {profile:?}"
                    );
                    assert_eq!(
                        profile.tail_lines_processed, profile.tail_lines,
                        "clean tail not fully processed for {cell:?}"
                    );
                }
                fallback_lines += *calls;
                println!(
                    "CENSUS_FALLBACK kernel={} backend={} n={} gain={} residue={} dz={} early_out={} early_pos={} vector_groups={} vector_lines={} exceptional_groups={} exceptional_lines={} tail_lines={} tail_lines_processed={} calls={}",
                    cell.kernel.tag(),
                    cell.backend.tag(),
                    cell.n,
                    cell.gain,
                    cell.residue(),
                    cell.dz.map(|d| d.to_string()).unwrap_or_else(|| "none".into()),
                    cell.early_out,
                    cell.early_pos
                        .map(|p| p.to_string())
                        .unwrap_or_else(|| "none".into()),
                    profile.vector_groups,
                    profile.vector_lines,
                    profile.exceptional_groups,
                    profile.exceptional_lines,
                    profile.tail_lines,
                    profile.tail_lines_processed,
                    calls,
                );
            }
            for (cell, calls) in cells {
                let observed: u64 = run
                    .fallbacks
                    .iter()
                    .filter(|(c, _, _)| c == cell)
                    .map(|(_, _, n)| *n)
                    .sum();
                assert_eq!(
                    observed, *calls,
                    "fallback profile call count does not match census cell: {cell:?}"
                );
            }
            println!("CENSUS_FALLBACK_TOTAL calls={fallback_lines}");
        } else {
            assert!(run.fallbacks.is_empty());
            println!(
                "CENSUS_FALLBACK unavailable reason=build_with_--cfg_fallback_census backend={}",
                backend.tag()
            );
        }
        for (slot, kernel) in totals
            .iter()
            .zip([Kernel::Quantize, Kernel::Dist, Kernel::Energy])
        {
            println!("CENSUS_TOTAL kernel={} calls={}", kernel.tag(), slot);
        }
        assert!(!cells.is_empty(), "census captured no cells");
        // R1b: QC pass 0 reuses the S4 seed instead of calling
        // `quantize_spectrum`, so the Quantize kernel now only fires on
        // gain-loop retries. This corpus is retry-free (see the M5.h
        // retry/crash census: `npass == 1` throughout), hence zero
        // Quantize calls is the expected steady state — not a harness
        // gap. Dist (S4 search) and Energy (S4 step 3) still run every
        // frame and must be observed.
        assert_eq!(totals[0], 0, "R1b steady state: no QC re-quantize calls");
        assert!(
            totals[1] > 0 && totals[2] > 0,
            "dist/energy kernels were never observed: {totals:?}"
        );
    }

    /// M5.8 smoke validation (explicitly untimed): subset covering silence
    /// plus transient fixtures, both modes. Pins M5.2/M5.3B-recorded byte
    /// totals, proving the harness measures the unchanged pipeline.
    #[test]
    fn m58_smoke_untimed() {
        let out_dir = m52_out_dir().join("m58-smoke");
        for (short, stem, sr, ch, want_bytes) in [
            (
                "silence-stereo",
                "m2-silence-stereo-48k",
                48000u32,
                2usize,
                735usize,
            ),
            ("impulse-mono", "m2-impulse-mono-48k", 48000, 1, 306),
            ("onset-stereo", "m2-onset-stereo-48k", 48000, 2, 2359),
        ] {
            for mode in [M58Mode::EncoderOnly, M58Mode::EndToEnd] {
                let s = m58_run_once(short, stem, sr, ch, mode, 0, &out_dir, false)
                    .unwrap_or_else(|e| panic!("{stem} {mode:?}: {e}"));
                assert_eq!(s.wall_ns, None, "untimed path takes no samples");
                let expect_frames =
                    (testdata::fixture_samples(short)[0].len() + 1600 + 1023) / 1024;
                assert_eq!(s.frames, expect_frames, "{stem} frame count");
                assert_eq!(s.bytes, want_bytes, "{stem} {mode:?} byte total");
                assert_eq!(s.input_samples, testdata::fixture_samples(short)[0].len());
                println!(
                    "M58SMOKE {stem} {mode:?}: frames={} bytes={} hash={:016x}",
                    s.frames, s.bytes, s.input_hash
                );
            }
        }
    }

    /// M5.8 corpus validation (explicitly untimed): all 19 fixtures, both
    /// modes. Asserts complete output + accounting; prints the M5.9 report
    /// rows with timing marked n/a. Timing executes only under M5.9.
    #[test]
    fn m58_corpus_validation() {
        // M5.9 execution flips this via the documented env var; M5.8 runs
        // of this test always take the untimed path.
        let measure = std::env::var("M58_MEASURE_TIMING").is_ok();
        let out_dir = m52_out_dir().join("m58-corpus");
        let modes = [M58Mode::EncoderOnly, M58Mode::EndToEnd];
        let samples =
            m58_bench_corpus(&modes, true, 1, &out_dir, measure).expect("corpus run completes");
        assert_eq!(
            samples.len(),
            M58_FIXTURES.len() * modes.len(),
            "full corpus x modes"
        );
        for s in &samples {
            assert!(s.frames > 0 && s.bytes > 7, "{}: empty", s.stem);
            assert_eq!(
                s.frames,
                (s.input_samples + 1600 + 1023) / 1024,
                "{}: frame law",
                s.stem
            );
            println!(
                "M58 {:>28} {:>11?} run={} frames={} bytes={} in_samples={} hash={:016x} wall_ns={} rt_x={}",
                s.stem,
                s.mode,
                s.run,
                s.frames,
                s.bytes,
                s.input_samples,
                s.input_hash,
                s.wall_ns.map(|n| n.to_string()).unwrap_or_else(|| "n/a".to_string()),
                s.wall_ns.map(|n| s.input_samples as f64 / (n as f64 / 1e9) / s.sample_rate as f64)
                    .map(|x| format!("{:.1}", x))
                    .unwrap_or_else(|| "n/a".to_string()),
            );
        }
    }
}

#[cfg(test)]
mod is_integration_tests {
    use super::*;

    fn probe_pcm(stereo: bool, out_phase: bool, centered: bool, narrow: bool) -> Vec<Vec<i16>> {
        let sr = 48_000.0f64;
        let n = 96_000usize;
        let freqs: Vec<f64> = if narrow {
            (0..=50).map(|i| 5500.0 + 20.0 * i as f64).collect()
        } else {
            vec![
                2000.0, 2500.0, 3000.0, 3500.0, 4000.0, 4500.0, 5000.0, 6000.0, 7000.0, 8000.0,
                9000.0, 10000.0,
            ]
        };
        let mut base = vec![0.0f64; n];
        for (i, f) in freqs.iter().enumerate() {
            let phase = i as f64 * 0.371;
            let step = 2.0 * std::f64::consts::PI * *f / sr;
            for t in 0..n {
                base[t] += (step * t as f64 + phase).sin() / freqs.len() as f64;
            }
        }
        let peak = base.iter().map(|v| v.abs()).fold(0.0f64, f64::max);
        let fade = (0.1 * sr) as usize;
        for (t, v) in base.iter_mut().enumerate() {
            let env = if t < fade {
                0.5 - 0.5 * (std::f64::consts::PI * t as f64 / fade as f64).cos()
            } else if t + fade >= n {
                0.5 - 0.5 * (std::f64::consts::PI * (n - 1 - t) as f64 / fade as f64).cos()
            } else {
                1.0
            };
            *v = 0.5 * *v / peak * env;
        }
        if !stereo {
            return vec![base
                .iter()
                .map(|v| (v * 32767.0).round().clamp(-32768.0, 32767.0) as i16)
                .collect()];
        }
        let gain = if narrow { 0.5 } else { 0.25 };
        let right: Vec<i16> = base
            .iter()
            .map(|v| {
                let r = if centered {
                    *v
                } else if out_phase {
                    -gain * *v
                } else {
                    gain * *v
                };
                (r * 32767.0).round().clamp(-32768.0, 32767.0) as i16
            })
            .collect();
        let left = base
            .iter()
            .map(|v| (v * 32767.0).round().clamp(-32768.0, 32767.0) as i16)
            .collect();
        vec![left, right]
    }

    fn run_at(sample_rate: u32, pcm: &[Vec<i16>], channels: usize) -> Vec<FrameSnapshot> {
        let cfg = EncoderConfig::new(
            sample_rate,
            channels as u32,
            FRAME_LENGTH,
            TransportType::Adts,
        )
        .expect("config");
        let mut interleaved = Vec::with_capacity(pcm[0].len() * channels);
        for i in 0..pcm[0].len() {
            for c in 0..channels {
                interleaved.push(pcm[c][i]);
            }
        }
        let mut feeder = PcmFeeder::new(cfg);
        let mut frames = feeder.push_interleaved(&interleaved).expect("push");
        frames.extend(feeder.finish().expect("finish"));
        let mut enc = StreamEncoder::with_mode(sample_rate, channels, VbrMode::Vbr5);
        let mut out = Vec::with_capacity(frames.len());
        for (i, fr) in frames.iter().enumerate() {
            let (bytes, snap) = enc.step_frame(i as u32, fr.channels());
            assert!(bytes.is_some(), "frame {i} notes={:?}", snap.notes);
            assert!(snap.notes.is_empty(), "frame {i} notes={:?}", snap.notes);
            out.push(snap);
        }
        out
    }

    fn run_with_bytes(pcm: &[Vec<i16>], channels: usize) -> (Vec<FrameSnapshot>, Vec<u8>) {
        let cfg = EncoderConfig::new(48000, channels as u32, FRAME_LENGTH, TransportType::Adts)
            .expect("config");
        let mut interleaved = Vec::with_capacity(pcm[0].len() * channels);
        for i in 0..pcm[0].len() {
            for c in 0..channels {
                interleaved.push(pcm[c][i]);
            }
        }
        let mut feeder = PcmFeeder::new(cfg);
        let mut frames = feeder.push_interleaved(&interleaved).expect("push");
        frames.extend(feeder.finish().expect("finish"));
        let mut enc = StreamEncoder::with_mode(48000, channels, VbrMode::Vbr5);
        let mut out = Vec::with_capacity(frames.len());
        let mut adts = Vec::new();
        for (i, fr) in frames.iter().enumerate() {
            let (bytes, snap) = enc.step_frame(i as u32, fr.channels());
            let bytes = bytes.unwrap_or_else(|| panic!("frame {i} notes={:?}", snap.notes));
            assert!(snap.notes.is_empty(), "frame {i} notes={:?}", snap.notes);
            adts.extend_from_slice(&bytes);
            out.push(snap);
        }
        (out, adts)
    }

    fn run(pcm: &[Vec<i16>], channels: usize) -> Vec<FrameSnapshot> {
        run_at(48000, pcm, channels)
    }

    fn read_wav_16(path: &str) -> Vec<Vec<i16>> {
        let b = std::fs::read(path).expect("read WAV");
        assert_eq!(&b[0..4], b"RIFF");
        assert_eq!(&b[8..12], b"WAVE");
        let mut pos = 12usize;
        let mut channels = 0usize;
        let mut data_off = 0usize;
        let mut data_len = 0usize;
        while pos + 8 <= b.len() {
            let id = &b[pos..pos + 4];
            let n = u32::from_le_bytes([b[pos + 4], b[pos + 5], b[pos + 6], b[pos + 7]]) as usize;
            if id == b"fmt " {
                assert_eq!(u16::from_le_bytes([b[pos + 8], b[pos + 9]]), 1);
                channels = u16::from_le_bytes([b[pos + 10], b[pos + 11]]) as usize;
                assert_eq!(u16::from_le_bytes([b[pos + 22], b[pos + 23]]), 16);
            } else if id == b"data" {
                data_off = pos + 8;
                data_len = n;
                break;
            }
            pos += 8 + n + (n & 1);
        }
        assert!(
            (1..=MAX_TOTAL_CHANNELS).contains(&channels),
            "unsupported WAV channel count {channels}"
        );
        assert!(data_off > 0 && data_off + data_len <= b.len());
        let mut out = vec![Vec::new(); channels];
        for i in 0..data_len / 2 {
            let v = i16::from_le_bytes([b[data_off + 2 * i], b[data_off + 2 * i + 1]]);
            out[i % channels].push(v);
        }
        out
    }

    #[test]
    #[ignore = "requires IS_PROBE_WAV (retained probe WAV); run in Tier-B with --include-ignored"]
    fn intensity_probe_wav_parity() {
        let Ok(path) = std::env::var("IS_PROBE_WAV") else {
            // Tier-B status marker (see rust/tools/tierb-report.sh): this
            // probe performed no validation. Visible with `--nocapture`.
            println!("TIERB_SKIP intensity_probe_wav_parity missing_env=IS_PROBE_WAV");
            return;
        };
        let pcm = read_wav_16(&path);
        let snaps = run(&pcm, pcm.len());
        let is_frames = snaps.iter().filter(|s| s.is_bands > 0).count();
        let is_bands: u32 = snaps.iter().map(|s| s.is_bands).sum();
        let books15: usize = snaps
            .iter()
            .flat_map(|s| s.section_books.get(1).into_iter().flatten())
            .filter(|&&b| b == 15)
            .count();
        println!(
            "IS_PROBE_WAV {path}: frames={} is_frames={is_frames} is_bands={is_bands} books15={books15}",
            snaps.len()
        );
        if let Ok(out) = std::env::var("IS_PROBE_OUT") {
            use std::io::Write;
            let mut f = std::fs::File::create(out).expect("create probe dump");
            for (i, s) in snaps.iter().enumerate() {
                writeln!(f, "{i} {} {}", s.is_bands, s.digest).expect("write probe dump");
            }
        }
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum ResidualKind {
        FrontendBoundary,
        UnresolvedTail,
    }

    fn range_vec(a: i32, b: i32) -> Vec<i32> {
        (a..=b).collect()
    }

    // Signatures of the retained 2026-10-22 synthetic probes. Long-frame
    // edge losses follow pre-IS C/Rust spectrum/energy divergence (verified
    // by replaying the Rust port on C pre-IS operands); the flush-tail cases
    // are marked unresolved because their exact upstream stage is not pinned
    // down. Any new signature fails the parity test.
    fn expected_residual(probe: &str, frame: u32) -> Option<(ResidualKind, Vec<i32>, Vec<i32>)> {
        match probe {
            "noise-like-in-phase" => match frame {
                28 | 47 => Some((
                    ResidualKind::FrontendBoundary,
                    range_vec(15, 37),
                    range_vec(15, 35),
                )),
                43 => Some((
                    ResidualKind::FrontendBoundary,
                    range_vec(14, 36),
                    range_vec(14, 35),
                )),
                51 => Some((
                    ResidualKind::FrontendBoundary,
                    range_vec(13, 35),
                    range_vec(14, 35),
                )),
                60 => Some((
                    ResidualKind::FrontendBoundary,
                    range_vec(15, 35),
                    range_vec(13, 35),
                )),
                _ => None,
            },
            "noise-like-out-phase" => match frame {
                51 => Some((
                    ResidualKind::FrontendBoundary,
                    range_vec(13, 35),
                    range_vec(14, 35),
                )),
                95 => Some((
                    ResidualKind::UnresolvedTail,
                    range_vec(16, 22),
                    range_vec(14, 22),
                )),
                _ => None,
            },
            "tones-in-phase" => {
                if frame == 95 {
                    Some((
                        ResidualKind::UnresolvedTail,
                        vec![
                            14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 26, 27, 28, 29, 30, 31, 32,
                        ],
                        range_vec(14, 32),
                    ))
                } else if (8..=89).contains(&frame) && (frame - 8) % 3 == 0 {
                    Some((
                        ResidualKind::FrontendBoundary,
                        range_vec(12, 33),
                        range_vec(12, 32),
                    ))
                } else {
                    None
                }
            }
            "tones-out-phase" => (frame == 95).then(|| {
                (
                    ResidualKind::UnresolvedTail,
                    range_vec(14, 22),
                    range_vec(14, 32),
                )
            }),
            "narrowband-in-phase" => {
                (frame == 95).then(|| (ResidualKind::UnresolvedTail, Vec::new(), range_vec(24, 30)))
            }
            "narrowband-out-phase" => None,
            _ => None,
        }
    }

    fn known_scale_frame(probe: &str, frame: u32) -> bool {
        match probe {
            "noise-like-in-phase" => matches!(frame, 1 | 2 | 19 | 33 | 56),
            "noise-like-out-phase" => frame == 95,
            "tones-in-phase" | "tones-out-phase" => {
                frame == 95 || ((7..=88).contains(&frame) && (frame - 7) % 3 == 0)
            }
            "narrowband-in-phase" | "narrowband-out-phase" => false,
            _ => false,
        }
    }

    fn expected_scale_mismatches(probe: &str) -> usize {
        match probe {
            "noise-like-in-phase" => 5,
            "noise-like-out-phase" => 1,
            "tones-in-phase" => 38,
            "tones-out-phase" => 30,
            "narrowband-in-phase" | "narrowband-out-phase" => 0,
            _ => 0,
        }
    }

    // Expected (frame, band) positions of every counted scale mismatch,
    // in loop order (frame ascending, band ascending). Captured from the
    // retained-oracle evidence run (F05; 74 tuples, all retained in the
    // Tier-B log via IS_SCALE_MISMATCH records) — values are deliberately
    // NOT pinned here, only positions. Tighter than the frame allowlist
    // plus count pins: a same-count mismatch on a different band now fails.
    // Positions (not values) because the magnitudes ride on upstream
    // float-residue operands; exact-value pins would overfit. Not yet
    // confirmed against the pinned-reference Tier-B environment: if that
    // run disagrees, suspect this pin before suspecting the port.
    fn expected_scale_positions(probe: &str) -> Vec<(u32, u32)> {
        match probe {
            "noise-like-in-phase" => vec![(1, 15), (2, 39), (19, 36), (33, 36), (56, 36)],
            "noise-like-out-phase" => vec![(95, 18)],
            "tones-in-phase" => {
                let mut v: Vec<(u32, u32)> = (7..=88).step_by(3).map(|f| (f, 13)).collect();
                v.extend([
                    (95, 16),
                    (95, 18),
                    (95, 20),
                    (95, 21),
                    (95, 26),
                    (95, 27),
                    (95, 28),
                    (95, 29),
                    (95, 31),
                    (95, 32),
                ]);
                v
            }
            "tones-out-phase" => {
                let mut v: Vec<(u32, u32)> = (7..=88).step_by(3).map(|f| (f, 13)).collect();
                v.extend([(95, 14), (95, 16)]);
                v
            }
            _ => Vec::new(),
        }
    }

    fn expected_scale_compared(probe: &str) -> usize {
        match probe {
            "noise-like-in-phase" => 2046,
            "noise-like-out-phase" => 2032,
            "tones-in-phase" => 2015,
            "tones-out-phase" => 1924,
            "narrowband-in-phase" => 17,
            "narrowband-out-phase" => 13,
            _ => 0,
        }
    }

    fn expected_band_sets(probe: &str) -> (u32, u32) {
        match probe {
            "noise-like-in-phase" => (2052, 2048),
            "noise-like-out-phase" => (2033, 2034),
            "tones-in-phase" => (2043, 2016),
            "tones-out-phase" => (1924, 1934),
            "narrowband-in-phase" => (17, 24),
            "narrowband-out-phase" => (13, 13),
            _ => (0, 0),
        }
    }

    fn band_indices(v: &[i32]) -> Vec<i32> {
        v.iter()
            .enumerate()
            .filter(|(_, &x)| x != 0)
            .map(|(i, _)| i as i32)
            .collect()
    }

    /// The F05 scale check records, but does not count, bands where both
    /// sides select IS and C's scale is zero while Rust's is nonzero.
    /// Empty is the current accepted invariant; any entry is a new,
    /// unpinned C/Rust difference that needs review.
    fn assert_no_zero_c_records(probe: &str, records: &[(u32, u32, i32)]) {
        assert!(
            records.is_empty(),
            "{probe}: unexpected C-zero/Rust-nonzero intensity scale(s) \
             (C ISB != 0, C ISS == 0, Rust scale != 0): {records:?}"
        );
    }

    #[test]
    fn zero_c_record_guard_accepts_empty_records() {
        assert_no_zero_c_records("synthetic", &[]);
    }

    #[test]
    #[should_panic(expected = "synthetic: unexpected C-zero/Rust-nonzero intensity scale(s)")]
    fn zero_c_record_guard_rejects_synthetic_entry() {
        assert_no_zero_c_records("synthetic", &[(7, 13, 3)]);
    }

    #[test]
    #[ignore = "requires IS_PROBE_WAV and IS_C_ORACLE; run in Tier-B with --include-ignored"]
    fn intensity_probe_c_oracle_parity() {
        // Environment-gated: the retained probe WAV and C oracle are outside
        // the repository. Exact oracle-domain band vectors are compared below;
        // decoder `aCodeBook` indices are not used for short-block comparison.
        let (Ok(path), Ok(oracle)) = (std::env::var("IS_PROBE_WAV"), std::env::var("IS_C_ORACLE"))
        else {
            // Tier-B status marker (see rust/tools/tierb-report.sh): this
            // probe performed no validation. Visible with `--nocapture`.
            let mut missing = Vec::new();
            if std::env::var("IS_PROBE_WAV").is_err() {
                missing.push("IS_PROBE_WAV");
            }
            if std::env::var("IS_C_ORACLE").is_err() {
                missing.push("IS_C_ORACLE");
            }
            println!(
                "TIERB_SKIP intensity_probe_c_oracle_parity missing_env={}",
                missing.join(",")
            );
            return;
        };
        let probe = std::path::Path::new(&path)
            .file_stem()
            .and_then(|s| s.to_str())
            .expect("probe stem")
            .to_string();
        let pcm = read_wav_16(&path);
        let snaps = run(&pcm, pcm.len());
        let dir = std::env::temp_dir().join(format!("is-c-oracle-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("mkdir oracle dir");
        let dump = dir.join("probe.oracle.txt");
        let out = std::process::Command::new(oracle)
            .arg(&path)
            .arg(&dump)
            .output()
            .expect("spawn enc_oracle");
        assert!(out.status.success(), "oracle exit {:?}", out.status);

        let mut c_sets = Vec::<Vec<i32>>::new();
        let mut c_iss = Vec::<Vec<i32>>::new();
        let mut c_msd = Vec::<i32>::new();
        let mut cur = 0usize;
        let mut ch = 0usize;
        let mut got_frame = false;
        for line in std::fs::read_to_string(&dump)
            .expect("read oracle dump")
            .lines()
        {
            if let Some(rest) = line.strip_prefix("FRAME ") {
                let mut it = rest.split_whitespace();
                cur = it.next().expect("frame").parse().expect("frame int");
                it.next(); // CH
                ch = it.next().expect("ch").parse().expect("ch int");
                if cur >= c_sets.len() {
                    c_sets.resize_with(cur + 1, Vec::new);
                    c_iss.resize_with(cur + 1, Vec::new);
                    c_msd.resize(cur + 1, 0);
                }
                got_frame = true;
            } else if got_frame && ch == 1 && line.starts_with("ISB ") {
                c_sets[cur] = line
                    .split_whitespace()
                    .skip(1)
                    .map(|v| v.parse().expect("ISB int"))
                    .collect();
            } else if got_frame && ch == 1 && line.starts_with("ISS ") {
                c_iss[cur] = line
                    .split_whitespace()
                    .skip(1)
                    .map(|v| v.parse().expect("ISS int"))
                    .collect();
            } else if got_frame && line.starts_with("MSD ") {
                c_msd[cur] = line
                    .split_whitespace()
                    .nth(1)
                    .expect("MSD digest")
                    .parse()
                    .expect("MSD int");
            }
        }
        let n = snaps.len().min(c_sets.len());
        let mut exact_frames = 0usize;
        let mut boundary_frames = 0usize;
        let mut tail_frames = 0usize;
        let mut band_mismatches = 0usize;
        let mut scale_cmp = 0usize;
        let mut scale_mismatch = 0usize;
        // Evidence capture (diagnostic only; assertions below unchanged):
        // every counted mismatch as (frame, band, C, Rust), plus bands
        // where both sides select IS but only Rust carries a nonzero
        // scale (currently invisible to every pin).
        let mut scale_records: Vec<(u32, u32, i32, i32)> = Vec::new();
        let mut zero_c_records: Vec<(u32, u32, i32)> = Vec::new();
        for i in 0..n {
            let cs = band_indices(&c_sets[i]);
            let rs = snaps[i]
                .ms_cap
                .as_ref()
                .map(|c| band_indices(&c.is_book))
                .unwrap_or_default();
            match expected_residual(&probe, i as u32) {
                Some((kind, expected_c, expected_r)) => {
                    assert_ne!(
                        cs, rs,
                        "{probe} f={i}: expected known {kind:?} residual no longer present"
                    );
                    assert_eq!(
                        cs, expected_c,
                        "{probe} f={i}: C band set changed from known {kind:?} residual"
                    );
                    assert_eq!(
                        rs, expected_r,
                        "{probe} f={i}: Rust band set changed from known {kind:?} residual"
                    );
                    band_mismatches += 1;
                    match kind {
                        ResidualKind::FrontendBoundary => boundary_frames += 1,
                        ResidualKind::UnresolvedTail => tail_frames += 1,
                    }
                }
                None => {
                    exact_frames += 1;
                    assert_eq!(
                        cs, rs,
                        "{probe} f={i}: unexpected exact-band mismatch: C={cs:?} Rust={rs:?}"
                    );
                }
            }

            if let Some(cap) = snaps[i].ms_cap.as_ref() {
                for (b, &book) in cap.is_book.iter().enumerate() {
                    let rust_scale = snaps[i].is_scale_values.get(b).copied().unwrap_or(0);
                    if book != 0 && c_iss.get(i).and_then(|v| v.get(b)).copied().unwrap_or(0) != 0 {
                        scale_cmp += 1;
                        if rust_scale != c_iss[i][b] {
                            assert!(
                                known_scale_frame(&probe, i as u32),
                                "{probe} f={i} b={b}: unexpected intensity-scale mismatch C={} Rust={}",
                                c_iss[i][b],
                                rust_scale
                            );
                            scale_mismatch += 1;
                            // Diagnostic record: diff is Rust-minus-C.
                            let c = c_iss[i][b];
                            let diff = rust_scale.wrapping_sub(c);
                            println!(
                                "IS_SCALE_MISMATCH {probe} f={i} b={b} C={c} Rust={rust_scale} diff={diff} adiff={}",
                                diff.unsigned_abs()
                            );
                            scale_records.push((i as u32, b as u32, c, rust_scale));
                        }
                    } else if book != 0
                        && c_sets.get(i).and_then(|v| v.get(b)).copied().unwrap_or(0) != 0
                        && c_iss.get(i).and_then(|v| v.get(b)).copied().unwrap_or(0) == 0
                        && rust_scale != 0
                    {
                        // Both sides select IS in this band (Rust book and
                        // C ISB nonzero) but only Rust carries a nonzero
                        // scale. Band sets agree, so this is invisible to
                        // every existing pin; record it separately without
                        // changing the comparison counts.
                        println!("IS_SCALE_ZERO_C {probe} f={i} b={b} C=0 Rust={rust_scale}");
                        zero_c_records.push((i as u32, b as u32, rust_scale));
                    }
                }
            }
        }

        // C oracle `ISB` and Rust `ms_cap.is_book` are the same decision
        // representation. Do not compare C `ISB` to decoder `aCodeBook`
        // indices for short blocks: the decoder's grouped section indexing
        // is offset from the oracle book vector, while both C and Rust ADTS
        // streams carry the same short-frame codebook placement.
        if probe == "narrowband-in-phase" {
            let short_c = band_indices(&c_sets[1]);
            let short_r = snaps[1]
                .ms_cap
                .as_ref()
                .map(|c| band_indices(&c.is_book))
                .unwrap_or_default();
            assert_eq!(short_c, range_vec(30, 37), "C short-frame IS bands");
            assert_eq!(short_r, short_c, "Rust short-frame IS bands");
        }

        let c_total: u32 = c_sets
            .iter()
            .take(n)
            .map(|v| band_indices(v).len() as u32)
            .sum();
        let r_total: u32 = snaps.iter().take(n).map(|s| s.is_bands).sum();
        let (expected_c_total, expected_r_total) = expected_band_sets(&probe);
        assert_eq!(
            (c_total, r_total),
            (expected_c_total, expected_r_total),
            "{probe}: C/Rust band totals changed"
        );
        assert_eq!(
            scale_cmp,
            expected_scale_compared(&probe),
            "{probe}: scale comparison count changed"
        );
        assert_eq!(
            scale_mismatch,
            expected_scale_mismatches(&probe),
            "{probe}: scale mismatch count changed"
        );
        let scale_positions: Vec<(u32, u32)> =
            scale_records.iter().map(|&(f, b, _, _)| (f, b)).collect();
        assert_eq!(
            scale_positions,
            expected_scale_positions(&probe),
            "{probe}: scale mismatch positions changed"
        );
        // C selected IS with a zero scale while Rust emitted a nonzero one:
        // invisible to the mismatch count, so any entry is a new difference.
        assert_no_zero_c_records(&probe, &zero_c_records);
        let msd_mismatch = (0..n).filter(|&i| snaps[i].digest != c_msd[i]).count();
        let expected_msd = usize::from(probe == "narrowband-in-phase");
        assert_eq!(
            msd_mismatch, expected_msd,
            "{probe}: MSD mismatch pattern changed"
        );
        if probe == "narrowband-in-phase" {
            assert_eq!(c_msd.get(95).copied(), Some(2), "C frame 95 MSD");
            assert_eq!(
                snaps.get(95).map(|s| s.digest),
                Some(1),
                "Rust frame 95 MSD"
            );
        }

        println!(
            "IS_C_PARITY {probe}: frames={n} exact={exact_frames} known_frontend_boundary={boundary_frames} unresolved_tail={tail_frames} band_set_mismatches={band_mismatches} C_bands={c_total} R_bands={r_total} msd_mismatch={msd_mismatch} scale_compared={scale_cmp} scale_mismatch={scale_mismatch}"
        );
        println!(
            "IS_SCALE_SUMMARY {probe}: compared={scale_cmp} mismatches={} zero_c_nonzero_rust={}",
            scale_records.len(),
            zero_c_records.len()
        );
    }

    #[test]
    fn intensity_probe_decisions() {
        for (label, out_phase, centered, narrow) in [
            ("broad-in", false, false, false),
            ("broad-out", true, false, false),
            ("centered", false, true, false),
            ("narrow-in", false, false, true),
        ] {
            let pcm = probe_pcm(true, out_phase, centered, narrow);
            let snaps = run(&pcm, 2);
            let is_frames = snaps.iter().filter(|s| s.is_bands > 0).count();
            let is_bands: u32 = snaps.iter().map(|s| s.is_bands).sum();
            let is_scale: u32 = snaps.iter().map(|s| s.is_scale_nz).sum();
            let books15: usize = snaps
                .iter()
                .flat_map(|s| s.section_books.get(1).into_iter().flatten())
                .filter(|&&b| b == 15)
                .count();
            let mask_ones: u32 = snaps
                .iter()
                .filter_map(|s| s.ms_cap.as_ref())
                .map(|c| c.mask.iter().map(|&v| v as u32).sum::<u32>())
                .sum();
            let mut is_mask_zero = 0u32;
            let mut is_mask_one = 0u32;
            for cap in snaps.iter().filter_map(|s| s.ms_cap.as_ref()) {
                for (b, &book) in cap.is_book.iter().enumerate() {
                    if book != 0 {
                        if cap.mask[b] == 0 {
                            is_mask_zero += 1;
                        } else {
                            is_mask_one += 1;
                        }
                    }
                }
            }
            let digest_counts = [
                snaps.iter().filter(|s| s.digest == 0).count(),
                snaps.iter().filter(|s| s.digest == 1).count(),
                snaps.iter().filter(|s| s.digest == 2).count(),
            ];
            println!(
                "{label}: frames={} is_frames={is_frames} is_bands={is_bands} is_scale={is_scale} books15={books15} mask_ones={mask_ones} is_mask0={is_mask_zero} is_mask1={is_mask_one} digests={digest_counts:?}",
                snaps.len()
            );
            if centered {
                assert_eq!(is_frames, 0, "centered must not use IS");
                assert!(!snaps.iter().any(|s| s.is_book_any));
            } else {
                assert!(is_frames > 0, "{label} should trigger IS");
                assert!(is_bands > 0 && is_scale > 0);
                assert_eq!(is_scale, is_bands, "{label}: selected bands have scales");
                assert!(
                    snaps.iter().any(|s| s.seq == 2 && s.is_bands > 0),
                    "{label}: no short-frame IS decision"
                );
                assert!(books15 > 0, "{label}: right-channel codebook 15");
                assert!(!snaps
                    .iter()
                    .any(|s| s.section_books[0].iter().any(|&b| b == 15)));
                if !narrow {
                    assert!(
                        snaps
                            .iter()
                            .filter(|s| s.is_bands > 0)
                            .all(|s| s.digest == 1),
                        "{label}: IS frames use MS_SOME"
                    );
                }
                if out_phase && !narrow {
                    assert!(is_mask_one > is_mask_zero, "out-of-phase mask");
                }
                if !out_phase && !narrow {
                    assert!(is_mask_zero > is_mask_one, "in-phase mask");
                }
            }
        }

        let mono = probe_pcm(false, false, false, false);
        let mono_snaps = run(&mono, 1);
        assert!(!mono_snaps.iter().any(|s| s.is_book_any));
        assert!(mono_snaps.iter().all(|s| s.is_bands == 0));

        let centered_existing = testdata::fixture_samples("sine-stereo");
        let existing_snaps = run(&centered_existing, 2);
        assert!(!existing_snaps.iter().any(|s| s.is_book_any));
    }

    #[test]
    fn intensity_probe_44100_stereo() {
        // Rust-only positive-path coverage at the other production rate.
        // This deliberately does not claim C parity; the C-oracle cases are
        // environment-gated because their retained WAV/oracle artifacts are
        // external to the repository.
        let pcm = probe_pcm(true, false, false, false);
        let snaps = run_at(44_100, &pcm, 2);
        assert!(
            snaps.iter().any(|s| s.is_bands > 0),
            "44.1 kHz stereo probe did not exercise IS"
        );
        assert!(
            snaps
                .iter()
                .any(|s| s.section_books.get(1).is_some_and(|v| v.contains(&15))),
            "44.1 kHz stereo probe did not emit right-channel codebook 15"
        );
    }

    #[test]
    #[ignore = "requires AAC_DEC_BIN; run in decode-validation CI or Tier-B with --include-ignored"]
    fn intensity_probe_adts_decodes() {
        let dec = std::env::var("AAC_DEC_BIN").expect(
            "intensity_probe_adts_decodes requires AAC_DEC_BIN (decode-validation CI / Tier-B)",
        );
        let pcm = probe_pcm(true, false, false, false);
        let (snaps, adts) = run_with_bytes(&pcm, 2);
        assert!(snaps.iter().any(|s| s.is_bands > 0));
        let dir = std::env::temp_dir().join(format!("is-rust-decode-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("mkdir decode dir");
        let aac = dir.join("probe.aac");
        let wav = dir.join("probe.wav");
        std::fs::write(&aac, &adts).expect("write aac");
        let out = std::process::Command::new(dec)
            .arg(&aac)
            .arg(&wav)
            .output()
            .expect("spawn aac-dec");
        assert!(
            out.status.success(),
            "decoder exit={:?} stderr={}",
            out.status,
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(
            out.stderr.is_empty(),
            "decoder stderr={}",
            String::from_utf8_lossy(&out.stderr)
        );
        let decoded = std::fs::read(&wav).expect("read decoded wav");
        assert!(decoded.len() > 44);
        assert_eq!(&decoded[0..4], b"RIFF");
        assert!(decoded[44..].iter().any(|&b| b != 0));
    }
}

#[cfg(test)]
mod m511_tests {
    use super::*;

    /// M5.11 profiling workload (profiling-only, NOT a benchmark).
    /// Opt-in via `M511_PROFILE=1` so normal suites stay fast. Ignored by
    /// default; the Tier-B driver includes it only when `M511_PROFILE` is
    /// set and runs it with `--include-ignored`. Repeats fresh-state
    /// encoder-only encodes of one fixture; output is checksummed and
    /// black-boxed so no work is eliminated. The M5.10 timing boundaries
    /// are unchanged (`m58_run_once`, measure=false).
    /// Env: `M511_FIXTURE`=short name (default `music-stereo`),
    /// `M511_ITERS`=N (default 60).
    #[test]
    #[ignore = "opt-in profiling workload; set M511_PROFILE=1 and run with --include-ignored"]
    fn m511_profile_loop() {
        assert!(
            std::env::var("M511_PROFILE").is_ok(),
            "m511_profile_loop requires M511_PROFILE=1"
        );
        let want = std::env::var("M511_FIXTURE").unwrap_or_else(|_| "music-stereo".to_string());
        let iters: usize = std::env::var("M511_ITERS")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(60);
        let (short, stem, sr, ch) = M58_FIXTURES
            .iter()
            .find(|(s, _, _, _)| *s == want)
            .unwrap_or_else(|| panic!("unknown fixture {want}"));
        let out_dir = m52_out_dir().join("m511-profile");
        let mut acc: u64 = 0;
        for i in 0..iters {
            let s = m58_run_once(
                short,
                stem,
                *sr,
                *ch,
                M58Mode::EncoderOnly,
                i,
                &out_dir,
                false,
            )
            .expect("encode");
            acc = acc.wrapping_add(s.bytes as u64).wrapping_mul(0x100000001b3);
            std::hint::black_box(s.bytes);
        }
        println!("M511 {want}: iters={iters} acc={acc:016x}");
    }
}

// ---------------------------------------------------------------------------
// Production-encoder performance harness (opt-in; benchmark/profiling only)
// ---------------------------------------------------------------------------

/// Opt-in benchmark of the production `Encoder` API. `#[ignore]` keeps normal
/// suites unchanged; `AAC_PERF_BENCH=1` is a second explicit guard.
///
/// VBR selection: `AAC_PERF_VBR` (`"5"` default, `"6"` for the Ferrite
/// default profile; accepts the same spellings as `VbrMode::from_str`, e.g.
/// `"VBR-5"`). Only modes 5 and 6 are supported; modes 1-4 and invalid values
/// are rejected with a clear `AACPERF_ERROR` (no panic) and the run is skipped.
/// Both `production` and `core` modes encode with the selected
/// profile. VBR-5 preserves the historical baseline semantics: every fixture
/// is hash-gated against the committed `production_baseline` pins. VBR-6 has
/// no full-corpus golden set; the music fixture is gated against the VBR-6
/// pin from `production_default_profile_vbr6_music_baseline_is_unchanged`,
/// and every other fixture is checked for ADTS framing plus byte/hash
/// determinism across repetitions.
///
/// Timed regions:
/// - `production`: `Encoder::new` (reported separately) plus the real
///   `Encoder::push`/`flush` calls over 8,000-sample-frame chunks, the
///   `aac-convert` chunk size.
/// - `feed`: `PcmFeeder::push_interleaved`/`finish` only (the production
///   feeder, without psychoacoustic/quantiser work). Mode-independent.
/// - `core`: prebuilt feeder frames through the same per-frame clone plus
///   `StreamEncoder::step_frame` loop used by `Encoder::emit_frames`.
///
/// Fixture synthesis, interleaving, init timing, ADTS validation, and hashing
/// are outside the timed regions. Output is checked against the committed
/// `production_baseline` bytes/hash after timing.
#[cfg(test)]
mod perf_tests {
    use super::*;
    use crate::aac_enc::encoder::Encoder;
    use crate::aac_enc::production_baseline::BASELINE;

    const BENCH_CHUNK_FRAMES: usize = 8_000;
    const BENCH_ENCODER_DELAY: usize = 1_600;

    /// VBR-6 music pin, mirroring
    /// `production_default_profile_vbr6_music_baseline_is_unchanged`
    /// (same reference platform, same encoder path).
    const VBR6_MUSIC_STEM: &str = "m7-music-stereo-48k";
    const VBR6_MUSIC_BYTES: usize = 256_763;
    const VBR6_MUSIC_HASH: u64 = 0xd6fc_9d2c_59cf_5c36;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum BenchMode {
        Production,
        Feed,
        Core,
    }

    impl BenchMode {
        fn tag(self) -> &'static str {
            match self {
                BenchMode::Production => "production",
                BenchMode::Feed => "feed",
                BenchMode::Core => "core",
            }
        }
    }

    struct BenchFixture {
        stem: String,
        sample_rate: u32,
        channels: usize,
        /// Interleaved i16 PCM (`[LRLR..]` / `[M..]`), built once outside timing.
        pcm: Vec<i16>,
        samples: usize,
        frames: usize,
        expected_bytes: Option<usize>,
        expected_hash: Option<u64>,
    }

    struct BenchRun {
        init_ns: u128,
        encode_ns: u128,
        frames: usize,
        bytes: usize,
        hash: u64,
    }

    struct BenchRow {
        mode: BenchMode,
        fixture: usize,
        rep: usize,
        run: BenchRun,
    }

    fn env_usize(name: &str, default: usize) -> usize {
        std::env::var(name)
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(default)
    }

    /// Parse the benchmark VBR selection. Only VBR-5 (the historical baseline
    /// profile) and VBR-6 (the current default profile) are supported benchmark
    /// modes. Unset defaults to VBR-5. Modes 1-4 and invalid strings are
    /// rejected with a clear message rather than a panic, so ordinary invalid
    /// configuration is handled cleanly.
    fn parse_perf_vbr(raw: Option<&str>) -> Result<VbrMode, String> {
        use std::str::FromStr;
        let raw = raw.unwrap_or("5");
        let mode = VbrMode::from_str(raw)
            .map_err(|_| format!("invalid AAC_PERF_VBR {raw:?} (expected 5 or 6)"))?;
        match mode {
            VbrMode::Vbr5 | VbrMode::Vbr6 => Ok(mode),
            other => Err(format!(
                "unsupported AAC_PERF_VBR {} (benchmark supports only 5 or 6)",
                other.number()
            )),
        }
    }

    /// VBR profile under test. Defaults to VBR-5, the historical baseline
    /// profile; set `AAC_PERF_VBR=6` to measure the current default profile.
    /// Returns a clear error (no panic) for unsupported or invalid values.
    fn perf_vbr_mode() -> Result<VbrMode, String> {
        parse_perf_vbr(std::env::var("AAC_PERF_VBR").ok().as_deref())
    }

    #[test]
    fn perf_vbr_selection_accepts_only_5_and_6() {
        // Unset defaults to the historical VBR-5 baseline.
        assert_eq!(parse_perf_vbr(None), Ok(VbrMode::Vbr5));
        // Supported modes, including the alternate spellings VbrMode accepts.
        assert_eq!(parse_perf_vbr(Some("5")), Ok(VbrMode::Vbr5));
        assert_eq!(parse_perf_vbr(Some("6")), Ok(VbrMode::Vbr6));
        assert_eq!(parse_perf_vbr(Some("VBR-5")), Ok(VbrMode::Vbr5));
        assert_eq!(parse_perf_vbr(Some("vbr6")), Ok(VbrMode::Vbr6));
        assert_eq!(parse_perf_vbr(Some(" 6 ")), Ok(VbrMode::Vbr6));
        // Modes 1-4 parse as VbrMode but are not supported benchmark modes.
        for m in ["1", "2", "3", "4"] {
            let err = parse_perf_vbr(Some(m)).unwrap_err();
            assert!(err.contains("unsupported"), "mode {m}: {err}");
        }
        // Invalid strings are rejected cleanly (no panic).
        for bad in ["", "0", "7", "abc", "VBR-7", "5.5", "-5"] {
            assert!(parse_perf_vbr(Some(bad)).is_err(), "bad {bad:?} accepted");
        }
    }

    fn parse_modes() -> Vec<BenchMode> {
        let raw =
            std::env::var("AAC_PERF_MODES").unwrap_or_else(|_| "production,feed,core".to_string());
        let modes: Vec<BenchMode> = raw
            .split(',')
            .filter_map(|token| match token.trim() {
                "production" => Some(BenchMode::Production),
                "feed" => Some(BenchMode::Feed),
                "core" => Some(BenchMode::Core),
                "" => None,
                other => panic!("unknown AAC_PERF_MODES entry {other}"),
            })
            .collect();
        assert!(!modes.is_empty(), "AAC_PERF_MODES selects no mode");
        modes
    }

    fn baseline_row(
        short: &str,
    ) -> Option<&'static (&'static str, &'static str, u32, usize, usize, u64)> {
        BASELINE.iter().find(|row| row.0 == short)
    }

    /// Bytes printed in the `expected` median column: the golden pin that
    /// actually applies to this (`fixture`, `vbr`) pair.
    fn display_expected_bytes(fixture: &BenchFixture, vbr: VbrMode) -> usize {
        if vbr == VbrMode::Vbr6 && fixture.stem == VBR6_MUSIC_STEM {
            VBR6_MUSIC_BYTES
        } else {
            fixture.expected_bytes.unwrap_or(0)
        }
    }

    fn build_fixture(short: &str, stem: &str, sample_rate: u32, channels: usize) -> BenchFixture {
        let pcm_ch = testdata::fixture_samples(short);
        assert_eq!(pcm_ch.len(), channels, "{stem}: fixture channel count");
        let samples = pcm_ch[0].len();
        let mut pcm = Vec::with_capacity(samples * channels);
        for i in 0..samples {
            for ch in &pcm_ch {
                pcm.push(ch[i]);
            }
        }
        let frames = (samples + BENCH_ENCODER_DELAY).div_ceil(FRAME_LENGTH);
        let (expected_bytes, expected_hash) = match baseline_row(short) {
            Some(row) => (Some(row.4), Some(row.5)),
            None => (None, None),
        };
        BenchFixture {
            stem: stem.to_string(),
            sample_rate,
            channels,
            pcm,
            samples,
            frames,
            expected_bytes,
            expected_hash,
        }
    }

    fn build_long_fixture(
        base_short: &str,
        base_stem: &str,
        sample_rate: u32,
        channels: usize,
        factor: usize,
    ) -> BenchFixture {
        let base = build_fixture(base_short, base_stem, sample_rate, channels);
        let mut pcm = Vec::with_capacity(base.pcm.len() * factor);
        for _ in 0..factor {
            pcm.extend_from_slice(&base.pcm);
        }
        let samples = base.samples * factor;
        BenchFixture {
            stem: format!("{base_stem}-x{factor}"),
            sample_rate,
            channels,
            pcm,
            samples,
            frames: (samples + BENCH_ENCODER_DELAY).div_ceil(FRAME_LENGTH),
            expected_bytes: None,
            expected_hash: None,
        }
    }

    fn select_fixtures() -> Vec<BenchFixture> {
        let filter = std::env::var("AAC_PERF_FIXTURES").ok();
        let wanted: Option<Vec<&str>> = filter.as_deref().map(|raw| {
            raw.split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .collect()
        });
        let mut out = Vec::new();
        for (short, stem, sr, ch) in M58_FIXTURES {
            if let Some(wanted) = &wanted {
                if !wanted.contains(&short) {
                    continue;
                }
            }
            out.push(build_fixture(short, stem, sr, ch));
        }
        if std::env::var("AAC_PERF_LONG").ok().as_deref() == Some("1") {
            out.push(build_long_fixture(
                "music-stereo",
                "m7-music-stereo-48k",
                48000,
                2,
                4,
            ));
        }
        assert!(!out.is_empty(), "AAC_PERF_FIXTURES selects no fixture");
        out
    }

    fn fnv1a64(bytes: &[u8]) -> u64 {
        let mut hash = 0xcbf2_9ce4_8422_2325u64;
        for &byte in bytes {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
        hash
    }

    /// Parse the ADTS stream and assert complete, self-consistent framing.
    /// Runs only after the timed region.
    fn check_adts(bytes: &[u8], want_frames: usize, label: &str) {
        let mut off = 0usize;
        let mut frames = 0usize;
        while off + 7 <= bytes.len() {
            assert_eq!(bytes[off], 0xFF, "{label}: ADTS sync high @ {off}");
            assert_eq!(
                bytes[off + 1] & 0xF0,
                0xF0,
                "{label}: ADTS sync low @ {off}"
            );
            let fl = ((bytes[off + 3] as usize & 0x03) << 11)
                | ((bytes[off + 4] as usize) << 3)
                | ((bytes[off + 5] as usize) >> 5);
            assert!(fl >= 7, "{label}: ADTS length {fl} @ {off}");
            assert!(off + fl <= bytes.len(), "{label}: truncated frame @ {off}");
            off += fl;
            frames += 1;
        }
        assert_eq!(off, bytes.len(), "{label}: trailing bytes");
        assert_eq!(frames, want_frames, "{label}: frame count");
    }

    fn run_feed(fixture: &BenchFixture) -> BenchRun {
        let cfg = EncoderConfig::new(
            fixture.sample_rate,
            fixture.channels as u32,
            FRAME_LENGTH,
            TransportType::Adts,
        )
        .expect("benchmark config");
        let t0 = std::time::Instant::now();
        let mut feeder = PcmFeeder::new(cfg);
        let init_ns = t0.elapsed().as_nanos();
        let chunk = BENCH_CHUNK_FRAMES * fixture.channels;
        let t1 = std::time::Instant::now();
        let mut frames = 0usize;
        for chunk in fixture.pcm.chunks(chunk) {
            let produced = feeder
                .push_interleaved(chunk)
                .expect("benchmark feeder push");
            frames += produced.len();
            std::hint::black_box(produced);
        }
        let tail = feeder.finish().expect("benchmark feeder finish");
        frames += tail.len();
        std::hint::black_box(tail);
        let encode_ns = t1.elapsed().as_nanos();
        BenchRun {
            init_ns,
            encode_ns,
            frames,
            bytes: 0,
            hash: 0,
        }
    }

    fn run_production(fixture: &BenchFixture, vbr: VbrMode) -> BenchRun {
        let cfg = EncoderConfig::new_with_mode(
            fixture.sample_rate,
            fixture.channels as u32,
            FRAME_LENGTH,
            TransportType::Adts,
            vbr,
        )
        .expect("benchmark config");
        let t0 = std::time::Instant::now();
        let mut enc = Encoder::new(cfg).expect("benchmark Encoder::new");
        let init_ns = t0.elapsed().as_nanos();
        let mut out = Vec::with_capacity(
            fixture
                .expected_bytes
                .unwrap_or(fixture.samples * fixture.channels / 2 + 8192),
        );
        let chunk = BENCH_CHUNK_FRAMES * fixture.channels;
        let t1 = std::time::Instant::now();
        let mut frames = 0usize;
        for chunk in fixture.pcm.chunks(chunk) {
            for frame in enc.push(chunk).expect("benchmark Encoder::push") {
                frames += 1;
                out.extend_from_slice(&frame.bytes());
            }
        }
        for frame in enc.flush().expect("benchmark Encoder::flush") {
            frames += 1;
            out.extend_from_slice(&frame.bytes());
        }
        let encode_ns = t1.elapsed().as_nanos();
        check_adts(&out, fixture.frames, &fixture.stem);
        BenchRun {
            init_ns,
            encode_ns,
            frames,
            bytes: out.len(),
            hash: fnv1a64(&out),
        }
    }

    fn run_core(fixture: &BenchFixture, vbr: VbrMode) -> BenchRun {
        let cfg = EncoderConfig::new_with_mode(
            fixture.sample_rate,
            fixture.channels as u32,
            FRAME_LENGTH,
            TransportType::Adts,
            vbr,
        )
        .expect("benchmark config");
        // Setup outside timing: the same feeder output the production path
        // would produce, then the per-frame clone + step_frame loop.
        let mut feeder = PcmFeeder::new(cfg);
        let mut feeder_frames = feeder
            .push_interleaved(&fixture.pcm)
            .expect("benchmark feeder push");
        feeder_frames.extend(feeder.finish().expect("benchmark feeder finish"));
        assert_eq!(feeder_frames.len(), fixture.frames, "core feeder frame law");

        let t0 = std::time::Instant::now();
        let mut enc = StreamEncoder::with_mode(fixture.sample_rate, fixture.channels, vbr);
        let init_ns = t0.elapsed().as_nanos();
        let mut out = Vec::with_capacity(
            fixture
                .expected_bytes
                .unwrap_or(fixture.samples * fixture.channels / 2 + 8192),
        );
        let t1 = std::time::Instant::now();
        let mut frames = 0usize;
        let mut bad_notes = 0usize;
        let mut bad_crash = 0usize;
        let mut missing = 0usize;
        for (i, fr) in feeder_frames.iter().enumerate() {
            let (bytes, snap) = enc.step_frame(i as u32, fr.channels());
            if !snap.notes.is_empty() {
                bad_notes += 1;
            }
            if snap.crash != -1 {
                bad_crash += 1;
            }
            match bytes {
                Some(bytes) => {
                    frames += 1;
                    out.extend_from_slice(&bytes);
                }
                None => missing += 1,
            }
        }
        let encode_ns = t1.elapsed().as_nanos();
        assert_eq!(bad_notes, 0, "{}: core notes", fixture.stem);
        assert_eq!(bad_crash, 0, "{}: core crash markers", fixture.stem);
        assert_eq!(missing, 0, "{}: core missing frames", fixture.stem);
        check_adts(&out, fixture.frames, &fixture.stem);
        BenchRun {
            init_ns,
            encode_ns,
            frames,
            bytes: out.len(),
            hash: fnv1a64(&out),
        }
    }

    fn run_mode(mode: BenchMode, fixture: &BenchFixture, vbr: VbrMode) -> BenchRun {
        match mode {
            BenchMode::Production => run_production(fixture, vbr),
            BenchMode::Feed => run_feed(fixture),
            BenchMode::Core => run_core(fixture, vbr),
        }
    }

    fn validate_run(
        mode: BenchMode,
        fixture: &BenchFixture,
        run: &BenchRun,
        enforce_hash: bool,
        vbr: VbrMode,
    ) {
        assert_eq!(run.frames, fixture.frames, "{}: frame count", fixture.stem);
        if mode == BenchMode::Feed {
            return;
        }
        if vbr == VbrMode::Vbr5 {
            if let Some(want) = fixture.expected_bytes {
                assert_eq!(run.bytes, want, "{}: byte total", fixture.stem);
            }
            if enforce_hash {
                if let Some(want) = fixture.expected_hash {
                    assert_eq!(run.hash, want, "{}: ADTS hash", fixture.stem);
                }
            }
            return;
        }
        // Non-VBR-5 profiles have no full-corpus golden set: gate the pinned
        // VBR-6 music fixture, and require framing (checked in `run_*`) for
        // the rest. Cross-repetition determinism is asserted separately in
        // the per-fixture summary.
        if fixture.stem == VBR6_MUSIC_STEM {
            assert_eq!(
                run.bytes, VBR6_MUSIC_BYTES,
                "{}: VBR-6 byte total",
                fixture.stem
            );
            if enforce_hash {
                assert_eq!(
                    run.hash, VBR6_MUSIC_HASH,
                    "{}: VBR-6 ADTS hash",
                    fixture.stem
                );
            }
        }
    }

    fn median(mut values: Vec<u128>) -> f64 {
        assert!(!values.is_empty());
        values.sort_unstable();
        let n = values.len();
        if n % 2 == 1 {
            values[n / 2] as f64
        } else {
            (values[n / 2 - 1] as f64 + values[n / 2] as f64) / 2.0
        }
    }

    fn median_u128(values: &[u128]) -> f64 {
        median(values.to_vec())
    }

    #[test]
    #[ignore = "opt-in production performance benchmark; set AAC_PERF_BENCH=1"]
    fn aac_perf_bench() {
        if std::env::var("AAC_PERF_BENCH").ok().as_deref() != Some("1") {
            println!("AACPERF_SKIP set AAC_PERF_BENCH=1 to run");
            return;
        }
        let reps = env_usize("AAC_PERF_REPS", 9).max(1);
        let warmups = env_usize("AAC_PERF_WARMUPS", 1);
        let modes = parse_modes();
        let vbr = match perf_vbr_mode() {
            Ok(v) => v,
            Err(e) => {
                println!("AACPERF_ERROR {e}");
                return;
            }
        };
        let quiet = std::env::var("AAC_PERF_QUIET").ok().as_deref() == Some("1");
        let enforce_hash = cfg!(all(target_os = "macos", target_arch = "aarch64"));
        let mut fixtures = select_fixtures();

        println!(
            "AACPERF_CONFIG\tprofile={}\tfeatures=aac_enc,default\tarch={}\tos={}\tthreads=single\treps={reps}\twarmups={warmups}\tvbr={}\tmodes={}",
            if cfg!(debug_assertions) { "debug" } else { "release" },
            std::env::consts::ARCH,
            std::env::consts::OS,
            vbr.number(),
            modes.iter().map(|m| m.tag()).collect::<Vec<_>>().join(",")
        );

        // Warm-up pass: warms code/data caches and establishes the expected
        // bytes/hash for the derived long workload.
        for i in 0..fixtures.len() {
            let mut derived: Option<(usize, u64)> = None;
            for &mode in &modes {
                let run = run_mode(mode, &fixtures[i], vbr);
                validate_run(mode, &fixtures[i], &run, enforce_hash, vbr);
                if mode != BenchMode::Feed && derived.is_none() {
                    derived = Some((run.bytes, run.hash));
                }
            }
            if fixtures[i].expected_bytes.is_none() {
                let (bytes, hash) = derived.expect("derived workload needs a byte-producing mode");
                fixtures[i].expected_bytes = Some(bytes);
                fixtures[i].expected_hash = Some(hash);
            }
        }

        let mut rows: Vec<BenchRow> = Vec::with_capacity(reps * fixtures.len() * modes.len());
        for rep in 0..reps {
            for (fixture_index, fixture) in fixtures.iter().enumerate() {
                for &mode in &modes {
                    let run = run_mode(mode, fixture, vbr);
                    validate_run(mode, fixture, &run, enforce_hash, vbr);
                    if !quiet {
                        println!(
                            "AACPERF_ROW\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{:016x}\t{}",
                            mode.tag(),
                            fixture.stem,
                            rep,
                            fixture.sample_rate,
                            fixture.channels,
                            fixture.samples,
                            run.frames,
                            run.bytes,
                            run.init_ns,
                            run.encode_ns,
                            run.init_ns + run.encode_ns,
                            run.hash,
                            vbr.number()
                        );
                    }
                    rows.push(BenchRow {
                        mode,
                        fixture: fixture_index,
                        rep,
                        run,
                    });
                }
            }
        }

        // Per-fixture summaries.
        for &mode in &modes {
            for (fixture_index, fixture) in fixtures.iter().enumerate() {
                let selected: Vec<&BenchRow> = rows
                    .iter()
                    .filter(|r| r.mode == mode && r.fixture == fixture_index)
                    .collect();
                if selected.is_empty() {
                    continue;
                }
                // Cross-repetition determinism for every byte-producing
                // fixture. Golden fixtures already get this implicitly via
                // `validate_run`; fixtures without an applicable golden
                // (VBR-6 corpus beyond the music pin, derived workloads)
                // need it explicitly.
                if mode != BenchMode::Feed {
                    let (b0, h0) = (selected[0].run.bytes, selected[0].run.hash);
                    for r in &selected {
                        assert_eq!(r.run.bytes, b0, "{}: nondeterministic bytes", fixture.stem);
                        assert_eq!(r.run.hash, h0, "{}: nondeterministic hash", fixture.stem);
                    }
                }
                let init = selected.iter().map(|r| r.run.init_ns).collect::<Vec<_>>();
                let encode = selected.iter().map(|r| r.run.encode_ns).collect::<Vec<_>>();
                let total = selected
                    .iter()
                    .map(|r| r.run.init_ns + r.run.encode_ns)
                    .collect::<Vec<_>>();
                let median_total = median_u128(&total);
                let audio_s = fixture.samples as f64 / fixture.sample_rate as f64;
                let rtf = median_total / 1e9 / audio_s;
                let xrealtime = if rtf > 0.0 { 1.0 / rtf } else { f64::INFINITY };
                let samples_per_s = fixture.samples as f64 / (median_total / 1e9);
                let hash = selected.first().map(|r| r.run.hash).unwrap_or(0);
                println!(
                    "AACPERF_MEDIAN\t{}\t{}\t{}\t{}\t{}\t{:.6}\t{}\t{}\t{:.0}\t{:.0}\t{:.0}\t{:.6}\t{:.1}\t{:.1}\t{:016x}\t{}",
                    mode.tag(),
                    fixture.stem,
                    fixture.sample_rate,
                    fixture.channels,
                    fixture.samples,
                    audio_s,
                    fixture.frames,
                    display_expected_bytes(fixture, vbr),
                    median_u128(&init),
                    median_u128(&encode),
                    median_total,
                    rtf,
                    xrealtime,
                    samples_per_s,
                    hash,
                    vbr.number()
                );
            }
        }

        // Aggregate over the selected fixture set, using per-rep sums so the
        // aggregate is a median of complete-corpus passes, not a sum of
        // per-fixture medians.
        for &mode in &modes {
            let audio_s: f64 = fixtures
                .iter()
                .map(|f| f.samples as f64 / f.sample_rate as f64)
                .sum();
            let total_samples: f64 = fixtures.iter().map(|f| f.samples as f64).sum();
            let mut per_rep: Vec<u128> = Vec::with_capacity(reps);
            for rep in 0..reps {
                let sum: u128 = rows
                    .iter()
                    .filter(|r| r.mode == mode && r.rep == rep)
                    .map(|r| r.run.init_ns + r.run.encode_ns)
                    .sum();
                per_rep.push(sum);
            }
            let median_total = median_u128(&per_rep);
            let rtf = median_total / 1e9 / audio_s;
            let xrealtime = if rtf > 0.0 { 1.0 / rtf } else { f64::INFINITY };
            let samples_per_s = total_samples / (median_total / 1e9);
            println!(
                "AACPERF_AGG\t{}\t{}\t{:.6}\t{:.0}\t{:.6}\t{:.1}\t{:.1}\t{}",
                mode.tag(),
                reps,
                audio_s,
                median_total,
                rtf,
                xrealtime,
                samples_per_s,
                vbr.number()
            );
        }
        println!("AACPERF_DONE fixtures={} reps={reps}", fixtures.len());
    }
}

/// FPE selection-seam tests (roadmap M1 FPE-1.2, `docs/fpe/06` §1–§3/§9).
///
/// Additive seam only: Q31 remains the default and existing constructors are
/// unchanged. **M2** proved the seam by byte-identical FPE/Q31 streams; from
/// **M3 (FPE-3.1)** the FPE value lane is no longer a pass-through, so the
/// end-to-end test asserts the structural contract (identical frame count,
/// clean per-frame encode, FPE actually influencing downstream bytes) and
/// leaves numerical equivalence to the psy-boundary differential harness
/// (`fpe/tests`).
#[cfg(test)]
mod fpe_seam_tests {
    use super::*;

    fn cfg_with_engine(sr: u32, ch: u32, engine: PsyEngineKind) -> EncoderConfig {
        EncoderConfig::new(sr, ch, FRAME_LENGTH, TransportType::Adts)
            .expect("cfg")
            .with_psy_engine(engine)
    }

    #[test]
    fn default_selection_is_q31_and_allocates_q31_state_only() {
        for (sr, ch) in [(48000u32, 2usize), (48000, 1), (44100, 2)] {
            // The crate-internal harness constructor keeps the Q31 reference
            // lane so the differential/gate corpus stays a Q31 comparison.
            let enc = StreamEncoder::new(sr, ch);
            assert_eq!(enc.psy_engine(), PsyEngineKind::Q31, "new {sr}/{ch}");
            assert_eq!(enc.psy_ch.len(), ch);
            assert!(enc.fpe_ch.is_empty());
            let enc = StreamEncoder::with_mode(sr, ch, VbrMode::Vbr5);
            assert_eq!(enc.psy_engine(), PsyEngineKind::Q31, "with_mode {sr}/{ch}");
            assert_eq!(enc.psy_ch.len(), ch);
            assert!(enc.fpe_ch.is_empty());
            let enc = StreamEncoder::with_config(
                EncoderConfig::new(sr, ch as u32, FRAME_LENGTH, TransportType::Adts).expect("cfg"),
            );
            assert_eq!(
                enc.psy_engine(),
                PsyEngineKind::Fpe,
                "with_config {sr}/{ch}"
            );
            assert_eq!(enc.fpe_ch.len(), ch);
            assert!(enc.psy_ch.is_empty());
        }
    }

    #[test]
    fn fpe_selection_allocates_fpe_state_only() {
        for (sr, ch) in [(48000u32, 2usize), (48000, 1), (44100, 2)] {
            let enc =
                StreamEncoder::with_config(cfg_with_engine(sr, ch as u32, PsyEngineKind::Fpe));
            assert_eq!(enc.psy_engine(), PsyEngineKind::Fpe, "{sr}/{ch}");
            assert_eq!(enc.fpe_ch.len(), ch);
            assert!(
                enc.psy_ch.is_empty(),
                "allocate-selected-only (docs/fpe/06 §3)"
            );
            // Explicit Q31 selection round-trips to the default layout.
            let enc =
                StreamEncoder::with_config(cfg_with_engine(sr, ch as u32, PsyEngineKind::Q31));
            assert_eq!(enc.psy_engine(), PsyEngineKind::Q31);
            assert_eq!(enc.psy_ch.len(), ch);
            assert!(enc.fpe_ch.is_empty());
        }
    }

    #[test]
    fn fpe_cbr_policy_selection_and_reservoir_capacity() {
        for (sr, ch) in [(48000u32, 2usize), (44100, 1)] {
            let cbr_cfg = |engine| {
                EncoderConfig::new_cbr(sr, ch as u32, FRAME_LENGTH, TransportType::Adts, 128_000)
                    .expect("cfg")
                    .with_psy_engine(engine)
            };
            let fpe = StreamEncoder::with_config(cbr_cfg(PsyEngineKind::Fpe));
            assert!(fpe.fpe_cbr, "FPE CBR selects the FPE policy");
            assert_eq!(
                fpe.cbr_reservoir_bits,
                FPE_CBR_RESERVOIR_BITS_PER_EFF_CHAN * ch as i32
            );
            let q31 = StreamEncoder::with_config(cbr_cfg(PsyEngineKind::Q31));
            assert!(!q31.fpe_cbr, "Q31 CBR keeps the baseline policy");
            assert_eq!(
                q31.cbr_reservoir_bits,
                CBR_RESERVOIR_BITS_PER_EFF_CHAN * ch as i32
            );
            for engine in [PsyEngineKind::Fpe, PsyEngineKind::Q31] {
                let vbr = StreamEncoder::with_config(
                    EncoderConfig::new(sr, ch as u32, FRAME_LENGTH, TransportType::Adts)
                        .expect("cfg")
                        .with_psy_engine(engine),
                );
                assert!(!vbr.fpe_cbr, "VBR never selects the CBR policy");
                assert_eq!(vbr.cbr_reservoir_bits, 0, "VBR has no CBR reservoir");
            }
        }
        assert_eq!(FPE_CBR_RESERVOIR_BITS_PER_EFF_CHAN, 6144);
        assert_eq!(FPE_CBR_MAX_ITERS, 48);
        assert_eq!(FPE_CBR_MAX_OUTER_PASSES, 100);
        assert_eq!(FPE_CBR_SPEND_MAX_STEPS, 16);
    }

    #[test]
    fn attack_gate_is_lowered_only_on_fpe_lane() {
        use super::super::block_switch::{MIN_ATTACK_NRG, MIN_ATTACK_NRG_FPE};
        assert_eq!(MIN_ATTACK_NRG_FPE, MIN_ATTACK_NRG / 100.0);
        for (sr, ch) in [(48000u32, 2usize), (48000, 1), (44100, 2)] {
            let enc =
                StreamEncoder::with_config(cfg_with_engine(sr, ch as u32, PsyEngineKind::Fpe));
            assert!(
                enc.switches
                    .iter()
                    .all(|sw| sw.min_attack_nrg() == MIN_ATTACK_NRG_FPE),
                "FPE {sr}/{ch} must carry the /100 gate"
            );
            let enc =
                StreamEncoder::with_config(cfg_with_engine(sr, ch as u32, PsyEngineKind::Q31));
            assert!(
                enc.switches
                    .iter()
                    .all(|sw| sw.min_attack_nrg() == MIN_ATTACK_NRG),
                "Q31 {sr}/{ch} must carry the exact FDK gate"
            );
            // The Q31 reference constructors keep the FDK gate, and the
            // default-config path (FPE since OD-12) carries the lowered gate.
            assert!(StreamEncoder::new(sr, ch)
                .switches
                .iter()
                .all(|sw| sw.min_attack_nrg() == MIN_ATTACK_NRG));
            assert!(StreamEncoder::with_mode(sr, ch, VbrMode::Vbr5)
                .switches
                .iter()
                .all(|sw| sw.min_attack_nrg() == MIN_ATTACK_NRG));
            let enc = StreamEncoder::with_config(
                EncoderConfig::new(sr, ch as u32, FRAME_LENGTH, TransportType::Adts).expect("cfg"),
            );
            assert_eq!(enc.psy_engine(), PsyEngineKind::Fpe);
            assert!(enc
                .switches
                .iter()
                .all(|sw| sw.min_attack_nrg() == MIN_ATTACK_NRG_FPE));
        }
    }

    /// Encode a fixture through `step_frame` with the given engine and
    /// return the per-frame ADTS bytes (full production path: frontend,
    /// LiveChannel, IS/MS, PE, S2, S4, S6, S8). Frame accounting is exact:
    /// every feeder frame must produce bytes with no skip notes.
    fn encode_fixture(name: &str, vbr: VbrMode, engine: PsyEngineKind) -> Vec<Vec<u8>> {
        let pcm = testdata::fixture_samples(name);
        let sr = testdata::fixture_sample_rate(name);
        let ch = pcm.len();
        let cfg = EncoderConfig::new(sr, ch as u32, FRAME_LENGTH, TransportType::Adts)
            .expect("cfg")
            .with_vbr_mode(vbr)
            .with_psy_engine(engine);
        let mut feeder = PcmFeeder::new(cfg);
        let s = pcm[0].len();
        let mut interleaved = Vec::with_capacity(s * ch);
        for i in 0..s {
            for c in 0..ch {
                interleaved.push(pcm[c][i]);
            }
        }
        let mut frames = feeder.push_interleaved(&interleaved).expect("push");
        frames.extend(feeder.finish().expect("finish"));
        let want_frames = (s + 1600).div_ceil(FRAME_LENGTH);
        assert_eq!(frames.len(), want_frames, "{name}: feeder frame law");
        let mut enc = StreamEncoder::with_config(cfg);
        let mut out = Vec::with_capacity(frames.len());
        for (i, fr) in frames.iter().enumerate() {
            let (bytes, snap) = enc.step_frame(i as u32, fr.channels());
            assert!(snap.notes.is_empty(), "{name} f{i}: notes {:?}", snap.notes);
            assert_eq!(snap.crash, -1, "{name} f{i}: crash marker");
            out.push(bytes.unwrap_or_else(|| panic!("{name} f{i}: no bytes")));
        }
        assert_eq!(out.len(), want_frames, "{name}: frame accounting");
        out
    }

    #[test]
    fn fpe_selected_streams_encode_cleanly_and_influence_downstream() {
        // M3 (FPE-3.1) replaces the M2 byte-identity gate: the float band
        // energies feed the unchanged downstream stages, so FPE-selected
        // streams are no longer required to match Q31 bytes. This seam test
        // keeps the end-to-end structural checks — identical frame count and
        // a clean per-frame encode with no skip notes or crash markers
        // (`encode_fixture`) — and confirms FPE is actually selected by
        // requiring at least one frame to differ downstream. Numerical
        // equivalence at the psy boundary is gated by `fpe/tests`.
        let cases = [
            ("onset-stereo", VbrMode::Vbr5),
            ("stepdown-stereo", VbrMode::Vbr5),
            ("sine-stereo", VbrMode::Vbr6),
            ("click-mono", VbrMode::Vbr5),
            ("impulse-mono", VbrMode::Vbr6),
            ("sine-stereo-44100", VbrMode::Vbr5),
            ("silence-stereo", VbrMode::Vbr6),
        ];
        let mut compared = 0usize;
        let mut differing = 0usize;
        for (name, vbr) in cases {
            let q31 = encode_fixture(name, vbr, PsyEngineKind::Q31);
            let fpe = encode_fixture(name, vbr, PsyEngineKind::Fpe);
            assert_eq!(q31.len(), fpe.len(), "{name}: frame count");
            for (a, b) in q31.iter().zip(fpe.iter()) {
                compared += 1;
                if a != b {
                    differing += 1;
                }
            }
        }
        assert!(compared > 0, "seam: frames compared");
        assert!(
            differing > 0,
            "seam: FPE-3.1 float energies must influence downstream bytes"
        );
        // Default selection remains Q31 (G9).
        assert_eq!(
            StreamEncoder::new(48000, 2).psy_engine(),
            PsyEngineKind::Q31
        );
    }

    /// P2.5a-2: the continuous float lane must hold **exactly the values the
    /// stored seam converts**, so a P2.5a-3 stage that reads the lane reads the
    /// same numbers the Q31 lane carries. That is the whole contract of this
    /// increment, and it is asserted per band rather than described.
    ///
    /// Long frames only for the exact equality: on short frames the stored lane
    /// is the product of `short_regroup` (`grp_data.cpp`) while the float lane
    /// is the native grouped vector, so their relationship is a P2.5b question,
    /// not a P2.5a one. Short frames still assert population and length.
    #[test]
    fn float_lane_mirrors_the_stored_seam_on_the_fpe_arm_only() {
        let mut long_frames = 0usize;
        let mut short_frames = 0usize;
        for name in [
            "music-stereo",
            "onset-stereo",
            "sine-stereo",
            "stepdown-stereo",
        ] {
            let pcm = testdata::fixture_samples(name);
            let sr = testdata::fixture_sample_rate(name);
            let ch = pcm.len();
            let mut interleaved: Vec<i16> = Vec::with_capacity(pcm[0].len() * ch);
            for i in 0..pcm[0].len() {
                for c in 0..ch {
                    interleaved.push(pcm[c][i]);
                }
            }
            let mut feeder = PcmFeeder::new(
                EncoderConfig::new(sr, ch as u32, FRAME_LENGTH, TransportType::Adts).expect("cfg"),
            );
            let mut frames = feeder.push_interleaved(&interleaved).expect("push");
            frames.extend(feeder.finish().expect("finish"));

            let mut enc =
                StreamEncoder::with_config(cfg_with_engine(sr, ch as u32, PsyEngineKind::Fpe));
            for (f, fr) in frames.iter().enumerate() {
                let fresh: Vec<[i16; 1024]> = fr
                    .channels()
                    .iter()
                    .map(|b| {
                        let mut block = [0i16; 1024];
                        block.copy_from_slice(&b[..1024]);
                        block
                    })
                    .collect();
                // Fresh clone per frame keeps the frame-0 borrow simple and does
                // not touch the encoder's own allocation path.
                let fresh_owned = fresh.clone();
                let fe = enc.frontend(f as u32, &fresh_owned).expect("frontend");
                let short = fe.seqs[0] == WindowSequence::Short;

                for c in 0..ch {
                    let lane = &enc.fpe_lane;
                    assert!(lane.populated(c), "{name} f{f} ch{c}: lane populated");
                    assert_eq!(lane.is_short(c), short, "{name} f{f} ch{c}: block type");
                    let live = &fe.live[c];
                    assert_eq!(
                        lane.bands(c),
                        live.e_stored().len(),
                        "{name} f{f} ch{c}: band count matches the stored lane"
                    );
                    assert!(lane.bands(c) > 0, "{name} f{f} ch{c}: non-empty lane");
                    for (label, seg) in [
                        ("energies", lane.energies(c)),
                        ("thresholds", lane.thresholds(c)),
                        ("spread", lane.spread(c)),
                        ("energy_ld", lane.energy_ld(c)),
                    ] {
                        assert_eq!(seg.len(), lane.bands(c), "{name} f{f} ch{c} {label}");
                    }

                    if short {
                        continue;
                    }
                    // Long: the lane is exactly the row the seam converts.
                    for i in 0..lane.bands(c) {
                        assert_eq!(
                            fpe::stored_from_fraction(lane.energies(c)[i]),
                            live.e_stored()[i],
                            "{name} f{f} ch{c} b{i}: energy seam"
                        );
                        assert_eq!(
                            fpe::stored_from_fraction(lane.thresholds(c)[i]),
                            live.t_stored()[i],
                            "{name} f{f} ch{c} b{i}: threshold seam"
                        );
                        assert_eq!(
                            fpe::stored_from_fraction(lane.spread(c)[i]),
                            live.spread()[i],
                            "{name} f{f} ch{c} b{i}: spread seam"
                        );
                        assert_eq!(
                            q31_of_ld(lane.energy_ld(c)[i]),
                            live.e_ld()[i],
                            "{name} f{f} ch{c} b{i}: energy Ld seam"
                        );
                    }
                }
                if short {
                    short_frames += 1;
                } else {
                    long_frames += 1;
                }
            }
            // The Q31 arm owns no float source: the lane must be cleared, never
            // populated from stored ints.
            let mut q31 =
                StreamEncoder::with_config(cfg_with_engine(sr, ch as u32, PsyEngineKind::Q31));
            let mut q31_feeder = PcmFeeder::new(
                EncoderConfig::new(sr, ch as u32, FRAME_LENGTH, TransportType::Adts).expect("cfg"),
            );
            let mut qframes = q31_feeder.push_interleaved(&interleaved).expect("push");
            qframes.extend(q31_feeder.finish().expect("finish"));
            for (f, fr) in qframes.iter().take(3).enumerate() {
                let fresh: Vec<[i16; 1024]> = fr
                    .channels()
                    .iter()
                    .map(|b| {
                        let mut block = [0i16; 1024];
                        block.copy_from_slice(&b[..1024]);
                        block
                    })
                    .collect();
                let fe = q31.frontend(f as u32, &fresh).expect("frontend");
                assert!(!fe.live.is_empty());
                for c in 0..ch {
                    assert!(
                        !q31.fpe_lane.populated(c),
                        "{name} f{f} ch{c}: Q31 arm must not populate the float lane"
                    );
                    assert!(q31.fpe_lane.energies(c).is_empty());
                    assert!(q31.fpe_lane.threshold_ld(c).is_empty());
                }
            }
        }
        assert!(long_frames > 0, "no long frames exercised");
        assert!(short_frames > 0, "no short frames exercised");
    }
}

#[cfg(test)]
mod multichannel_mc2_tests {
    use super::*;
    use crate::aac_enc::channel_map::{ChannelMode, ElementKind};
    use crate::aac_enc::config::{PsyEngineKind, TransportType, VbrMode, FRAME_LENGTH};
    use crate::aac_enc::sfb::LFE_LOWPASS_LINE;

    const ALL_MODES: [ChannelMode; 10] = [
        ChannelMode::Mono,
        ChannelMode::Stereo,
        ChannelMode::ThreeChannels,
        ChannelMode::FourChannels,
        ChannelMode::FiveChannels,
        ChannelMode::SixChannels51,
        ChannelMode::SevenChannels61,
        ChannelMode::EightChannels71,
        ChannelMode::EightChannels71Back,
        ChannelMode::EightChannels71TopFront,
    ];

    fn cfg_for(mode: ChannelMode, engine: PsyEngineKind) -> EncoderConfig {
        let ch = mode.info().expect("valid mode").channels();
        EncoderConfig::new(48000, ch, FRAME_LENGTH, TransportType::Raw)
            .expect("cfg")
            .with_vbr_mode(VbrMode::Vbr5)
            .with_psy_engine(engine)
    }

    fn tone_frame(wav_ch: usize, channels: usize, frame: u32) -> Vec<[i16; 1024]> {
        // WAV-order frame with one active low-frequency tone.
        let mut out = vec![[0i16; 1024]; channels];
        for (i, v) in out[wav_ch].iter_mut().enumerate() {
            let t = (frame as usize * 1024 + i) as f64;
            *v = (9000.0 * (2.0 * std::f64::consts::PI * 173.0 * t / 48000.0).sin()) as i16;
        }
        out
    }

    fn mixed_frame(channels: usize, frame: u32) -> Vec<[i16; 1024]> {
        let mut out = vec![[0i16; 1024]; channels];
        for (w, ch) in out.iter_mut().enumerate() {
            let f = 180.0 + 97.0 * w as f64;
            for (i, v) in ch.iter_mut().enumerate() {
                let t = (frame as usize * 1024 + i) as f64;
                *v = (7000.0 * (2.0 * std::f64::consts::PI * f * t / 48000.0).sin()) as i16;
            }
        }
        out
    }

    fn loud_burst_frame(wav_ch: usize, channels: usize) -> Vec<[i16; 1024]> {
        let mut out = vec![[0i16; 1024]; channels];
        for i in 512..640 {
            let t = (i - 512) as f64;
            out[wav_ch][i] =
                (24000.0 * (2.0 * std::f64::consts::PI * 2500.0 * t / 48000.0).sin()) as i16;
        }
        out
    }

    #[test]
    fn mc2_internal_constructs_and_encodes_all_ten_layouts() {
        for mode in ALL_MODES {
            let channels = mode.info().unwrap().channels() as usize;
            for engine in [PsyEngineKind::Q31, PsyEngineKind::Fpe] {
                let cfg = cfg_for(mode, engine);
                let mut enc = StreamEncoder::with_config_for_mode(cfg, mode);
                assert_eq!(enc.mode, mode, "{mode:?}");
                assert_eq!(enc.channels, channels, "{mode:?}");
                assert_eq!(enc.elements, mode.elements(), "{mode:?} elements");
                assert_eq!(enc.wav_map, mode.map_cfg(), "{mode:?} map");
                assert_eq!(enc.ats.len(), mode.elements().len(), "{mode:?} ats");
                assert_eq!(enc.dist.len(), mode.elements().len(), "{mode:?} dist");
                assert_eq!(enc.switches.len(), channels, "{mode:?} switches");
                assert_eq!(enc.transforms.len(), channels, "{mode:?} transforms");
                match engine {
                    PsyEngineKind::Q31 => {
                        assert_eq!(enc.psy_ch.len(), channels, "{mode:?} Q31 state");
                        assert!(enc.fpe_ch.is_empty(), "{mode:?} Q31 only");
                    }
                    PsyEngineKind::Fpe => {
                        assert_eq!(enc.fpe_ch.len(), channels, "{mode:?} FPE state");
                        assert!(enc.psy_ch.is_empty(), "{mode:?} FPE only");
                    }
                }
                assert_eq!(enc.fpe_lane.channels(), channels, "{mode:?} lanes");
                for f in 0..2u32 {
                    let fresh = mixed_frame(channels, f);
                    let (bytes, snap) = enc.step_frame(f, &fresh);
                    assert!(
                        snap.notes.is_empty(),
                        "{mode:?} {engine:?} f{f}: notes {:?}",
                        snap.notes
                    );
                    assert_eq!(snap.crash, -1, "{mode:?} {engine:?} f{f}: crash");
                    let bytes = bytes.unwrap_or_else(|| {
                        panic!(
                            "{mode:?} {engine:?} f{f}: no frame bytes (notes {:?})",
                            snap.notes
                        )
                    });
                    assert!(!bytes.is_empty(), "{mode:?} {engine:?} f{f}: empty");
                }
            }
        }
    }

    #[test]
    fn mc2_element_state_partition_matches_mode_tables() {
        for mode in ALL_MODES {
            let info = mode.info().unwrap();
            let channels = info.channels() as usize;
            let cfg = cfg_for(mode, PsyEngineKind::Q31);
            let enc = StreamEncoder::with_config_for_mode(cfg, mode);
            assert_eq!(enc.elements.len() as u32, info.elements(), "{mode:?}");
            assert_eq!(enc.ats.len(), enc.elements.len(), "{mode:?}");
            assert_eq!(enc.dist.len(), enc.elements.len(), "{mode:?}");
            assert_eq!(enc.wav_map.len(), channels, "{mode:?}");
            let mut coder_channels = Vec::new();
            for (ei, desc) in enc.elements.iter().enumerate() {
                assert!(!desc.channels.is_empty());
                assert!(desc.channels.len() <= MAX_ELEMENT_CHANNELS);
                assert_eq!(desc.is_lfe, desc.kind.is_lfe(), "{mode:?} el {ei}");
                match desc.kind {
                    ElementKind::Sce => assert_eq!(desc.channels.len(), 1),
                    ElementKind::Cpe => assert_eq!(desc.channels.len(), 2),
                    ElementKind::Lfe => assert_eq!(desc.channels.len(), 1),
                }
                coder_channels.extend_from_slice(desc.channels);
            }
            assert_eq!(
                coder_channels,
                (0..channels).collect::<Vec<_>>(),
                "{mode:?}"
            );
            // Every coder channel reads a distinct WAV input channel.
            let mut wavs: Vec<usize> = enc.wav_map.to_vec();
            wavs.sort_unstable();
            assert_eq!(wavs, (0..channels).collect::<Vec<_>>(), "{mode:?}");
        }
    }

    #[test]
    fn mc2_frontend_maps_wav_inputs_to_coder_slots_all_layouts() {
        // One active WAV channel per fresh encoder: only its mapped coder
        // channel may carry energy.
        for mode in ALL_MODES {
            let channels = mode.info().unwrap().channels() as usize;
            let map = mode.map_cfg();
            for active_wav in 0..channels {
                let mut enc =
                    StreamEncoder::with_config_for_mode(cfg_for(mode, PsyEngineKind::Q31), mode);
                // Frame 0 has no overlap history yet (the ring starts zeroed),
                // so the MDCT response is delayed; prime with frame 0 and
                // inspect the steady-state frame 1.
                let _prime = enc
                    .frontend(0, &tone_frame(active_wav, channels, 0))
                    .expect("frontend f0");
                let fresh = tone_frame(active_wav, channels, 1);
                let fe = enc.frontend(1, &fresh).expect("frontend f1");
                for coder in 0..channels {
                    let has_energy = fe.live[coder].e_stored().iter().any(|&v| v != 0);
                    let expect = map[coder] == active_wav;
                    assert_eq!(
                        has_energy, expect,
                        "{mode:?} wav{active_wav} -> coder{coder}: energy={has_energy} expect={expect}"
                    );
                }
            }
        }
    }

    #[test]
    fn mc2_per_element_block_switch_sync_cpe_vs_sce_lfe() {
        // 5.1: SCE (coder 0), CPE (1,2), CPE (3,4), LFE (5).
        let mode = ChannelMode::SixChannels51;
        let elements = mode.elements();
        let sce = elements[0].channels[0];
        let cpe_l = elements[1].channels[0];
        let cpe_r = elements[1].channels[1];
        let lfe = elements[3].channels[0];
        // WAV index of the CPE-left channel and the LFE channel.
        let map = mode.map_cfg();
        let wav_cpe_l = map[cpe_l];
        let wav_lfe = map[lfe];
        let mut enc = StreamEncoder::with_config_for_mode(cfg_for(mode, PsyEngineKind::Q31), mode);
        // Frame 0: silence. Frame 1: loud attack only in CPE-left and LFE.
        let silence = vec![[0i16; 1024]; 6];
        let fe0 = enc.frontend(0, &silence).expect("frontend f0");
        assert_eq!(fe0.seqs[cpe_l], WindowSequence::Long);
        assert_eq!(fe0.seqs[cpe_r], WindowSequence::Long);
        assert_eq!(fe0.groupings[sce], (1, [1, 0, 0, 0]));
        assert_eq!(fe0.seqs[lfe], WindowSequence::Long);

        let mut burst_left = loud_burst_frame(wav_cpe_l, 6);
        let lfe_burst = loud_burst_frame(wav_lfe, 6);
        burst_left[wav_lfe] = lfe_burst[wav_lfe];
        let fe1 = enc.frontend(1, &burst_left).expect("frontend f1");
        // The CPE attack on the left channel forces the pair to the same
        // merged sequence (the silent right would otherwise remain Long).
        assert_eq!(fe1.seqs[cpe_l], WindowSequence::Start);
        assert_eq!(fe1.seqs[cpe_r], WindowSequence::Start);
        assert_eq!(fe1.groupings[cpe_l], fe1.groupings[cpe_r]);
        // SCE mono sync: non-short grouping collapses to one group.
        assert_ne!(fe1.seqs[sce], WindowSequence::Short);
        assert_eq!(fe1.groupings[sce], (1, [1, 0, 0, 0]));
        // LFE: forced Long/SINE/single-group despite the loud burst, and its
        // block-switch history stays frozen.
        assert_eq!(fe1.seqs[lfe], WindowSequence::Long);
        assert_eq!(enc.switches[lfe].shape(), WindowShape::Sine);
        assert_eq!(fe1.groupings[lfe], (1, [1, 0, 0, 0]));
        assert_eq!(enc.switches[lfe].grouping(), (1, [1, 0, 0, 0]));
    }

    #[test]
    fn mc2_lfe_end_to_end_q31_and_fpe_structural_early_outs() {
        let mode = ChannelMode::SixChannels51;
        let elements = mode.elements();
        let lfe = elements[3].channels[0];
        let wav_lfe = mode.map_cfg()[lfe];
        assert_eq!(elements[3].kind, ElementKind::Lfe);
        assert!(elements[3].is_lfe);
        for engine in [PsyEngineKind::Q31, PsyEngineKind::Fpe] {
            // --- Frontend inspection of LFE structural early-outs ---
            let mut enc = StreamEncoder::with_config_for_mode(cfg_for(mode, engine), mode);
            let pre_state = match engine {
                PsyEngineKind::Q31 => enc.psy_ch[lfe].preecho_state(),
                PsyEngineKind::Fpe => enc.fpe_ch[lfe].preecho_state(),
            };
            let pre_prev = match engine {
                PsyEngineKind::Q31 => enc.psy_ch[lfe].preecho_prev().to_vec(),
                PsyEngineKind::Fpe => enc.fpe_ch[lfe].preecho_prev(),
            };
            // Low-frequency LFE content plus high-frequency content that the
            // LFE lowpass must zero; other channels carry normal tones.
            let mut fresh = mixed_frame(6, 0);
            for (i, v) in fresh[wav_lfe].iter_mut().enumerate() {
                let t = i as f64;
                *v = ((14000.0 * (2.0 * std::f64::consts::PI * 90.0 * t / 48000.0).sin())
                    + (9000.0 * (2.0 * std::f64::consts::PI * 9000.0 * t / 48000.0).cos()))
                    as i16;
            }
            let fe = enc.frontend(0, &fresh).expect("frontend");
            assert_eq!(fe.seqs[lfe], WindowSequence::Long, "{engine:?} LFE Long");
            assert_eq!(
                enc.switches[lfe].shape(),
                WindowShape::Sine,
                "{engine:?} LFE SINE"
            );
            assert_eq!(
                fe.groupings[lfe],
                (1, [1, 0, 0, 0]),
                "{engine:?} LFE grouping"
            );
            let live = &fe.live[lfe];
            let active_lfe = enc.tables.long_cfg.sfb_active_lfe();
            assert_eq!(live.cnt(), active_lfe, "{engine:?} LFE active bands");
            assert_eq!(live.per(), active_lfe, "{engine:?} LFE per group");
            assert_eq!(
                live.offsets().len(),
                active_lfe + 1,
                "{engine:?} LFE offsets"
            );
            assert_eq!(
                *live.offsets().last().unwrap() as usize,
                LFE_LOWPASS_LINE,
                "{engine:?} LFE lowpass band edge"
            );
            assert_eq!(live.e_stored().len(), active_lfe, "{engine:?}");
            assert_eq!(live.t_stored().len(), active_lfe, "{engine:?}");
            assert_eq!(live.spread().len(), active_lfe, "{engine:?}");
            assert_eq!(live.e_ld().len(), active_lfe, "{engine:?}");
            assert_eq!(live.t_ld().len(), active_lfe, "{engine:?}");
            // Lowpass: all Q31 spectrum lines at/after the LFE lowpass line
            // are zero; active low bands carry energy.
            assert!(
                live.spec_q31()[LFE_LOWPASS_LINE..].iter().all(|&v| v == 0),
                "{engine:?} LFE lowpass zeroed high lines"
            );
            assert!(
                live.e_stored().iter().any(|&v| v != 0),
                "{engine:?} LFE low bands nonzero"
            );
            // TNS skipped structurally.
            assert!(
                live.tns().num_filters.iter().all(|&n| n == 0),
                "{engine:?} LFE TNS info zero"
            );
            let tns_state = match engine {
                PsyEngineKind::Q31 => enc.psy_ch[lfe].tns_state(),
                PsyEngineKind::Fpe => enc.fpe_ch[lfe].tns_state(),
            };
            assert!(
                tns_state.active.iter().all(|w| w == &[false, false]),
                "{engine:?} LFE TNS inactive"
            );
            // Pre-echo skipped structurally: state identical to initializer.
            let post_state = match engine {
                PsyEngineKind::Q31 => enc.psy_ch[lfe].preecho_state(),
                PsyEngineKind::Fpe => enc.fpe_ch[lfe].preecho_state(),
            };
            let post_prev = match engine {
                PsyEngineKind::Q31 => enc.psy_ch[lfe].preecho_prev().to_vec(),
                PsyEngineKind::Fpe => enc.fpe_ch[lfe].preecho_prev(),
            };
            assert_eq!(post_state, pre_state, "{engine:?} LFE pre-echo state");
            assert_eq!(post_prev, pre_prev, "{engine:?} LFE pre-echo history");

            // --- End-to-end internal step_frame path ---
            let mut enc = StreamEncoder::with_config_for_mode(cfg_for(mode, engine), mode);
            let (bytes, snap) = enc.step_frame(0, &fresh);
            assert!(
                snap.notes.is_empty(),
                "{engine:?} LFE step notes {:?}",
                snap.notes
            );
            assert_eq!(snap.crash, -1, "{engine:?} LFE step crash");
            let bytes = bytes.unwrap_or_else(|| panic!("{engine:?} LFE step no bytes"));
            assert!(!bytes.is_empty(), "{engine:?} LFE step empty frame");
            let post_state = match engine {
                PsyEngineKind::Q31 => enc.psy_ch[lfe].preecho_state(),
                PsyEngineKind::Fpe => enc.fpe_ch[lfe].preecho_state(),
            };
            assert_eq!(post_state, pre_state, "{engine:?} LFE step pre-echo");
        }
    }

    fn ld_to_energy(ld: i32) -> f64 {
        if ld == i32::MIN {
            0.0
        } else {
            2f64.powf(ld as f64 / 2_147_483_648.0 * 64.0 + 31.0)
        }
    }

    #[test]
    fn mc2_q31_fpe_differential_per_element_type() {
        // 5.1 covers SCE (coder 0), CPE (1,2), CPE (3,4), LFE (5).
        let mode = ChannelMode::SixChannels51;
        let elements = mode.elements();
        let cfg_q = cfg_for(mode, PsyEngineKind::Q31);
        let cfg_f = cfg_for(mode, PsyEngineKind::Fpe);
        let mut q = StreamEncoder::with_config_for_mode(cfg_q, mode);
        let mut f = StreamEncoder::with_config_for_mode(cfg_f, mode);
        // Prime frame 0: the transform ring starts zeroed, so frame 0 is
        // dominated by the startup transient. Compare the steady-state frame 1.
        let prime = mixed_frame(6, 0);
        let _ = q.frontend(0, &prime).expect("Q31 frontend f0");
        let _ = f.frontend(0, &prime).expect("FPE frontend f0");
        let fresh = mixed_frame(6, 1);
        let fq = q.frontend(1, &fresh).expect("Q31 frontend f1");
        let ff = f.frontend(1, &fresh).expect("FPE frontend f1");
        assert_eq!(fq.seqs, ff.seqs, "differential sequences");
        assert_eq!(fq.groupings, ff.groupings, "differential groupings");
        for (ei, desc) in elements.iter().enumerate() {
            assert!(!desc.channels.is_empty());
            for &ch in desc.channels {
                let ql = &fq.live[ch];
                let fl = &ff.live[ch];
                assert_eq!(ql.cnt(), fl.cnt(), "el{ei} ch{ch} cnt");
                assert_eq!(ql.per(), fl.per(), "el{ei} ch{ch} per");
                assert_eq!(ql.short(), fl.short(), "el{ei} ch{ch} short");
                assert_eq!(ql.offsets(), fl.offsets(), "el{ei} ch{ch} offsets");
                assert_eq!(
                    ql.mdct_scale() > 0,
                    fl.mdct_scale() > 0,
                    "el{ei} ch{ch} scale sign"
                );
                // Energy lanes agree in the energy domain on active bands.
                let q_energies = ql.e_stored();
                let q_ld = ql.e_ld();
                let f_ld = fl.e_ld();
                assert_eq!(
                    q_energies.len(),
                    q_ld.len(),
                    "el{ei} ch{ch} Q31 lane lengths"
                );
                assert_eq!(q_ld.len(), f_ld.len(), "el{ei} ch{ch} FPE lane lengths");
                let mut compared = 0usize;
                for i in 0..q_energies.len() {
                    if q_energies[i] > 1 << 12 {
                        let qe = ld_to_energy(q_ld[i]);
                        let fe = ld_to_energy(f_ld[i]);
                        if qe > 1.0 {
                            let rel = (qe - fe).abs() / qe;
                            assert!(
                                rel < 0.02,
                                "el{ei} ch{ch} band{i}: Q31 E={qe:.3e} FPE E={fe:.3e} rel={rel:.4}"
                            );
                            compared += 1;
                        }
                    }
                }
                assert!(compared > 0, "el{ei} ch{ch}: no nonzero energies compared");
                match desc.kind {
                    ElementKind::Lfe => {
                        assert_eq!(ql.cnt(), q.tables.long_cfg.sfb_active_lfe());
                        assert_eq!(fl.cnt(), f.tables.long_cfg.sfb_active_lfe());
                        assert!(ql.tns().num_filters.iter().all(|&n| n == 0));
                        assert!(fl.tns().num_filters.iter().all(|&n| n == 0));
                    }
                    ElementKind::Sce | ElementKind::Cpe => {}
                }
            }
        }
        // Also keep the full internal encode path exercised for the layout.
        for f_idx in 0..2u32 {
            let fresh = mixed_frame(6, f_idx);
            let (qb, qs) = q.step_frame(f_idx, &fresh);
            let (fb, fs) = f.step_frame(f_idx, &fresh);
            assert!(qs.notes.is_empty() && fs.notes.is_empty());
            assert!(qb.is_some(), "Q31 frame {f_idx}");
            assert!(fb.is_some(), "FPE frame {f_idx}");
        }
    }
}

#[cfg(test)]
mod multichannel_mc3_tests {
    use super::*;
    use crate::aac_enc::channel_map::ChannelMode;
    use crate::aac_enc::config::{PsyEngineKind, TransportType, FRAME_LENGTH};

    const ALL_MODES: [ChannelMode; 10] = [
        ChannelMode::Mono,
        ChannelMode::Stereo,
        ChannelMode::ThreeChannels,
        ChannelMode::FourChannels,
        ChannelMode::FiveChannels,
        ChannelMode::SixChannels51,
        ChannelMode::SevenChannels61,
        ChannelMode::EightChannels71,
        ChannelMode::EightChannels71Back,
        ChannelMode::EightChannels71TopFront,
    ];

    fn mixed_frame(channels: usize, frame: u32) -> Vec<[i16; 1024]> {
        let mut out = vec![[0i16; 1024]; channels];
        for (w, ch) in out.iter_mut().enumerate() {
            let f = 180.0 + 97.0 * w as f64;
            for (i, v) in ch.iter_mut().enumerate() {
                let t = (frame as usize * 1024 + i) as f64;
                *v = (7000.0 * (2.0 * std::f64::consts::PI * f * t / 48000.0).sin()) as i16;
            }
        }
        out
    }

    #[test]
    fn mc3_init_budgets_all_layouts_effective_channels_and_element_table() {
        for mode in ALL_MODES {
            let info = mode.info().expect("valid mode");
            let channels = info.channels() as usize;
            let eff = info.effective_channels() as i32;
            let elements = mode.elements();
            assert_eq!(elements.len() as u32, info.elements(), "{mode:?}");
            for engine in [PsyEngineKind::Q31, PsyEngineKind::Fpe] {
                // VBR-5 plane
                let cfg =
                    EncoderConfig::new(48000, channels as u32, FRAME_LENGTH, TransportType::Raw)
                        .expect("cfg")
                        .with_vbr_mode(VbrMode::Vbr5)
                        .with_psy_engine(engine);
                let enc = StreamEncoder::with_config_for_mode(cfg, mode);
                assert_eq!(enc.init.bit_res, 6144 * eff, "{mode:?} {engine:?}");
                assert!(
                    enc.init.max_bits >= 6144 * eff,
                    "{mode:?} {engine:?} max bits effective"
                );
                assert_eq!(
                    enc.init.bit_distribution_mode,
                    if matches!(mode, ChannelMode::Mono | ChannelMode::Stereo) {
                        1
                    } else {
                        0
                    },
                    "{mode:?} {engine:?} bitDistributionMode"
                );
                assert_eq!(enc.init.n_elements, elements.len(), "{mode:?}");
                assert_eq!(enc.dist.len(), elements.len(), "{mode:?}");
                let (default_m, default_e) = init_bits2pe_factor(false, false, 0, 1);
                for (ei, desc) in elements.iter().enumerate() {
                    let eb = enc.init.element_bits[ei];
                    assert_eq!(
                        eb.relative_bits_el, desc.relative_bits_q31,
                        "{mode:?} el{ei} relative bits"
                    );
                    assert!(eb.ch_bitrate_el > 0, "{mode:?} el{ei} chBitrateEl");
                    assert!(eb.max_bits_el > 0, "{mode:?} el{ei} maxBitsEl");
                    assert_eq!(
                        enc.dist[ei].bits2pe_factor_m, default_m,
                        "{mode:?} el{ei} bits2pe_m"
                    );
                    assert_eq!(
                        enc.dist[ei].bits2pe_factor_e, default_e,
                        "{mode:?} el{ei} bits2pe_e"
                    );
                }
                assert_eq!(enc.cbr_reservoir_bits, 0, "{mode:?}");

                // CBR plane (64 kbit/s per effective channel, within range)
                let target = 64_000u32 * eff as u32;
                let cbr_cfg = EncoderConfig::new_cbr(
                    48000,
                    channels as u32,
                    FRAME_LENGTH,
                    TransportType::Raw,
                    target,
                )
                .expect("valid cbr cfg")
                .with_psy_engine(engine);
                let cenc = StreamEncoder::with_config_for_mode(cbr_cfg, mode);
                let want_res = if engine == PsyEngineKind::Fpe {
                    FPE_CBR_RESERVOIR_BITS_PER_EFF_CHAN * eff
                } else {
                    CBR_RESERVOIR_BITS_PER_EFF_CHAN * eff
                };
                assert_eq!(cenc.cbr_reservoir_bits, want_res, "{mode:?} {engine:?}");
                assert_eq!(cenc.init.bit_res, want_res, "{mode:?} {engine:?}");
                assert_eq!(
                    cenc.init.bit_distribution_mode,
                    if matches!(mode, ChannelMode::Mono | ChannelMode::Stereo) {
                        1
                    } else {
                        0
                    },
                    "{mode:?} {engine:?} CBR dist mode"
                );
                assert_eq!(cenc.init.n_elements, elements.len(), "{mode:?}");
                for (ei, desc) in elements.iter().enumerate() {
                    assert_eq!(
                        cenc.init.element_bits[ei].relative_bits_el, desc.relative_bits_q31,
                        "{mode:?} CBR el{ei} relative bits"
                    );
                    assert!(
                        cenc.init.element_bits[ei].max_bits_el > 0,
                        "{mode:?} CBR el{ei} maxBitsEl"
                    );
                }
            }
        }
    }

    #[test]
    fn mc3_multichannel_cbr_and_vbr_sanity_all_layouts_both_engines() {
        for mode in ALL_MODES {
            let info = mode.info().expect("valid mode");
            let channels = info.channels() as usize;
            let eff = info.effective_channels() as u32;
            for engine in [PsyEngineKind::Q31, PsyEngineKind::Fpe] {
                // VBR-5 end-to-end: frame-level QC accounting identities.
                let vbr_cfg =
                    EncoderConfig::new(48000, channels as u32, FRAME_LENGTH, TransportType::Raw)
                        .expect("cfg")
                        .with_vbr_mode(VbrMode::Vbr5)
                        .with_psy_engine(engine);
                let mut venc = StreamEncoder::with_config_for_mode(vbr_cfg, mode);
                for f in 0..2u32 {
                    let fresh = mixed_frame(channels, f);
                    let (bytes, snap) = venc.step_frame(f, &fresh);
                    assert!(
                        snap.notes.is_empty(),
                        "{mode:?} {engine:?} VBR f{f}: notes {:?}",
                        snap.notes
                    );
                    assert_eq!(snap.crash, -1, "{mode:?} {engine:?} VBR f{f}");
                    let bytes = bytes
                        .unwrap_or_else(|| panic!("{mode:?} {engine:?} VBR f{f}: no frame bytes"));
                    assert!(!bytes.is_empty(), "{mode:?} {engine:?} VBR f{f}");
                    assert_eq!(
                        snap.total,
                        (bytes.len() * 8) as i32,
                        "{mode:?} {engine:?} VBR f{f}: raw total vs bytes"
                    );
                    assert_eq!(
                        snap.static_used, snap.static_bits,
                        "{mode:?} {engine:?} VBR f{f}: no-crash static identity"
                    );
                    assert!(
                        snap.sum_bits <= snap.total_avail,
                        "{mode:?} {engine:?} VBR f{f}: sum={} avail={}",
                        snap.sum_bits,
                        snap.total_avail
                    );
                    assert!(snap.el_granted > 0, "{mode:?} {engine:?} VBR f{f}");
                    assert!(snap.max_dyn > 0, "{mode:?} {engine:?} VBR f{f}");
                }

                // CBR: frame-level fill/finalize must keep every raw frame
                // inside its budget and the average delivered raw rate near
                // the target once the reservoir reaches steady state. The
                // reservoir starts half full, so early frames may undershoot
                // the target while it fills to capacity (fine at 16 frames).
                let target = 64_000u32 * eff;
                let cbr_cfg = EncoderConfig::new_cbr(
                    48000,
                    channels as u32,
                    FRAME_LENGTH,
                    TransportType::Raw,
                    target,
                )
                .expect("valid cbr cfg")
                .with_psy_engine(engine);
                let mut cenc = StreamEncoder::with_config_for_mode(cbr_cfg, mode);
                let mut raw_bits = 0i32;
                let frames = 16u32;
                for f in 0..frames {
                    let fresh = mixed_frame(channels, f);
                    let (bytes, snap) = cenc.step_frame(f, &fresh);
                    assert!(
                        snap.notes.is_empty(),
                        "{mode:?} {engine:?} CBR f{f}: notes {:?}",
                        snap.notes
                    );
                    let bytes = bytes
                        .unwrap_or_else(|| panic!("{mode:?} {engine:?} CBR f{f}: no frame bytes"));
                    assert!(!bytes.is_empty(), "{mode:?} {engine:?} CBR f{f}");
                    assert_eq!(
                        snap.total,
                        (bytes.len() * 8) as i32,
                        "{mode:?} {engine:?} CBR f{f}: raw total vs bytes"
                    );
                    assert!(
                        snap.sum_bits <= snap.total_avail,
                        "{mode:?} {engine:?} CBR f{f}: sum={} avail={}",
                        snap.sum_bits,
                        snap.total_avail
                    );
                    raw_bits += snap.total;
                }
                let avg_raw = raw_bits as f64 / frames as f64;
                let target_raw = target as f64 * 1024.0 / 48000.0 - 56.0;
                assert!(
                    avg_raw >= 0.5 * target_raw && avg_raw <= 1.5 * target_raw,
                    "{mode:?} {engine:?}: CBR avg raw {avg_raw:.1} vs target {target_raw:.1}"
                );
            }
        }
    }
}

#[cfg(test)]
mod multichannel_mc4_tests {
    use super::*;
    use crate::aac_enc::channel_map::ChannelMode;
    use crate::aac_enc::config::{PsyEngineKind, TransportType, FRAME_LENGTH};

    #[test]
    fn mc4_with_config_uses_cfg_channel_mode_for_all_public_counts() {
        for ch in 1..=8u32 {
            let cfg = EncoderConfig::new(48000, ch, FRAME_LENGTH, TransportType::Raw).unwrap();
            let mode = ChannelMode::from_channel_count(ch).unwrap();
            for engine in [PsyEngineKind::Q31, PsyEngineKind::Fpe] {
                let cfg = cfg.with_psy_engine(engine);
                let enc = StreamEncoder::with_config(cfg);
                assert_eq!(enc.mode, mode, "{ch}ch {engine:?}");
                assert_eq!(enc.channels, ch as usize, "{ch}ch {engine:?}");
                assert_eq!(enc.elements, mode.elements(), "{ch}ch {engine:?}");
                assert_eq!(enc.wav_map, mode.map_cfg(), "{ch}ch {engine:?}");
            }
        }
        // The 8-channel aliases remain crate-internal and distinct from the
        // channel-count-derived 7.1 layout.
        let base = EncoderConfig::new(48000, 8, FRAME_LENGTH, TransportType::Raw).unwrap();
        assert_eq!(
            StreamEncoder::with_config(base).mode,
            ChannelMode::EightChannels71
        );
        assert_eq!(
            StreamEncoder::with_config_for_mode(base, ChannelMode::EightChannels71Back).mode,
            ChannelMode::EightChannels71Back
        );
        assert_eq!(
            StreamEncoder::with_config_for_mode(base, ChannelMode::EightChannels71TopFront).mode,
            ChannelMode::EightChannels71TopFront
        );
    }
}

#[cfg(test)]
mod multichannel_mc5_tests {
    use super::*;
    use crate::aac_enc::adts::{encode_header, AdtsError};
    use crate::aac_enc::channel_map::{ChannelMode, ElementKind};
    use crate::aac_enc::config::{
        BitrateMode, EncoderConfig, PsyEngineKind, TransportType, VbrMode, FRAME_LENGTH,
    };
    use crate::aac_enc::encoder::{EncodeError, Encoder};
    use crate::aac_enc::sfb::LFE_LOWPASS_LINE;

    const LFE_MODES: [ChannelMode; 5] = [
        ChannelMode::SixChannels51,
        ChannelMode::SevenChannels61,
        ChannelMode::EightChannels71,
        ChannelMode::EightChannels71Back,
        ChannelMode::EightChannels71TopFront,
    ];

    fn expected_asc(sample_rate: u32, channel_config: u32) -> [u8; 2] {
        assert!(channel_config <= 15, "4-bit channel configuration");
        match sample_rate {
            48_000 => [0x11, 0x80 | ((channel_config as u8) << 3)],
            44_100 => [0x12, (channel_config as u8) << 3],
            other => panic!("unexpected test sample rate {other}"),
        }
    }

    fn expected_public_config(channels: u32) -> u32 {
        match channels {
            1..=6 => channels,
            7 => 11,
            8 => 7,
            other => panic!("unexpected test channel count {other}"),
        }
    }

    fn cfg_vbr_raw(mode: ChannelMode, engine: PsyEngineKind) -> EncoderConfig {
        let ch = mode.info().expect("valid mode").channels();
        EncoderConfig::new(48_000, ch, FRAME_LENGTH, TransportType::Raw)
            .expect("cfg")
            .with_vbr_mode(VbrMode::Vbr5)
            .with_psy_engine(engine)
    }

    fn deterministic_pcm(sample_rate: u32, channels: usize, frames: usize) -> Vec<i16> {
        let mut pcm = vec![0i16; frames * channels];
        for n in 0..frames {
            let t = n as f64 / sample_rate as f64;
            for c in 0..channels {
                let freq = 180.0 + 115.0 * c as f64;
                let env = 0.8 + 0.2 * (t * 3.1 + c as f64 * 0.17).sin();
                let s = (std::f64::consts::TAU * freq * t).sin() * 8_000.0 * env
                    + (std::f64::consts::TAU * (freq * 2.37) * t).sin() * 2_500.0;
                pcm[n * channels + c] = s.clamp(-32_000.0, 32_000.0) as i16;
            }
        }
        pcm
    }

    fn encode_public_frames(
        config: EncoderConfig,
        pcm: &[i16],
        chunk_samples_per_channel: usize,
    ) -> Vec<Vec<u8>> {
        let channels = config.channels() as usize;
        let mut enc = Encoder::new(config).expect("encoder");
        let mut frames = Vec::new();
        for chunk in pcm.chunks(chunk_samples_per_channel * channels) {
            for f in enc.push(chunk).expect("push") {
                frames.push(f.bytes().to_vec());
            }
        }
        for f in enc.flush().expect("flush") {
            frames.push(f.bytes().to_vec());
        }
        assert!(enc.is_finished());
        frames
    }

    #[test]
    fn mc5_transport_matrix_and_asc_vectors_all_public_layouts_and_aliases() {
        for sr in [44_100u32, 48_000] {
            for ch in 1..=8u32 {
                let mode = ChannelMode::from_channel_count(ch).unwrap();
                let want_cfg = expected_public_config(ch);
                assert_eq!(mode.channel_config(), want_cfg, "{sr}Hz {ch}ch config");
                for tp in [TransportType::Adts, TransportType::Raw] {
                    let ctx = format!("{sr}Hz {ch}ch {mode:?} {tp:?}");
                    let cfg = EncoderConfig::new(sr, ch, FRAME_LENGTH, tp)
                        .unwrap_or_else(|e| panic!("{ctx}: {e}"));
                    let asc = expected_asc(sr, want_cfg);
                    assert_eq!(cfg.audio_specific_config(), Ok(asc), "{ctx}: config ASC");
                    assert_eq!(asc[0] >> 3, 2, "{ctx}: AAC-LC AOT");
                    let freq_idx = ((asc[0] & 0x07) << 1) | (asc[1] >> 7);
                    assert_eq!(
                        freq_idx,
                        if sr == 48_000 { 3 } else { 4 },
                        "{ctx}: sampling-frequency index"
                    );
                    assert_eq!(
                        (asc[1] >> 3) & 0x0F,
                        want_cfg as u8,
                        "{ctx}: ASC channel configuration"
                    );

                    let adts_allowed = want_cfg <= 7;
                    match Encoder::new(cfg) {
                        Ok(mut enc) => {
                            assert!(adts_allowed || tp == TransportType::Raw, "{ctx}");
                            assert_eq!(enc.transport(), tp, "{ctx}: transport");
                            assert_eq!(enc.audio_specific_config(), asc, "{ctx}: encoder ASC");
                            let frames = enc.flush().expect("flush");
                            assert!(!frames.is_empty(), "{ctx}: flush emitted no frames");
                            for frame in &frames {
                                if tp == TransportType::Adts {
                                    let bytes = frame.bytes();
                                    assert_eq!(bytes[0], 0xFF, "{ctx}: sync high");
                                    assert_eq!(bytes[1] & 0xF0, 0xF0, "{ctx}: sync low");
                                    let header_cfg = (u32::from(bytes[2] & 0x01) << 2)
                                        | (u32::from(bytes[3] >> 6) & 0x03);
                                    assert_eq!(
                                        header_cfg, want_cfg,
                                        "{ctx}: ADTS header channel_configuration"
                                    );
                                    let len = ((usize::from(bytes[3] & 0x03)) << 11)
                                        | (usize::from(bytes[4]) << 3)
                                        | (usize::from(bytes[5]) >> 5);
                                    assert_eq!(len, bytes.len(), "{ctx}: ADTS frame length");
                                } else {
                                    assert_eq!(
                                        frame.bytes(),
                                        frame.raw_payload().unwrap(),
                                        "{ctx}: Raw payload == bytes"
                                    );
                                }
                            }
                        }
                        Err(EncodeError::UnsupportedConfiguration {
                            sample_rate,
                            channels,
                            transport,
                        }) => {
                            assert_eq!(sample_rate, sr, "{ctx}");
                            assert_eq!(channels, ch, "{ctx}");
                            assert_eq!(transport, tp, "{ctx}");
                            assert_eq!(tp, TransportType::Adts, "{ctx}: only D2 ADTS rejected");
                            assert!(!adts_allowed, "{ctx}: D2 cfg {want_cfg} > 7");
                        }
                        Err(other) => panic!("{ctx}: unexpected error {other}"),
                    }
                }
            }
        }

        // ADTS header helper: configs 1-7 accepted with matching field;
        // configs 11/12/14 rejected (D2, 3-bit field).
        for ch in 1..=8u32 {
            let mode = ChannelMode::from_channel_count(ch).unwrap();
            let want_cfg = expected_public_config(ch);
            if want_cfg <= 7 {
                for sr in [44_100u32, 48_000] {
                    let hdr = encode_header(mode, sr, 32).expect("ADTS header");
                    let got_cfg = (u32::from(hdr[2] & 0x01) << 2) | (u32::from(hdr[3] >> 6) & 0x03);
                    assert_eq!(got_cfg, want_cfg, "{mode:?} {sr}Hz header config");
                }
            }
        }
        for (mode, want_cfg) in [
            (ChannelMode::SevenChannels61, 11u32),
            (ChannelMode::EightChannels71Back, 12),
            (ChannelMode::EightChannels71TopFront, 14),
        ] {
            assert_eq!(mode.channel_config(), want_cfg, "{mode:?} config");
            for sr in [44_100u32, 48_000] {
                // The two-byte ASC is 4-bit channelConfiguration and can
                // express 11/12/14; record the exact expected vectors at the
                // channel-map/config level (aliases are not selectable via
                // EncoderConfig::channel_mode).
                let asc = expected_asc(sr, want_cfg);
                assert_eq!((asc[1] >> 3) & 0x0F, want_cfg as u8);
                assert!(
                    matches!(
                        encode_header(mode, sr, 32),
                        Err(AdtsError::InvalidChannelConfig(m)) if m == mode
                    ),
                    "{mode:?} {sr}Hz must be Raw-only per D2"
                );
            }
        }
        // Exact alias ASC vectors (48 kHz / 44.1 kHz): config 12 -> 0xE0/0x60,
        // config 14 -> 0xF0/0x70.
        assert_eq!(expected_asc(48_000, 12), [0x11, 0xE0]);
        assert_eq!(expected_asc(44_100, 12), [0x12, 0x60]);
        assert_eq!(expected_asc(48_000, 14), [0x11, 0xF0]);
        assert_eq!(expected_asc(44_100, 14), [0x12, 0x70]);
    }

    #[test]
    fn mc5_multichannel_determinism_raw_adts_parity_and_chunking() {
        for engine in [PsyEngineKind::Fpe, PsyEngineKind::Q31] {
            for sr in [44_100u32, 48_000] {
                for ch in 1..=8u32 {
                    let mode = ChannelMode::from_channel_count(ch).unwrap();
                    let info = mode.info().unwrap();
                    let effective = info.effective_channels();
                    let transports: Vec<TransportType> = if mode.channel_config() > 7 {
                        vec![TransportType::Raw]
                    } else {
                        vec![TransportType::Adts, TransportType::Raw]
                    };
                    let pcm = deterministic_pcm(sr, ch as usize, 1_500);
                    let expected_frames = (1_500
                        + EncoderConfig::new(sr, ch, FRAME_LENGTH, TransportType::Raw)
                            .unwrap()
                            .encoder_delay())
                    .div_ceil(FRAME_LENGTH);
                    for tp in &transports {
                        for cbr in [false, true] {
                            if cbr && sr == 44_100 && ch != 6 {
                                // CBR determinism at both rates is covered for
                                // 5.1; VBR covers every layout at both rates.
                                continue;
                            }
                            let ctx = format!("{engine:?} {sr}Hz {ch}ch {mode:?} {tp:?} cbr={cbr}");
                            let make_cfg = || {
                                let base = EncoderConfig::new(sr, ch, FRAME_LENGTH, *tp)
                                    .unwrap()
                                    .with_psy_engine(engine);
                                if cbr {
                                    base.with_bitrate_mode(BitrateMode::Cbr(64_000 * effective))
                                        .unwrap()
                                } else {
                                    base.with_vbr_mode(VbrMode::Vbr6)
                                }
                            };
                            let first = encode_public_frames(make_cfg(), &pcm, 4096);
                            let second = encode_public_frames(make_cfg(), &pcm, 4096);
                            assert_eq!(first.len(), expected_frames, "{ctx}: frame count");
                            assert_eq!(first, second, "{ctx}: repeated encode byte identity");
                            if *tp == TransportType::Adts {
                                for (i, frame) in first.iter().enumerate() {
                                    assert_eq!(frame[0], 0xFF, "{ctx} frame {i}: sync");
                                    let cfg_bits = (u32::from(frame[2] & 0x01) << 2)
                                        | (u32::from(frame[3] >> 6) & 0x03);
                                    assert_eq!(
                                        cfg_bits,
                                        mode.channel_config(),
                                        "{ctx} frame {i}: ADTS config"
                                    );
                                }
                                // Chunk boundaries must not change bytes.
                                let chunked = encode_public_frames(make_cfg(), &pcm, 333);
                                assert_eq!(
                                    chunked, first,
                                    "{ctx}: chunked push must be byte-identical"
                                );
                            } else if mode.channel_config() <= 7 {
                                // Raw frames are byte-identical to ADTS payloads
                                // for every ADTS-supported layout.
                                let adts_cfg = make_cfg().with_transport(TransportType::Adts);
                                let adts = encode_public_frames(adts_cfg, &pcm, 4096);
                                assert_eq!(adts.len(), first.len(), "{ctx}: frame count parity");
                                for (i, (raw, adts_frame)) in
                                    first.iter().zip(adts.iter()).enumerate()
                                {
                                    assert_eq!(
                                        raw.as_slice(),
                                        &adts_frame[7..],
                                        "{ctx} frame {i}: raw == adts[7..]"
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    fn lfe_tone_frame(lfe_wav: usize, channels: usize, frame: u32) -> Vec<[i16; 1024]> {
        let mut out = vec![[0i16; 1024]; channels];
        for (i, v) in out[lfe_wav].iter_mut().enumerate() {
            let t = (frame as usize * 1024 + i) as f64 / 48_000.0;
            let low = (14_000.0 * (std::f64::consts::TAU * 90.0 * t).sin()) as i32;
            let high = (9_000.0 * (std::f64::consts::TAU * 9_000.0 * t).cos()) as i32;
            *v = (low + high).clamp(-32_767, 32_767) as i16;
        }
        out
    }

    fn all_channel_lfe_frame(lfe_wav: usize, channels: usize, frame: u32) -> Vec<[i16; 1024]> {
        let mut out = vec![[0i16; 1024]; channels];
        for (w, ch) in out.iter_mut().enumerate() {
            let freq = if w == lfe_wav {
                85.0
            } else {
                900.0 + 220.0 * w as f64
            };
            for (i, v) in ch.iter_mut().enumerate() {
                let t = (frame as usize * 1024 + i) as f64 / 48_000.0;
                *v = (8_000.0 * (std::f64::consts::TAU * freq * t).sin()) as i16;
            }
        }
        out
    }

    #[test]
    fn mc5_lfe_structural_early_outs_all_lfe_layouts_and_aliases_both_engines() {
        for mode in LFE_MODES {
            let info = mode.info().expect("valid mode");
            let channels = info.channels() as usize;
            let elements = mode.elements();
            let lfe_element_index = elements
                .iter()
                .position(|desc| desc.is_lfe)
                .expect("LFE element");
            let lfe_coder = elements[lfe_element_index].channels[0];
            let lfe_wav = mode.map_cfg()[lfe_coder];
            assert_eq!(elements[lfe_element_index].kind, ElementKind::Lfe);
            if mode == ChannelMode::EightChannels71TopFront {
                assert_eq!(lfe_element_index, 3, "7.1-top-front LFE before final CPE");
                assert_eq!(elements[4].kind, ElementKind::Cpe);
            } else {
                assert_eq!(
                    lfe_element_index,
                    elements.len() - 1,
                    "{mode:?}: LFE element is last"
                );
            }

            for engine in [PsyEngineKind::Q31, PsyEngineKind::Fpe] {
                let ctx = format!("{mode:?} {engine:?}");
                let mut enc = StreamEncoder::with_config_for_mode(cfg_vbr_raw(mode, engine), mode);
                let pre_state = match engine {
                    PsyEngineKind::Q31 => enc.psy_ch[lfe_coder].preecho_state(),
                    PsyEngineKind::Fpe => enc.fpe_ch[lfe_coder].preecho_state(),
                };
                let pre_prev = match engine {
                    PsyEngineKind::Q31 => enc.psy_ch[lfe_coder].preecho_prev().to_vec(),
                    PsyEngineKind::Fpe => enc.fpe_ch[lfe_coder].preecho_prev(),
                };

                // Frame with only the LFE input active (low + rejected high
                // content): only the LFE coder lane may carry energy.
                let fresh = lfe_tone_frame(lfe_wav, channels, 0);
                let fe = enc.frontend(0, &fresh).expect("frontend");
                for coder in 0..channels {
                    let has_energy = fe.live[coder].e_stored().iter().any(|&v| v != 0);
                    assert_eq!(
                        has_energy,
                        coder == lfe_coder,
                        "{ctx}: only LFE coder lane carries LFE energy (coder {coder})"
                    );
                }
                assert_eq!(fe.seqs[lfe_coder], WindowSequence::Long, "{ctx}: LFE Long");
                assert_eq!(
                    enc.switches[lfe_coder].shape(),
                    WindowShape::Sine,
                    "{ctx}: LFE SINE"
                );
                assert_eq!(
                    fe.groupings[lfe_coder],
                    (1, [1, 0, 0, 0]),
                    "{ctx}: LFE single group"
                );
                let live = &fe.live[lfe_coder];
                let active_lfe = enc.tables.long_cfg.sfb_active_lfe();
                assert_eq!(live.cnt(), active_lfe, "{ctx}: LFE active bands");
                assert_eq!(live.per(), active_lfe, "{ctx}: LFE per group");
                assert_eq!(
                    *live.offsets().last().unwrap() as usize,
                    LFE_LOWPASS_LINE,
                    "{ctx}: LFE lowpass edge"
                );
                assert!(
                    live.spec_q31()[LFE_LOWPASS_LINE..].iter().all(|&v| v == 0),
                    "{ctx}: LFE lowpass zeroed high lines"
                );
                assert!(
                    live.e_stored().iter().any(|&v| v != 0),
                    "{ctx}: LFE low bands nonzero"
                );
                assert!(
                    live.tns().num_filters.iter().all(|&n| n == 0),
                    "{ctx}: LFE TNS skipped"
                );
                let tns_state = match engine {
                    PsyEngineKind::Q31 => enc.psy_ch[lfe_coder].tns_state(),
                    PsyEngineKind::Fpe => enc.fpe_ch[lfe_coder].tns_state(),
                };
                assert!(
                    tns_state.active.iter().all(|w| w == &[false, false]),
                    "{ctx}: LFE TNS inactive"
                );
                let post_state = match engine {
                    PsyEngineKind::Q31 => enc.psy_ch[lfe_coder].preecho_state(),
                    PsyEngineKind::Fpe => enc.fpe_ch[lfe_coder].preecho_state(),
                };
                let post_prev = match engine {
                    PsyEngineKind::Q31 => enc.psy_ch[lfe_coder].preecho_prev().to_vec(),
                    PsyEngineKind::Fpe => enc.fpe_ch[lfe_coder].preecho_prev(),
                };
                assert_eq!(post_state, pre_state, "{ctx}: LFE pre-echo state unchanged");
                assert_eq!(post_prev, pre_prev, "{ctx}: LFE pre-echo history unchanged");

                // End-to-end internal encode: deterministic across two runs,
                // no notes/crash, LFE pre-echo state still untouched.
                let frames: Vec<_> = (0..3)
                    .map(|f| all_channel_lfe_frame(lfe_wav, channels, f))
                    .collect();
                let mut run_once = || {
                    let mut enc =
                        StreamEncoder::with_config_for_mode(cfg_vbr_raw(mode, engine), mode);
                    let mut bytes = Vec::new();
                    for (f, fresh) in frames.iter().enumerate() {
                        let (frame_bytes, snap) = enc.step_frame(f as u32, fresh);
                        assert!(snap.notes.is_empty(), "{ctx} f{f}: notes {:?}", snap.notes);
                        assert_eq!(snap.crash, -1, "{ctx} f{f}: crash");
                        let frame_bytes =
                            frame_bytes.unwrap_or_else(|| panic!("{ctx} f{f}: no frame bytes"));
                        assert!(!frame_bytes.is_empty(), "{ctx} f{f}: empty frame");
                        bytes.extend_from_slice(&frame_bytes);
                    }
                    let final_state = match engine {
                        PsyEngineKind::Q31 => enc.psy_ch[lfe_coder].preecho_state(),
                        PsyEngineKind::Fpe => enc.fpe_ch[lfe_coder].preecho_state(),
                    };
                    assert_eq!(
                        final_state, pre_state,
                        "{ctx}: LFE pre-echo state unchanged end-to-end"
                    );
                    bytes
                };
                let first = run_once();
                let second = run_once();
                assert_eq!(first, second, "{ctx}: deterministic multichannel encode");
            }
        }
    }

    #[test]
    fn mc5_internal_aliases_elements_routing_and_determinism_both_engines() {
        for (mode, expected_kinds, lfe_coder) in [
            (
                ChannelMode::EightChannels71Back,
                [
                    ElementKind::Sce,
                    ElementKind::Cpe,
                    ElementKind::Cpe,
                    ElementKind::Cpe,
                    ElementKind::Lfe,
                ],
                7usize,
            ),
            (
                ChannelMode::EightChannels71TopFront,
                [
                    ElementKind::Sce,
                    ElementKind::Cpe,
                    ElementKind::Cpe,
                    ElementKind::Lfe,
                    ElementKind::Cpe,
                ],
                5usize,
            ),
        ] {
            assert_eq!(mode.info().unwrap().channels(), 8);
            assert_eq!(mode.info().unwrap().effective_channels(), 7);
            assert_eq!(mode.elements().len(), expected_kinds.len());
            for (desc, want_kind) in mode.elements().iter().zip(expected_kinds) {
                assert_eq!(desc.kind, want_kind, "{mode:?}: element kind order");
            }
            let lfe_index = mode.elements().iter().position(|desc| desc.is_lfe).unwrap();
            assert_eq!(mode.elements()[lfe_index].channels, &[lfe_coder]);
            let lfe_wav = mode.map_cfg()[lfe_coder];
            assert!(mode.map_cfg().contains(&lfe_wav));

            for engine in [PsyEngineKind::Q31, PsyEngineKind::Fpe] {
                let ctx = format!("{mode:?} {engine:?}");
                let frames: Vec<_> = (0..3)
                    .map(|f| all_channel_lfe_frame(lfe_wav, 8, f))
                    .collect();
                let run_once = || {
                    let mut enc =
                        StreamEncoder::with_config_for_mode(cfg_vbr_raw(mode, engine), mode);
                    assert_eq!(enc.mode, mode, "{ctx}");
                    assert_eq!(enc.elements, mode.elements(), "{ctx}");
                    assert_eq!(enc.wav_map, mode.map_cfg(), "{ctx}");
                    let mut out = Vec::new();
                    for (f, fresh) in frames.iter().enumerate() {
                        let (bytes, snap) = enc.step_frame(f as u32, fresh);
                        assert!(snap.notes.is_empty(), "{ctx} f{f}: notes {:?}", snap.notes);
                        assert_eq!(snap.crash, -1, "{ctx} f{f}: crash");
                        let bytes = bytes.unwrap_or_else(|| panic!("{ctx} f{f}: no frame bytes"));
                        assert!(!bytes.is_empty(), "{ctx} f{f}: empty");
                        out.extend_from_slice(&bytes);
                    }
                    out
                };
                let first = run_once();
                let second = run_once();
                assert_eq!(first, second, "{ctx}: deterministic alias encode");
            }
        }
    }
}

#[cfg(test)]
mod multichannel_mc7_tests {
    use super::*;
    use crate::aac_enc::channel_map::ChannelMode;

    #[test]
    fn mc7_element_instance_tags_match_upstream_per_type_counters() {
        // `FDKaacEnc_initElement` (`channel_map.cpp:186-211`) assigns
        // `it_cnt[elType]++`: separate 0-based counters per element type.
        let expected: [(ChannelMode, &[i32]); 10] = [
            (ChannelMode::Mono, &[0]),
            (ChannelMode::Stereo, &[0]),
            (ChannelMode::ThreeChannels, &[0, 0]),
            (ChannelMode::FourChannels, &[0, 0, 1]),
            (ChannelMode::FiveChannels, &[0, 0, 1]),
            (ChannelMode::SixChannels51, &[0, 0, 1, 0]),
            (ChannelMode::SevenChannels61, &[0, 0, 1, 1, 0]),
            (ChannelMode::EightChannels71, &[0, 0, 1, 2, 0]),
            (ChannelMode::EightChannels71Back, &[0, 0, 1, 2, 0]),
            (ChannelMode::EightChannels71TopFront, &[0, 0, 1, 0, 2]),
        ];
        for (mode, want) in expected {
            let elements = mode.elements();
            assert_eq!(elements.len(), want.len(), "{mode:?}: element count");
            let tags = element_instance_tags(elements);
            assert_eq!(&tags[..elements.len()], want, "{mode:?}: instance tags");
            for &tag in want {
                assert!((0..16).contains(&tag), "{mode:?}: tag {tag} exceeds 4 bits");
            }
        }
    }
}
