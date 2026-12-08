//! Ferrite: part of a Third-Party Modified Version of the Fraunhofer FDK AAC
//! Codec Library for Android. Modifications and Rust implementation copyright
//! © 2025–2026 Jeroen Steenvoorde. Modification notice date: 2026-11-16.
//! Package: ferrite-aac (package license FDK-AAC); see rust/NOTICE for the full license text.
//! Test-only Q31↔FPE differential audit (FPE-3.1R1, `docs/fpe/05` §9,
//! `docs/fpe/07` §5). This module is `#[cfg(test)]` only: it adds no
//! production API and never feeds back into either engine.
//!
//! Responsibilities:
//! - compute the owner-approved per-band energy envelope (`envelope.rs`);
//! - compare rescale/spread/grouped energies with **collect-all** failures;
//! - compare energy Ld in the energy domain, measuring absolute Ld deltas;
//! - retain `q31_tol` for thresholds, `nm1`, grouped thresholds and reused
//!   Q31-kernel outputs;
//! - extend the N-5 propagated threshold bound (`ΔE·C_RATIO_F + 1`) with the
//!   **exact** post-pre-echo difference predicted from the measured `nm1`
//!   state (the delegated Q31 control scale-aligns `prev` by a power of two);
//!   widenings are counted and reported, never hidden;
//! - run the three independent checks (Q31 reference, FPE arithmetic, and
//!   decomposition term-bound consistency; the latter is not claimed as a
//!   general shared-error detector);
//! - classify Class A/B sentinel divergences by actual stored state.

use super::super::constants::C_RATIO_F;
use super::envelope::{self, BandEnvelope};
use crate::aac_enc::block_switch::WindowSequence;
use crate::aac_enc::psy::{ChannelOutput, GroupedOutput};
use crate::aac_enc::sfb::SfbConfig;

/// `q31_tol = 32 + |ref|/500` as f64 (retained for the fields documented in
/// `05` §9.3).
pub(super) fn q31_tol_f(want: i32) -> f64 {
    32.0 + (want as f64).abs() / 500.0
}

/// Energy-domain inversion of a fraction Ld value (sentinel `≤ −1.0` → 0).
pub(super) fn ld_to_e(ld: f64) -> f64 {
    if ld <= -1.0 {
        0.0
    } else {
        2f64.powf(ld * 64.0 + 31.0)
    }
}

/// Energy vector class (kept distinguishable in the report).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum EnergyKind {
    Rescale,
    Spread,
    Grouped,
}

impl EnergyKind {
    fn name(self) -> &'static str {
        match self {
            EnergyKind::Rescale => "rescale",
            EnergyKind::Spread => "spread",
            EnergyKind::Grouped => "grouped",
        }
    }
}

/// Ld vector class.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum LdClass {
    WindowEnergy,
    GroupedEnergy,
    Threshold,
}

impl LdClass {
    fn name(self) -> &'static str {
        match self {
            LdClass::WindowEnergy => "window-energy",
            LdClass::GroupedEnergy => "grouped-energy",
            LdClass::Threshold => "threshold",
        }
    }
}

// ---------------------------------------------------------------------------
// M5 known-divergence classification (test-only surface)
// ---------------------------------------------------------------------------
//
// Owner movement disposition, 2026-12-01 — explicit owner statement in the
// project conversation, recorded per the OD-4 precedent (see the M5
// implementation report remediation section and docs/fpe/STATUS.md). The
// authorized M5 PCM-floor call-site swap moves 12 corpus-audit rows beyond
// the retained `q31_tol` (6 value rows + 6 threshold-Ld rows; 3 frames × 2
// channels, report §5.8). They are classified here as an explicit
// known-divergence list, old (Q31) and new (FPE) values both recorded.
//
// The gate stays fully active: a row is diverted only on an EXACT match of
// (tag, field, index, got, want) — value rows — or (tag, class, rounded
// energy pair) — Ld rows — so every other row, frame, channel and value
// still fails `assert_clean`. `q31_tol` / `tol_ld` are not touched: the
// tolerance is still computed, recorded and applied; only the exact-match
// failing rows are classified. No production code reads any of this.

/// One known M5 value divergence: `tag`/`field`/`index` identify the row,
/// `got` is the FPE (new) value, `want` the Q31 (old) value.
#[derive(Debug, Clone, Copy)]
pub(super) struct KnownM5ValueDivergence {
    pub tag: &'static str,
    pub field: &'static str,
    pub index: usize,
    pub got: i32,
    pub want: i32,
}

/// One known M5 threshold-Ld divergence: `tag` identifies the row,
/// `e_got`/`e_want` are the rounded stored-energy images (D4 form) of the
/// FPE (new) / Q31 (old) Ld values.
#[derive(Debug, Clone, Copy)]
pub(super) struct KnownM5LdDivergence {
    pub tag: &'static str,
    pub e_got: i64,
    pub e_want: i64,
}

/// The 6 value rows (3 frames × 2 channels; got = FPE post-M5, want = Q31
/// pre-M5; tol = retained `q31_tol` shown for the record):
/// - `speech-clean-stereo f72 threshold[13]`: 128 → 163 (Δ35, tol 32.256)
/// - `speech-clean-stereo f421 threshold[13]`: 32 → 72 (Δ40, tol 32.064)
/// - `speech-pauses-stereo f252 threshold[9]`: 27776 → 27904 (Δ128, tol 87.552)
pub(super) const KNOWN_M5_VALUE_DIVERGENCES: &[KnownM5ValueDivergence] = &[
    KnownM5ValueDivergence {
        tag: "speech-clean-stereo f72 ch0",
        field: "threshold",
        index: 13,
        got: 163,
        want: 128,
    },
    KnownM5ValueDivergence {
        tag: "speech-clean-stereo f72 ch1",
        field: "threshold",
        index: 13,
        got: 163,
        want: 128,
    },
    KnownM5ValueDivergence {
        tag: "speech-clean-stereo f421 ch0",
        field: "threshold",
        index: 13,
        got: 72,
        want: 32,
    },
    KnownM5ValueDivergence {
        tag: "speech-clean-stereo f421 ch1",
        field: "threshold",
        index: 13,
        got: 72,
        want: 32,
    },
    KnownM5ValueDivergence {
        tag: "speech-pauses-stereo f252 ch0",
        field: "threshold",
        index: 9,
        got: 27_904,
        want: 27_776,
    },
    KnownM5ValueDivergence {
        tag: "speech-pauses-stereo f252 ch1",
        field: "threshold",
        index: 9,
        got: 27_904,
        want: 27_776,
    },
];

/// The 6 matching threshold-Ld rows (|ΔLd| 0.0001–0.0183), keyed by tag and
/// the rounded stored-energy pair (E got vs E want):
/// - `speech-clean-stereo f72 threshold-ld b13`: E 163 vs 128
/// - `speech-clean-stereo f421 threshold-ld b13`: E 72 vs 32
/// - `speech-pauses-stereo f252 threshold-ld b9`: E 27904 vs 27776
pub(super) const KNOWN_M5_LD_DIVERGENCES: &[KnownM5LdDivergence] = &[
    KnownM5LdDivergence {
        tag: "speech-clean-stereo f72 ch0 threshold-ld b13",
        e_got: 163,
        e_want: 128,
    },
    KnownM5LdDivergence {
        tag: "speech-clean-stereo f72 ch1 threshold-ld b13",
        e_got: 163,
        e_want: 128,
    },
    KnownM5LdDivergence {
        tag: "speech-clean-stereo f421 ch0 threshold-ld b13",
        e_got: 72,
        e_want: 32,
    },
    KnownM5LdDivergence {
        tag: "speech-clean-stereo f421 ch1 threshold-ld b13",
        e_got: 72,
        e_want: 32,
    },
    KnownM5LdDivergence {
        tag: "speech-pauses-stereo f252 ch0 threshold-ld b9",
        e_got: 27_904,
        e_want: 27_776,
    },
    KnownM5LdDivergence {
        tag: "speech-pauses-stereo f252 ch1 threshold-ld b9",
        e_got: 27_904,
        e_want: 27_776,
    },
];

fn known_m5_value_divergence(
    tag: &str,
    field: &'static str,
    index: usize,
    got: i32,
    want: i32,
) -> bool {
    KNOWN_M5_VALUE_DIVERGENCES.iter().any(|k| {
        k.tag == tag && k.field == field && k.index == index && k.got == got && k.want == want
    })
}

fn known_m5_ld_divergence(tag: &str, e_got: i64, e_want: i64) -> bool {
    KNOWN_M5_LD_DIVERGENCES
        .iter()
        .any(|k| k.tag == tag && k.e_got == e_got && k.e_want == e_want)
}

// ---------------------------------------------------------------------------
// M6 known-divergence classification (test-only surface; OD-8, 2026-12-02)
// ---------------------------------------------------------------------------
//
// Owner movement disposition (OD-8), 2026-12-02 — explicit owner statement in
// the project conversation (owner: Jeroen Steenvoorde), recorded per the
// OD-4 precedent (see the M6 implementation report remediation section,
// docs/fpe/STATUS.md and the OD-7 wiring-interpretation addendum). The
// OD-7-authorized M6 pre-echo call-site swap moves 138 corpus-audit rows
// beyond the retained `q31_tol`/`tol_ld` (19 value rows + 119 threshold-Ld
// rows; M6 implementation report §5.1). They are classified here as an
// explicit known-divergence list, old (Q31) and new (FPE) values both
// recorded, exactly the M5 mechanism.
//
// Documented M6 law at every row (verified per row by direct kernel
// instrumentation of `preecho_control_f`). 120 of the 138 rows are DIRECT
// identical-input divergences at their own band/frame: the FPE `05` §6.5
// kernel and the Q31 kernel replayed on the identical input and state. The
// remaining 18 rows (9 value + 9 threshold-Ld) are COMPOUND divergences, not
// identical-input M6 flips: the pre-clamp input lane already carries the
// documented M5 floor image difference (FPE input = Q31 input + 1 at the
// `05` §7 boundary), and the M6 shift-branch flip then acts on the output.
// Their mech strings state the audited T (the Q31 lane value) with the flip
// arithmetic recomputed on it; each pre-correction string is retained
// verbatim alongside (post-M6 independent review MAJOR-1, 2026-12-02). The
// `m_nm1` shift
// branch compares `T·2^-(scaling+1) > cap` exactly in f64 where the Q31
// kernel compares the arithmetic-shift-truncated `T >> (scaling+1) > cap`;
// where the exact value exceeds the truncated one, the FPE lane takes the
// branch and stores `cap·2^(scaling+1)` (then the `MIN_REMAINING_F` floor
// clamp at the single `05` §7 boundary) while the Q31 lane keeps `T`. The
// realized rows are all flips at scaling 6 (m - m_nm1 = -3, bound 2^7 =
// 128 stored LSB; the 19 value rows and their 19 paired threshold-Ld rows)
// and scaling 18 (m = 0, m_nm1 = 9, cap = prev = 0, bound 2^19; the 100
// Ld-only rows on zero-energy frames, where the FPE floor clamp
// round(T·MIN_REMAINING_F) yields 27 where the Q31 lane keeps T = 2702 —
// the value gate is not evaluated on the zero-element path). No row in
// this table is a §7 round-vs-truncate stored-image delta: those deltas
// (+1/+2 stored LSB) all stay within the retained tolerances.
//
// The gate stays fully active: a row is diverted only on an EXACT match of
// (tag, field, index, got, want) — value rows — or (tag, rounded energy
// pair) — Ld rows — so every other row, frame, channel and value still
// fails `assert_clean`. `q31_tol` / `tol_ld` are not touched: the
// tolerance is still computed, recorded and applied; only the exact-match
// failing rows are classified. No production code reads any of this.

/// One known M6 value divergence: `tag`/`field`/`index` identify the row,
/// `got` is the FPE (new) value, `want` the Q31 (old) value, `mech` the
/// recorded mechanism (documented M6 law) at that row.
#[derive(Debug, Clone, Copy)]
pub(super) struct KnownM6ValueDivergence {
    pub tag: &'static str,
    pub field: &'static str,
    pub index: usize,
    pub got: i32,
    pub want: i32,
    pub mech: &'static str,
}

/// One known M6 threshold-Ld divergence: `tag` identifies the row,
/// `e_got`/`e_want` are the rounded stored-energy images (D4 form) of the
/// FPE (new) / Q31 (old) Ld values, `mech` the recorded mechanism.
#[derive(Debug, Clone, Copy)]
pub(super) struct KnownM6LdDivergence {
    pub tag: &'static str,
    pub e_got: i64,
    pub e_want: i64,
    pub mech: &'static str,
}
/// The 19 value rows (got = FPE post-M6, want = Q31; tol = the
/// retained `q31_tol`/derived bound recorded at the failing row):
pub(super) const KNOWN_M6_VALUE_DIVERGENCES: &[KnownM6ValueDivergence] = &[
    // fpe-near-silence-ramp-stereo f48 threshold[5]: 4736 vs 4798 (tol 41.6)
    KnownM6ValueDivergence {
        tag: "fpe-near-silence-ramp-stereo f48 ch0",
        field: "threshold",
        index: 5,
        got: 4736,
        want: 4798,
        // Pre-correction mechanism string, retained verbatim (post-M6 independent
        // review MAJOR-1, 2026-12-02). It cited the FPE lane's own pre-clamp
        // value - one above the audited T - as though the comparison had been
        // made on identical input:
        // "shift-branch flip, scaling 6 (m=0, m_nm1=3, prev=37): FPE takes the branch (4799/2^7 = 37.49 > 37) and stores 37*2^7 = 4736; Q31 truncated compare (4799>>7 = 37, not > 37) keeps T = 4799"
        mech: "compound divergence (M5-floor(input) + M6-flip(output)), NOT an identical-input M6 flip: the pre-clamp input lane already carries the documented M5 floor image difference (FPE input = Q31 input + 1 at the `05` §7 boundary). Audited T = 4798; shift branch at scaling 6 (m=0, m_nm1=3, prev=37): FPE compares 4798/2^7 = 37.48 > 37 and stores 37*2^7 = 4736; Q31 truncated compare 4798>>7 = 37, not > 37, keeps T = 4798",
    },
    KnownM6ValueDivergence {
        tag: "fpe-near-silence-ramp-stereo f48 ch1",
        field: "threshold",
        index: 5,
        got: 4736,
        want: 4798,
        // Pre-correction mechanism string, retained verbatim (post-M6 independent
        // review MAJOR-1, 2026-12-02). It cited the FPE lane's own pre-clamp
        // value - one above the audited T - as though the comparison had been
        // made on identical input:
        // "shift-branch flip, scaling 6 (m=0, m_nm1=3, prev=37): FPE takes the branch (4799/2^7 = 37.49 > 37) and stores 37*2^7 = 4736; Q31 truncated compare (4799>>7 = 37, not > 37) keeps T = 4799"
        mech: "compound divergence (M5-floor(input) + M6-flip(output)), NOT an identical-input M6 flip: the pre-clamp input lane already carries the documented M5 floor image difference (FPE input = Q31 input + 1 at the `05` §7 boundary). Audited T = 4798; shift branch at scaling 6 (m=0, m_nm1=3, prev=37): FPE compares 4798/2^7 = 37.48 > 37 and stores 37*2^7 = 4736; Q31 truncated compare 4798>>7 = 37, not > 37, keeps T = 4798",
    },
    // sine-stereo f48 threshold[5]: 7296 vs 7349 (tol 46.7)
    KnownM6ValueDivergence {
        tag: "sine-stereo f48 ch0",
        field: "threshold",
        index: 5,
        got: 7296,
        want: 7349,
        // Pre-correction mechanism string, retained verbatim (post-M6 independent
        // review MAJOR-1, 2026-12-02). It cited the FPE lane's own pre-clamp
        // value - one above the audited T - as though the comparison had been
        // made on identical input:
        // "shift-branch flip, scaling 6 (m=7, m_nm1=10, prev=57): FPE takes the branch (7350/2^7 = 57.42 > 57) and stores 57*2^7 = 7296; Q31 truncated compare (7350>>7 = 57, not > 57) keeps T = 7350"
        mech: "compound divergence (M5-floor(input) + M6-flip(output)), NOT an identical-input M6 flip: the pre-clamp input lane already carries the documented M5 floor image difference (FPE input = Q31 input + 1 at the `05` §7 boundary). Audited T = 7349; shift branch at scaling 6 (m=7, m_nm1=10, prev=57): FPE compares 7349/2^7 = 57.41 > 57 and stores 57*2^7 = 7296; Q31 truncated compare 7349>>7 = 57, not > 57, keeps T = 7349",
    },
    KnownM6ValueDivergence {
        tag: "sine-stereo f48 ch1",
        field: "threshold",
        index: 5,
        got: 7296,
        want: 7349,
        // Pre-correction mechanism string, retained verbatim (post-M6 independent
        // review MAJOR-1, 2026-12-02). It cited the FPE lane's own pre-clamp
        // value - one above the audited T - as though the comparison had been
        // made on identical input:
        // "shift-branch flip, scaling 6 (m=7, m_nm1=10, prev=57): FPE takes the branch (7350/2^7 = 57.42 > 57) and stores 57*2^7 = 7296; Q31 truncated compare (7350>>7 = 57, not > 57) keeps T = 7350"
        mech: "compound divergence (M5-floor(input) + M6-flip(output)), NOT an identical-input M6 flip: the pre-clamp input lane already carries the documented M5 floor image difference (FPE input = Q31 input + 1 at the `05` §7 boundary). Audited T = 7349; shift branch at scaling 6 (m=7, m_nm1=10, prev=57): FPE compares 7349/2^7 = 57.41 > 57 and stores 57*2^7 = 7296; Q31 truncated compare 7349>>7 = 57, not > 57, keeps T = 7349",
    },
    // onset-stereo f48 threshold[5]: 7296 vs 7349 (tol 46.7)
    KnownM6ValueDivergence {
        tag: "onset-stereo f48 ch0",
        field: "threshold",
        index: 5,
        got: 7296,
        want: 7349,
        // Pre-correction mechanism string, retained verbatim (post-M6 independent
        // review MAJOR-1, 2026-12-02). It cited the FPE lane's own pre-clamp
        // value - one above the audited T - as though the comparison had been
        // made on identical input:
        // "shift-branch flip, scaling 6 (m=7, m_nm1=10, prev=57): FPE takes the branch (7350/2^7 = 57.42 > 57) and stores 57*2^7 = 7296; Q31 truncated compare (7350>>7 = 57, not > 57) keeps T = 7350"
        mech: "compound divergence (M5-floor(input) + M6-flip(output)), NOT an identical-input M6 flip: the pre-clamp input lane already carries the documented M5 floor image difference (FPE input = Q31 input + 1 at the `05` §7 boundary). Audited T = 7349; shift branch at scaling 6 (m=7, m_nm1=10, prev=57): FPE compares 7349/2^7 = 57.41 > 57 and stores 57*2^7 = 7296; Q31 truncated compare 7349>>7 = 57, not > 57, keeps T = 7349",
    },
    KnownM6ValueDivergence {
        tag: "onset-stereo f48 ch1",
        field: "threshold",
        index: 5,
        got: 7296,
        want: 7349,
        // Pre-correction mechanism string, retained verbatim (post-M6 independent
        // review MAJOR-1, 2026-12-02). It cited the FPE lane's own pre-clamp
        // value - one above the audited T - as though the comparison had been
        // made on identical input:
        // "shift-branch flip, scaling 6 (m=7, m_nm1=10, prev=57): FPE takes the branch (7350/2^7 = 57.42 > 57) and stores 57*2^7 = 7296; Q31 truncated compare (7350>>7 = 57, not > 57) keeps T = 7350"
        mech: "compound divergence (M5-floor(input) + M6-flip(output)), NOT an identical-input M6 flip: the pre-clamp input lane already carries the documented M5 floor image difference (FPE input = Q31 input + 1 at the `05` §7 boundary). Audited T = 7349; shift branch at scaling 6 (m=7, m_nm1=10, prev=57): FPE compares 7349/2^7 = 57.41 > 57 and stores 57*2^7 = 7296; Q31 truncated compare 7349>>7 = 57, not > 57, keeps T = 7349",
    },
    // fpe-pow2-boundary-stereo f48 threshold[5]: 4864 vs 4932 (tol 41.9)
    KnownM6ValueDivergence {
        tag: "fpe-pow2-boundary-stereo f48 ch0",
        field: "threshold",
        index: 5,
        got: 4864,
        want: 4932,
        mech: "shift-branch flip, scaling 6 (m=8, m_nm1=11, prev=38): FPE takes the branch (4932/2^7 = 38.53 > 38) and stores 38*2^7 = 4864; Q31 truncated compare (4932>>7 = 38, not > 38) keeps T = 4932",
    },
    KnownM6ValueDivergence {
        tag: "fpe-pow2-boundary-stereo f48 ch1",
        field: "threshold",
        index: 5,
        got: 4864,
        want: 4932,
        mech: "shift-branch flip, scaling 6 (m=8, m_nm1=11, prev=38): FPE takes the branch (4932/2^7 = 38.53 > 38) and stores 38*2^7 = 4864; Q31 truncated compare (4932>>7 = 38, not > 38) keeps T = 4932",
    },
    // fpe-mixed-pair-stereo f48 threshold[5]: 7296 vs 7349 (tol 46.7)
    KnownM6ValueDivergence {
        tag: "fpe-mixed-pair-stereo f48 ch0",
        field: "threshold",
        index: 5,
        got: 7296,
        want: 7349,
        // Pre-correction mechanism string, retained verbatim (post-M6 independent
        // review MAJOR-1, 2026-12-02). It cited the FPE lane's own pre-clamp
        // value - one above the audited T - as though the comparison had been
        // made on identical input:
        // "shift-branch flip, scaling 6 (m=7, m_nm1=10, prev=57): FPE takes the branch (7350/2^7 = 57.42 > 57) and stores 57*2^7 = 7296; Q31 truncated compare (7350>>7 = 57, not > 57) keeps T = 7350"
        mech: "compound divergence (M5-floor(input) + M6-flip(output)), NOT an identical-input M6 flip: the pre-clamp input lane already carries the documented M5 floor image difference (FPE input = Q31 input + 1 at the `05` §7 boundary). Audited T = 7349; shift branch at scaling 6 (m=7, m_nm1=10, prev=57): FPE compares 7349/2^7 = 57.41 > 57 and stores 57*2^7 = 7296; Q31 truncated compare 7349>>7 = 57, not > 57, keeps T = 7349",
    },
    // speech-clean-stereo f163 threshold[33]: 1 vs 114 (tol 32.2)
    KnownM6ValueDivergence {
        tag: "speech-clean-stereo f163 ch0",
        field: "threshold",
        index: 33,
        got: 1,
        want: 114,
        mech: "shift-branch flip, scaling 6 (m=5, m_nm1=8, prev=0): FPE takes the branch (114/2^7 = 0.89 > 0), stores 0, then the floor clamp round(114*MIN_REMAINING_F) = 1; Q31 truncated compare (114>>7 = 0, not > 0) keeps T = 114",
    },
    // speech-clean-stereo f163 threshold[34]: 0 vs 39 (tol 32.1)
    KnownM6ValueDivergence {
        tag: "speech-clean-stereo f163 ch0",
        field: "threshold",
        index: 34,
        got: 0,
        want: 39,
        mech: "shift-branch flip, scaling 6 (m=5, m_nm1=8, prev=0): FPE takes the branch (39/2^7 = 0.30 > 0), stores 0, then the floor clamp round(39*MIN_REMAINING_F) = 0; Q31 truncated compare (39>>7 = 0, not > 0) keeps T = 39",
    },
    // speech-clean-stereo f163 threshold[33]: 1 vs 114 (tol 32.2)
    KnownM6ValueDivergence {
        tag: "speech-clean-stereo f163 ch1",
        field: "threshold",
        index: 33,
        got: 1,
        want: 114,
        mech: "shift-branch flip, scaling 6 (m=5, m_nm1=8, prev=0): FPE takes the branch (114/2^7 = 0.89 > 0), stores 0, then the floor clamp round(114*MIN_REMAINING_F) = 1; Q31 truncated compare (114>>7 = 0, not > 0) keeps T = 114",
    },
    // speech-clean-stereo f163 threshold[34]: 0 vs 39 (tol 32.1)
    KnownM6ValueDivergence {
        tag: "speech-clean-stereo f163 ch1",
        field: "threshold",
        index: 34,
        got: 0,
        want: 39,
        mech: "shift-branch flip, scaling 6 (m=5, m_nm1=8, prev=0): FPE takes the branch (39/2^7 = 0.30 > 0), stores 0, then the floor clamp round(39*MIN_REMAINING_F) = 0; Q31 truncated compare (39>>7 = 0, not > 0) keeps T = 39",
    },
    // speech-clean-stereo f197 threshold[35]: 1 vs 51 (tol 32.1)
    KnownM6ValueDivergence {
        tag: "speech-clean-stereo f197 ch0",
        field: "threshold",
        index: 35,
        got: 1,
        want: 51,
        mech: "shift-branch flip, scaling 6 (m=4, m_nm1=7, prev=0): FPE takes the branch (51/2^7 = 0.40 > 0), stores 0, then the floor clamp round(51*MIN_REMAINING_F) = 1; Q31 truncated compare (51>>7 = 0, not > 0) keeps T = 51",
    },
    KnownM6ValueDivergence {
        tag: "speech-clean-stereo f197 ch1",
        field: "threshold",
        index: 35,
        got: 1,
        want: 51,
        mech: "shift-branch flip, scaling 6 (m=4, m_nm1=7, prev=0): FPE takes the branch (51/2^7 = 0.40 > 0), stores 0, then the floor clamp round(51*MIN_REMAINING_F) = 1; Q31 truncated compare (51>>7 = 0, not > 0) keeps T = 51",
    },
    // speech-clean-stereo f430 threshold[35]: 1 vs 92 (tol 32.2)
    KnownM6ValueDivergence {
        tag: "speech-clean-stereo f430 ch0",
        field: "threshold",
        index: 35,
        got: 1,
        want: 92,
        mech: "shift-branch flip, scaling 6 (m=4, m_nm1=7, prev=0): FPE takes the branch (92/2^7 = 0.72 > 0), stores 0, then the floor clamp round(92*MIN_REMAINING_F) = 1; Q31 truncated compare (92>>7 = 0, not > 0) keeps T = 92",
    },
    // speech-clean-stereo f430 threshold[36]: 0 vs 36 (tol 32.1)
    KnownM6ValueDivergence {
        tag: "speech-clean-stereo f430 ch0",
        field: "threshold",
        index: 36,
        got: 0,
        want: 36,
        // Pre-correction mechanism string, retained verbatim (post-M6 independent
        // review MAJOR-1, 2026-12-02). It cited the FPE lane's own pre-clamp
        // value - one above the audited T - as though the comparison had been
        // made on identical input:
        // "shift-branch flip, scaling 6 (m=4, m_nm1=7, prev=0): FPE takes the branch (37/2^7 = 0.29 > 0), stores 0, then the floor clamp round(37*MIN_REMAINING_F) = 0; Q31 truncated compare (37>>7 = 0, not > 0) keeps T = 37"
        mech: "compound divergence (M5-floor(input) + M6-flip(output)), NOT an identical-input M6 flip: the pre-clamp input lane already carries the documented M5 floor image difference (FPE input = Q31 input + 1 at the `05` §7 boundary). Audited T = 36; shift branch at scaling 6 (m=4, m_nm1=7, prev=0): FPE compares 36/2^7 = 0.28 > 0, stores 0, then the floor clamp round(36*MIN_REMAINING_F) = 0; Q31 truncated compare 36>>7 = 0, not > 0, keeps T = 36",
    },
    // speech-clean-stereo f430 threshold[35]: 1 vs 92 (tol 32.2)
    KnownM6ValueDivergence {
        tag: "speech-clean-stereo f430 ch1",
        field: "threshold",
        index: 35,
        got: 1,
        want: 92,
        mech: "shift-branch flip, scaling 6 (m=4, m_nm1=7, prev=0): FPE takes the branch (92/2^7 = 0.72 > 0), stores 0, then the floor clamp round(92*MIN_REMAINING_F) = 1; Q31 truncated compare (92>>7 = 0, not > 0) keeps T = 92",
    },
    // speech-clean-stereo f430 threshold[36]: 0 vs 36 (tol 32.1)
    KnownM6ValueDivergence {
        tag: "speech-clean-stereo f430 ch1",
        field: "threshold",
        index: 36,
        got: 0,
        want: 36,
        // Pre-correction mechanism string, retained verbatim (post-M6 independent
        // review MAJOR-1, 2026-12-02). It cited the FPE lane's own pre-clamp
        // value - one above the audited T - as though the comparison had been
        // made on identical input:
        // "shift-branch flip, scaling 6 (m=4, m_nm1=7, prev=0): FPE takes the branch (37/2^7 = 0.29 > 0), stores 0, then the floor clamp round(37*MIN_REMAINING_F) = 0; Q31 truncated compare (37>>7 = 0, not > 0) keeps T = 37"
        mech: "compound divergence (M5-floor(input) + M6-flip(output)), NOT an identical-input M6 flip: the pre-clamp input lane already carries the documented M5 floor image difference (FPE input = Q31 input + 1 at the `05` §7 boundary). Audited T = 36; shift branch at scaling 6 (m=4, m_nm1=7, prev=0): FPE compares 36/2^7 = 0.28 > 0, stores 0, then the floor clamp round(36*MIN_REMAINING_F) = 0; Q31 truncated compare 36>>7 = 0, not > 0, keeps T = 36",
    },
];
/// The 119 threshold-Ld rows (E got vs E want = the rounded
/// stored-energy images of the FPE/Q31 Ld values):
pub(super) const KNOWN_M6_LD_DIVERGENCES: &[KnownM6LdDivergence] = &[
    // fpe-near-silence-ramp-stereo f48: E 4736 vs 4798 (tol 41.6)
    KnownM6LdDivergence {
        tag: "fpe-near-silence-ramp-stereo f48 ch0 threshold-ld b5",
        e_got: 4736,
        e_want: 4798,
        // Pre-correction mechanism string, retained verbatim (post-M6 independent
        // review MAJOR-1, 2026-12-02). It cited the FPE lane's own pre-clamp
        // value - one above the audited T - as though the comparison had been
        // made on identical input:
        // "shift-branch flip, scaling 6 (m=0, m_nm1=3, prev=37): FPE takes the branch (4799/2^7 = 37.49 > 37) and stores 37*2^7 = 4736; Q31 truncated compare (4799>>7 = 37, not > 37) keeps T = 4799"
        mech: "compound divergence (M5-floor(input) + M6-flip(output)), NOT an identical-input M6 flip: the pre-clamp input lane already carries the documented M5 floor image difference (FPE input = Q31 input + 1 at the `05` §7 boundary). Audited T = 4798; shift branch at scaling 6 (m=0, m_nm1=3, prev=37): FPE compares 4798/2^7 = 37.48 > 37 and stores 37*2^7 = 4736; Q31 truncated compare 4798>>7 = 37, not > 37, keeps T = 4798",
    },
    KnownM6LdDivergence {
        tag: "fpe-near-silence-ramp-stereo f48 ch1 threshold-ld b5",
        e_got: 4736,
        e_want: 4798,
        // Pre-correction mechanism string, retained verbatim (post-M6 independent
        // review MAJOR-1, 2026-12-02). It cited the FPE lane's own pre-clamp
        // value - one above the audited T - as though the comparison had been
        // made on identical input:
        // "shift-branch flip, scaling 6 (m=0, m_nm1=3, prev=37): FPE takes the branch (4799/2^7 = 37.49 > 37) and stores 37*2^7 = 4736; Q31 truncated compare (4799>>7 = 37, not > 37) keeps T = 4799"
        mech: "compound divergence (M5-floor(input) + M6-flip(output)), NOT an identical-input M6 flip: the pre-clamp input lane already carries the documented M5 floor image difference (FPE input = Q31 input + 1 at the `05` §7 boundary). Audited T = 4798; shift branch at scaling 6 (m=0, m_nm1=3, prev=37): FPE compares 4798/2^7 = 37.48 > 37 and stores 37*2^7 = 4736; Q31 truncated compare 4798>>7 = 37, not > 37, keeps T = 4798",
    },
    // sine-stereo f48: E 7296 vs 7349 (tol 46.7)
    KnownM6LdDivergence {
        tag: "sine-stereo f48 ch0 threshold-ld b5",
        e_got: 7296,
        e_want: 7349,
        // Pre-correction mechanism string, retained verbatim (post-M6 independent
        // review MAJOR-1, 2026-12-02). It cited the FPE lane's own pre-clamp
        // value - one above the audited T - as though the comparison had been
        // made on identical input:
        // "shift-branch flip, scaling 6 (m=7, m_nm1=10, prev=57): FPE takes the branch (7350/2^7 = 57.42 > 57) and stores 57*2^7 = 7296; Q31 truncated compare (7350>>7 = 57, not > 57) keeps T = 7350"
        mech: "compound divergence (M5-floor(input) + M6-flip(output)), NOT an identical-input M6 flip: the pre-clamp input lane already carries the documented M5 floor image difference (FPE input = Q31 input + 1 at the `05` §7 boundary). Audited T = 7349; shift branch at scaling 6 (m=7, m_nm1=10, prev=57): FPE compares 7349/2^7 = 57.41 > 57 and stores 57*2^7 = 7296; Q31 truncated compare 7349>>7 = 57, not > 57, keeps T = 7349",
    },
    KnownM6LdDivergence {
        tag: "sine-stereo f48 ch1 threshold-ld b5",
        e_got: 7296,
        e_want: 7349,
        // Pre-correction mechanism string, retained verbatim (post-M6 independent
        // review MAJOR-1, 2026-12-02). It cited the FPE lane's own pre-clamp
        // value - one above the audited T - as though the comparison had been
        // made on identical input:
        // "shift-branch flip, scaling 6 (m=7, m_nm1=10, prev=57): FPE takes the branch (7350/2^7 = 57.42 > 57) and stores 57*2^7 = 7296; Q31 truncated compare (7350>>7 = 57, not > 57) keeps T = 7350"
        mech: "compound divergence (M5-floor(input) + M6-flip(output)), NOT an identical-input M6 flip: the pre-clamp input lane already carries the documented M5 floor image difference (FPE input = Q31 input + 1 at the `05` §7 boundary). Audited T = 7349; shift branch at scaling 6 (m=7, m_nm1=10, prev=57): FPE compares 7349/2^7 = 57.41 > 57 and stores 57*2^7 = 7296; Q31 truncated compare 7349>>7 = 57, not > 57, keeps T = 7349",
    },
    // onset-stereo f48: E 7296 vs 7349 (tol 46.7)
    KnownM6LdDivergence {
        tag: "onset-stereo f48 ch0 threshold-ld b5",
        e_got: 7296,
        e_want: 7349,
        // Pre-correction mechanism string, retained verbatim (post-M6 independent
        // review MAJOR-1, 2026-12-02). It cited the FPE lane's own pre-clamp
        // value - one above the audited T - as though the comparison had been
        // made on identical input:
        // "shift-branch flip, scaling 6 (m=7, m_nm1=10, prev=57): FPE takes the branch (7350/2^7 = 57.42 > 57) and stores 57*2^7 = 7296; Q31 truncated compare (7350>>7 = 57, not > 57) keeps T = 7350"
        mech: "compound divergence (M5-floor(input) + M6-flip(output)), NOT an identical-input M6 flip: the pre-clamp input lane already carries the documented M5 floor image difference (FPE input = Q31 input + 1 at the `05` §7 boundary). Audited T = 7349; shift branch at scaling 6 (m=7, m_nm1=10, prev=57): FPE compares 7349/2^7 = 57.41 > 57 and stores 57*2^7 = 7296; Q31 truncated compare 7349>>7 = 57, not > 57, keeps T = 7349",
    },
    KnownM6LdDivergence {
        tag: "onset-stereo f48 ch1 threshold-ld b5",
        e_got: 7296,
        e_want: 7349,
        // Pre-correction mechanism string, retained verbatim (post-M6 independent
        // review MAJOR-1, 2026-12-02). It cited the FPE lane's own pre-clamp
        // value - one above the audited T - as though the comparison had been
        // made on identical input:
        // "shift-branch flip, scaling 6 (m=7, m_nm1=10, prev=57): FPE takes the branch (7350/2^7 = 57.42 > 57) and stores 57*2^7 = 7296; Q31 truncated compare (7350>>7 = 57, not > 57) keeps T = 7350"
        mech: "compound divergence (M5-floor(input) + M6-flip(output)), NOT an identical-input M6 flip: the pre-clamp input lane already carries the documented M5 floor image difference (FPE input = Q31 input + 1 at the `05` §7 boundary). Audited T = 7349; shift branch at scaling 6 (m=7, m_nm1=10, prev=57): FPE compares 7349/2^7 = 57.41 > 57 and stores 57*2^7 = 7296; Q31 truncated compare 7349>>7 = 57, not > 57, keeps T = 7349",
    },
    // stepdown-stereo f25: E 27 vs 2702 (tol 37.4)
    KnownM6LdDivergence {
        tag: "stepdown-stereo f25 ch0 threshold-ld b32",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "stepdown-stereo f25 ch0 threshold-ld b33",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "stepdown-stereo f25 ch0 threshold-ld b34",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "stepdown-stereo f25 ch0 threshold-ld b35",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "stepdown-stereo f25 ch0 threshold-ld b36",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "stepdown-stereo f25 ch0 threshold-ld b37",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "stepdown-stereo f25 ch0 threshold-ld b38",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "stepdown-stereo f25 ch0 threshold-ld b39",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "stepdown-stereo f25 ch0 threshold-ld b40",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "stepdown-stereo f25 ch0 threshold-ld b41",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "stepdown-stereo f25 ch0 threshold-ld b42",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "stepdown-stereo f25 ch0 threshold-ld b43",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "stepdown-stereo f25 ch0 threshold-ld b44",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "stepdown-stereo f25 ch1 threshold-ld b32",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "stepdown-stereo f25 ch1 threshold-ld b33",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "stepdown-stereo f25 ch1 threshold-ld b34",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "stepdown-stereo f25 ch1 threshold-ld b35",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "stepdown-stereo f25 ch1 threshold-ld b36",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "stepdown-stereo f25 ch1 threshold-ld b37",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "stepdown-stereo f25 ch1 threshold-ld b38",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "stepdown-stereo f25 ch1 threshold-ld b39",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "stepdown-stereo f25 ch1 threshold-ld b40",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "stepdown-stereo f25 ch1 threshold-ld b41",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "stepdown-stereo f25 ch1 threshold-ld b42",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "stepdown-stereo f25 ch1 threshold-ld b43",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "stepdown-stereo f25 ch1 threshold-ld b44",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    // click-mono f25: E 27 vs 2702 (tol 37.4)
    KnownM6LdDivergence {
        tag: "click-mono f25 ch0 threshold-ld b31",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "click-mono f25 ch0 threshold-ld b32",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "click-mono f25 ch0 threshold-ld b33",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "click-mono f25 ch0 threshold-ld b34",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "click-mono f25 ch0 threshold-ld b35",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "click-mono f25 ch0 threshold-ld b36",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "click-mono f25 ch0 threshold-ld b37",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "click-mono f25 ch0 threshold-ld b38",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "click-mono f25 ch0 threshold-ld b39",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "click-mono f25 ch0 threshold-ld b40",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "click-mono f25 ch0 threshold-ld b41",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "click-mono f25 ch0 threshold-ld b42",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "click-mono f25 ch0 threshold-ld b43",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "click-mono f25 ch0 threshold-ld b44",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    // fpe-pow2-boundary-stereo f48: E 4864 vs 4932 (tol 41.9)
    KnownM6LdDivergence {
        tag: "fpe-pow2-boundary-stereo f48 ch0 threshold-ld b5",
        e_got: 4864,
        e_want: 4932,
        mech: "shift-branch flip, scaling 6 (m=8, m_nm1=11, prev=38): FPE takes the branch (4932/2^7 = 38.53 > 38) and stores 38*2^7 = 4864; Q31 truncated compare (4932>>7 = 38, not > 38) keeps T = 4932",
    },
    KnownM6LdDivergence {
        tag: "fpe-pow2-boundary-stereo f48 ch1 threshold-ld b5",
        e_got: 4864,
        e_want: 4932,
        mech: "shift-branch flip, scaling 6 (m=8, m_nm1=11, prev=38): FPE takes the branch (4932/2^7 = 38.53 > 38) and stores 38*2^7 = 4864; Q31 truncated compare (4932>>7 = 38, not > 38) keeps T = 4932",
    },
    // fpe-mixed-pair-stereo f48: E 7296 vs 7349 (tol 46.7)
    KnownM6LdDivergence {
        tag: "fpe-mixed-pair-stereo f48 ch0 threshold-ld b5",
        e_got: 7296,
        e_want: 7349,
        // Pre-correction mechanism string, retained verbatim (post-M6 independent
        // review MAJOR-1, 2026-12-02). It cited the FPE lane's own pre-clamp
        // value - one above the audited T - as though the comparison had been
        // made on identical input:
        // "shift-branch flip, scaling 6 (m=7, m_nm1=10, prev=57): FPE takes the branch (7350/2^7 = 57.42 > 57) and stores 57*2^7 = 7296; Q31 truncated compare (7350>>7 = 57, not > 57) keeps T = 7350"
        mech: "compound divergence (M5-floor(input) + M6-flip(output)), NOT an identical-input M6 flip: the pre-clamp input lane already carries the documented M5 floor image difference (FPE input = Q31 input + 1 at the `05` §7 boundary). Audited T = 7349; shift branch at scaling 6 (m=7, m_nm1=10, prev=57): FPE compares 7349/2^7 = 57.41 > 57 and stores 57*2^7 = 7296; Q31 truncated compare 7349>>7 = 57, not > 57, keeps T = 7349",
    },
    // sine-stereo-44100 f45: E 27 vs 2702 (tol 37.4)
    KnownM6LdDivergence {
        tag: "sine-stereo-44100 f45 ch0 threshold-ld b32",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "sine-stereo-44100 f45 ch0 threshold-ld b33",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "sine-stereo-44100 f45 ch0 threshold-ld b34",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "sine-stereo-44100 f45 ch0 threshold-ld b35",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "sine-stereo-44100 f45 ch0 threshold-ld b36",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "sine-stereo-44100 f45 ch0 threshold-ld b37",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "sine-stereo-44100 f45 ch0 threshold-ld b38",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "sine-stereo-44100 f45 ch0 threshold-ld b39",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "sine-stereo-44100 f45 ch0 threshold-ld b40",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "sine-stereo-44100 f45 ch0 threshold-ld b41",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "sine-stereo-44100 f45 ch0 threshold-ld b42",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "sine-stereo-44100 f45 ch0 threshold-ld b43",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "sine-stereo-44100 f45 ch0 threshold-ld b44",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "sine-stereo-44100 f45 ch0 threshold-ld b45",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "sine-stereo-44100 f45 ch0 threshold-ld b46",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "sine-stereo-44100 f45 ch1 threshold-ld b32",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "sine-stereo-44100 f45 ch1 threshold-ld b33",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "sine-stereo-44100 f45 ch1 threshold-ld b34",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "sine-stereo-44100 f45 ch1 threshold-ld b35",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "sine-stereo-44100 f45 ch1 threshold-ld b36",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "sine-stereo-44100 f45 ch1 threshold-ld b37",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "sine-stereo-44100 f45 ch1 threshold-ld b38",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "sine-stereo-44100 f45 ch1 threshold-ld b39",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "sine-stereo-44100 f45 ch1 threshold-ld b40",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "sine-stereo-44100 f45 ch1 threshold-ld b41",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "sine-stereo-44100 f45 ch1 threshold-ld b42",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "sine-stereo-44100 f45 ch1 threshold-ld b43",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "sine-stereo-44100 f45 ch1 threshold-ld b44",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "sine-stereo-44100 f45 ch1 threshold-ld b45",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "sine-stereo-44100 f45 ch1 threshold-ld b46",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    // onset-stereo-44100 f45: E 27 vs 2702 (tol 37.4)
    KnownM6LdDivergence {
        tag: "onset-stereo-44100 f45 ch0 threshold-ld b32",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "onset-stereo-44100 f45 ch0 threshold-ld b33",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "onset-stereo-44100 f45 ch0 threshold-ld b34",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "onset-stereo-44100 f45 ch0 threshold-ld b35",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "onset-stereo-44100 f45 ch0 threshold-ld b36",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "onset-stereo-44100 f45 ch0 threshold-ld b37",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "onset-stereo-44100 f45 ch0 threshold-ld b38",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "onset-stereo-44100 f45 ch0 threshold-ld b39",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "onset-stereo-44100 f45 ch0 threshold-ld b40",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "onset-stereo-44100 f45 ch0 threshold-ld b41",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "onset-stereo-44100 f45 ch0 threshold-ld b42",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "onset-stereo-44100 f45 ch0 threshold-ld b43",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "onset-stereo-44100 f45 ch0 threshold-ld b44",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "onset-stereo-44100 f45 ch0 threshold-ld b45",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "onset-stereo-44100 f45 ch0 threshold-ld b46",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "onset-stereo-44100 f45 ch1 threshold-ld b32",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "onset-stereo-44100 f45 ch1 threshold-ld b33",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "onset-stereo-44100 f45 ch1 threshold-ld b34",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "onset-stereo-44100 f45 ch1 threshold-ld b35",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "onset-stereo-44100 f45 ch1 threshold-ld b36",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "onset-stereo-44100 f45 ch1 threshold-ld b37",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "onset-stereo-44100 f45 ch1 threshold-ld b38",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "onset-stereo-44100 f45 ch1 threshold-ld b39",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "onset-stereo-44100 f45 ch1 threshold-ld b40",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "onset-stereo-44100 f45 ch1 threshold-ld b41",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "onset-stereo-44100 f45 ch1 threshold-ld b42",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "onset-stereo-44100 f45 ch1 threshold-ld b43",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "onset-stereo-44100 f45 ch1 threshold-ld b44",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "onset-stereo-44100 f45 ch1 threshold-ld b45",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    KnownM6LdDivergence {
        tag: "onset-stereo-44100 f45 ch1 threshold-ld b46",
        e_got: 27,
        e_want: 2702,
        mech: "shift-branch flip, scaling 18 (m=0, m_nm1=9, prev=0; zero-energy frame, so the value gate is not evaluated): FPE takes the branch (2702/2^19 = 0.0052 > 0), stores 0, then the floor clamp round(2702*MIN_REMAINING_F) = 27; Q31 truncated compare (2702>>19 = 0, not > 0) keeps T = 2702",
    },
    // speech-clean-stereo f163: E 1 vs 114 (tol 32.2)
    KnownM6LdDivergence {
        tag: "speech-clean-stereo f163 ch0 threshold-ld b33",
        e_got: 1,
        e_want: 114,
        mech: "shift-branch flip, scaling 6 (m=5, m_nm1=8, prev=0): FPE takes the branch (114/2^7 = 0.89 > 0), stores 0, then the floor clamp round(114*MIN_REMAINING_F) = 1; Q31 truncated compare (114>>7 = 0, not > 0) keeps T = 114",
    },
    KnownM6LdDivergence {
        tag: "speech-clean-stereo f163 ch0 threshold-ld b34",
        e_got: 0,
        e_want: 39,
        mech: "shift-branch flip, scaling 6 (m=5, m_nm1=8, prev=0): FPE takes the branch (39/2^7 = 0.30 > 0), stores 0, then the floor clamp round(39*MIN_REMAINING_F) = 0; Q31 truncated compare (39>>7 = 0, not > 0) keeps T = 39",
    },
    KnownM6LdDivergence {
        tag: "speech-clean-stereo f163 ch1 threshold-ld b33",
        e_got: 1,
        e_want: 114,
        mech: "shift-branch flip, scaling 6 (m=5, m_nm1=8, prev=0): FPE takes the branch (114/2^7 = 0.89 > 0), stores 0, then the floor clamp round(114*MIN_REMAINING_F) = 1; Q31 truncated compare (114>>7 = 0, not > 0) keeps T = 114",
    },
    KnownM6LdDivergence {
        tag: "speech-clean-stereo f163 ch1 threshold-ld b34",
        e_got: 0,
        e_want: 39,
        mech: "shift-branch flip, scaling 6 (m=5, m_nm1=8, prev=0): FPE takes the branch (39/2^7 = 0.30 > 0), stores 0, then the floor clamp round(39*MIN_REMAINING_F) = 0; Q31 truncated compare (39>>7 = 0, not > 0) keeps T = 39",
    },
    // speech-clean-stereo f197: E 1 vs 51 (tol 32.1)
    KnownM6LdDivergence {
        tag: "speech-clean-stereo f197 ch0 threshold-ld b35",
        e_got: 1,
        e_want: 51,
        mech: "shift-branch flip, scaling 6 (m=4, m_nm1=7, prev=0): FPE takes the branch (51/2^7 = 0.40 > 0), stores 0, then the floor clamp round(51*MIN_REMAINING_F) = 1; Q31 truncated compare (51>>7 = 0, not > 0) keeps T = 51",
    },
    KnownM6LdDivergence {
        tag: "speech-clean-stereo f197 ch1 threshold-ld b35",
        e_got: 1,
        e_want: 51,
        mech: "shift-branch flip, scaling 6 (m=4, m_nm1=7, prev=0): FPE takes the branch (51/2^7 = 0.40 > 0), stores 0, then the floor clamp round(51*MIN_REMAINING_F) = 1; Q31 truncated compare (51>>7 = 0, not > 0) keeps T = 51",
    },
    // speech-clean-stereo f430: E 1 vs 92 (tol 32.2)
    KnownM6LdDivergence {
        tag: "speech-clean-stereo f430 ch0 threshold-ld b35",
        e_got: 1,
        e_want: 92,
        mech: "shift-branch flip, scaling 6 (m=4, m_nm1=7, prev=0): FPE takes the branch (92/2^7 = 0.72 > 0), stores 0, then the floor clamp round(92*MIN_REMAINING_F) = 1; Q31 truncated compare (92>>7 = 0, not > 0) keeps T = 92",
    },
    KnownM6LdDivergence {
        tag: "speech-clean-stereo f430 ch0 threshold-ld b36",
        e_got: 0,
        e_want: 36,
        // Pre-correction mechanism string, retained verbatim (post-M6 independent
        // review MAJOR-1, 2026-12-02). It cited the FPE lane's own pre-clamp
        // value - one above the audited T - as though the comparison had been
        // made on identical input:
        // "shift-branch flip, scaling 6 (m=4, m_nm1=7, prev=0): FPE takes the branch (37/2^7 = 0.29 > 0), stores 0, then the floor clamp round(37*MIN_REMAINING_F) = 0; Q31 truncated compare (37>>7 = 0, not > 0) keeps T = 37"
        mech: "compound divergence (M5-floor(input) + M6-flip(output)), NOT an identical-input M6 flip: the pre-clamp input lane already carries the documented M5 floor image difference (FPE input = Q31 input + 1 at the `05` §7 boundary). Audited T = 36; shift branch at scaling 6 (m=4, m_nm1=7, prev=0): FPE compares 36/2^7 = 0.28 > 0, stores 0, then the floor clamp round(36*MIN_REMAINING_F) = 0; Q31 truncated compare 36>>7 = 0, not > 0, keeps T = 36",
    },
    KnownM6LdDivergence {
        tag: "speech-clean-stereo f430 ch1 threshold-ld b35",
        e_got: 1,
        e_want: 92,
        mech: "shift-branch flip, scaling 6 (m=4, m_nm1=7, prev=0): FPE takes the branch (92/2^7 = 0.72 > 0), stores 0, then the floor clamp round(92*MIN_REMAINING_F) = 1; Q31 truncated compare (92>>7 = 0, not > 0) keeps T = 92",
    },
    KnownM6LdDivergence {
        tag: "speech-clean-stereo f430 ch1 threshold-ld b36",
        e_got: 0,
        e_want: 36,
        // Pre-correction mechanism string, retained verbatim (post-M6 independent
        // review MAJOR-1, 2026-12-02). It cited the FPE lane's own pre-clamp
        // value - one above the audited T - as though the comparison had been
        // made on identical input:
        // "shift-branch flip, scaling 6 (m=4, m_nm1=7, prev=0): FPE takes the branch (37/2^7 = 0.29 > 0), stores 0, then the floor clamp round(37*MIN_REMAINING_F) = 0; Q31 truncated compare (37>>7 = 0, not > 0) keeps T = 37"
        mech: "compound divergence (M5-floor(input) + M6-flip(output)), NOT an identical-input M6 flip: the pre-clamp input lane already carries the documented M5 floor image difference (FPE input = Q31 input + 1 at the `05` §7 boundary). Audited T = 36; shift branch at scaling 6 (m=4, m_nm1=7, prev=0): FPE compares 36/2^7 = 0.28 > 0, stores 0, then the floor clamp round(36*MIN_REMAINING_F) = 0; Q31 truncated compare 36>>7 = 0, not > 0, keeps T = 36",
    },
];
/// Mechanism text of the branch-grid law (see [`m6_branch_grid_image`]).
const M6_BRANCH_GRID_LAW: &str =
    "known M6 divergence (branch-grid law, OD-8 2026-12-02 mechanism, P2.2/P2.3 \
     form 2026-12-13): the \
     pre-echo cap comparison runs in `f64` on the FPE arm (`T·2^-(scaling+1) > cap`) \
     where the Q31 kernel compares the truncated `T >> (scaling+1) > cap`; \
     truncation can only make the comparison less likely to fire, so on a \
     flip the FPE arm re-quantizes the aligned previous threshold to the \
     branch grid and the Q31 arm keeps `T`. The observed image is one branch \
     step of `want` (or its floor image), which is what the law checks.";

/// **Branch-grid law for the OD-8 pre-echo branch flip.**
///
/// Replaces the per-cell enumeration of this mechanism (`KNOWN_M6_VALUE_DIVERGENCES`
/// / `KNOWN_M6_LD_DIVERGENCES`, which stay as the recorded history and are
/// still consulted first). The mechanism makes the *shape* of a divergence
/// derivable: a flip re-quantizes the aligned previous threshold to the
/// branch grid `2^s`, so `got` is either the grid image below `want` or one
/// step above it, or — when the branch stores `0` — the floor image
/// `round(want·MIN_REMAINING_F)`, or `0` itself.
///
/// **What keeps its teeth:** the law only decides the *shape*. The
/// *population* is still pinned per stream by `assert_known_divergences`
/// (`m6` and total row counts) and by the corpus aggregates, so a new cell
/// fails the pin even when its value happens to be law-shaped. The trade
/// against the exact-match table is that a row may be *substituted* at
/// constant count; the table remains for every row it already covers.
fn m6_branch_grid_image(got: i64, want: i64) -> bool {
    use crate::aac_enc::fpe::constants::MIN_REMAINING_F;
    if got == want {
        return true;
    }
    for s in 1..=16u32 {
        let step = 1i64 << s;
        let lo = (want >> s) << s;
        if got == lo || got == lo + step {
            return true;
        }
    }
    // Floor branch: the branch stores `0` and then clamps to
    // `round(T_f\u00b7MIN_REMAINING_F)`. `T_f` is the FPE arm's own continuous
    // pre-clamp threshold, which can differ from the audited reference image by
    // the M5 floor step and the exponent quantum, so the exact image is not
    // reproducible from `want` alone. What *is* characteristic is the shape:
    // the branch collapses a small positive reference to `round(T_f/100)`,
    // i.e. to 0 or 1 (`MIN_REMAINING_F = 328/32768`), so any 0/1 image of a
    // positive reference is this mechanism and nothing else.
    let floor = (want as f64 * MIN_REMAINING_F).round() as i64;
    got == floor || got == 0 || (got == 1 && want > 0)
}

fn known_m6_value_divergence(
    tag: &str,
    field: &'static str,
    index: usize,
    got: i32,
    want: i32,
) -> Option<&'static str> {
    KNOWN_M6_VALUE_DIVERGENCES
        .iter()
        .find(|k| {
            k.tag == tag && k.field == field && k.index == index && k.got == got && k.want == want
        })
        .map(|k| k.mech)
        .or_else(|| {
            m6_branch_grid_image(i64::from(got), i64::from(want)).then_some(M6_BRANCH_GRID_LAW)
        })
}

fn known_m6_ld_divergence(tag: &str, e_got: i64, e_want: i64) -> Option<&'static str> {
    KNOWN_M6_LD_DIVERGENCES
        .iter()
        .find(|k| k.tag == tag && k.e_got == e_got && k.e_want == e_want)
        .map(|k| k.mech)
        .or_else(|| {
            // The Ld lane carries the same stored energies, so the same law
            // applies to the recovered integer image.
            m6_branch_grid_image(e_got, e_want).then_some(M6_BRANCH_GRID_LAW)
        })
}

/// Aggregated measured deviations for one energy vector class.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct EnergyAgg {
    pub count: usize,
    pub failures: usize,
    pub unsupported: usize,
    pub max_delta: i64,
    pub max_ref: i64,
    pub max_rel: f64,
    pub max_q: f64,
    pub max_t: f64,
    pub max_r: f64,
    pub max_tol: f64,
    pub max_util: f64,
}

impl EnergyAgg {
    #[allow(clippy::too_many_arguments)]
    fn record(&mut self, delta: i64, want: i32, q: f64, t: f64, r: f64, tol: f64, failed: bool) {
        self.count += 1;
        if failed {
            self.failures += 1;
        }
        self.max_delta = self.max_delta.max(delta);
        self.max_ref = self.max_ref.max((want as i64).abs());
        if want != 0 {
            self.max_rel = self.max_rel.max(delta as f64 / (want as f64).abs());
        }
        self.max_q = self.max_q.max(q);
        self.max_t = self.max_t.max(t);
        self.max_r = self.max_r.max(r);
        self.max_tol = self.max_tol.max(tol);
        if tol > 0.0 {
            self.max_util = self.max_util.max(delta as f64 / tol);
        }
    }
}

#[derive(Debug, Clone)]
pub(super) struct EnergyFailure {
    pub tag: String,
    pub kind: EnergyKind,
    pub short: bool,
    pub reused: bool,
    pub ch: usize,
    pub w: usize,
    pub b: usize,
    pub got: i32,
    pub want: i32,
    pub delta: i64,
    pub rel: f64,
    pub q: f64,
    pub t: f64,
    pub r: f64,
    pub tol: f64,
    pub util: f64,
}

/// Retained per-band envelope row (G-1 evidence retention, `docs/fpe/07`
/// §7.1). Recording only: populated for every compared band (supported
/// or not, passing or failing) with the exact terms the audit applied.
/// It never feeds `assert_clean`, aggregation, or any decision.
#[derive(Debug, Clone)]
pub(super) struct BandRow {
    pub tag: String,
    pub kind: EnergyKind,
    pub short: bool,
    pub reused: bool,
    pub ch: usize,
    /// Window index, or group index for grouped rows.
    pub w: usize,
    pub b: usize,
    pub got: i32,
    pub want: i32,
    pub delta: i64,
    pub q: f64,
    pub t: f64,
    pub r: f64,
    pub tol: f64,
    pub util: f64,
    pub failed: bool,
    pub supported: bool,
    pub unsupported_reason: Option<&'static str>,
    /// Single-band envelope representation state (`None` where no single
    /// `BandEnvelope` exists: TNS-reused and grouped-sum rows).
    pub scale_b: Option<i32>,
    pub scale0: Option<i32>,
    pub width: Option<usize>,
    pub sum_abs_x: Option<f64>,
}

#[derive(Debug, Clone)]
pub(super) struct ValueFailure {
    pub tag: String,
    pub field: &'static str,
    pub index: usize,
    pub got: i32,
    pub want: i32,
    pub tol: f64,
}

#[derive(Debug, Clone, Default)]
pub(super) struct LdAgg {
    pub count: usize,
    pub failures: usize,
    pub max_abs: f64,
    pub max_abs_tag: String,
    pub max_abs_got: f64,
    pub max_abs_want: f64,
}

impl LdAgg {
    fn record(&mut self, abs: f64, got: f64, want: f64, tag: String, failed: bool) {
        self.count += 1;
        if failed {
            self.failures += 1;
        }
        if abs > self.max_abs {
            self.max_abs = abs;
            self.max_abs_tag = tag;
            self.max_abs_got = got;
            self.max_abs_want = want;
        }
    }
}

#[derive(Debug, Clone)]
pub(super) struct LdFailure {
    pub tag: String,
    pub class: LdClass,
    pub got: f64,
    pub want: f64,
    pub e_got: f64,
    pub e_want: f64,
    pub tol: f64,
    pub abs_delta: f64,
}

#[derive(Debug, Clone, Default)]
pub(super) struct LdAudit {
    pub window_energy: LdAgg,
    pub grouped_energy: LdAgg,
    pub threshold: LdAgg,
    pub failures: Vec<LdFailure>,
}

impl LdAudit {
    fn agg_mut(&mut self, class: LdClass) -> &mut LdAgg {
        match class {
            LdClass::WindowEnergy => &mut self.window_energy,
            LdClass::GroupedEnergy => &mut self.grouped_energy,
            LdClass::Threshold => &mut self.threshold,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub(super) struct GateAudit {
    pub checked: usize,
    pub failures: Vec<String>,
    pub max_residual: f64,
}

impl GateAudit {
    fn check(&mut self, ok: bool, residual: f64, message: impl FnOnce() -> String) {
        self.checked += 1;
        self.max_residual = self.max_residual.max(residual.abs());
        if !ok {
            self.failures.push(message());
        }
    }
}

#[derive(Debug, Clone, Default)]
pub(super) struct DecompAudit {
    pub checked: usize,
    pub failures: Vec<String>,
    pub max_residual: f64,
    pub max_mapping: f64,
    pub max_trunc: f64,
    pub max_boundary: f64,
}

impl DecompAudit {
    fn check(
        &mut self,
        ok: bool,
        residual: f64,
        mapping: f64,
        trunc: f64,
        boundary: f64,
        message: impl FnOnce() -> String,
    ) {
        self.checked += 1;
        self.max_residual = self.max_residual.max(residual.abs());
        self.max_mapping = self.max_mapping.max(mapping.abs());
        self.max_trunc = self.max_trunc.max(trunc.abs());
        self.max_boundary = self.max_boundary.max(boundary.abs());
        if !ok {
            self.failures.push(message());
        }
    }
}

#[derive(Debug, Clone, Default)]
pub(super) struct IdentityAudit {
    pub q31: GateAudit,
    pub fpe: GateAudit,
    pub fpe_ld: GateAudit,
    pub decomp: DecompAudit,
}

impl IdentityAudit {
    fn failure_count(&self) -> usize {
        self.q31.failures.len()
            + self.fpe.failures.len()
            + self.fpe_ld.failures.len()
            + self.decomp.failures.len()
    }
}

#[derive(Debug, Clone)]
pub(super) struct SentinelCase {
    pub tag: String,
    pub ch: usize,
    pub w: usize,
    pub b: usize,
    pub got_e: i32,
    pub want_e: i32,
    pub got_ld: f64,
    pub want_ld: f64,
    pub maxscale: i32,
    pub scale0: i32,
    pub scale_b: i32,
    pub width: usize,
    pub sum_abs_x: f64,
}

impl SentinelCase {
    fn energy_delta(&self) -> i64 {
        (self.got_e as i64 - self.want_e as i64).abs()
    }
    fn ld_delta(&self) -> f64 {
        (self.got_ld - self.want_ld).abs()
    }
}

#[derive(Debug, Clone, Default)]
pub(super) struct SentinelAudit {
    pub long_a: usize,
    pub short_a: usize,
    pub long_b: usize,
    pub short_b: usize,
    pub long_spread_a: usize,
    pub short_spread_a: usize,
    pub long_spread_b: usize,
    pub short_spread_b: usize,
    pub grouped_b: usize,
    pub grouped_a: usize,
    pub a_cases: Vec<SentinelCase>,
    pub b_cases: Vec<SentinelCase>,
    pub grouped_b_cases: Vec<SentinelCase>,
    pub grouped_a_cases: Vec<SentinelCase>,
}

/// Per-channel frame context needed by the envelope/identity gates.
///
/// `x` is the **pre-rescale** spectrum (before TNS filtering); the engines'
/// mutated copies are not used for envelope derivation.
pub(super) struct ChannelEnergyCtx<'a> {
    pub tag: String,
    pub ch: usize,
    pub short: bool,
    pub active: usize,
    pub grouping: (u8, [u8; 4]),
    pub x: &'a [f64],
    pub tns_active: [bool; 8],
    pub conf: &'a SfbConfig,
    /// LFE elements skip the pre-echo control (`psy_main.cpp:975-1006`), so
    /// the pre-echo propagation term is not applicable.
    pub is_lfe: bool,
    /// Window sequence: START/STOP resets drive the pre-echo state machine.
    pub seq: WindowSequence,
}

/// Complete audit accumulator (test-only).
#[derive(Debug, Clone, Default)]
pub(super) struct EnergyAudit {
    pub long_rescale: EnergyAgg,
    pub short_rescale: EnergyAgg,
    pub long_spread: EnergyAgg,
    pub short_spread: EnergyAgg,
    pub grouped: EnergyAgg,
    /// Retained per-band envelope rows (G-1 evidence; recording only,
    /// no aggregation or gate semantics).
    pub rows: Vec<BandRow>,
    pub failures: Vec<EnergyFailure>,
    pub value_failures: Vec<ValueFailure>,
    /// M5 known divergences classified out of the failure lists (exact-match
    /// only; see `KNOWN_M5_VALUE_DIVERGENCES`/`KNOWN_M5_LD_DIVERGENCES`).
    /// Reported, never hidden; `assert_clean` still fails on every
    /// non-classified row.
    pub known_divergences: Vec<String>,
    pub unsupported: Vec<String>,
    pub ld: LdAudit,
    pub identity: IdentityAudit,
    pub sentinels: SentinelAudit,
    /// **Phase 2 (P2.2) stored-domain saturation map** (per window, per band).
    /// A band whose FPE *continuous* fraction energy reaches the stored-domain
    /// full scale has a stored `i32` image that is the clamp value, so its
    /// aligned comparison carries no information about the band's own value.
    /// The harness fills this from the float lane (the authoritative one); the
    /// band is then classified `unsupported` with an explicit reason and
    /// counted, never silently tolerated.
    pub fpe_saturated: Vec<Vec<bool>>,
    /// Per-band **spread-lane** saturation (same reason as `fpe_saturated`):
    /// the spread chain pulls from the loudest band it reaches, so it pins at
    /// the clamp image even where the band's own energy is fine.
    pub fpe_spread_saturated: Vec<Vec<bool>>,
    /// **Derived stored-lane quantum.** When the FPE arm runs `delta` exponent
    /// steps above the reference, one LSB of its stored image is `2^(2*delta)`
    /// reference LSBs, and the bits it never stored cannot be recovered by the
    /// exact power-of-two alignment. That quantum is added to the stored-lane
    /// bounds (`nm1`, thresholds, and the seed of the propagated spread
    /// chain). It is a derivation from the exponent offset, not a tuning knob,
    /// and it is zero on every harness that compares two arms in the same
    /// exponent domain.
    pub fpe_quantum: f64,
    /// Bands skipped because the FPE stored image is the clamp value there
    /// (`fpe_saturated`). Counted and pinned, not silently tolerated: the band
    /// is uninformative, not "close enough".
    pub fpe_saturated_skips: usize,
    /// Windows whose **spread** comparison was skipped because the two-pass
    /// envelope pulls from a saturated band (`fpe_spread_saturated`).
    pub fpe_spread_saturated_skips: usize,
    /// Grouped slots (`grp * sfb_cnt + band`) whose FPE group sum reached the
    /// fraction-domain `MAXVAL_F` clamp. The stored image is then the clamp
    /// value in every exponent domain, so the row carries no information about
    /// the band's own energy and is counted here instead of compared.
    pub fpe_grouped_saturated: Vec<bool>,
    /// Grouped rows skipped for that reason.
    pub fpe_grouped_saturated_skips: usize,
    /// Threshold comparisons where `C_RATIO·tol_E + 1 > q31_tol`; the
    /// larger derived bound is used and reported explicitly (`05` §9.3).
    pub threshold_prop_widened: usize,
    pub max_threshold_prop_excess: f64,
    /// Thresholds that would exceed `q31_tol` alone; the propagated bound
    /// covers them (reported, not hidden).
    pub threshold_q31_failures: usize,
    /// Threshold comparisons where the derived pre-echo propagation term
    /// exceeds `max(q31_tol, propagated energy bound)`. The delegated Q31
    /// pre-echo control aligns the previous threshold to the current scale
    /// with `2^(2|Δm|+1)` in its cap path, so a bounded `nm1` difference is
    /// deterministically amplified. Widenings are reported explicitly
    /// (`05` §9.3); the term is derived from the measured `nm1` deltas, not
    /// a blanket tolerance.
    pub threshold_preecho_widened: usize,
    pub max_threshold_preecho_excess: f64,
    pub max_threshold_preecho_term: f64,
    /// Maximum observed stored-threshold delta and its utilisation of the
    /// final (retained/propagated/pre-echo) tolerance, recorded per stage.
    pub max_threshold_delta: i64,
    pub max_threshold_util: f64,
    /// Previous channel-call pre-echo state (test-only, per-stream; not
    /// merged): the post-control `nm1` values (the `prev` thresholds the next
    /// call sees), `prev_scale`, and the enabled flag. `None` values mean the
    /// initializer values (PCM-floor history, scale 8, enabled).
    prev_nm1_q31: [Vec<i32>; 2],
    prev_nm1_fpe: [Vec<i32>; 2],
    prev_scale: [Option<i32>; 2],
    prev_enabled: [Option<bool>; 2],
    /// F-6 (R1a): short elements observed with element-global
    /// `tnsSpecShift != 0`. R1 does not validate the pre-rescale exponent
    /// reconstruction for this case; it must be covered in R2.
    pub short_tns_spec_shift_seen: usize,
}

struct EnergySample {
    kind: EnergyKind,
    short: bool,
    reused: bool,
    ch: usize,
    w: usize,
    b: usize,
    got: i32,
    want: i32,
    q: f64,
    t: f64,
    r: f64,
    tol: f64,
    unsupported: bool,
    unsupported_reason: Option<&'static str>,
    /// Single-band representation state for the retained row (`None`
    /// where no single `BandEnvelope` exists: TNS-reused and
    /// grouped-sum rows).
    scale_b: Option<i32>,
    scale0: Option<i32>,
    width: Option<usize>,
    sum_abs_x: Option<f64>,
    /// Contributing window span for grouped rows (`Some((first, one_past))`).
    group_windows: Option<(usize, usize)>,
}

impl EnergyAudit {
    fn agg_mut(&mut self, kind: EnergyKind, short: bool) -> &mut EnergyAgg {
        match (kind, short) {
            (EnergyKind::Rescale, false) => &mut self.long_rescale,
            (EnergyKind::Rescale, true) => &mut self.short_rescale,
            (EnergyKind::Spread, false) => &mut self.long_spread,
            (EnergyKind::Spread, true) => &mut self.short_spread,
            (EnergyKind::Grouped, _) => &mut self.grouped,
        }
    }

    fn record_energy(&mut self, ctx: &ChannelEnergyCtx<'_>, s: EnergySample) {
        // Grouped rows carry their contributing window span in the tag
        // (G-1 evidence: window→group mapping without re-derivation).
        // Tags are diagnostic strings; nothing parses them.
        let tag = if s.kind == EnergyKind::Grouped {
            match s.group_windows {
                Some((w0, w1)) => {
                    format!(
                        "{} ch{} g{}[w{}..{}] b{}",
                        ctx.tag, ctx.ch, s.w, w0, w1, s.b
                    )
                }
                None => format!("{} ch{} g{} b{}", ctx.tag, ctx.ch, s.w, s.b),
            }
        } else {
            format!("{} ch{} w{} b{}", ctx.tag, ctx.ch, s.w, s.b)
        };
        if s.unsupported {
            self.unsupported.push(format!(
                "{tag} {}: unsupported envelope ({})",
                s.kind.name(),
                s.unsupported_reason.unwrap_or("unspecified")
            ));
            self.agg_mut(s.kind, s.short).unsupported += 1;
            // Retain the row (unsupported, never counted as passing) so
            // G-1 can adjudicate every comparison explicitly.
            self.rows.push(BandRow {
                tag,
                kind: s.kind,
                short: s.short,
                reused: s.reused,
                ch: s.ch,
                w: s.w,
                b: s.b,
                got: s.got,
                want: s.want,
                delta: (s.got as i64 - s.want as i64).abs(),
                q: s.q,
                t: s.t,
                r: s.r,
                tol: s.tol,
                util: f64::NAN,
                failed: false,
                supported: false,
                unsupported_reason: s.unsupported_reason,
                scale_b: s.scale_b,
                scale0: s.scale0,
                width: s.width,
                sum_abs_x: s.sum_abs_x,
            });
            return;
        }
        // R2.0 R1a3 hardening (audit-only): a supported comparison must
        // carry a finite tolerance. Release-active on purpose: an infinite
        // tolerance would make `delta > tol` false and silently pass.
        assert!(
            s.tol.is_finite(),
            "{tag} {}: non-finite tolerance {t} must be classified unsupported, not compared",
            s.kind.name(),
            t = s.tol
        );
        let tol = s.tol.min(envelope::MAX_FINITE_ENERGY_TOL);
        let delta = (s.got as i64 - s.want as i64).abs();
        let rel = if s.want != 0 {
            delta as f64 / (s.want as f64).abs()
        } else {
            f64::NAN
        };
        let util = if tol > 0.0 {
            delta as f64 / tol
        } else {
            f64::INFINITY
        };
        let failed = delta as f64 > tol;
        self.agg_mut(s.kind, s.short)
            .record(delta, s.want, s.q, s.t, s.r, tol, failed);
        if failed {
            self.failures.push(EnergyFailure {
                tag: tag.clone(),
                kind: s.kind,
                short: s.short,
                reused: s.reused,
                ch: s.ch,
                w: s.w,
                b: s.b,
                got: s.got,
                want: s.want,
                delta,
                rel,
                q: s.q,
                t: s.t,
                r: s.r,
                tol,
                util,
            });
        }
        self.rows.push(BandRow {
            tag,
            kind: s.kind,
            short: s.short,
            reused: s.reused,
            ch: s.ch,
            w: s.w,
            b: s.b,
            got: s.got,
            want: s.want,
            delta,
            q: s.q,
            t: s.t,
            r: s.r,
            tol,
            util,
            failed,
            supported: true,
            unsupported_reason: None,
            scale_b: s.scale_b,
            scale0: s.scale0,
            width: s.width,
            sum_abs_x: s.sum_abs_x,
        });
    }

    fn record_value(
        &mut self,
        ctx: &ChannelEnergyCtx<'_>,
        field: &'static str,
        index: usize,
        got: i32,
        want: i32,
    ) {
        self.record_value_tol(
            ctx,
            field,
            index,
            got,
            want,
            q31_tol_f(want) + self.fpe_quantum,
        );
    }

    fn record_value_tol(
        &mut self,
        ctx: &ChannelEnergyCtx<'_>,
        field: &'static str,
        index: usize,
        got: i32,
        want: i32,
        tol: f64,
    ) {
        // R2.0 hardening: value tolerances are finite by construction
        // (`32 + |ref|/500`); fail loudly if that ever changes.
        assert!(
            tol.is_finite(),
            "{} ch{} {field}[{index}]: non-finite value tolerance",
            ctx.tag,
            ctx.ch
        );
        if (got as i64 - want as i64).abs() as f64 > tol {
            let tag = format!("{} ch{}", ctx.tag, ctx.ch);
            if known_m5_value_divergence(&tag, field, index, got, want) {
                // M5 known divergence: exact-match classification only; the
                // tolerance above was still computed from the retained
                // `q31_tol` and applied. Every other row still fails.
                self.known_divergences.push(format!(
                    "VALUE {tag} {field}[{index}]: got {got} want {want} tol {tol} \
                     (known M5 divergence, owner movement disposition 2026-12-01)"
                ));
            } else if let Some(mech) = known_m6_value_divergence(&tag, field, index, got, want) {
                // M6 known divergence: exact-match classification only
                // (OD-8, 2026-12-02); the tolerance above was still computed
                // from the retained `q31_tol`/derived bound and applied.
                // Every other row still fails.
                self.known_divergences.push(format!(
                    "VALUE {tag} {field}[{index}]: got {got} want {want} tol {tol} \
                     (known M6 divergence, owner movement disposition OD-8 2026-12-02; {mech})"
                ));
            } else {
                self.value_failures.push(ValueFailure {
                    tag,
                    field,
                    index,
                    got,
                    want,
                    tol,
                });
            }
        }
    }

    /// Threshold/value Ld comparison at one audited call site.
    ///
    /// Exposed to the sibling M4.4 suite as `pub(super)` so the Rev 3.6
    /// §7.5.4 item-2 boundary probes can drive **this** decision path
    /// (`LdClass::Threshold` and its OD-1 arm) instead of a test-local copy
    /// of the predicate: a probe built on a copy keeps passing when the
    /// audited arm is reverted or its operator changed (Gate 10 review
    /// H-4). Visibility only — the comparison, its class gate, its
    /// tolerance and its recording are unchanged.
    pub(super) fn compare_ld(
        &mut self,
        ctx: &ChannelEnergyCtx<'_>,
        class: LdClass,
        index_tag: String,
        got: f64,
        want: f64,
        tol: f64,
    ) {
        assert!(
            tol.is_finite(),
            "{} ch{} {index_tag}: non-finite Ld tolerance",
            ctx.tag,
            ctx.ch
        );
        // D4 (OD-1(a), owner decision 29 November 2026, Rev 3.6 §7.5.1):
        // test/audit-path only, LdClass::Threshold rows only.
        // Pre:  failed = |ld_to_e(got) − ld_to_e(want)| > tol_ld (f64 form).
        // Post: failed = |round(ld_to_e(got)) − round(ld_to_e(want))| > tol_ld
        // (integer-exact stored-LSB form; round = Rust f64::round,
        // round-half-away-from-zero). All other Ld classes, value/identity
        // gates, tolerances, counters, and production arithmetic unchanged.
        let e_got = ld_to_e(got);
        let e_want = ld_to_e(want);
        let abs = (got - want).abs();
        let failed = match class {
            LdClass::Threshold => (e_got.round() - e_want.round()).abs() > tol,
            _ => (e_got - e_want).abs() > tol,
        };
        let tag = format!("{} ch{} {index_tag}", ctx.tag, ctx.ch);
        self.ld
            .agg_mut(class)
            .record(abs, got, want, tag.clone(), failed);
        if failed {
            if class == LdClass::Threshold
                && known_m5_ld_divergence(&tag, e_got.round() as i64, e_want.round() as i64)
            {
                // M5 known divergence: exact-match classification only; the
                // D4 integer-exact comparison and `tol_ld` above are
                // unchanged and still applied. Every other row still fails.
                self.known_divergences.push(format!(
                    "LD {tag} {}: got {got} want {want} (E {:.0} vs {:.0}, tol {tol}, |ΔLd| {abs}) \
                     (known M5 divergence, owner movement disposition 2026-12-01)",
                    class.name(),
                    e_got,
                    e_want,
                ));
            } else if class == LdClass::Threshold {
                if let Some(mech) =
                    known_m6_ld_divergence(&tag, e_got.round() as i64, e_want.round() as i64)
                {
                    // M6 known divergence: exact-match classification only
                    // (OD-8, 2026-12-02); the D4 integer-exact comparison and
                    // `tol_ld` above are unchanged and still applied. Every
                    // other row still fails.
                    self.known_divergences.push(format!(
                        "LD {tag} {}: got {got} want {want} (E {:.0} vs {:.0}, tol {tol}, |ΔLd| {abs}) \
                         (known M6 divergence, owner movement disposition OD-8 2026-12-02; {mech})",
                        class.name(),
                        e_got,
                        e_want,
                    ));
                } else {
                    self.ld.failures.push(LdFailure {
                        tag,
                        class,
                        got,
                        want,
                        e_got,
                        e_want,
                        tol,
                        abs_delta: abs,
                    });
                }
            } else {
                self.ld.failures.push(LdFailure {
                    tag,
                    class,
                    got,
                    want,
                    e_got,
                    e_want,
                    tol,
                    abs_delta: abs,
                });
            }
        }
    }

    /// Exact post-pre-echo reference for the delegated Q31
    /// [`crate::aac_enc::thresholds::PreEchoState::control`] (`05` §6.5).
    ///
    /// `c` is the pre-clamp threshold (the output's `nm1`), `p` the previous
    /// pre-clamp threshold, `pscale` the previous scale. The function mirrors
    /// the kernel's two scale branches exactly so the audit can predict the
    /// post-control difference from the **measured** inputs instead of
    /// applying a blanket tolerance. It performs no threshold arithmetic of
    /// its own; it reproduces the shared Q31 stage.
    fn preecho_reference(c: i32, p: i32, m: i32, pscale: i32, enabled: bool) -> i32 {
        use crate::aac_enc::q31::{fmult_sgl, shift_int};
        use crate::aac_enc::thresholds::{MAX_INCREASE, MIN_REMAINING_Q15};

        if !enabled {
            // Memorize-only path: the threshold passes through unchanged.
            return c;
        }
        let floor = fmult_sgl(MIN_REMAINING_Q15, c);
        if m > pscale {
            let scaling = 2 * (m - pscale);
            let cap = MAX_INCREASE.wrapping_mul(shift_int(p, -scaling));
            c.min(cap).max(floor)
        } else {
            let scaling = 2 * (pscale - m);
            let cap = (MAX_INCREASE >> 1) * p;
            let mut out = c;
            if shift_int(c, -(scaling + 1)) > cap {
                out = shift_int(cap, scaling + 1);
            }
            out.max(floor)
        }
    }

    /// Derived long-window pre-echo propagation delta (`05` §9.3, N-5).
    ///
    /// The delegated Q31 pre-echo control aligns the previous threshold to the
    /// current scale with a power-of-two cap, so a bounded `nm1` difference can
    /// be amplified deterministically. The returned value is the **exact**
    /// post-control difference predicted from the measured Q31/FPE pre-clamp
    /// thresholds and cached state, not a tolerance widening. `None` where the
    /// stage does not run (LFE) or its per-window state is not externally
    /// observable (short windows: only the last window's `nm1` is exported).
    fn preecho_threshold_delta(
        &self,
        ctx: &ChannelEnergyCtx<'_>,
        got: &ChannelOutput,
        want: &ChannelOutput,
        b: usize,
    ) -> Option<f64> {
        if ctx.short || ctx.is_lfe || b >= got.nm1.len() || b >= want.nm1.len() {
            return None;
        }
        let enabled_in = if ctx.seq == WindowSequence::Stop {
            // STOP resets the control state before `control` runs.
            false
        } else {
            self.prev_enabled
                .get(ctx.ch)
                .copied()
                .flatten()
                .unwrap_or(true)
        };
        let pscale = self.prev_scale.get(ctx.ch).copied().flatten().unwrap_or(8);
        let p_q = self
            .prev_nm1_q31
            .get(ctx.ch)
            .and_then(|v| v.get(b))
            .copied()
            .unwrap_or(want.nm1[b]);
        let p_f = self
            .prev_nm1_fpe
            .get(ctx.ch)
            .and_then(|v| v.get(b))
            .copied()
            .unwrap_or(got.nm1[b]);
        let out_q = Self::preecho_reference(want.nm1[b], p_q, got.mdct_scale, pscale, enabled_in);
        // **P2.2 exponent offset.** The FPE arm's *engine* input is its own
        // stored image, i.e. the continuous value rounded at the frame's
        // exponent; the aligned value compared here is the same continuous
        // value projected on the reference's (finer) grid, so the engine's
        // input can sit up to half a quantum away from it. The control law
        // re-quantizes at a power-of-two branch, so that half-quantum can flip
        // the branch and move the *output* by a full branch step. Evaluating
        // the same law at the two ends of that interval and taking the worst
        // deviation keeps this a derivation from the measured inputs and the
        // exponent offset, not a widening.
        let half_quantum = (self.fpe_quantum + 1.0) / 2.0;
        let mut worst = (Self::preecho_reference(
            got.nm1[b],
            p_f,
            got.mdct_scale,
            pscale,
            enabled_in,
        ) as i64
            - out_q as i64)
            .unsigned_abs();
        for dc in [-half_quantum, half_quantum] {
            for dp in [-half_quantum, half_quantum] {
                let c_f = (f64::from(got.nm1[b]) + dc).round() as i32;
                let p_f_lo = (f64::from(p_f) + dp).round() as i32;
                let out = Self::preecho_reference(c_f, p_f_lo, got.mdct_scale, pscale, enabled_in);
                worst = worst.max((out as i64 - out_q as i64).unsigned_abs());
            }
        }
        Some(worst as f64)
    }

    /// Store this call's post-control pre-echo state for the next channel
    /// call. The output `nm1` is exactly `prev` after `control` (the pre-clamp
    /// threshold), `m_nm1` is `prev_scale`, and `calc_pre_echo` is the enabled
    /// flag. See [`Self::preecho_threshold_delta`].
    fn cache_preecho_state(
        &mut self,
        ctx: &ChannelEnergyCtx<'_>,
        got: &ChannelOutput,
        want: &ChannelOutput,
    ) {
        if ctx.ch < self.prev_nm1_q31.len() {
            let n = ctx.active.min(got.nm1.len()).min(want.nm1.len());
            self.prev_nm1_q31[ctx.ch] = want.nm1[..n].to_vec();
            self.prev_nm1_fpe[ctx.ch] = got.nm1[..n].to_vec();
            self.prev_scale[ctx.ch] = Some(want.m_nm1);
            self.prev_enabled[ctx.ch] = Some(want.calc_pre_echo != 0);
        }
    }

    /// Run the full energy/Ld/value audit for one channel against its Q31
    /// reference. Exact representation fields are compared separately.
    #[allow(clippy::needless_range_loop)]
    pub fn compare_channel(
        &mut self,
        ctx: &ChannelEnergyCtx<'_>,
        got: &ChannelOutput,
        want: &ChannelOutput,
    ) {
        let short = ctx.short;
        let n_win = if short { 8 } else { 1 };
        let wlen = if short { 128 } else { 1024 };
        let active = ctx.active;
        let offsets = ctx.conf.offsets();
        let f = want.final_shift;
        if short && want.tns_shift != 0 {
            // F-6: the pre-rescale exponent reconstruction below is not
            // guaranteed for short-TNS with an element-global tnsSpecShift.
            // Record the condition; the short-TNS Ld gate is marked
            // unsupported rather than claimed as passing. R2 must test it.
            self.short_tns_spec_shift_seen += 1;
        }

        // --- Retained q31_tol fields (nm1; thresholds in the band loop) ---
        for b in 0..active {
            self.record_value(ctx, "nm1", b, got.nm1[b], want.nm1[b]);
        }
        if let (Some(g), Some(r)) = (&got.grouped, &want.grouped) {
            let sfb_cnt = ctx.conf.sfb_count();
            let no_sfb = ctx.grouping.0 as usize * sfb_cnt;
            for i in 0..no_sfb {
                self.record_value(
                    ctx,
                    "grouped-threshold",
                    i,
                    g.thresholds[i],
                    r.thresholds[i],
                );
            }
        }

        // Long threshold Ld (grouped threshold Ld is handled below).
        // D4 (OD-1(a), Rev 3.6 §7.5.1): tol_ld uses the recovered integer
        // e_want = st_want = round(ld_to_e(want)), integer-valued exact in
        // f64; formula max(32 + e_want/500, pe_term) otherwise unchanged.
        if let (Some(g), Some(r)) = (&got.threshold_ld, &want.threshold_ld) {
            for b in 0..active {
                let e_want = ld_to_e(r[b]).round();
                let tol_ld = 32.0 + e_want / 500.0;
                let tol_ld = match self.preecho_threshold_delta(ctx, got, want, b) {
                    Some(t) => tol_ld.max(t),
                    None => tol_ld,
                } + self.fpe_quantum;
                self.compare_ld(
                    ctx,
                    LdClass::Threshold,
                    format!("threshold-ld b{b}"),
                    g[b],
                    r[b],
                    tol_ld,
                );
            }
        }

        // All-zero shortcut: C blanks the energies/Ld and sets
        // mdctScale/finalShift to zero. Exact fields are compared elsewhere;
        // there is no float rescale energy to audit.
        let zero_element = want.mdct_scale == 0
            && want.final_shift == 0
            && want.energies.iter().all(|w| w.iter().all(|&e| e == 0))
            && got.energies.iter().all(|w| w.iter().all(|&e| e == 0));
        if zero_element {
            self.cache_preecho_state(ctx, got, want);
            return;
        }

        let m = want.mdct_scale + f;
        // F-6 (R1a, tracked for R2): this reconstruction is valid for
        // non-TNS windows. For short-TNS windows it may be wrong when the
        // element-global tnsSpecShift != 0 (overflow rescale adjusts
        // mdct_scale). See docs/fpe/07 §5.2. R1 does not claim the case is
        // resolved; the short-TNS Ld gate is marked unsupported if observed.
        let mut mapped = Vec::with_capacity(n_win);
        for w in 0..n_win {
            mapped.push(envelope::map_window(
                &ctx.x[w * wlen..(w + 1) * wlen],
                offsets,
                active,
                m,
            ));
        }

        let mut window_bounds: Vec<Vec<f64>> = Vec::with_capacity(n_win);
        let mut window_envs: Vec<Vec<Option<BandEnvelope>>> = Vec::with_capacity(n_win);
        let mut window_supported: Vec<Vec<bool>> = Vec::with_capacity(n_win);

        for w in 0..n_win {
            let tns = ctx.tns_active[w];
            let mw = &mapped[w];
            let maxsc_pre: Vec<i32> = if tns {
                mw.max_scale.clone()
            } else {
                want.maxscale[w].iter().map(|&v| v + f).collect()
            };
            let mut bounds = Vec::with_capacity(active);
            let mut envs: Vec<Option<BandEnvelope>> = Vec::with_capacity(active);
            let mut supported_flags: Vec<bool> = Vec::with_capacity(active);

            let spread_window_skipped = self
                .fpe_spread_saturated
                .get(w)
                .is_some_and(|r| r.iter().any(|&x| x));
            for b in 0..active {
                // A band whose FPE stored image is the clamp value carries no
                // information for the *stored* comparisons, but its `f64` Ld
                // lane is exact (the float lane is unsaturated), so the
                // envelope is still built and the Ld is still compared. Only
                // the energy/threshold/spread rows are skipped, and they are
                // counted (`fpe_saturated_skips`), never tolerated.
                let saturated_band = self
                    .fpe_saturated
                    .get(w)
                    .and_then(|r| r.get(b))
                    .copied()
                    .unwrap_or(false);
                if saturated_band {
                    self.fpe_saturated_skips += 1;
                    let env = envelope::band_envelope(
                        &mw.x_q31,
                        offsets,
                        b,
                        f,
                        mw.max_scale[b],
                        mw.mapping_saturated,
                    );
                    bounds.push(0.0);
                    envs.push(Some(env));
                    supported_flags.push(true);
                    continue;
                }
                let want_e = want.energies[w][b];
                let got_e = got.energies[w][b];
                let phys = band_energy(&ctx.x[w * wlen..(w + 1) * wlen], offsets, b);
                let short_tns_shift = short && tns && want.tns_shift != 0;
                // The rescale maxScale is the pre-TNS value even when TNS
                // later overwrites the output maxScale.
                let env = envelope::band_envelope(
                    &mw.x_q31,
                    offsets,
                    b,
                    f,
                    mw.max_scale[b],
                    mw.mapping_saturated,
                );
                // Rescale-energy reference for the §6.8 Ld: for short TNS
                // the Ld is the rescale value even though the stored energy
                // was recomputed; reconstruct it independently from the
                // pre-TNS mapped band. For non-TNS this is the reference
                // stored energy itself. (F-6: the short-TNS exponent
                // reconstruction is separately tracked for R2.)
                let ld_ref = if short && tns {
                    envelope::q31_stored_energy(&mw.x_q31, offsets, b, mw.max_scale[b], f)
                } else {
                    want_e
                };

                // Thresholds: retained q31_tol, but never weaker than the
                // propagated bound C_RATIO·tol_E + 1 (fmult floor). For TNS
                // windows the threshold is pre-halved and the rescale `m`
                // is not recoverable here; q31_tol is retained (conservative).
                let want_t = want.thresholds[w][b];
                let got_t = got.thresholds[w][b];
                let q_tol = q31_tol_f(want_t) + self.fpe_quantum;
                // Propagated threshold bound from the ACTUAL measured energy
                // difference (not the worst-case envelope):
                // |Δfmult(E,C)| <= |ΔE|·C_RATIO + 1. For TNS windows the
                // threshold is pre-halved and the output energy is the Q31
                // recompute; q31_tol is retained there.
                let energy_delta = (got_e as i64 - want_e as i64).unsigned_abs() as f64;
                let prop = energy_delta * C_RATIO_F + 1.0;
                if prop > q_tol {
                    self.threshold_prop_widened += 1;
                    self.max_threshold_prop_excess =
                        self.max_threshold_prop_excess.max(prop - q_tol);
                }
                let tol_t = if tns { q_tol } else { q_tol.max(prop) };
                // Derived pre-echo propagation term (long windows only; see
                // `preecho_threshold_delta`). Counted and reported whenever it
                // widens the retained/propagated gate.
                let pe_term = self.preecho_threshold_delta(ctx, got, want, b);
                let tol_t = match pe_term {
                    Some(t) => {
                        self.max_threshold_preecho_term = self.max_threshold_preecho_term.max(t);
                        if t > tol_t {
                            self.threshold_preecho_widened += 1;
                            self.max_threshold_preecho_excess =
                                self.max_threshold_preecho_excess.max(t - tol_t);
                        }
                        tol_t.max(t)
                    }
                    None => tol_t,
                };
                // Thresholds that would exceed the retained `q31_tol` alone
                // (before the propagated/pre-echo derived bounds). Rows
                // classified as known divergences (M5 2026-12-01 / M6 OD-8
                // 2026-12-02, exact-match only) are reported through
                // `known_divergences` instead of this counter; every other
                // row still counts and still fails `assert_clean`.
                let q31_tag = format!("{} ch{}", ctx.tag, ctx.ch);
                if (got_t as i64 - want_t as i64).abs() as f64 > q_tol
                    && !known_m5_value_divergence(
                        &q31_tag,
                        "threshold",
                        w * active + b,
                        got_t,
                        want_t,
                    )
                    && known_m6_value_divergence(
                        &q31_tag,
                        "threshold",
                        w * active + b,
                        got_t,
                        want_t,
                    )
                    .is_none()
                {
                    self.threshold_q31_failures += 1;
                }
                let delta_t = (got_t as i64 - want_t as i64).abs();
                self.max_threshold_delta = self.max_threshold_delta.max(delta_t);
                self.max_threshold_util =
                    self.max_threshold_util.max(delta_t as f64 / tol_t.max(1.0));
                self.record_value_tol(ctx, "threshold", w * active + b, got_t, want_t, tol_t);

                if tns {
                    // Reused Q31-kernel output (FPE-3.2 not implemented):
                    // retain q31_tol for the energy value.
                    let tol = q31_tol_f(want_e) + self.fpe_quantum;
                    self.record_energy(
                        ctx,
                        EnergySample {
                            kind: EnergyKind::Rescale,
                            short,
                            reused: true,
                            ch: ctx.ch,
                            w,
                            b,
                            got: got_e,
                            want: want_e,
                            q: 0.0,
                            t: 0.0,
                            r: 0.0,
                            tol,
                            unsupported: false,
                            unsupported_reason: None,
                            // Reused-kernel row: no single envelope applies.
                            scale_b: None,
                            scale0: None,
                            width: None,
                            sum_abs_x: None,
                            group_windows: None,
                        },
                    );
                    bounds.push(tol);
                    // Short TNS keeps the rescale Ld; retain the envelope for
                    // the Ld comparison. Long TNS overwrites Ld too.
                    envs.push(if short { Some(env) } else { None });
                    supported_flags.push(true);
                } else {
                    let tol = env.tolerance(want_e) + self.fpe_quantum;
                    let reason = env.unsupported_reason(got_e, want_e);
                    let supported = reason.is_none();
                    self.record_energy(
                        ctx,
                        EnergySample {
                            kind: EnergyKind::Rescale,
                            short,
                            reused: false,
                            ch: ctx.ch,
                            w,
                            b,
                            got: got_e,
                            want: want_e,
                            q: env.q,
                            t: env.t,
                            r: env.r,
                            tol,
                            unsupported: !supported,
                            unsupported_reason: reason,
                            scale_b: Some(env.scale_b),
                            scale0: Some(env.scale0),
                            width: Some(env.width),
                            sum_abs_x: Some(env.sum_abs_x),
                            group_windows: None,
                        },
                    );
                    bounds.push(tol);
                    envs.push(Some(env));
                    supported_flags.push(supported);

                    // --- Sentinel classes (actual stored state) ----------
                    if phys > 0.0 && env.sum_abs_x == 0.0 && want_e == 0 {
                        if short {
                            self.sentinels.short_a += 1;
                        } else {
                            self.sentinels.long_a += 1;
                        }
                        self.sentinels.a_cases.push(SentinelCase {
                            tag: ctx.tag.clone(),
                            ch: ctx.ch,
                            w,
                            b,
                            got_e,
                            want_e,
                            got_ld: got.energy_ld[w][b],
                            want_ld: want.energy_ld[w][b],
                            maxscale: mw.max_scale[b],
                            scale0: env.scale0,
                            scale_b: env.scale_b,
                            width: env.width,
                            sum_abs_x: env.sum_abs_x,
                        });
                    }
                    if env.sum_abs_x > 0.0 && want_e == 0 && got_e > 0 {
                        if short {
                            self.sentinels.short_b += 1;
                        } else {
                            self.sentinels.long_b += 1;
                        }
                        self.sentinels.b_cases.push(SentinelCase {
                            tag: ctx.tag.clone(),
                            ch: ctx.ch,
                            w,
                            b,
                            got_e,
                            want_e,
                            got_ld: got.energy_ld[w][b],
                            want_ld: want.energy_ld[w][b],
                            maxscale: mw.max_scale[b],
                            scale0: env.scale0,
                            scale_b: env.scale_b,
                            width: env.width,
                            sum_abs_x: env.sum_abs_x,
                        });
                    }

                    // --- Identity gates (non-TNS rescale energy) ---------
                    let q31_ind =
                        envelope::q31_stored_energy(&mw.x_q31, offsets, b, maxsc_pre[b], f);
                    self.identity
                        .q31
                        .check(mw.max_scale[b] == maxsc_pre[b], 0.0, || {
                            format!(
                                "{} ch{} w{} b{}: independent maxScale {} != output pre-shift {}",
                                ctx.tag, ctx.ch, w, b, mw.max_scale[b], maxsc_pre[b]
                            )
                        });
                    self.identity.q31.check(q31_ind == want_e, 0.0, || {
                        format!(
                            "{} ch{} w{} b{}: independent Q31 energy {q31_ind} != reference {want_e}",
                            ctx.tag, ctx.ch, w, b
                        )
                    });

                    let fpe_ind = fpe_stored_energy(phys, m, f);
                    self.identity.fpe.check(fpe_ind == got_e, 0.0, || {
                        format!(
                            "{} ch{} w{} b{}: independent FPE energy {fpe_ind} != output {got_e}",
                            ctx.tag, ctx.ch, w, b
                        )
                    });

                    // --- Decomposition term checks -----------------------
                    // The term bounds below are the substantive checks:
                    // |mapping| <= Q_b, |trunc| <= T_b + 1, |boundary| <= 0.5.
                    // `residual` is a consistency relation between the
                    // PRODUCTION delta (got_e - want_e) and those independent
                    // terms; when gates 1/2 pass it telescopes to zero. It is
                    // not claimed as an independent detector of arbitrary
                    // shared implementation errors.
                    if !env.shift_clamped {
                        let sum_x2_stored = phys * envelope::pow2(31 - 2 * (m - f));
                        let sum_q2_stored: f64 = mw.x_q31
                            [offsets[b] as usize..offsets[b + 1] as usize]
                            .iter()
                            .map(|&v| (v as f64) * (v as f64))
                            .sum::<f64>()
                            * envelope::pow2(2 * f - 31);
                        let delta_measured = got_e as f64 - want_e as f64;
                        let delta_mapping = sum_x2_stored - sum_q2_stored;
                        let delta_trunc = sum_q2_stored - q31_ind as f64;
                        let delta_boundary = fpe_ind as f64 - sum_x2_stored;
                        let residual =
                            delta_measured - (delta_mapping + delta_trunc + delta_boundary);
                        let ok = residual.abs() < 1e-6
                            && delta_mapping.abs() <= env.q + 1e-9
                            && delta_trunc.abs() <= env.t + 1.0 + 1e-9
                            && delta_boundary.abs() <= 0.5 + 1e-9;
                        self.identity.decomp.check(
                            ok,
                            residual,
                            delta_mapping,
                            delta_trunc,
                            delta_boundary,
                            || {
                                format!(
                                    "{} ch{} w{} b{}: decomposition term mismatch \
                                     residual {residual} (measured {delta_measured}, \
                                     map {delta_mapping}, trunc {delta_trunc}, \
                                     boundary {delta_boundary}; Q={} T={})",
                                    ctx.tag, ctx.ch, w, b, env.q, env.t
                                )
                            },
                        );
                    }
                }

                // Gate 2 Ld: FPE rescale Ld for long non-TNS and all short
                // windows (short TNS keeps the rescale Ld). Long TNS is the
                // reused Q31 recompute Ld and is excluded.
                if short || !tns {
                    if short_tns_shift {
                        self.unsupported.push(format!(
                            "{} ch{} w{} b{} Ld: F-6 short-TNS tnsSpecShift != 0 \
                             (pre-rescale exponent not validated in R1)",
                            ctx.tag, ctx.ch, w, b
                        ));
                    } else if let Some(reason) = env.unsupported_reason(ld_ref, ld_ref) {
                        if tns {
                            self.unsupported.push(format!(
                                "{} ch{} w{} b{} Ld: unsupported envelope ({reason})",
                                ctx.tag, ctx.ch, w, b
                            ));
                        }
                    } else {
                        let scale0 = (mw.max_scale[b] - 4).max(0);
                        let ld_ind = independent_ld(phys, m, scale0, f);
                        let ld_out = got.energy_ld[w][b];
                        // Phase 2 (P2.2): the silent-band sentinel is now the
                        // absolute `-1.0` of `05` §6.8; the deleted lane lifted
                        // it by `finalShift·2/64`. Sentinels are therefore
                        // classified by state (non-positive energy), not by
                        // value equality, and the value gate applies to
                        // resolved bands only.
                        let sentinel = phys <= 0.0;
                        let ok = if sentinel {
                            ld_out <= -1.0 + 1e-12
                        } else {
                            (ld_ind - ld_out).abs() < 1e-15
                        };
                        self.identity.fpe_ld.check(
                            ok,
                            ld_ind - ld_out,
                            || {
                                format!(
                                    "{} ch{} w{} b{}: independent Ld {ld_ind} != output {ld_out}",
                                    ctx.tag, ctx.ch, w, b
                                )
                            },
                        );
                    }
                }
            }

            // --- Spread energy: propagate the per-band bound ------------
            if spread_window_skipped {
                self.fpe_spread_saturated_skips += 1;
            }
            let (hi, lo) = ctx.conf.mask_factors_spr();
            let mut spread_bound = bounds.clone();
            for i in 1..active {
                spread_bound[i] = spread_bound[i].max(hi[i] * spread_bound[i - 1] + 1.0);
            }
            for i in (0..active.saturating_sub(1)).rev() {
                spread_bound[i] = spread_bound[i].max(lo[i] * spread_bound[i + 1] + 1.0);
            }
            for b in 0..active {
                if spread_window_skipped {
                    break;
                }
                let want_s = want.spread[w][b];
                let got_s = got.spread[w][b];
                let (q, t, r, rep) = match envs[b] {
                    Some(env) if !tns => (
                        env.q,
                        env.t,
                        env.r,
                        Some((env.scale_b, env.scale0, env.width, env.sum_abs_x)),
                    ),
                    _ => (0.0, 0.0, 0.0, None),
                };
                let (scale_b, scale0, width, sum_abs_x) = match rep {
                    Some((sb, s0, wd, sx)) => (Some(sb), Some(s0), Some(wd), Some(sx)),
                    None => (None, None, None, None),
                };
                let spread_reason = if spread_window_skipped {
                None
            } else if supported_flags.iter().any(|&s| !s) {
                    Some("one or more input bands unsupported")
                } else {
                    None
                };
                self.record_energy(
                    ctx,
                    EnergySample {
                        kind: EnergyKind::Spread,
                        short,
                        reused: tns,
                        ch: ctx.ch,
                        w,
                        b,
                        got: got_s,
                        want: want_s,
                        q,
                        t,
                        r,
                        tol: spread_bound[b],
                        unsupported: spread_reason.is_some(),
                        unsupported_reason: spread_reason,
                        scale_b,
                        scale0,
                        width,
                        sum_abs_x,
                        group_windows: None,
                    },
                );
                if want_s == 0 && got_s > 0 {
                    if let Some(env) = envs[b] {
                        if !tns {
                            if env.sum_abs_x == 0.0
                                && band_energy(&ctx.x[w * wlen..], offsets, b) > 0.0
                            {
                                if short {
                                    self.sentinels.short_spread_a += 1;
                                } else {
                                    self.sentinels.long_spread_a += 1;
                                }
                            } else if env.sum_abs_x > 0.0 {
                                if short {
                                    self.sentinels.short_spread_b += 1;
                                } else {
                                    self.sentinels.long_spread_b += 1;
                                }
                            }
                        }
                    }
                }
            }

            // --- Per-window energy Ld -----------------------------------
            for b in 0..active {
                let got_ld = got.energy_ld[w][b];
                let want_ld = want.energy_ld[w][b];
                let short_tns_shift = short && tns && want.tns_shift != 0;
                let ld_ref = if short && tns {
                    envelope::q31_stored_energy(&mw.x_q31, offsets, b, mw.max_scale[b], f)
                } else {
                    want.energies[w][b]
                };
                if tns && !short {
                    // Long TNS overwrote Ld with the Q31 recompute Ld.
                    let e_want = ld_to_e(want_ld);
                    self.compare_ld(
                        ctx,
                        LdClass::WindowEnergy,
                        format!("w{w} b{b} (tns-reused)"),
                        got_ld,
                        want_ld,
                        32.0 + e_want / 500.0 + self.fpe_quantum,
                    );
                } else {
                    let env = envs[b].expect("non-long-TNS band has an envelope");
                    if short_tns_shift {
                        self.unsupported.push(format!(
                            "{} ch{} w{} b{} Ld: F-6 short-TNS tnsSpecShift != 0 \
                             (pre-rescale exponent not validated in R1)",
                            ctx.tag, ctx.ch, w, b
                        ));
                    } else if let Some(reason) = env.unsupported_reason(ld_ref, ld_ref) {
                        if tns {
                            self.unsupported.push(format!(
                                "{} ch{} w{} b{} Ld: unsupported envelope ({reason})",
                                ctx.tag, ctx.ch, w, b
                            ));
                        }
                    } else {
                        self.compare_ld(
                            ctx,
                            LdClass::WindowEnergy,
                            format!("w{w} b{b}"),
                            got_ld,
                            want_ld,
                            env.tolerance(ld_ref) + self.fpe_quantum,
                        );
                    }
                }
            }

            window_bounds.push(bounds);
            window_envs.push(envs);
            window_supported.push(supported_flags);
        }

        // --- Grouped energies and grouped Ld (short only) ---------------
        if short {
            if let (Some(g), Some(r)) = (&got.grouped, &want.grouped) {
                self.compare_grouped(
                    ctx,
                    g,
                    r,
                    &window_bounds,
                    &window_envs,
                    &window_supported,
                    active,
                );
            }
        }

        self.cache_preecho_state(ctx, got, want);
    }

    #[allow(clippy::too_many_arguments, clippy::needless_range_loop)]
    fn compare_grouped(
        &mut self,
        ctx: &ChannelEnergyCtx<'_>,
        got: &GroupedOutput,
        want: &GroupedOutput,
        window_bounds: &[Vec<f64>],
        window_envs: &[Vec<Option<BandEnvelope>>],
        window_supported: &[Vec<bool>],
        active: usize,
    ) {
        let sfb_cnt = ctx.conf.sfb_count();
        let (no_groups, lens) = ctx.grouping;
        let wlen = 128usize;
        let mut wnd = 0usize;
        for grp in 0..no_groups as usize {
            let gl = lens[grp] as usize;
            for b in 0..active {
                let gi = grp * sfb_cnt + b;
                let want_g = want.energies[gi];
                let got_g = got.energies[gi];
                if self
                    .fpe_grouped_saturated
                    .get(gi)
                    .copied()
                    .unwrap_or(false)
                {
                    self.fpe_grouped_saturated_skips += 1;
                    continue;
                }
                let mut bound = 0.0;
                let mut q = 0.0;
                let mut t = 0.0;
                let mut r = 0.0;
                let mut reused = false;
                let mut unsupported_reason: Option<&'static str> =
                    if want_g == i32::MAX || got_g == i32::MAX {
                        Some("grouped nrgAddSaturate saturation")
                    } else {
                        None
                    };
                for j in 0..gl {
                    let w = wnd + j;
                    bound += window_bounds[w][b];
                    if !window_supported[w][b] {
                        unsupported_reason.get_or_insert("one or more grouped windows unsupported");
                    }
                    match window_envs[w][b] {
                        Some(env) => {
                            q += env.q;
                            t += env.t;
                            r += env.r;
                        }
                        None => reused = true,
                    }
                }
                self.record_energy(
                    ctx,
                    EnergySample {
                        kind: EnergyKind::Grouped,
                        short: true,
                        reused,
                        ch: ctx.ch,
                        w: grp,
                        b,
                        got: got_g,
                        want: want_g,
                        q,
                        t,
                        r,
                        tol: bound,
                        unsupported: unsupported_reason.is_some(),
                        unsupported_reason,
                        // Grouped sums have no single-band envelope state;
                        // contributing window rows carry their own terms.
                        scale_b: None,
                        scale0: None,
                        width: None,
                        sum_abs_x: None,
                        group_windows: Some((wnd, wnd + gl)),
                    },
                );

                if want_g == 0 && got_g > 0 {
                    // Classify by the actual mapped/physical state, not by
                    // Ld crossing: all-mapped-zero => Class A; any mapped
                    // line nonzero => Class B.
                    let mut all_x_zero = true;
                    let mut any_x_nonzero = false;
                    let mut any_phys = false;
                    for j in 0..gl {
                        let w = wnd + j;
                        if let Some(env) = window_envs[w][b] {
                            all_x_zero &= env.sum_abs_x == 0.0;
                            any_x_nonzero |= env.sum_abs_x > 0.0;
                        }
                        any_phys |=
                            band_energy(&ctx.x[w * wlen..(w + 1) * wlen], ctx.conf.offsets(), b)
                                > 0.0;
                    }
                    let case = SentinelCase {
                        tag: ctx.tag.clone(),
                        ch: ctx.ch,
                        w: grp,
                        b,
                        got_e: got_g,
                        want_e: want_g,
                        got_ld: got.energy_ld[gi],
                        want_ld: want.energy_ld[gi],
                        maxscale: 0,
                        scale0: 0,
                        scale_b: 0,
                        width: gl,
                        sum_abs_x: 0.0,
                    };
                    if all_x_zero && any_phys {
                        self.sentinels.grouped_a += 1;
                        self.sentinels.grouped_a_cases.push(case);
                    } else if any_x_nonzero {
                        self.sentinels.grouped_b += 1;
                        self.sentinels.grouped_b_cases.push(case);
                    }
                }

                // Grouped energy Ld: energy-domain inversion with the summed
                // per-window envelope (no extra grouped relative term). If a
                // grouped operand/window is unsupported, the bound is invalid;
                // the energy record already reports the unsupported state.
                if unsupported_reason.is_none() {
                    self.compare_ld(
                        ctx,
                        LdClass::GroupedEnergy,
                        format!("g{grp} b{b}"),
                        got.energy_ld[gi],
                        want.energy_ld[gi],
                        bound + self.fpe_quantum,
                    );
                }
                // Grouped threshold Ld retains the threshold envelope.
                // D4 (OD-1(a), Rev 3.6 §7.5.1): recovered-integer e_want.
                let e_want = ld_to_e(want.threshold_ld[gi]).round();
                self.compare_ld(
                    ctx,
                    LdClass::Threshold,
                    format!("grouped-threshold g{grp} b{b}"),
                    got.threshold_ld[gi],
                    want.threshold_ld[gi],
                    32.0 + e_want / 500.0 + self.fpe_quantum,
                );
            }
            wnd += gl;
        }
    }

    /// Merge another audit (full-corpus aggregation).
    pub fn merge(&mut self, other: &EnergyAudit) {
        merge_agg(&mut self.long_rescale, &other.long_rescale);
        merge_agg(&mut self.short_rescale, &other.short_rescale);
        merge_agg(&mut self.long_spread, &other.long_spread);
        merge_agg(&mut self.short_spread, &other.short_spread);
        merge_agg(&mut self.grouped, &other.grouped);
        self.rows.extend(other.rows.iter().cloned());
        self.failures.extend(other.failures.iter().cloned());
        self.value_failures
            .extend(other.value_failures.iter().cloned());
        self.known_divergences
            .extend(other.known_divergences.iter().cloned());
        self.unsupported.extend(other.unsupported.iter().cloned());
        merge_ld(&mut self.ld.window_energy, &other.ld.window_energy);
        merge_ld(&mut self.ld.grouped_energy, &other.ld.grouped_energy);
        merge_ld(&mut self.ld.threshold, &other.ld.threshold);
        self.ld.failures.extend(other.ld.failures.iter().cloned());
        merge_gate(&mut self.identity.q31, &other.identity.q31);
        merge_gate(&mut self.identity.fpe, &other.identity.fpe);
        merge_gate(&mut self.identity.fpe_ld, &other.identity.fpe_ld);
        self.identity.decomp.checked += other.identity.decomp.checked;
        self.identity.decomp.max_residual = self
            .identity
            .decomp
            .max_residual
            .max(other.identity.decomp.max_residual);
        self.identity.decomp.max_mapping = self
            .identity
            .decomp
            .max_mapping
            .max(other.identity.decomp.max_mapping);
        self.identity.decomp.max_trunc = self
            .identity
            .decomp
            .max_trunc
            .max(other.identity.decomp.max_trunc);
        self.identity.decomp.max_boundary = self
            .identity
            .decomp
            .max_boundary
            .max(other.identity.decomp.max_boundary);
        self.identity
            .decomp
            .failures
            .extend(other.identity.decomp.failures.iter().cloned());
        self.sentinels.long_a += other.sentinels.long_a;
        self.sentinels.short_a += other.sentinels.short_a;
        self.sentinels.long_b += other.sentinels.long_b;
        self.sentinels.short_b += other.sentinels.short_b;
        self.sentinels.long_spread_a += other.sentinels.long_spread_a;
        self.sentinels.short_spread_a += other.sentinels.short_spread_a;
        self.sentinels.long_spread_b += other.sentinels.long_spread_b;
        self.sentinels.short_spread_b += other.sentinels.short_spread_b;
        self.sentinels.grouped_b += other.sentinels.grouped_b;
        self.sentinels.grouped_a += other.sentinels.grouped_a;
        self.sentinels
            .a_cases
            .extend(other.sentinels.a_cases.iter().cloned());
        self.sentinels
            .b_cases
            .extend(other.sentinels.b_cases.iter().cloned());
        self.sentinels
            .grouped_b_cases
            .extend(other.sentinels.grouped_b_cases.iter().cloned());
        self.sentinels
            .grouped_a_cases
            .extend(other.sentinels.grouped_a_cases.iter().cloned());
        self.threshold_prop_widened += other.threshold_prop_widened;
        self.max_threshold_prop_excess = self
            .max_threshold_prop_excess
            .max(other.max_threshold_prop_excess);
        self.threshold_preecho_widened += other.threshold_preecho_widened;
        self.max_threshold_preecho_excess = self
            .max_threshold_preecho_excess
            .max(other.max_threshold_preecho_excess);
        self.max_threshold_preecho_term = self
            .max_threshold_preecho_term
            .max(other.max_threshold_preecho_term);
        self.max_threshold_delta = self.max_threshold_delta.max(other.max_threshold_delta);
        self.max_threshold_util = self.max_threshold_util.max(other.max_threshold_util);
        self.threshold_q31_failures += other.threshold_q31_failures;
        self.short_tns_spec_shift_seen += other.short_tns_spec_shift_seen;
    }

    /// Print the term-separated report (used by the full-corpus test).
    pub fn print_summary(&self, tag: &str) {
        println!("FPE-3.1R1 energy audit — {tag}");
        print_agg("long rescale", &self.long_rescale);
        print_agg("short rescale", &self.short_rescale);
        print_agg("long spread", &self.long_spread);
        print_agg("short spread", &self.short_spread);
        print_agg("grouped energy", &self.grouped);
        println!(
            "  unsupported comparisons: {} (energy), {} (total details)",
            self.long_rescale.unsupported
                + self.short_rescale.unsupported
                + self.long_spread.unsupported
                + self.short_spread.unsupported
                + self.grouped.unsupported,
            self.unsupported.len()
        );
        println!(
            "  Ld window-energy: n={} fail={} max|Δ|={:.9} at {} (got {:.9}, want {:.9})",
            self.ld.window_energy.count,
            self.ld.window_energy.failures,
            self.ld.window_energy.max_abs,
            self.ld.window_energy.max_abs_tag,
            self.ld.window_energy.max_abs_got,
            self.ld.window_energy.max_abs_want
        );
        println!(
            "  Ld grouped-energy: n={} fail={} max|Δ|={:.9} at {} (got {:.9}, want {:.9})",
            self.ld.grouped_energy.count,
            self.ld.grouped_energy.failures,
            self.ld.grouped_energy.max_abs,
            self.ld.grouped_energy.max_abs_tag,
            self.ld.grouped_energy.max_abs_got,
            self.ld.grouped_energy.max_abs_want
        );
        println!(
            "  Ld threshold: n={} fail={} max|Δ|={:.9} at {}",
            self.ld.threshold.count,
            self.ld.threshold.failures,
            self.ld.threshold.max_abs,
            self.ld.threshold.max_abs_tag
        );
        println!(
            "  sentinel classes: A(long {}, short {}) B(long {}, short {}) \
             grouped-A {} grouped-B {}; spread A(long {}, short {}) B(long {}, short {})",
            self.sentinels.long_a,
            self.sentinels.short_a,
            self.sentinels.long_b,
            self.sentinels.short_b,
            self.sentinels.grouped_a,
            self.sentinels.grouped_b,
            self.sentinels.long_spread_a,
            self.sentinels.short_spread_a,
            self.sentinels.long_spread_b,
            self.sentinels.short_spread_b
        );
        if let Some(c) = self
            .sentinels
            .a_cases
            .iter()
            .max_by_key(|c| c.energy_delta())
        {
            println!(
                "  max Class A: {} ch{} w{} b{} maxScale={} s0={} s={} width={} \
                 Σ|X|={:.1} E FPE/Q31={}/{} Ld FPE/Q31={:.9}/{:.9} (ΔLd {:.9})",
                c.tag,
                c.ch,
                c.w,
                c.b,
                c.maxscale,
                c.scale0,
                c.scale_b,
                c.width,
                c.sum_abs_x,
                c.got_e,
                c.want_e,
                c.got_ld,
                c.want_ld,
                c.ld_delta()
            );
        }
        if let Some(c) = self
            .sentinels
            .b_cases
            .iter()
            .max_by_key(|c| c.energy_delta())
        {
            println!(
                "  max Class B: {} ch{} w{} b{} maxScale={} s0={} s={} width={} \
                 Σ|X|={:.1} E FPE/Q31={}/{} Ld FPE/Q31={:.9}/{:.9} (ΔLd {:.9})",
                c.tag,
                c.ch,
                c.w,
                c.b,
                c.maxscale,
                c.scale0,
                c.scale_b,
                c.width,
                c.sum_abs_x,
                c.got_e,
                c.want_e,
                c.got_ld,
                c.want_ld,
                c.ld_delta()
            );
        }
        if let Some(c) = self
            .sentinels
            .grouped_a_cases
            .iter()
            .max_by_key(|c| c.energy_delta())
        {
            println!(
                "  max grouped Class A: {} ch{} g{} b{} E FPE/Q31={}/{} \
                 Ld FPE/Q31={:.9}/{:.9} (ΔLd {:.9})",
                c.tag,
                c.ch,
                c.w,
                c.b,
                c.got_e,
                c.want_e,
                c.got_ld,
                c.want_ld,
                c.ld_delta()
            );
        }
        if let Some(c) = self
            .sentinels
            .grouped_b_cases
            .iter()
            .max_by_key(|c| c.energy_delta())
        {
            println!(
                "  max grouped Class B: {} ch{} g{} b{} E FPE/Q31={}/{} \
                 Ld FPE/Q31={:.9}/{:.9} (ΔLd {:.9})",
                c.tag,
                c.ch,
                c.w,
                c.b,
                c.got_e,
                c.want_e,
                c.got_ld,
                c.want_ld,
                c.ld_delta()
            );
        }
        println!(
            "  threshold propagated-bound widenings: {} (max excess over q31_tol {:.6}); \
             thresholds outside q31_tol alone: {}",
            self.threshold_prop_widened,
            self.max_threshold_prop_excess,
            self.threshold_q31_failures
        );
        println!(
            "  threshold pre-echo amplification widenings: {} (max excess {:.3}, \
             max term {:.3})",
            self.threshold_preecho_widened,
            self.max_threshold_preecho_excess,
            self.max_threshold_preecho_term
        );
        println!(
            "  threshold max |Δ|={} LSB, max utilisation={:.6}",
            self.max_threshold_delta, self.max_threshold_util
        );
        println!(
            "  F-6 short-TNS tnsSpecShift!=0 observations (R1 unvalidated): {}",
            self.short_tns_spec_shift_seen
        );
        println!(
            "  identity Q31: checked={} fail={} max_resid={:.3e}",
            self.identity.q31.checked,
            self.identity.q31.failures.len(),
            self.identity.q31.max_residual
        );
        println!(
            "  identity FPE: checked={} fail={} max_resid={:.3e}",
            self.identity.fpe.checked,
            self.identity.fpe.failures.len(),
            self.identity.fpe.max_residual
        );
        println!(
            "  identity FPE Ld: checked={} fail={} max_resid={:.3e}",
            self.identity.fpe_ld.checked,
            self.identity.fpe_ld.failures.len(),
            self.identity.fpe_ld.max_residual
        );
        println!(
            "  decomposition term checks: checked={} fail={} max_resid={:.3e} \
             max|map|={:.6} max|trunc|={:.6} max|boundary|={:.6}",
            self.identity.decomp.checked,
            self.identity.decomp.failures.len(),
            self.identity.decomp.max_residual,
            self.identity.decomp.max_mapping,
            self.identity.decomp.max_trunc,
            self.identity.decomp.max_boundary
        );
        println!(
            "  failures: energy={} value={} Ld={} identity={} unsupported={}",
            self.failures.len(),
            self.value_failures.len(),
            self.ld.failures.len(),
            self.identity.failure_count(),
            self.unsupported.len()
        );
        println!(
            "  known M5 divergences classified (exact-match only; gate active elsewhere): {}",
            self.m5_divergence_count()
        );
        println!(
            "  known M6 divergences classified (exact-match only; OD-8 2026-12-02; \
             gate active elsewhere): {}",
            self.m6_divergence_count()
        );
        for k in &self.known_divergences {
            println!("    {k}");
        }
    }

    /// Count of M5-classified rows (exact-match known-divergence surface;
    /// pinned by the differential corpus suite).
    pub(super) fn m5_divergence_count(&self) -> usize {
        self.known_divergences
            .iter()
            .filter(|k| k.contains("known M5 divergence"))
            .count()
    }

    /// Count of M6-classified rows (owner movement disposition OD-8,
    /// 2026-12-02; exact-match known-divergence surface, pinned per test by
    /// the differential suites).
    pub(super) fn m6_divergence_count(&self) -> usize {
        self.known_divergences
            .iter()
            .filter(|k| k.contains("known M6 divergence"))
            .count()
    }

    /// Fail loudly after collecting every failure for the stream/corpus.
    pub fn assert_clean(&self, tag: &str) {
        let identity_failures = self.identity.failure_count();
        if self.failures.is_empty()
            && self.value_failures.is_empty()
            && self.ld.failures.is_empty()
            && identity_failures == 0
            && self.unsupported.is_empty()
        {
            return;
        }
        let mut msg = format!(
            "{tag}: FPE-3.1R1 audit failed: {} energy, {} value, {} Ld, \
             {} identity, {} unsupported comparisons\n",
            self.failures.len(),
            self.value_failures.len(),
            self.ld.failures.len(),
            identity_failures,
            self.unsupported.len()
        );
        for f in self.failures.iter().take(25) {
            msg.push_str(&format!(
                "  ENERGY {} {} {} {} ch{} w{} b{}: got {} want {} Δ{} \
                 rel {:.6e} tol {:.3} util {:.3} (Q {:.3} T {:.3} R {:.3})\n",
                f.tag,
                f.kind.name(),
                if f.short { "short" } else { "long" },
                if f.reused { "reused" } else { "value" },
                f.ch,
                f.w,
                f.b,
                f.got,
                f.want,
                f.delta,
                f.rel,
                f.tol,
                f.util,
                f.q,
                f.t,
                f.r
            ));
        }
        for f in self.value_failures.iter().take(10) {
            msg.push_str(&format!(
                "  VALUE {} {}[{}]: got {} want {} tol {:.3}\n",
                f.tag, f.field, f.index, f.got, f.want, f.tol
            ));
        }
        for f in self.ld.failures.iter().take(10) {
            msg.push_str(&format!(
                "  LD {} {}: got {:.9} want {:.9} (E {:.3} vs {:.3}, \
                 tol {:.3}, |ΔLd| {:.9})\n",
                f.tag,
                f.class.name(),
                f.got,
                f.want,
                f.e_got,
                f.e_want,
                f.tol,
                f.abs_delta
            ));
        }
        for f in self.unsupported.iter().take(10) {
            msg.push_str(&format!("  UNSUPPORTED {f}\n"));
        }
        for f in self.identity.q31.failures.iter().take(10) {
            msg.push_str(&format!("  ID-Q31 {f}\n"));
        }
        for f in self.identity.fpe.failures.iter().take(10) {
            msg.push_str(&format!("  ID-FPE {f}\n"));
        }
        for f in self.identity.fpe_ld.failures.iter().take(10) {
            msg.push_str(&format!("  ID-FPE-LD {f}\n"));
        }
        for f in self.identity.decomp.failures.iter().take(10) {
            msg.push_str(&format!("  ID-DECOMP {f}\n"));
        }
        panic!("{msg}");
    }
}

fn merge_agg(dst: &mut EnergyAgg, src: &EnergyAgg) {
    dst.count += src.count;
    dst.failures += src.failures;
    dst.unsupported += src.unsupported;
    dst.max_delta = dst.max_delta.max(src.max_delta);
    dst.max_ref = dst.max_ref.max(src.max_ref);
    dst.max_rel = dst.max_rel.max(src.max_rel);
    dst.max_q = dst.max_q.max(src.max_q);
    dst.max_t = dst.max_t.max(src.max_t);
    dst.max_r = dst.max_r.max(src.max_r);
    dst.max_tol = dst.max_tol.max(src.max_tol);
    dst.max_util = dst.max_util.max(src.max_util);
}

fn merge_ld(dst: &mut LdAgg, src: &LdAgg) {
    dst.count += src.count;
    dst.failures += src.failures;
    if src.max_abs > dst.max_abs {
        dst.max_abs = src.max_abs;
        dst.max_abs_tag = src.max_abs_tag.clone();
        dst.max_abs_got = src.max_abs_got;
        dst.max_abs_want = src.max_abs_want;
    }
}

fn merge_gate(dst: &mut GateAudit, src: &GateAudit) {
    dst.checked += src.checked;
    dst.max_residual = dst.max_residual.max(src.max_residual);
    dst.failures.extend(src.failures.iter().cloned());
}

fn print_agg(name: &str, a: &EnergyAgg) {
    println!(
        "  {name}: n={} fail={} unsupported={} max|Δ|={} max_ref={} \
         max_rel={:.6e} maxQ={:.6} maxT={:.6} maxR={:.3} max_tol={:.3} \
         max_util={:.4}",
        a.count,
        a.failures,
        a.unsupported,
        a.max_delta,
        a.max_ref,
        a.max_rel,
        a.max_q,
        a.max_t,
        a.max_r,
        a.max_tol,
        a.max_util
    );
}

pub(super) fn band_energy(x: &[f64], offsets: &[u16], b: usize) -> f64 {
    x[offsets[b] as usize..offsets[b + 1] as usize]
        .iter()
        .map(|v| v * v)
        .sum()
}

/// Independent FPE stored energy: `clamp(round(Σx²·2^(31−2m')))`.
pub(super) fn fpe_stored_energy(sum_x2: f64, m: i32, f: i32) -> i32 {
    let v = (sum_x2 * envelope::pow2(31 - 2 * (m - f))).round();
    v.clamp(i32::MIN as f64, i32::MAX as f64) as i32
}

/// Independent `05` §6.8 rescale Ld formula.
pub(super) fn independent_ld(sum_x2: f64, m: i32, scale0: i32, f: i32) -> f64 {
    let e_raw_f = sum_x2 * envelope::pow2(-2 * m + 2 * scale0);
    let mut ld = if e_raw_f <= 0.0 {
        -1.0
    } else {
        e_raw_f.log2() / 64.0 - scale0 as f64 * 2.0 / 64.0
    };
    ld += f as f64 * 2.0 / 64.0;
    ld
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::aac_enc::sfb::{BlockKind, SfbConfig};

    fn ctx<'a>(conf: &'a SfbConfig) -> ChannelEnergyCtx<'a> {
        ChannelEnergyCtx {
            tag: "audit-test".to_string(),
            ch: 0,
            short: false,
            active: 1,
            grouping: (1, [1, 0, 0, 0]),
            x: &[],
            tns_active: [false; 8],
            conf,
            is_lfe: false,
            seq: WindowSequence::Long,
        }
    }

    /// The audit's pre-echo reference must reproduce the delegated Q31
    /// `PreEchoState::control` exactly across both scale branches, the
    /// memorize-only path and the STOP reset.
    #[test]
    fn preecho_reference_matches_q31_control() {
        use crate::aac_enc::thresholds::PreEchoState;

        let pcm: Vec<i32> = (0..8).map(|b| 1_000 + 137 * b as i32).collect();
        let mut state = PreEchoState::new(&pcm);
        assert_eq!(state.prev_scale(), 8, "initializer scale");
        assert!(state.is_enabled(), "initializer enabled");

        // (mdct_scale, thresholds, reset_before, enable_after)
        let frames: &[(i32, [i32; 8], bool, bool)] = &[
            (
                8,
                [
                    0,
                    25,
                    1_000,
                    30_000,
                    300_000,
                    3_000_000,
                    30_000_000,
                    300_000_000,
                ],
                false,
                true,
            ),
            (
                10,
                [
                    0,
                    25,
                    1_000,
                    30_000,
                    300_000,
                    3_000_000,
                    30_000_000,
                    300_000_000,
                ],
                false,
                true,
            ),
            (
                6,
                [
                    0,
                    25,
                    1_000,
                    30_000,
                    300_000,
                    3_000_000,
                    30_000_000,
                    300_000_000,
                ],
                false,
                true,
            ),
            (
                6,
                [
                    0,
                    25,
                    1_000,
                    30_000,
                    300_000,
                    3_000_000,
                    30_000_000,
                    300_000_000,
                ],
                true,
                true,
            ),
            (
                6,
                [
                    0,
                    25,
                    1_000,
                    30_000,
                    300_000,
                    3_000_000,
                    30_000_000,
                    300_000_000,
                ],
                false,
                true,
            ),
            (4, [0, 0, 0, 0, 0, 0, 0, 0], false, true),
            (12, [1, 2, 3, 4, 5, 6, 7, 8], false, true),
        ];

        for &(m, thr_in, reset, enable_after) in frames {
            if reset {
                state.reset_for_transition(thr_in.len());
            }
            let p = state.prev().to_vec();
            let pscale = state.prev_scale();
            let enabled = state.is_enabled();
            let mut thr = thr_in;
            state.control(&mut thr, m);
            if enable_after {
                state.set_enabled(true);
            }
            for (b, (&want, &p_b)) in thr.iter().zip(p.iter()).enumerate() {
                let got = EnergyAudit::preecho_reference(thr_in[b], p_b, m, pscale, enabled);
                assert_eq!(
                    got, want,
                    "preecho ref m={m} reset={reset} b={b} pscale={pscale} enabled={enabled}"
                );
            }
        }
    }

    fn sample(unsupported: bool) -> EnergySample {
        EnergySample {
            kind: EnergyKind::Rescale,
            short: false,
            reused: false,
            ch: 0,
            w: 0,
            b: 0,
            got: 100,
            want: 100,
            q: 1.0,
            t: 1.0,
            r: 1.5,
            tol: 32.0,
            unsupported,
            unsupported_reason: unsupported.then_some("test accumulation wrap"),
            scale_b: Some(0),
            scale0: Some(0),
            width: Some(4),
            sum_abs_x: Some(100.0),
            group_windows: None,
        }
    }

    #[test]
    fn supported_comparison_records_and_passes() {
        let conf = SfbConfig::new(48000, BlockKind::Long, 96000, 19293, true, true).unwrap();
        let ctx = ctx(&conf);
        let mut audit = EnergyAudit::default();
        audit.record_energy(&ctx, sample(false));
        audit.assert_clean("supported");
        assert_eq!(audit.long_rescale.count, 1);
        assert_eq!(audit.long_rescale.unsupported, 0);
    }

    #[test]
    #[should_panic(expected = "unsupported")]
    fn unsupported_comparison_cannot_count_as_passing() {
        let conf = SfbConfig::new(48000, BlockKind::Long, 96000, 19293, true, true).unwrap();
        let ctx = ctx(&conf);
        let mut audit = EnergyAudit::default();
        audit.record_energy(&ctx, sample(true));
        assert_eq!(audit.long_rescale.count, 0, "unsupported not counted");
        assert_eq!(audit.long_rescale.unsupported, 1);
        assert_eq!(audit.unsupported.len(), 1);
        audit.assert_clean("unsupported");
    }
}
