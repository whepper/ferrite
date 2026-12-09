//! Ferrite: part of a Third-Party Modified Version of the Fraunhofer FDK AAC
//! Codec Library for Android. Modifications and Rust implementation copyright
//! © 2025–2026 Jeroen Steenvoorde. Modification notice date: 2026-11-16.
//! Package: ferrite-aac (package license FDK-AAC); see rust/NOTICE for the full license text.
//! FPE output boundary and shared-output assembly.
//!
//! **Current state (M7.2, OD-18):** [`assemble_channel`] owns the assembly
//! flow. The per-window values are §7-boundary stored ints (M3–M7.1); the
//! short-block grouping reuses the exact integer regroup
//! ([`psy::group_short_channel`]) and the exact `calc_ld_data` grouped
//! MS-Ld, and the grouped/long Ld vectors use [`psy::grouped_ld`] /
//! [`psy::grouped_ld_clamped`]. The path is bit-identical by construction
//! to [`psy::finish_channel`] (asserted by the M7.2 suite). The value
//! kernels (energies, thresholds, spreading, PCM floor, pre-echo, MS) are
//! FPE-float; the representation lane remains Q31 by design (ADR-0005).
//!
//! **M3 (FPE-3.1 + FPE-3.2):** the boundary quantization of `docs/fpe/05` §7
//! converts the f64 fraction energy `E_f` to the stored `i32`
//! `E_st = clamp(round(E_f·2^31))` at the orchestration boundary (rescale)
//! and inside the TNS recompute kernel (which writes stored ints directly).
//!
//! **M2 invariant guards (FPE-2.4, `docs/fpe/05` §8 / `04` §7):**
//! [`guard_channel_output`] checks the representation-lane and output-layout
//! invariants — non-negative `finalShift`, the grouped stride layout
//! contract (lengths == `groups·sfb_cnt`, zero stride padding), the
//! threshold-Ld floor (−33/64), and finite Ld vectors. These are
//! `debug_assert!` guards: they catch bugs during development and change
//! no release behaviour. The D-022 structural preconditions are asserted at
//! orchestration entry with the same release-active `assert!` as Q31
//! (`super::orchestrate`), since they are caller-contract violations, not
//! numerical noise (`docs/fpe/06` §6).
//!
//! **M3+ (`docs/fpe/05` §7, active per-kernel only when a float kernel
//! lands):** boundary quantization `stored_i32 =
//! clamp(round(v_f·2^31), i32::MIN, i32::MAX)` (round-to-nearest, the same
//! convention as `energy::map_spectrum_to_q31_into`), Ld vectors per the
//! `05` §6.8 guard/floor conventions, grouped vectors via integer regroup of
//! quantized per-window values (`05` §6.7), and the f64 spectrum (mutated by
//! the reused TNS) passed through unchanged. The float-value guards (finite
//! energies/thresholds/history, non-negative values, saturating clamps,
//! fraction-range) activate with the float value lane. In **FPE-3.1R1** a
//! non-finite fraction at the energy boundary is a **release-active
//! assertion** in [`fraction_to_stored`], never a silent cast. Graceful
//! `FpeError` / frame-level skip-with-note handling is intended for
//! **FPE-3.1R2** but is **not implemented yet** (`docs/fpe/04` §7, `06` §6,
//! `10` R-16). Boundary rounding/rescaling is confined to the `05` §7
//! conversion for kernels already floated; no additional quantization is
//! introduced.
//!
//! Upstream: `psy_main.cpp:1058-1076/1089-1101/1120-1128/1251-1295`
//! (`LdDataVector`, output build). Q31 mirrors (read-only):
//! `psy.rs:1299-1551` (`group_short_channel`, `finish_channel`,
//! `grouped_ld`, `grouped_ld_clamped`).

use crate::aac_enc::psy;
#[cfg(test)]
use crate::aac_enc::psy::{ChannelOutput, GroupedOutput};
use crate::aac_enc::sfb::{SfbConfig, THRESHOLD_LD_FLOOR};
use super::constants::{LD_ZERO, MAXVAL_F};
use super::thresholds::FpePreEchoState;

// ---------------------------------------------------------------------------
// Phase 2 (P2.1) — float-native psy output
// ---------------------------------------------------------------------------
//
// The FPE valuates everything in `f64` and then threw that precision away at
// the psy boundary (`fraction_to_stored`) so that `ChannelOutput`'s `i32`
// lanes could feed the Q31-era downstream. Phase 2 (issue #77, owner decision
// of 2026-12-08, option B) moves the boundary to `f64`: these types carry the
// continuous values and [`FpeChannelOutput::to_stored`] is the **single**
// conversion back to the Q31 contract, used only by the quantizer seam.
//
// Units (fixed by the P2.0 decision record §4, so that every downstream
// constant keeps its current magnitude):
//
// - energies / thresholds / spread / `nm1`: the **fraction domain** `E_f`,
//   i.e. the physical value the old `fraction_to_stored` scaled by `2^31` and
//   rounded. This is the FPE's own domain, so no precision is lost at the
//   boundary.
// - Ld lanes: **`log2(E_f)/64`**, the Q31 engine's Ld value (unchanged; the
//   stored int form is `Ld·2^31`).
//
// `to_stored()` is therefore exactly `fraction_to_stored` on every scalar
// lane, so it reproduces the pre-Phase-2 `ChannelOutput` bit for bit. That is
// asserted by the P2.1 seam test (`seam_matches_fraction_to_stored`) and by
// the whole existing differential corpus.
//
// MS lane: there is no placeholder left. `FpeMsOutput`'s `mid`/`side` are the
// kernel's continuous fraction energies (env `energy::calc_ms_energies_f_into`)
// and `FpeGroupedOutput`'s `ms_energies`/`ms_ld` are the native-`f64` regroup
// of that lane ([`regroup_ms_f_into`]) with the `05` §6.8 `log2(E)/64` convention,
// so the stereo MS lane never round-trips through a stored `i32` image on any
// frame shape. The remaining per-window lanes (energy/threshold/spread) are
// still the §7-boundary stored values the Q31 contract hands over.

/// The one representation scalar that survives Phase 2 (owner decision 1):
/// the quantizer's `mdctScale` contract.
///
/// **P2.2:** `final_shift`, `tns_shift`, `nrg_scaling` and `maxscale` are
/// deleted. They existed only to normalize stored `i32` values (`maxScale`
/// headroom, `finalShift`/`nrgScaling`/`tnsSpecShift` exponent bookkeeping)
/// and had no consumer once the value lanes are continuous `f64`. The
/// exponent itself is no longer obtained from that lane either: it is the
/// native float peak rule in [`super::energy::peak_exponent`].
#[derive(Clone, Debug, Default)]
pub(crate) struct FpeRepr {
    pub(crate) mdct_scale: i32,
}

/// Float image of one short-block grouped channel.
#[derive(Clone, Debug, Default)]
pub(crate) struct FpeGroupedOutput {
    pub(crate) energies: Vec<f64>,
    pub(crate) thresholds: Vec<f64>,
    pub(crate) spread: Vec<f64>,
    pub(crate) energy_ld: Vec<f64>,
    pub(crate) threshold_ld: Vec<f64>,
    pub(crate) offsets: Vec<i32>,
    pub(crate) min_snr: Vec<i32>,
    pub(crate) spectrum: Vec<f64>,
    pub(crate) max_sfb_per_group: usize,
    pub(crate) ms_energies: Vec<f64>,
    pub(crate) ms_ld: Vec<f64>,
}

/// Float image of the stereo MS lane.
#[derive(Clone, Debug, Default)]
pub(crate) struct FpeMsOutput {
    pub(crate) mid: Vec<Vec<f64>>,
    pub(crate) side: Vec<Vec<f64>>,
    pub(crate) mid_ld: Vec<Vec<f64>>,
    pub(crate) side_ld: Vec<Vec<f64>>,
}

/// One channel's float-native psy output (see the module note for units).
#[derive(Clone, Debug, Default)]
pub(crate) struct FpeChannelOutput {
    pub(crate) repr: FpeRepr,
    pub(crate) energies: Vec<Vec<f64>>,
    pub(crate) thresholds: Vec<Vec<f64>>,
    pub(crate) spread: Vec<Vec<f64>>,
    pub(crate) energy_ld: Vec<Vec<f64>>,
    pub(crate) nm1: Vec<f64>,
    pub(crate) m_nm1: i32,
    pub(crate) calc_pre_echo: i32,
    pub(crate) grouped: Option<FpeGroupedOutput>,
    pub(crate) threshold_ld: Option<Vec<f64>>,
    pub(crate) max_sfb_per_group: usize,
}

/// Fraction `f64` → stored `i32`: the single Phase 2 conversion back to the
/// Q31 contract, and exactly [`fraction_to_stored`] on a float lane.
pub(crate) fn stored_from_fraction(v: f64) -> i32 {
    fraction_to_stored(v)
}

#[cfg(test)]
fn stored_rows_from_fraction(rows: &[Vec<f64>]) -> Vec<Vec<i32>> {
    rows.iter()
        .map(|r| r.iter().map(|&v| stored_from_fraction(v)).collect())
        .collect()
}

/// Exact `i32` → fraction-domain `f64` for the P2.1 placeholder lanes (`2^31`
/// is a power of two, so the round trip through [`stored_from_fraction`] is
/// the identity).
#[cfg(test)]
fn fraction_from_stored(v: i32) -> f64 {
    f64::from(v) / 2_147_483_648.0
}

impl FpeMsOutput {
    /// Stored view of the MS lane at an exponent offset (`2^(2·delta)`), for
    /// cross-arm differential harnesses whose reference lane carries a
    /// different block exponent. Test-only.
    ///
    /// **Phase 2 (P2.2):** the FPE arm derives `mdct_scale` from the element
    /// peak, so the same physical MS energy lands in a different exponent
    /// domain than the Q31 reference's `finalShift` domain. This is an exact
    /// power of two (`E_f` at `m` and at `m − delta` differ by `2^(2·delta)`;
    /// Ld differs by `2·delta/64`), so the aligned view loses nothing.
    #[cfg(test)]
    pub(crate) fn to_stored_at_offset(&self, delta: i32) -> super::super::psy::MsOutput {
        let scale = pow2_exact(2 * delta);
        let ld_shift = delta as f64 * 2.0 / 64.0;
        let rows = |r: &[Vec<f64>]| -> Vec<Vec<i32>> {
            r.iter()
                .map(|w| {
                    w.iter()
                        .map(|&v| stored_from_fraction(v * scale))
                        .collect()
                })
                .collect()
        };
        super::super::psy::MsOutput {
            mid: rows(&self.mid),
            side: rows(&self.side),
            mid_ld: self.mid_ld.iter().map(|w| shifted_ld(w, ld_shift)).collect(),
            side_ld: self.side_ld.iter().map(|w| shifted_ld(w, ld_shift)).collect(),
        }
    }

    /// Stored view of the MS lane. Test-only: the production MS decision reads
    /// the float lane through per-band accessors, so no whole-lane conversion
    /// is materialized.
    #[cfg(test)]
    pub(crate) fn to_stored(&self) -> super::super::psy::MsOutput {
        let rows = |r: &[Vec<f64>]| -> Vec<Vec<i32>> {
            r.iter()
                .map(|w| w.iter().map(|&v| stored_from_fraction(v)).collect())
                .collect()
        };
        super::super::psy::MsOutput {
            mid: rows(&self.mid),
            side: rows(&self.side),
            mid_ld: self.mid_ld.clone(),
            side_ld: self.side_ld.clone(),
        }
    }
}

/// Exponent-offset image of one Ld value: an exact power-of-two step, except
/// for the `−1.0` silent sentinel, which is an **absolute** value
/// (`docs/fpe/05` §6.8) and is never shifted — the deleted
/// representation lane used to lift it by `final_shift·2/64`; P2.2 removed
/// that lift, so the sentinel must stay `−1.0` in every exponent domain.
#[cfg(test)]
fn shift_one_ld(v: f64, ld_shift: f64) -> f64 {
    if v == LD_ZERO {
        v
    } else {
        v + ld_shift
    }
}

#[cfg(test)]
fn shifted_ld(row: &[f64], ld_shift: f64) -> Vec<f64> {
    row.iter().map(|&v| shift_one_ld(v, ld_shift)).collect()
}

/// Exact `2^exp` for the small exponents of the exponent-offset alignment.
#[cfg(test)]
pub(super) fn pow2_exact(exp: i32) -> f64 {
    debug_assert!((-1022..=1023).contains(&exp), "pow2_exact exponent range");
    f64::from_bits((((exp + 1023) as u64) << 52) as u64)
}

impl FpeChannelOutput {
    /// The whole output converted into the Q31 `ChannelOutput` contract at an
    /// exponent offset (`2^(2·delta)` on every value lane), for cross-arm
    /// differential harnesses. Test-only; see
    /// [`FpeMsOutput::to_stored_at_offset`] for the rationale.
    /// `nm1_scale` is the exponent offset for the memorized pre-echo lane
    /// **only**: its domain is `m_nm1` (the exponent of the frame that wrote
    /// it), which is not the frame's `mdct_scale` on a transition or a
    /// disabled frame. `None` means "leave the lane alone" (the untouched
    /// absolute `pcm_quant` initializer).
    #[cfg(test)]
    pub(crate) fn to_stored_at_offset(
        &self,
        delta: i32,
        nm1_scale: Option<i32>,
    ) -> ChannelOutput {
        let scale = pow2_exact(2 * delta);
        let ld_shift = delta as f64 * 2.0 / 64.0;
        let rows = |r: &[Vec<f64>]| -> Vec<Vec<i32>> {
            r.iter()
                .map(|w| {
                    w.iter()
                        .map(|&v| stored_from_fraction(v * scale))
                        .collect()
                })
                .collect()
        };
        let rows_ld = |r: &[Vec<f64>]| -> Vec<Vec<f64>> {
            r.iter().map(|w| shifted_ld(w, ld_shift)).collect()
        };
        let mut out = ChannelOutput {
            mdct_scale: self.repr.mdct_scale - delta,
            energies: rows(&self.energies),
            energy_ld: rows_ld(&self.energy_ld),
            thresholds: rows(&self.thresholds),
            spread: rows(&self.spread),
            // The memorized pre-echo history is exponent-relative at `m_nm1`
            // (the exponent of the frame that *wrote* it), not at the frame's
            // `mdct_scale`, so it carries its own offset.
            nm1: match nm1_scale {
                Some(nm1_delta) if nm1_delta != 0 => self
                    .nm1
                    .iter()
                    .map(|&v| stored_from_fraction(v * pow2_exact(2 * nm1_delta)))
                    .collect(),
                _ => self.nm1.iter().map(|&v| stored_from_fraction(v)).collect(),
            },
            m_nm1: self.m_nm1 - nm1_scale.unwrap_or(0),
            calc_pre_echo: self.calc_pre_echo,
            max_sfb_per_group: self.max_sfb_per_group,
            ..Default::default()
        };
        out.grouped = self.grouped.as_ref().map(|g| GroupedOutput {
            energies: g
                .energies
                .iter()
                .map(|&v| stored_from_fraction(v * scale))
                .collect(),
            thresholds: g
                .thresholds
                .iter()
                .map(|&v| stored_from_fraction(v * scale))
                .collect(),
            spread: g
                .spread
                .iter()
                .map(|&v| stored_from_fraction(v * scale))
                .collect(),
            energy_ld: shifted_ld(&g.energy_ld, ld_shift),
            threshold_ld: shifted_ld(&g.threshold_ld, ld_shift),
            offsets: g.offsets.clone(),
            min_snr: g.min_snr.clone(),
            spectrum: g.spectrum.clone(),
            max_sfb_per_group: g.max_sfb_per_group,
            ms_energies: g
                .ms_energies
                .iter()
                .map(|&v| stored_from_fraction(v * scale))
                .collect(),
            ms_ld: g
                .ms_ld
                .iter()
                .map(|&v| stored_from_fraction(shift_one_ld(v, ld_shift)))
                .collect(),
        });
        out.threshold_ld = self.threshold_ld.as_ref().map(|v| shifted_ld(v, ld_shift));
        out
    }

    /// The whole output converted back to the Q31 `ChannelOutput` contract in
    /// one value. Test-only: the production frontend reads the float lanes and
    /// applies [`stored_from_fraction`] per materialized lane, so this exists
    /// to keep the assembly suites' comparison target (`psy::finish_channel`)
    /// reachable.
    #[cfg(test)]
    pub(crate) fn to_stored(&self) -> ChannelOutput {
        // P2.2: the deleted representation fields keep their `ChannelOutput`
        // defaults (`final_shift`/`tns_shift`/`nrg_scaling` = 0, empty
        // `maxscale`). This view exists only so the assembly suites can keep
        // a comparison target; the representation-parity suites are gated to
        // the Q31 arm (`Phase2-float-boundary-decision-2026-12-08.md` §7).
        let mut out = ChannelOutput {
            mdct_scale: self.repr.mdct_scale,
            energies: stored_rows_from_fraction(&self.energies),
            energy_ld: self.energy_ld.clone(),
            thresholds: stored_rows_from_fraction(&self.thresholds),
            spread: stored_rows_from_fraction(&self.spread),
            nm1: self.nm1.iter().map(|&v| stored_from_fraction(v)).collect(),
            m_nm1: self.m_nm1,
            calc_pre_echo: self.calc_pre_echo,
            max_sfb_per_group: self.max_sfb_per_group,
            ..Default::default()
        };
        out.grouped = self.grouped.as_ref().map(|g| GroupedOutput {
            energies: g
                .energies
                .iter()
                .map(|&v| stored_from_fraction(v))
                .collect(),
            thresholds: g
                .thresholds
                .iter()
                .map(|&v| stored_from_fraction(v))
                .collect(),
            spread: g.spread.iter().map(|&v| stored_from_fraction(v)).collect(),
            energy_ld: g.energy_ld.clone(),
            threshold_ld: g.threshold_ld.clone(),
            offsets: g.offsets.clone(),
            min_snr: g.min_snr.clone(),
            spectrum: g.spectrum.clone(),
            max_sfb_per_group: g.max_sfb_per_group,
            ms_energies: g
                .ms_energies
                .iter()
                .map(|&v| stored_from_fraction(v))
                .collect(),
            ms_ld: g.ms_ld.iter().map(|&v| stored_from_fraction(v)).collect(),
        });
        out.threshold_ld = self.threshold_ld.clone();
        out
    }
}

/// Assemble one channel's output from the stored ints / f64 Ld handed in,
/// then run the invariant guards.
///
/// **M7.2 (FPE-7.2, OD-18):** the FPE module owns the assembly flow. The
/// per-window values are already §7-boundary stored ints (M3–M7.1); the
/// pre-echo readout comes from the persistent [`FpePreEchoState`] holder
/// (its memorized pre-clamp fractions quantized once here); the
/// short-block grouping **reuses the exact integer regroup**
/// ([`psy::group_short_channel`], `nrgAddSaturate` window sums, grouped
/// offsets, maxSfb, spectrum interleave) for the energy/threshold/spread
/// lanes per `05` §6.7, while the **MS lane is regrouped natively in `f64`**
/// ([`regroup_ms_f_into`]) from the kernel's continuous MS energies. The
/// grouped/long Ld vectors use the shared [`psy::grouped_ld`] /
/// [`psy::grouped_ld_clamped`] helpers. The energy/threshold/spread lanes
/// stay **bit-identical by construction** to
/// [`crate::aac_enc::psy::finish_channel`] (asserted by the M7.2 suite); the
/// grouped MS energies/Ld deliberately diverge from the integer `regroup` +
/// `calc_ld_data` pair by the float-sum/log class (see the M7.2 suite's
/// documented envelope).
#[allow(clippy::too_many_arguments)]
/// Step 3a: the owned `assemble_channel_f` wrapper was removed; all
/// callers use `assemble_channel_f_into` with pooled storage (identical values).

/// Refill a `Vec<Vec<f64>>` lane in place (`clear` + `extend` per row).
/// Step 3: the window count is preserved through `spare` instead of
/// truncating (which dropped the inner allocations on every
/// long↔short transition). Bit-identical values.
fn refill_rows(dst: &mut Vec<Vec<f64>>, src: &[Vec<f64>], spare: &mut Vec<Vec<f64>>) {
    psy::resize_windows(dst, spare, src.len());
    for (d, s) in dst.iter_mut().zip(src.iter()) {
        d.clear();
        d.extend_from_slice(s);
    }
}

/// Step 3a in-place variant of [`assemble_channel_f`]: fills `out` via the
/// pooled buffers above instead of returning a fresh owned value.
/// Bit-identical (same reads, same writes, same order; `guard_channel_output`
/// unchanged).
///
/// The stored value lanes are unused (see `assemble_channel_f` note); only
/// `thr` is read on the long path. `grouped`/`threshold_ld` are handled with
/// take-and-refill so steady-state long runs and steady-state short runs each
/// reuse after the first growth; only a long↔short transition reallocates the
/// lane that appears/disappears (rare, amortized).
#[allow(clippy::too_many_arguments)]
pub(super) fn assemble_channel_f_into(
    preecho: &FpePreEchoState,
    thr: &[Vec<i32>],
    eld_true: &[Vec<f64>],
    en_f: &[Vec<f64>],
    thr_f: &[Vec<f64>],
    spread_f: &[Vec<f64>],
    spectrum: &[f64],
    conf: &SfbConfig,
    short_ch: bool,
    active: usize,
    mdct_scale: i32,
    grouping: (u8, [u8; 4]),
    ms_f: &[Vec<f64>],
    min_snr_in: &[i32],
    out: &mut FpeChannelOutput,
    spare_rows: &mut Vec<Vec<f64>>,
    grouped_spare: &mut Option<FpeGroupedOutput>,
    tld_spare: &mut Vec<f64>,
) {
    out.repr = FpeRepr { mdct_scale };
    refill_rows(&mut out.energies, en_f, spare_rows);
    refill_rows(&mut out.thresholds, thr_f, spare_rows);
    refill_rows(&mut out.spread, spread_f, spare_rows);
    refill_rows(&mut out.energy_ld, eld_true, spare_rows);
    out.nm1.clear();
    out.nm1.extend_from_slice(&preecho.prev_f()[..active]);
    out.m_nm1 = preecho.prev_scale();
    out.calc_pre_echo = i32::from(preecho.is_enabled());
    if short_ch {
        let (no_groups, lens) = grouping;
        // Reuse the previous grouped value if present, else the stashed
        // one from the last short run, else start empty (no alloc until
        // the first `resize` inside the `_into` regroups).
        let mut g = out
            .grouped
            .take()
            .or_else(|| grouped_spare.take())
            .unwrap_or_default();
        psy::group_short_channel_shape_only_into(
            spectrum,
            min_snr_in,
            conf,
            no_groups as usize,
            &lens,
            &mut g.min_snr,
            &mut g.offsets,
            &mut g.max_sfb_per_group,
            &mut g.spectrum,
        );
        regroup_rows_f_into(en_f, conf, active, no_groups as usize, &lens, &mut g.energies);
        regroup_rows_f_into(thr_f, conf, active, no_groups as usize, &lens, &mut g.thresholds);
        regroup_rows_f_into(spread_f, conf, active, no_groups as usize, &lens, &mut g.spread);
        regroup_ld_f_into(&g.energies, false, &mut g.energy_ld);
        regroup_ld_f_into(&g.thresholds, true, &mut g.threshold_ld);
        regroup_ms_f_into(
            ms_f,
            conf,
            active,
            no_groups as usize,
            &lens,
            &mut g.ms_energies,
            &mut g.ms_ld,
        );
        out.max_sfb_per_group = g.max_sfb_per_group;
        out.grouped = Some(g);
        // Short frames carry no per-channel `threshold_ld` (grouped
        // only); stash its allocation for the next long frame.
        if let Some(v) = out.threshold_ld.take() {
            *tld_spare = v;
        }
    } else {
        // Long maxSfbPerGroup from top non-zero line (psy_main:1092-1101).
        // Step 3a: no `Vec<usize>` temp — index the `&[u16]` table directly.
        let offs = conf.offsets();
        let mut max_sfb = 0usize;
        for sfb in (0..active).rev() {
            let mut found = false;
            for line in (offs[sfb] as usize..offs[sfb + 1] as usize).rev() {
                if spectrum[line] != 0.0 {
                    found = true;
                    break;
                }
            }
            if found {
                max_sfb = sfb + 1;
                break;
            }
        }
        // floor at min(5, active) (C: max(fixMin(5,active), found)).
        max_sfb = max_sfb.max(5.min(active));
        out.max_sfb_per_group = max_sfb;
        // Long frames carry no `grouped` output; stash it for the next
        // short frame instead of dropping its allocations.
        if out.grouped.is_some() {
            *grouped_spare = out.grouped.take();
        }
        let tld = out
            .threshold_ld
            .get_or_insert_with(|| std::mem::take(tld_spare));
        psy::grouped_ld_clamped_into(&thr[0], tld);
    }
    // Invariant guards stay active; they read the float lanes through the same
    // seam the quantizer will use, so their meaning is unchanged.
    guard_channel_output(out, conf, short_ch, active, grouping);
}
/// Native-`f64` short-block regroup of one continuous value lane (`05`
/// §6.7, `grp_data.cpp:118-264`): the group's window values summed in the
/// fraction domain, in the same `no_of_groups · sfb_cnt` flat layout as
/// [`psy::group_short_channel`] with the stride padding left at zero.
///
/// The per-slot cap mirrors the Q31 kernel's `nrgAddSaturate`, which saturates
/// the running sum at `MAXVAL_DBL`'s fraction image. Accumulating continuously
/// and capping once per slot is the same law the integer kernel implements,
/// minus the projection error of its operands — which is the whole point:
/// under the P2.2 exponent rule the stored image is a projection onto the
/// frame's own grid, so summing images would sum per-window rounding.
///
/// Fills `out` via `clear` + `resize` (Step 3a pooling).
fn regroup_rows_f_into(
    rows: &[Vec<f64>],
    conf: &SfbConfig,
    active: usize,
    no_of_groups: usize,
    group_len: &[u8; 4],
    out: &mut Vec<f64>,
) {
    let sfb_cnt = conf.sfb_count();
    out.clear();
    out.resize(no_of_groups * sfb_cnt, 0.0f64);
    let mut wnd = 0usize;
    let mut i = 0usize;
    for grp in 0..no_of_groups {
        let gl = group_len[grp] as usize;
        for sfb in 0..active {
            let mut acc = 0.0f64;
            for j in 0..gl {
                acc = (acc + rows[wnd + j][sfb]).min(MAXVAL_F);
            }
            out[i] = acc;
            i += 1;
        }
        i += sfb_cnt - active;
        wnd += gl;
    }
}

/// Ld image of a grouped lane into `out` (`05` §6.8): `log2(E_f)/64` with
/// the `−1.0` sentinel for non-positive energy, and the `-33/64` floor on
/// the threshold lane (`psy_main.cpp:1071-1075`). Exactly
/// [`psy::grouped_ld`] / [`psy::grouped_ld_clamped`] with the fraction value
/// in place of its stored image (Step 3a pooling: `clear` + `extend`).
fn regroup_ld_f_into(values: &[f64], threshold: bool, out: &mut Vec<f64>) {
    out.clear();
    out.reserve(values.len());
    for &v in values {
        let ld = crate::aac_enc::sfb::ld_data(v);
        out.push(if threshold { ld.max(THRESHOLD_LD_FLOOR) } else { ld });
    }
}

/// Native-`f64` short-block regroup of the MS lane into `energies`/`ld`
/// (`05` §6.7, `grp_data.cpp:118-264`; Step 3a pooling: `clear` + `resize`).
///
/// Mirrors the integer `regroup` inside [`psy::group_short_channel`] — one
/// stride slot per `(group, active band)`, the group's window energies summed,
/// the `no_of_groups · sfb_cnt` flat layout with stride padding left at zero —
/// but accumulates the **continuous** fraction energies, so the grouped MS
/// lane never passes through a stored `i32` image. The Ld lane is the `05`
/// §6.8 convention (`log2(E)/64`, sentinel `≤ 0 → −1.0`), matching
/// [`super::energy::calc_ms_energies_f_into`].
///
/// The per-slot cap mirrors the Q31 kernel's `nrgAddSaturate`: a group sum is
/// bounded by `MAXVAL_F` (the fraction image of `i32::MAX`).
#[allow(clippy::too_many_arguments)]
fn regroup_ms_f_into(
    ms_f: &[Vec<f64>],
    conf: &SfbConfig,
    active: usize,
    no_of_groups: usize,
    group_len: &[u8; 4],
    energies: &mut Vec<f64>,
    ld: &mut Vec<f64>,
) {
    let total_windows: usize = group_len[..no_of_groups]
        .iter()
        .map(|&g| g as usize)
        .sum();
    // Mono elements have no MS lane at all (C leaves the placeholder zero) and
    // the grouped MS lane is unused downstream there, so the zero lane is the
    // exact value rather than a fallback.
    if ms_f.len() < total_windows {
        energies.clear();
        energies.resize(no_of_groups * conf.sfb_count(), 0.0f64);
        ld.clear();
        ld.resize(no_of_groups * conf.sfb_count(), LD_ZERO);
        return;
    }
    regroup_rows_f_into(ms_f, conf, active, no_of_groups, group_len, energies);
    regroup_ld_f_into(energies, false, ld);
}

/// FPE fraction → stored `i32` boundary quantization (`docs/fpe/05` §7):
///
/// ```text
/// stored_i32 = clamp(round(v_f · 2^31), i32::MIN, i32::MAX)
/// ```
///
/// Round-to-nearest is the same convention as the Q31 integer lane's single
/// approximation point
/// ([`crate::aac_enc::energy::map_spectrum_to_q31_into`]). Energy callers
/// pass non-negative fraction values, so the upper saturation is
/// `2^31 − 1` (`MAXVAL_f`, C's `MAXVAL_DBL`); the fraction-domain
/// `MAXVAL_f` clamp and this stored-domain clamp produce the same stored
/// value (`05` §1.4 keeps them separate).
///
/// **M3 (FPE-3.1 + FPE-3.2):** active for the rescale band energies (at the
/// orchestration boundary) and the TNS recompute energies (inside the
/// recompute kernel via the same §7 function); every other value kernel
/// still passes Q31 results through unchanged.
pub(super) fn fraction_to_stored(v_f: f64) -> i32 {
    // S-4 (FPE-3.1R1): this is deliberately an ordinary `assert!`, not a
    // `debug_assert!`. A non-finite fraction is unreachable for finite
    // MDCT/PCM input (sums of squares cannot overflow f64 here), but if it
    // ever occurs it must fail loudly in release rather than silently
    // casting to zero. A frame-level error path is deferred to FPE-3.1R2;
    // the existing FPE dispatch signature returns values, not `Result`.
    assert!(
        v_f.is_finite(),
        "FPE boundary: non-finite fraction value {v_f}"
    );
    (v_f * 2_147_483_648.0)
        .round()
        .clamp(i32::MIN as f64, i32::MAX as f64) as i32
}

/// Representation-lane / output-layout invariant guards (`docs/fpe/05`
/// §8, `04` §7). `debug_assert!` only — no release behaviour change. From
/// M3 the rescale energies are float-derived (sums of squares, boundary
/// clamp) and the Ld vectors follow the §6.8 conventions, so these hold by
/// construction; the guards localize any divergence introduced by a float
/// kernel.
fn guard_channel_output(
    out: &FpeChannelOutput,
    conf: &SfbConfig,
    short_ch: bool,
    active: usize,
    grouping: (u8, [u8; 4]),
) {
    // The predicates below are the pre-Phase-2 stored-int predicates
    // (`x >= 0`, `x == 0`) applied to the float lane through the same seam
    // conversion the quantizer uses, so the guards keep their exact meaning
    // without materializing a `ChannelOutput` clone every frame.
    let stored_nonneg = |v: f64| stored_from_fraction(v) >= 0;
    let stored_zero = |v: f64| stored_from_fraction(v) == 0;

    // The representation lane is gone (P2.2): there is no `finalShift` to
    // guard, and `mdct_scale` is produced by the float peak rule, which
    // clamps at zero by construction (`energy::peak_exponent`).

    // Stored thresholds are non-negative (init/clip/spread/PCM/pre-echo all
    // preserve non-negativity). Energies are sums of squares; guard them too.
    for (w, thr) in out.thresholds.iter().enumerate() {
        for (b, &t) in thr.iter().enumerate() {
            debug_assert!(
                stored_nonneg(t),
                "FPE invariant: threshold w{w} b{b} >= 0 (got {t})"
            );
        }
    }
    for (w, en) in out.energies.iter().enumerate() {
        for (b, &e) in en.iter().enumerate() {
            debug_assert!(
                stored_nonneg(e),
                "FPE invariant: energy w{w} b{b} >= 0 (got {e})"
            );
        }
    }

    // Per-window energy Ld finite (no NaN/Inf propagation, `05` §8).
    for (w, ld) in out.energy_ld.iter().enumerate() {
        for (b, &v) in ld.iter().enumerate() {
            debug_assert!(
                v.is_finite(),
                "FPE invariant: energy_ld w{w} b{b} finite (got {v})"
            );
        }
    }

    if short_ch {
        if let Some(g) = &out.grouped {
            let sfb_cnt = conf.sfb_count();
            let no_groups = grouping.0 as usize;
            let no_sfb = no_groups * sfb_cnt;
            // Grouped stride layout contract (`psy.rs` GroupedOutput docs):
            // flat `no_of_groups * sfb_cnt`, active band `b` of group `g` at
            // `g*sfb_cnt + b`, stride padding zeros.
            debug_assert_eq!(g.energies.len(), no_sfb, "FPE grouped energies stride");
            debug_assert_eq!(g.thresholds.len(), no_sfb, "FPE grouped thresholds stride");
            debug_assert_eq!(g.spread.len(), no_sfb, "FPE grouped spread stride");
            debug_assert_eq!(g.energy_ld.len(), no_sfb, "FPE grouped energy_ld stride");
            debug_assert_eq!(
                g.threshold_ld.len(),
                no_sfb,
                "FPE grouped threshold_ld stride"
            );
            debug_assert_eq!(g.min_snr.len(), no_sfb, "FPE grouped min_snr stride");
            debug_assert_eq!(
                g.ms_energies.len(),
                no_sfb,
                "FPE grouped ms_energies stride"
            );
            debug_assert_eq!(g.ms_ld.len(), no_sfb, "FPE grouped ms_ld stride");
            debug_assert_eq!(g.offsets.len(), no_sfb + 1, "FPE grouped offsets stride");
            debug_assert_eq!(g.spectrum.len(), 1024, "FPE grouped spectrum length");
            // Stride padding bands (active..sfb_cnt) are zero, never consumed.
            // (ms_ld/energy_ld padding hold the Ld sentinel, not zero.)
            for grp in 0..no_groups {
                for b in active..sfb_cnt {
                    let i = grp * sfb_cnt + b;
                    debug_assert!(
                        stored_zero(g.energies[i]),
                        "FPE grouped energies padding {i}"
                    );
                    debug_assert!(
                        stored_zero(g.thresholds[i]),
                        "FPE grouped thresholds padding {i}"
                    );
                    debug_assert!(stored_zero(g.spread[i]), "FPE grouped spread padding {i}");
                    debug_assert!(
                        stored_zero(g.ms_energies[i]),
                        "FPE grouped ms_energies padding {i}"
                    );
                }
            }
            // Threshold-Ld floor −33/64 (`05` §6.8) and finite Ld.
            for (i, &v) in g.threshold_ld.iter().enumerate() {
                debug_assert!(
                    v >= THRESHOLD_LD_FLOOR,
                    "FPE grouped threshold_ld[{i}] floor (got {v})"
                );
                debug_assert!(
                    v.is_finite(),
                    "FPE grouped threshold_ld[{i}] finite (got {v})"
                );
            }
            for (i, &v) in g.energy_ld.iter().enumerate() {
                debug_assert!(v.is_finite(), "FPE grouped energy_ld[{i}] finite (got {v})");
            }
        }
    } else if let Some(tld) = &out.threshold_ld {
        // Long threshold-Ld floor −33/64 and finite.
        for (i, &v) in tld.iter().enumerate() {
            debug_assert!(
                v >= THRESHOLD_LD_FLOOR,
                "FPE long threshold_ld[{i}] floor (got {v})"
            );
            debug_assert!(v.is_finite(), "FPE long threshold_ld[{i}] finite (got {v})");
        }
    }
}

/// P2.1 compatibility wrapper: the stored-only assembly used by the output
/// suites. Builds the float lanes from the stored inputs (`i32 / 2^31`, exact)
/// and returns the seam view, so the comparison target
/// (`psy::finish_channel`) is unchanged. Test-only: nothing in the production
/// path calls the stored-only form any more.
#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub(super) fn assemble_channel(
    preecho: &FpePreEchoState,
    thr: &[Vec<i32>],
    en: &[Vec<i32>],
    eld_true: &[Vec<f64>],
    spread: &[Vec<i32>],
    spectrum: &[f64],
    conf: &SfbConfig,
    short_ch: bool,
    active: usize,
    mdct_scale: i32,
    grouping: (u8, [u8; 4]),
    ms: &[Vec<i32>],
    min_snr_in: &[i32],
) -> ChannelOutput {
    let as_f = |rows: &[Vec<i32>]| -> Vec<Vec<f64>> {
        rows.iter()
            .map(|r| r.iter().map(|&v| fraction_from_stored(v)).collect())
            .collect()
    };
    let (en_f, thr_f, spread_f) = (as_f(en), as_f(thr), as_f(spread));
    // The stored `ms` lane is the exact image the suites compare against; the
    // float lane the regroup consumes is its lossless `2^31` image.
    let ms_f = as_f(ms);
    // Step 3a: exercise the pooled production path (`assemble_channel_f_into`)
    // so the suites pin the same code the encoder runs.
    let mut out = FpeChannelOutput::default();
    let mut spare_rows = Vec::new();
    let mut grouped_spare = None;
    let mut tld_spare = Vec::new();
    assemble_channel_f_into(
        preecho,
        thr,
        eld_true,
        &en_f,
        &thr_f,
        &spread_f,
        spectrum,
        conf,
        short_ch,
        active,
        mdct_scale,
        grouping,
        &ms_f,
        min_snr_in,
        &mut out,
        &mut spare_rows,
        &mut grouped_spare,
        &mut tld_spare,
    );
    out.to_stored()
}

#[cfg(test)]
mod tests {
    use super::super::constants::MAXVAL_F;
    use super::*;

    const Q31: f64 = 2_147_483_648.0;
    #[test]
    fn fraction_to_stored_rounds_to_nearest() {
        // Exact half-LSB rounds away from zero (same as round-to-nearest
        // for non-negative energies); just below stays down.
        assert_eq!(fraction_to_stored(0.0), 0);
        assert_eq!(fraction_to_stored(0.5 / Q31), 1);
        assert_eq!(fraction_to_stored(1.5 / Q31), 2);
        assert_eq!(fraction_to_stored(2.5 / Q31), 3);
        assert_eq!(fraction_to_stored(0.499_999 / Q31), 0);
        assert_eq!(fraction_to_stored(1.49 / Q31), 1);
        assert_eq!(fraction_to_stored(1.51 / Q31), 2);
        // Exact integer LSBs are preserved.
        assert_eq!(fraction_to_stored(7.0 / Q31), 7);
        assert_eq!(fraction_to_stored(123_456_789.0 / Q31), 123_456_789);
    }

    #[test]
    fn fraction_to_stored_saturates_nonnegative_energies() {
        // MAXVAL_f is stored MAXVAL_DBL (2^31−1); values at/above 1.0
        // saturate at the non-negative maximum, never wrap negative.
        assert_eq!(fraction_to_stored(MAXVAL_F), i32::MAX);
        assert_eq!(fraction_to_stored(1.0), i32::MAX);
        assert_eq!(fraction_to_stored(2.0), i32::MAX);
        assert_eq!(fraction_to_stored(1.0e9), i32::MAX);
        // Sub-LSB energies round to zero.
        assert_eq!(fraction_to_stored(0.49 / Q31), 0);
    }

    #[test]
    fn fraction_to_stored_clamps_full_i32_range() {
        // General §7 contract (not used by non-negative energies): the
        // boundary clamps both ends of the i32 range.
        assert_eq!(fraction_to_stored(-1.0 / Q31), -1);
        assert_eq!(fraction_to_stored(-2.0), i32::MIN);
        assert_eq!(fraction_to_stored(i32::MIN as f64 / Q31), i32::MIN);
    }

    #[test]
    #[should_panic(expected = "non-finite fraction")]
    fn fraction_to_stored_rejects_nan() {
        // S-4 release-mode guard: ordinary assert!, active in release too.
        let _ = fraction_to_stored(f64::NAN);
    }

    #[test]
    #[should_panic(expected = "non-finite fraction")]
    fn fraction_to_stored_rejects_infinity() {
        let _ = fraction_to_stored(f64::INFINITY);
    }

    #[test]
    fn seam_matches_fraction_to_stored() {
        // Phase 2 (P2.1): the single stored seam must be exactly the boundary
        // conversion the psy applied before the float lanes existed, over the
        // whole finite range including the saturation ends and both signs.
        let cases = [
            0.0f64,
            0.5 / Q31,
            1.5 / Q31,
            2.5 / Q31,
            0.499_999 / Q31,
            12_345.0 / Q31,
            123_456_789.0 / Q31,
            i32::MAX as f64 / Q31,
            MAXVAL_F,
            1.0,
            1.0e9,
            -1.0 / Q31,
            -2.0,
            i32::MIN as f64 / Q31,
        ];
        for &v in &cases {
            assert_eq!(
                stored_from_fraction(v),
                fraction_to_stored(v),
                "seam must equal fraction_to_stored at {v}"
            );
        }
        // The seam must scale into the stored domain, not round in place: a
        // band energy of a few LSB cannot round to `i32` directly (P2.1
        // regression guard — dropping the `2^31` scale silently zeroes every
        // sub-unity energy).
        assert_eq!(stored_from_fraction(47_619_232.0 / Q31), 47_619_232);
        // The P2.1 placeholder lanes carry the stored image in the fraction
        // domain, so the seam must recover every `i32` exactly.
        for v in [0i32, 1, -1, 47_619_232, i32::MAX, i32::MIN] {
            assert_eq!(stored_from_fraction(fraction_from_stored(v)), v);
        }
    }
}
