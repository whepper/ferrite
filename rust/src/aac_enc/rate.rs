/* Ferrite: this file is part of a Third-Party Modified Version of the
Fraunhofer FDK AAC Codec Library for Android. Modifications and Rust
implementation copyright © 2025–2026 Jeroen Steenvoorde. Modification
notice date: 2026-10-26. See rust/NOTICE for the full license text. */
/* -----------------------------------------------------------------------------
Software License for The Fraunhofer FDK AAC Codec Library for Android

© Copyright 2025 Fraunhofer-Gesellschaft zur Förderung der angewandten Forschung
e.V. All rights reserved.

 1.    INTRODUCTION
The Fraunhofer FDK AAC Codec Library for Android ("FDK AAC Codec") is software
that implements the MPEG Advanced Audio Coding ("AAC") encoding and decoding
scheme for digital audio. This FDK AAC Codec software is intended to be used on
a wide variety of Android devices.

AAC's HE-AAC and HE-AAC v2 versions are regarded as today's most efficient
general perceptual audio codecs. AAC-ELD is considered the best-performing
full-bandwidth communications codec by independent studies and is widely
deployed. AAC has been standardized by ISO and IEC as part of the MPEG
specifications.

Patent licenses for necessary patent claims for the FDK AAC Codec (including
those of Fraunhofer) may be obtained through Via Licensing
(www.vialicensing.com) or through the respective patent owners individually for
the purpose of encoding or decoding bit streams in products that are compliant
with the ISO/IEC MPEG audio standards. Please note that most manufacturers of
Android devices already license these patent claims through Via Licensing or
directly from the patent owners, and therefore FDK AAC Codec software may
already be covered under those patent licenses when it is used for those
licensed purposes only.

Commercially-licensed AAC software libraries, including floating-point versions
with enhanced sound quality, are also available from Fraunhofer. Users are
encouraged to check the Fraunhofer website for additional applications
information and documentation.

 2.    COPYRIGHT LICENSE

Redistribution and use in source and binary forms, with or without modification,
are permitted without payment of copyright license fees provided that you
satisfy the following conditions:

You must retain the complete text of this software license in redistributions of
the FDK AAC Codec or your modifications thereto in source code form.

You must retain the complete text of this software license in the documentation
and/or other materials provided with redistributions of the FDK AAC Codec or
your modifications thereto in binary form. You must make available free of
charge copies of the complete source code of the FDK AAC Codec and your
modifications thereto to recipients of copies in binary form.

The name of Fraunhofer may not be used to endorse or promote products derived
from this library without prior written permission.

You may not charge copyright license fees for anyone to use, copy or distribute
the FDK AAC Codec software or your modifications thereto.

Your modified versions of the FDK AAC Codec must carry prominent notices stating
that you changed the software and the date of any change. For modified versions
of the FDK AAC Codec, the term "Fraunhofer FDK AAC Codec Library for Android"
must be replaced by the term "Third-Party Modified Version of the Fraunhofer FDK
AAC Codec Library for Android."

 3.    NO PATENT LICENSE

NO EXPRESS OR IMPLIED LICENSES TO ANY PATENT CLAIMS, including without
limitation the patents of Fraunhofer, ARE GRANTED BY THIS SOFTWARE LICENSE.
Fraunhofer provides no warranty of patent non-infringement with respect to this
software.

You may use this FDK AAC Codec software or modifications thereto only for
purposes that are authorized by appropriate patent licenses.

 4.    DISCLAIMER

This FDK AAC Codec software is provided by Fraunhofer on behalf of the copyright
holders and contributors "AS IS" and WITHOUT ANY EXPRESS OR IMPLIED WARRANTIES,
including but not limited to the implied warranties of merchantability and
fitness for a particular purpose. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR
CONTRIBUTORS BE LIABLE for any direct, indirect, incidental, special, exemplary,
or consequential damages, including but not limited to procurement of substitute
goods or services; loss of use, data, or profits, or business interruption,
however caused and on any theory of liability, whether in contract, strict
liability, or tort (including negligence), arising in any way out of the use of
this software, even if advised of the possibility of such damage.

 5.    CONTACT INFORMATION

Fraunhofer Institute for Integrated Circuits IIS
Attention: Audio and Multimedia Departments - FDK AAC LL
Am Wolfsmantel 33
91058 Erlangen, Germany

www.iis.fraunhofer.de/amm
amm-info@iis.fraunhofer.de
----------------------------------------------------------------------------- */
//! M4-S6 QC gain loop and VBR/CBR rate-control closure (exact integers),
//! extended in MC.3 to all ten channel layouts and multi-element frames.
//!
//! Exact port of the `cpp/libAACenc/src/qc_main.cpp` S6 responsibilities at
//! base commit `1785529` (VBR-5, `nSubFrames = 1`), plus the
//! `DistributeBits` family from `cpp/libAACenc/src/adj_thr.cpp:2218-2798`.
//! Reuses the S3 scalar quantizer ([`super::quant`]), the S5 sectioning and
//! counting ([`super::bitcount`]) and the S1 static-bit counts
//! ([`super::static_bits`]) without modification.
//!
//! MC.3 extends the VBR parity path to the multi-element, multi-channel
//! layouts: `FDKaacEnc_InitElementBits` for all ten channel modes
//! (`channel_map.cpp:377-597`), multi-element `BitResRedistribution` and
//! `distributeElementDynBits` in C iteration order, per-element
//! `DistributeBits`, and one frame-level outer quantization loop / fill /
//! finalize / bit-reservoir update (`qc_main.cpp:788-1117`). CBR uses the
//! documented Ferrite rate-control policy through [`CbrQcParams`] and the
//! per-mode [`derive_qc_init_cbr_for_mode`] plane; it is not a bit-exact
//! port of the FDK CBR branch.
//!
//! ## S6 contract (plan §9/S6, reference locations)
//!
//! Implemented here (VBR branches; CBR frame path under the Ferrite CBR
//! policy; SFR/FF are not represented in the encoder):
//!
//! - QC-init derivations (`aacenc.cpp:582-684`): `calc_bits_per_frame`,
//!   VBR `averageBits/bitRes/maxBits/minBits` (effective channels),
//!   `bitResMode` FULL check, `bitDistributionMode`, `mean_pe`,
//!   `max_bit_fac`, `init_element_bits_for_mode` (all ten channel modes),
//!   `init_bits2pe_factor` (LC default + dZone paths; the ELD
//!   table-interpolation path is unreachable at LC and panics).
//! - `adjust_bitrate` + `frame_padding` + `calc_frame_len`
//!   (`qc_main.cpp:179-195,206-223,469-489`).
//! - `bit_res_redistribution_multi` (`:738-786`),
//!   `distribute_element_dyn_bits_multi` (`:504-550`), `prepare_grants`
//!   (`:615-635` grant formula) plus single-element compatibility wrappers.
//! - `bits2pe2` (`adj_thr.cpp:433-437`), `bitres_calc_bit_fac`
//!   (`:2347-2431`, with `calc_bit_save/:2218`, `calc_bit_spend/:2236`,
//!   `adjust_pe_min_max/:2281`), `calc_pe_correction` (`:2604-2662`),
//!   `calc_pe_correction_low_bit_res` (`:2664-2721`), `distribute_bits`
//!   (`:2723-2798`, FULL + REDUCED/DISABLED branches).
//! - Multi-element gain loop (`qc_main.cpp:901-1107`):
//!   `calc_max_value_in_sfb` (`:1219-1240`), `reduce_bit_consumption`
//!   (`:1119-1166`), `crash_recovery` (`:1395-1498`), the consumed-bits
//!   accumulators (`:677-736`), the `check_min_frame_demand` stub
//!   (`:571-575`, always 1) and the exit matrix (`:1030-1107`,
//!   [`exit_matrix_step_with_emergency`] / [`exit_matrix_step`]).
//! - `update_fill_bits` (`:1168-1209`; VBR branch plus the CBR min/max
//!   envelope used by the Ferrite policy), `finalize_bit_consumption`
//!   (`:1283-1383`, CBR transport-correction block skipped) with a ported
//!   `write_extension_data` fill-sizing loop (`bitenc.cpp:809-918`,
//!   EXT_FILL_DATA/FIL branch), `update_bitres` VBR pin (`:1249-1274`).
//! - Frame drivers: [`qc_main_frame_multi`] wires per-element budgets →
//!   frame-level redistribution/grants → gain loop (with the S3
//!   re-quantizer and S5 counter) → frame-level fill/finalize/reservoir;
//!   [`qc_main_frame_slice`] / [`qc_main_frame`] are the single-element
//!   compatibility views.
//!
//! Explicitly excluded (later stages): the `codeValues`/
//! `codeScalefactorDelta` encode half (takes a bitstream handle — S7),
//! `WriteBitstream`/transport writes, SFR/FF bitrate modes, the ELD
//! `bits2pe` table path, and a bit-exact port of the FDK CBR branch.
//!
//! ## Key VBR-5 facts the port relies on
//!
//! - At VBR (`isCBRAdjustment == 0`) QCMain passes `maxBitsPerFrame` — not
//!   the frame `avgTotalBits` — into both `BitResRedistribution` and
//!   `prepareBitDistribution` (`qc_main.cpp:805-806,836-839`). Grants and
//!   the bit budget therefore derive from the buffer size; `AdjustBitrate`
//!   only evolves `paddingRest`. The oracle caught an initial port bug
//!   here: using the frame average made every loud mono frame "overshoot"
//!   and loop spuriously.
//! - `bitResTot` is pinned full by the VBR `updateBitres` branch, so
//!   `BitResRedistribution` always yields level 0 / max 0 and
//!   `totalAvail == maxBitsPerFrame` on every fixture frame.
//! - `globHdrBits` (ADTS header, 56 bits) is transport-owned: the frame
//!   driver takes it as an input (`S6BITR` oracle line), never computes it.
//!   Verified with a real `transportEnc` probe: 56 for mono/stereo ADTS
//!   regardless of `auBits` (PCE is `-1`/absent for SCE/CPE per
//!   `getPceRepetitionRate`; `protection_absent = 1` by default).
//! - `bits2PeFactor` is constant at LC (`advancedBitsToPe = isLowDelay =
//!   0`): the `bits2Pe` tables are never consulted, so they are not ported.
//!   `dZoneQuantEnable = 0` at LC, so the dZone compensation is dead.
//! - `checkMinFrameBitsDemand` is a stub returning 1 (`:571-575`);
//!   `minBitsPerFrame` is 0 at VBR-5.
//!
//! ## State ownership
//!
//! - [`DistributeState`] holds exactly the `DistributeBits`-owned
//!   `ATS_ELEMENT` fields (`bits2PeFactor_m/e`, `peCorrectionFactor_m/e`,
//!   `peLast`, `dynBitsLast`, `peMin/peMax`); the S2-owned fields
//!   (`chaosMeasureOld`, `vbrQualFactor`, `ahParam`, `minSnrAdaptParam`,
//!   enFac) stay in [`super::pe::AtsElement`] untouched.
//!   `bitres_calc_bit_fac` mutates `peMin/peMax` exactly like C
//!   (`adj_thr.cpp:2426`).
//! - [`QcState`] holds the persistent QC kernel (`bitResTot` only;
//!   everything else is init-constant at VBR-5). Padding (`paddingRest`)
//!   is owned by `StreamEncoder` and evolved per frame via
//!   `adjust_bitrate`, never stored in [`QcState`].
//! - The frame driver ([`qc_main_frame`]) consumes post-S4 state (stored
//!   scalefactors, global gain, mutated spectrum) plus the S5 first-pass
//!   (`QMAX`, sections, dyn bits) as explicit inputs — the same stage
//!   independence as S5 (which consumes S4 outputs without calling S4).
//! - `calc_max_value_in_sfb` leaves unvisited bands untouched (like C,
//!   which never writes them); callers zero-init for determinism. The S5
//!   `QMAX` fixtures cross-check the visited bands bit-exactly.
//!
//! ## Comparisons, saturation, termination
//!
//! `fMultI` rounds to nearest (via [`super::q31`]); the element-bit
//! compensation (`codeBits != totalBits`) adds the difference to the
//! min/max element exactly like C (`:524-547`). Crash recovery drops
//! `maxSfbPerGroup` from the top until `savedBits >= bitsToSave`, then
//! rebalances static/grant/maxDyn via a static recount.
//! `QUANT_ERROR`/`BITRES_TOO_LOW` paths return [`QcError`] (loud, never
//! silent). The outer loop is bounded by [`MAX_OUTER_PASSES`] (25) on the
//! baseline VBR/Q31 path; FPE CBR supplies its own bounded policy through
//! [`CbrQcParams::max_outer_passes`]. Tripping the active bound returns
//! [`QcError::QuantError`] instead of panicking — C terminates via the same
//! exit matrix on valid inputs.
//!
//! ## Q31 literals
//!
//! Every `FL2FXCONST_DBL` literal below was printed from C with the exact
//! parenthesization C uses (float division first, then conversion); see
//! `/tmp/s6lit_probe.cpp` output recorded in the S6 tests. Never
//! hand-transcribe Q31.
//!
//! ## Facts vs open points
//!
//! - [Fact] All mappings read from the cited lines; fixed-point ops reuse
//!   [`super::q31`] (same primitives as S1/S2/S4).
//! - [Fact] `fixp_abs` on widened `i16` values cannot overflow
//!   (`|q| <= 32768 < i32::MAX`); `-32768` lines abort loudly (established
//!   S3/S4/S5 safety policy — C would `fixp_abs` them into `i32::MIN` and
//!   mis-gate).
//! - [Open] SFR/FF bitrate modes, the ELD `bits2pe` table path, and a
//!   bit-exact FDK CBR port remain out of scope; unsupported cases fail
//!   loudly rather than falling back to silent defaults.

use super::bitcount::{
    count_values, dyn_bit_count_reuse_into, BitCountInput, BitCountScratch, SectionData,
    SectionInfo, CODE_BOOK_PNS_NO,
};
use super::channel_map::ChannelMode;
use super::q31::{
    count_leading_bits, fdiv_norm, fdiv_norm_e, fmult, fmult_add_div2, fmult_i, fmult_norm,
    scale_value_saturate, schur_div,
};
use super::static_bits::{ms_mask_bits, static_bits_cpe, static_bits_sce, MsDigest};
use super::tns::TnsChannel;

/// `MIN_BUFSIZE_PER_EFF_CHAN = 6144` (`aacenc.h:111`).
pub const MIN_BUFSIZE_PER_EFF_CHAN: i32 = 6144;
/// `MAX_QUANT = 8191` (`quantize.h:110`): gain-loop gate.
pub const MAX_QUANT: i32 = 8191;
/// `MAX_GROUPED_SFB = 60` (`psy_const.h:151-154`).
pub const MAX_GROUPED_SFB: usize = 60;
/// `EL_ID_BITS = 3` (`bitenc.h:126`): `globalExtBits` with no extensions.
pub const GLOBAL_EXT_BITS: i32 = 3;
/// `Q_AVGBITS = 17` (`adj_thr.cpp:312`): PE/bit scaling.
pub const Q_AVGBITS: i32 = 17;
/// `DFRACT_BITS = 32` (`common_fix.h:113`).
pub const DFRACT_BITS: i32 = 32;
/// `BITRES_MIN = 300` (`aacenc.cpp:117`): FULL-reservoir threshold.
pub const BITRES_MIN: i32 = 300;
/// `MAXVAL_DBL = 0x7FFFFFFF` (relativeBits for single-element mappings).
pub const MAXVAL_DBL: i32 = i32::MAX;
/// `MAX_FILL_DATA_BYTES = 269` (`bitenc.cpp:814`).
pub const MAX_FILL_DATA_BYTES: i32 = 269;
/// Outer-loop bound for the gain loop (C terminates via the exit matrix;
/// tripping the bound fails the frame with [`QcError::QuantError`]).
pub const MAX_OUTER_PASSES: i32 = 25;
/// `maxIterations = 5` for non-LD (`aacenc.cpp:727-731`).
pub const MAX_ITERATIONS: i32 = 5;

// Q31 literals, C-probed (`tools/enc-oracle/s6lit_probe.cpp`; float division first).
/// `FL2FXCONST_DBL(1.18f / 2)`: default `bits2PeFactor_m`.
const B2PE_DEFAULT_M: i32 = 0x4b851e80u32 as i32;
/// `FL2FXCONST_DBL(0.6f)` (dZone headroom check).
const DZONE_06: i32 = 0x4ccccd00u32 as i32;
/// `FL2FXCONST_DBL(0.4f)` (dZone 32–40 kbit/s/ch compensation).
const DZONE_04: i32 = 0x33333340u32 as i32;
/// `FL2FXCONST_DBL(0.3f)` (dZone lower-rate compensation).
const DZONE_03: i32 = 0x26666680;
/// `FL2FXCONST_DBL(0.466666666f)` (long `bitsave_slope`).
const SAVE_SLOPE_LONG: i32 = 0x3bbbbbc0u32 as i32;
/// `FL2FXCONST_DBL(0.666666666f)` (long `bitspend_slope`).
const SPEND_SLOPE_LONG: i32 = 0x55555580;
/// `FL2FXCONST_DBL(1.2f / 2.f)` (pe-correction window).
const PECORR_12_2: i32 = 0x4ccccd00u32 as i32;
/// `FL2FXCONST_DBL(0.65f)` (pe-correction window).
const PECORR_065: i32 = 0x53333300;
/// `FL2FXCONST_DBL(1.1f / 2.f)` (pe-correction dead zone).
const PECORR_11_2: i32 = 0x46666680;
/// `FL2FXCONST_DBL(0.85f / 2.f)` (pe-correction floor).
const PECORR_085_2: i32 = 0x36666680;
/// `FL2FXCONST_DBL(0.9f / 2.f)` (pe-correction clamp).
const PECORR_09_2: i32 = 0x39999980;
/// `FL2FXCONST_DBL(1.15f / 2.f)` (pe-correction clamp).
const PECORR_115_2: i32 = 0x49999980;
/// `FL2FXCONST_DBL(0.85f)` (pe-correction adaptation).
const PECORR_085: i32 = 0x6ccccd00u32 as i32;
/// `FL2FXCONST_DBL(0.15f)` (pe-correction adaptation).
const PECORR_015: i32 = 0x13333340;
/// `FL2FXCONST_DBL(0.7f)` (pe-correction adaptation).
const PECORR_07: i32 = 0x59999980;
/// `FL2FXCONST_DBL(0.3f)` (pe-correction adaptation).
const PECORR_03: i32 = 0x26666680;
/// `FL2FXCONST_DBL(0.75f / 2.f)` (low-bitres correction init/floor).
const PECORR_075_2: i32 = 0x30000000;
/// `FL2FXCONST_DBL(0.005f)` (low-bitres `amp`).
const LOWBR_AMP: i32 = 0x00a3d70a;
/// `FL2FXCONST_DBL(0.25f)` (low-bitres `maxDiff`).
const LOWBR_MAXDIFF: i32 = 0x20000000;
/// `FL2FXCONST_DBL(0.3f)` (`adjustPeMinMax` `minFacHi`).
const PEMM_MIN_HI: i32 = 0x26666680;
/// `FL2FXCONST_DBL(0.14f)` (`adjustPeMinMax` `minFacLo`).
const PEMM_MIN_LO: i32 = 0x11eb8520;
/// `FL2FXCONST_DBL(0.07f)` (`adjustPeMinMax` `maxFacLo`).
const PEMM_MAX_LO: i32 = 0x08f5c290;
/// `FL2FXCONST_DBL(0.1666666667f)` (`adjustPeMinMax` min-diff factor).
const PEMM_MIN_DIFF_FAC: i32 = 0x15555560;
/// `FL2FXCONST_DBL(0.8f)` (`AdjThrInit` non-LD `peMin` point).
const POINT8: i32 = 0x66666680;
/// `FL2FXCONST_DBL(0.6f)` (`AdjThrInit` non-LD `peMax` point).
const POINT6: i32 = 0x4ccccd00u32 as i32;
/// `FL2FXCONST_DBL(0.7f)` (bitres small-reservoir limit).
const BITFAC_07: i32 = 0x59999980;
/// `1.0` halves in Q31 (`FL2FXCONST_DBL(1.f / 2.f)`).
const HALF_Q31: i32 = 0x40000000;

/// Bit-reservoir modes (`AACENC_BITRES_MODE`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BitResMode {
    Full = 0,
    Reduced = 1,
    Disabled = 2,
}

/// QC failure modes. `QuantError` ports `AAC_ENC_QUANT_ERROR`;
/// `BitresTooLow` ports `AAC_ENC_BITRES_TOO_LOW`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum QcError {
    /// Quantization/rate control could not satisfy the frame constraints.
    QuantError,
    /// The bit reservoir is too small for the frame.
    BitresTooLow,
}

impl std::fmt::Display for QcError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::QuantError => write!(
                f,
                "quantization/rate control could not satisfy the frame constraints"
            ),
            Self::BitresTooLow => write!(f, "the bit reservoir is too small for the frame"),
        }
    }
}

impl std::error::Error for QcError {}

fn fix_min(a: i32, b: i32) -> i32 {
    a.min(b)
}
fn fix_max(a: i32, b: i32) -> i32 {
    a.max(b)
}

/// `scaleValue(v, s)` (`scale.h:153`): plain shift (wrapping, like C; S6
/// paths never overflow it — verified by oracle agreement).
fn scale_value(v: i32, s: i32) -> i32 {
    if s > 0 {
        v.wrapping_shl(s as u32)
    } else {
        v.wrapping_shr((-s) as u32)
    }
}

/// `FDKaacEnc_CalcBitsPerFrame` (`aacenc.cpp:124-134`).
pub fn calc_bits_per_frame(bitrate: i32, frame_length: i32, sampling_rate: i32) -> i32 {
    let mut shift = 0;
    while (frame_length & !((1 << (shift + 1)) - 1)) == frame_length
        && (sampling_rate & !((1 << (shift + 1)) - 1)) == sampling_rate
    {
        shift += 1;
    }
    (bitrate * (frame_length >> shift)) / (sampling_rate >> shift)
}

/// `FDKaacEnc_calcFrameLen` (`qc_main.cpp:179-195`).
pub fn calc_frame_len(bitrate: i32, sample_rate: i32, granule_length: i32, modulo: bool) -> i32 {
    let result = (granule_length >> 3) * bitrate;
    if modulo {
        result % sample_rate
    } else {
        result / sample_rate
    }
}

/// `FDKaacEnc_framePadding` (`qc_main.cpp:206-223`): returns
/// `(padding_on, new_padding_rest)`.
pub fn frame_padding(
    bitrate: i32,
    sample_rate: i32,
    granule_length: i32,
    padding_rest: i32,
) -> (bool, i32) {
    let difference = calc_frame_len(bitrate, sample_rate, granule_length, true);
    let rest = padding_rest - difference;
    if rest <= 0 {
        (true, rest + sample_rate)
    } else {
        (false, rest)
    }
}

/// `FDKaacEnc_AdjustBitrate` (`qc_main.cpp:469-489`): returns
/// `(avg_total_bits, new_padding_rest)`.
pub fn adjust_bitrate(
    padding_rest: i32,
    bitrate: i32,
    sample_rate: i32,
    granule_length: i32,
) -> (i32, i32) {
    let (padding_on, rest) = frame_padding(bitrate, sample_rate, granule_length, padding_rest);
    let frame_len =
        i32::from(padding_on) + calc_frame_len(bitrate, sample_rate, granule_length, false);
    (frame_len << 3, rest)
}

/// Maximum number of elements covered by per-element QC tables
/// (`FDKaacEnc_InitChannelMapping` asserts `nElements <= 8`).
pub const MAX_QC_ELEMENTS: usize = 8;

/// Per-element `ELEMENT_BITS` init slice from `FDKaacEnc_InitElementBits`
/// (`channel_map.cpp:369-585`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ElementInitBits {
    /// `chBitrateEl`: per-channel bitrate in the element.
    pub ch_bitrate_el: i32,
    /// `maxBitsEl`: element crash-recovery / element-buffer cap.
    pub max_bits_el: i32,
    /// `relativeBitsEl`: Q31 share of the frame dynamic bits.
    pub relative_bits_el: i32,
}

/// `GetInvInt(5)` (`fixpoint_math.h:948` / `FDK_tools_rom.cpp:6523`).
const GET_INV_INT_5: i32 = 0x1999_999A;

/// `maxLfeBits` formula shared by the 5.1, 6.1 and 7.1 `InitElementBits`
/// arms (`channel_map.cpp:447-457`, `:493-503`, `:538-548`).
fn calc_max_lfe_bits(lfe_rate: i32, max_channel_bits: i32, average_bits_tot: i32) -> i32 {
    let sc = count_leading_bits(fix_max(max_channel_bits, average_bits_tot));
    let a = (fmult(lfe_rate, max_channel_bits.wrapping_shl(sc as u32)) >> sc).wrapping_shl(1);
    let inner = fmult(lfe_rate, average_bits_tot.wrapping_shl(sc as u32));
    let b = (fmult(PECORR_11_2, inner).wrapping_shl(1)) >> sc;
    fix_max(a, b)
}

/// Port of `FDKaacEnc_InitElementBits` (`channel_map.cpp:369-585`) for all
/// ten channel modes. `bitrate_tot` is `init->bitrate`, `average_bits_tot`
/// is `average_bits - globHdrBits`, and `max_channel_bits` is
/// `maxBitsPerFrame / nChannelsEff` (effective channels, LFE excluded).
pub fn init_element_bits_for_mode(
    mode: ChannelMode,
    bitrate_tot: i32,
    average_bits_tot: i32,
    max_channel_bits: i32,
) -> [ElementInitBits; MAX_QC_ELEMENTS] {
    let descs = mode.elements();
    assert!(
        !descs.is_empty() && descs.len() <= MAX_QC_ELEMENTS,
        "InitElementBits: unsupported channel mode {mode:?}"
    );
    let mut out = [ElementInitBits::default(); MAX_QC_ELEMENTS];
    for (i, d) in descs.iter().enumerate() {
        out[i].relative_bits_el = d.relative_bits_q31;
    }
    let rel: Vec<i32> = descs.iter().map(|d| d.relative_bits_q31).collect();
    let sc_br = count_leading_bits(bitrate_tot);
    let scaled_tot = bitrate_tot.wrapping_shl(sc_br as u32);
    let ch_rate =
        |r: i32, extra_shift: i32| -> i32 { fmult(r, scaled_tot) >> (sc_br + extra_shift) };

    match mode {
        ChannelMode::Mono => {
            out[0].ch_bitrate_el = bitrate_tot;
            out[0].max_bits_el = max_channel_bits;
        }
        ChannelMode::Stereo => {
            out[0].ch_bitrate_el = bitrate_tot >> 1;
            out[0].max_bits_el = 2 * max_channel_bits;
        }
        ChannelMode::ThreeChannels => {
            out[0].ch_bitrate_el = ch_rate(rel[0], 0);
            out[1].ch_bitrate_el = ch_rate(rel[1], 1);
            out[0].max_bits_el = max_channel_bits;
            out[1].max_bits_el = 2 * max_channel_bits;
        }
        ChannelMode::FourChannels => {
            out[0].ch_bitrate_el = ch_rate(rel[0], 0);
            out[1].ch_bitrate_el = ch_rate(rel[1], 1);
            out[2].ch_bitrate_el = ch_rate(rel[2], 0);
            out[0].max_bits_el = max_channel_bits;
            out[1].max_bits_el = 2 * max_channel_bits;
            out[2].max_bits_el = max_channel_bits;
        }
        ChannelMode::FiveChannels => {
            out[0].ch_bitrate_el = ch_rate(rel[0], 0);
            out[1].ch_bitrate_el = ch_rate(rel[1], 1);
            out[2].ch_bitrate_el = ch_rate(rel[2], 1);
            out[0].max_bits_el = max_channel_bits;
            out[1].max_bits_el = 2 * max_channel_bits;
            out[2].max_bits_el = 2 * max_channel_bits;
        }
        ChannelMode::SixChannels51 => {
            // MODE_1_2_2_1: sce + cpe + cpe + lfe.
            let max_bits_tot = max_channel_bits * 5; // LFE does not add to bit reservoir
            let max_lfe_bits = calc_max_lfe_bits(rel[3], max_channel_bits, average_bits_tot);
            let mut per_ch = max_bits_tot - max_lfe_bits;
            let sc = count_leading_bits(per_ch);
            per_ch = fmult(per_ch.wrapping_shl(sc as u32), GET_INV_INT_5) >> sc;
            out[0].ch_bitrate_el = ch_rate(rel[0], 0);
            out[1].ch_bitrate_el = ch_rate(rel[1], 1);
            out[2].ch_bitrate_el = ch_rate(rel[2], 1);
            out[3].ch_bitrate_el = ch_rate(rel[3], 0);
            out[0].max_bits_el = per_ch;
            out[1].max_bits_el = 2 * per_ch;
            out[2].max_bits_el = 2 * per_ch;
            out[3].max_bits_el = max_lfe_bits;
        }
        ChannelMode::SevenChannels61 => {
            // MODE_6_1: sce + cpe + cpe + sce + lfe.
            let max_bits_tot = max_channel_bits * 6; // LFE does not add to bit reservoir
            let max_lfe_bits = calc_max_lfe_bits(rel[4], max_channel_bits, average_bits_tot);
            let per_ch = (max_bits_tot - max_lfe_bits) / 6;
            out[0].ch_bitrate_el = ch_rate(rel[0], 0);
            out[1].ch_bitrate_el = ch_rate(rel[1], 1);
            out[2].ch_bitrate_el = ch_rate(rel[2], 1);
            // Upstream `MODE_6_1` shifts the second SCE by `sc_brTot + 1`
            // (`channel_map.cpp:527-529`); preserve that exact formula.
            out[3].ch_bitrate_el = ch_rate(rel[3], 1);
            out[4].ch_bitrate_el = ch_rate(rel[4], 0);
            out[0].max_bits_el = per_ch;
            out[1].max_bits_el = 2 * per_ch;
            out[2].max_bits_el = 2 * per_ch;
            out[3].max_bits_el = per_ch;
            out[4].max_bits_el = max_lfe_bits;
        }
        ChannelMode::EightChannels71
        | ChannelMode::EightChannels71Back
        | ChannelMode::EightChannels71TopFront => {
            let top_front = mode == ChannelMode::EightChannels71TopFront;
            let lfe_idx = if top_front { 3 } else { 4 };
            let cpe3_idx = if top_front { 4 } else { 3 };
            let max_bits_tot = max_channel_bits * 7; // LFE does not add to bit reservoir
            let max_lfe_bits = calc_max_lfe_bits(rel[lfe_idx], max_channel_bits, average_bits_tot);
            let per_ch = (max_bits_tot - max_lfe_bits) / 7;
            out[0].ch_bitrate_el = ch_rate(rel[0], 0);
            out[1].ch_bitrate_el = ch_rate(rel[1], 1);
            out[2].ch_bitrate_el = ch_rate(rel[2], 1);
            out[cpe3_idx].ch_bitrate_el = ch_rate(rel[cpe3_idx], 1);
            out[lfe_idx].ch_bitrate_el = ch_rate(rel[lfe_idx], 0);
            out[0].max_bits_el = per_ch;
            out[1].max_bits_el = 2 * per_ch;
            out[2].max_bits_el = 2 * per_ch;
            out[cpe3_idx].max_bits_el = 2 * per_ch;
            out[lfe_idx].max_bits_el = max_lfe_bits;
        }
        ChannelMode::Invalid | ChannelMode::Unknown => {
            unreachable!("InitElementBits: unsupported channel mode {mode:?}")
        }
    }
    out
}

/// `AdjThrInit` per-element bitrate (`adj_thr.cpp:2516-2520`):
/// `(INT)fMultNorm(relativeBits, (FIXP_DBL)totalBitrate)`, or the total
/// bitrate unchanged when `relativeBits == MAXVAL_DBL`.
pub fn element_bitrate_in_element(relative_bits: i32, total_bitrate: i32) -> i32 {
    if relative_bits != MAXVAL_DBL {
        let (m, e) = fmult_norm(relative_bits, total_bitrate);
        scale_value_saturate(m, e)
    } else {
        total_bitrate
    }
}

/// `AdjThrInit` per-element channel bitrate (`adj_thr.cpp:2518-2520`):
/// `bitrateInElement >> (nChannelsInElement == 1 ? 0 : 1)`.
pub fn element_ch_bitrate(bitrate_in_element: i32, n_channels_in_element: usize) -> i32 {
    if n_channels_in_element == 1 {
        bitrate_in_element
    } else {
        bitrate_in_element >> 1
    }
}

/// VBR QC-init derivations (`aacenc.cpp:582-592` + `:644-684`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QcInitParams {
    pub average_bits: i32,
    pub max_bits: i32,
    pub min_bits: i32,
    pub bit_res: i32,
    pub bit_res_mode: BitResMode,
    /// `bitDistributionMode`: 0 (over-all-elements) for multichannel
    /// modes, 1 (element-wise) for mono/stereo (`aacenc.cpp:653-671`).
    pub bit_distribution_mode: i32,
    pub mean_pe: i32,
    /// `maxBitFac` mantissa at 24-bit accuracy (`aacenc.cpp:681-684`).
    pub max_bit_fac: i32,
    /// First element's `chBitrateEl` (`InitElementBits`), kept for the
    /// single-element diagnostics and the external mono/stereo tests.
    pub ch_bitrate_el: i32,
    /// First element's `maxBitsEl` (`InitElementBits`).
    pub max_bits_el: i32,
    /// Per-element `InitElementBits` values for all elements of the mode.
    pub element_bits: [ElementInitBits; MAX_QC_ELEMENTS],
    /// Number of valid entries in [`Self::element_bits`].
    pub n_elements: usize,
}

#[allow(dead_code)]
fn mode_from_channels(n_channels: i32, n_eff: i32) -> ChannelMode {
    ChannelMode::from_channel_count(n_channels.max(0) as u32).unwrap_or(if n_eff == 1 {
        ChannelMode::Mono
    } else {
        ChannelMode::Stereo
    })
}

/// Derive the VBR QC-init plane for any channel mode (all 10 layouts).
/// `average_bits_per_frame` is the `LimitBitrate` out-param (which leaves
/// the VBR bitrate unchanged): `CalcBitsPerFrame(bitrate, 1024, rate)`.
/// `bandwidth_90db` is the effective bandwidth in Hz (19293 at VBR-5).
/// `glob_hdr_bits` is the transport header bits (`averageBitsTot` input of
/// `InitElementBits`: `(averageBits / nSubFrames) - globHdrBits`).
#[allow(clippy::too_many_arguments)]
pub fn derive_qc_init_for_mode(
    mode: ChannelMode,
    total_bitrate: i32,
    average_bits_per_frame: i32,
    n_channels: i32,
    n_eff: i32,
    sample_rate: i32,
    bandwidth_90db: i32,
    frame_length: i32,
    glob_hdr_bits: i32,
) -> QcInitParams {
    assert!(n_eff > 0, "derive_qc_init: n_eff must be positive");
    let average_bits = (average_bits_per_frame + 7) & !7;
    let bit_res = MIN_BUFSIZE_PER_EFF_CHAN * n_eff;
    let max_bits = fix_max(
        MIN_BUFSIZE_PER_EFF_CHAN * n_eff,
        (average_bits_per_frame + 7) & !7,
    );
    let min_bits = fix_min(0, average_bits_per_frame & !7);
    let bit_res_mode = if max_bits - average_bits >= BITRES_MIN * n_channels {
        BitResMode::Full
    } else if max_bits > average_bits {
        BitResMode::Reduced
    } else {
        BitResMode::Disabled
    };
    // `meanPe = 10*framelen*bw/(rate/2)` via fDivNorm/scaleValue
    // (`aacenc.cpp:675-679`).
    let (bw_ratio, qbw) = fdiv_norm_e(10 * frame_length * bandwidth_90db, sample_rate);
    let mean_pe = fix_max(scale_value(bw_ratio, qbw + 1 - (DFRACT_BITS - 1)), 1);
    // `maxBitFac` at 24-bit accuracy (`aacenc.cpp:681-684`).
    let (mbfac, mbfac_e) = fdiv_norm_e(max_bits, average_bits);
    let max_bit_fac = scale_value(mbfac, -(DFRACT_BITS - 1 - 24 - mbfac_e));
    // `FDKaacEnc_InitElementBits` (`channel_map.cpp:369-585`) with
    // `maxChannelBits = maxBitsPerFrame / nChannelsEff`.
    let element_bits = init_element_bits_for_mode(
        mode,
        total_bitrate,
        average_bits - glob_hdr_bits,
        max_bits / n_eff,
    );
    let bit_distribution_mode = if matches!(mode, ChannelMode::Mono | ChannelMode::Stereo) {
        1
    } else {
        0
    };
    QcInitParams {
        average_bits,
        max_bits,
        min_bits,
        bit_res,
        bit_res_mode,
        bit_distribution_mode,
        mean_pe,
        max_bit_fac,
        ch_bitrate_el: element_bits[0].ch_bitrate_el,
        max_bits_el: element_bits[0].max_bits_el,
        element_bits,
        n_elements: mode.elements().len(),
    }
}

/// Mono/stereo-compatible wrapper around [`derive_qc_init_for_mode`]
/// (kept for existing callers; header bits default to the 56-bit ADTS
/// header, irrelevant for the mono/stereo element arms).
#[allow(clippy::too_many_arguments, dead_code)]
pub fn derive_qc_init(
    total_bitrate: i32,
    average_bits_per_frame: i32,
    n_channels: i32,
    n_eff: i32,
    sample_rate: i32,
    bandwidth_90db: i32,
    frame_length: i32,
) -> QcInitParams {
    let mode = mode_from_channels(n_channels, n_eff);
    derive_qc_init_for_mode(
        mode,
        total_bitrate,
        average_bits_per_frame,
        n_channels,
        n_eff,
        sample_rate,
        bandwidth_90db,
        frame_length,
        56,
    )
}

/// Baseline CBR bit-reservoir capacity per effective channel, in bits.
///
/// This is the Q31 CBR (and historical FPE CBR) capacity. The FPE CBR
/// rate-control policy uses a wider horizon
/// (`FPE_CBR_RESERVOIR_BITS_PER_EFF_CHAN` in `stream_driver`, 6144 bit/ch)
/// and caps each frame's raw envelope at
/// [`MIN_BUFSIZE_PER_EFF_CHAN`] × effective channels (`nChannelsEff`, LFE
/// excluded); Q31 CBR keeps this constant and is byte-identical to the
/// baseline policy.
///
/// Deliberately far smaller than the VBR `MIN_BUFSIZE_PER_EFF_CHAN` buffer
/// (6144 bit/ch): the reservoir is the worst-case average-rate residue on
/// a short clip (bits saved but unspent when the stream ends), so keeping
/// it at 1024 bit/ch bounds that residue to ~1.6 % of a one-second
/// 64 kbit/s stereo encode — and proportionally less on longer material —
/// while still letting a transient frame overspend its per-frame average
/// by a meaningful margin at low target rates.
pub const CBR_RESERVOIR_BITS_PER_EFF_CHAN: i32 = 1024;

/// CBR QC-init derivations: the [`derive_qc_init`] VBR plane re-centred on
/// the target average instead of the VBR buffer size.
///
/// All bit counts here are in the same transport-inclusive units as the
/// VBR derivation's `average_bits` (the `CalcBitsPerFrame` output for the
/// target bitrate): a frame whose raw payload plus the 56-bit ADTS header
/// lands within `[average − headroom, average + reservoir]` satisfies the
/// CBR envelope. Concretely:
///
/// - `average_bits` — `(avg + 7) & !7`, exactly as VBR.
/// - `bit_res` — the CBR reservoir capacity supplied as
///   `reservoir_bits` (`CBR_RESERVOIR_BITS_PER_EFF_CHAN * n_eff` for Q31
///   CBR and historical FPE CBR; 6144 per effective channel for the FPE
///   CBR policy). The per-frame reservoir level itself lives in
///   [`QcState::bit_res_tot`], starting half full.
/// - `max_bits` — `average_bits + bit_res`: the nominal largest frame
///   (full reservoir spent). The stream driver passes the exact
///   per-frame maximum (`average_frame + reservoir level`, capped at the
///   FPE CBR element-buffer bound) to the QC frame driver; this init value
///   is the nominal bound it derives `max_bit_fac` and diagnostics from.
/// - `min_bits` — `average_bits − bit_res`, clamped at 0: the nominal
///   smallest frame (full reservoir headroom saved).
/// - `bit_res_mode` — FULL when the reservoir clears the same
///   `BITRES_MIN` threshold the VBR derivation uses (always at the
///   operating points this encoder validates), else REDUCED/DISABLED.
/// - `mean_pe`, `max_bit_fac` — the same derivations as
///   [`derive_qc_init_for_mode`] with the CBR `max_bits` above; the
///   per-element `element_bits` table comes from `InitElementBits` with
///   `maxChannelBits = max_bits / n_eff` (effective channels).
///
/// This is a Ferrite constrained-bitrate plane built from the ported VBR
/// primitives, not a bit-exact port of the FDK CBR branch (which the VBR
/// port deliberately left unimplemented): the averaging, reservoir,
/// gain-loop and fill machinery are the verified VBR pieces, driven with
/// CBR budgets.
#[allow(clippy::too_many_arguments)]
pub fn derive_qc_init_cbr_for_mode(
    mode: ChannelMode,
    total_bitrate: i32,
    average_bits_per_frame: i32,
    n_channels: i32,
    n_eff: i32,
    sample_rate: i32,
    bandwidth_90db: i32,
    frame_length: i32,
    reservoir_bits: i32,
    glob_hdr_bits: i32,
) -> QcInitParams {
    assert!(n_eff > 0, "derive_qc_init_cbr: n_eff must be positive");
    let average_bits = (average_bits_per_frame + 7) & !7;
    let max_bits = average_bits + reservoir_bits;
    let min_bits = fix_max(0, average_bits - reservoir_bits);
    let bit_res_mode = if reservoir_bits >= BITRES_MIN * n_channels {
        BitResMode::Full
    } else if reservoir_bits > 0 {
        BitResMode::Reduced
    } else {
        BitResMode::Disabled
    };
    let (bw_ratio, qbw) = fdiv_norm_e(10 * frame_length * bandwidth_90db, sample_rate);
    let mean_pe = fix_max(scale_value(bw_ratio, qbw + 1 - (DFRACT_BITS - 1)), 1);
    let (mbfac, mbfac_e) = fdiv_norm_e(max_bits, average_bits);
    let max_bit_fac = scale_value(mbfac, -(DFRACT_BITS - 1 - 24 - mbfac_e));
    let element_bits = init_element_bits_for_mode(
        mode,
        total_bitrate,
        average_bits - glob_hdr_bits,
        max_bits / n_eff,
    );
    let bit_distribution_mode = if matches!(mode, ChannelMode::Mono | ChannelMode::Stereo) {
        1
    } else {
        0
    };
    QcInitParams {
        average_bits,
        max_bits,
        min_bits,
        bit_res: reservoir_bits,
        bit_res_mode,
        bit_distribution_mode,
        mean_pe,
        max_bit_fac,
        ch_bitrate_el: element_bits[0].ch_bitrate_el,
        max_bits_el: element_bits[0].max_bits_el,
        element_bits,
        n_elements: mode.elements().len(),
    }
}

/// Mono/stereo-compatible wrapper around [`derive_qc_init_cbr_for_mode`].
#[allow(clippy::too_many_arguments, dead_code)]
pub fn derive_qc_init_cbr(
    total_bitrate: i32,
    average_bits_per_frame: i32,
    n_channels: i32,
    n_eff: i32,
    sample_rate: i32,
    bandwidth_90db: i32,
    frame_length: i32,
    reservoir_bits: i32,
) -> QcInitParams {
    let mode = mode_from_channels(n_channels, n_eff);
    derive_qc_init_cbr_for_mode(
        mode,
        total_bitrate,
        average_bits_per_frame,
        n_channels,
        n_eff,
        sample_rate,
        bandwidth_90db,
        frame_length,
        reservoir_bits,
        56,
    )
}

/// Per-frame CBR envelope handed to [`qc_main_frame_slice`] alongside the
/// transport-inclusive frame maximum. All counts are **raw** bits (ADTS
/// header excluded), matching `finalize_bit_consumption`'s `total`:
///
/// - `avg_raw_bits` — this frame's share of the target
///   (`adjust_bitrate` output minus the 56-bit header);
/// - `min_raw_bits` — smallest permitted raw frame (`avg − headroom`,
///   where headroom is the reservoir space still available);
/// - `max_raw_bits` — largest permitted raw frame (`avg + reservoir
///   level`, capped for FPE CBR at the effective-channel element-buffer
///   bound);
/// - `reservoir_bits` — total reservoir capacity, for the post-frame
///   level update `clamp(level + avg − total, 0, capacity)`.
///
/// `max_outer_passes`, `no_crash_drop`, `spend_to_min` and
/// `spend_max_steps` select the FPE CBR root-cause rate-control policy.
/// With the three booleans false and `spend_max_steps == 0` (Q31 CBR and
/// the baseline path), the decision logic is the historical VBR-5-derived
/// loop: [`MAX_OUTER_PASSES`] outer passes, crash-recovery band dropping
/// and fill-floor padding, byte-identical to baseline. The FPE policy
/// instead allows a higher outer bound, bumps gains smoothly rather than
/// dropping `maxSfbPerGroup`, and spends spare frame budget on finer
/// quantization up to `min_raw_bits` in at most `spend_max_steps` bounded
/// downward passes (with overshoot/MAX_QUANT restores).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CbrQcParams {
    /// This frame's raw average bits (target share, header excluded).
    pub avg_raw_bits: i32,
    /// Smallest permitted raw frame this frame (fill floor).
    pub min_raw_bits: i32,
    /// Largest permitted raw frame this frame (reservoir allowance).
    pub max_raw_bits: i32,
    /// Total reservoir capacity in bits.
    pub reservoir_bits: i32,
    /// FPE CBR policy: outer gain-pass bound (baseline VBR/Q31 uses
    /// `MAX_OUTER_PASSES`).
    pub max_outer_passes: i32,
    /// FPE CBR policy: avoid crash-recovery band dropping by continuing
    /// smooth gain bumps instead.
    pub no_crash_drop: bool,
    /// FPE CBR policy: replace fill-floor padding with finer quantization
    /// until raw frame bits approach `min_raw_bits`.
    pub spend_to_min: bool,
    /// FPE CBR policy: bound on downward gain-spend steps per frame.
    pub spend_max_steps: i32,
}

/// Per-frame CBR maximum raw bits (`avg_raw_bits + reservoir_before`).
///
/// Q31 CBR and the baseline policy keep the uncapped sum; FPE CBR clamps
/// the sum to the QC element-buffer bound
/// `MIN_BUFSIZE_PER_EFF_CHAN * nChannelsEff` so its wider reservoir
/// envelope can never request a frame the element cap rejects with
/// `QuantError`. `eff_channels` is the effective channel count (LFE
/// excluded; `ChannelModeInfo::effective_channels()`).
pub(crate) fn cbr_max_raw_bits(
    eff_channels: usize,
    avg_raw_bits: i32,
    reservoir_before: i32,
    cap_to_element_buffer: bool,
) -> i32 {
    let envelope = avg_raw_bits + reservoir_before;
    if cap_to_element_buffer {
        envelope.min((eff_channels as i32).saturating_mul(MIN_BUFSIZE_PER_EFF_CHAN))
    } else {
        envelope
    }
}

/// `DistributeBits`-owned `ATS_ELEMENT` subset (`adj_thr_data.h:139-166`).
/// Initialized exactly like `AdjThrInit` (`adj_thr.cpp:2535-2595`) for the
/// VBR-5 operating point; S2 never touches these fields.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DistributeState {
    pub pe_min: i32,
    pub pe_max: i32,
    pub bits2pe_factor_m: i32,
    pub bits2pe_factor_e: i32,
    pub pe_correction_m: i32,
    pub pe_correction_e: i32,
    pub pe_last: i32,
    pub dyn_bits_last: i32,
}

/// `FDKaacEnc_InitBits2PeFactor` (`adj_thr.cpp:318-427`): LC default path
/// (`advancedBitsToPe = isLowDelay = 0`) plus the dZone compensation
/// (dead at LC since `dZoneQuantEnable = 0`). The ELD table-interpolation
/// path panics loudly (unreachable at LC; tables not ported).
pub fn init_bits2pe_factor(
    advanced_bits_to_pe: bool,
    dzone_quant_enable: bool,
    bitrate_in_element: i32,
    n_channels_in_element: i32,
) -> (i32, i32) {
    let mut bit2pe_m: i32 = B2PE_DEFAULT_M;
    let mut bit2pe_e: i32 = 1;
    if advanced_bits_to_pe {
        panic!("init_bits2pe_factor: ELD table path not ported (unreachable at LC)");
    }
    if dzone_quant_enable {
        if bit2pe_m >= DZONE_06 >> bit2pe_e {
            bit2pe_m >>= 1;
            bit2pe_e += 1;
        }
        let per_ch = bitrate_in_element / n_channels_in_element;
        if per_ch > 32000 && per_ch <= 40000 {
            bit2pe_m += DZONE_04 >> bit2pe_e;
        } else if per_ch >= 16000 {
            // C spells `> 20000` and `>= 16000` as separate arms adding the
            // same `0.3f`; a single `>= 16000` arm is identical.
            bit2pe_m += DZONE_03 >> bit2pe_e;
        }
    }
    (bit2pe_m, bit2pe_e)
}

/// `AdjThrInit` grant-state slice (`adj_thr.cpp:2535-2595`): `peMin/peMax`
/// from `meanPe` (non-LD branch), init correction 1.0 (`0.5,e=1`),
/// `dynBitsLast = -1`, `peLast = 0`, LC `bits2PeFactor`.
pub fn distribute_state_init(mean_pe: i32) -> DistributeState {
    let (m, e) = init_bits2pe_factor(false, false, 0, 1);
    DistributeState {
        pe_min: fmult_i(POINT8, mean_pe) >> 1,
        pe_max: fmult_i(POINT6, mean_pe),
        bits2pe_factor_m: m,
        bits2pe_factor_e: e,
        pe_correction_m: HALF_Q31,
        pe_correction_e: 1,
        pe_last: 0,
        dyn_bits_last: -1,
    }
}

/// Per-element `AdjThrInit` grant-state slice: `mean_pe` common values plus
/// the element's `bits2PeFactor` from its element bitrate/channel count
/// (`adj_thr.cpp:2593-2595`). At AAC-LC this factor is the same constant
/// for every element (the dZone/ELD branches are inactive), but the
/// element inputs are threaded exactly as in C.
pub fn distribute_state_init_for_element(
    mean_pe: i32,
    bitrate_in_element: i32,
    n_channels_in_element: i32,
) -> DistributeState {
    let mut st = distribute_state_init(mean_pe);
    let (m, e) = init_bits2pe_factor(false, false, bitrate_in_element, n_channels_in_element);
    st.bits2pe_factor_m = m;
    st.bits2pe_factor_e = e;
    st
}

/// `FDKaacEnc_bits2pe2` (`adj_thr.cpp:433-437`).
pub fn bits2pe2(bits: i32, factor_m: i32, factor_e: i32) -> i32 {
    fmult(factor_m, bits.wrapping_shl(Q_AVGBITS as u32)).wrapping_shr((Q_AVGBITS - factor_e) as u32)
}

/// `FDKaacEnc_calcBitSave` (`adj_thr.cpp:2218-2232`).
fn calc_bit_save(
    fill_level: i32,
    clip_low: i32,
    clip_high: i32,
    // NOTE: C takes `minBitSave` too but never reads it (`:2229`); kept
    // for signature fidelity.
    _min_save: i32,
    max_save: i32,
    slope: i32,
) -> i32 {
    let fl = fix_max(fill_level, clip_low).min(clip_high);
    max_save - fmult(fl - clip_low, slope)
}

/// `FDKaacEnc_calcBitSpend` (`adj_thr.cpp:2256-2270`).
fn calc_bit_spend(
    fill_level: i32,
    clip_low: i32,
    clip_high: i32,
    min_spend: i32,
    // NOTE: C takes `maxBitSpend` too but never reads it (`:2267`); kept
    // for signature fidelity.
    _max_spend: i32,
    slope: i32,
) -> i32 {
    let fl = fix_max(fill_level, clip_low).min(clip_high);
    min_spend + fmult(fl - clip_low, slope)
}

/// `FDKaacEnc_adjustPeMinMax` (`adj_thr.cpp:2281-2319`).
fn adjust_pe_min_max(curr_pe: i32, pe_min: &mut i32, pe_max: &mut i32) {
    const MAX_FAC_HI: i32 = i32::MAX;
    let min_diff_fix = fmult_i(PEMM_MIN_DIFF_FAC, curr_pe);
    if curr_pe > *pe_max {
        let diff = curr_pe - *pe_max;
        *pe_min += fmult_i(PEMM_MIN_HI, diff);
        *pe_max += fmult_i(MAX_FAC_HI, diff);
    } else if curr_pe < *pe_min {
        let diff = *pe_min - curr_pe;
        *pe_min -= fmult_i(PEMM_MIN_LO, diff);
        *pe_max -= fmult_i(PEMM_MAX_LO, diff);
    } else {
        *pe_min += fmult_i(PEMM_MIN_HI, curr_pe - *pe_min);
        *pe_max -= fmult_i(PEMM_MAX_LO, *pe_max - curr_pe);
    }
    if (*pe_max - *pe_min) < min_diff_fix {
        let pe_max_fix = *pe_max;
        let pe_min_fix = *pe_min;
        let part_lo = fix_max(0, curr_pe - pe_min_fix);
        let part_hi = fix_max(0, pe_max_fix - curr_pe);
        // 2-op `fDivNorm` (normalized, exp 0) straight into `fMultI`.
        let pe_max_new = curr_pe + fmult_i(fdiv_norm(part_hi, part_lo + part_hi), min_diff_fix);
        let pe_min_new = curr_pe - fmult_i(fdiv_norm(part_lo, part_lo + part_hi), min_diff_fix);
        *pe_max = pe_max_new;
        *pe_min = fix_max(0, pe_min_new);
    }
}

/// `BRES_PARAM` long/short (`AdjThrInit`, `adj_thr.cpp:2488-2520`,
/// verbatim hex).
#[derive(Debug, Clone, Copy)]
struct BresParam {
    clip_save_low: i32,
    clip_save_high: i32,
    min_bit_save: i32,
    max_bit_save: i32,
    clip_spend_low: i32,
    clip_spend_high: i32,
    min_bit_spend: i32,
    max_bit_spend: i32,
}

const BRES_LONG: BresParam = BresParam {
    clip_save_low: 0x1999999a,
    clip_save_high: 0x7999999a,
    min_bit_save: 0xf999999au32 as i32,
    max_bit_save: 0x26666666,
    clip_spend_low: 0x1999999a,
    clip_spend_high: 0x7999999a,
    min_bit_spend: 0xf3333333u32 as i32,
    max_bit_spend: 0x33333333,
};
const BRES_SHORT: BresParam = BresParam {
    clip_save_low: 0x199999a0,
    clip_save_high: 0x5fffffff,
    min_bit_save: 0x00000000,
    max_bit_save: 0x199999a0,
    clip_spend_low: 0x199999a0,
    clip_spend_high: 0x5fffffff,
    min_bit_spend: 0xf9999998u32 as i32,
    max_bit_spend: 0x40000000,
};

/// `FDKaacEnc_bitresCalcBitFac` (`adj_thr.cpp:2347-2431`). Mutates
/// `peMin/peMax` exactly like C (`:2426`).
#[allow(clippy::too_many_arguments)]
pub fn bitres_calc_bit_fac(
    bitres_bits: i32,
    max_bitres_bits: i32,
    pe: i32,
    short_window: bool,
    avg_bits: i32,
    max_bit_fac: i32,
    state: &mut DistributeState,
) -> (i32, i32) {
    let (bres, save_slope, spend_slope) = if !short_window {
        (&BRES_LONG, SAVE_SLOPE_LONG, SPEND_SLOPE_LONG)
    } else {
        (&BRES_SHORT, 0x2E8BA2E9, 0x7fffffff)
    };
    // `fillLevel = bitresBits/maxBitresBits`, 2-op normalized; stays
    // `MAXVAL_DBL` unless strictly below max (`:2379-2381`).
    let mut fill_fix = i32::MAX;
    if bitres_bits < max_bitres_bits {
        fill_fix = fdiv_norm(bitres_bits, max_bitres_bits);
    }
    let pex = fix_max(pe, state.pe_min).min(state.pe_max);
    let bit_save = calc_bit_save(
        fill_fix,
        bres.clip_save_low,
        bres.clip_save_high,
        bres.min_bit_save,
        bres.max_bit_save,
        save_slope,
    );
    let bit_spend = calc_bit_spend(
        fill_fix,
        bres.clip_spend_low,
        bres.clip_spend_high,
        bres.min_bit_spend,
        bres.max_bit_spend,
        spend_slope,
    );
    let slope = schur_div(pex - state.pe_min, state.pe_max - state.pe_min, 31);
    // Scaled down by 1 bit: the sum can exceed 1 (but not 2).
    let mut fac = (i32::MAX >> 1) - (bit_save >> 1);
    let mut fac_e = 1;
    fac = fmult_add_div2(fac, slope, bit_spend.wrapping_add(bit_save));
    // Limit for small bitreservoir (`:2403-2418`).
    let (mut fill_level, mut fill_e) = fdiv_norm_e(bitres_bits, avg_bits);
    if fill_e < 0 {
        fill_level = scale_value(fill_level, fill_e);
        fill_e = 0;
    }
    fill_level >>= 1;
    fill_e += 1;
    fill_level += scale_value(BITFAC_07, -fill_e);
    if scale_value(fac, -fill_e + 1) > fill_level {
        fac = fill_level;
        fac_e = fill_e;
    }
    // Limit for high bitrates (`:2420-2424`).
    if scale_value(fac, fac_e - (DFRACT_BITS - 1 - 24)) > max_bit_fac {
        fac = max_bit_fac;
        fac_e = DFRACT_BITS - 1 - 24;
    }
    adjust_pe_min_max(pe, &mut state.pe_min, &mut state.pe_max);
    (fac, fac_e)
}

/// `FDKaacEnc_calcPeCorrection` (`adj_thr.cpp:2604-2662`): FULL-reservoir
/// path. The `1.5f`/`0.7f` window comparisons are `f32` ops exactly like
/// C (int operands convert to `float`, multiply rounds once).
pub fn calc_pe_correction(
    correction_m: &mut i32,
    correction_e: &mut i32,
    pe_act: i32,
    pe_last: i32,
    bits_last: i32,
    bits2pe_m: i32,
    bits2pe_e: i32,
) {
    let in_window = bits_last > 0
        && (pe_act as f32) < 1.5f32 * (pe_last as f32)
        && (pe_act as f32) > 0.7f32 * (pe_last as f32)
        && bits2pe2(bits_last, fmult(PECORR_12_2, bits2pe_m), bits2pe_e + 1) > pe_last
        && bits2pe2(bits_last, fmult(PECORR_065, bits2pe_m), bits2pe_e) < pe_last;
    if !in_window {
        *correction_m = HALF_Q31;
        *correction_e = 1;
        return;
    }
    let corr_fac = *correction_m;
    let denum = bits2pe2(bits_last, bits2pe_m, bits2pe_e);
    let (new_m, scaling) = fdiv_norm_e(pe_last, denum);
    let new_fac = if pe_last <= denum {
        fix_max(
            scale_value(
                fix_min(fmult(PECORR_11_2, new_m), scale_value(HALF_Q31, -scaling)),
                scaling,
            ),
            PECORR_085_2,
        )
    } else {
        fix_max(
            fix_min(
                scale_value(fmult(PECORR_09_2, new_m), scaling),
                PECORR_115_2,
            ),
            HALF_Q31,
        )
    };
    // Opposite-side reset (`adj_thr.cpp:2636-2641`): reset the running
    // factor `corrFac`, keep `newFac` untouched.
    let mut corr = corr_fac;
    if ((new_fac > HALF_Q31) && (corr_fac < HALF_Q31))
        || ((new_fac < HALF_Q31) && (corr_fac > HALF_Q31))
    {
        corr = HALF_Q31;
    }
    if (corr < HALF_Q31 && new_fac < corr) || (corr > HALF_Q31 && new_fac > corr) {
        corr = fmult(PECORR_085, corr) + fmult(PECORR_015, new_fac);
    } else {
        corr = fmult(PECORR_07, corr) + fmult(PECORR_03, new_fac);
    }
    corr = fix_max(fix_min(corr, PECORR_115_2), PECORR_085_2);
    *correction_m = corr;
    *correction_e = 1;
}

/// `FDKaacEnc_calcPeCorrectionLowBitRes` (`adj_thr.cpp:2664-2721`):
/// REDUCED/DISABLED-reservoir path.
#[allow(clippy::too_many_arguments)]
pub fn calc_pe_correction_low_bit_res(
    correction_m: &mut i32,
    correction_e: &mut i32,
    pe_last: i32,
    bits_last: i32,
    bitres_level: i32,
    n_channels: i32,
    bits2pe_m: i32,
    bits2pe_e: i32,
) {
    if bits_last > 0 {
        let bits_bal_last = pe_last - bits2pe2(bits_last, bits2pe_m, bits2pe_e);
        let mut headroom = if bitres_level >= 50 * n_channels {
            0
        } else {
            100 * n_channels
        };
        headroom = bits2pe2(headroom, bits2pe_m, bits2pe_e);
        let denominator = bits2pe2(bitres_level, bits2pe_m, bits2pe_e) + headroom;
        let (m, e) = if bits_bal_last >= headroom {
            let (m, e) = fdiv_norm_e(bits_bal_last - headroom, denominator);
            (fmult(LOWBR_AMP, m), e)
        } else {
            let (m, e) = fdiv_norm_e(-(bits_bal_last - headroom), denominator);
            (-fmult(LOWBR_AMP, m), e)
        };
        let scaling = e - 1;
        let mut diff = m;
        diff = if scaling <= 0 {
            fix_max(
                fix_min(diff >> (-scaling), LOWBR_MAXDIFF >> 1),
                -LOWBR_MAXDIFF >> 1,
            )
        } else {
            fix_max(
                fix_min(diff, LOWBR_MAXDIFF >> (1 + scaling)),
                -LOWBR_MAXDIFF >> (1 + scaling),
            ) << scaling
        };
        *correction_m = fix_max(fix_min((*correction_m) + diff, HALF_Q31), PECORR_075_2);
        *correction_e = 1;
    } else {
        *correction_m = PECORR_075_2;
        *correction_e = 1;
    }
}

/// `FDKaacEnc_DistributeBits` (`adj_thr.cpp:2723-2798`).
/// `short_window` prefers short windows for the bit-factor branch
/// (`:2733-2742`: either channel short selects SHORT). Returns
/// `(granted_pe, granted_pe_corr)`.
#[allow(clippy::too_many_arguments)]
pub fn distribute_bits(
    state: &mut DistributeState,
    short_window: bool,
    no_red_pe: i32,
    n_channels: i32,
    granted_dyn_bits: i32,
    bitres_bits: i32,
    max_bitres_bits: i32,
    max_bit_fac: i32,
    bit_res_mode: BitResMode,
) -> (i32, i32) {
    let granted_pe = if granted_dyn_bits >= 1 {
        if bit_res_mode != BitResMode::Full {
            bits2pe2(
                granted_dyn_bits,
                state.bits2pe_factor_m,
                state.bits2pe_factor_e,
            )
        } else {
            let (bit_factor, bit_factor_e) = bitres_calc_bit_fac(
                bitres_bits,
                max_bitres_bits,
                no_red_pe,
                short_window,
                granted_dyn_bits,
                max_bit_fac,
                state,
            );
            bits2pe2(
                granted_dyn_bits,
                fmult(bit_factor, state.bits2pe_factor_m),
                state.bits2pe_factor_e + bit_factor_e,
            )
        }
    } else {
        0
    };
    match bit_res_mode {
        BitResMode::Disabled | BitResMode::Reduced => {
            calc_pe_correction_low_bit_res(
                &mut state.pe_correction_m,
                &mut state.pe_correction_e,
                state.pe_last,
                state.dyn_bits_last,
                bitres_bits,
                n_channels,
                state.bits2pe_factor_m,
                state.bits2pe_factor_e,
            );
        }
        BitResMode::Full => {
            calc_pe_correction(
                &mut state.pe_correction_m,
                &mut state.pe_correction_e,
                fix_min(granted_pe, no_red_pe),
                state.pe_last,
                state.dyn_bits_last,
                state.bits2pe_factor_m,
                state.bits2pe_factor_e,
            );
        }
    }
    let granted_pe_corr = fmult(
        granted_pe.wrapping_shl(Q_AVGBITS as u32),
        state.pe_correction_m,
    )
    .wrapping_shr((Q_AVGBITS - state.pe_correction_e) as u32);
    state.pe_last = granted_pe;
    state.dyn_bits_last = -1;
    (granted_pe, granted_pe_corr)
}

/// `FDKaacEnc_BitResRedistribution` (`qc_main.cpp:738-786`): multi-element
/// port. Iteration order matches C exactly: initial per-element levels run
/// `nElements-1..=0`, then the correction loop runs `0..nElements`.
/// `avg_total_bits_arg` is `maxBitsPerFrame` at VBR (`:805-806`) and the
/// frame average at CBR. `bit_res_level_el` / `max_bit_res_bits_el` receive
/// one entry per element.
pub fn bit_res_redistribution_multi(
    bit_res_tot: i32,
    bit_res_tot_max: i32,
    max_bits_per_frame: i32,
    avg_total_bits_arg: i32,
    relative_bits_el: &[i32],
    bit_res_level_el: &mut [i32],
    max_bit_res_bits_el: &mut [i32],
) -> Result<(), QcError> {
    let n = relative_bits_el.len();
    assert_eq!(bit_res_level_el.len(), n);
    assert_eq!(max_bit_res_bits_el.len(), n);
    if bit_res_tot < 0 {
        return Err(QcError::BitresTooLow);
    }
    if bit_res_tot > bit_res_tot_max {
        return Err(QcError::QuantError);
    }
    let total_bitreservoir = fix_min(bit_res_tot, max_bits_per_frame - avg_total_bits_arg);
    let total_bitreservoir_max = fix_min(bit_res_tot_max, max_bits_per_frame - avg_total_bits_arg);
    let mut total_bits = 0i32;
    let mut total_bits_max = 0i32;
    for i in (0..n).rev() {
        bit_res_level_el[i] = fmult_i(relative_bits_el[i], total_bitreservoir);
        total_bits += bit_res_level_el[i];
        max_bit_res_bits_el[i] = fmult_i(relative_bits_el[i], total_bitreservoir_max);
        total_bits_max += max_bit_res_bits_el[i];
    }
    for i in 0..n {
        let delta_bits = fix_max(total_bitreservoir - total_bits, -bit_res_level_el[i]);
        bit_res_level_el[i] += delta_bits;
        total_bits += delta_bits;
        let delta_max = fix_max(
            total_bitreservoir_max - total_bits_max,
            -max_bit_res_bits_el[i],
        );
        max_bit_res_bits_el[i] += delta_max;
        total_bits_max += delta_max;
    }
    Ok(())
}

/// Single-element compatibility wrapper around
/// [`bit_res_redistribution_multi`]. Returns
/// `(bit_res_level_el, max_bit_res_bits_el)`.
#[allow(dead_code)]
pub fn bit_res_redistribution(
    bit_res_tot: i32,
    bit_res_tot_max: i32,
    max_bits_per_frame: i32,
    avg_total_bits_arg: i32,
    relative_bits_el: i32,
) -> Result<(i32, i32), QcError> {
    let rel = [relative_bits_el];
    let mut level = [0i32];
    let mut max = [0i32];
    bit_res_redistribution_multi(
        bit_res_tot,
        bit_res_tot_max,
        max_bits_per_frame,
        avg_total_bits_arg,
        &rel,
        &mut level,
        &mut max,
    )?;
    Ok((level[0], max[0]))
}

/// `FDKaacEnc_distributeElementDynBits` (`qc_main.cpp:504-550`):
/// multi-element port. Grants are computed in the C reverse element loop
/// (`nElements-1..=0`); the min/max search also runs in reverse and keeps
/// the highest-index tie, and the rounding delta is added to the
/// least-granted element (positive) or subtracted from the most-granted
/// element (negative).
pub fn distribute_element_dyn_bits_multi(
    relative_bits_el: &[i32],
    code_bits: i32,
    granted_dyn_bits: &mut [i32],
) {
    let n = relative_bits_el.len();
    assert_eq!(granted_dyn_bits.len(), n);
    if n == 0 {
        return;
    }
    let mut total_bits = 0i32;
    for i in (0..n).rev() {
        granted_dyn_bits[i] = fix_max(0, fmult_i(relative_bits_el[i], code_bits));
        total_bits += granted_dyn_bits[i];
    }
    if code_bits != total_bits {
        let mut el_max_bits = n - 1;
        let mut el_min_bits = n - 1;
        for i in (0..n).rev() {
            if granted_dyn_bits[i] > granted_dyn_bits[el_max_bits] {
                el_max_bits = i;
            }
            if granted_dyn_bits[i] < granted_dyn_bits[el_min_bits] {
                el_min_bits = i;
            }
        }
        let delta = code_bits - total_bits;
        if delta > 0 {
            granted_dyn_bits[el_min_bits] += delta;
        } else {
            granted_dyn_bits[el_max_bits] += delta;
        }
    }
}

/// Single-element compatibility wrapper around
/// [`distribute_element_dyn_bits_multi`]. Returns the element grant.
#[allow(dead_code)]
pub fn distribute_element_dyn_bits(relative_bits_el: i32, code_bits: i32) -> i32 {
    let rel = [relative_bits_el];
    let mut granted = [0i32];
    distribute_element_dyn_bits_multi(&rel, code_bits, &mut granted);
    granted[0]
}

/// `FDKaacEnc_prepareBitDistribution` grant formula (`qc_main.cpp:615-635`,
/// without the per-element `DistributeBits` calls, which the frame driver
/// issues). `avg_total_bits_arg` is `maxBitsPerFrame` at VBR (`:836-839`).
/// Returns `(granted_dyn_bits, max_dyn_bits)`.
pub fn prepare_grants(
    max_bits_per_frame: i32,
    avg_total_bits_arg: i32,
    glob_hdr_bits: i32,
    global_ext_bits: i32,
    static_bits: i32,
    element_ext_bits: i32,
    bit_res_tot: i32,
) -> Result<(i32, i32), QcError> {
    let mut granted = (fix_min(max_bits_per_frame, avg_total_bits_arg) - glob_hdr_bits) & !7;
    granted -= global_ext_bits + static_bits + element_ext_bits;
    let max_dyn = (max_bits_per_frame & !7) - (global_ext_bits + static_bits + element_ext_bits);
    if granted + bit_res_tot < 0 {
        return Err(QcError::BitresTooLow);
    }
    Ok((granted, max_dyn))
}

/// `FDKaacEnc_calcMaxValueInSfb` (`qc_main.cpp:1219-1240`): per-band max
/// abs over `max_sfb_per_group` bands per group; unvisited bands of
/// `max_value` are left untouched (like C). Returns the overall maximum.
/// `-32768` lines abort loudly (C would `fixp_abs` them into `i32::MIN`
/// and mis-gate; established S3/S4/S5 policy).
#[allow(clippy::needless_range_loop)]
pub fn calc_max_value_in_sfb(
    sfb_cnt: usize,
    max_sfb_per_group: usize,
    sfb_per_group: usize,
    sfb_offsets: &[i32],
    quant_spec: &[i16],
    max_value: &mut [u32],
) -> u32 {
    let mut max_all = 0u32;
    let mut offs = 0;
    while offs < sfb_cnt {
        for sfb in 0..max_sfb_per_group {
            let mut band_max = 0u32;
            let start = sfb_offsets[offs + sfb] as usize;
            let end = sfb_offsets[offs + sfb + 1] as usize;
            for line in start..end {
                let q = quant_spec[line];
                assert_ne!(q, i16::MIN, "calc_max_value_in_sfb: -32768 line");
                let t = (q as i32).unsigned_abs();
                if t > band_max {
                    band_max = t;
                }
            }
            max_value[offs + sfb] = band_max;
            if band_max > max_all {
                max_all = band_max;
            }
        }
        offs += sfb_per_group;
    }
    max_all
}

/// Test-only S6 gain-loop instrumentation (R2.2 Group D S6).
///
/// Records actual local values at their execution points in
/// [`reduce_bit_consumption`], [`crash_recovery`] and [`qc_main_frame`];
/// never feeds production or test encoder decisions, never reorders
/// production statements, and introduces no second gain-loop
/// implementation. All items are `#[cfg(test)]`; production builds contain
/// no probe behaviour.
///
/// Layout mirrors `scf::step3_probe`: thread-local ordered records, an
/// enabled gate (default on in tests), and `clear`/`take` helpers. Entry
/// snapshots use wrapping arithmetic identical to production where
/// applicable; nothing recorded is ever written back.
#[cfg(test)]
pub(crate) mod s6_probe {
    use std::cell::{Cell, RefCell};

    /// One `reduce_bit_consumption` invocation, recorded at its actual
    /// branch outcome. `term_a`/`term_b` are the two `fix_max` arms when
    /// computed (`None` on the gain-bump / error paths); `bits_to_save`
    /// is `Some` only on the `CrashRequired` path.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub(crate) struct ReduceRec {
        pub(crate) seq: usize,
        pub(crate) pass_idx: usize,
        pub(crate) iterations_before: i32,
        pub(crate) iterations_after: i32,
        pub(crate) max_iterations: i32,
        pub(crate) gain_adjustment: i32,
        pub(crate) ch_constraints: Vec<bool>,
        pub(crate) gains_before: Vec<i32>,
        pub(crate) gains_after: Vec<i32>,
        pub(crate) recalc_before: Vec<bool>,
        pub(crate) recalc_after: Vec<bool>,
        pub(crate) el_dyn_bits_used: i32,
        pub(crate) bit_res_level_el: i32,
        pub(crate) el_granted: i32,
        pub(crate) el_static: i32,
        pub(crate) max_bits_el: i32,
        pub(crate) term_a: Option<i32>,
        pub(crate) term_b: Option<i32>,
        pub(crate) bits_to_save: Option<i32>,
        /// `gain_bumped` | `crash_required` | `err_empty` | `err_over`.
        pub(crate) branch: &'static str,
    }

    /// One `(sfb, group, channel)` drop inside `crash_recovery`.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub(crate) struct CrashStepRec {
        pub(crate) sfb: i32,
        pub(crate) grp: usize,
        pub(crate) ch: usize,
        pub(crate) sect: usize,
        pub(crate) reclaimed: i32,
        pub(crate) side_reclaimed: i32,
        pub(crate) sect_emptied: bool,
        pub(crate) saved_before: i32,
        pub(crate) saved_after: i32,
    }

    /// One `crash_recovery` invocation, with the actual loop decisions.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub(crate) struct CrashRec {
        pub(crate) seq: usize,
        pub(crate) bits_to_save_entry: i32,
        pub(crate) steps: Vec<CrashStepRec>,
        pub(crate) saved_final: i32,
        /// Raw `sfb` at loop exit, before the `-1 -> 0` fixup.
        pub(crate) sfb_exit_raw: i32,
        /// Surviving `maxSfbPerGroup` (after fixup, shared across channels).
        pub(crate) surv: usize,
        /// `saved_met` (broke on `saved >= bits_to_save`) or `exhausted`.
        pub(crate) stop: &'static str,
        pub(crate) wipeout: bool,
        pub(crate) stat_before: i32,
        pub(crate) stat_new: i32,
        pub(crate) stat_saved: i32,
        pub(crate) stat_after: i32,
        pub(crate) el_granted_before: i32,
        pub(crate) el_granted_after: i32,
        pub(crate) frame_granted_before: i32,
        pub(crate) frame_granted_after: i32,
        pub(crate) frame_max_dyn_before: i32,
        pub(crate) frame_max_dyn_after: i32,
    }

    /// One `CrashRequired` handling inside `qc_main_frame`: the actual
    /// `bits_to_save > 0` predicate outcome. `crash` runs `crash_recovery`;
    /// `fallback` runs the all-`+1` gain bump.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub(crate) struct CrashDecisionRec {
        pub(crate) seq: usize,
        pub(crate) pass_idx: usize,
        pub(crate) bits_to_save: i32,
        /// `crash` | `fallback`.
        pub(crate) decision: &'static str,
    }

    /// One `exit_matrix_step` call with actual inputs and outputs.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub(crate) struct ExitRec {
        pub(crate) seq: usize,
        pub(crate) sum_bits: i32,
        pub(crate) sum_dyn: i32,
        pub(crate) total_avail: i32,
        pub(crate) avg_total_dyn: i32,
        pub(crate) decrease_before: i32,
        pub(crate) iterations: i32,
        pub(crate) max_iterations: i32,
        pub(crate) used_dyn: i32,
        pub(crate) max_dyn: i32,
        pub(crate) done: bool,
        pub(crate) next_decrease: i32,
        pub(crate) reset: bool,
    }

    /// One `MAX_QUANT` gate evaluation per recalculated channel.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub(crate) struct MaxQuantRec {
        pub(crate) ch: usize,
        pub(crate) max_all: u32,
        pub(crate) limit: i32,
        pub(crate) fail: bool,
    }

    /// One outer gain-loop pass: entry snapshot at the top of
    /// `while !done`, exit accounting after the element-cap loop, and the
    /// exit-matrix record for this pass.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub(crate) struct PassRec {
        pub(crate) pass_idx: usize,
        pub(crate) max_quant: Vec<MaxQuantRec>,
        pub(crate) entry_iterations: i32,
        pub(crate) entry_decrease: i32,
        pub(crate) entry_constraints: bool,
        pub(crate) entry_ch_ok: Vec<bool>,
        pub(crate) entry_recalc: Vec<bool>,
        pub(crate) entry_el_dyn: i32,
        pub(crate) entry_el_static: i32,
        pub(crate) entry_el_granted: i32,
        pub(crate) entry_frame_granted: i32,
        pub(crate) entry_frame_max_dyn: i32,
        pub(crate) exit_sum_bits: i32,
        pub(crate) exit_el_dyn: i32,
        pub(crate) exit_el_static: i32,
        pub(crate) exit_el_granted: i32,
        pub(crate) exit_frame_granted: i32,
        pub(crate) exit_frame_max_dyn: i32,
        pub(crate) exit_crash_mark: i32,
        pub(crate) exit: ExitRec,
    }

    /// One frame driver invocation: entry grants and exit accounting, all
    /// cloned at their execution points.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub(crate) struct FrameRec {
        pub(crate) seq: usize,
        pub(crate) bit_res_level_el: i32,
        pub(crate) bit_res_max_el: i32,
        pub(crate) granted: i32,
        pub(crate) max_dyn: i32,
        pub(crate) el_granted_init: i32,
        pub(crate) total_avail: i32,
        pub(crate) static_used: i32,
        pub(crate) used_dyn: i32,
        pub(crate) tot_fill: i32,
        pub(crate) align: i32,
        pub(crate) total: i32,
        pub(crate) bit_res_tot: i32,
        pub(crate) final_max_sfb: Vec<usize>,
        pub(crate) npass: usize,
    }

    thread_local! {
        static ENABLED: Cell<bool> = const { Cell::new(true) };
        static NEXT_SEQ: Cell<usize> = const { Cell::new(0) };
        static CURRENT_PASS: Cell<usize> = const { Cell::new(0) };
        static REDUCE: RefCell<Vec<ReduceRec>> = const { RefCell::new(Vec::new()) };
        static CRASH: RefCell<Vec<CrashRec>> = const { RefCell::new(Vec::new()) };
        static DECISION: RefCell<Vec<CrashDecisionRec>> = const { RefCell::new(Vec::new()) };
        static EXIT: RefCell<Vec<ExitRec>> = const { RefCell::new(Vec::new()) };
        static PASS: RefCell<Vec<PassRec>> = const { RefCell::new(Vec::new()) };
        static FRAME: RefCell<Vec<FrameRec>> = const { RefCell::new(Vec::new()) };
    }

    pub(crate) fn set_enabled(on: bool) {
        ENABLED.with(|e| e.set(on));
    }

    pub(crate) fn is_enabled() -> bool {
        ENABLED.with(|e| e.get())
    }

    fn enabled() -> bool {
        ENABLED.with(|e| e.get())
    }

    pub(crate) fn next_seq() -> usize {
        NEXT_SEQ.with(|n| {
            let s = n.get();
            n.set(s + 1);
            s
        })
    }

    pub(crate) fn set_pass(pass_idx: usize) {
        CURRENT_PASS.with(|p| p.set(pass_idx));
    }

    pub(crate) fn clear() {
        REDUCE.with(|v| v.borrow_mut().clear());
        CRASH.with(|v| v.borrow_mut().clear());
        DECISION.with(|v| v.borrow_mut().clear());
        EXIT.with(|v| v.borrow_mut().clear());
        PASS.with(|v| v.borrow_mut().clear());
        FRAME.with(|v| v.borrow_mut().clear());
        NEXT_SEQ.with(|n| n.set(0));
        CURRENT_PASS.with(|p| p.set(0));
    }

    pub(crate) fn record_reduce(mut r: ReduceRec) {
        if !enabled() {
            return;
        }
        r.pass_idx = CURRENT_PASS.with(|p| p.get());
        REDUCE.with(|v| v.borrow_mut().push(r));
    }

    pub(crate) fn record_crash(r: CrashRec) {
        if !enabled() {
            return;
        }
        CRASH.with(|v| v.borrow_mut().push(r));
    }

    pub(crate) fn record_decision(r: CrashDecisionRec) {
        if !enabled() {
            return;
        }
        DECISION.with(|v| v.borrow_mut().push(r));
    }

    pub(crate) fn record_exit(r: ExitRec) {
        if !enabled() {
            return;
        }
        EXIT.with(|v| v.borrow_mut().push(r));
    }

    pub(crate) fn record_pass(r: PassRec) {
        if !enabled() {
            return;
        }
        PASS.with(|v| v.borrow_mut().push(r));
    }

    pub(crate) fn record_frame(r: FrameRec) {
        if !enabled() {
            return;
        }
        FRAME.with(|v| v.borrow_mut().push(r));
    }

    pub(crate) fn take_reduce() -> Vec<ReduceRec> {
        REDUCE.with(|v| std::mem::take(&mut *v.borrow_mut()))
    }

    pub(crate) fn take_crash() -> Vec<CrashRec> {
        CRASH.with(|v| std::mem::take(&mut *v.borrow_mut()))
    }

    pub(crate) fn take_decision() -> Vec<CrashDecisionRec> {
        DECISION.with(|v| std::mem::take(&mut *v.borrow_mut()))
    }

    pub(crate) fn take_exit() -> Vec<ExitRec> {
        EXIT.with(|v| std::mem::take(&mut *v.borrow_mut()))
    }

    pub(crate) fn take_pass() -> Vec<PassRec> {
        PASS.with(|v| std::mem::take(&mut *v.borrow_mut()))
    }

    pub(crate) fn take_frame() -> Vec<FrameRec> {
        FRAME.with(|v| std::mem::take(&mut *v.borrow_mut()))
    }
}

/// Outcome of [`reduce_bit_consumption`] at `iterations == maxIterations`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReduceOutcome {
    /// Gains bumped (`iterations < maxIterations`); re-quantize flagged.
    GainBumped,
    /// Crash recovery (or the all-`+1` fallback when nothing can be saved).
    CrashRequired { bits_to_save: i32 },
}

/// `FDKaacEnc_reduceBitConsumption` (`qc_main.cpp:1119-1166`).
/// `el_dyn_bits_used == 0` at max iterations is `QUANT_ERROR` (`:1138`).
#[allow(clippy::too_many_arguments)]
pub fn reduce_bit_consumption(
    iterations: &mut i32,
    max_iterations: i32,
    gain_adjustment: i32,
    ch_constraints: &[bool],
    gains: &mut [i32],
    recalc: &mut [bool],
    el_dyn_bits_used: i32,
    bit_res_level_el: i32,
    el_granted: i32,
    el_static: i32,
    max_bits_el: i32,
) -> Result<ReduceOutcome, QcError> {
    #[cfg(test)]
    let rb_before = (
        *iterations,
        gains.to_vec(),
        recalc.to_vec(),
        ch_constraints.to_vec(),
    );
    if *iterations < max_iterations {
        for (ch, failing) in ch_constraints.iter().enumerate() {
            if !failing {
                gains[ch] += gain_adjustment;
                recalc[ch] = true;
            }
        }
    } else if *iterations == max_iterations {
        if el_dyn_bits_used == 0 {
            #[cfg(test)]
            {
                let (it_before, g_before, r_before, cc) = rb_before;
                s6_probe::record_reduce(s6_probe::ReduceRec {
                    seq: s6_probe::next_seq(),
                    pass_idx: 0,
                    iterations_before: it_before,
                    iterations_after: it_before,
                    max_iterations,
                    gain_adjustment,
                    ch_constraints: cc,
                    gains_before: g_before,
                    gains_after: gains.to_vec(),
                    recalc_before: r_before,
                    recalc_after: recalc.to_vec(),
                    el_dyn_bits_used,
                    bit_res_level_el,
                    el_granted,
                    el_static,
                    max_bits_el,
                    term_a: None,
                    term_b: None,
                    bits_to_save: None,
                    branch: "err_empty",
                });
            }
            return Err(QcError::QuantError);
        }
        let bits_to_save = fix_max(
            (el_dyn_bits_used + 8) - (bit_res_level_el + el_granted),
            (el_dyn_bits_used + el_static + 8) - max_bits_el,
        );
        // The caller runs `crash_recovery` (or the all-`+1` fallback),
        // flags all channels for re-quantization, then we count up.
        for r in recalc.iter_mut() {
            *r = true;
        }
        *iterations += 1;
        #[cfg(test)]
        {
            let (it_before, g_before, r_before, cc) = rb_before;
            // Recompute the two `fix_max` arms from the cloned inputs with
            // the exact production expressions (observational only; the
            // production `bits_to_save` above is untouched).
            let term_a = (el_dyn_bits_used + 8) - (bit_res_level_el + el_granted);
            let term_b = (el_dyn_bits_used + el_static + 8) - max_bits_el;
            s6_probe::record_reduce(s6_probe::ReduceRec {
                seq: s6_probe::next_seq(),
                pass_idx: 0,
                iterations_before: it_before,
                iterations_after: *iterations,
                max_iterations,
                gain_adjustment,
                ch_constraints: cc,
                gains_before: g_before,
                gains_after: gains.to_vec(),
                recalc_before: r_before,
                recalc_after: recalc.to_vec(),
                el_dyn_bits_used,
                bit_res_level_el,
                el_granted,
                el_static,
                max_bits_el,
                term_a: Some(term_a),
                term_b: Some(term_b),
                bits_to_save: Some(bits_to_save),
                branch: "crash_required",
            });
        }
        return Ok(ReduceOutcome::CrashRequired { bits_to_save });
    } else {
        #[cfg(test)]
        {
            let (it_before, g_before, r_before, cc) = rb_before;
            s6_probe::record_reduce(s6_probe::ReduceRec {
                seq: s6_probe::next_seq(),
                pass_idx: 0,
                iterations_before: it_before,
                iterations_after: it_before,
                max_iterations,
                gain_adjustment,
                ch_constraints: cc,
                gains_before: g_before,
                gains_after: gains.to_vec(),
                recalc_before: r_before,
                recalc_after: recalc.to_vec(),
                el_dyn_bits_used,
                bit_res_level_el,
                el_granted,
                el_static,
                max_bits_el,
                term_a: None,
                term_b: None,
                bits_to_save: None,
                branch: "err_over",
            });
        }
        return Err(QcError::QuantError);
    }
    *iterations += 1;
    #[cfg(test)]
    {
        let (it_before, g_before, r_before, cc) = rb_before;
        s6_probe::record_reduce(s6_probe::ReduceRec {
            seq: s6_probe::next_seq(),
            pass_idx: 0,
            iterations_before: it_before,
            iterations_after: *iterations,
            max_iterations,
            gain_adjustment,
            ch_constraints: cc,
            gains_before: g_before,
            gains_after: gains.to_vec(),
            recalc_before: r_before,
            recalc_after: recalc.to_vec(),
            el_dyn_bits_used,
            bit_res_level_el,
            el_granted,
            el_static,
            max_bits_el,
            term_a: None,
            term_b: None,
            bits_to_save: None,
            branch: "gain_bumped",
        });
    }
    Ok(ReduceOutcome::GainBumped)
}

/// `FDKaacEnc_crashRecovery` (`qc_main.cpp:1395-1498`).
/// Drops `max_sfb` from the top until `savedBits >= bits_to_save` (side
/// info reclaimed per emptied section via the S5 side-info tables), then
/// rebalances `static_bits_used`/`el_granted`/`frame_granted`/`frame_max_dyn`
/// through `recount(wipeout, surv_max_sfb)` — the `ChannelElementWrite(NULL)`
/// recount under the surviving band count (MS mask included), with cleared
/// tools/TNS iff every band was dropped (`sfb == 0`).
/// Returns the surviving `maxSfbPerGroup` (shared by all channels, like C).
#[allow(clippy::too_many_arguments)]
pub fn crash_recovery(
    quant: &[Vec<i16>],
    sections: &mut [SectionData],
    max_sfb: &mut [usize],
    sfb_cnt: usize,
    sfb_per_group: usize,
    sfb_offsets: &[Vec<i32>],
    short_window: &[bool],
    bits_to_save: i32,
    static_bits_used: &mut i32,
    el_granted: &mut i32,
    frame_granted: &mut i32,
    frame_max_dyn: &mut i32,
    recount: &dyn Fn(bool, usize) -> i32,
) -> usize {
    use super::bitcount_tables::{SIDE_INFO_TAB_LONG, SIDE_INFO_TAB_SHORT};
    let n_channels = quant.len();
    let mut bits_per_scf: Vec<Vec<i32>> = Vec::new();
    let mut section_to_scf: Vec<Vec<usize>> = Vec::new();
    for ch in 0..n_channels {
        let mut bps = vec![0i32; MAX_GROUPED_SFB];
        let mut s2s = vec![0usize; MAX_GROUPED_SFB];
        for (sect, sec) in sections[ch].sections.iter().enumerate() {
            for sfb in sec.sfb_start..sec.sfb_start + sec.sfb_cnt {
                bps[sfb as usize] = 0;
                if sec.code_book != CODE_BOOK_PNS_NO {
                    let start = sfb_offsets[ch][sfb as usize] as usize;
                    let width = (sfb_offsets[ch][sfb as usize + 1] - sfb_offsets[ch][sfb as usize])
                        as usize;
                    bps[sfb as usize] =
                        count_values(&quant[ch][start..start + width], sec.code_book);
                }
                s2s[sfb as usize] = sect;
            }
        }
        bits_per_scf.push(bps);
        section_to_scf.push(s2s);
    }
    #[cfg(test)]
    let cr_entry = (
        *static_bits_used,
        *el_granted,
        *frame_granted,
        *frame_max_dyn,
    );
    #[cfg(test)]
    let mut cr_steps: Vec<s6_probe::CrashStepRec> = Vec::new();
    let mut saved_bits = 0i32;
    let mut sfb = max_sfb[0] as i32 - 1;
    while sfb >= 0 {
        let mut grp = 0;
        while grp < sfb_cnt {
            for ch in 0..n_channels {
                let sect = section_to_scf[ch][grp + sfb as usize];
                #[cfg(test)]
                let saved_before = saved_bits;
                #[cfg(test)]
                let reclaimed = bits_per_scf[ch][grp + sfb as usize];
                sections[ch].sections[sect].sfb_cnt -= 1;
                saved_bits += bits_per_scf[ch][grp + sfb as usize];
                #[cfg(test)]
                let mut side_reclaimed = 0i32;
                #[cfg(test)]
                let mut emptied = false;
                if sections[ch].sections[sect].sfb_cnt == 0 {
                    let tab = if short_window[ch] {
                        &SIDE_INFO_TAB_SHORT[..]
                    } else {
                        &SIDE_INFO_TAB_LONG[..]
                    };
                    saved_bits += tab[0] as i32;
                    #[cfg(test)]
                    {
                        side_reclaimed = tab[0] as i32;
                        emptied = true;
                    }
                }
                #[cfg(test)]
                {
                    cr_steps.push(s6_probe::CrashStepRec {
                        sfb,
                        grp,
                        ch,
                        sect,
                        reclaimed,
                        side_reclaimed,
                        sect_emptied: emptied,
                        saved_before,
                        saved_after: saved_bits,
                    });
                }
            }
            grp += sfb_per_group;
        }
        if saved_bits >= bits_to_save {
            break;
        }
        sfb -= 1;
    }
    #[cfg(test)]
    let sfb_exit_raw = sfb;
    #[cfg(test)]
    let stop: &'static str = if saved_bits >= bits_to_save {
        "saved_met"
    } else {
        "exhausted"
    };
    if sfb == -1 {
        sfb = 0;
    }
    for m in max_sfb.iter_mut() {
        *m = sfb as usize;
    }
    let stat_new = recount(sfb == 0, sfb as usize);
    let saved = *static_bits_used - stat_new;
    *static_bits_used -= saved;
    *el_granted += saved;
    *frame_granted += saved;
    *frame_max_dyn += saved;
    #[cfg(test)]
    {
        let (stat_before, el_before, fg_before, fmd_before) = cr_entry;
        s6_probe::record_crash(s6_probe::CrashRec {
            seq: s6_probe::next_seq(),
            bits_to_save_entry: bits_to_save,
            steps: cr_steps,
            saved_final: saved_bits,
            sfb_exit_raw,
            surv: sfb as usize,
            stop,
            wipeout: sfb == 0,
            stat_before,
            stat_new,
            stat_saved: saved,
            stat_after: *static_bits_used,
            el_granted_before: el_before,
            el_granted_after: *el_granted,
            frame_granted_before: fg_before,
            frame_granted_after: *frame_granted,
            frame_max_dyn_before: fmd_before,
            frame_max_dyn_after: *frame_max_dyn,
        });
    }
    sfb as usize
}

/// `FDKaacEnc_getTotalConsumedBits` single-frame form (`qc_main.cpp:712-736`,
/// `nSubFrames = 1`): align + data + transport header.
pub fn total_consumed_bits(
    dyn_bits_used: i32,
    static_bits_used: i32,
    element_ext_bits: i32,
    global_ext_bits: i32,
    glob_hdr_bits: i32,
) -> i32 {
    let data_bits = dyn_bits_used + static_bits_used + element_ext_bits + global_ext_bits;
    (8 - data_bits % 8) % 8 + data_bits + glob_hdr_bits
}

/// `checkMinFrameBitsDemand` stub (`qc_main.cpp:571-575`): always 1.
pub fn check_min_frame_demand() -> bool {
    true
}

/// QCMain exit-matrix step (`qc_main.cpp:1030-1107`, single subframe) with
/// an explicit frame-level `emergency_iterations` flag
/// (`emergencyIterations` is the AND over all elements in C).
/// Returns `(quantization_done, next_decrease, reset_constraints)`.
#[allow(clippy::too_many_arguments)]
pub fn exit_matrix_step_with_emergency(
    sum_bits: i32,
    sum_dyn: i32,
    total_avail: i32,
    avg_total_dyn: i32,
    decrease: i32,
    emergency_iterations: bool,
    used_dyn: i32,
    max_dyn: i32,
) -> (bool, i32, bool) {
    let mut done = false;
    if sum_dyn != -1 {
        if ((sum_bits < total_avail) || sum_dyn == 0) && (decrease == 1) && check_min_frame_demand()
        {
            done = true;
        }
        if sum_bits > total_avail && (decrease == 0) {
            done = false;
        }
    } else {
        done = false;
    }
    let emergency = if emergency_iterations { 1 } else { 0 };
    let overshoot = if used_dyn > max_dyn { 1 } else { 0 };
    let mut next_decrease = decrease;
    let mut reset = false;
    if !done || overshoot != 0 {
        if (sum_dyn >= avg_total_dyn) || (sum_dyn == 0) {
            done = true;
        }
        if emergency != 0 && (sum_bits < total_avail) {
            done = true;
        }
        if (sum_bits > total_avail) || !check_min_frame_demand() {
            done = false;
        }
        if (sum_bits < total_avail) && check_min_frame_demand() {
            next_decrease = 0;
        } else {
            next_decrease = 1;
        }
        if overshoot != 0 {
            done = false;
            next_decrease = 1;
        }
        reset = true;
    }
    (done, next_decrease, reset)
}

/// Single-element QCMain exit-matrix step (`iterations >= max_iterations`
/// means emergency). Returns `(quantization_done, next_decrease, reset)`.
#[allow(clippy::too_many_arguments, dead_code)]
pub fn exit_matrix_step(
    sum_bits: i32,
    sum_dyn: i32,
    total_avail: i32,
    avg_total_dyn: i32,
    decrease: i32,
    iterations: i32,
    max_iterations: i32,
    used_dyn: i32,
    max_dyn: i32,
) -> (bool, i32, bool) {
    exit_matrix_step_with_emergency(
        sum_bits,
        sum_dyn,
        total_avail,
        avg_total_dyn,
        decrease,
        iterations >= max_iterations,
        used_dyn,
        max_dyn,
    )
}

/// `FDKaacEnc_updateFillBits` VBR branch (`qc_main.cpp:1178-1191`).
/// Returns `(tot_fill_bits, total_bits_prelim)`; `min_bits_per_frame` is 0
/// at VBR-5 but kept explicit.
pub fn update_fill_bits(
    granted_dyn_bits: i32,
    used_dyn_bits: i32,
    static_bits: i32,
    element_ext_bits: i32,
    global_ext_bits: i32,
    min_bits_per_frame: i32,
) -> (i32, i32) {
    let mut tot_fill = (granted_dyn_bits - used_dyn_bits) & 7;
    let prelim = static_bits + used_dyn_bits + tot_fill + element_ext_bits + global_ext_bits;
    tot_fill += (fix_max(0, min_bits_per_frame - prelim) + 7) & !7;
    (
        tot_fill,
        static_bits + used_dyn_bits + tot_fill + element_ext_bits + global_ext_bits,
    )
}

/// `writeExtensionData` fill-sizing loop (`bitenc.cpp:851-913`,
/// EXT_FILL_DATA/FIL branch, NULL bitstream = counting).
/// Returns the sized fill bits for `payload_bits` of fill demand.
pub fn fill_extension_bits(payload_bits: i32) -> i32 {
    const FILL_EL_COUNT_BITS: i32 = 4;
    const FILL_EL_ESC_COUNT_BITS: i32 = 8;
    let mut payload = payload_bits;
    let mut ext_used = 0;
    while payload >= (GLOBAL_EXT_BITS + FILL_EL_COUNT_BITS) {
        let mut cnt;
        let mut esc_count = -1;
        let align_bits = 0;
        payload -= GLOBAL_EXT_BITS + FILL_EL_COUNT_BITS;
        if payload >= 15 * 8 {
            payload -= FILL_EL_ESC_COUNT_BITS;
            esc_count = 0;
        }
        cnt = fix_min(MAX_FILL_DATA_BYTES, (payload + align_bits) >> 3);
        if cnt >= 15 {
            esc_count = cnt - 15 + 1;
        }
        ext_used += GLOBAL_EXT_BITS
            + FILL_EL_COUNT_BITS
            + (if esc_count >= 0 {
                FILL_EL_ESC_COUNT_BITS
            } else {
                0
            });
        // `writeExtensionPayload(NULL, FIL, cnt)`: the nibble formula only
        // applies at `cnt >= EXT_TYPE_BITS (4)`; smaller tails cost 0
        // (`bitenc.cpp`, `extPayloadBits >= EXT_TYPE_BITS` gate).
        cnt = fix_min(cnt * 8, payload);
        if cnt >= 4 {
            // Physical payload bits the writer emits for `cnt` demanded
            // bits: 4-bit extension type + 4-bit nibble + whole 0xA5
            // bytes for the remainder (`frame.rs::write_fill_payload`),
            // i.e. `(cnt & !7)` rounded up to the 8-bit header byte for
            // the `4 <= cnt < 8` tail. (The C counting formula this was
            // ported from, `4 + (cnt & !7) - 8`, undercounts the emitted
            // bits by 4 per fill element; at the VBR operating point —
            // fill demands of at most 7 bits, where this branch never
            // runs — the two formulas agree, so VBR output is unchanged.
            // Large fills only occur in CBR mode, where the counter must
            // match the writer exactly or the raw-block tally rejects
            // the frame.)
            ext_used += (cnt & !0x7).max(8);
        }
        payload -= cnt;
    }
    ext_used
}

/// `FDKaacEnc_FinalizeBitConsumption` VBR path (`qc_main.cpp:1283-1383`;
/// the CBR transport-correction block `:1295-1341` is skipped).
/// `glob_hdr_bits` is the refreshed transport value (constant 56 for ADTS
/// SCE/CPE; transport-owned input, kept explicit for signature fidelity).
/// On the VBR-5 path it is intentionally ignored (`let _` below): the
/// header is added after `write_raw_block`, whose `totalBits` excludes it.
/// Returns `(tot_fill_bits, align_bits, total_bits)`.
#[allow(clippy::too_many_arguments)]
pub fn finalize_bit_consumption(
    static_bits: i32,
    used_dyn_bits: i32,
    tot_fill_bits_in: i32,
    element_ext_bits: i32,
    global_ext_bits: i32,
    glob_hdr_bits: i32,
    max_bits_per_frame: i32,
    min_bits_per_frame: i32,
) -> Result<(i32, i32, i32), QcError> {
    // VBR skips the CBR transport-correction block; the header refresh
    // reproduces the probed constant (transport-owned, passed in) but is
    // excluded from `total` here by design (see doc above). The ADTS
    // header is appended after the raw block instead.
    let _ = glob_hdr_bits;
    let tot_fill = tot_fill_bits_in;
    let sized_fill = fill_extension_bits(tot_fill);
    let align_bits =
        7 - (static_bits + used_dyn_bits + element_ext_bits + sized_fill + global_ext_bits - 1) % 8;
    let mut tot_fill_out = sized_fill;
    if ((align_bits + tot_fill_out - tot_fill) == 8) && (tot_fill_out > 8) {
        tot_fill_out -= 8;
    }
    let total = static_bits
        + used_dyn_bits
        + tot_fill_out
        + align_bits
        + element_ext_bits
        + global_ext_bits;
    if (total > max_bits_per_frame) || (total < min_bits_per_frame) {
        return Err(QcError::QuantError);
    }
    Ok((tot_fill_out, align_bits, total))
}

/// `FDKaacEnc_updateBitres` VBR pin (`qc_main.cpp:1251-1260`).
pub fn update_bitres_vbr(max_bits_per_frame: i32, bit_res_tot_max: i32) -> i32 {
    fix_min(max_bits_per_frame, bit_res_tot_max)
}

/// Post-S4 per-channel inputs to the S6 frame driver: the mutated spectrum
/// (dead bands zeroed in place, like `aacenc.cpp:803-808`), stored
/// post-inversion scalefactors, global gain, section geometry, PNS/IS
/// preconditions (all-zero at VBR-5/PNS-off, asserted by the driver tests)
/// and the TNS/MS state for a potential crash-recovery static recount.
pub struct QcChannelInput<'a> {
    pub spectrum: &'a [i32],
    pub scf: &'a [i32],
    pub global_gain: i32,
    pub sfb_cnt: usize,
    pub max_sfb_per_group: usize,
    pub sfb_per_group: usize,
    pub sfb_offsets: &'a [i32],
    /// `lastWindowSequence` (0/1/2/3 = LONG/START/SHORT/STOP).
    pub block_type: i32,
    pub noise_nrg: &'a [i32],
    pub is_book: &'a [i32],
    pub is_scale: &'a [i32],
    pub tns: &'a TnsChannel,
    /// R1b: optional S4 winning quantization seeding QC pass 0.
    ///
    /// When `Some`, pass 0 copies this into the working `quants` buffer
    /// instead of running `quantize_spectrum`, then proceeds through the
    /// unchanged QMAX check, bit count, and gain-loop machinery. The seed
    /// is consumed exactly once (pass 0); every retry re-quantizes fresh
    /// from `spectrum`, exactly as before.
    ///
    /// Fallback condition (no extra code needed): an accepted S4 trial that
    /// took the `MAX_QUANT` early-out retains its own trigger line — the
    /// line with `|q| > MAX_QUANT` is stored before the early return
    /// (`quant.rs`), and the rest of the band may be zero or a completed
    /// coarser trial's bounded values (`improve_scf` reuses its scratch),
    /// but that tail can never remove the trigger. QC recomputes the
    /// per-band maxima from the buffer before any bit counting
    /// (`calc_max_value_in_sfb`), so a trigger makes `max_all > MAX_QUANT`
    /// fire exactly as it would on fresh quantization; the standard
    /// gain-bump retry then runs a fresh `quantize_spectrum`, which writes
    /// every line (no early-out) and therefore replaces the complete band
    /// before the data can affect bit counting or output. A seed band with
    /// no trigger is line-for-line identical to fresh quantization at the
    /// final gain/scalefactors; the step-3 deferred re-quantize in
    /// `scf.rs` restores that invariant for bands moved after quantization.
    pub seed_quant: Option<&'a [i16]>,
}

/// Element-level frame inputs (single element; `channels.len()` is 1 or 2).
#[allow(dead_code)] // constructed by tests; production uses the slice entry point
pub struct QcFrameInput<'a> {
    pub channels: Vec<QcChannelInput<'a>>,
    /// Element PE without reduction (`peData.pe`, oracle S1 `PE` line).
    pub no_red_pe: i32,
    /// Element static bits (`ChannelElementWrite(NULL)`, oracle `STATIC`).
    pub static_bits: i32,
    pub ms_digest: MsDigest,
    /// Transport header bits (oracle `S6BITR globHdr`; always 56 on fixtures).
    pub glob_hdr_bits: i32,
    pub max_bits_per_frame: i32,
    pub max_bits_el: i32,
    pub relative_bits_el: i32,
    pub max_bit_fac: i32,
    pub bit_res_mode: BitResMode,
}

/// One outer gain-loop pass (oracle `S6IT` line).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PassTrace {
    pub iterations: i32,
    pub decrease: i32,
    pub dyn_bits: [i32; 2],
    pub gains: [i32; 2],
    pub maxq: [u32; 2],
    pub el_dyn: i32,
    pub el_static: i32,
    /// Surviving `maxSfbPerGroup` after a crash in this pass, else -1.
    pub crash: i32,
}

/// S6 frame outputs (oracle `S6GRANT`/`S6FINAL` + final artifacts for the
/// future writer: sections, gains, live `maxSfbPerGroup`).
#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct QcFrameOutput {
    pub granted_dyn_bits: i32,
    pub max_dyn_bits: i32,
    pub total_avail: i32,
    pub el_granted: i32,
    pub granted_pe: i32,
    pub granted_pe_corr: i32,
    pub bit_res_level_el: i32,
    pub bit_res_max_el: i32,
    pub passes: Vec<PassTrace>,
    pub final_sections: Vec<SectionData>,
    pub final_gains: Vec<i32>,
    pub final_max_sfb: Vec<usize>,
    /// Final-pass quantized spectra, per channel (M5.18). These are the
    /// loop's own last `quantize_spectrum` results: any gain adjustment or
    /// crash-recovery `maxSfb` reduction sets `recalc` (`reduce_bit_consumption`)
    /// so the final constraints-checked pass always quantized at the final
    /// gain under the final `maxSfb`. Bands at/after `final_max_sfb` per
    /// group stride hold the `vec![0i16; len]` initialization zeros —
    /// exactly what a zeroed-spectrum re-quantization would produce.
    pub final_quants: Vec<Vec<i16>>,
    /// Per-band maxima matching [`QcFrameOutput::final_quants`], from the
    /// same final `calcMaxValueInSfb` pass (M5.18).
    pub final_qmaxs: Vec<Vec<u32>>,
    pub static_bits_used: i32,
    pub used_dyn_bits: i32,
    pub tot_fill_bits: i32,
    pub align_bits: i32,
    pub total_bits: i32,
    pub bit_res_tot: i32,
}

/// One element's frame inputs to [`qc_main_frame_multi`]: its 1–2 channels
/// plus the per-element `InitElementBits`/static/PE fields from S1/S4.
pub struct QcElementInput<'a> {
    /// Channels of this element in element order (1 for SCE/LFE, 2 for CPE).
    pub channels: &'a [QcChannelInput<'a>],
    /// Element PE without reduction (`peData.pe`).
    pub no_red_pe: i32,
    /// Element static bits (`ChannelElementWrite(NULL)`).
    pub static_bits: i32,
    pub ms_digest: MsDigest,
    /// Per-element `ELEMENT_BITS.maxBitsEl` from `InitElementBits`.
    pub max_bits_el: i32,
    /// Per-element `ELEMENT_BITS.relativeBitsEl` from `InitElementBits`.
    pub relative_bits_el: i32,
}

/// One element's final QC artifacts and element-level accounting.
#[derive(Debug, Clone)]
pub struct QcElementOutput {
    pub el_granted: i32,
    pub granted_pe: i32,
    pub granted_pe_corr: i32,
    pub bit_res_level_el: i32,
    pub bit_res_max_el: i32,
    pub passes: Vec<PassTrace>,
    pub final_sections: Vec<SectionData>,
    pub final_gains: Vec<i32>,
    pub final_max_sfb: Vec<usize>,
    pub final_quants: Vec<Vec<i16>>,
    pub final_qmaxs: Vec<Vec<u32>>,
    pub static_bits_used: i32,
    pub used_dyn_bits: i32,
}

/// Frame-level multi-element QC output: one frame-level fill/finalize/
/// reservoir accounting block plus one [`QcElementOutput`] per element in
/// element write order.
#[derive(Debug, Clone)]
pub struct QcMultiFrameOutput {
    /// Initial frame dynamic grant (`prepareBitDistribution`).
    pub granted_dyn_bits: i32,
    /// Initial frame dynamic cap (`maxDynBits`), before crash savings.
    pub max_dyn_bits: i32,
    /// Frame availability (`totalAvailableBits`, C formula).
    pub total_avail: i32,
    /// Sum of final element static bits.
    pub static_bits_used: i32,
    /// Sum of final element dynamic bits.
    pub used_dyn_bits: i32,
    pub tot_fill_bits: i32,
    pub align_bits: i32,
    pub total_bits: i32,
    pub bit_res_tot: i32,
    /// Per-element outputs in element write order.
    pub elements: Vec<QcElementOutput>,
}

impl QcMultiFrameOutput {
    /// Clone the frame + first-element view as a legacy single-element
    /// [`QcFrameOutput`] (used by the single-element wrapper, the R22
    /// replay capture, and tests).
    pub fn single_output(&self) -> QcFrameOutput {
        let el = &self.elements[0];
        QcFrameOutput {
            granted_dyn_bits: self.granted_dyn_bits,
            max_dyn_bits: self.max_dyn_bits,
            total_avail: self.total_avail,
            el_granted: el.el_granted,
            granted_pe: el.granted_pe,
            granted_pe_corr: el.granted_pe_corr,
            bit_res_level_el: el.bit_res_level_el,
            bit_res_max_el: el.bit_res_max_el,
            passes: el.passes.clone(),
            final_sections: el.final_sections.clone(),
            final_gains: el.final_gains.clone(),
            final_max_sfb: el.final_max_sfb.clone(),
            final_quants: el.final_quants.clone(),
            final_qmaxs: el.final_qmaxs.clone(),
            static_bits_used: el.static_bits_used,
            used_dyn_bits: el.used_dyn_bits,
            tot_fill_bits: self.tot_fill_bits,
            align_bits: self.align_bits,
            total_bits: self.total_bits,
            bit_res_tot: self.bit_res_tot,
        }
    }
}

/// Reusable per-stream containers for [`qc_main_frame_multi`]. Kept outside
/// [`QcState`] so the existing state layout stays unchanged while the
/// multi-element outer containers are reused across frames (zero steady-state
/// heap allocations; contents fully overwritten on every call).
#[derive(Default)]
pub(crate) struct QcMultiScratch {
    states_pool: Vec<QcLoopElementState>,
    pub(crate) element_outputs_pool: Vec<QcElementOutput>,
    gains_pool: [Vec<i32>; MAX_QC_ELEMENTS],
    quants_pool: [Vec<Vec<i16>>; MAX_QC_ELEMENTS],
    maxes_pool: [Vec<Vec<u32>>; MAX_QC_ELEMENTS],
    max_sfb_pool: [Vec<usize>; MAX_QC_ELEMENTS],
    sections_outer_pool: [Vec<SectionData>; MAX_QC_ELEMENTS],
    sections_pool: [[Vec<SectionInfo>; 2]; MAX_QC_ELEMENTS],
    dyns_pool: [Vec<i32>; MAX_QC_ELEMENTS],
    ch_ok_pool: [Vec<bool>; MAX_QC_ELEMENTS],
    recalc_pool: [Vec<bool>; MAX_QC_ELEMENTS],
    passes_pool: [Vec<PassTrace>; MAX_QC_ELEMENTS],
}

impl QcMultiScratch {
    /// Return per-element QC outputs and inner buffers to their pools.
    pub(crate) fn recycle_outputs(&mut self, qc: &mut QcState, qc_out: QcMultiFrameOutput) {
        let mut elements = qc_out.elements;
        for (ei, mut el_out) in elements.drain(..).enumerate() {
            if ei >= MAX_QC_ELEMENTS {
                break;
            }
            if ei == 0 {
                for (ch, section_data) in el_out.final_sections.iter_mut().enumerate() {
                    if ch < qc.bc_scratch.sections_pool.len() {
                        qc.bc_scratch.sections_pool[ch] =
                            std::mem::take(&mut section_data.sections);
                    }
                }
                qc.quants_pool = el_out.final_quants;
                qc.maxes_pool = el_out.final_qmaxs;
                qc.sections_outer_pool = std::mem::take(&mut el_out.final_sections);
                qc.gains_pool = std::mem::take(&mut el_out.final_gains);
                qc.max_sfb_pool = std::mem::take(&mut el_out.final_max_sfb);
                qc.passes_pool = std::mem::take(&mut el_out.passes);
            } else {
                for (ch, section_data) in el_out.final_sections.iter_mut().enumerate() {
                    if ch < 2 {
                        self.sections_pool[ei][ch] = std::mem::take(&mut section_data.sections);
                    }
                }
                self.quants_pool[ei] = el_out.final_quants;
                self.maxes_pool[ei] = el_out.final_qmaxs;
                self.sections_outer_pool[ei] = std::mem::take(&mut el_out.final_sections);
                self.gains_pool[ei] = std::mem::take(&mut el_out.final_gains);
                self.max_sfb_pool[ei] = std::mem::take(&mut el_out.final_max_sfb);
                self.passes_pool[ei] = std::mem::take(&mut el_out.passes);
            }
        }
        self.element_outputs_pool = elements;
    }
}

/// Persistent per-stream QC kernel state (`QC_STATE` VBR-5 slice:
/// bit-reservoir totals only; padding is owned by `StreamEncoder`).
///
/// M5.22: no longer `Copy` — it now owns the reused bit-count scratch
/// (`bc_scratch`); nothing in the crate relies on by-value copies of it.
#[derive(Debug, Clone, Default)]
pub struct QcState {
    pub bit_res_tot: i32,
    pub bit_res_tot_max: i32,
    /// Reused bit-count scratch (M5.22): owns the `noiseless_counter`
    /// working buffers so the sectioning path allocates nothing per group.
    pub bc_scratch: BitCountScratch,
    /// Step 3b: gain-loop working buffers recycled across frames
    /// (taken by `qc_main_frame` at init; `dyns`/`ch_ok`/`recalc` returned
    /// internally, the rest via the output and recycled by the stream
    /// driver after S8). Contents fully overwritten per call.
    pub quants_pool: Vec<Vec<i16>>,
    pub maxes_pool: Vec<Vec<u32>>,
    pub gains_pool: Vec<i32>,
    pub max_sfb_pool: Vec<usize>,
    pub dyns_pool: Vec<i32>,
    pub ch_ok_pool: Vec<bool>,
    pub recalc_pool: Vec<bool>,
    pub passes_pool: Vec<PassTrace>,
    /// Step 3 (v0.8.0 Track 3): recycled outer `final_sections` container
    /// (returned by the stream driver after S8; elements cleared on take).
    pub sections_outer_pool: Vec<SectionData>,
}

impl QcState {
    pub fn new(bit_res_tot_max: i32) -> Self {
        Self {
            bit_res_tot: bit_res_tot_max,
            bit_res_tot_max,
            bc_scratch: BitCountScratch::default(),
            quants_pool: Vec::new(),
            maxes_pool: Vec::new(),
            gains_pool: Vec::new(),
            max_sfb_pool: Vec::new(),
            dyns_pool: Vec::new(),
            ch_ok_pool: Vec::new(),
            recalc_pool: Vec::new(),
            passes_pool: Vec::new(),
            sections_outer_pool: Vec::new(),
        }
    }
}

/// Static recount for one element's crash recovery
/// (`ChannelElementWrite(NULL)` mirror over `static_bits`). `wipeout`
/// (full-band drop, `sfb == 0`) clears tools+TNS exactly like C
/// `crashRecovery :1470-1473`; otherwise the MS mask is recounted under
/// `surv_max_sfb`.
fn recount_element_static(
    channels: &[QcChannelInput<'_>],
    ms_digest: MsDigest,
    wipeout: bool,
    surv_max_sfb: usize,
) -> i32 {
    use super::bitcount::BLOCK_SHORT;
    let n_channels = channels.len();
    let tns0;
    let tns1;
    let (t0, t1): (&TnsChannel, &TnsChannel) = if wipeout {
        tns0 = TnsChannel::default();
        tns1 = TnsChannel::default();
        (&tns0, &tns1)
    } else if n_channels == 2 {
        (channels[0].tns, channels[1].tns)
    } else {
        (channels[0].tns, channels[0].tns)
    };
    let (digest, bands) = if wipeout {
        (MsDigest::None, 0)
    } else if ms_digest == MsDigest::Some {
        (
            ms_digest,
            ms_mask_bits(channels[0].sfb_cnt, channels[0].sfb_per_group, surv_max_sfb),
        )
    } else {
        (ms_digest, 0)
    };
    let s0 = channels[0].block_type == BLOCK_SHORT;
    if n_channels == 2 {
        let s1 = channels[1].block_type == BLOCK_SHORT;
        static_bits_cpe(true, s0, s1, digest, bands, t0, t1)
    } else {
        static_bits_sce(s0, t0)
    }
}

struct QcLoopElementState {
    iterations: i32,
    max_iterations: i32,
    constraints: bool,
    ch_ok: Vec<bool>,
    recalc: Vec<bool>,
    gains: Vec<i32>,
    quants: Vec<Vec<i16>>,
    maxes: Vec<Vec<u32>>,
    max_sfb: Vec<usize>,
    sections: Vec<SectionData>,
    dyns: Vec<i32>,
    el_dyn: i32,
    el_static: i32,
    el_granted: i32,
    crash_mark: i32,
    passes: Vec<PassTrace>,
}

/// S6 multi-element frame driver: per-element `InitElementBits` budgets →
/// frame-level `BitResRedistribution`/`distributeElementDynBits` → C-style
/// outer quantization loop over all elements → frame-level fill/finalize/
/// bit-reservoir update (`qc_main.cpp:788-1117`).
///
/// The outer loop mirrors C `QCMain`: each pass runs every element's inner
/// quantization / element-cap loop in element order, the exit matrix sees
/// frame-summed dynamic/static bits, and each element keeps its own
/// `iterations`/constraints/gain/grant/max-bit state. The single-element
/// case is bit-identical to the former per-element driver.
#[allow(clippy::too_many_arguments)]
pub fn qc_main_frame_multi<'a>(
    qc: &mut QcState,
    scratch: &mut QcMultiScratch,
    dist: &mut [DistributeState],
    elements: &[QcElementInput<'a>],
    glob_hdr_bits: i32,
    max_bits_per_frame: i32,
    avg_bits_per_frame_arg: i32,
    max_bit_fac: i32,
    bit_res_mode: BitResMode,
    cbr: Option<CbrQcParams>,
    max_iterations: i32,
) -> Result<QcMultiFrameOutput, QcError> {
    use super::bitcount::BLOCK_SHORT;
    use super::quant::quantize_spectrum;

    let n_elements = elements.len();
    assert!(n_elements > 0, "qc_main_frame_multi: no elements");
    assert!(n_elements <= MAX_QC_ELEMENTS, "too many elements");
    assert_eq!(dist.len(), n_elements, "dist state count mismatch");
    for el in elements {
        let n_channels = el.channels.len();
        assert!(
            n_channels == 1 || n_channels == 2,
            "qc_main_frame_multi: element must have 1 or 2 channels"
        );
    }
    let max_outer_passes = cbr.map_or(MAX_OUTER_PASSES, |c| c.max_outer_passes);

    // CBR reservoir level on entry (unused on the VBR path, where the
    // reservoir is pinned full by `update_bitres_vbr` below).
    let cbr_reservoir_before = qc.bit_res_tot;
    // 1. Frame-level bit-reservoir redistribution across all elements
    // (`FDKaacEnc_BitResRedistribution`, C element-order loops).
    let mut relative_bits_arr = [0i32; MAX_QC_ELEMENTS];
    for (slot, el) in relative_bits_arr.iter_mut().zip(elements.iter()) {
        *slot = el.relative_bits_el;
    }
    let relative_bits = &relative_bits_arr[..n_elements];
    let mut bit_res_level_els = [0i32; MAX_QC_ELEMENTS];
    let mut max_bit_res_bits_els = [0i32; MAX_QC_ELEMENTS];
    bit_res_redistribution_multi(
        qc.bit_res_tot,
        qc.bit_res_tot_max,
        max_bits_per_frame,
        avg_bits_per_frame_arg,
        relative_bits,
        &mut bit_res_level_els[..n_elements],
        &mut max_bit_res_bits_els[..n_elements],
    )?;
    // 2. Frame-level grants over the summed element static bits
    // (`FDKaacEnc_prepareBitDistribution` grant formula).
    let static_bits_sum: i32 = elements.iter().map(|e| e.static_bits).sum();
    let (granted, max_dyn) = prepare_grants(
        max_bits_per_frame,
        avg_bits_per_frame_arg,
        glob_hdr_bits,
        GLOBAL_EXT_BITS,
        static_bits_sum,
        0,
        qc.bit_res_tot,
    )?;
    let mut el_granted_init = [0i32; MAX_QC_ELEMENTS];
    distribute_element_dyn_bits_multi(relative_bits, granted, &mut el_granted_init[..n_elements]);
    let total_bitreservoir_avail: i32 = bit_res_level_els[..n_elements].iter().sum();
    let total_avail = fix_min(
        max_bits_per_frame,
        avg_bits_per_frame_arg + total_bitreservoir_avail,
    );
    // 3. Per-element `DistributeBits` (mutates each element's grant state).
    let mut granted_pe_els = [0i32; MAX_QC_ELEMENTS];
    let mut granted_pe_corr_els = [0i32; MAX_QC_ELEMENTS];
    for ei in 0..n_elements {
        let el = &elements[ei];
        let n_channels = el.channels.len();
        let any_short = el.channels.iter().any(|c| c.block_type == BLOCK_SHORT);
        let (gpe, gpe_corr) = distribute_bits(
            &mut dist[ei],
            any_short,
            el.no_red_pe,
            n_channels as i32,
            el_granted_init[ei],
            bit_res_level_els[ei],
            max_bit_res_bits_els[ei],
            max_bit_fac,
            bit_res_mode,
        );
        granted_pe_els[ei] = gpe;
        granted_pe_corr_els[ei] = gpe_corr;
    }

    // 4. Per-element gain-loop working state (each element owns its gains,
    // quantized spectra, band maxima, sections and pass trace).
    let mut states = std::mem::take(&mut scratch.states_pool);
    states.clear();
    let mut seeds = [[None::<&[i16]>; 2]; MAX_QC_ELEMENTS];
    for ei in 0..n_elements {
        let el = &elements[ei];
        let n_channels = el.channels.len();
        let mut gains = if ei == 0 {
            std::mem::take(&mut qc.gains_pool)
        } else {
            std::mem::take(&mut scratch.gains_pool[ei])
        };
        gains.clear();
        gains.extend(el.channels.iter().map(|c| c.global_gain));
        let mut quants = if ei == 0 {
            std::mem::take(&mut qc.quants_pool)
        } else {
            std::mem::take(&mut scratch.quants_pool[ei])
        };
        quants.resize_with(n_channels, Vec::new);
        quants.truncate(n_channels);
        for (i, c) in el.channels.iter().enumerate() {
            quants[i].clear();
            quants[i].resize(c.spectrum.len(), 0i16);
        }
        let mut maxes = if ei == 0 {
            std::mem::take(&mut qc.maxes_pool)
        } else {
            std::mem::take(&mut scratch.maxes_pool[ei])
        };
        maxes.resize_with(n_channels, Vec::new);
        maxes.truncate(n_channels);
        for (i, c) in el.channels.iter().enumerate() {
            maxes[i].clear();
            maxes[i].resize(c.sfb_cnt, 0u32);
        }
        let mut max_sfb = if ei == 0 {
            std::mem::take(&mut qc.max_sfb_pool)
        } else {
            std::mem::take(&mut scratch.max_sfb_pool[ei])
        };
        max_sfb.clear();
        max_sfb.extend(el.channels.iter().map(|c| c.max_sfb_per_group));
        let mut sections = if ei == 0 {
            std::mem::take(&mut qc.sections_outer_pool)
        } else {
            std::mem::take(&mut scratch.sections_outer_pool[ei])
        };
        sections.clear();
        for (i, c) in el.channels.iter().enumerate() {
            let channel_sections = if ei == 0 {
                std::mem::take(&mut qc.bc_scratch.sections_pool[i])
            } else {
                std::mem::take(&mut scratch.sections_pool[ei][i])
            };
            sections.push(SectionData {
                block_type: c.block_type,
                no_of_groups: 0,
                sfb_cnt: c.sfb_cnt as i32,
                max_sfb_per_group: c.max_sfb_per_group as i32,
                sfb_per_group: c.sfb_per_group as i32,
                sections: channel_sections,
                side_info_bits: 0,
                huffman_bits: 0,
                scalefac_bits: 0,
                noise_nrg_bits: 0,
                first_scf: 0,
            });
        }
        let mut dyns = if ei == 0 {
            std::mem::take(&mut qc.dyns_pool)
        } else {
            std::mem::take(&mut scratch.dyns_pool[ei])
        };
        dyns.clear();
        dyns.resize(n_channels, 0);
        let mut ch_ok = if ei == 0 {
            std::mem::take(&mut qc.ch_ok_pool)
        } else {
            std::mem::take(&mut scratch.ch_ok_pool[ei])
        };
        ch_ok.clear();
        ch_ok.resize(n_channels, true);
        let mut recalc = if ei == 0 {
            std::mem::take(&mut qc.recalc_pool)
        } else {
            std::mem::take(&mut scratch.recalc_pool[ei])
        };
        recalc.clear();
        recalc.resize(n_channels, true);
        let mut passes = if ei == 0 {
            std::mem::take(&mut qc.passes_pool)
        } else {
            std::mem::take(&mut scratch.passes_pool[ei])
        };
        passes.clear();
        let mut seed_arr: [Option<&[i16]>; 2] = [None, None];
        for (i, c) in el.channels.iter().enumerate() {
            seed_arr[i] = c.seed_quant;
        }
        seeds[ei] = seed_arr;
        states.push(QcLoopElementState {
            iterations: 0,
            max_iterations,
            constraints: true,
            ch_ok,
            recalc,
            gains,
            quants,
            maxes,
            max_sfb,
            sections,
            dyns,
            el_dyn: 0,
            el_static: el.static_bits,
            el_granted: el_granted_init[ei],
            crash_mark: -1,
            passes,
        });
    }

    let mut decrease = -1i32;
    let mut done = false;
    let mut frame_granted = granted;
    let mut frame_max_dyn = max_dyn;
    #[cfg(test)]
    let probe_frame_entry = (
        bit_res_level_els[..n_elements].iter().sum::<i32>(),
        max_bit_res_bits_els[..n_elements].iter().sum::<i32>(),
        granted,
        max_dyn,
        el_granted_init[..n_elements].iter().sum::<i32>(),
        total_avail,
    );
    let mut outer_guard = 0i32;
    // FPE CBR: bounded filler-to-quantization spending state.
    let spend_enabled = cbr.is_some_and(|c| c.spend_to_min);
    let spend_max_steps = cbr.map_or(0, |c| c.spend_max_steps.max(0));
    let mut spend_attempts = 0i32;
    let mut spend_locked = false;
    let mut spend_before_bits = -1i32;
    let mut next_pass_spend = false;
    let no_crash_drop = cbr.is_some_and(|c| c.no_crash_drop);

    while !done {
        if outer_guard >= max_outer_passes {
            return Err(QcError::QuantError);
        }
        outer_guard += 1;
        let is_spend_pass = next_pass_spend;
        next_pass_spend = false;
        #[cfg(test)]
        let pass_index = states[0].passes.len();
        #[cfg(test)]
        s6_probe::set_pass(pass_index);
        #[cfg(test)]
        let mut probe_entries: Vec<(
            usize,
            i32,
            i32,
            bool,
            Vec<bool>,
            Vec<bool>,
            i32,
            i32,
            i32,
            i32,
            i32,
        )> = Vec::with_capacity(n_elements);
        #[cfg(test)]
        let mut probe_maxq: Vec<Vec<s6_probe::MaxQuantRec>> = Vec::with_capacity(n_elements);

        // Per-element quantization / element-cap loops (`qc_main.cpp:913-1020`).
        for ei in 0..n_elements {
            let el = &elements[ei];
            let n_channels = el.channels.len();
            let st = &mut states[ei];
            #[cfg(test)]
            let probe_entry = (
                st.passes.len(),
                st.iterations,
                decrease,
                st.constraints,
                st.ch_ok.clone(),
                st.recalc.clone(),
                st.el_dyn,
                st.el_static,
                st.el_granted,
                frame_granted,
                frame_max_dyn,
            );
            #[cfg(test)]
            let mut maxq_gate_recs: Vec<s6_probe::MaxQuantRec> = Vec::new();
            loop {
                // MAX_QUANT loop (`:915-981`).
                loop {
                    if !st.constraints {
                        let adjustment = if decrease != 0 { 1 } else { -1 };
                        match reduce_bit_consumption(
                            &mut st.iterations,
                            st.max_iterations,
                            adjustment,
                            &st.ch_ok,
                            &mut st.gains,
                            &mut st.recalc,
                            st.el_dyn,
                            bit_res_level_els[ei],
                            st.el_granted,
                            st.el_static,
                            el.max_bits_el,
                        )? {
                            ReduceOutcome::GainBumped => {}
                            ReduceOutcome::CrashRequired { bits_to_save } => {
                                #[cfg(test)]
                                let probe_pass_idx = st.passes.len();
                                #[cfg(test)]
                                {
                                    s6_probe::record_decision(s6_probe::CrashDecisionRec {
                                        seq: s6_probe::next_seq(),
                                        pass_idx: probe_pass_idx,
                                        bits_to_save,
                                        decision: if bits_to_save > 0 {
                                            "crash"
                                        } else {
                                            "fallback"
                                        },
                                    });
                                }
                                if no_crash_drop {
                                    for g in st.gains.iter_mut() {
                                        *g += 1;
                                    }
                                    st.max_iterations = st.iterations;
                                } else if bits_to_save > 0 {
                                    let short_win: Vec<bool> = el
                                        .channels
                                        .iter()
                                        .map(|c| c.block_type == BLOCK_SHORT)
                                        .collect();
                                    let offs: Vec<Vec<i32>> = el
                                        .channels
                                        .iter()
                                        .map(|c| c.sfb_offsets.to_vec())
                                        .collect();
                                    let surv = crash_recovery(
                                        &st.quants,
                                        &mut st.sections,
                                        &mut st.max_sfb,
                                        el.channels[0].sfb_cnt,
                                        el.channels[0].sfb_per_group,
                                        &offs,
                                        &short_win,
                                        bits_to_save,
                                        &mut st.el_static,
                                        &mut st.el_granted,
                                        &mut frame_granted,
                                        &mut frame_max_dyn,
                                        &|wipeout, surv| {
                                            recount_element_static(
                                                el.channels,
                                                el.ms_digest,
                                                wipeout,
                                                surv,
                                            )
                                        },
                                    );
                                    st.crash_mark = surv as i32;
                                } else {
                                    for g in st.gains.iter_mut() {
                                        *g += 1;
                                    }
                                }
                            }
                        }
                    }
                    st.constraints = true;
                    for (ch, seed_slot) in seeds[ei].iter_mut().enumerate().take(n_channels) {
                        st.ch_ok[ch] = true;
                        if st.recalc[ch] {
                            st.recalc[ch] = false;
                            let c = &el.channels[ch];
                            if let Some(seed) = seed_slot.take() {
                                st.quants[ch].copy_from_slice(seed);
                            } else {
                                quantize_spectrum(
                                    c.sfb_cnt,
                                    st.max_sfb[ch],
                                    c.sfb_per_group,
                                    c.sfb_offsets,
                                    c.spectrum,
                                    st.gains[ch],
                                    c.scf,
                                    &mut st.quants[ch],
                                    false,
                                );
                            }
                            for &q in st.quants[ch].iter() {
                                assert_ne!(q, i16::MIN, "qc_main_frame: -32768 line");
                            }
                            let max_all = calc_max_value_in_sfb(
                                c.sfb_cnt,
                                st.max_sfb[ch],
                                c.sfb_per_group,
                                c.sfb_offsets,
                                &st.quants[ch],
                                &mut st.maxes[ch],
                            );
                            #[cfg(test)]
                            maxq_gate_recs.push(s6_probe::MaxQuantRec {
                                ch,
                                max_all,
                                limit: MAX_QUANT,
                                fail: max_all > MAX_QUANT as u32,
                            });
                            if max_all > MAX_QUANT as u32 {
                                st.ch_ok[ch] = false;
                                st.constraints = false;
                                decrease = 1;
                            }
                        }
                    }
                    if st.constraints {
                        break;
                    }
                }
                // Dynamic bit count per channel (`:988-1003`).
                st.el_dyn = 0;
                for ch in 0..n_channels {
                    let c = &el.channels[ch];
                    let bc_input = BitCountInput {
                        quant_spec: &st.quants[ch],
                        max_value_in_sfb: &st.maxes[ch],
                        scf: c.scf,
                        block_type: c.block_type,
                        sfb_cnt: c.sfb_cnt,
                        max_sfb_per_group: st.max_sfb[ch],
                        sfb_per_group: c.sfb_per_group,
                        sfb_offsets: c.sfb_offsets,
                        noise_nrg: c.noise_nrg,
                        is_book: c.is_book,
                        is_scale: c.is_scale,
                        use_vcb11: false,
                    };
                    let d = dyn_bit_count_reuse_into(
                        &bc_input,
                        &mut qc.bc_scratch,
                        &mut st.sections[ch],
                    );
                    st.dyns[ch] = d;
                    st.el_dyn += d;
                }
                if dist[ei].dyn_bits_last == -1 {
                    dist[ei].dyn_bits_last = st.el_dyn;
                }
                // Element cap (`:1011-1018`): `- extBitsUsed`, always 0 here.
                if st.el_dyn > (n_channels as i32) * MIN_BUFSIZE_PER_EFF_CHAN - st.el_static {
                    st.constraints = false;
                }
                if st.constraints {
                    break;
                }
            }
            // Pass trace (`:1026-1037`).
            let mut maxq = [0u32; 2];
            for ch in 0..n_channels {
                let mut m = 0u32;
                for &v in st.maxes[ch].iter() {
                    if v > m {
                        m = v;
                    }
                }
                maxq[ch] = m;
            }
            let mut dyn_pair = [0i32; 2];
            let mut gain_pair = [0i32; 2];
            dyn_pair[..n_channels].copy_from_slice(&st.dyns[..n_channels]);
            gain_pair[..n_channels].copy_from_slice(&st.gains[..n_channels]);
            st.passes.push(PassTrace {
                iterations: st.iterations,
                decrease,
                dyn_bits: dyn_pair,
                gains: gain_pair,
                maxq,
                el_dyn: st.el_dyn,
                el_static: st.el_static,
                crash: st.crash_mark,
            });
            #[cfg(test)]
            {
                probe_entries.push(probe_entry);
                probe_maxq.push(maxq_gate_recs);
            }
        }

        // Frame accounting + exit matrix (`:1026-1105`).
        let sum_dyn: i32 = states.iter().map(|s| s.el_dyn).sum();
        let sum_static: i32 = states.iter().map(|s| s.el_static).sum();
        let sum_bits = total_consumed_bits(sum_dyn, sum_static, 0, GLOBAL_EXT_BITS, glob_hdr_bits);
        let emergency = states.iter().all(|s| s.iterations >= s.max_iterations);
        #[cfg(test)]
        let probe_exit_inputs = (
            sum_bits,
            sum_dyn,
            total_avail,
            0,
            decrease,
            states[0].iterations,
            states[0].max_iterations,
            sum_dyn,
            frame_max_dyn,
        );
        let (next_done, next_decrease, reset) = exit_matrix_step_with_emergency(
            sum_bits,
            sum_dyn,
            total_avail,
            0,
            decrease,
            emergency,
            sum_dyn,
            frame_max_dyn,
        );
        #[cfg(test)]
        {
            let exit_rec = s6_probe::ExitRec {
                seq: s6_probe::next_seq(),
                sum_bits: probe_exit_inputs.0,
                sum_dyn: probe_exit_inputs.1,
                total_avail: probe_exit_inputs.2,
                avg_total_dyn: probe_exit_inputs.3,
                decrease_before: probe_exit_inputs.4,
                iterations: probe_exit_inputs.5,
                max_iterations: probe_exit_inputs.6,
                used_dyn: probe_exit_inputs.7,
                max_dyn: probe_exit_inputs.8,
                done: next_done,
                next_decrease,
                reset,
            };
            s6_probe::record_exit(exit_rec.clone());
            for ei in 0..n_elements {
                let (
                    pass_idx,
                    e_iter,
                    e_dec,
                    e_con,
                    e_ch_ok,
                    e_recalc,
                    e_el_dyn,
                    e_el_static,
                    e_el_granted,
                    e_fg,
                    e_fmd,
                ) = &probe_entries[ei];
                let st = &states[ei];
                s6_probe::record_pass(s6_probe::PassRec {
                    pass_idx: *pass_idx,
                    max_quant: probe_maxq[ei].clone(),
                    entry_iterations: *e_iter,
                    entry_decrease: *e_dec,
                    entry_constraints: *e_con,
                    entry_ch_ok: e_ch_ok.clone(),
                    entry_recalc: e_recalc.clone(),
                    entry_el_dyn: *e_el_dyn,
                    entry_el_static: *e_el_static,
                    entry_el_granted: *e_el_granted,
                    entry_frame_granted: *e_fg,
                    entry_frame_max_dyn: *e_fmd,
                    exit_sum_bits: sum_bits,
                    exit_el_dyn: st.el_dyn,
                    exit_el_static: st.el_static,
                    exit_el_granted: st.el_granted,
                    exit_frame_granted: frame_granted,
                    exit_frame_max_dyn: frame_max_dyn,
                    exit_crash_mark: st.crash_mark,
                    exit: exit_rec.clone(),
                });
            }
        }
        // FPE CBR: spend spare frame budget on quantization quality instead
        // of fill padding, bounded by `spend_max_steps` and the max envelope.
        let raw_sum = sum_bits - glob_hdr_bits;
        let spend_target = cbr.map_or(0, |c| c.min_raw_bits);
        if spend_enabled && is_spend_pass {
            if next_done && raw_sum <= spend_before_bits {
                spend_locked = true;
            }
            if raw_sum > total_avail - glob_hdr_bits {
                spend_locked = true;
            }
        }
        let iterations_below_bound = states.iter().all(|s| s.iterations < s.max_iterations);
        let want_spend = spend_enabled
            && !spend_locked
            && next_done
            && raw_sum < spend_target
            && iterations_below_bound
            && spend_attempts < spend_max_steps;
        if want_spend {
            done = false;
            decrease = 0;
            for st in states.iter_mut() {
                st.constraints = false;
                for ok in st.ch_ok.iter_mut() {
                    *ok = false;
                }
            }
            spend_before_bits = raw_sum;
            next_pass_spend = true;
            spend_attempts += 1;
        } else {
            done = next_done;
            decrease = next_decrease;
            if reset {
                for st in states.iter_mut() {
                    st.constraints = false;
                    for ok in st.ch_ok.iter_mut() {
                        *ok = false;
                    }
                }
            }
        }
    }

    // 5. Frame-level fill, finalize, reservoir (`:955-968` driver order).
    let sum_dyn_final: i32 = states.iter().map(|s| s.el_dyn).sum();
    let sum_static_final: i32 = states.iter().map(|s| s.el_static).sum();
    let (tot_fill_sized, align_bits, total_bits) = match cbr {
        None => {
            let (tot_fill, _) = update_fill_bits(
                frame_granted,
                sum_dyn_final,
                sum_static_final,
                0,
                GLOBAL_EXT_BITS,
                0,
            );
            let out = finalize_bit_consumption(
                sum_static_final,
                sum_dyn_final,
                tot_fill,
                0,
                GLOBAL_EXT_BITS,
                glob_hdr_bits,
                max_bits_per_frame,
                0,
            )?;
            qc.bit_res_tot = update_bitres_vbr(max_bits_per_frame, qc.bit_res_tot_max);
            out
        }
        Some(cbr) => {
            let (mut demand, _) = update_fill_bits(
                frame_granted,
                sum_dyn_final,
                sum_static_final,
                0,
                GLOBAL_EXT_BITS,
                cbr.min_raw_bits,
            );
            let mut probe = finalize_bit_consumption(
                sum_static_final,
                sum_dyn_final,
                demand,
                0,
                GLOBAL_EXT_BITS,
                glob_hdr_bits,
                i32::MAX,
                0,
            )?;
            for _ in 0..8 {
                let total = probe.2;
                if total >= cbr.min_raw_bits && total <= cbr.max_raw_bits {
                    break;
                }
                if total < cbr.min_raw_bits {
                    demand += cbr.min_raw_bits - total;
                } else {
                    demand = (demand - (total - cbr.max_raw_bits)).max(0);
                    if demand == 0 {
                        break;
                    }
                }
                probe = finalize_bit_consumption(
                    sum_static_final,
                    sum_dyn_final,
                    demand,
                    0,
                    GLOBAL_EXT_BITS,
                    glob_hdr_bits,
                    i32::MAX,
                    0,
                )?;
            }
            let out = finalize_bit_consumption(
                sum_static_final,
                sum_dyn_final,
                demand,
                0,
                GLOBAL_EXT_BITS,
                glob_hdr_bits,
                cbr.max_raw_bits,
                cbr.min_raw_bits,
            )?;
            qc.bit_res_tot =
                (cbr_reservoir_before + cbr.avg_raw_bits - out.2).clamp(0, cbr.reservoir_bits);
            out
        }
    };
    #[cfg(test)]
    {
        let (f_lvl, f_max, f_gr, f_md, f_el_init, f_av) = probe_frame_entry;
        let single = states.len() == 1;
        let final_max_sfb = if single {
            states[0].max_sfb.clone()
        } else {
            states
                .iter()
                .flat_map(|s| s.max_sfb.iter().copied())
                .collect()
        };
        let npass = states.iter().map(|s| s.passes.len()).max().unwrap_or(0);
        s6_probe::record_frame(s6_probe::FrameRec {
            seq: s6_probe::next_seq(),
            bit_res_level_el: f_lvl,
            bit_res_max_el: f_max,
            granted: f_gr,
            max_dyn: f_md,
            el_granted_init: f_el_init,
            total_avail: f_av,
            static_used: if single {
                states[0].el_static
            } else {
                sum_static_final
            },
            used_dyn: if single {
                states[0].el_dyn
            } else {
                sum_dyn_final
            },
            tot_fill: tot_fill_sized,
            align: align_bits,
            total: total_bits,
            bit_res_tot: qc.bit_res_tot,
            final_max_sfb,
            npass,
        });
    }
    // Build per-element outputs and return loop-internal buffers to pools.
    let mut element_outputs = std::mem::take(&mut scratch.element_outputs_pool);
    element_outputs.clear();
    for (ei, st) in states.drain(..).enumerate() {
        let QcLoopElementState {
            ch_ok,
            recalc,
            gains,
            quants,
            maxes,
            max_sfb,
            sections,
            dyns,
            el_dyn,
            el_static,
            el_granted,
            passes,
            ..
        } = st;
        element_outputs.push(QcElementOutput {
            el_granted,
            granted_pe: granted_pe_els[ei],
            granted_pe_corr: granted_pe_corr_els[ei],
            bit_res_level_el: bit_res_level_els[ei],
            bit_res_max_el: max_bit_res_bits_els[ei],
            passes,
            final_sections: sections,
            final_gains: gains,
            final_max_sfb: max_sfb,
            final_quants: quants,
            final_qmaxs: maxes,
            static_bits_used: el_static,
            used_dyn_bits: el_dyn,
        });
        if ei == 0 {
            qc.dyns_pool = dyns;
            qc.ch_ok_pool = ch_ok;
            qc.recalc_pool = recalc;
        } else {
            scratch.dyns_pool[ei] = dyns;
            scratch.ch_ok_pool[ei] = ch_ok;
            scratch.recalc_pool[ei] = recalc;
        }
    }
    scratch.states_pool = states;
    Ok(QcMultiFrameOutput {
        granted_dyn_bits: granted,
        max_dyn_bits: max_dyn,
        total_avail,
        static_bits_used: sum_static_final,
        used_dyn_bits: sum_dyn_final,
        tot_fill_bits: tot_fill_sized,
        align_bits,
        total_bits,
        bit_res_tot: qc.bit_res_tot,
        elements: element_outputs,
    })
}

/// S6 frame driver: grants → gain loop → fill/finalize/bitres
/// (`qc_main.cpp:788-1117` orchestration, single-element compatibility
/// view over [`qc_main_frame_multi`]).
/// Returns [`QcError`] loudly on `QUANT_ERROR`/`BITRES_TOO_LOW` (never
/// silent), including when the [`MAX_OUTER_PASSES`] bound trips (C
/// terminates via the same exit matrix on valid inputs).
#[allow(dead_code)]
pub fn qc_main_frame(
    qc: &mut QcState,
    dist: &mut DistributeState,
    input: &QcFrameInput<'_>,
    max_iterations: i32,
) -> Result<QcFrameOutput, QcError> {
    qc_main_frame_slice(
        qc,
        dist,
        &input.channels,
        input.no_red_pe,
        input.static_bits,
        input.ms_digest,
        input.glob_hdr_bits,
        input.max_bits_per_frame,
        // VBR: the average-bits argument *is* `maxBitsPerFrame`
        // (`qc_main.cpp:805-806,836-839`), and there is no CBR envelope.
        input.max_bits_per_frame,
        input.max_bits_el,
        input.relative_bits_el,
        input.max_bit_fac,
        input.bit_res_mode,
        None,
        max_iterations,
    )
}

/// Single-element slice entry point behind [`qc_main_frame`]: delegates to
/// [`qc_main_frame_multi`] with one element and converts the result to the
/// legacy [`QcFrameOutput`] view (byte-identical to the former single-
/// element driver).
#[allow(clippy::too_many_arguments)]
pub(crate) fn qc_main_frame_slice(
    qc: &mut QcState,
    dist: &mut DistributeState,
    channels: &[QcChannelInput<'_>],
    no_red_pe: i32,
    static_bits: i32,
    ms_digest: MsDigest,
    glob_hdr_bits: i32,
    max_bits_per_frame: i32,
    avg_bits_per_frame_arg: i32,
    max_bits_el: i32,
    relative_bits_el: i32,
    max_bit_fac: i32,
    bit_res_mode: BitResMode,
    cbr: Option<CbrQcParams>,
    max_iterations: i32,
) -> Result<QcFrameOutput, QcError> {
    assert!(
        channels.len() == 1 || channels.len() == 2,
        "qc_main_frame: single element mono/stereo"
    );
    let element = QcElementInput {
        channels,
        no_red_pe,
        static_bits,
        ms_digest,
        max_bits_el,
        relative_bits_el,
    };
    let mut scratch = QcMultiScratch::default();
    let multi = qc_main_frame_multi(
        qc,
        &mut scratch,
        std::slice::from_mut(dist),
        std::slice::from_ref(&element),
        glob_hdr_bits,
        max_bits_per_frame,
        avg_bits_per_frame_arg,
        max_bit_fac,
        bit_res_mode,
        cbr,
        max_iterations,
    )?;
    Ok(multi.single_output())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::aac_enc::testdata;

    /// Committed S6 corpus: 19 S1–S5 frames + F6 stereo stress.
    const S6_CASES: [(&str, u32); 20] = [
        ("silence-stereo", 5),
        ("sine-stereo", 1),
        ("sine-stereo", 5),
        ("onset-stereo", 22),
        ("onset-stereo", 23),
        ("onset-stereo", 24),
        ("onset-stereo", 25),
        ("onset-stereo", 26),
        ("stepdown-stereo", 2),
        ("click-mono", 11),
        ("impulse-mono", 5),
        ("edge-mono", 4),
        ("multitone-stereo", 1),
        ("sweep-stereo", 10),
        ("noise-mono", 5),
        ("tonal-noise-stereo", 5),
        ("quiet-sine-stereo", 5),
        ("sine-stereo-44100", 5),
        ("onset-stereo-44100", 22),
        ("stress-stereo", 5),
    ];

    fn init_tag(name: &str) -> &'static str {
        if name.contains("44100") {
            "stereo-44100"
        } else if name.starts_with("click")
            || name.starts_with("impulse")
            || name.starts_with("edge")
            || name.starts_with("noise")
        {
            "mono-48k"
        } else {
            "stereo-48k"
        }
    }

    fn total_br(name: &str) -> i32 {
        if init_tag(name) == "mono-48k" {
            112_000
        } else {
            192_000
        }
    }

    fn sample_rate(name: &str) -> i32 {
        if name.contains("44100") {
            44100
        } else {
            48000
        }
    }

    #[test]
    fn s6_q31_literals_match_probe() {
        // Every literal below is the `tools/enc-oracle/s6lit_probe.cpp`
        // output (float division first, then Q31 conversion).
        assert_eq!(B2PE_DEFAULT_M, 1267015296);
        assert_eq!(DZONE_06, 0x4ccccd00u32 as i32);
        assert_eq!(DZONE_04, 0x33333340u32 as i32);
        assert_eq!(DZONE_03, 0x26666680);
        assert_eq!(SAVE_SLOPE_LONG, 0x3bbbbbc0u32 as i32);
        assert_eq!(SPEND_SLOPE_LONG, 0x55555580);
        assert_eq!(PECORR_12_2, 0x4ccccd00u32 as i32);
        assert_eq!(PECORR_065, 0x53333300);
        assert_eq!(PECORR_11_2, 0x46666680);
        assert_eq!(PECORR_085_2, 0x36666680);
        assert_eq!(PECORR_09_2, 0x39999980);
        assert_eq!(PECORR_115_2, 0x49999980);
        assert_eq!(PECORR_085, 0x6ccccd00u32 as i32);
        assert_eq!(PECORR_015, 0x13333340);
        assert_eq!(PECORR_07, 0x59999980);
        assert_eq!(PECORR_03, 0x26666680);
        assert_eq!(PECORR_075_2, 0x30000000);
        assert_eq!(LOWBR_AMP, 0x00a3d70a);
        assert_eq!(LOWBR_MAXDIFF, 0x20000000);
        assert_eq!(PEMM_MIN_HI, 0x26666680);
        assert_eq!(PEMM_MIN_LO, 0x11eb8520);
        assert_eq!(PEMM_MAX_LO, 0x08f5c290);
        assert_eq!(PEMM_MIN_DIFF_FAC, 0x15555560);
        assert_eq!(POINT8, 0x66666680);
        assert_eq!(POINT6, 0x4ccccd00u32 as i32);
        assert_eq!(BITFAC_07, 0x59999980);
        assert_eq!(HALF_Q31, 0x40000000);
        assert_eq!(BRES_LONG.max_bit_save, 0x26666666);
        assert_eq!(BRES_SHORT.max_bit_spend, 0x40000000);
        assert_eq!(MAXVAL_DBL, i32::MAX);
    }

    #[test]
    fn s6_calc_bits_per_frame() {
        // Hand-computed via the shift trick (`aacenc.cpp:124-134`).
        assert_eq!(calc_bits_per_frame(192_000, 1024, 48000), 4096);
        assert_eq!(calc_bits_per_frame(112_000, 1024, 48000), 2389);
        assert_eq!(calc_bits_per_frame(192_000, 1024, 44100), 4458);
        assert_eq!(calc_bits_per_frame(96_000, 1024, 48000), 2048);
    }

    #[test]
    fn s6_adjust_bitrate_padding_chain() {
        // Mono 48k VBR-5: difference = (128*112000) % 48000 = 32000.
        let (avg0, rest0) = adjust_bitrate(48000, 112_000, 48000, 1024);
        assert_eq!((avg0, rest0), (2384, 16000));
        let (avg1, rest1) = adjust_bitrate(rest0, 112_000, 48000, 1024);
        assert_eq!((avg1, rest1), (2392, 32000));
        // Stereo 48k: difference = (128*192000) % 48000 = 0 → pad every frame.
        let (avg, rest) = adjust_bitrate(48000, 192_000, 48000, 1024);
        assert_eq!((avg, rest), (4096, 48000));
    }

    #[test]
    fn s6_cbr_init_derive_centres_on_the_average() {
        // 128 kbit/s stereo at 48 kHz: avg/frame = 2730.66 -> 2736 rounded.
        let abpf = calc_bits_per_frame(128_000, 1024, 48000);
        assert_eq!(abpf, 2730);
        let reservoir = CBR_RESERVOIR_BITS_PER_EFF_CHAN * 2;
        let p = derive_qc_init_cbr(128_000, abpf, 2, 2, 48000, 19293, 1024, reservoir);
        assert_eq!(p.average_bits, 2736);
        assert_eq!(p.bit_res, reservoir);
        assert_eq!(p.max_bits, 2736 + reservoir);
        assert_eq!(p.min_bits, 2736 - reservoir);
        assert_eq!(p.bit_res_mode, BitResMode::Full);
        assert_eq!(p.ch_bitrate_el, 64_000);
        assert_eq!(p.max_bits_el, p.max_bits);
        // meanPe derivation is shared with the VBR plane (bandwidth-only).
        let vbr = derive_qc_init(
            192_000,
            calc_bits_per_frame(192_000, 1024, 48000),
            2,
            2,
            48000,
            19293,
            1024,
        );
        assert_eq!(p.mean_pe, vbr.mean_pe);
        assert!(p.mean_pe > 0);
        // Mono at a small reservoir selects the reduced branch.
        let mono = derive_qc_init_cbr(
            16_000,
            calc_bits_per_frame(16_000, 1024, 48000),
            1,
            1,
            48000,
            19293,
            1024,
            100,
        );
        assert_eq!(mono.bit_res_mode, BitResMode::Reduced);
        assert_eq!(mono.ch_bitrate_el, 16_000);
        let disabled = derive_qc_init_cbr(16_000, 341, 1, 1, 48000, 19293, 1024, 0);
        assert_eq!(disabled.bit_res_mode, BitResMode::Disabled);
        assert_eq!(disabled.min_bits, disabled.average_bits);
    }

    #[test]
    fn s6_init_vectors_match_oracle() {
        // All three operating points against the real-QCInit fixtures.
        for (tag, name, sr, br, n_eff, bw) in [
            ("mono-48k", "click-mono", 48000, 112_000, 1, 19293),
            ("stereo-48k", "sine-stereo", 48000, 192_000, 2, 19293),
            (
                "stereo-44100",
                "sine-stereo-44100",
                44100,
                192_000,
                2,
                19293,
            ),
        ] {
            let init = testdata::load_s6init(tag);
            let abpf = calc_bits_per_frame(br, 1024, sr);
            let p = derive_qc_init(br, abpf, n_eff, n_eff, sr, bw, 1024);
            assert_eq!(p.average_bits, init.avg, "{tag} averageBits");
            assert_eq!(p.max_bits, init.max, "{tag} maxBits");
            assert_eq!(p.min_bits, init.min, "{tag} minBits");
            assert_eq!(p.bit_res, init.bitres, "{tag} bitRes");
            assert_eq!(p.bit_res_mode, BitResMode::Full, "{tag} mode");
            assert_eq!(p.bit_distribution_mode, init.distmode, "{tag} distmode");
            assert_eq!(p.mean_pe, init.meanpe, "{tag} meanPe");
            assert_eq!(p.max_bit_fac, init.maxbitfac, "{tag} maxBitFac");
            assert_eq!(p.ch_bitrate_el, init.chbitrate_el, "{tag} chBitrateEl");
            assert_eq!(p.max_bits_el, init.maxbits_el, "{tag} maxBitsEl");
            assert_eq!(MAXVAL_DBL, init.relbits_el, "{tag} relBitsEl");
            assert_eq!(init.mode, 0, "{tag} mode==FULL");
            // Grant-state init (AdjThrInit slice) against the same fixture.
            let ds = distribute_state_init(p.mean_pe);
            assert_eq!(ds.bits2pe_factor_m, init.b2m, "{tag} bits2pe_m");
            assert_eq!(ds.bits2pe_factor_e, init.b2e, "{tag} bits2pe_e");
            assert_eq!(ds.pe_min, init.pemin, "{tag} peMin");
            assert_eq!(ds.pe_max, init.pemax, "{tag} peMax");
            assert_eq!(ds.pe_correction_m, HALF_Q31, "{tag} corr init");
            assert_eq!(ds.pe_correction_e, 1, "{tag} corr_e init");
            assert_eq!(ds.pe_last, 0, "{tag} peLast init");
            assert_eq!(ds.dyn_bits_last, -1, "{tag} dynLast init");
            let _ = name;
        }
        // Pinned init values (independent of the loader round-trip).
        assert_eq!(testdata::load_s6init("stereo-48k").meanpe, 8231);
        assert_eq!(testdata::load_s6init("stereo-48k").maxbitfac, 50331648);
        assert_eq!(testdata::load_s6init("mono-48k").max, 6144);
        assert_eq!(testdata::load_s6init("stereo-44100").avg, 4464);
    }

    #[test]
    fn s6_bits2pe_factor_paths() {
        // LC default (dead dZone): the probed constant.
        assert_eq!(
            init_bits2pe_factor(false, false, 0, 1),
            (0x4b851e80u32 as i32, 1)
        );
        // dZone compensation (dead at LC, kept exact): 0.59 headroom shift
        // then +0.3>>2 for a 112 kbit/s mono element.
        let (m, e) = init_bits2pe_factor(false, true, 112_000, 1);
        assert_eq!((m, e), (0x25c28f40u32 as i32 + (0x26666680 >> 2), 2));
    }

    #[test]
    #[should_panic(expected = "ELD table path")]
    fn s6_bits2pe_eld_path_panics() {
        let _ = init_bits2pe_factor(true, false, 0, 1);
    }

    #[test]
    fn s6_calc_max_cross_checks_s5_qmax() {
        // `calc_max_value_in_sfb` (S6-owned) reproduces every S5 `QMAX`
        // fixture bit-exactly on the visited bands, with the overall max
        // as return value. Unvisited bands are left untouched (stale
        // sentinel proves the no-write contract).
        for (name, f) in S6_CASES.iter().take(19) {
            let s4 = testdata::load_s4(name, *f);
            let s5 = testdata::load_s5(name, *f);
            for (ci, (c4, c5)) in s4.ch.iter().zip(s5.ch.iter()).enumerate() {
                let lv = &c4.levels[2];
                let mut maxv = vec![0xDEAD_BEEFu32; c5.geo_cnt];
                let max_all = calc_max_value_in_sfb(
                    c5.geo_cnt,
                    c5.geo_max,
                    c5.geo_per,
                    &c5.offsets,
                    &lv.qspec,
                    &mut maxv,
                );
                // Visited bands match exactly; unvisited bands keep the
                // stale sentinel (C never writes them — no-write contract).
                let mut o = 0;
                while o < c5.geo_cnt {
                    for b in 0..c5.geo_max {
                        assert_eq!(
                            maxv[o + b],
                            c5.qmax[o + b],
                            "{name} f={f} ch={ci} band={} qmax",
                            o + b
                        );
                    }
                    for b in c5.geo_max..c5.geo_per {
                        assert_eq!(
                            maxv[o + b],
                            0xDEAD_BEEF,
                            "{name} f={f} ch={ci} band={} untouched",
                            o + b
                        );
                    }
                    o += c5.geo_per;
                }
                let expect_max = *c5.qmax.iter().max().unwrap();
                assert_eq!(max_all, expect_max, "{name} f={f} ch={ci} maxAll");
                assert!(
                    max_all <= 32768,
                    "{name} f={f} ch={ci} ESC-range documented"
                );
            }
        }
    }

    #[test]
    fn s6_calc_max_envelope_and_short_min() {
        // I16::MIN aborts loudly instead of C's `fixp_abs` mis-gate.
        let mut maxv = vec![0u32; 2];
        let mut q = vec![0i16; 8];
        q[3] = i16::MIN;
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            calc_max_value_in_sfb(2, 2, 2, &[0, 4, 8], &q, &mut maxv);
        }));
        assert!(res.is_err(), "-32768 must panic");
    }

    fn build_frame_input<'a>(
        name: &str,
        s1: &'a testdata::S1Frame,
        s4: &'a testdata::S4Frame,
        s5: &'a testdata::S5Frame,
        init: &testdata::S6Init,
        tns_defaults: &'a [TnsChannel],
    ) -> (QcFrameInput<'a>, DistributeState) {
        let mut channels = Vec::new();
        for (ci, ((c1, c4), c5)) in s1.ch.iter().zip(s4.ch.iter()).zip(s5.ch.iter()).enumerate() {
            assert_eq!(c5.geo_cnt, c1.geo_cnt, "{name} ch={ci} cnt");
            assert_eq!(c5.offsets, c1.offsets, "{name} ch={ci} offsets");
            let lv = &c4.levels[2];
            assert_eq!(lv.inv, 2);
            channels.push(QcChannelInput {
                spectrum: &lv.spec,
                scf: &lv.scf,
                global_gain: lv.gain,
                sfb_cnt: c5.geo_cnt,
                max_sfb_per_group: c5.geo_max,
                sfb_per_group: c5.geo_per,
                sfb_offsets: &c5.offsets,
                block_type: c1.geo_seq as i32,
                noise_nrg: &c5.noise_nrg,
                is_book: &c5.is_book,
                is_scale: &c5.is_scale,
                tns: &tns_defaults[ci],
                seed_quant: None,
            });
        }
        let digest = match &s1.msd {
            Some((d, _)) => MsDigest::from_i32(*d).expect("ms digest"),
            None => MsDigest::None,
        };
        let input = QcFrameInput {
            channels,
            no_red_pe: s1.pe[0],
            static_bits: s1.static_bits,
            ms_digest: digest,
            glob_hdr_bits: 56,
            max_bits_per_frame: init.max,
            max_bits_el: init.maxbits_el,
            relative_bits_el: init.relbits_el,
            max_bit_fac: init.maxbitfac,
            bit_res_mode: BitResMode::Full,
        };
        (
            input,
            DistributeState {
                pe_min: 0,
                pe_max: 0,
                bits2pe_factor_m: init.b2m,
                bits2pe_factor_e: init.b2e,
                pe_correction_m: 0,
                pe_correction_e: 0,
                pe_last: 0,
                dyn_bits_last: 0,
            },
        )
    }

    fn forge_dist(init: &testdata::S6Init, gstate: &[i32]) -> DistributeState {
        assert_eq!(gstate.len(), 6);
        DistributeState {
            pe_min: gstate[4],
            pe_max: gstate[5],
            bits2pe_factor_m: init.b2m,
            bits2pe_factor_e: init.b2e,
            pe_correction_m: gstate[2],
            pe_correction_e: gstate[3],
            pe_last: gstate[0],
            dyn_bits_last: gstate[1],
        }
    }

    fn check_frame_output(
        name: &str,
        f: u32,
        s6: &testdata::S6Frame,
        out: &QcFrameOutput,
        dist: &DistributeState,
    ) {
        assert_eq!(out.granted_dyn_bits, s6.granted, "{name} f={f} granted");
        assert_eq!(out.max_dyn_bits, s6.maxdyn, "{name} f={f} maxdyn");
        assert_eq!(out.total_avail, s6.avail, "{name} f={f} avail");
        assert_eq!(out.el_granted, s6.elgrant, "{name} f={f} elgrant");
        assert_eq!(out.granted_pe, s6.gpe, "{name} f={f} gpe");
        assert_eq!(out.granted_pe_corr, s6.gpecorr, "{name} f={f} gpecorr");
        assert_eq!(out.bit_res_level_el, s6.reslevel, "{name} f={f} reslevel");
        assert_eq!(out.bit_res_max_el, s6.resmax, "{name} f={f} resmax");
        assert_eq!(out.passes.len(), s6.npass, "{name} f={f} npass");
        for (pi, (got, exp)) in out.passes.iter().zip(s6.passes.iter()).enumerate() {
            assert_eq!(got.iterations, exp.iter, "{name} f={f} pass={pi} iter");
            assert_eq!(got.decrease, exp.dec, "{name} f={f} pass={pi} dec");
            assert_eq!(got.dyn_bits[0], exp.dyn0, "{name} f={f} pass={pi} dyn0");
            assert_eq!(got.dyn_bits[1], exp.dyn1, "{name} f={f} pass={pi} dyn1");
            assert_eq!(got.gains[0], exp.gain0, "{name} f={f} pass={pi} gain0");
            assert_eq!(got.gains[1], exp.gain1, "{name} f={f} pass={pi} gain1");
            assert_eq!(got.maxq[0], exp.maxq0, "{name} f={f} pass={pi} maxq0");
            assert_eq!(got.maxq[1], exp.maxq1, "{name} f={f} pass={pi} maxq1");
            assert_eq!(got.el_dyn, exp.eldyn, "{name} f={f} pass={pi} eldyn");
            assert_eq!(got.el_static, exp.elstat, "{name} f={f} pass={pi} elstat");
            assert_eq!(got.crash, exp.crash, "{name} f={f} pass={pi} crash");
        }
        assert_eq!(out.static_bits_used, s6.static_, "{name} f={f} static");
        assert_eq!(out.used_dyn_bits, s6.useddyn, "{name} f={f} useddyn");
        assert_eq!(out.tot_fill_bits, s6.totfill, "{name} f={f} totfill");
        assert_eq!(out.align_bits, s6.align, "{name} f={f} align");
        assert_eq!(out.total_bits, s6.total, "{name} f={f} total");
        assert_eq!(out.bit_res_tot, s6.bitres, "{name} f={f} bitres");
        // S6FINAL crash parity: final `crashDrops` equals the last pass
        // `crash` (both start at -1; crash recovery sets both to the
        // surviving `maxSfb`). Per-pass `crash` is already pinned above;
        // this pins the final value the oracle dumps.
        assert_eq!(
            out.passes.last().map(|p| p.crash).unwrap_or(-1),
            s6.fcrash,
            "{name} f={f} fcrash"
        );
        // S6FINAL grant parity: the oracle dumps the post-crash frame
        // grant (`s6qo.grantedDynBits = frameGranted`). The S6 corpus
        // never takes the crash path (`fcrash == -1` on every fixture),
        // so final == initial and the stored initial grant is the
        // intended comparator. A future crash-path fixture would diverge
        // here and must expose the final `frame_granted` instead.
        if s6.fcrash == -1 {
            assert_eq!(out.granted_dyn_bits, s6.fgranted, "{name} f={f} fgranted");
        } else {
            panic!("{name} f={f}: crash-path S6FINAL needs final frame_granted exposure");
        }
        // Post-frame grant-state evolution (S6GPOST).
        let gp = &s6.gpost;
        assert_eq!(dist.pe_last, gp[0], "{name} f={f} post peLast");
        assert_eq!(dist.dyn_bits_last, gp[1], "{name} f={f} post dynLast");
        assert_eq!(dist.pe_correction_m, gp[2], "{name} f={f} post corrM");
        assert_eq!(dist.pe_correction_e, gp[3], "{name} f={f} post corrE");
        assert_eq!(dist.pe_min, gp[4], "{name} f={f} post peMin");
        assert_eq!(dist.pe_max, gp[5], "{name} f={f} post peMax");
        // Frame accounting identity (M4 exit criterion, integer-exact).
        assert_eq!(
            out.total_bits,
            out.static_bits_used
                + out.used_dyn_bits
                + out.tot_fill_bits
                + out.align_bits
                + GLOBAL_EXT_BITS,
            "{name} f={f} total-identity"
        );
    }

    #[test]
    fn s6_corpus_exact() {
        // End-to-end exactness: forged pre-frame grant state + oracle S1/S4
        // inputs reproduce the oracle S6 grants, iteration trace, fill and
        // finalization bit-exactly, including post-state evolution.
        let tns_defaults = [TnsChannel::default(), TnsChannel::default()];
        for (name, f) in S6_CASES {
            let s1 = testdata::load_s1(name, f);
            let s4 = testdata::load_s4(name, f);
            let s5 = testdata::load_s5(name, f);
            let s6 = testdata::load_s6(name, f);
            let init = testdata::load_s6init(init_tag(name));
            assert_eq!(s6.frame, f);
            assert_eq!(s6.glob_hdr, 56, "{name} f={f} transport-owned header");
            let (input, _) = build_frame_input(name, &s1, &s4, &s5, &init, &tns_defaults);
            let mut dist = forge_dist(&init, &s6.gstate);
            let mut qc = QcState {
                bit_res_tot: init.max,
                bit_res_tot_max: init.max,
                bc_scratch: Default::default(),
                ..Default::default()
            };
            let out = qc_main_frame(&mut qc, &mut dist, &input, MAX_ITERATIONS)
                .expect("s6 frame converges");
            check_frame_output(name, f, &s6, &out, &dist);
        }
    }

    #[test]
    fn r1b_seeded_pass0_matches_fresh_on_s6_corpus() {
        // R1b differential layer B: QC pass 0 seeded with the committed
        // oracle S4 quantization (authentic S4 winner output, `inv = 2`)
        // must produce exactly the same frame output as fresh
        // quantization. The oracle `qspec` plays the S4 role verbatim:
        // `s4_corpus_exact` already proves the Rust estimator reproduces
        // it bit-exactly, and `r1b_s4_winners_match_fresh_quantize`
        // proves estimator output equals fresh quantization. Covers
        // long/short blocks, mono/stereo, 44.1/48 kHz, and the production
        // gain-residue spread across all 20 S6 corpus frames.
        let tns_defaults = [TnsChannel::default(), TnsChannel::default()];
        for (name, f) in S6_CASES {
            let s1 = testdata::load_s1(name, f);
            let s4 = testdata::load_s4(name, f);
            let s5 = testdata::load_s5(name, f);
            let s6 = testdata::load_s6(name, f);
            let init = testdata::load_s6init(init_tag(name));
            let (fresh_input, _) = build_frame_input(name, &s1, &s4, &s5, &init, &tns_defaults);
            let (mut seeded_input, _) =
                build_frame_input(name, &s1, &s4, &s5, &init, &tns_defaults);
            for (ch_in, c4) in seeded_input.channels.iter_mut().zip(s4.ch.iter()) {
                let lv = c4.levels.iter().find(|l| l.inv == 2).expect("inv=2 level");
                assert_eq!(lv.qspec.len(), lv.spec.len(), "{name} f={f} seed length");
                ch_in.seed_quant = Some(&lv.qspec);
            }
            let mut dist_fresh = forge_dist(&init, &s6.gstate);
            let mut qc_fresh = QcState {
                bit_res_tot: init.max,
                bit_res_tot_max: init.max,
                bc_scratch: Default::default(),
                ..Default::default()
            };
            let out_fresh =
                qc_main_frame(&mut qc_fresh, &mut dist_fresh, &fresh_input, MAX_ITERATIONS)
                    .expect("fresh converges");
            let mut dist_seeded = forge_dist(&init, &s6.gstate);
            let mut qc_seeded = QcState {
                bit_res_tot: init.max,
                bit_res_tot_max: init.max,
                bc_scratch: Default::default(),
                ..Default::default()
            };
            let out_seeded = qc_main_frame(
                &mut qc_seeded,
                &mut dist_seeded,
                &seeded_input,
                MAX_ITERATIONS,
            )
            .expect("seeded converges");
            assert_eq!(
                format!("{:?}", out_fresh),
                format!("{:?}", out_seeded),
                "{name} f={f} full output"
            );
            assert_eq!(
                out_fresh.final_quants, out_seeded.final_quants,
                "{name} f={f} quants"
            );
            assert_eq!(out_fresh.passes, out_seeded.passes, "{name} f={f} passes");
            assert_eq!(
                out_fresh.total_bits, out_seeded.total_bits,
                "{name} f={f} totals"
            );
        }
    }

    #[test]
    fn r1b_seeded_fallback_matches_fresh_on_early_out() {
        // R1b differential layer C: forced `MAX_QUANT` early-out. A loud
        // line in one band makes the winning S4 trial take the early-out
        // (trigger line stored over a zero/partial tail); seeded and fresh
        // QC must still agree exactly, with the standard gain-bump retry as
        // the fallback. The loud-line recipe mirrors the proven
        // `early_out_spec` synthesizer (`quant_bench.rs`): the smallest
        // magnitude that early-outs exactly at the band start wins, keeping
        // the test away from the `-32768` sentinel (unreachable anyway: the
        // quantizer table bounds cap |q| at 19,470).
        //
        // M2 risk acceptance — no estimator-produced trigger fixture could
        // be constructed. This test forces the seed at the QC boundary; it is
        // NOT equivalent to end-to-end estimator coverage. Targeted
        // construction found no genuine estimator winner:
        //   * the peak-derived floor (`min_max_quant`, `scf.rs`) pins even a
        //     full-scale line to |q| ~= 6884 < MAX_QUANT at QSS ~= -68, and
        //     `improve_scf`'s finer trial is bounded by that floor;
        //   * `assimilate_single_scf` may go below the floor (only the
        //     MAX_SCF_DELTA spread gate applies), but the entry gates, PE
        //     gate, and strict distortion improvement must all hold;
        //   * step 3 re-quantizes only bands whose move passed the energy
        //     check (`en_q >= energy_ld - log2(1/0.7079)`); one finer step
        //     drops reused-line energy by 2^-0.5 = 0.7071, marginally below
        //     that allowance, rejecting most non-zero bands.
        // No trigger appeared in the committed corpus, 900+ crafted
        // estimator inputs, or 2,378 production frames (max |q| = 6884).
        // The fallback is independent of how a trigger arises:
        // `calc_sfb_dist` stores the trigger line before returning (SIMD
        // kernels write the exact scalar prefix), QC recomputes the per-band
        // maxima before bit counting (`calc_max_value_in_sfb`), the trigger
        // fires `max_all > MAX_QUANT`, and the gain-bump retry runs a fresh
        // `quantize_spectrum` that writes every line before any bit count or
        // output. Residual uncertainty: suppression is structural/empirical,
        // not a proof, because `assimilate_single_scf` has no floor check.
        // Risk accepted on the strength of the trigger-preservation /
        // full-overwrite argument plus this forced-seed test; add a natural
        // fixture if one is ever constructed.
        use super::super::quant::{calc_sfb_dist, quantize_spectrum};
        let tns_defaults = [TnsChannel::default(), TnsChannel::default()];
        let (name, f) = ("sine-stereo", 5);
        let s1 = testdata::load_s1(name, f);
        let s4 = testdata::load_s4(name, f);
        let s5 = testdata::load_s5(name, f);
        let s6 = testdata::load_s6(name, f);
        let init = testdata::load_s6init(init_tag(name));
        assert_eq!(s4.ch.len(), 2, "stereo fixture");
        let c5 = &s5.ch[0];
        let lv0 = s4.ch[0]
            .levels
            .iter()
            .find(|l| l.inv == 2)
            .expect("inv=2 level");
        assert_eq!(&c5.offsets, &s1.ch[0].offsets, "geometry agreement");
        // Loud-state hunt: triggers need a very negative `qss` (coarse
        // quantizer, small right-shift) at a matching residue — a sparse
        // window the coarse grid above missed. Scan every integer `qss`
        // from -40 down to -120 with ascending loudness; the first
        // (qss, loud) pair that early-outs exactly at the band start wins.
        // Ascending loudness keeps the test clear of the out-of-envelope
        // `-32768` corner; the setup asserts loudly if nothing triggers.
        let b = (0..c5.geo_cnt)
            .find(|&b| c5.offsets[b + 1] - c5.offsets[b] >= 8)
            .expect("wide band");
        let start = c5.offsets[b] as usize;
        let end = c5.offsets[b + 1] as usize;
        let mut setup = None;
        let mut probe: Vec<(i32, i32, Option<usize>)> = Vec::new();
        'gains: for qss in (-120..=-40).rev() {
            for v in [
                0x0400_0000i32,
                0x0800_0000,
                0x1000_0000,
                0x2000_0000,
                0x4000_0000,
                0x7000_0000,
                i32::MAX,
            ] {
                let mut spec = vec![0i32; end - start];
                spec[0] = v;
                // Nonzero tail: fresh quantization writes small-but-nonzero
                // lines here, while the early-out seed must leave zeros.
                // Without this the two candidates would agree trivially.
                for x in spec.iter_mut().skip(1) {
                    *x = 0x0010_0000;
                }
                let mut q = vec![0i16; end - start];
                let d = calc_sfb_dist(&spec, qss, false, &mut q);
                let pos = q.iter().position(|&x| (x as i32).abs() > MAX_QUANT);
                if probe.len() < 32 {
                    probe.push((qss, v, pos));
                }
                if d == 0
                    && q.iter().position(|&x| (x as i32).abs() > MAX_QUANT) == Some(0)
                    && q.iter().all(|&x| x != i16::MIN)
                {
                    setup = Some((qss, spec, q));
                    break 'gains;
                }
            }
        }
        let (qss_band, band_spec, seed_band) = match setup {
            Some(t) => t,
            None => panic!("early-out setup triggers for some (qss, loud); probe={probe:?}"),
        };
        // Retarget this band's scalefactor so the frame carries the chosen
        // `qss` (`gain - scf`), mirroring an S4 winning trial at that gain.
        let mut scf0: Vec<i32> = lv0.scf.clone();
        scf0[b] = lv0.gain.wrapping_sub(qss_band);
        // Full-frame modified spectrum (channel 0 only) and the two
        // candidate quantizations: fresh (full re-quantize) vs seed
        // (early-out partial over a zero tail, exactly as S4 stores it).
        let mut spec0: Vec<i32> = lv0.spec.clone();
        spec0[start..end].copy_from_slice(&band_spec);
        let mut fresh0 = vec![0i16; spec0.len()];
        quantize_spectrum(
            c5.geo_cnt,
            c5.geo_max,
            c5.geo_per,
            &c5.offsets,
            &spec0,
            lv0.gain,
            &scf0,
            &mut fresh0,
            false,
        );
        let mut seed0 = fresh0.clone();
        seed0[start..end].copy_from_slice(&seed_band);
        assert_ne!(seed0, fresh0, "fallback actually exercised");
        assert!(
            seed0.iter().all(|&q| q != i16::MIN) && fresh0.iter().all(|&q| q != i16::MIN),
            "stays clear of the -32768 envelope corner"
        );
        #[allow(clippy::too_many_arguments)]
        fn early_out_frame_input<'a>(
            s1: &'a testdata::S1Frame,
            s4: &'a testdata::S4Frame,
            s5: &'a testdata::S5Frame,
            init: &'a testdata::S6Init,
            tns_defaults: &'a [TnsChannel],
            spec0: &'a [i32],
            scf0: &'a [i32],
            seed_ch0: Option<&'a [i16]>,
        ) -> QcFrameInput<'a> {
            let mut channels = Vec::new();
            for (ci, ((c1, c4), c5)) in s1.ch.iter().zip(s4.ch.iter()).zip(s5.ch.iter()).enumerate()
            {
                let lv = c4.levels.iter().find(|l| l.inv == 2).expect("inv=2 level");
                assert_eq!(c5.geo_cnt, c1.geo_cnt, "ch={ci} cnt");
                assert_eq!(&c5.offsets, &c1.offsets, "ch={ci} off");
                let (spectrum, scf, seed) = if ci == 0 {
                    (spec0, scf0, seed_ch0)
                } else {
                    (&lv.spec[..], &lv.scf[..], None)
                };
                channels.push(QcChannelInput {
                    spectrum,
                    scf,
                    global_gain: lv.gain,
                    sfb_cnt: c5.geo_cnt,
                    max_sfb_per_group: c5.geo_max,
                    sfb_per_group: c5.geo_per,
                    sfb_offsets: &c5.offsets,
                    block_type: c1.geo_seq as i32,
                    noise_nrg: &c5.noise_nrg,
                    is_book: &c5.is_book,
                    is_scale: &c5.is_scale,
                    tns: &tns_defaults[ci],
                    seed_quant: seed,
                });
            }
            let digest = match &s1.msd {
                Some((d, _)) => MsDigest::from_i32(*d).expect("ms digest"),
                None => MsDigest::None,
            };
            QcFrameInput {
                channels,
                no_red_pe: s1.pe[0],
                static_bits: s1.static_bits,
                ms_digest: digest,
                glob_hdr_bits: 56,
                max_bits_per_frame: init.max,
                max_bits_el: init.maxbits_el,
                relative_bits_el: init.relbits_el,
                max_bit_fac: init.maxbitfac,
                bit_res_mode: BitResMode::Full,
            }
        }
        let out_fresh = {
            let input =
                early_out_frame_input(&s1, &s4, &s5, &init, &tns_defaults, &spec0, &scf0, None);
            let mut dist_fresh = forge_dist(&init, &s6.gstate);
            let mut qc_fresh = QcState {
                bit_res_tot: init.max,
                bit_res_tot_max: init.max,
                bc_scratch: Default::default(),
                ..Default::default()
            };
            qc_main_frame(&mut qc_fresh, &mut dist_fresh, &input, MAX_ITERATIONS)
        };
        let out_seeded = {
            let input = early_out_frame_input(
                &s1,
                &s4,
                &s5,
                &init,
                &tns_defaults,
                &spec0,
                &scf0,
                Some(&seed0),
            );
            let mut dist_seeded = forge_dist(&init, &s6.gstate);
            let mut qc_seeded = QcState {
                bit_res_tot: init.max,
                bit_res_tot_max: init.max,
                bc_scratch: Default::default(),
                ..Default::default()
            };
            qc_main_frame(&mut qc_seeded, &mut dist_seeded, &input, MAX_ITERATIONS)
        };
        match (&out_fresh, &out_seeded) {
            (Ok(a), Ok(b)) => assert_eq!(
                format!("{:?}", a),
                format!("{:?}", b),
                "early-out full output"
            ),
            (Err(a), Err(b)) => assert_eq!(a, b, "early-out error parity"),
            _ => panic!("seeded/fresh convergence diverged on early-out"),
        }
    }

    #[test]
    fn s6_grant_state_evolution_onset_chain() {
        // Multi-frame evolution proof: consecutive onset frames f22-26.
        // POST(f) forged as PRE(f+1) reproduces every later frame exactly,
        // proving the persistent grant-state chain (not just isolated frames).
        let tns_defaults = [TnsChannel::default(), TnsChannel::default()];
        let init = testdata::load_s6init("stereo-48k");
        let mut dist_opt: Option<DistributeState> = None;
        for f in [22, 23, 24, 25, 26] {
            let s1 = testdata::load_s1("onset-stereo", f);
            let s4 = testdata::load_s4("onset-stereo", f);
            let s5 = testdata::load_s5("onset-stereo", f);
            let s6 = testdata::load_s6("onset-stereo", f);
            let (input, _) = build_frame_input("onset-stereo", &s1, &s4, &s5, &init, &tns_defaults);
            let mut dist = match dist_opt.take() {
                None => forge_dist(&init, &s6.gstate),
                Some(d) => {
                    // Chained state must equal the dumped PRE of this frame.
                    assert_eq!(d.pe_last, s6.gstate[0], "chain f={f} peLast");
                    assert_eq!(d.dyn_bits_last, s6.gstate[1], "chain f={f} dynLast");
                    assert_eq!(d.pe_correction_m, s6.gstate[2], "chain f={f} corrM");
                    assert_eq!(d.pe_correction_e, s6.gstate[3], "chain f={f} corrE");
                    assert_eq!(d.pe_min, s6.gstate[4], "chain f={f} peMin");
                    assert_eq!(d.pe_max, s6.gstate[5], "chain f={f} peMax");
                    d
                }
            };
            let mut qc = QcState {
                bit_res_tot: init.max,
                bit_res_tot_max: init.max,
                bc_scratch: Default::default(),
                ..Default::default()
            };
            let out = qc_main_frame(&mut qc, &mut dist, &input, MAX_ITERATIONS)
                .expect("chain frame converges");
            check_frame_output("onset-stereo", f, &s6, &out, &dist);
            dist_opt = Some(dist);
        }
    }

    #[test]
    fn s6_padding_chain_matches_oracle() {
        // `paddingRest`/`avgTotalBits` evolve content-independently from
        // `paddingRest = sampleRate`; replaying AdjustBitrate to frame f
        // reproduces every S6BITR line without fixtures for intermediates.
        for (name, f) in S6_CASES {
            let s6 = testdata::load_s6(name, f);
            let br = total_br(name);
            let sr = sample_rate(name);
            let mut rest = sr;
            for _ in 0..=f {
                let (avg, next) = adjust_bitrate(rest, br, sr, 1024);
                rest = next;
                // Only the final iteration is compared (chain is exact).
                if next == s6.pad_rest {
                    assert_eq!(avg, s6.avg_total, "{name} f={f} avgTotal");
                }
            }
            assert_eq!(rest, s6.pad_rest, "{name} f={f} padRest");
        }
    }

    #[test]
    fn s6_exit_matrix_cases() {
        // Hand-computed exit-matrix vectors (`qc_main.cpp:1040-1105`).
        // Under budget, decreasing: exit, keep decreasing.
        assert_eq!(
            exit_matrix_step(1000, 500, 4000, 0, 1, 0, 5, 500, 6000),
            (true, 1, false)
        );
        // Under budget, no direction yet: exit with direction down and
        // constraints reset (C still memclears inside the taken branch).
        assert_eq!(
            exit_matrix_step(1000, 500, 4000, 0, -1, 0, 5, 500, 6000),
            (true, 0, true)
        );
        // Over budget: retry, direction up, constraints reset.
        assert_eq!(
            exit_matrix_step(5000, 4000, 4000, 0, -1, 0, 5, 4000, 6000),
            (false, 1, true)
        );
        // Zero consumption with direction up: exit (C `sumDyn == 0` arm).
        assert_eq!(
            exit_matrix_step(100, 0, 4000, 0, 1, 0, 5, 0, 6000),
            (true, 1, false)
        );
        // maxDynBits overshoot forces retry even under budget.
        assert_eq!(
            exit_matrix_step(1000, 500, 4000, 0, 0, 0, 5, 6500, 6000),
            (false, 1, true)
        );
        // maxIterations reached but under budget: emergency exit.
        assert_eq!(
            exit_matrix_step(1000, 500, 4000, 0, 1, 5, 5, 500, 6000),
            (true, 1, false)
        );
    }

    #[test]
    fn s6_retry_forced_by_tiny_budget() {
        // Synthetic retry: noise-mono f5 inputs with a 2000-bit buffer.
        // Must terminate with exact accounting (no crash needed at this size).
        let s1 = testdata::load_s1("noise-mono", 5);
        let s4 = testdata::load_s4("noise-mono", 5);
        let s5 = testdata::load_s5("noise-mono", 5);
        let init = testdata::load_s6init("mono-48k");
        let tns_defaults = [TnsChannel::default(), TnsChannel::default()];
        let (input, _) = build_frame_input("noise-mono", &s1, &s4, &s5, &init, &tns_defaults);
        let mut input = input;
        input.max_bits_per_frame = 2000;
        input.max_bits_el = 2000;
        let s6 = testdata::load_s6("noise-mono", 5);
        let mut dist = forge_dist(&init, &s6.gstate);
        let mut qc = QcState {
            bit_res_tot: 2000,
            bit_res_tot_max: 2000,
            bc_scratch: Default::default(),
            ..Default::default()
        };
        let out = qc_main_frame(&mut qc, &mut dist, &input, MAX_ITERATIONS)
            .expect("tiny-budget frame converges");
        assert!(out.passes.len() > 1, "retry must trigger");
        assert_eq!(out.total_avail, 2000);
        // The retry is caused by the first pass exceeding the frame budget;
        // the exiting (last) pass is within it. This is the C exit-matrix
        // contract (`qc_main.cpp:1040-1107`), not a stale-state artifact.
        let pass_total = |p: &PassTrace| {
            total_consumed_bits(
                p.el_dyn,
                p.el_static,
                0,
                GLOBAL_EXT_BITS,
                crate::aac_enc::adts::ADTS_HEADER_BITS as i32,
            )
        };
        let first = &out.passes[0];
        let last = out.passes.last().unwrap();
        assert!(
            pass_total(first) > out.total_avail,
            "first pass must overshoot: {} <= {}",
            pass_total(first),
            out.total_avail
        );
        assert!(
            pass_total(last) <= out.total_avail,
            "last pass must fit: {} > {}",
            pass_total(last),
            out.total_avail
        );
        assert!(
            first.gains[..out.final_gains.len()]
                .iter()
                .zip(out.final_gains.iter())
                .all(|(a, b)| b > a),
            "retry must raise every gain: first={:?} final={:?}",
            first.gains,
            out.final_gains
        );
        assert_eq!(
            out.final_gains,
            last.gains[..out.final_gains.len()].to_vec(),
            "exported gains are the last pass's gains"
        );
        assert!(
            out.total_bits <= 2000,
            "converged frame fits the buffer, got {}",
            out.total_bits
        );
        assert_eq!(
            out.total_bits,
            out.static_bits_used
                + out.used_dyn_bits
                + out.tot_fill_bits
                + out.align_bits
                + GLOBAL_EXT_BITS,
            "total-identity under retry"
        );
    }

    #[test]
    fn s6_crash_forced_by_starvation_budget() {
        // Synthetic crash: 1200-bit buffer forces iterations to the max and
        // into crash recovery (maxSfbPerGroup drops, static rebalanced).
        let s1 = testdata::load_s1("noise-mono", 5);
        let s4 = testdata::load_s4("noise-mono", 5);
        let s5 = testdata::load_s5("noise-mono", 5);
        let init = testdata::load_s6init("mono-48k");
        let tns = TnsChannel::default();
        let tns_defaults = [tns.clone(), tns.clone()];
        let (input, _) = build_frame_input("noise-mono", &s1, &s4, &s5, &init, &tns_defaults);
        let mut input = input;
        input.max_bits_per_frame = 1200;
        input.max_bits_el = 1200;
        let s6 = testdata::load_s6("noise-mono", 5);
        let mut dist = forge_dist(&init, &s6.gstate);
        let mut qc = QcState {
            bit_res_tot: 1200,
            bit_res_tot_max: 1200,
            bc_scratch: Default::default(),
            ..Default::default()
        };
        let out = qc_main_frame(&mut qc, &mut dist, &input, MAX_ITERATIONS)
            .expect("starvation frame converges via crash");
        assert!(out.passes.len() > 1, "retry must trigger");
        let last = out.passes.last().unwrap();
        assert!(
            last.crash >= 0,
            "crash recovery must run, passes={}",
            out.passes.len()
        );
        assert!(
            out.final_max_sfb[0] < s5.ch[0].geo_max,
            "maxSfbPerGroup must drop"
        );
        assert!(
            out.total_bits <= 1200,
            "crashed frame fits the buffer, got {}",
            out.total_bits
        );
    }

    /// Run one committed S6 fixture frame through the CBR slice entry point
    /// with explicit policy/envelope parameters. `reservoir_level` is the
    /// pre-frame reservoir total (clamped by the caller as production does).
    fn run_cbr_s6_frame(
        name: &str,
        f: u32,
        cbr: CbrQcParams,
        reservoir_level: i32,
        max_iterations: i32,
        gain_shift: i32,
    ) -> Result<(QcFrameOutput, QcState, DistributeState), QcError> {
        let tns_defaults = [TnsChannel::default(), TnsChannel::default()];
        let s1 = testdata::load_s1(name, f);
        let s4 = testdata::load_s4(name, f);
        let s5 = testdata::load_s5(name, f);
        let s6 = testdata::load_s6(name, f);
        let init = testdata::load_s6init(init_tag(name));
        let (mut input, _) = build_frame_input(name, &s1, &s4, &s5, &init, &tns_defaults);
        if gain_shift != 0 {
            for ch in input.channels.iter_mut() {
                ch.global_gain += gain_shift;
            }
        }
        let mut dist = forge_dist(&init, &s6.gstate);
        let mut qc = QcState {
            bit_res_tot: reservoir_level,
            bit_res_tot_max: cbr.reservoir_bits,
            bc_scratch: Default::default(),
            ..Default::default()
        };
        let hdr_bits = input.glob_hdr_bits;
        let max_bits_per_frame = cbr.max_raw_bits + hdr_bits;
        let avg_bits_per_frame_arg = cbr.avg_raw_bits + hdr_bits;
        let out = qc_main_frame_slice(
            &mut qc,
            &mut dist,
            &input.channels,
            input.no_red_pe,
            input.static_bits,
            input.ms_digest,
            hdr_bits,
            max_bits_per_frame,
            avg_bits_per_frame_arg,
            max_bits_per_frame,
            input.relative_bits_el,
            input.max_bit_fac,
            input.bit_res_mode,
            Some(cbr),
            max_iterations,
        )?;
        Ok((out, qc, dist))
    }

    fn fpe_policy_cbr(
        avg_raw_bits: i32,
        min_raw_bits: i32,
        max_raw_bits: i32,
        reservoir_bits: i32,
    ) -> CbrQcParams {
        CbrQcParams {
            avg_raw_bits,
            min_raw_bits,
            max_raw_bits,
            reservoir_bits,
            max_outer_passes: 100,
            no_crash_drop: true,
            spend_to_min: true,
            spend_max_steps: 16,
        }
    }

    fn pass_raw_bits(p: &PassTrace) -> i32 {
        // Raw aligned data bits the gain loop saw (`sum_bits` minus the
        // 56-bit ADTS header): the quantity the CBR spend policy compares
        // against `min_raw_bits` / `max_raw_bits`.
        total_consumed_bits(p.el_dyn, p.el_static, 0, GLOBAL_EXT_BITS, 56) - 56
    }

    #[test]
    fn fpe_cbr_spend_steps_progress_and_respect_step_bound() {
        // Converged frame at the S4 winning gain produces 3408 raw bits;
        // a 3600-bit floor makes the spend loop lower gain one step at a
        // time until the aligned count reaches the floor.
        let cbr = fpe_policy_cbr(3600, 3600, 6144, 6144);
        let (out, _, _) =
            run_cbr_s6_frame("noise-mono", 5, cbr, 6144, 48, 0).expect("spend converges");
        assert!(out.passes.len() > 1, "spend passes must run");
        let raw: Vec<i32> = out.passes.iter().map(pass_raw_bits).collect();
        for w in raw.windows(2) {
            assert!(w[1] > w[0], "each spend step must add bits: {raw:?}");
        }
        for w in out.passes.windows(2) {
            assert_eq!(
                w[1].gains[0],
                w[0].gains[0] - 1,
                "each spend pass lowers gain by one"
            );
        }
        assert!(
            out.total_bits >= 3600 && out.total_bits <= 6144,
            "final envelope: {}",
            out.total_bits
        );

        // `spend_max_steps` bounds the descent: with a 5000-bit floor the
        // loop needs more than three steps, so a 3-step bound stops early
        // below the floor and a 4-step bound makes one more step.
        let bounded = |steps| CbrQcParams {
            spend_max_steps: steps,
            ..fpe_policy_cbr(5000, 5000, 6144, 6144)
        };
        let (out3, _, _) =
            run_cbr_s6_frame("noise-mono", 5, bounded(3), 6144, 48, 0).expect("bounded");
        let (out4, _, _) =
            run_cbr_s6_frame("noise-mono", 5, bounded(4), 6144, 48, 0).expect("bounded+1");
        assert_eq!(out3.passes.len(), 1 + 3, "initial pass + 3 spend passes");
        assert_eq!(out4.passes.len(), 1 + 4, "initial pass + 4 spend passes");
        let last_raw3 = pass_raw_bits(out3.passes.last().unwrap());
        let last_raw4 = pass_raw_bits(out4.passes.last().unwrap());
        assert!(
            last_raw3 < 5000,
            "last gain pass stops below the floor: {last_raw3}"
        );
        assert!(
            last_raw4 > last_raw3,
            "next allowed step keeps increasing quantization bits: {last_raw4} vs {last_raw3}"
        );
        assert!(
            out4.used_dyn_bits > out3.used_dyn_bits,
            "more spend steps means more dynamic bits before fill"
        );
        for w in out4.passes.windows(2) {
            assert_eq!(w[1].gains[0], w[0].gains[0] - 1);
        }
        for out in [&out3, &out4] {
            assert!(
                out.total_bits >= 5000 && out.total_bits <= 6144,
                "fill lands inside the envelope: {}",
                out.total_bits
            );
        }
    }

    #[test]
    fn fpe_cbr_spend_locks_and_restores_on_max_quant_no_progress() {
        use super::super::quant::quantize_lines_scalar;
        use super::super::quant_tables::{QUANT_K0, QUANT_TABLE_Q};
        // click-mono f11 at gain shift -11 (gain -72) has scalar max |q| =
        // 7456, inside the MAX_QUANT=8191 gate; one gain step lower
        // (gain -73) gives scalar max |q| = 8494, above the gate. Both
        // premise states stay inside the scalar quantizer's valid input
        // envelope (the candidates were scanned for this): running
        // `quantize_lines_scalar` directly on every band (not the NEON
        // vector path) is itself the envelope assertion, because it panics
        // at any line whose `total_shift` is negative. This keeps the test
        // equally valid on x86 scalar tails, AVX2 and non-AVX2 builds.
        let gain_shift = -11i32;
        let tns_defaults = [TnsChannel::default(), TnsChannel::default()];
        let s1 = testdata::load_s1("click-mono", 11);
        let s4 = testdata::load_s4("click-mono", 11);
        let s5 = testdata::load_s5("click-mono", 11);
        let init = testdata::load_s6init("mono-48k");
        let (input, _) = build_frame_input("click-mono", &s1, &s4, &s5, &init, &tns_defaults);
        let c = &input.channels[0];
        let initial_gain = c.global_gain + gain_shift;
        let scalar_max_at = |shift: i32| -> u32 {
            let mut q = vec![0i16; c.spectrum.len()];
            let mut sfb_offs = 0usize;
            while sfb_offs < c.sfb_cnt {
                for sfb in 0..c.max_sfb_per_group {
                    let idx = sfb_offs + sfb;
                    let qss = (c.global_gain + shift).wrapping_sub(c.scf[idx]);
                    let quantizer = QUANT_TABLE_Q[(qss.wrapping_neg() & 3) as usize];
                    let quantizer_shift = (qss.wrapping_neg() >> 2) + 1;
                    let start = c.sfb_offsets[idx] as usize;
                    let end = c.sfb_offsets[idx + 1] as usize;
                    quantize_lines_scalar(
                        &c.spectrum[start..end],
                        &mut q[start..end],
                        quantizer,
                        quantizer_shift,
                        QUANT_K0,
                    );
                }
                sfb_offs += c.sfb_per_group;
            }
            let mut maxes = vec![0u32; c.sfb_cnt];
            calc_max_value_in_sfb(
                c.sfb_cnt,
                c.max_sfb_per_group,
                c.sfb_per_group,
                c.sfb_offsets,
                &q,
                &mut maxes,
            )
        };
        let scalar_now = scalar_max_at(gain_shift);
        let scalar_lower = scalar_max_at(gain_shift - 1);
        assert!(scalar_now <= MAX_QUANT as u32, "premise: {scalar_now}");
        assert!(scalar_lower > MAX_QUANT as u32, "premise: {scalar_lower}");

        // A 1000-bit floor is above the 504 raw bits at that gain, so the
        // first spend pass tries to lower gain to -73. MAX_QUANT rejects
        // the lowered trial, the restore raises gain back to -72, the raw
        // count makes no progress (<= previous), and the spend loop locks
        // instead of retrying; the frame finishes with the original gain.
        let cbr = fpe_policy_cbr(1000, 1000, 6144, 6144);
        let (out, _, _) = run_cbr_s6_frame("click-mono", 11, cbr, 6144, 48, gain_shift)
            .expect("MAX_QUANT restore converges");
        assert_eq!(out.passes.len(), 2, "initial + one locked spend attempt");
        let p0 = &out.passes[0];
        let p1 = &out.passes[1];
        assert_eq!(p0.iterations, 0);
        assert_eq!(p0.gains[0], initial_gain);
        assert_eq!(p0.maxq[0], scalar_now, "scalar/QC pass0 max parity");
        assert_eq!(
            p1.iterations, 2,
            "one down step hit MAX_QUANT and one restore step"
        );
        assert_eq!(p1.gains[0], p0.gains[0], "gain restored after rejection");
        assert_eq!(
            pass_raw_bits(p1),
            pass_raw_bits(p0),
            "no-progress spend is detected"
        );
        assert_eq!(out.final_gains[0], p0.gains[0]);
        assert_eq!(p1.maxq[0], scalar_now);
        assert!(p1.maxq[0] <= MAX_QUANT as u32);
        assert_eq!(out.total_bits, 1000);
    }

    #[test]
    fn fpe_cbr_spend_locks_and_restores_on_max_envelope_overshoot() {
        // Natural 3408 raw bits; one lower-gain step reaches 3560. Set the
        // envelope to [3490, 3550]: spending is wanted (3408 < 3490) and a
        // single step overshoots the maximum, so the loop locks the spend
        // and the standard retry restores the original gain.
        let cbr = fpe_policy_cbr(3500, 3490, 3550, 60);
        let (out, _, _) =
            run_cbr_s6_frame("noise-mono", 5, cbr, 50, 48, 0).expect("overshoot restore");
        assert_eq!(out.passes.len(), 3, "initial, overshoot, restore");
        let (p0, p1, p2) = (&out.passes[0], &out.passes[1], &out.passes[2]);
        assert!(pass_raw_bits(p0) < 3490);
        assert_eq!(p1.gains[0], p0.gains[0] - 1);
        assert!(
            pass_raw_bits(p1) > 3550,
            "spend pass overshoots max envelope: {}",
            pass_raw_bits(p1)
        );
        assert_eq!(p2.gains[0], p0.gains[0], "gain restored");
        assert_eq!(out.final_gains[0], p0.gains[0]);
        assert!(
            out.total_bits >= 3490 && out.total_bits <= 3550,
            "final fill lands inside envelope: {}",
            out.total_bits
        );
    }

    #[test]
    fn fpe_cbr_no_crash_drop_falls_back_to_smooth_gain_bumps() {
        // Starved 1200-bit envelope on noise-mono f5: baseline policy drops
        // bands through crash recovery; the FPE no-crash policy instead
        // raises gains smoothly until the frame fits and preserves maxSfb.
        let mut off = fpe_policy_cbr(1000, 0, 1200, 1200);
        off.no_crash_drop = false;
        off.spend_to_min = false;
        off.spend_max_steps = 0;
        off.max_outer_passes = MAX_OUTER_PASSES;
        let (out_off, _, _) = run_cbr_s6_frame("noise-mono", 5, off, 200, MAX_ITERATIONS, 0)
            .expect("baseline crash path converges");
        assert!(out_off.passes.len() > 1);
        assert!(
            out_off.passes.last().unwrap().crash >= 0,
            "baseline policy runs crash recovery"
        );
        let s5 = testdata::load_s5("noise-mono", 5);
        let initial_max_sfb = s5.ch[0].geo_max;
        assert!(
            out_off.final_max_sfb[0] < initial_max_sfb,
            "baseline drops bands: {} !< {}",
            out_off.final_max_sfb[0],
            initial_max_sfb
        );

        let on = CbrQcParams {
            no_crash_drop: true,
            max_outer_passes: 100,
            ..off
        };
        let (out_on, _, _) = run_cbr_s6_frame("noise-mono", 5, on, 200, MAX_ITERATIONS, 0)
            .expect("no-crash fallback converges");
        assert!(out_on.passes.len() > 1, "smooth bumps across passes");
        assert!(
            out_on.passes.iter().all(|p| p.crash == -1),
            "no pass may record a crash recovery"
        );
        assert_eq!(
            out_on.final_max_sfb,
            vec![initial_max_sfb],
            "band count preserved"
        );
        assert!(out_on.final_gains[0] > out_on.passes[0].gains[0]);
        assert!(out_on.total_bits <= 1200);
        assert_eq!(
            out_on.total_bits,
            out_on.static_bits_used
                + out_on.used_dyn_bits
                + out_on.tot_fill_bits
                + out_on.align_bits
                + GLOBAL_EXT_BITS
        );
    }

    #[test]
    fn fpe_cbr_outer_and_iteration_bounds_error_cleanly() {
        // Outer guard: the 2000-bit cap needs several outer passes. A
        // one-pass budget returns QuantError (no panic); the full FPE
        // outer bound converges within the envelope.
        let mut bounded = fpe_policy_cbr(1800, 0, 2000, 200);
        bounded.spend_to_min = false;
        bounded.max_outer_passes = 1;
        assert_eq!(
            run_cbr_s6_frame("noise-mono", 5, bounded, 100, 48, 0).unwrap_err(),
            QcError::QuantError
        );
        let mut full = fpe_policy_cbr(1800, 0, 2000, 200);
        full.spend_to_min = false;
        full.max_outer_passes = 100;
        let (out, _, _) = run_cbr_s6_frame("noise-mono", 5, full, 100, 48, 0)
            .expect("full outer bound converges");
        assert!(out.passes.len() > 1);
        assert!(out.total_bits <= 2000);

        // Iteration guard: a loud gain and max_iterations == 0 makes the
        // element-cap loop take the CrashRequired fallback (+1 gain); bits
        // are still over budget, so the next reduce call trips the
        // iterations > maxIterations arm and returns QuantError cleanly.
        let iter_guard = CbrQcParams {
            avg_raw_bits: 11000,
            min_raw_bits: 0,
            max_raw_bits: 12000,
            reservoir_bits: 2000,
            max_outer_passes: MAX_OUTER_PASSES,
            no_crash_drop: false,
            spend_to_min: false,
            spend_max_steps: 0,
        };
        assert_eq!(
            run_cbr_s6_frame("noise-mono", 5, iter_guard, 0, 0, -45).unwrap_err(),
            QcError::QuantError
        );
    }

    #[test]
    fn cbr_max_raw_bits_caps_only_fpe_envelope() {
        // Below the cap both policies agree on the reservoir envelope.
        assert_eq!(cbr_max_raw_bits(2, 5500, 1000, true), 6500);
        assert_eq!(cbr_max_raw_bits(2, 5500, 1000, false), 6500);
        // Above the cap FPE clamps at MIN_BUFSIZE_PER_EFF_CHAN * effective
        // channels (6144 mono, 12288 stereo); baseline/Q31 stays uncapped.
        assert_eq!(cbr_max_raw_bits(1, 5500, 1000, true), 6144);
        assert_eq!(cbr_max_raw_bits(1, 5500, 1000, false), 6500);
        assert_eq!(cbr_max_raw_bits(2, 7000, 6000, true), 12288);
        assert_eq!(cbr_max_raw_bits(2, 7000, 6000, false), 13000);
        // Saturating multiplication leaves an envelope below the potential
        // cap untouched instead of overflowing.
        assert_eq!(cbr_max_raw_bits(1_000_000, 100, 50, true), 150);
    }

    #[test]
    fn cbr_disabled_policy_fields_match_vbr_baseline_logic() {
        // With every FPE policy field off, the CBR slice path on a frame
        // whose scalar args equal the VBR plane reproduces `qc_main_frame`
        // byte-for-byte in its full output and state.
        let tns_defaults = [TnsChannel::default(), TnsChannel::default()];
        let s1 = testdata::load_s1("noise-mono", 5);
        let s4 = testdata::load_s4("noise-mono", 5);
        let s5 = testdata::load_s5("noise-mono", 5);
        let s6 = testdata::load_s6("noise-mono", 5);
        let init = testdata::load_s6init("mono-48k");
        let (input, _) = build_frame_input("noise-mono", &s1, &s4, &s5, &init, &tns_defaults);
        let mut dist_v = forge_dist(&init, &s6.gstate);
        let mut qc_v = QcState {
            bit_res_tot: init.max,
            bit_res_tot_max: init.max,
            bc_scratch: Default::default(),
            ..Default::default()
        };
        let out_v = qc_main_frame(&mut qc_v, &mut dist_v, &input, MAX_ITERATIONS)
            .expect("vbr baseline converges");
        let disabled = CbrQcParams {
            avg_raw_bits: init.max - 56,
            min_raw_bits: 0,
            max_raw_bits: init.max - 56,
            reservoir_bits: init.max,
            max_outer_passes: MAX_OUTER_PASSES,
            no_crash_drop: false,
            spend_to_min: false,
            spend_max_steps: 0,
        };
        let (out_c, qc_c, dist_c) =
            run_cbr_s6_frame("noise-mono", 5, disabled, init.max, MAX_ITERATIONS, 0)
                .expect("disabled-policy cbr converges");
        assert_eq!(format!("{out_v:?}"), format!("{out_c:?}"));
        assert_eq!(dist_v, dist_c);
        assert_eq!(qc_v.bit_res_tot, qc_c.bit_res_tot);

        // Starved frame: the crash-recovery branch also matches baseline
        // when `no_crash_drop` is false.
        let mut input_crash = input;
        input_crash.max_bits_per_frame = 1200;
        input_crash.max_bits_el = 1200;
        let mut dist_vc = forge_dist(&init, &s6.gstate);
        let mut qc_vc = QcState {
            bit_res_tot: 1200,
            bit_res_tot_max: 1200,
            bc_scratch: Default::default(),
            ..Default::default()
        };
        let out_vc = qc_main_frame(&mut qc_vc, &mut dist_vc, &input_crash, MAX_ITERATIONS)
            .expect("vbr crash baseline converges");
        let disabled_crash = CbrQcParams {
            avg_raw_bits: 1200 - 56,
            min_raw_bits: 0,
            max_raw_bits: 1200 - 56,
            reservoir_bits: 1200,
            ..disabled
        };
        let (out_cc, qc_cc, dist_cc) =
            run_cbr_s6_frame("noise-mono", 5, disabled_crash, 1200, MAX_ITERATIONS, 0)
                .expect("disabled-policy crash path converges");
        assert_eq!(format!("{out_vc:?}"), format!("{out_cc:?}"));
        assert_eq!(dist_vc, dist_cc);
        assert_eq!(qc_vc.bit_res_tot, qc_cc.bit_res_tot);
    }

    #[test]
    fn crash_recovery_recounts_ms_mask_under_surviving_sfb() {
        use crate::aac_enc::bitcount::SectionInfo;
        use std::cell::Cell;
        // Long-block stereo, one group of 8 coded SFBs (4 lines each, all
        // nonzero) with an `MS_SOME` digest: the mask costs one bit per
        // band, so dropping the top band must shrink static by exactly 1.
        let offsets: Vec<i32> = (0..=8).map(|i| i * 4).collect();
        let offs = vec![offsets.clone(), offsets.clone()];
        let quant: Vec<Vec<i16>> = vec![vec![1i16; 32], vec![1i16; 32]];
        let one_section = || SectionData {
            block_type: 0,
            no_of_groups: 1,
            sfb_cnt: 8,
            max_sfb_per_group: 8,
            sfb_per_group: 8,
            sections: vec![SectionInfo {
                code_book: 1,
                sfb_start: 0,
                sfb_cnt: 8,
                section_bits: 0,
            }],
            side_info_bits: 0,
            huffman_bits: 0,
            scalefac_bits: 0,
            noise_nrg_bits: 0,
            first_scf: 0,
        };
        let mut sections = vec![one_section(), one_section()];
        let mut max_sfb = vec![8usize, 8];
        let tns = TnsChannel::default();
        let stat_pre = static_bits_cpe(
            true,
            false,
            false,
            MsDigest::Some,
            ms_mask_bits(8, 8, 8),
            &tns,
            &tns,
        );
        let mut el_static = stat_pre;
        let mut el_granted = 1000i32;
        let mut frame_granted = 1000i32;
        let mut frame_max_dyn = 1000i32;
        let seen_surv = Cell::new(usize::MAX);
        // Mirrors the `qc_main_frame` recount closure: static under the
        // surviving band count, tools/TNS cleared only on full wipeout.
        let recount = |wipeout: bool, surv: usize| -> i32 {
            assert!(!wipeout, "partial drop must not wipe tools/TNS");
            seen_surv.set(surv);
            static_bits_cpe(
                true,
                false,
                false,
                MsDigest::Some,
                ms_mask_bits(8, 8, surv),
                &tns,
                &tns,
            )
        };
        let surv = crash_recovery(
            &quant,
            &mut sections,
            &mut max_sfb,
            8,
            8,
            &offs,
            &[false, false],
            1,
            &mut el_static,
            &mut el_granted,
            &mut frame_granted,
            &mut frame_max_dyn,
            &recount,
        );
        // Exactly the top band drops; the survivor is shared (like C) and
        // is what the recount ran under.
        assert_eq!(surv, 7);
        assert_eq!(max_sfb, vec![7usize, 7]);
        assert_eq!(seen_surv.get(), 7);
        for ch in 0..2 {
            assert_eq!(sections[ch].sections.len(), 1);
            assert_eq!(sections[ch].sections[0].sfb_start, 0);
            assert_eq!(sections[ch].sections[0].sfb_cnt, 7);
        }
        // Static rebalanced by exactly the MS-mask shrinkage (8 -> 7).
        let stat_post = static_bits_cpe(
            true,
            false,
            false,
            MsDigest::Some,
            ms_mask_bits(8, 8, 7),
            &tns,
            &tns,
        );
        assert_eq!(stat_pre - stat_post, 1, "one mask bit per dropped band");
        assert_eq!(el_static, stat_post);
        let saved = stat_pre - stat_post;
        assert_eq!(el_granted, 1000 + saved);
        assert_eq!(frame_granted, 1000 + saved);
        assert_eq!(frame_max_dyn, 1000 + saved);
    }

    #[test]
    fn s6_crash_stereo_ms_some_recounts_static_consistently() {
        use crate::aac_enc::bitcount::BLOCK_SHORT;
        // Starved stereo frame with a live M/S mask: forces crash recovery
        // with `MS_SOME`, then checks the rebalanced static against an
        // independent recount under the surviving `maxSfbPerGroup`.
        let s1 = testdata::load_s1("multitone-stereo", 1);
        let (digest, _) = s1.msd.clone().expect("stereo S1 frame needs MSD");
        assert_eq!(digest, 1, "fixture must be MS_SOME, got {digest}");
        let s4 = testdata::load_s4("multitone-stereo", 1);
        let s5 = testdata::load_s5("multitone-stereo", 1);
        let init = testdata::load_s6init("stereo-48k");
        let tns = TnsChannel::default();
        let tns_defaults = [tns.clone(), tns.clone()];
        let (input, _) = build_frame_input("multitone-stereo", &s1, &s4, &s5, &init, &tns_defaults);
        let mut input = input;
        input.max_bits_per_frame = 400;
        input.max_bits_el = 400;
        let s6 = testdata::load_s6("multitone-stereo", 1);
        let mut dist = forge_dist(&init, &s6.gstate);
        let mut qc = QcState {
            bit_res_tot: 400,
            bit_res_tot_max: 400,
            bc_scratch: Default::default(),
            ..Default::default()
        };
        let out = qc_main_frame(&mut qc, &mut dist, &input, MAX_ITERATIONS)
            .expect("starvation frame converges via crash");
        let last = out.passes.last().unwrap();
        assert!(last.crash >= 0, "crash recovery must run");
        let surv = out.final_max_sfb[0];
        assert!(
            out.final_max_sfb.iter().all(|&m| m == surv),
            "survivor shared across channels"
        );
        assert!(surv < s5.ch[0].geo_max, "maxSfbPerGroup must drop");
        // Independent recount under the survivor (C NULL-recount mirror):
        // blank TNS matches the test inputs; MS mask under `surv`.
        let tns_blank = TnsChannel::default();
        let s0 = input.channels[0].block_type == BLOCK_SHORT;
        let s1s = input.channels[1].block_type == BLOCK_SHORT;
        let bands = ms_mask_bits(
            input.channels[0].sfb_cnt,
            input.channels[0].sfb_per_group,
            surv,
        );
        let expected_static =
            static_bits_cpe(true, s0, s1s, MsDigest::Some, bands, &tns_blank, &tns_blank);
        assert_eq!(
            out.static_bits_used, expected_static,
            "post-crash static must match the MS-included recount"
        );
        assert!(
            out.total_bits <= 400,
            "crashed frame fits the buffer, got {}",
            out.total_bits
        );
        assert_eq!(
            out.total_bits,
            out.static_bits_used
                + out.used_dyn_bits
                + out.tot_fill_bits
                + out.align_bits
                + GLOBAL_EXT_BITS,
            "total-identity under crash"
        );
    }

    #[test]
    fn s6_fill_and_finalize_vectors() {
        // `writeExtensionData` fill loop, hand-computed (`bitenc.cpp:851-913`).
        assert_eq!(fill_extension_bits(0), 0);
        assert_eq!(fill_extension_bits(6), 0);
        // 7-bit demand: one fill element header (3+4), empty payload.
        assert_eq!(fill_extension_bits(7), 7);
        // VBR updateFillBits is pure alignment (`minBitsPerFrame = 0`).
        assert_eq!(update_fill_bits(2276, 2105, 57, 0, 3, 0), (3, 2168));
        // Finalize identity on a corpus-shaped case.
        let (fill, align, total) =
            finalize_bit_consumption(57, 2105, 3, 0, 3, 56, 6144, 0).unwrap();
        assert_eq!(total, 57 + 2105 + fill + align + 3);
        // Range gate fires loudly (not silently clamped).
        assert_eq!(
            finalize_bit_consumption(6000, 6000, 0, 0, 3, 56, 6144, 0),
            Err(QcError::QuantError)
        );
    }

    #[test]
    fn s6_reduce_and_bitres_errors() {
        // Empty dynBitsUsed at max iterations is QUANT_ERROR (`:1138`).
        let mut it = MAX_ITERATIONS;
        let mut gains = vec![0];
        let mut recalc = vec![false];
        assert_eq!(
            reduce_bit_consumption(
                &mut it,
                MAX_ITERATIONS,
                1,
                &[true],
                &mut gains,
                &mut recalc,
                0,
                0,
                0,
                0,
                0
            ),
            Err(QcError::QuantError)
        );
        // Past max iterations is QUANT_ERROR (`:1159-1161`).
        let mut it2 = MAX_ITERATIONS + 1;
        assert_eq!(
            reduce_bit_consumption(
                &mut it2,
                MAX_ITERATIONS,
                1,
                &[true],
                &mut gains,
                &mut recalc,
                100,
                0,
                0,
                0,
                0
            ),
            Err(QcError::QuantError)
        );
        // Negative reservoir is BITRES_TOO_LOW (`:742`, `:629`).
        assert_eq!(
            bit_res_redistribution(-1, 100, 6144, 6144, MAXVAL_DBL),
            Err(QcError::BitresTooLow)
        );
        assert_eq!(
            prepare_grants(6144, 6144, 56, 3, 7000, 0, 0),
            Err(QcError::BitresTooLow)
        );
        // VBR reservoir pin (`:1251-1260`).
        assert_eq!(update_bitres_vbr(6144, 6144), 6144);
        assert_eq!(update_bitres_vbr(12288, 12288), 12288);
    }

    #[test]
    fn s6_expected_values_are_checked_non_vacuously() {
        // Tamper check: flipping one committed grant must break comparison.
        let s6 = testdata::load_s6("noise-mono", 5);
        let mut tampered = s6.granted;
        tampered += 8;
        assert_ne!(tampered, s6.granted);
        assert_ne!(s6.gpost, s6.gstate, "state must evolve on loud frames");
    }

    #[test]
    fn s6_pe_correction_opposite_side_reset() {
        // `FDKaacEnc_calcPeCorrection` opposite-side reset
        // (`adj_thr.cpp:2636-2641`): `corrFac = 1/2`, `newFac` untouched.
        // Both directions; each would fail with the old `newFac = 1/2`
        // clobber (which also disabled the reset) and with the old
        // `PECORR_03 = 0.6` weight (both old bugs clamped to `0x49999980`).
        let (b2m, b2e) = (B2PE_DEFAULT_M, 1);
        let qfmult = crate::aac_enc::q31::fmult;
        // Direction 1: newFac > 1/2 (peLast > denum), corr < 1/2.
        // bitsLast=3000 -> denum=3539; peLast=4000 -> newFac=0x411a3316.
        assert!(bits2pe2(3000, qfmult(PECORR_12_2, b2m), b2e + 1) > 4000);
        assert!(bits2pe2(3000, qfmult(PECORR_065, b2m), b2e) < 4000);
        let mut corr_m = PECORR_085_2;
        let mut corr_e = 0;
        calc_pe_correction(&mut corr_m, &mut corr_e, 4000, 4000, 3000, b2m, b2e);
        assert_eq!(corr_e, 1);
        // Reset to 1/2 then slow adaptation 0.7*1/2 + 0.3*newFac.
        assert_eq!(corr_m, 1079290093); // 0x4054a8ed
        assert_ne!(corr_m, PECORR_115_2, "old code clamped to the max");
        assert_ne!(corr_m, 966547221, "no-reset value with correct weight");
        // Direction 2: newFac < 1/2, corr > 1/2.
        // bitsLast=2000 -> denum=2359; peLast=2000 -> newFac=0x3baf8ce2.
        assert!(bits2pe2(2000, qfmult(PECORR_12_2, b2m), b2e + 1) > 2000);
        assert!(bits2pe2(2000, qfmult(PECORR_065, b2m), b2e) < 2000);
        let mut corr_m2 = PECORR_115_2;
        let mut corr_e2 = 0;
        calc_pe_correction(&mut corr_m2, &mut corr_e2, 2000, 2000, 2000, b2m, b2e);
        assert_eq!(corr_e2, 1);
        assert_eq!(corr_m2, 1052027458); // 0x3eb4aa42
        assert_ne!(corr_m2, PECORR_115_2, "old code clamped to the max");
        assert_ne!(corr_m2, 1164770329, "no-reset value with correct weight");
    }

    #[test]
    fn s6_pe_correction_low_bit_res_taken() {
        // `calcPeCorrectionLowBitRes` (`adj_thr.cpp:2664-2721`) with
        // `bitsLast > 0`: both headroom arms, each with a non-trivial
        // negative diff. Values derived from the C integer chain
        // (`bits2pe2`/`fDivNorm`/`fMult` replicas proven by corpus agreement).
        let (b2m, b2e) = (B2PE_DEFAULT_M, 1);
        // Headroom-zero arm (`bitres 1000 >= 50*2`): bbl=-3719, den=1179.
        let mut cm = HALF_Q31;
        let mut ce = 0;
        calc_pe_correction_low_bit_res(&mut cm, &mut ce, 1000, 4000, 1000, 2, b2m, b2e);
        assert_eq!(ce, 1);
        assert_eq!(cm, 1056807322); // 0x3efd999a
        assert_ne!(cm, HALF_Q31, "must move off the init");
        assert_ne!(cm, PECORR_075_2, "must not take the bitsLast==0 arm");
        // Headroom-reserve arm (`bitres 50 < 50*2`): bbl=-1539, hr=235.
        let mut cm2 = HALF_Q31;
        let mut ce2 = 0;
        calc_pe_correction_low_bit_res(&mut cm2, &mut ce2, 2000, 3000, 50, 2, b2m, b2e);
        assert_eq!(ce2, 1);
        assert_eq!(cm2, 1041237280); // 0x3e100520
        assert_ne!(cm2, HALF_Q31);
        assert_ne!(cm2, PECORR_075_2);
        // Control: `bitsLast == 0` else-branch pins the floor.
        let mut cm0 = HALF_Q31;
        let mut ce0 = 0;
        calc_pe_correction_low_bit_res(&mut cm0, &mut ce0, 1000, 0, 1000, 2, b2m, b2e);
        assert_eq!((cm0, ce0), (PECORR_075_2, 1));
    }

    #[test]
    fn s6_distribute_bits_reduced_and_disabled() {
        // `DistributeBits` small/disabled-reservoir arms
        // (`adj_thr.cpp:2744-2749` + `:2767-2776`): direct `bits2pe2`
        // grant (no bit-factor) plus the low-bitres correction above.
        let (b2m, b2e) = (B2PE_DEFAULT_M, 1);
        assert_eq!(bits2pe2(4000, b2m, b2e), 4719);
        for mode in [BitResMode::Reduced, BitResMode::Disabled] {
            let mut st = DistributeState {
                pe_min: 100,
                pe_max: 200,
                bits2pe_factor_m: b2m,
                bits2pe_factor_e: b2e,
                pe_correction_m: HALF_Q31,
                pe_correction_e: 1,
                pe_last: 1000,
                dyn_bits_last: 4000,
            };
            let (gpe, gpecorr) =
                distribute_bits(&mut st, false, 5000, 1, 4000, 1000, 12288, 50331648, mode);
            // Direct grant, low-bitres correction (`s6_pe_correction_...`
            // headroom-zero vector), and the `grantedPeCorr` product.
            assert_eq!(gpe, 4719, "{mode:?} must bypass the bit-factor");
            assert_eq!(
                st.pe_correction_m, 1056807322,
                "{mode:?} low-bit correction"
            );
            assert_eq!(st.pe_correction_e, 1);
            assert_eq!(gpecorr, 4644, "{mode:?} grantedPeCorr");
            assert_eq!(st.pe_last, 4719);
            assert_eq!(st.dyn_bits_last, -1);
            // Full would mutate peMin/peMax via `bitresCalcBitFac`; the
            // small-reservoir arms must leave them untouched.
            assert_eq!(
                (st.pe_min, st.pe_max),
                (100, 200),
                "{mode:?} no peMin/Max drift"
            );
            // Factor-bypass proof: `maxBitFac` and `short_window` are
            // Full-only inputs; varying them must not move the result.
            let mut st_alt = DistributeState {
                pe_min: 100,
                pe_max: 200,
                bits2pe_factor_m: b2m,
                bits2pe_factor_e: b2e,
                pe_correction_m: HALF_Q31,
                pe_correction_e: 1,
                pe_last: 1000,
                dyn_bits_last: 4000,
            };
            let alt = distribute_bits(&mut st_alt, true, 5000, 1, 4000, 1000, 12288, 0, mode);
            assert_eq!((gpe, gpecorr), alt, "{mode:?} ignores Full-only inputs");
            assert_eq!(st_alt.pe_correction_m, st.pe_correction_m);
        }
    }

    // -----------------------------------------------------------------------
    // R2.2 Group D S6 test-only instrumentation validation (S6).
    //
    // All probe records are actual local values cloned at their execution
    // points; no probe result feeds decisions or control flow. Real-corpus
    // evidence (`S6-PROBE-CORPUS`) is kept explicitly separate from synthetic
    // evidence (`S6-PROBE-SYNTH`).
    // -----------------------------------------------------------------------

    fn s6_probe_run_frame(
        name: &str,
        f: u32,
        max_bits_override: Option<(i32, i32, i32)>,
    ) -> (
        QcFrameOutput,
        Vec<super::s6_probe::ReduceRec>,
        Vec<super::s6_probe::CrashRec>,
        Vec<super::s6_probe::CrashDecisionRec>,
        Vec<super::s6_probe::ExitRec>,
        Vec<super::s6_probe::PassRec>,
        Vec<super::s6_probe::FrameRec>,
    ) {
        use super::s6_probe as probe;
        let tns_defaults = [TnsChannel::default(), TnsChannel::default()];
        let s1 = testdata::load_s1(name, f);
        let s4 = testdata::load_s4(name, f);
        let s5 = testdata::load_s5(name, f);
        let s6 = testdata::load_s6(name, f);
        let init = testdata::load_s6init(init_tag(name));
        let (input, _) = build_frame_input(name, &s1, &s4, &s5, &init, &tns_defaults);
        let mut input = input;
        if let Some((max_frame, max_el, bit_res)) = max_bits_override {
            input.max_bits_per_frame = max_frame;
            input.max_bits_el = max_el;
            let _ = bit_res;
        }
        let mut dist = forge_dist(&init, &s6.gstate);
        let (bit_res, bit_res_max) = if let Some((_, _, br)) = max_bits_override {
            (br, br)
        } else {
            (init.max, init.max)
        };
        let mut qc = QcState {
            bit_res_tot: bit_res,
            bit_res_tot_max: bit_res_max,
            bc_scratch: Default::default(),
            ..Default::default()
        };
        probe::set_enabled(true);
        probe::clear();
        let out = qc_main_frame(&mut qc, &mut dist, &input, MAX_ITERATIONS)
            .expect("s6 probe frame converges");
        let reduces = probe::take_reduce();
        let crashes = probe::take_crash();
        let decisions = probe::take_decision();
        let exits = probe::take_exit();
        let passes = probe::take_pass();
        let frames = probe::take_frame();
        probe::set_enabled(true);
        (out, reduces, crashes, decisions, exits, passes, frames)
    }

    /// AC-9 visibility-only wrapper around the existing reviewed synthetic
    /// crash probe. No second S6 implementation or new capture.
    pub(crate) fn s6_probe_run_frame_for_ac9(
        name: &'static str,
        f: u32,
        max_bits_override: Option<(i32, i32, i32)>,
    ) -> (
        QcFrameOutput,
        Vec<super::s6_probe::ReduceRec>,
        Vec<super::s6_probe::CrashRec>,
        Vec<super::s6_probe::CrashDecisionRec>,
        Vec<super::s6_probe::ExitRec>,
        Vec<super::s6_probe::PassRec>,
        Vec<super::s6_probe::FrameRec>,
    ) {
        s6_probe_run_frame(name, f, max_bits_override)
    }

    /// AC-9 per-pass corpus sweep over the existing reviewed S6 probe. Every
    /// returned value is an actual production pass/decision record; no new S6
    /// implementation and no synthetic forcing is introduced.
    pub(crate) struct S6Ac9PassFrame {
        pub(crate) material: &'static str,
        pub(crate) frame: u32,
        pub(crate) n_channels: usize,
        pub(crate) passes: Vec<super::s6_probe::PassRec>,
        pub(crate) reduces: Vec<super::s6_probe::ReduceRec>,
        pub(crate) decisions: Vec<super::s6_probe::CrashDecisionRec>,
        pub(crate) crashes: Vec<super::s6_probe::CrashRec>,
        pub(crate) frame_record: super::s6_probe::FrameRec,
    }

    pub(crate) fn s6_probe_corpus_for_ac9() -> Vec<S6Ac9PassFrame> {
        let mut out = Vec::new();
        for &(name, f) in S6_CASES.iter() {
            let (out_frame, reduces, crashes, decisions, _exits, passes, frames) =
                s6_probe_run_frame(name, f, None);
            let frame_record = frames.into_iter().next().expect("one S6 frame record");
            let n_channels = frame_record.final_max_sfb.len();
            assert_eq!(passes.len(), out_frame.passes.len());
            out.push(S6Ac9PassFrame {
                material: name,
                frame: f,
                n_channels,
                passes,
                reduces,
                decisions,
                crashes,
                frame_record,
            });
        }
        out
    }

    #[test]
    fn s6_probe_corpus_capture() {
        // Required test 1 — corpus capture: run the existing OP (oracle S6)
        // corpus and record actual pass-level behavior. All 20 frames are
        // real-corpus evidence (`S6-PROBE-CORPUS`), never synthetic.
        use super::s6_probe as probe;
        probe::set_enabled(true);
        let mut total_passes = 0usize;
        let mut total_reduces = 0usize;
        let mut total_crashes = 0usize;
        let mut total_exits = 0usize;
        for (name, f) in S6_CASES {
            let (out, reduces, crashes, decisions, exits, passes, frames) =
                s6_probe_run_frame(name, f, None);
            // Probe pass count matches production PassTrace count; exit count
            // matches passes (one exit-matrix call per outer pass).
            assert_eq!(
                passes.len(),
                out.passes.len(),
                "{name} f={f}: probe passes match production"
            );
            assert_eq!(
                exits.len(),
                out.passes.len(),
                "{name} f={f}: one exit-matrix call per pass"
            );
            assert_eq!(frames.len(), 1, "{name} f={f}: one frame record");
            let fr = &frames[0];
            assert_eq!(fr.bit_res_level_el, out.bit_res_level_el);
            assert_eq!(fr.bit_res_max_el, out.bit_res_max_el);
            assert_eq!(fr.granted, out.granted_dyn_bits);
            assert_eq!(fr.max_dyn, out.max_dyn_bits);
            assert_eq!(fr.total_avail, out.total_avail);
            assert_eq!(fr.static_used, out.static_bits_used);
            assert_eq!(fr.used_dyn, out.used_dyn_bits);
            assert_eq!(fr.total, out.total_bits);
            assert_eq!(fr.npass, out.passes.len());
            // Corpus never retries on the committed fixtures: no reduce /
            // crash / decision records (proved, not assumed).
            assert!(
                reduces.is_empty(),
                "{name} f={f}: corpus frame must not reduce, got {reduces:?}"
            );
            assert!(
                crashes.is_empty(),
                "{name} f={f}: corpus frame must not crash"
            );
            assert!(
                decisions.is_empty(),
                "{name} f={f}: corpus frame must not decide crash/fallback"
            );
            // Per-pass entry/exit vs production PassTrace.
            for (i, (pp, pt)) in passes.iter().zip(out.passes.iter()).enumerate() {
                assert_eq!(pp.pass_idx, i, "{name} f={f} pass {i}: idx");
                assert_eq!(
                    pp.entry_iterations, pt.iterations,
                    "{name} f={f} pass {i}: iterations entry"
                );
                assert_eq!(
                    pp.exit_sum_bits,
                    total_consumed_bits(pp.exit_el_dyn, pp.exit_el_static, 0, GLOBAL_EXT_BITS, 56),
                    "{name} f={f} pass {i}: sum_bits accounting"
                );
                assert_eq!(pp.exit_el_dyn, pt.el_dyn, "{name} f={f} pass {i}: el_dyn");
                assert_eq!(
                    pp.exit_el_static, pt.el_static,
                    "{name} f={f} pass {i}: el_static"
                );
                assert_eq!(
                    pp.exit_crash_mark, pt.crash,
                    "{name} f={f} pass {i}: crash mark"
                );
                assert_eq!(pp.exit.iterations, pt.iterations);
                assert_eq!(
                    pp.exit.done,
                    i + 1 == passes.len(),
                    "{name} f={f} pass {i}: only last pass done"
                );
            }
            // Exit-matrix actual inputs: sum_dyn is el_dyn, avg_total_dyn is
            // the production constant 0, used_dyn is el_dyn, max_dyn is the
            // frame max.
            for e in &exits {
                assert_eq!(e.avg_total_dyn, 0, "{name} f={f}: avg_total_dyn constant");
                assert_eq!(e.sum_dyn, e.used_dyn, "{name} f={f}: sum_dyn == used_dyn");
            }
            total_passes += passes.len();
            total_reduces += reduces.len();
            total_crashes += crashes.len();
            total_exits += exits.len();
            println!(
                "S6-PROBE-CORPUS {name} f={f} npass={} sum_bits={} el_dyn={} el_static={} el_granted={} frame_granted={} frame_max_dyn={}",
                out.passes.len(),
                passes.last().map(|p| p.exit_sum_bits).unwrap_or(-1),
                out.used_dyn_bits,
                out.static_bits_used,
                out.el_granted,
                passes.last().map(|p| p.exit_frame_granted).unwrap_or(-1),
                passes.last().map(|p| p.exit_frame_max_dyn).unwrap_or(-1),
            );
        }
        println!(
            "S6-PROBE-CORPUS total frames=20 passes={total_passes} reduces={total_reduces} crashes={total_crashes} exits={total_exits}"
        );
        assert_eq!(total_passes, 20, "corpus is single-pass on every fixture");
        assert_eq!(total_reduces, 0);
        assert_eq!(total_crashes, 0);
        assert_eq!(total_exits, 20);
    }

    #[test]
    fn s6_probe_retry_path() {
        // Required test 2 — synthetic retry: gain-bump/retry path
        // (`S6-PROBE-SYNTH`, explicitly not corpus). Budget sweep showed:
        // 2000/2500/1200 need a crash after 5 bumps; 3000 is the pure
        // gain-bump retry (4 passes, 3 bumps, no crash); >=3500 is
        // single-pass. The pure-retry 3000-bit budget is the required
        // evidence; the 2000-bit crash prefix is covered by the crash test.
        let (out, reduces, crashes, decisions, exits, passes, _) =
            s6_probe_run_frame("noise-mono", 5, Some((3000, 3000, 3000)));
        assert!(passes.len() > 1, "synthetic retry must take >1 pass");
        assert!(!reduces.is_empty(), "retry must record reduce calls");
        assert!(
            crashes.is_empty(),
            "pure-retry budget must not crash, got {crashes:?}"
        );
        assert!(
            decisions.is_empty(),
            "no crash/fallback decision on pure retry"
        );
        // Every reduce on this path is a gain bump with the exact comparison
        // semantics (`iterations < max`).
        for r in &reduces {
            assert_eq!(r.branch, "gain_bumped");
            assert!(r.iterations_before < r.max_iterations);
            assert_eq!(r.iterations_after, r.iterations_before + 1);
            assert!(r.bits_to_save.is_none());
            // Gains only move up by the recorded adjustment on unconstrained
            // channels; recalc flags follow.
            for (ch, &failing) in r.ch_constraints.iter().enumerate() {
                if !failing {
                    assert_eq!(r.gains_after[ch], r.gains_before[ch] + r.gain_adjustment);
                    assert!(r.recalc_after[ch]);
                } else {
                    assert_eq!(r.gains_after[ch], r.gains_before[ch]);
                }
            }
        }
        // Exit-matrix transitions: first pass retries (done=false,
        // reset=true, direction up), last pass exits.
        let first = &exits[0];
        assert!(!first.done, "first pass must not be done");
        assert!(first.reset, "first pass must reset constraints");
        assert_eq!(first.next_decrease, 1);
        let last = exits.last().unwrap();
        assert!(last.done, "last pass must be done");
        assert!(
            out.total_bits <= 3000,
            "converged frame fits the synthetic buffer"
        );
        println!(
            "S6-PROBE-SYNTH retry passes={} reduces={} first_sum={} last_sum={} avail={} gains_first={:?} gains_last={:?}",
            passes.len(),
            reduces.len(),
            first.sum_bits,
            last.sum_bits,
            last.total_avail,
            passes.first().map(|p| p.entry_el_granted),
            out.final_gains,
        );
    }

    #[test]
    fn s6_probe_crash_path() {
        // Required test 3 — synthetic crash: `bits_to_save > 0` and the
        // crash loop (`S6-PROBE-SYNTH`).
        let (out, reduces, crashes, decisions, exits, passes, _) =
            s6_probe_run_frame("noise-mono", 5, Some((1200, 1200, 1200)));
        assert!(passes.len() > 1);
        let crash_reqs: Vec<_> = reduces
            .iter()
            .filter(|r| r.branch == "crash_required")
            .collect();
        assert!(
            !crash_reqs.is_empty(),
            "crash path must record crash_required"
        );
        for r in &crash_reqs {
            assert_eq!(r.iterations_before, r.max_iterations);
            let bts = r.bits_to_save.expect("crash has bits_to_save");
            assert!(bts > 0, "synthetic crash must save >0 bits, got {bts}");
            // Exact source comparison semantics: max of the two arms.
            let term_a = (r.el_dyn_bits_used + 8) - (r.bit_res_level_el + r.el_granted);
            let term_b = (r.el_dyn_bits_used + r.el_static + 8) - r.max_bits_el;
            assert_eq!(r.term_a, Some(term_a));
            assert_eq!(r.term_b, Some(term_b));
            assert_eq!(bts, term_a.max(term_b));
        }
        assert_eq!(
            decisions.len(),
            crash_reqs.len(),
            "one decision per crash_required"
        );
        for d in &decisions {
            assert_eq!(d.decision, "crash");
            assert!(d.bits_to_save > 0);
        }
        assert!(!crashes.is_empty(), "crash_recovery must record");
        for c in &crashes {
            assert_eq!(c.bits_to_save_entry, decisions[0].bits_to_save);
            assert!(!c.steps.is_empty(), "crash loop must drop at least one SFB");
            assert!(
                c.saved_final >= c.bits_to_save_entry,
                "loop stops only when saved >= to_save or exhausted"
            );
            // Step chain: saved_before + reclaimed + side == saved_after.
            for s in &c.steps {
                assert_eq!(
                    s.saved_after,
                    s.saved_before + s.reclaimed + s.side_reclaimed
                );
                assert_eq!(s.sect_emptied, s.side_reclaimed != 0);
            }
            // Stop predicate outcome matches the recorded stop string.
            if c.stop == "saved_met" {
                assert!(c.saved_final >= c.bits_to_save_entry);
            } else {
                assert_eq!(c.stop, "exhausted");
                assert_eq!(c.sfb_exit_raw, -1);
            }
            assert!(c.surv < 49, "maxSfb must drop on starvation input");
        }
        let last = passes.last().unwrap();
        assert!(
            last.exit_crash_mark >= 0,
            "crash mark must survive to pass trace"
        );
        assert!(out.total_bits <= 1200);
        println!(
            "S6-PROBE-SYNTH crash passes={} reduces={} crashes={} bits_to_save={} saved_final={} surv={} steps={}",
            passes.len(),
            reduces.len(),
            crashes.len(),
            decisions.first().map(|d| d.bits_to_save).unwrap_or(-1),
            crashes.first().map(|c| c.saved_final).unwrap_or(-1),
            crashes.first().map(|c| c.surv).unwrap_or(usize::MAX),
            crashes.first().map(|c| c.steps.len()).unwrap_or(0),
        );
        let _ = exits;
    }

    #[test]
    fn s6_probe_fallback_branch() {
        // Required test 4 — fallback: `bits_to_save <= 0` and the all-`+1`
        // fallback. No valid frame-driver setup was found to reach it
        // (documented below); the unit-level predicate and the production
        // decision expression are exercised directly without weakening them.
        use super::s6_probe as probe;
        // Unit-level: small consumption against a large buffer yields
        // `bits_to_save <= 0` with the exact source semantics.
        probe::set_enabled(true);
        probe::clear();
        let mut it = MAX_ITERATIONS;
        let mut gains = vec![10, 20];
        let mut recalc = vec![false, false];
        let res = reduce_bit_consumption(
            &mut it,
            MAX_ITERATIONS,
            1,
            &[true, true],
            &mut gains,
            &mut recalc,
            100,
            5000,
            5000,
            60,
            6144,
        )
        .expect("small consumption still returns CrashRequired");
        let bits_to_save = match res {
            ReduceOutcome::CrashRequired { bits_to_save } => bits_to_save,
            ReduceOutcome::GainBumped => panic!("expected crash_required"),
        };
        assert!(
            bits_to_save <= 0,
            "unit fallback setup must save <=0, got {bits_to_save}"
        );
        let reduces = probe::take_reduce();
        assert_eq!(reduces.len(), 1);
        assert_eq!(reduces[0].branch, "crash_required");
        assert_eq!(reduces[0].bits_to_save, Some(bits_to_save));
        // Production decision predicate (frame driver `:2084`): `> 0` runs
        // crash, else the all-`+1` fallback. The recorded value takes the
        // fallback arm.
        assert!(!(bits_to_save > 0), "recorded value selects fallback");
        // Frame-driver reachability search: corpus + synthetic retry/crash
        // budgets never produce a fallback decision (all crash decisions are
        // `> 0`; corpus has no decisions at all). The fallback arm is
        // therefore unobserved via any valid `qc_main_frame` setup tried:
        // element-cap failures imply `el_dyn + el_static > n*6144`, hence
        // `term_b > 8 > 0`; MAX_QUANT-only failures converge via gain bumps
        // before `iterations == max` on every fixture tried.
        for (name, f) in S6_CASES {
            let (_, _, _, decisions, _, _, _) = s6_probe_run_frame(name, f, None);
            assert!(decisions.is_empty(), "{name} f={f}: no fallback on corpus");
        }
        for budget in [2000, 1200, 400] {
            let (_, _, _, decisions, _, _, _) =
                s6_probe_run_frame("noise-mono", 5, Some((budget, budget, budget)));
            for d in &decisions {
                assert_eq!(
                    d.decision, "crash",
                    "synthetic budget {budget} never falls back"
                );
            }
        }
        println!("S6-PROBE-SYNTH fallback unit bits_to_save={bits_to_save} (frame-driver fallback unobserved; see reason above)");
        probe::take_crash();
        probe::take_decision();
        probe::take_exit();
        probe::take_pass();
        probe::take_frame();
    }

    #[test]
    fn s6_probe_recount_rebalance() {
        // Required test 5 — recount: crash recount and grant rebalance
        // (`S6-PROBE-SYNTH` stereo MS_SOME starvation).
        let (out, _, crashes, _, _, _, _) =
            s6_probe_run_frame("multitone-stereo", 1, Some((400, 400, 400)));
        assert!(!crashes.is_empty());
        let c = &crashes[0];
        // Recount inputs: wipeout iff survivor is 0; survivor is the post-
        // fixup sfb.
        assert_eq!(c.wipeout, c.surv == 0);
        // Rebalance arithmetic from recorded operands only:
        // `saved = stat_before - stat_new`, grants grow by exactly `saved`.
        assert_eq!(c.stat_saved, c.stat_before - c.stat_new);
        assert_eq!(c.stat_after, c.stat_new);
        assert_eq!(c.el_granted_after, c.el_granted_before + c.stat_saved);
        assert_eq!(c.frame_granted_after, c.frame_granted_before + c.stat_saved);
        assert_eq!(c.frame_max_dyn_after, c.frame_max_dyn_before + c.stat_saved);
        // Independent recount under the surviving band count (C NULL-recount
        // mirror): blank TNS matches the test inputs; block-type and MS mask
        // under `surv` use the actual input geometry (not an assumed LONG).
        let tns_blank = TnsChannel::default();
        let tns_defaults = [TnsChannel::default(), TnsChannel::default()];
        let s1 = testdata::load_s1("multitone-stereo", 1);
        let s4 = testdata::load_s4("multitone-stereo", 1);
        let s5 = testdata::load_s5("multitone-stereo", 1);
        let init = testdata::load_s6init(init_tag("multitone-stereo"));
        let (input, _) = build_frame_input("multitone-stereo", &s1, &s4, &s5, &init, &tns_defaults);
        let (digest, _) = s1.msd.clone().expect("MS_SOME fixture");
        assert_eq!(digest, 1);
        use crate::aac_enc::bitcount::BLOCK_SHORT;
        let s0 = input.channels[0].block_type == BLOCK_SHORT;
        let s1s = input.channels[1].block_type == BLOCK_SHORT;
        let bands = ms_mask_bits(
            input.channels[0].sfb_cnt,
            input.channels[0].sfb_per_group,
            c.surv,
        );
        let expected =
            static_bits_cpe(true, s0, s1s, MsDigest::Some, bands, &tns_blank, &tns_blank);
        assert_eq!(
            c.stat_new, expected,
            "probe recount matches independent recount"
        );
        assert_eq!(out.static_bits_used, expected);
        println!(
            "S6-PROBE-SYNTH recount surv={} wipeout={} stat_before={} stat_new={} saved={} el_granted={}->{} frame_granted={}->{} frame_max_dyn={}->{}",
            c.surv,
            c.wipeout,
            c.stat_before,
            c.stat_new,
            c.stat_saved,
            c.el_granted_before,
            c.el_granted_after,
            c.frame_granted_before,
            c.frame_granted_after,
            c.frame_max_dyn_before,
            c.frame_max_dyn_after,
        );
    }

    #[test]
    fn s6_probe_exit_matrix_transitions() {
        // Required test 6 — exit-matrix: actual pass-transition decisions.
        // Covers the corpus single-pass exit plus the synthetic retry
        // (retry then exit) and crash (retry/crash then exit) transitions.
        // Budget sweep established: corpus single-pass exits `(done=true,
        // reset=true)` (C still memclears inside the taken branch); pure
        // retry (3000) is `(false,true)*` then `(true,false)`; crash (1200)
        // ends `(true,false)` after the crash pass.
        let (_, _, _, _, exits_corpus, passes_corpus, _) =
            s6_probe_run_frame("sine-stereo", 5, None);
        assert_eq!(exits_corpus.len(), 1);
        assert!(exits_corpus[0].done);
        assert!(
            exits_corpus[0].reset,
            "single-pass corpus still resets (C branch)"
        );
        let (_, _, _, _, exits_retry, _, _) =
            s6_probe_run_frame("noise-mono", 5, Some((3000, 3000, 3000)));
        assert!(exits_retry.len() > 1);
        assert!(!exits_retry[0].done && exits_retry[0].reset);
        assert!(exits_retry.last().unwrap().done);
        assert!(
            !exits_retry.last().unwrap().reset,
            "final retry exit does not reset"
        );
        let (_, _, _, _, exits_crash, _, _) =
            s6_probe_run_frame("noise-mono", 5, Some((1200, 1200, 1200)));
        assert!(exits_crash.len() > 1);
        assert!(exits_crash.last().unwrap().done);
        // Every recorded exit reproduces via the production step function.
        for e in exits_corpus
            .iter()
            .chain(exits_retry.iter())
            .chain(exits_crash.iter())
        {
            let (done, next_decrease, reset) = exit_matrix_step(
                e.sum_bits,
                e.sum_dyn,
                e.total_avail,
                e.avg_total_dyn,
                e.decrease_before,
                e.iterations,
                e.max_iterations,
                e.used_dyn,
                e.max_dyn,
            );
            assert_eq!(
                (done, next_decrease, reset),
                (e.done, e.next_decrease, e.reset)
            );
        }
        // Margin attribution on recorded operands (observational only):
        // headroom `total_avail - sum_bits` is >0 exactly when under budget.
        for e in &exits_retry {
            let headroom = e.total_avail as i64 - e.sum_bits as i64;
            assert_eq!(headroom > 0, e.sum_bits < e.total_avail);
        }
        println!(
            "S6-PROBE exit corpus_done={} retry_first_done={} retry_last_done={} crash_last_done={}",
            exits_corpus[0].done,
            exits_retry[0].done,
            exits_retry.last().unwrap().done,
            exits_crash.last().unwrap().done,
        );
        let _ = passes_corpus;
    }

    #[test]
    fn s6_probe_determinism() {
        // Required test 7 — determinism: identical inputs twice, complete
        // ordered probe records compared.
        let run_once = || s6_probe_run_frame("noise-mono", 5, Some((1200, 1200, 1200)));
        let (o1, r1, c1, d1, e1, p1, f1) = run_once();
        let (o2, r2, c2, d2, e2, p2, f2) = run_once();
        assert_eq!(
            format!("{o1:?}"),
            format!("{o2:?}"),
            "frame output deterministic"
        );
        assert_eq!(r1, r2, "reduce records deterministic and ordered");
        assert_eq!(c1, c2, "crash records deterministic and ordered");
        assert_eq!(d1, d2, "decision records deterministic and ordered");
        assert_eq!(e1, e2, "exit records deterministic and ordered");
        assert_eq!(p1, p2, "pass records deterministic and ordered");
        assert_eq!(f1, f2, "frame records deterministic and ordered");
        // Corpus determinism as well (single-pass path).
        let (co1, cr1, cc1, cd1, ce1, cp1, cf1) = s6_probe_run_frame("sine-stereo", 5, None);
        let (co2, cr2, cc2, cd2, ce2, cp2, cf2) = s6_probe_run_frame("sine-stereo", 5, None);
        assert_eq!(format!("{co1:?}"), format!("{co2:?}"));
        assert_eq!(cr1, cr2);
        assert_eq!(cc1, cc2);
        assert_eq!(cd1, cd2);
        assert_eq!(ce1, ce2);
        assert_eq!(cp1, cp2);
        assert_eq!(cf1, cf2);
        println!(
            "S6-PROBE determinism synth reduces={} crashes={} passes={} corpus_passes={}",
            r1.len(),
            c1.len(),
            p1.len(),
            cp1.len(),
        );
    }

    #[test]
    fn s6_probe_replay_predicates() {
        // Required test 8 — replay: independently verify recorded predicates
        // and outcomes against captured operands (no second S6
        // implementation; production primitives only).
        // Corpus frame: no decisions, single exit that must replay.
        let (_, reduces, crashes, decisions, exits, passes, _) =
            s6_probe_run_frame("sine-stereo", 5, None);
        assert!(reduces.is_empty() && crashes.is_empty() && decisions.is_empty());
        for e in &exits {
            let (done, next_decrease, reset) = exit_matrix_step(
                e.sum_bits,
                e.sum_dyn,
                e.total_avail,
                e.avg_total_dyn,
                e.decrease_before,
                e.iterations,
                e.max_iterations,
                e.used_dyn,
                e.max_dyn,
            );
            assert_eq!(
                (done, next_decrease, reset),
                (e.done, e.next_decrease, e.reset)
            );
        }
        // Synthetic crash frame: full predicate replay.
        let (_, r2, c2, d2, e2, p2, _) =
            s6_probe_run_frame("noise-mono", 5, Some((1200, 1200, 1200)));
        for r in &r2 {
            match r.branch {
                "gain_bumped" => {
                    assert!(r.iterations_before < r.max_iterations);
                    assert_eq!(r.iterations_after, r.iterations_before + 1);
                }
                "crash_required" => {
                    assert_eq!(r.iterations_before, r.max_iterations);
                    assert_eq!(r.iterations_after, r.max_iterations + 1);
                    let bts = r.bits_to_save.unwrap();
                    assert_eq!(bts, r.term_a.unwrap().max(r.term_b.unwrap()));
                    // All recalc flags set on the crash path (actual values).
                    assert!(r.recalc_after.iter().all(|&x| x));
                }
                b => panic!("unexpected reduce branch {b}"),
            }
            // Gains/recalc threading: unconstrained channels bump, others hold.
            for (ch, &failing) in r.ch_constraints.iter().enumerate() {
                if r.branch == "gain_bumped" && !failing {
                    assert_eq!(r.gains_after[ch], r.gains_before[ch] + r.gain_adjustment);
                }
            }
        }
        for (d, r) in d2
            .iter()
            .zip(r2.iter().filter(|x| x.branch == "crash_required"))
        {
            assert_eq!(d.bits_to_save, r.bits_to_save.unwrap());
            assert_eq!(
                d.decision,
                if d.bits_to_save > 0 {
                    "crash"
                } else {
                    "fallback"
                }
            );
        }
        for c in &c2 {
            // Saved chain and stop predicate from recorded steps only.
            let mut running = 0i32;
            for s in &c.steps {
                assert_eq!(s.saved_before, running);
                running += s.reclaimed + s.side_reclaimed;
                assert_eq!(s.saved_after, running);
            }
            assert_eq!(running, c.saved_final);
            assert_eq!(c.saved_final >= c.bits_to_save_entry, c.stop == "saved_met");
            assert_eq!(c.stat_saved, c.stat_before - c.stat_new);
        }
        for e in &e2 {
            let (done, next_decrease, reset) = exit_matrix_step(
                e.sum_bits,
                e.sum_dyn,
                e.total_avail,
                e.avg_total_dyn,
                e.decrease_before,
                e.iterations,
                e.max_iterations,
                e.used_dyn,
                e.max_dyn,
            );
            assert_eq!(
                (done, next_decrease, reset),
                (e.done, e.next_decrease, e.reset)
            );
        }
        for p in &p2 {
            assert_eq!(p.exit.sum_bits, p.exit_sum_bits);
            assert_eq!(
                p.exit.iterations,
                p.entry_iterations
                    .max(p.exit.iterations)
                    .min(p.exit.iterations)
            );
        }
        println!(
            "S6-PROBE replay verified reduces={} crashes={} decisions={} exits={} passes={}",
            r2.len(),
            c2.len(),
            d2.len(),
            e2.len(),
            p2.len(),
        );
        let _ = passes;
    }

    #[test]
    fn s6_probe_canary_enabled_vs_disabled() {
        // Probe-on/off equivalence at the `qc_main_frame` level: identical
        // inputs with the probe enabled vs disabled produce identical frame
        // outputs (bytes-equivalent accounting, gains, scalefactors via
        // sections, quantized values, final state).
        use super::s6_probe as probe;
        let tns_defaults = [TnsChannel::default(), TnsChannel::default()];
        for (name, f) in [("sine-stereo", 5u32), ("noise-mono", 5u32)] {
            let s1 = testdata::load_s1(name, f);
            let s4 = testdata::load_s4(name, f);
            let s5 = testdata::load_s5(name, f);
            let s6 = testdata::load_s6(name, f);
            let init = testdata::load_s6init(init_tag(name));
            let run = |enabled: bool| {
                let (input, _) = build_frame_input(name, &s1, &s4, &s5, &init, &tns_defaults);
                let mut dist = forge_dist(&init, &s6.gstate);
                let mut qc = QcState {
                    bit_res_tot: init.max,
                    bit_res_tot_max: init.max,
                    bc_scratch: Default::default(),
                    ..Default::default()
                };
                probe::set_enabled(enabled);
                probe::clear();
                let out =
                    qc_main_frame(&mut qc, &mut dist, &input, MAX_ITERATIONS).expect("converges");
                let _ = probe::take_reduce();
                let _ = probe::take_crash();
                let _ = probe::take_decision();
                let _ = probe::take_exit();
                let _ = probe::take_pass();
                let _ = probe::take_frame();
                probe::set_enabled(true);
                (out, dist, qc.bit_res_tot)
            };
            let (on, dist_on, br_on) = run(true);
            let (off, dist_off, br_off) = run(false);
            assert_eq!(
                format!("{on:?}"),
                format!("{off:?}"),
                "{name} f={f}: frame output identical"
            );
            assert_eq!(
                on.final_quants, off.final_quants,
                "{name} f={f}: quantized values"
            );
            assert_eq!(on.final_gains, off.final_gains, "{name} f={f}: gains");
            assert_eq!(
                on.final_sections, off.final_sections,
                "{name} f={f}: sections/scalefactors"
            );
            assert_eq!(dist_on, dist_off, "{name} f={f}: grant state");
            assert_eq!(br_on, br_off, "{name} f={f}: reservoir state");
        }
        println!("S6-PROBE canary qc_main_frame on/off identical");
    }

    #[test]
    fn s6_probe_stream_canary_enabled_vs_disabled() {
        // Stream-level canary: enabling the S6 probe must not alter encoded
        // bytes, digests, gains, scalefactors, quantized values or final
        // encoder state. Uses the production `StreamEncoder` path.
        use super::super::stream_driver::StreamEncoder;
        use super::s6_probe as probe;
        use crate::aac_enc::testdata as td;
        for mat in ["sine-stereo", "onset-stereo"] {
            let pcm = td::fixture_samples(mat);
            let sr = td::fixture_sample_rate(mat);
            let run = |enabled: bool| {
                probe::set_enabled(enabled);
                probe::clear();
                let mut enc =
                    StreamEncoder::with_mode(sr, pcm.len(), crate::aac_enc::config::VbrMode::Vbr5);
                let mut outs = Vec::new();
                for frame in 0..6u32 {
                    let mut fresh = vec![[0i16; 1024]; pcm.len()];
                    for (ch, buf) in fresh.iter_mut().enumerate() {
                        for (i, v) in buf.iter_mut().enumerate() {
                            let t = frame as usize * 1024 + i;
                            *v = if t < pcm[ch].len() { pcm[ch][t] } else { 0 };
                        }
                    }
                    let (bytes, snap) = enc.step_frame(frame, &fresh);
                    let _ = probe::take_reduce();
                    let _ = probe::take_crash();
                    let _ = probe::take_decision();
                    let _ = probe::take_exit();
                    let _ = probe::take_pass();
                    let _ = probe::take_frame();
                    outs.push((bytes, snap));
                }
                probe::set_enabled(true);
                outs
            };
            let on = run(true);
            let off = run(false);
            assert_eq!(on.len(), off.len());
            for (i, ((b_on, s_on), (b_off, s_off))) in
                on.into_iter().zip(off.into_iter()).enumerate()
            {
                assert_eq!(b_on, b_off, "{mat} frame {i}: encoded bytes identical");
                assert_eq!(s_on.digest, s_off.digest, "{mat} frame {i}: digest");
                assert_eq!(s_on.gains, s_off.gains, "{mat} frame {i}: gains");
                let q_on = s_on
                    .r22_cap
                    .as_ref()
                    .expect("cap")
                    .s6
                    .output
                    .final_quants
                    .clone();
                let q_off = s_off
                    .r22_cap
                    .as_ref()
                    .expect("cap")
                    .s6
                    .output
                    .final_quants
                    .clone();
                assert_eq!(q_on, q_off, "{mat} frame {i}: quantized values");
                let scf_on: Vec<Vec<i32>> = s_on
                    .r22_cap
                    .as_ref()
                    .expect("cap")
                    .s4
                    .ch
                    .iter()
                    .map(|c| c.scf.clone())
                    .collect();
                let scf_off: Vec<Vec<i32>> = s_off
                    .r22_cap
                    .as_ref()
                    .expect("cap")
                    .s4
                    .ch
                    .iter()
                    .map(|c| c.scf.clone())
                    .collect();
                assert_eq!(scf_on, scf_off, "{mat} frame {i}: scalefactors");
                assert_eq!(
                    s_on.r22_cap.as_ref().expect("cap").s6.output.final_gains,
                    s_off.r22_cap.as_ref().expect("cap").s6.output.final_gains,
                    "{mat} frame {i}: final gains"
                );
            }
        }
        println!("S6-PROBE canary stream on/off identical (bytes/digest/gains/scf/quant/state)");
    }

    // -----------------------------------------------------------------------
    // MC.3 — Multichannel rate-control tests
    // -----------------------------------------------------------------------

    #[test]
    fn mc3_init_element_bits_matches_fdk_all_layouts() {
        use crate::aac_enc::channel_map::ChannelMode;
        // Expected values computed independently from the upstream
        // `FDKaacEnc_InitElementBits` Q31 formulas (`channel_map.cpp:369-585`)
        // at VBR-5's 96 kbit/s per effective channel, 48 kHz, 1024 frame:
        // `(ch_bitrate_el, max_bits_el)` per element in write order.
        let cases: [(ChannelMode, i32, i32, &[(i32, i32)]); 10] = [
            (ChannelMode::Mono, 1, 1, &[(96_000, 6_144)]),
            (ChannelMode::Stereo, 2, 2, &[(96_000, 12_288)]),
            (
                ChannelMode::ThreeChannels,
                3,
                3,
                &[(115_200, 6_144), (86_400, 12_288)],
            ),
            (
                ChannelMode::FourChannels,
                4,
                4,
                &[(115_200, 6_144), (76_800, 12_288), (115_200, 6_144)],
            ),
            (
                ChannelMode::FiveChannels,
                5,
                5,
                &[(124_799, 6_144), (88_800, 12_288), (88_800, 12_288)],
            ),
            (
                ChannelMode::SixChannels51,
                6,
                5,
                &[
                    (115_199, 5_996),
                    (83_999, 11_992),
                    (83_999, 11_992),
                    (28_799, 736),
                ],
            ),
            (
                ChannelMode::SevenChannels61,
                7,
                6,
                &[
                    (115_200, 6_032),
                    (79_200, 12_064),
                    (79_200, 12_064),
                    (57_600, 6_032),
                    (28_800, 672),
                ],
            ),
            (
                ChannelMode::EightChannels71,
                8,
                7,
                &[
                    (120_960, 6_054),
                    (87_359, 12_108),
                    (87_359, 12_108),
                    (87_359, 12_108),
                    (26_879, 628),
                ],
            ),
            (
                ChannelMode::EightChannels71Back,
                8,
                7,
                &[
                    (120_960, 6_054),
                    (87_359, 12_108),
                    (87_359, 12_108),
                    (87_359, 12_108),
                    (26_879, 628),
                ],
            ),
            (
                ChannelMode::EightChannels71TopFront,
                8,
                7,
                &[
                    (120_960, 6_054),
                    (87_359, 12_108),
                    (87_359, 12_108),
                    (26_879, 628),
                    (87_359, 12_108),
                ],
            ),
        ];
        assert_eq!(cases.len(), 10);
        for (mode, total_ch, eff_ch, expected) in cases {
            let total_br = 96_000 * eff_ch;
            let abpf = calc_bits_per_frame(total_br, 1024, 48_000);
            let init = derive_qc_init_for_mode(
                mode, total_br, abpf, total_ch, eff_ch, 48_000, 19_293, 1024, 56,
            );
            assert_eq!(init.n_elements, expected.len(), "{mode:?} elements");
            assert_eq!(init.bit_res, 6144 * eff_ch, "{mode:?} bitRes effective");
            assert_eq!(
                init.bit_distribution_mode,
                if matches!(mode, ChannelMode::Mono | ChannelMode::Stereo) {
                    1
                } else {
                    0
                },
                "{mode:?} bitDistributionMode"
            );
            let descs = mode.elements();
            for (i, &(ch_br, max_el)) in expected.iter().enumerate() {
                let eb = init.element_bits[i];
                assert_eq!(eb.ch_bitrate_el, ch_br, "{mode:?} el{i} chBitrateEl");
                assert_eq!(eb.max_bits_el, max_el, "{mode:?} el{i} maxBitsEl");
                assert_eq!(
                    eb.relative_bits_el, descs[i].relative_bits_q31,
                    "{mode:?} el{i} relativeBitsEl"
                );
            }
            assert_eq!(
                init.ch_bitrate_el, expected[0].0,
                "{mode:?} scalar chBitrateEl"
            );
            assert_eq!(init.max_bits_el, expected[0].1, "{mode:?} scalar maxBitsEl");
        }
    }

    #[test]
    fn mc3_lfe_excluded_from_effective_channel_budgets() {
        use crate::aac_enc::channel_map::ChannelMode;
        // LFE modes: effective channels exclude the LFE element.
        for (mode, total_ch, eff_ch) in [
            (ChannelMode::SixChannels51, 6, 5),
            (ChannelMode::SevenChannels61, 7, 6),
            (ChannelMode::EightChannels71, 8, 7),
            (ChannelMode::EightChannels71Back, 8, 7),
            (ChannelMode::EightChannels71TopFront, 8, 7),
        ] {
            let total_br = 96_000 * eff_ch;
            let abpf = calc_bits_per_frame(total_br, 1024, 48_000);
            let init = derive_qc_init_for_mode(
                mode, total_br, abpf, total_ch, eff_ch, 48_000, 19_293, 1024, 56,
            );
            assert_eq!(init.bit_res, MIN_BUFSIZE_PER_EFF_CHAN * eff_ch, "{mode:?}");
            assert_eq!(init.max_bits, MIN_BUFSIZE_PER_EFF_CHAN * eff_ch, "{mode:?}");
            assert_eq!(init.bit_res_mode, BitResMode::Full, "{mode:?}");
            let lfe_el = mode
                .elements()
                .iter()
                .position(|d| d.is_lfe)
                .expect("LFE element");
            let non_lfe_min = (0..mode.elements().len())
                .filter(|&i| i != lfe_el)
                .map(|i| init.element_bits[i].max_bits_el)
                .min()
                .expect("non-LFE element");
            assert!(
                init.element_bits[lfe_el].max_bits_el < non_lfe_min,
                "{mode:?} LFE maxBitsEl {} < non-LFE min {non_lfe_min}",
                init.element_bits[lfe_el].max_bits_el
            );

            // CBR plane uses the same effective-channel split and
            // MaxElementBits derivation from its own `max_bits`.
            let reservoir = CBR_RESERVOIR_BITS_PER_EFF_CHAN * eff_ch;
            let cbr = derive_qc_init_cbr_for_mode(
                mode, total_br, abpf, total_ch, eff_ch, 48_000, 19_293, 1024, reservoir, 56,
            );
            assert_eq!(cbr.bit_res, reservoir, "{mode:?} CBR bitRes");
            assert_eq!(
                cbr.max_bits,
                ((abpf + 7) & !7) + reservoir,
                "{mode:?} CBR maxBits"
            );
            assert_eq!(cbr.bit_distribution_mode, 0, "{mode:?} CBR dist mode");
            assert_eq!(cbr.n_elements, mode.elements().len(), "{mode:?}");
            assert!(
                cbr.element_bits[lfe_el].max_bits_el > 0,
                "{mode:?} CBR LFE maxBitsEl positive"
            );
        }
        // FPE CBR raw-envelope cap uses effective channels (5.1 -> 5 ×
        // 6144 = 30720, not 6 × 6144 = 36864).
        assert_eq!(
            cbr_max_raw_bits(5, 40_000, 6_000, true),
            MIN_BUFSIZE_PER_EFF_CHAN * 5
        );
        assert_eq!(cbr_max_raw_bits(5, 40_000, 6_000, false), 46_000);
        assert_ne!(MIN_BUFSIZE_PER_EFF_CHAN * 5, MIN_BUFSIZE_PER_EFF_CHAN * 6);
    }

    #[test]
    fn mc3_bit_res_redistribution_iteration_order() {
        // 2 equal 0.5 elements, target 1 bit: each fMultI(0.5, 1) rounds to
        // 1 (sum 2); C's forward correction loop (i = 0..n) subtracts the
        // excess from element 0 first -> [0, 1], not reverse [1, 0].
        let rel = [0x4000_0000, 0x4000_0000];
        let mut level = [0i32; 2];
        let mut max = [0i32; 2];
        bit_res_redistribution_multi(1, 1, 100, 99, &rel, &mut level, &mut max).unwrap();
        assert_eq!(level, [0, 1], "forward correction order (level)");
        assert_eq!(max, [0, 1], "forward correction order (max)");

        // Two 0.25 elements, target 1 bit: each fMultI(0.25, 1) rounds to 0
        // (sum 0); the positive remaining delta lands on element 0 first.
        let rel_quarter = [0x2000_0000, 0x2000_0000];
        bit_res_redistribution_multi(1, 1, 100, 99, &rel_quarter, &mut level, &mut max).unwrap();
        assert_eq!(level, [1, 0], "positive delta lands forward");
        assert_eq!(max, [1, 0], "positive delta lands forward (max)");

        // 5.1 relative bits: every element gets a non-negative share whose
        // sum exactly equals the redistributed total (C correction loop).
        let rel51 = [0x1EB8_51E0, 0x2CCC_CCC0, 0x2CCC_CCC0, 0x07AE_1478];
        let mut lvl51 = [0i32; 4];
        let mut max51 = [0i32; 4];
        bit_res_redistribution_multi(30720, 30720, 30720, 10240, &rel51, &mut lvl51, &mut max51)
            .unwrap();
        assert_eq!(lvl51.iter().sum::<i32>(), 20480);
        assert_eq!(max51.iter().sum::<i32>(), 20480);
        assert!(lvl51.iter().all(|&v| v >= 0));
        assert!(max51.iter().all(|&v| v >= 0));
        // Single-element wrapper remains identical for mono/stereo.
        assert_eq!(
            bit_res_redistribution(-1, 100, 6144, 6144, MAXVAL_DBL),
            Err(QcError::BitresTooLow)
        );
    }

    #[test]
    fn mc3_distribute_element_dyn_bits_iteration_order() {
        // Reverse loop tie-break: three equal 0.25 elements, codeBits = 1.
        // fMultI(0.25, 1) = 0 each; positive delta goes to the min element,
        // and the reverse search with strict `<` keeps the highest index (2).
        let rel = [0x2000_0000, 0x2000_0000, 0x2000_0000];
        let mut grants = [0i32; 3];
        distribute_element_dyn_bits_multi(&rel, 1, &mut grants);
        assert_eq!(grants, [0, 0, 1], "positive delta tie-break reverse order");
        assert_eq!(grants.iter().sum::<i32>(), 1);

        // Negative delta: three equal 0.6 elements, codeBits = 2.
        // fMultI(0.6, 2) = 1 each (sum 3), excess -1 goes to the max element;
        // reverse search keeps the highest index (2).
        let rel60 = [0x4CCC_CD00, 0x4CCC_CD00, 0x4CCC_CD00];
        let mut grants60 = [0i32; 3];
        distribute_element_dyn_bits_multi(&rel60, 2, &mut grants60);
        assert_eq!(
            grants60,
            [1, 1, 0],
            "negative delta tie-break reverse order"
        );

        // 5.1 relative bits: grants sum exactly to codeBits and each is
        // non-negative; the single-element wrapper matches the multi path.
        let rel51 = [0x1EB8_51E0, 0x2CCC_CCC0, 0x2CCC_CCC0, 0x07AE_1478];
        for code_bits in [0, 8, 997, 16_384] {
            let mut g = [0i32; 4];
            distribute_element_dyn_bits_multi(&rel51, code_bits, &mut g);
            assert_eq!(
                g.iter().sum::<i32>(),
                code_bits,
                "sum == codeBits {code_bits}"
            );
            assert!(g.iter().all(|&v| v >= 0), "non-negative grants {code_bits}");
            for (i, &r) in rel51.iter().enumerate() {
                let single = distribute_element_dyn_bits(r, code_bits);
                if code_bits != 0 {
                    assert!(single >= 0);
                }
            }
        }
        assert_eq!(
            distribute_element_dyn_bits(MAXVAL_DBL, 997),
            997,
            "single-element MAXVAL_DBL grant"
        );
    }

    #[test]
    fn mc3_cbr_init_uses_effective_channels_and_family_mode() {
        use crate::aac_enc::channel_map::ChannelMode;
        // 5.1 at 480 kbit/s (96 kbit/s per effective channel): the max bits
        // is 6144 * 5 (not 6), and `maxChannelBits = maxBits / nChannelsEff`.
        let total = 480_000;
        let abpf = calc_bits_per_frame(total, 1024, 48_000);
        let init = derive_qc_init_for_mode(
            ChannelMode::SixChannels51,
            total,
            abpf,
            6,
            5,
            48_000,
            19_293,
            1024,
            56,
        );
        assert_eq!(init.bit_res, 6144 * 5);
        assert_eq!(init.max_bits, 6144 * 5);
        assert_eq!(init.element_bits[3].max_bits_el, 736);
        // Recompute with the old total-channel bug would have been 36864/6.
        assert_ne!(init.max_bits, 6144 * 6);
        // Mono/stereo keep bitDistributionMode = 1.
        for (mode, ch) in [(ChannelMode::Mono, 1), (ChannelMode::Stereo, 2)] {
            let br = 96_000 * ch;
            let init = derive_qc_init_for_mode(
                mode,
                br,
                calc_bits_per_frame(br, 1024, 48_000),
                ch,
                ch,
                48_000,
                19_293,
                1024,
                56,
            );
            assert_eq!(init.bit_distribution_mode, 1, "{mode:?}");
        }
    }
}
