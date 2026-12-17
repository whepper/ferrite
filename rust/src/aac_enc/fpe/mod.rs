//! Ferrite: part of a Third-Party Modified Version of the Fraunhofer FDK AAC
//! Codec Library for Android. Modifications and Rust implementation copyright
//! © 2025–2026 Jeroen Steenvoorde. Modification notice date: 2026-11-16.
//! Package: ferrite-aac (package license FDK-AAC); see rust/NOTICE for the full license text.
//! Floating-point psychoacoustic engine (FPE) — self-contained module tree.
//!
//! FPE is a numerical modernization of the existing Q31 psychoacoustic
//! engine (`super::psy` and its flat kernel modules), not a new
//! psychoacoustic model: it will replace the Q31 **value arithmetic** with
//! f64 arithmetic in the Q31-fraction domain (`v_f = v_st/2^31`) while
//! preserving every FDK algorithm, state transition, tuning constant, and
//! the integer representation lane (`mdctScale`/`finalShift`/`tnsShift`/
//! `maxScale`) bit-exactly. Planning authority: `docs/fpe/` (charter `00`,
//! architecture `04`, translation spec `05`, integration `06`, validation
//! `07`, roadmap `09`; ADR-0001/0002/0003/0004/0005).
//!
//! **M2 status (roadmap `09` M2, explicit orchestration mirror), M3
//! (FPE-3.1 + FPE-3.2), M4.1 (FPE-4.1a) and M4.2 (A-13 seam):** the FPE path
//! runs its **own explicit per-pair processing sequence** ([`orchestrate`])
//! that mirrors the Q31 order stage-for-stage and operates on
//! **FPE-owned state** ([`FpeChannel`]) and **FPE-owned scratch**
//! ([`FpeScratch`]). **FPE-3.1** replaces the rescale-stage band energy value
//! arithmetic with native f64 in the Q31-fraction domain (`energy.rs`, `05`
//! §6.1), **FPE-3.2** replaces the TNS recompute energies (`energy.rs`,
//! `05` §6.2, mirror-then-replace over the unchanged Q31
//! `tns_encode_channel`/`overflow_rescale`), **FPE-4.1a** replaces the
//! rescale-site threshold initialization with the f64 `T_f = E_f·C_RATIO_F`
//! product (`thresholds.rs`, `05` §6.3), and **M4.2** moves the
//! threshold-advance sequencing into the FPE-owned composite mirror
//! `thresholds::advance_thresholds`. **M4.3–M7** float every value stage
//! (clip, spreading, spread-energy, PCM floor, pre-echo, MS energies),
//! bring the grouping/output assembly into FPE ownership with the exact
//! integer regroup, and integrate the TNS orchestration. The `05` §7
//! boundary is active for those values. The Q31 kernels remain the
//! selectable numerical reference and supply the representation decisions
//! (ADR-0005); FPE is the production default since OD-12 and is
//! independently selectable via [`super::config::PsyEngineKind`] for the
//! in-binary Q31↔FPE differential harness (`tests/`). Float kernels arrived
//! one group at a time in M4–M7, each gated by that harness.
//!
//! Upstream counterpart: `FDKaacEnc_psyMain` (`psy_main.cpp:407-1298`,
//! FDK-AAC 3.0.0), factored exactly as the Q31 engine factors it
//! (`docs/fpe/03` §2). FPE adds no PNS; tonality and the absolute threshold of
//! hearing are FPE-only Phase 3 models (ADR-0006) that are **off by default
//! since OD-42 (2026-12-18, reversing the OD-38 promotion)** — both are off
//! on the default path (`with_tonality_strength(0.0)` + `with_ath(false)`,
//! what both the default and `aac-convert --no-perceptual` resolve to), which
//! keeps the FDK LC parity path unchanged (`docs/fpe/03` §4.2/§4.5); the
//! OD-38 default-on configuration remains the explicit opt-in.

mod ath;
mod constants;
mod energy;
mod orchestrate;
mod output;
mod preecho;
mod thresholds;
mod tonality;

#[cfg(test)]
mod tests;

use self::thresholds::FpePreEchoState;

#[cfg(test)]
pub(crate) use self::thresholds::ath_probe;

pub(crate) use self::output::{stored_from_fraction, FpeChannelOutput, FpeMsOutput};
use super::psy::{ChannelInput, PsyTables};
#[cfg(test)]
use super::psy::{ChannelOutput, MsOutput};
use super::tns::TnsChannel;

/// FPE init-time tables: the Q31 engine's [`PsyTables`] reused unchanged
/// (`docs/fpe/04` §3, `02` #33). FPE reads the same `SfbConfig` f64
/// accessors, `TnsConfig`, and minSnr data; no second table set exists.
pub(crate) type FpeTables = PsyTables;

/// Persistent per-channel FPE state (`docs/fpe/04` §4, `06` §4).
///
/// **M2 (FPE-2.1):** the individual state fields are owned directly by FPE —
/// pre-echo history ([`FpePreEchoState`]), TNS runtime/output
/// (`tns::TnsChannel` pair), and the MS-Ld history (`[[f64; 64]; 8]`,
/// stale-on-short). This mirrors [`super::psy::PsyChannel`] field-for-field
/// but is a distinct, independently owned instance: the Q31 kernels are
/// called with **this** state, never with the Q31 engine's `PsyChannel`, so
/// there is no accidental sharing of mutable Q31 state. Initialization
/// mirrors `PsyChannel::new` exactly, and the in-frame transitions (pre-echo
/// STOP/START resets, TNS runtime clear, MS-Ld write-on-long/stale-on-short)
/// are driven by the FPE orchestration mirror.
///
/// **M6 (FPE-6.1) / seam cleanup:** the pre-echo history is the **fraction**
/// [`FpePreEchoState`] (`docs/fpe/05` §6.5) — the persistent holder, seeded
/// with the long PCM floor fractions at `prev_scale = 8`, enabled. The mirror
/// advances it directly on the continuous f64 threshold lane and
/// [`super::output::assemble_channel`] reads its nm1/m_nm1/calc_pre_echo
/// readout from it; no Q31 `PreEchoState` shadow state and no per-call
/// conversion exists. TNS state stays the reused `TnsChannel` throughout.
pub(crate) struct FpeChannel {
    /// Pre-echo temporal-masking history (fraction domain). Owned by FPE.
    preecho: FpePreEchoState,
    /// TNS runtime decisions (reused type, same semantics). Owned by FPE.
    tns_state: TnsChannel,
    /// TNS output info (reused type). Owned by FPE.
    tns_info: TnsChannel,
    /// M/S log-energy history (this channel's half: mid on ch0, side on
    /// ch1), including the stale-on-short contents. Mirrors
    /// `PsyChannel.ms_ld` / C `sfbEnergyMSLdData`. Owned by FPE.
    ms_ld: [[f64; 64]; 8],
}

impl FpeChannel {
    /// Fresh state; mirrors [`super::psy::PsyChannel::new`] (pre-echo seeded
    /// with the long PCM floor fractions, `prev_scale = 8`, enabled; TNS
    /// zeroed; MS-Ld history zeros). `pcm_q31_long` is the long PCM floor
    /// vector; the seed is its exact `05` §1.3 fraction image, which is the
    /// tabulated `SfbConfig::pcm_quant()` table by construction.
    pub(crate) fn new(pcm_q31_long: &[i32]) -> Self {
        Self {
            preecho: FpePreEchoState::new_from_stored_pcm(pcm_q31_long),
            tns_state: TnsChannel::new(),
            tns_info: TnsChannel::new(),
            ms_ld: [[0.0; 64]; 8],
        }
    }

    /// TNS output info for the frontend `LiveChannel` seam (same contract
    /// as [`super::psy::PsyChannel::tns_info`]).
    pub(crate) fn tns_info(&self) -> &TnsChannel {
        &self.tns_info
    }

    /// Pre-echo previous thresholds as their stored `05` §7 image (test
    /// inspection only: FPE differential harness persistent-state comparison,
    /// `docs/fpe/07` §3.1). The holder itself keeps the continuous f64
    /// pre-clamp history; the readout quantizes it exactly as
    /// [`super::output::assemble_channel`] does for the nm1 lane.
    #[cfg(test)]
    pub(crate) fn preecho_prev(&self) -> Vec<i32> {
        self.preecho
            .prev_f()
            .iter()
            .map(|&v| output::fraction_to_stored(v))
            .collect()
    }

    /// Pre-echo previous scale and enabled flag (test inspection only).
    #[cfg(test)]
    pub(crate) fn preecho_state(&self) -> (i32, bool) {
        (self.preecho.prev_scale(), self.preecho.is_enabled())
    }

    /// TNS runtime state (test inspection only).
    #[cfg(test)]
    pub(crate) fn tns_state(&self) -> &TnsChannel {
        &self.tns_state
    }

    /// M/S log-energy history, including stale-on-short contents (test
    /// inspection only).
    #[cfg(test)]
    pub(crate) fn ms_ld(&self) -> &[[f64; 64]; 8] {
        &self.ms_ld
    }
}

/// Encoder-owned reusable FPE working buffers (`docs/fpe/04` §5).
///
/// Mirrors the [`super::psy::PsyScratch`] discipline: one instance per
/// `StreamEncoder`, passed `&mut` into [`process_pair_reuse`], every field
/// reset to its exact pre-first-read contents by the orchestration mirror
/// and the delegated kernels; buffers that escape into outputs are not
/// reused. **M2 (FPE-2.2 decision):** FPE owns its own scratch, so the Q31
/// `PsyScratch` type and its instances are untouched and there is no sharing
/// of mutable scratch between engines. **M3 (FPE-3.1):** the float
/// value-lane buffers (`ef_l`/`ef_r`, fraction energy per window) live here;
/// they are fully overwritten by the float kernel before the boundary
/// conversion and are never read on the all-zero shortcut.
///
/// **Phase 1 (float-lane decoupling):** the whole-window Q31 shadow
/// spectra (`q_l`/`q_r`), the TNS mirror scratch (`qwin`, `tns_pre`) and the
/// per-window MS allocations are gone. **Phase 2 (P2.4):** the last
/// stored-domain buffer (`tns_q`, one window's TNS LPC band range for the
/// fixed-point merge) is gone too — [`crate::aac_enc::tns::detect_f64`]
/// estimates the autocorrelation in native `f64` on the spectrum itself, so
/// no lane in this struct is an integer image of a float lane.
///
/// No per-frame heap allocation beyond the output-`Vec` pattern, no globals.
#[derive(Default)]
pub(crate) struct FpeScratch {
    e_l: Vec<Vec<i32>>,
    e_r: Vec<Vec<i32>>,
    /// FPE-3.1 rescale fraction energies per window (`docs/fpe/05` §6.1);
    /// fully overwritten by the float kernel before the boundary
    /// conversion, never read on the all-zero shortcut.
    ef_l: Vec<Vec<f64>>,
    ef_r: Vec<Vec<f64>>,
    eld_l: Vec<Vec<f64>>,
    eld_r: Vec<Vec<f64>>,
    t_l: Vec<Vec<i32>>,
    t_r: Vec<Vec<i32>>,
    spread_l: Vec<Vec<i32>>,
    spread_r: Vec<Vec<i32>>,
    /// P2.1 float lanes: continuous pre-boundary threshold / spread energy in
    /// the fraction domain (`E_f`), read out of the threshold chain before its
    /// single `fraction_to_stored`. Consumed by
    /// [`output::FpeChannelOutput`].
    tf_l: Vec<Vec<f64>>,
    tf_r: Vec<Vec<f64>>,
    spreadf_l: Vec<Vec<f64>>,
    spreadf_r: Vec<Vec<f64>>,
    /// Per-window MS energy kernel outputs (native float value lane): one
    /// window of `active` fraction-domain entries, reused across windows and
    /// frames by [`energy::calc_ms_energies_f_into`] and copied into the
    /// per-window `MsOutput` vectors. The fraction value leaves the kernel
    /// directly; the only conversion is the MS decision's per-band seam.
    ms_mid_f: Vec<f64>,
    ms_side_f: Vec<f64>,
    ms_mid_ld: Vec<f64>,
    ms_side_ld: Vec<f64>,
    /// Step 3a: the short-block integer-MS placeholder (`ms_zeros_*`) was
    /// removed — the shape-only helper takes no stored-int `ms` lane and the
    /// grouped MS lane is native-`f64`, so the zero placeholder is dead storage.
    /// Recycled [`FpeMsOutput`] storage.
    ///
    /// The MS lane is returned **by value** in `FrontendOut`, so its four float
    /// lanes cannot live in this scratch directly. The encoder hands the
    /// consumed lane back through [`Self::recycle_ms`] and `process_pair`
    /// refills it in place (`clear` + `extend` reuse the inner capacity), so a
    /// steady-state stereo frame allocates nothing for the MS lane.
    ms_out_pool: Option<FpeMsOutput>,
    /// Step 3a: recycled per-channel [`FpeChannelOutput`] storage (mono uses
    /// slot 0, stereo uses 0+1). Taken in `orchestrate::process_pair`,
    /// refilled in place by `assemble_channel_f_into`, returned by value, and
    /// handed back through [`Self::recycle_out`] after the frontend consumes
    /// it — the same discipline as `ms_out_pool`. Every `Vec` field plus all
    /// scalars are fully overwritten before any downstream read.
    out_pool: [Option<FpeChannelOutput>; 2],
    /// Step 3 (v0.8.0 Track 3): spare inner vectors stashed when a
    /// per-window lane shrinks (long frame after short) and popped back
    /// on regrowth (`psy::resize_windows`), so long↔short alternation
    /// never frees/reallocates inner buffers. Shared across lanes of the
    /// same element type; contents fully overwritten before read.
    spare_i32: Vec<Vec<i32>>,
    spare_f64: Vec<Vec<f64>>,
    /// Stashed grouped outputs while a channel runs long frames (the
    /// mirror of `PsyScratch::grouped_spare` in the float lane).
    grouped_spare: [Option<output::FpeGroupedOutput>; 2],
    /// Stashed long-frame threshold-Ld vectors while a channel runs
    /// short frames.
    tld_spare: [Vec<f64>; 2],
    /// P3.1 per-band tonality, one entry per active band per window, fully
    /// overwritten by [`tonality::sfm_tonality_into`] before the threshold
    /// init loop reads it. Only touched when
    /// [`tonality::TonalityParams::enabled`] is true.
    tau_l: Vec<Vec<f64>>,
    tau_r: Vec<Vec<f64>>,
    /// P3.1 tonality model configuration (ADR-0006 §2.5). Constant for the
    /// encoder's lifetime and defaulted to the **library default**
    /// (`strength = 0.0`) since OD-42; the production path overwrites it from
    /// [`super::config::EncoderConfig`] via [`Self::set_tonality_strength`],
    /// so `0.0` (the default) reproduces the pre-Phase-3 law bit-exactly. It
    /// lives beside the scratch rather than in
    /// `PsyTables` because `PsyTables` is shared with the Q31 engine and this
    /// knob is FPE-only.
    tonality: tonality::TonalityParams,
    /// P3.2 per-band absolute-threshold floor, one entry per active band, fully
    /// overwritten by [`ath::AthParams::fractions_into`] before the threshold
    /// advance reads it. Sized and filled only when [`ath::AthParams::enabled`]
    /// is true, so the default path allocates nothing.
    ath_f: Vec<f64>,
    /// P3.2 absolute-threshold configuration (ADR-0006 §3). Defaulted to the
    /// **library default** (disabled, `L_ref = 96 dB SPL`) since OD-42 and
    /// overwritten from the encoder configuration on the production path, so
    /// `false` (the default) reproduces the pre-Phase-3 law bit-exactly.
    /// Beside the scratch for the same reason as
    /// [`Self::tonality`].
    ath: ath::AthParams,
}

impl FpeScratch {
    /// Scratch whose perceptual configuration is the **pre-OD-38** one: both
    /// Phase 3 models off.
    ///
    /// [`Default`] follows the library default since OD-42
    /// (`tonality = 0.0`, ATH off) — the same configuration the production
    /// path seeds from the encoder configuration by default. Harnesses that
    /// pin the pre-Phase-3 /
    /// Q31-mirror law take this constructor instead, so their premise is stated
    /// rather than inherited. Test-only by construction: the production path
    /// always seeds from the encoder configuration.
    #[cfg(test)]
    pub(crate) fn without_perceptual_models() -> Self {
        Self {
            tonality: tonality::TonalityParams {
                strength: 0.0,
                ..tonality::TonalityParams::default()
            },
            ath: ath::AthParams {
                enabled: false,
                ..ath::AthParams::default()
            },
            ..Self::default()
        }
    }

    /// Phase 3 P3.1: install the tonality-corrected masking strength
    /// (ADR-0006). The production path passes the encoder configuration's
    /// value, `0.0` by default since OD-42 (`1.0` was the OD-38 default);
    /// `0.0` disables the model, skips its measurement, and leaves the
    /// threshold lane bit-identical.
    ///
    /// Non-finite input is treated as `0.0` and out-of-range values are clamped
    /// so the model's dB deviation can never leave its documented ±3 dB band.
    pub(crate) fn set_tonality_strength(&mut self, strength: f64) {
        self.tonality.strength = if strength.is_finite() {
            strength.clamp(0.0, 1.0)
        } else {
            0.0
        };
    }

    /// Phase 3 P3.2: install the absolute-threshold configuration
    /// (ADR-0006 §3). The production path passes the encoder configuration's
    /// value, disabled by default since OD-42 (enabled by default under
    /// OD-38); `enabled = false` skips the curve conversion entirely and
    /// leaves the threshold lane bit-identical.
    ///
    /// A non-finite `l_ref_db`/`max_db_re_fs` falls back to the ratified default
    /// and the cap is clamped to `≤ 0 dB re FS`, so a malformed configuration can
    /// never drive the lane non-finite or above full scale.
    pub(crate) fn set_ath(&mut self, enabled: bool, l_ref_db: f64, max_db_re_fs: f64) {
        self.ath = ath::AthParams {
            enabled,
            l_ref_db: if l_ref_db.is_finite() { l_ref_db } else { 96.0 },
            max_db_re_fs: if max_db_re_fs.is_finite() {
                max_db_re_fs.min(0.0)
            } else {
                -40.0
            },
        };
    }

    /// Return a consumed MS lane so the next stereo frame refills it in place
    /// instead of reallocating its four per-window float lanes.
    ///
    /// Purely a storage-reuse hook: every lane is rewritten from frame-local
    /// values by `process_pair` before any reader touches it, so recycling
    /// cannot carry data across frames.
    pub(crate) fn recycle_ms(&mut self, ms: FpeMsOutput) {
        self.ms_out_pool = Some(ms);
    }

    /// Return a consumed channel output so the next frame refills it in place.
    ///
    /// Same discipline as [`Self::recycle_ms`]: `assemble_channel_f_into`
    /// fully overwrites every field before any reader touches it.
    pub(crate) fn recycle_out(&mut self, ch: usize, out: FpeChannelOutput) {
        if ch < self.out_pool.len() {
            self.out_pool[ch] = Some(out);
        }
    }
}

/// Process a mono element or one stereo pair through the FPE path.
///
/// Signature and output contract mirror [`super::psy::process_pair_reuse`]
/// exactly: both dispatch arms in `StreamEncoder::frontend` return the
/// identical `(ChannelOutput, Option<ChannelOutput>, Option<MsOutput>)`
/// tuple, and everything downstream (`LiveChannel`, IS/MS, PE, S2, S4, S6,
/// S8) is untouched (ADR-0001/0003).
///
/// **M2/M3/M4.1/M4.2 explicit orchestration mirror:** runs the FPE-owned
/// per-pair processing sequence ([`orchestrate::process_pair`]) over
/// FPE-owned state and scratch. **FPE-3.1 + FPE-3.2** replace the rescale
/// band-energy and the TNS recompute energy value arithmetic with f64;
/// **FPE-4.1a** replaces the rescale-site threshold initialization with
/// the f64 `E_f·C_RATIO_F` product; **M4.2** runs the threshold-advance
/// stage through the FPE-owned composite mirror (value stages still
/// Q31-delegated, zero value change). The `docs/fpe/05` §7 boundary
/// conversion is active for those
/// values; every other value calculation still calls the existing Q31
/// kernels, whose stored-int / f64-Ld results and the mutated f64 spectrum
/// pass through unchanged. D-022 preconditions are asserted at entry,
/// identically to the Q31 engine.
/// P2.1 float-native entry point: the frontend reads these lanes directly and
/// applies the single stored seam per value, so no intermediate
/// `ChannelOutput` is materialized. Used by the FPE arm only; the Q31 arm keeps
/// [`process_pair_reuse`].
pub(crate) fn process_pair_f64_reuse(
    left: &mut FpeChannel,
    right: Option<&mut FpeChannel>,
    lin: ChannelInput<'_>,
    rin: Option<ChannelInput<'_>>,
    tables: &FpeTables,
    ws: &mut FpeScratch,
) -> (
    FpeChannelOutput,
    Option<FpeChannelOutput>,
    Option<FpeMsOutput>,
) {
    orchestrate::process_pair(left, right, lin, rin, tables, ws)
}

/// Stored-view entry point aligned to a reference arm's block exponent.
///
/// **Phase 2 (P2.2):** the FPE arm derives `mdct_scale` from the element peak
/// ([`energy::peak_exponent`]) while the Q31 reference derives it from
/// `finalShift`, so the two arms carry different (equally valid) exponents and
/// the *same* physical energy lands in a different fraction domain. The
/// cross-arm differential harnesses must therefore align before comparing:
/// `target_mdct_scale[ch]` is the reference arm's `mdct_scale` for channel
/// `ch`, and every exponent-relative lane is rescaled by the exact power of
/// two `2^(2·delta)` (Ld lanes by `−2·delta/64`). The MS lane is
/// exponent-relative in the same way (the kernel scales each channel by its
/// own block exponent, which on this path is the element-global FPE exponent),
/// so it is aligned with the same delta. Test-only.
///
/// The fourth return value carries the per-channel exponent offsets
/// (`fpe_mdct_scale - target_mdct_scale[ch]`) and the MS-lane offset. The
/// harness needs the `channel` offsets to align the per-channel persistent
/// state, and the MS offset to know where the `MAXVAL_F` cap sits in the
/// compared domain (`ms_cap_stored`), because the C overflow guard is not
/// exponent-invariant.
#[cfg(test)]
pub(crate) struct AlignedPair {
    /// Reference-exponent stored view of the left channel.
    pub(crate) left: ChannelOutput,
    /// Reference-exponent stored view of the right channel (`None` on a mono
    /// element).
    pub(crate) right: Option<ChannelOutput>,
    /// Reference-exponent stored view of the MS lane.
    pub(crate) ms: Option<MsOutput>,
    /// Per-channel exponent offsets (`fpe_mdct_scale - target_mdct_scale[ch]`).
    pub(crate) deltas: [i32; 2],
    /// MS-lane exponent offset.
    pub(crate) ms_delta: i32,
    /// Per-band stored-domain saturation of the energy lane.
    pub(crate) saturated: [Vec<Vec<bool>>; 2],
    /// Per-band stored-domain saturation of the spread lane.
    pub(crate) spread_saturated: [Vec<Vec<bool>>; 2],
    /// Per-**grouped-slot** stored-domain saturation of the energy lane (short
    /// blocks only; empty on a long frame). A group sum that reached the
    /// fraction-domain `MAXVAL_F` clamp is the clamp image in every exponent
    /// domain, so — exactly like a saturated band — it is a known-exact class
    /// the harness counts and skips rather than a value to compare.
    pub(crate) grouped_saturated: [Vec<bool>; 2],
    /// The native continuous output the FPE arm actually produced (the
    /// authoritative lane: on P2.2 the frame exponent decides how much of the
    /// physical value survives the stored projection, so a harness that only
    /// sees the aligned image cannot tell "resolved" from "below the grid").
    /// The right channel's float output is not consumed by any harness today;
    /// add it here when the first stereo harness needs it.
    pub(crate) float_left: FpeChannelOutput,
}

#[cfg(test)]
pub(crate) fn process_pair_reuse_aligned(
    left: &mut FpeChannel,
    right: Option<&mut FpeChannel>,
    lin: ChannelInput<'_>,
    rin: Option<ChannelInput<'_>>,
    tables: &FpeTables,
    ws: &mut FpeScratch,
    target_mdct_scale: [i32; 2],
    ms_target_mdct_scale: i32,
    nm1_target_scale: [i32; 2],
) -> AlignedPair {
    let (l, r, ms) = orchestrate::process_pair(left, right, lin, rin, tables, ws);
    // `None` (leave the lane alone) exactly when both holders are still on the
    // absolute `pcm_quant` initializer, which the pair test identifies without
    // a magic scale (a held lane that happens to carry the seed scale is a real
    // frame at that exponent and the two arms then differ).
    let nm1_scale = |o: &FpeChannelOutput, target: i32| -> Option<i32> {
        if o.m_nm1 == crate::aac_enc::fpe::thresholds::PRE_ECHO_SEED_SCALE
            && target == crate::aac_enc::fpe::thresholds::PRE_ECHO_SEED_SCALE
        {
            None
        } else {
            Some(o.m_nm1 - target)
        }
    };
    let align = |o: &FpeChannelOutput, target: i32, nm1_target: i32| -> ChannelOutput {
        o.to_stored_at_offset(o.repr.mdct_scale - target, nm1_scale(o, nm1_target))
    };
    let deltas = [
        l.repr.mdct_scale - target_mdct_scale[0],
        r.as_ref()
            .map(|o| o.repr.mdct_scale - target_mdct_scale[1])
            .unwrap_or(l.repr.mdct_scale - target_mdct_scale[0]),
    ];
    // The Q31 MS lane is produced *before* the element-global overflow
    // rescale, so its reference domain is `mdct_scale - tns_shift`, not the
    // final output exponent; the caller passes that value.
    let ms_delta = l.repr.mdct_scale - ms_target_mdct_scale;
    // Bands whose FPE fraction energy reaches the stored-domain full scale.
    // The stored `i32` image saturates there, so the aligned value is the
    // clamp image rather than the band's own energy: a known-exact class, not
    // a tolerance. Detected from the continuous lane (the authoritative one).
    let saturated = |o: &FpeChannelOutput| -> Vec<Vec<bool>> {
        o.energies
            .iter()
            .map(|w| w.iter().map(|&v| v >= constants::MAXVAL_F).collect())
            .collect()
    };
    // The spread lane inherits saturation from the loudest band it pulls from,
    // so it needs its own map: a band whose *spread* is the clamp image is
    // equally uninformative, even where its own energy is fine.
    let spread_saturated = |o: &FpeChannelOutput| -> Vec<Vec<bool>> {
        o.spread
            .iter()
            .map(|w| w.iter().map(|&v| v >= constants::MAXVAL_F).collect())
            .collect()
    };
    let grouped_saturated = |o: &FpeChannelOutput| -> Vec<bool> {
        o.grouped
            .as_ref()
            .map(|g| g.energies.iter().map(|&v| v >= constants::MAXVAL_F).collect())
            .unwrap_or_default()
    };
    let sat_l = saturated(&l);
    let sat_r = r.as_ref().map(saturated).unwrap_or_else(|| sat_l.clone());
    let gsat_l = grouped_saturated(&l);
    let gsat_r = r.as_ref().map(grouped_saturated).unwrap_or_else(|| gsat_l.clone());
    let spr_l = spread_saturated(&l);
    let spr_r = r.as_ref().map(spread_saturated).unwrap_or_else(|| spr_l.clone());
    let right_stored = r
        .as_ref()
        .map(|o| align(o, target_mdct_scale[1], nm1_target_scale[1]));
    let ms_stored = ms.map(|m| m.to_stored_at_offset(ms_delta));
    AlignedPair {
        left: align(&l, target_mdct_scale[0], nm1_target_scale[0]),
        right: right_stored,
        ms: ms_stored,
        deltas,
        ms_delta,
        saturated: [sat_l, sat_r],
        spread_saturated: [spr_l, spr_r],
        grouped_saturated: [gsat_l, gsat_r],
        float_left: l,
    }
}

/// Stored-view entry point: the whole float output converted in one value.
/// Test-only — the production frontend reads the float lanes directly and
/// applies [`stored_from_fraction`] where a Q31 lane is materialized.
#[cfg(test)]
pub(crate) fn process_pair_reuse(
    left: &mut FpeChannel,
    right: Option<&mut FpeChannel>,
    lin: ChannelInput<'_>,
    rin: Option<ChannelInput<'_>>,
    tables: &FpeTables,
    ws: &mut FpeScratch,
) -> (ChannelOutput, Option<ChannelOutput>, Option<MsOutput>) {
    let (l, r, ms) = orchestrate::process_pair(left, right, lin, rin, tables, ws);
    (
        l.to_stored(),
        r.map(|o| o.to_stored()),
        ms.map(|m| m.to_stored()),
    )
}
