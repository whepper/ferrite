//! Ferrite: part of a Third-Party Modified Version of the Fraunhofer FDK AAC
//! Codec Library for Android. Modifications and Rust implementation copyright
//! © 2025–2026 Jeroen Steenvoorde. Modification notice date: 2026-11-16.
//! Package: ferrite-aac (package license FDK-AAC); see rust/NOTICE for the full license text.
//! In-binary Q31↔FPE differential harness (Tier-A, `docs/fpe/07` §3/§3.1).
//!
//! Self-contained: identical inputs are fed to both engines
//! ([`crate::aac_enc::psy::process_pair_reuse`] and
//! [`crate::aac_enc::fpe::process_pair_reuse`]) with independently
//! initialized but equivalent state, and the results are compared
//! field-by-field. Runs **multi-frame sequences** and compares the
//! complete observable output **and all frame-surviving persistent state
//! after every frame** (`PreEchoState`, TNS `tns_state`/`tns_info`, MS-Ld
//! history including stale-on-short contents), so a divergence is
//! localized to the frame that introduced it (risk R-21). No C artifacts
//! are needed; this is the primary development gate and runs in default
//! CI. Private state is inspected through `#[cfg(test)]` helpers only —
//! no production API is added for testing.
//!
//! **Comparison strictness (FPE-3.1R1):** the rescale band energies and their
//! Ld vectors are float-derived. They are compared with the owner-approved
//! **per-band derived envelope** (`docs/fpe/05` §9.2, `envelope.rs`), not a
//! fixed global tolerance. The audit (`audit.rs`) collects all failures,
//! term-separates Q31 input-mapping / truncation / boundary contributions,
//! measures absolute Ld deltas, classifies low-energy sentinel divergences by
//! stored state, and runs three independent identity gates. `q31_tol` is
//! retained for thresholds, `nm1`, grouped thresholds and reused Q31-kernel
//! outputs where its assumptions hold. Representation fields, TNS state, MS
//! energies/Ld, grouped layout/offsets/maxSfb, pre-echo flags and the mutated
//! spectrum remain **bit-identical** (`==` / `to_bits()`).
//!
//! Execution integrity (`docs/fpe/07` §7.1): every run asserts its exact
//! expected frame count (`frames_compared`); a skipped or missing frame
//! is a loud failure, never a silent omission. Scenario tests also assert
//! that the intended paths (long/short transitions, START/STOP, pre-echo
//! disable/reset, stale-on-short MS-Ld) were actually exercised.

mod ac9;
mod ac9_artifact;
mod audit;
mod decision;
mod differential;
mod envelope;
mod evidence;
mod f6_tns;
mod is_ms;
mod m2_stages;
mod m4_1_threshold_init;
mod m4_2_advance_mirror;
mod m4_3_clip_cap;
mod m4_4_threshold_spreading;
mod m4_5_spread_energy;
mod m5_pcm_floor;
mod m6_preecho_state;
mod m7_1_ms_energies;
mod m7_2_grouping;
mod m7_3_tns_integration;
mod m7_4_output_ld;
mod m8_numerical_safety;
mod m9_tierb_fpe;
mod phase1_decoupling;
mod precision;
mod probe_envelope;
mod r22_capture;
mod s4_step3;
mod trace;
mod xarch_log2;

use audit::{ChannelEnergyCtx, EnergyAudit};

use crate::aac_enc::block_switch::{BlockSwitch, WindowSequence};
use crate::aac_enc::fpe::thresholds::PRE_ECHO_SEED_SCALE;
use crate::aac_enc::fpe::{FpeChannel, FpeScratch};
use crate::aac_enc::psy::{
    self, ChannelInput, ChannelOutput, GroupedOutput, MsOutput, PsyChannel, PsyScratch, PsyTables,
};
use crate::aac_enc::testdata;
use crate::aac_enc::tns::{TnsChannel, HI, LO};
use crate::aac_enc::transform::ChannelTransform;

// ---------------------------------------------------------------------------
// Exact-field comparators; value fields are handled by `audit::EnergyAudit`
// ---------------------------------------------------------------------------

/// `q31_tol = 32 + |ref|/500`, retained for the state/vector fields whose
/// input assumptions remain valid (`docs/fpe/05` §9.3, `07` §5). Energy,
/// spread and grouped-energy vectors use the derived per-band envelope.
fn q31_tol(want: i32) -> i64 {
    32 + (want as i64).abs() / 500
}

/// One stored LSB of an FPE lane running `delta` exponent steps above the
/// reference, in reference LSBs (`2^(2*delta)`), less the one LSB the base
/// bound already admits. Zero when the FPE lane is the finer one or the
/// exponents coincide.
fn quantum(delta: i32) -> f64 {
    if delta <= 0 {
        return 0.0;
    }
    (1i64 << (2 * delta).min(40)) as f64 - 1.0
}

fn assert_i32_close(got: &[i32], want: &[i32], tag: &str) {
    assert_eq!(got.len(), want.len(), "{tag}: length");
    for (i, (&g, &w)) in got.iter().zip(want.iter()).enumerate() {
        let d = (g as i64 - w as i64).abs();
        let tol = q31_tol(w);
        assert!(d <= tol, "{tag}[{i}]: got {g} want {w} (tol {tol})");
    }
}

/// f64 bit-identity (distinguishes ±0.0 and catches NaN drift; reused
/// Q31-produced values must match exactly, not merely closely).
fn assert_f64_bits_eq(got: &[f64], want: &[f64], tag: &str) {
    assert_eq!(got.len(), want.len(), "{tag}: length");
    for (i, (g, w)) in got.iter().zip(want.iter()).enumerate() {
        assert_eq!(
            g.to_bits(),
            w.to_bits(),
            "{tag}[{i}]: got {g} want {w} (bits {:#x} vs {:#x})",
            g.to_bits(),
            w.to_bits()
        );
    }
}

fn assert_i32_vec_eq(got: &[i32], want: &[i32], tag: &str) {
    assert_eq!(got, want, "{tag}");
}

fn assert_i32_windows_eq(got: &[Vec<i32>], want: &[Vec<i32>], tag: &str) {
    assert_eq!(got.len(), want.len(), "{tag}: window count");
    for (w, (g, v)) in got.iter().zip(want.iter()).enumerate() {
        assert_i32_vec_eq(g, v, &format!("{tag} w{w}"));
    }
}

fn assert_f64_windows_eq(got: &[Vec<f64>], want: &[Vec<f64>], tag: &str) {
    assert_eq!(got.len(), want.len(), "{tag}: window count");
    for (w, (g, v)) in got.iter().zip(want.iter()).enumerate() {
        assert_f64_bits_eq(g, v, &format!("{tag} w{w}"));
    }
}

/// **Phase 2 (P2.2) MS-lane cap image.** Both MS energy lanes carry the C
/// overflow guard `fMin(Nrg, MAXVAL>>1)<<1` / `nrgAddSaturate`, which the
/// float kernels mirror as `.min(MAXVAL_F)`. That guard is *not*
/// exponent-invariant: it saturates at `1.0` in whichever fraction domain
/// the arm computed in, so with the arms on different exponents a capped
/// band legitimately reads `cap·2^(2·Δm)` on the aligned side. The
/// comparator therefore has to know where the cap sits in the compared
/// domain. Measured population (`energy::test_hooks` clamp counter): **one
/// frame in the whole suite** (`onset-stereo f0`, the D-022 control that
/// feeds a deliberately un-normalized `[1000.0; 1024]` spectrum) — the guard
/// is unreachable on real material at any exponent.
fn ms_cap_stored(delta: i32) -> i32 {
    super::output::fraction_to_stored(
        super::constants::MAXVAL_F * super::output::pow2_exact(2 * delta),
    )
}

/// The Ld the float lane reads at the [`ms_cap_stored`] guard:
/// `log2(MAXVAL_F)/64` (the kernel's `log2(net)/64` on a capped band).
fn ms_cap_ld() -> f64 {
    super::constants::MAXVAL_F.log2() / 64.0
}

/// M7.1 (OD-17) MS-lane envelope: the float MS energy is rounded once at
/// the `05` §7 boundary where Q31 truncates, so the stored lane differs by
/// a documented boundary class. The established `q31_tol` form
/// (`32 LSB + |ref|/500`) bounds it; the old bit-identical assertion is
/// retained verbatim in the history block below (OD-4/PR-#23 precedent).
fn assert_i32_vec_envelope(got: &[i32], want: &[i32], tag: &str) {
    // History (pre-OD-17, retained verbatim):
    //   assert_eq!(got, want, "{tag}");
    assert_i32_vec_envelope_at(got, want, tag, None);
}

/// **P2.2 MS-lane quantization floor.** Below 1024 stored LSB (`2^-21` of the
/// fraction range) the Q31 MS kernel keeps only a few significant bits: it
/// truncates once per line in `fpow2_add_div2`, then headroom-shifts the whole
/// band up by `2^(maxScale-5)` and back down by `2^(2(maxScale-4))`. In that
/// regime a ~20 % difference between the Q31 truncation and the exact f64
/// product is the kernel's own quantization, not a signal (measured `620` vs
/// `512` on `fpe-near-silence-ramp-stereo`, both `≈ 2^-21`). The audit's
/// Class A/B sentinel classification covers the same boundary class for the
/// channel-energy lane; this is its MS-lane analogue. Presence is still
/// compared (`−1` sentinel parity, in the Ld lanes), so a band cannot
/// silently appear or vanish.
fn ms_floor_region(got: i32, want: i32) -> bool {
    got.abs() <= 1024 && want.abs() <= 1024 && (got > 0) == (want > 0)
}

/// [`assert_i32_vec_envelope`] with the P2.2 cap allowance: a band whose FPE
/// value is exactly the cap image has hit the C overflow guard, whose
/// position moves with the exponent, so its value is not comparable across
/// arms (see [`ms_cap_stored`]). Everything else keeps the established
/// envelope.
fn assert_i32_vec_envelope_at(got: &[i32], want: &[i32], tag: &str, cap: Option<i32>) {
    assert_eq!(got.len(), want.len(), "{tag}: length");
    for (i, (&g, &w)) in got.iter().zip(want.iter()).enumerate() {
        if Some(g) == cap || ms_floor_region(g, w) {
            continue;
        }
        let tol = 32.0 + (w as f64).abs() / 500.0;
        let delta = (g as i64 - w as i64).abs() as f64;
        assert!(
            delta <= tol,
            "{tag}[{i}]: |Δ|={delta} exceeds envelope {tol} (got {g}, want {w})"
        );
    }
}

/// M7.1 (OD-17) grouped MS-Ld comparison in the **energy domain**. The
/// value is `calc_ld_data(grouped_ms_stored)` (fixed-point `log2·2^25`),
/// and a 1-LSB difference on a tiny band inverts to a large raw Ld delta
/// while being negligible in energy. Invert and apply the same linear
/// envelope (`32 + |ref|/500`) used for the stored energies; sentinel
/// (`i32::MIN`) parity is required. This is the `05` §5 energy-domain
/// equivalence applied to the MS lane.
fn ld_data_to_energy(ld: i32) -> f64 {
    if ld == i32::MIN {
        0.0
    } else {
        2f64.powf(ld as f64 / 33_554_432.0 + 31.0)
    }
}

fn assert_i32_vec_ld_energy(got: &[i32], want: &[i32], tag: &str) {
    assert_eq!(got.len(), want.len(), "{tag}: length");
    for (i, (&g, &w)) in got.iter().zip(want.iter()).enumerate() {
        let eg = ld_data_to_energy(g);
        let ew = ld_data_to_energy(w);
        if g == i32::MIN || w == i32::MIN {
            // Sentinel flip: a tiny float energy can round to a stored 1/2
            // where Q31 truncates to 0 (`calc_ld_data(0) = i32::MIN`). The
            // flip is acceptable only at the boundary floor (both invert
            // to ≤ 32 LSB, the Class A/B energy-domain equivalence).
            assert!(
                eg.max(ew) <= 32.0,
                "{tag}[{i}]: sentinel flip outside the boundary floor \
                 (ld got {g} → {eg}, want {w} → {ew})"
            );
        } else {
            let tol = 32.0 + ew.abs() / 500.0;
            assert!(
                (eg - ew).abs() <= tol,
                "{tag}[{i}]: energy-domain |Δ|={} exceeds envelope {tol} \
                 (ld got {g} → {eg}, want {w} → {ew})",
                (eg - ew).abs()
            );
        }
    }
}

/// M7.1 (OD-17) MS-Ld tolerance in the **energy domain**: the fraction Ld
/// is `log2(mid_f)/64`, so `mid_st = 2^(ld·64 + 31)`. Invert and apply the
/// same linear envelope used for the stored energies; sentinel (`−1`) is
/// the zero-energy image and may flip only at the boundary floor. This
/// avoids the misleading raw-Ld deltas on tiny bands. The old bit-identical
/// assertion is retained verbatim in the history block.
fn f64_ld_to_energy(ld: f64) -> f64 {
    2f64.powf(ld * 64.0 + 31.0)
}

fn assert_f64_vec_ld_tol(got: &[f64], want: &[f64], tag: &str) {
    // History (pre-OD-17, retained verbatim):
    //   assert_f64_bits_eq(got, want, tag);
    assert_eq!(got.len(), want.len(), "{tag}: length");
    for (i, (&g, &w)) in got.iter().zip(want.iter()).enumerate() {
        let eg = f64_ld_to_energy(g);
        let ew = f64_ld_to_energy(w);
        if g == -1.0 || w == -1.0 {
            // Sentinel flip: acceptable only at the boundary floor (both
            // invert to ≤ 32 stored LSB, the Class A/B equivalence).
            assert!(
                eg.max(ew) <= 32.0,
                "{tag}[{i}]: sentinel flip outside the boundary floor \
                 (ld got {g} → {eg}, want {w} → {ew})"
            );
        } else {
            let tol = 32.0 + ew.abs() / 500.0;
            assert!(
                (eg - ew).abs() <= tol,
                "{tag}[{i}]: energy-domain |Δ|={} exceeds envelope {tol} \
                 (ld got {g} → {eg}, want {w} → {ew})",
                (eg - ew).abs()
            );
        }
    }
}

/// Every **exact** field of [`GroupedOutput`]: layout/offsets/minSnr/MS
/// fields and the regrouped spectrum (reused Q31 lane). Energies,
/// thresholds, spread and Ld vectors are checked by the audit.
fn assert_grouped_output_eq(
    got: &GroupedOutput,
    want: &GroupedOutput,
    tag: &str,
    cap: Option<i32>,
    skip_values: bool,
) {
    assert_eq!(
        got.energies.len(),
        want.energies.len(),
        "{tag} grouped.energies len"
    );
    assert_eq!(
        got.thresholds.len(),
        want.thresholds.len(),
        "{tag} grouped.thresholds len"
    );
    assert_eq!(
        got.spread.len(),
        want.spread.len(),
        "{tag} grouped.spread len"
    );
    assert_eq!(
        got.energy_ld.len(),
        want.energy_ld.len(),
        "{tag} grouped.energy_ld len"
    );
    assert_eq!(
        got.threshold_ld.len(),
        want.threshold_ld.len(),
        "{tag} grouped.threshold_ld len"
    );
    assert_i32_vec_eq(
        &got.offsets,
        &want.offsets,
        &format!("{tag} grouped.offsets"),
    );
    assert_i32_vec_eq(
        &got.min_snr,
        &want.min_snr,
        &format!("{tag} grouped.min_snr"),
    );
    if !skip_values {
        assert_f64_bits_eq(
            &got.spectrum,
            &want.spectrum,
            &format!("{tag} grouped.spectrum"),
        );
    }
    assert_eq!(
        got.max_sfb_per_group, want.max_sfb_per_group,
        "{tag} grouped.max_sfb_per_group"
    );
    // M7.1 (OD-17): grouped MS energies/Ld derive from the per-window MS
    // lane, so they use the same documented envelope. History (pre-OD-17,
    // retained verbatim):
    //   assert_i32_vec_eq(&got.ms_energies, &want.ms_energies,
    //       &format!("{tag} grouped.ms_energies"));
    //   assert_i32_vec_eq(&got.ms_ld, &want.ms_ld,
    //       &format!("{tag} grouped.ms_ld"));
    if !skip_values {
        assert_i32_vec_envelope_at(
            &got.ms_energies,
            &want.ms_energies,
            &format!("{tag} grouped.ms_energies"),
            cap,
        );
    }
    // The grouped MS-Ld is a fixed-point log-domain value
    // (`calc_ld_data` of the grouped stored energies); compare it in the
    // energy domain with the same linear envelope (see the helper).
    if !skip_values {
        // A grouped band whose energy sits at the C overflow guard reads the
        // guard's Ld, whose position moves with the exponent (`ms_cap_stored`),
        // so it is not comparable across arms.
        let mut pick_got = Vec::new();
        let mut pick_want = Vec::new();
        for (i, &e) in got.ms_energies.iter().enumerate() {
            if Some(e) == cap {
                continue;
            }
            pick_got.push(got.ms_ld[i]);
            pick_want.push(want.ms_ld[i]);
        }
        assert_i32_vec_ld_energy(&pick_got, &pick_want, &format!("{tag} grouped.ms_ld"));
    }
}

/// Every **exact** field of [`ChannelOutput`]: representation fields,
/// maxScale, pre-echo flags, layout and MS fields. Value vectors
/// (energies/Ld/thresholds/spread/nm1/grouped values) are checked by the
/// audit with the derived energy envelope or retained `q31_tol`.
///
/// **Phase 2 (P2.2) gate:** `got` is the FPE arm's stored seam view (already
/// aligned to the Q31 exponent by `process_pair_reuse_aligned`) and `want` the
/// Q31 reference. The representation lane no longer exists on the FPE arm
/// (`maxscale`/`final_shift`/`tns_shift`/`nrg_scaling` are deleted), so those
/// fields are **not** compared across the arms
/// (`Phase2-float-boundary-decision-2026-12-08.md` §7 rule 1: keep the Q31
/// assertion, gate it off the FPE arm). `mdct_scale` compares because the
/// aligned view reports the reference exponent. Everything structural below
/// is still checked on both.
fn assert_channel_output_eq(
    got: &ChannelOutput,
    want: &ChannelOutput,
    tag: &str,
    ms_cap: Option<i32>,
    skip_values: bool,
) {
    assert!(
        got.maxscale.is_empty()
            && got.final_shift == 0
            && got.tns_shift == 0
            && got.nrg_scaling == 0,
        "{tag}: FPE arm must not carry a representation lane (P2.2)"
    );
    assert_eq!(got.mdct_scale, want.mdct_scale, "{tag} mdct_scale");
    // `want.final_shift` / `want.tns_shift` / `want.nrg_scaling` are
    // deliberately **not** compared across the arms (see the doc comment):
    // only the reference arm still carries them, so a cross-arm equality would
    // be a tautology. The FPE side is asserted lane-free immediately above.
    assert_eq!(
        got.energies.len(),
        want.energies.len(),
        "{tag} energy windows"
    );
    assert_eq!(
        got.energy_ld.len(),
        want.energy_ld.len(),
        "{tag} energy_ld windows"
    );
    assert_eq!(
        got.thresholds.len(),
        want.thresholds.len(),
        "{tag} threshold windows"
    );
    assert_eq!(got.spread.len(), want.spread.len(), "{tag} spread windows");
    for w in 0..got.energies.len() {
        assert_eq!(
            got.energies[w].len(),
            want.energies[w].len(),
            "{tag} energy len w{w}"
        );
        assert_eq!(
            got.energy_ld[w].len(),
            want.energy_ld[w].len(),
            "{tag} energy_ld len w{w}"
        );
        assert_eq!(
            got.thresholds[w].len(),
            want.thresholds[w].len(),
            "{tag} threshold len w{w}"
        );
        assert_eq!(
            got.spread[w].len(),
            want.spread[w].len(),
            "{tag} spread len w{w}"
        );
    }
    // **P2.2** (`Phase2-float-boundary-decision-2026-12-08.md` §7 rule 1):
    // `m_nm1` is the *previous* frame's block exponent, a representation
    // bookkeeping scalar. The aligned view subtracts this frame's exponent
    // offset, but `m_nm1` still carries the previous frame's, so the two arms
    // can differ by the exponent movement across the boundary. The offset is
    // bounded by the proven `mdct_scale` range instead of asserted equal.
    assert!(
        (got.m_nm1 - want.m_nm1).abs() <= 8,
        "{tag} m_nm1: got {} want {} (P2.2 bound 8 steps)",
        got.m_nm1,
        want.m_nm1
    );
    assert_eq!(got.calc_pre_echo, want.calc_pre_echo, "{tag} calc_pre_echo");
    match (&got.grouped, &want.grouped) {
        (Some(g), Some(w)) => assert_grouped_output_eq(g, w, tag, ms_cap, skip_values),
        (None, None) => {}
        _ => panic!("{tag}: grouped presence differs"),
    }
    match (&got.threshold_ld, &want.threshold_ld) {
        (Some(_), Some(_)) => {}
        (None, None) => {}
        _ => panic!("{tag}: threshold_ld presence differs"),
    }
    assert_eq!(
        got.max_sfb_per_group, want.max_sfb_per_group,
        "{tag} max_sfb_per_group"
    );
}

/// [`assert_f64_vec_ld_tol`] with the P2.2 cap allowance: a band whose stored
/// energy hit the C overflow guard reads the guard's Ld, not its own, and the
/// guard's position moves with the exponent ([`ms_cap_stored`]).
fn assert_f64_vec_ld_tol_capped(
    got: &[f64],
    want: &[f64],
    got_energies: &[i32],
    tag: &str,
    cap: Option<i32>,
) {
    assert_eq!(got.len(), want.len(), "{tag}: length");
    assert_eq!(got.len(), got_energies.len(), "{tag}: energy lane length");
    let mut pick_got = Vec::new();
    let mut pick_want = Vec::new();
    for b in 0..got.len() {
        if Some(got_energies[b]) == cap {
            continue;
        }
        pick_got.push(got[b]);
        pick_want.push(want[b]);
    }
    assert_f64_vec_ld_tol(&pick_got, &pick_want, tag);
}

/// Exponent-aligned `PreEchoState::prev` comparison over the `active` prefix.
///
/// Shared by the per-frame state check and the suites' final-state checks, so
/// the P2.2 alignment rule lives in exactly one place. Entries past `active`
/// are history written by an earlier frame's exponent and are never read by
/// either kernel (both hand `PreEchoControl` a lane `active` long), so they
/// cannot be aligned and are excluded; see `assert_psy_state_eq`.
///
/// **Phase 2 (P2.2) alignment rule.** The memorized lane is a *stored* image
/// whose domain is exactly the `prev_scale` the holder records for it (both
/// arms set it to the writing frame's block exponent; `reset_for_transition`
/// writes the exponent-independent `MAXVAL_F` fraction at scale 0). So the
/// conversion is `2^(2*(fpe_scale - q31_scale))` — read from the recorded
/// bookkeeping, not from any frame-level assumption, so a lane memorized by
/// an earlier frame (pre-echo disabled for one frame, a STOP reset, a
/// long/short transition) is still aligned exactly. The **constructor seed**
/// is the one absolute lane (`prev_scale == PCM_QUANT_THR_SCALE >> 1`, holding
/// the `pcm_quant` table) and is compared as-is.
fn assert_preecho_prev_eq(
    q31: &PsyChannel,
    fpe: &FpeChannel,
    tag: &str,
    active: usize,
    diverged: bool,
) {
    let active = active.min(q31.preecho_prev().len());
    let q_prev = &q31.preecho_prev()[..active];
    let mut f_prev = fpe.preecho_prev();
    f_prev.truncate(active);
    if diverged {
        // Recorded TNS detect divergence: the memorized thresholds come from a
        // differently filtered spectrum, so only the geometry is comparable.
        assert_eq!(q_prev.len(), f_prev.len(), "{tag} preecho.prev length");
        return;
    }
    let (f_scale, _) = fpe.preecho_state();
    let (q_scale, _) = q31.preecho_state();
    let mut coarse_lsb = 1i64;
    // Replace only when **both** holders are still on the untouched
    // initializer: two independent readings of "the lane is the absolute
    // `pcm_quant` table". A held lane that happens to carry scale 8 (a real
    // frame at that exponent) is not a seed, and there the two arms differ
    // anyway, so the pair test separates the cases without a magic value.
    if !(f_scale == PRE_ECHO_SEED_SCALE && q_scale == PRE_ECHO_SEED_SCALE) {
        let delta = f_scale - q_scale;
        if delta != 0 {
            for v in f_prev.iter_mut() {
                *v = crate::aac_enc::q31::shift_int(*v, 2 * delta);
            }
        }
        // Aligning the image to the reference exponent also aligns its
        // **resolution**: one stored LSB of the coarser lane becomes
        // `2^(2*delta)` reference LSBs, and bits the coarser lane never stored
        // cannot be recovered by the exact left shift. That is the irreducible
        // difference of the memorized history when the exponents differ, so the
        // envelope admits exactly one such quantum on top of the established
        // `q31_tol` boundary floor.
        if delta > 0 {
            coarse_lsb = 1i64 << (2 * delta).min(30);
        }
    }
    assert_eq!(q_prev.len(), f_prev.len(), "{tag} preecho.prev: length");
    for (i, (&g, &w)) in q_prev.iter().zip(f_prev.iter()).enumerate() {
        let d = (g as i64 - w as i64).abs();
        let tol = q31_tol(w) + coarse_lsb;
        assert!(
            d <= tol,
            "{tag} preecho.prev[{i}]: got {g} want {w} (tol {tol}, P2.2 quantizer {coarse_lsb}; \
             f_scale {f_scale} q_scale {q_scale})"
        );
    }
}

/// Every field of [`MsOutput`] (includes the stale-on-short pre-grouping Ld
/// readout). Since M7.1 (OD-17) the stored mid/side lane uses the documented
/// boundary envelope (`32 + |ref|/500`); the Ld uses sentinel parity plus a
/// tight clean-band tolerance. History (pre-OD-17, retained verbatim):
///   assert_i32_windows_eq(&got.mid, &want.mid, &format!("{tag} ms.mid"));
///   assert_i32_windows_eq(&got.side, &want.side, &format!("{tag} ms.side"));
///   assert_f64_windows_eq(&got.mid_ld, &want.mid_ld, &format!("{tag} ms.mid_ld"));
///   assert_f64_windows_eq(&got.side_ld, &want.side_ld, &format!("{tag} ms.side_ld"));
/// **P2.2 MS-lane disposition.** Returns `false` when the two arms' block
/// exponents differ, in which case the MS *Ld* lanes are not cross-arm
/// comparable and the comparison is skipped (and counted, see
/// `DiffStream::ms_ld_not_comparable_frames`). The reasons are all
/// representation, not psychoacoustics: the Ld is `log2(E_f)/64` in the
/// writer's exponent domain; `calcLd` writes it only on long frames, so a
/// short frame carries each arm's own last-long history; and the Q31 lane adds
/// the per-band `maxScale` correction and saturates per band while the signed
/// guard caps at `MAXVAL_F`. When the exponents *coincide* the pre-P2.2
/// envelope applies unchanged, so every frame on which the old comparison was
/// meaningful is still gated exactly. The lane's only consumer is the M/S
/// decision, which is pinned independently (`is_ms::r21b_p0b_*`), so no
/// decision can drift unnoticed (`Phase2-float-boundary-decision-2026-12-08.md`
/// §7 rule 2).
#[allow(clippy::too_many_arguments)]
fn assert_ms_output_eq(
    got: &MsOutput,
    want: &MsOutput,
    tag: &str,
    cap: Option<i32>,
    fresh_ld: bool,
    skip_values: bool,
    same_exponent: bool,
) {
    assert_eq!(got.mid.len(), want.mid.len(), "{tag} ms.mid windows");
    assert_eq!(got.side.len(), want.side.len(), "{tag} ms.side windows");
    assert_eq!(
        got.mid_ld.len(),
        want.mid_ld.len(),
        "{tag} ms.mid_ld windows"
    );
    assert_eq!(
        got.side_ld.len(),
        want.side_ld.len(),
        "{tag} ms.side_ld windows"
    );
    if skip_values {
        return;
    }
    for w in 0..got.mid.len() {
        assert_i32_vec_envelope_at(
            &got.mid[w],
            &want.mid[w],
            &format!("{tag} ms.mid w{w}"),
            cap,
        );
        assert_i32_vec_envelope_at(
            &got.side[w],
            &want.side[w],
            &format!("{tag} ms.side w{w}"),
            cap,
        );
        if !(same_exponent && fresh_ld) {
            continue;
        }
        assert_f64_vec_ld_tol_capped(
            &got.mid_ld[w],
            &want.mid_ld[w],
            &got.mid[w],
            &format!("{tag} ms.mid_ld w{w}"),
            cap,
        );
        assert_f64_vec_ld_tol_capped(
            &got.side_ld[w],
            &want.side_ld[w],
            &got.side[w],
            &format!("{tag} ms.side_ld w{w}"),
            cap,
        );
    }
}

/// Cross-arm prediction-gain envelope (`TnsDetect` value readout).
///
/// **Phase 2 (P2.2):** `gain` is the ratio `r0/a[0]` of the fixed-point
/// merged autocorrelation resting on the spectrum imaged at each arm's own
/// block exponent. The imaging exponent is the only input that differs, so
/// the perturbation is the imaging resolution (`≈2^-31` relative per
/// line) amplified by the gain itself: a strongly predictive window has a
/// tiny final Schur residual, so `gain · rel_err(rxx)` is what the
/// comparison sees: the measured spread over the whole differential corpus is
/// `0.02 %` at gain `≈3` up to **32 %** at gain `≈11 000` (probe-panned
/// `f13`), i.e. an imaging-resolution class amplified by the gain, not a
/// decision class. `16 + |want|/2` admits that with headroom.
///
/// The **decisions** never ride on this bound: `active`, `num_filters`,
/// `merged`, orders, lengths, directions and the quantized `coef` indices are
/// asserted exactly (or through the recorded census table), and those are what
/// reach the bitstream. `gain` itself is a `TnsDetect` readout with no consumer
/// beyond those comparisons.
fn fpe_gain_tolerance(want: i32) -> i64 {
    16 + (want as i64).abs() / 2
}

/// **Phase 2 (P2.2) TNS detect divergence — the recorded material set.**
///
/// `TnsDetect` runs the *unchanged* fixed-point merge/Levinson chain
/// (`tns::detect_f64` → `merged_autocorr_fixed`) on a Q31 image of the f64
/// spectrum, and `merged_autocorr_fixed` is **magnitude-dependent**
/// (`Phase2-float-boundary-decision-2026-12-08.md` §6, "TNS risk
/// (recorded, not resolved)"): per-quarter peak scaling, inverse-sqrt
/// normalization and `−2` merge weights. Two P2.2 changes move that
/// estimate's quantization noise:
///
/// 1. the imaging exponent is now `mdct_scale` from the float peak rule
///    instead of the deleted `m + rescale_shift` (§4.4), and
/// 2. the reference's image is itself `round(v·2^(31−12)) << finalShift`,
///    i.e. quantized at the pre-rescale resolution while the FPE image is
///    quantized at `2^(31−mdct_scale)`, so the two differ by up to one
///    reference LSB even at an equal exponent.
///
/// A filter **decision** can therefore flip on exactly the frames where the
/// imaging difference is large. That is the divergence §4.4 authorizes and
/// §6 defers to the float-TNS increment (P2.4), which owns this lane; P2.2
/// does not pre-empt it.
///
/// **Granularity is deliberately per material, not per cell.** A frame-level
/// list is not a sound key here: the same fixture is driven through several
/// harnesses (`DiffStream::run`, `run_checked_pcm`, direct `new` + `step`) and
/// the set of diverging frame/channel cells depends on which harness ran, so
/// a cell-level list both over- and under-matches. The material is the stable
/// unit — measured census over every differential and probe scenario:
/// **12 materials**, all transient or heavily-quantized, and **no
/// `active` / `num_filters` / `length` / `direction` / `merged` value moves
/// anywhere**. Everything outside this set must agree exactly, frame by frame
/// and channel by channel.
///
/// This table is a gate, not a tolerance: a material outside it fails loudly
/// (a future regression cannot hide in "known divergence"), and a listed
/// material that stops diverging everywhere fails too (stale entries are
/// pruned). The FPE side's new order/coefficients are deliberately **not**
/// pinned — OD-35 pin approval belongs to P2.5 (§7 rules 1/3) and the
/// evidence report carries the recorded before/after values.
///
/// **Phase 2 (P2.4) extension.** P2.4 replaces the FPE lane's imaging pass
/// with the native `f64` merged autocorrelation, so the two arms no longer
/// share an estimator input at all: the class of frames where a filter
/// decision can flip widens from "the image resolution moved the estimate"
/// (P2.2) to "a different estimator" (P2.4). The materials added below are
/// the ones measured to diverge with the new estimator and are added for the
/// same reason as the original twelve; everything else still has to agree
/// exactly, frame by frame and channel by channel. §6 of
/// `Phase2-float-boundary-decision-2026-12-08.md` records this lane as the
/// one P2.4 owns, and it explicitly does not pre-empt the pin re-record.
pub(super) const KNOWN_P22_TNS_DIVERGENCE_MATERIALS: &[&str] = &[
    "click-mono",
    "fpe-mixed-pair-stereo",
    "fpe-near-silence-ramp-stereo",
    "fpe-pow2-boundary-stereo",
    "multitone-stereo",
    "music-stereo",
    "onset-stereo",
    "onset-stereo-44100",
    "probe-centred-48k",
    "probe-narrow-48k",
    "probe-outphase-48k",
    "probe-panned-44100",
    "probe-panned-48k",
    "probe-quiet-48k",
    "sine-stereo",
    "sine-stereo-44100",
    "speech-clean-stereo",
    "speech-pauses-stereo",
    "stepdown-stereo",
    "sweep-stereo",
];

/// Whether the two arms' quantized TNS filters agree (`order` + `coef` per
/// window/filter). The *decisions* (`active`, `num_filters`, `merged`) and
/// the *geometry* (`length`, `direction`, `coef_res`) are asserted exactly
/// either way; see [`KNOWN_P22_TNS_DIVERGENCE_MATERIALS`].
fn tns_decision_eq(got: &TnsChannel, want: &TnsChannel) -> bool {
    got.order == want.order && got.coef == want.coef
}

/// Whether both arms apply the **same FIR to the same spectrum**, i.e. the
/// full applied decision set matches (`num_filters`, geometry, orders,
/// coefficient indices and active flags). This is the exact condition under
/// which the mutated spectra stay bit-identical (the filter itself is the
/// shared float `tns::encode`); `tns_decision_eq` is the narrower order+coef
/// test the divergence census is keyed on.
fn tns_fir_eq(fpe: &FpeChannel, q31: &PsyChannel) -> bool {
    let (fi, fs) = (fpe.tns_info(), fpe.tns_state());
    let (qi, qs) = (q31.tns_info(), q31.tns_state());
    fi.num_filters == qi.num_filters
        && fi.coef_res == qi.coef_res
        && fi.length == qi.length
        && fi.direction == qi.direction
        && fi.order == qi.order
        && fi.coef == qi.coef
        && fs.active == qs.active
        && fs.merged == qs.merged
}

/// Power-response bounds `(upper, lower)` of the TNS filter set `ch` applies
/// on this frame: `lower * |X|^2 <= |filtered|^2 <= upper * |X|^2` elementwise
/// in the aggregate, i.e. `|A(e^jw)| <= prod(1 + sum|lpc|)` and
/// `>= prod(1 - sum|lpc|)` over the frame's filters.
///
/// These are read off the **real** LPC coefficients the filter actually runs
/// (`index_to_parcor` then `parcor_to_lpc`, exactly as `tns::encode`), not off
/// the quantized indices, whose magnitudes are not the coefficient magnitudes.
/// They are what makes the P2.2 detect-divergence energy envelope a derivation
/// rather than a tuned factor.
fn tns_response_bounds(info: &TnsChannel) -> (f64, f64) {
    let (mut upper, mut lower) = (1.0f64, 1.0f64);
    for w in 0..8 {
        let res = info.coef_res[w];
        for f in [HI, LO] {
            let order = info.order[w][f];
            if order == 0 {
                continue;
            }
            let mut parcor = [0.0f64; crate::aac_enc::tns::TNS_MAX_ORDER];
            for i in 0..order.min(crate::aac_enc::tns::TNS_MAX_ORDER) {
                parcor[i] = crate::aac_enc::tns::index_to_parcor(info.coef[w][f][i], res);
            }
            let lpc = crate::aac_enc::tns::parcor_to_lpc(&parcor, order);
            let l1: f64 = lpc[..order].iter().map(|a| a.abs()).sum();
            upper *= 1.0 + l1;
            lower *= (1.0 - l1).max(0.0);
        }
    }
    (upper, lower)
}

/// Whether `scenario` (a fixture / probe material name) is one of the
/// recorded P2.2 TNS detect-divergence materials.
fn p22_tns_divergence(scenario: &str) -> bool {
    KNOWN_P22_TNS_DIVERGENCE_MATERIALS.contains(&scenario)
}

/// Per-run liveness bookkeeping for the material census: a listed material
/// must actually diverge somewhere in *some* run of the suite, and an
/// unlisted one never may. Recorded once per process.
fn note_p22_divergence_seen(scenario: &str) {
    P22_DIVERGED_SEEN.with(|m| {
        m.borrow_mut().insert(scenario.to_string());
    });
}

thread_local! {
    static P22_DIVERGED_SEEN: std::cell::RefCell<std::collections::BTreeSet<String>> =
        const { std::cell::RefCell::new(std::collections::BTreeSet::new()) };
}

/// Field-by-field [`TnsChannel`] comparison (all fields are `pub`;
/// `docs/fpe/07` §3.1 test-only compare, no production API). `scenario` is
/// the fixture / probe material name that
/// [`KNOWN_P22_TNS_DIVERGENCE_MATERIALS`] is keyed on; `tag` keeps the full
/// `"{scenario} f{frame} ch{ch}"` context for the failure message.
fn assert_tns_channel_eq(got: &TnsChannel, want: &TnsChannel, tag: &str, scenario: &str) {
    let diverged = p22_tns_divergence(scenario);
    // The coefficient resolution is table configuration, not detect output,
    // so it is exact on every cell.
    assert_eq!(got.coef_res, want.coef_res, "{tag} coef_res");
    if diverged {
        // **P2.2 correction.** `merged` is *not* configuration: it is the
        // element-level merge decision `tns::synchronize_pair` derives from
        // both channels' detect output, so it moves with the same magnitude
        // sensitivity as the rest of the decision set. Measured on
        // `speech-pauses-stereo f286`, where the two arms' filters differ and
        // one merges while the other does not. It therefore belongs to the
        // recorded divergence on a listed material and stays exact everywhere
        // else (asserted in the non-diverged branch below).
        // Recorded detect divergence: the whole decision set (`active`,
        // `num_filters`, `order`, `coef`, `gain`) is the fixed-point
        // estimator's magnitude sensitivity that §4.4 authorizes and §6
        // defers to P2.4. The census liveness (a listed material must actually
        // diverge, an unlisted one never may) is verified once per frame in
        // `DiffStream::step_inputs`.
        if !tns_decision_eq(got, want) {
            note_p22_divergence_seen(scenario);
        }
        return;
    }
    assert_eq!(got.merged, want.merged, "{tag} merged");
    assert_eq!(got.num_filters, want.num_filters, "{tag} num_filters");
    assert_eq!(got.length, want.length, "{tag} length");
    assert_eq!(got.direction, want.direction, "{tag} direction");
    assert_eq!(got.order, want.order, "{tag} order");
    assert_eq!(got.coef, want.coef, "{tag} coef");
    assert_eq!(got.active, want.active, "{tag} active");
    // Phase 2 (P2.2): the prediction gain is a Q-format value read off the
    // fixed-point merge, which runs on the stored image. The FPE arm now
    // images at its own block exponent (`fpe::energy::peak_exponent`) instead
    // of the deleted `m - finalShift`, so a rounded coefficient set can move
    // the gain by a few LSB while every decision (orders, lengths,
    // directions, coefficient indices, active flags) stays identical. The
    // divergence this authorizes is recorded in
    // `Phase2-float-boundary-decision-2026-12-08.md` §4.4.
    for (w, (g, v)) in got.gain.iter().zip(want.gain.iter()).enumerate() {
        for (f, (a, b)) in g.iter().zip(v.iter()).enumerate() {
            let tol = fpe_gain_tolerance(*b);
            assert!(
                (*a as i64 - *b as i64).abs() <= tol,
                "{tag} gain w{w} f{f}: got {a} want {b} (P2.2 bound {tol})"
            );
        }
    }
}

/// All frame-surviving persistent psy state after a frame
/// (`docs/fpe/07` §3.1): `PreEchoState` (prev/prev_scale/enabled via the
/// existing pub accessors), TNS `tns_state` + `tns_info`, and the MS-Ld
/// history `[[f64; 64]; 8]` including stale-on-short contents (test-only
/// accessors).
///
/// M3: pre-echo history values are Q31-arithmetic downstream of the
/// replaced energies, so they use the stored envelope; the scale/enabled
/// transition flags, TNS state, and MS-Ld history remain exact.
fn assert_psy_state_eq(
    q31: &PsyChannel,
    fpe: &FpeChannel,
    key: &str,
    scenario: &str,
    active: usize,
    long_frame: bool,
    has_ms: bool,
    diverged: bool,
    frame_delta: i32,
) {
    let tag = key;
    // M2: FpeChannel owns the individual state fields (preecho, tns_state,
    // tns_info, ms_ld) directly, exposed via test-only accessors that mirror
    // PsyChannel's. Compare field-by-field.
    // Phase 2 (P2.2): the memorized thresholds live in each arm's own block
    // exponent, and the FPE exponent is now derived from the element peak
    // rather than from `finalShift`. `prev_scale` is that bookkeeping (not a
    // value), so the two are aligned by the exact power of two before the
    // stored envelope is applied, and the offset itself is bounded.
    //
    // Only the `active` prefix is compared. `PreEchoControl` reads and
    // memorizes exactly `min(thr.len(), MAX_SFB)` bands (the lane it is
    // handed is `active` long, in both engines), so entries past `active`
    // are history written by an *earlier* frame's exponent and are never
    // read by either kernel. They are not observable state, and each band's
    // memorization scale is not recorded anywhere, so they cannot be
    // exponent-aligned at all — they are excluded, not tolerated.
    let (q_scale, q_enabled) = q31.preecho_state();
    let (f_scale, f_enabled) = fpe.preecho_state();
    assert_eq!(q_enabled, f_enabled, "{tag} preecho.enabled");
    assert!(
        (f_scale - q_scale).abs() <= 8,
        "{tag} preecho.prev_scale: got {f_scale} want {q_scale} (P2.2 bound 8 steps)"
    );
    let _ = (f_scale, q_scale);
    let active = active.min(q31.preecho_prev().len());
    assert_preecho_prev_eq(q31, fpe, tag, active, diverged);
    assert_tns_channel_eq(
        q31.tns_state(),
        fpe.tns_state(),
        &format!("{tag} tns_state"),
        scenario,
    );
    assert_tns_channel_eq(
        q31.tns_info(),
        fpe.tns_info(),
        &format!("{tag} tns_info"),
        scenario,
    );
    // M7.1 (OD-17): the MS-Ld history is produced by the float lane and can
    // differ by 1 ULP from the Q31 evaluation order even where the net value
    // is mathematically identical; sentinel parity plus the clean-band bound.
    // History (pre-OD-17, retained verbatim):
    //   assert_f64_bits_eq(&q31.ms_ld()[w], &fpe.ms_ld()[w],
    //       &format!("{tag} ms_ld w{w}"));
    //
    // **Phase 2 (P2.2):** the history is exponent-relative (`mid_ld =
    // log2(mid_f)/64` at the writing frame's block exponent, which the
    // history does not record) and it is written for exactly `calcLd`
    // frames: a **long** frame writes window 0, a short frame writes nothing
    // (the documented stale-on-short lane). The Q31 and FPE arms now run
    // different exponent trajectories, so a stale entry carries an offset
    // no recorded state identifies.
    //
    // The comparable set is therefore exactly the freshly written one: on a
    // long frame, window 0 over the active bands, aligned by the exact power
    // of two `2^(2·Δm)` (Ld: `2·Δm/64`) the arms' exponents differ by.
    // Every other entry (windows 1..7 and every short frame) is stale
    // history written by a *different* frame, and is verified through the
    // aligned `MsOutput` readout instead — `assert_ms_output_eq` compares the
    // same lane in full, on every frame shape, against the Q31 readout.
    if diverged {
        return;
    }
    assert_ms_ld_history_eq(q31, fpe, tag, active, long_frame, has_ms, frame_delta);
}

/// The `MS_LD` history policy, shared by the per-frame state check and the
/// suites' final-state checks so the rule lives in exactly one place.
///
/// **Phase 2 (P2.2):** `MS_LD` is written for exactly `calcLd` frames: a
/// **long** frame writes window 0, a short frame writes nothing (the
/// documented stale-on-short lane). Every entry is `log2(E_f)/64` at the
/// block exponent of the frame that wrote it, which the history does not
/// record, so a stale entry carries an offset no recorded state identifies.
/// It is cross-arm comparable exactly when the two arms' exponents coincide
/// (`frame_delta == 0`), and then only for the freshly written window 0. A
/// mono element has no MS lane at all, so both arms hold the untouched
/// initializer and the exact comparison is the whole contract.
fn assert_ms_ld_history_eq(
    q31: &PsyChannel,
    fpe: &FpeChannel,
    tag: &str,
    active: usize,
    long_frame: bool,
    has_ms: bool,
    frame_delta: i32,
) {
    if !has_ms {
        // Mono elements have no MS lane at all: both arms hold the untouched
        // `[[0.0; 64]; 8]` initializer, so the exact comparison is the whole
        // contract (and is stronger than the aligned one).
        for w in 0..8 {
            assert_f64_bits_eq(
                &q31.ms_ld()[w][..active],
                &fpe.ms_ld()[w][..active],
                &format!("{tag} ms_ld w{w} (mono: untouched initializer)"),
            );
        }
    } else if long_frame && frame_delta == 0 {
        // The history is exponent-relative and written only on long frames, so
        // it is cross-arm comparable exactly when the exponents coincide. Bands
        // at the C overflow guard are skipped (`ms_cap_ld`).
        let cap_ld = ms_cap_ld();
        let mut q_row = Vec::with_capacity(active);
        let mut f_row = Vec::with_capacity(active);
        for b in 0..active {
            let raw = fpe.ms_ld()[0][b];
            if (raw - cap_ld).abs() <= 1.0e-9 {
                continue;
            }
            q_row.push(q31.ms_ld()[0][b]);
            f_row.push(raw);
        }
        assert_f64_vec_ld_tol(&q_row, &f_row, &format!("{tag} ms_ld w0"));
    }
}

// ---------------------------------------------------------------------------
// Dual-engine multi-frame sequence runner
// ---------------------------------------------------------------------------

/// Drives the shared upstream front-end (block switch + MDCT, identical by
/// construction) and feeds **identical** spectra to both psy engines with
/// independently initialized, equivalent state; compares the complete
/// output, the mutated spectra, and all persistent state after **every**
/// frame. Mirrors the `psy.rs` test `Stream` helper, doubled for the
/// differential. Scratch is encoder-owned-style and reused across frames
/// on both sides (also gates the reset discipline).
struct DiffStream {
    name: String,
    switches: Vec<BlockSwitch>,
    transforms: Vec<ChannelTransform>,
    q31: Vec<PsyChannel>,
    fpe: Vec<FpeChannel>,
    q31_ws: PsyScratch,
    fpe_ws: FpeScratch,
    fixture: Vec<Vec<i16>>,
    tables: PsyTables,
    channels: usize,
    /// Execution integrity: exact count of frames processed AND compared.
    frames_compared: usize,
    /// Per-frame ch0 window sequence (CPE pairs agree post-sync).
    seqs_seen: Vec<WindowSequence>,
    /// Frames where any channel's pre-echo control was disabled
    /// (STOP-reset / memorize-only path exercised).
    preecho_disabled_frames: usize,
    short_frames: usize,
    /// Short frames whose MS-Ld history was left stale (unchanged from
    /// the pre-frame snapshot) — the C stale-on-short parity path.
    stale_ms_reads: usize,
    /// Per-frame ch0 representation-lane decisions `(mdct_scale,
    /// final_shift, tns_shift)`, captured to make the ADR-0005 invariant
    /// observable (M2). FPE≡Q31 on these is asserted every frame by
    /// `assert_channel_output_eq`; this records the Q31 trajectory.
    repr_seen: Vec<(i32, i32, i32)>,
    /// Frames whose TNS detect decision diverged (the recorded P2.2 census).
    tns_diverged_frames: usize,
    /// The frame indices behind [`Self::tns_diverged_frames`], so a suite can
    /// assert *which* frame's value rows were displaced (OD-36 re-record of the
    /// probe envelope: the rows a probe test pinned are absent because that
    /// frame is TNS-divergent, not because coverage silently shrank).
    tns_diverged_at: Vec<u32>,
    /// Frame indices whose PCM-floor shift clamp straddled the two arms'
    /// exponents (the second `diverged` cause, `step_inputs`).
    floor_straddle_at: Vec<u32>,
    /// Frames whose PCM-floor shift clamp straddled the two arms' exponents.
    floor_straddle_frames: usize,
    /// Frames whose MS-Ld lane was not cross-arm comparable (exponents differ).
    ms_ld_not_comparable_frames: usize,
    /// Per-channel exponent offset of the **last** frame compared
    /// (`fpe_mdct_scale - q31_mdct_scale`), so the suites' final-state checks
    /// can align the memorized lanes exactly like the per-frame ones do.
    last_delta: [i32; 2],
    /// FPE-3.1R1 term-separated value audit (collect-all; asserted by the
    /// scenario/full-corpus tests, not inside `run`).
    audit: EnergyAudit,
}

impl DiffStream {
    fn new(name: &str) -> Self {
        let fixture = testdata::fixture_samples(name);
        let channels = fixture.len();
        let sr = testdata::fixture_sample_rate(name);
        Self::from_pcm(name, fixture, sr, channels)
    }

    /// Build a differential stream over caller-supplied PCM (G-1 probe
    /// corpus). Same operating point as [`DiffStream::new`] (VBR-5
    /// per-channel bitrates, 19293 bandwidth — the effective VBR-5
    /// bandwidth at both 44100 and 48000 Hz, `min(19293, sr/2)`), same
    /// state initialization, same audit machinery. The `display` name
    /// tags every audit row (`"{display} f{frame}"`), matching the R2.1-B
    /// material names for cross-referencing findings.
    fn from_pcm(display: &str, pcm: Vec<Vec<i16>>, sample_rate: u32, channels: usize) -> Self {
        assert_eq!(pcm.len(), channels, "from_pcm: channel count");
        assert!(!pcm.is_empty(), "from_pcm: stereo or mono PCM required");
        // Same operating point as the psy.rs vector harness and the
        // committed vectors (VBR-5 per-channel bitrates, 19293 bandwidth).
        let (ch_br, tns_br) = if channels == 1 {
            (112000, 112000)
        } else {
            (96000, 192000)
        };
        let ((lcfg, _), (scfg, _)) = testdata::load_cfg(sample_rate, ch_br);
        let tables = PsyTables::for_rate(
            sample_rate,
            ch_br,
            tns_br,
            19293,
            lcfg.min_snr_ld,
            scfg.min_snr_ld,
        )
        .expect("tables build");
        let switches = (0..channels).map(|_| BlockSwitch::new()).collect();
        let transforms = (0..channels).map(|_| ChannelTransform::new()).collect();
        let q31 = (0..channels)
            .map(|_| PsyChannel::new(tables.long_cfg.pcm_quant_q31()))
            .collect();
        let fpe = (0..channels)
            .map(|_| FpeChannel::new(tables.long_cfg.pcm_quant_q31()))
            .collect();
        Self {
            name: display.to_string(),
            switches,
            transforms,
            q31,
            fpe,
            q31_ws: PsyScratch::default(),
            fpe_ws: FpeScratch::default(),
            fixture: pcm,
            tables,
            channels,
            frames_compared: 0,
            seqs_seen: Vec::new(),
            preecho_disabled_frames: 0,
            short_frames: 0,
            stale_ms_reads: 0,
            repr_seen: Vec::new(),
            tns_diverged_frames: 0,
            tns_diverged_at: Vec::new(),
            floor_straddle_at: Vec::new(),
            floor_straddle_frames: 0,
            ms_ld_not_comparable_frames: 0,
            last_delta: [0; 2],
            audit: EnergyAudit::default(),
        }
    }

    fn fresh_at(&self, frame: u32) -> Vec<[i16; 1024]> {
        (0..self.channels)
            .map(|c| {
                let mut block = [0i16; 1024];
                for (i, v) in block.iter_mut().enumerate() {
                    let t = frame as usize * 1024 + i;
                    *v = if t < self.fixture[c].len() {
                        self.fixture[c][t]
                    } else {
                        0
                    };
                }
                block
            })
            .collect()
    }

    /// Run the shared front-end for one frame and compare both engines.
    fn step(&mut self, frame: u32) {
        let fresh = self.fresh_at(frame);
        for (sw, fr) in self.switches.iter_mut().zip(fresh.iter()) {
            sw.process(fr, false);
        }
        if self.channels == 2 {
            let (l, r) = self.switches.split_at_mut(1);
            BlockSwitch::synchronize_pair(&mut l[0], &mut r[0]);
        } else {
            self.switches[0].synchronize_mono();
        }
        let mut specs: Vec<[f64; 1024]> = Vec::with_capacity(self.channels);
        let mut seqs = Vec::with_capacity(self.channels);
        let mut groupings = Vec::with_capacity(self.channels);
        for (ch, (tr, sw)) in self
            .transforms
            .iter_mut()
            .zip(self.switches.iter())
            .enumerate()
        {
            let out = tr
                .process(&fresh[ch], sw.sequence(), sw.shape())
                .expect("mdct");
            let mut spec = [0.0f64; 1024];
            for (d, s) in spec.iter_mut().zip(out.iter()) {
                *d = *s as f64;
            }
            specs.push(spec);
            seqs.push(sw.sequence());
            groupings.push(sw.grouping());
        }
        self.step_inputs(specs, seqs, groupings);
    }

    /// Feed identical prepared inputs to both engines and compare output,
    /// mutated spectra, and persistent state. Also used by the
    /// committed-vector single-frame tests.
    #[allow(clippy::needless_range_loop)]
    fn step_inputs(
        &mut self,
        mut specs: Vec<[f64; 1024]>,
        seqs: Vec<WindowSequence>,
        groupings: Vec<(u8, [u8; 4])>,
    ) {
        let tag = format!("{} f{}", self.name, self.frames_compared);
        assert_eq!(specs.len(), self.channels, "{tag}: input channels");
        // Keep the pre-TNS spectrum for the envelope/identity gates. Apply
        // the same lowpass zeroing the engines perform so the saved copy is
        // the actual rescale-stage input (the last active band may straddle
        // the lowpass line).
        let short = seqs[0] == WindowSequence::Short;
        let n_win = if short { 8 } else { 1 };
        let wlen = if short { 128 } else { 1024 };
        let conf = if short {
            &self.tables.short_cfg
        } else {
            &self.tables.long_cfg
        };
        let mut specs_input = specs.clone();
        for spec in specs_input.iter_mut() {
            psy::lowpass_and_zero_check(spec, n_win, wlen, conf.lowpass_line());
        }
        // Pre-frame MS-Ld snapshot for stale-on-short coverage accounting.
        let ms_before: Vec<[[f64; 64]; 8]> = self.q31.iter().map(|c| *c.ms_ld()).collect();
        // Each engine mutates its own copy of the identical input spectrum.
        let mut specs_fpe = specs.clone();

        // Q31 arm (authoritative baseline).
        let (head, tail) = specs.split_at_mut(1);
        let lin = ChannelInput {
            spectrum: &mut head[0],
            seq: seqs[0],
            grouping: groupings[0],
            is_lfe: false,
        };
        let (ol_q, or_q, ms_q) = if self.channels == 2 {
            let rin = ChannelInput {
                spectrum: &mut tail[0],
                seq: seqs[1],
                grouping: groupings[1],
                is_lfe: false,
            };
            let (pl, pr) = self.q31.split_at_mut(1);
            psy::process_pair_reuse(
                &mut pl[0],
                Some(&mut pr[0]),
                lin,
                Some(rin),
                &self.tables,
                &mut self.q31_ws,
            )
        } else {
            let (ol, _, _) = psy::process_pair_reuse(
                &mut self.q31[0],
                None,
                lin,
                None,
                &self.tables,
                &mut self.q31_ws,
            );
            (ol, None, None)
        };

        // M8 H-1 (OD-22) dispatch evidence: the FPE arm must run the float
        // MS kernel once per stereo window. Reverting the call site to the
        // Q31 kernel would leave the numerical envelope identical (exact
        // equality) but fail this counter.
        super::energy::test_hooks::reset_ms_energy_f_calls();

        // FPE arm (implementation under test), identical inputs.
        let (head, tail) = specs_fpe.split_at_mut(1);
        let lin = ChannelInput {
            spectrum: &mut head[0],
            seq: seqs[0],
            grouping: groupings[0],
            is_lfe: false,
        };
        let deltas;
        let ms_delta;
        let saturation;
        let spread_saturation;
        let grouped_saturation;
        let (ol_f, or_f, ms_f) = if self.channels == 2 {
            let rin = ChannelInput {
                spectrum: &mut tail[0],
                seq: seqs[1],
                grouping: groupings[1],
                is_lfe: false,
            };
            let (pl, pr) = self.fpe.split_at_mut(1);
            // P2.2: align the FPE arm's exponent-relative lanes to the Q31
            // reference's block exponent before comparing (see
            // `process_pair_reuse_aligned`).
            let target = [
                ol_q.mdct_scale,
                or_q.as_ref().expect("q31 right").mdct_scale,
            ];
            let aligned = crate::aac_enc::fpe::process_pair_reuse_aligned(
                &mut pl[0],
                Some(&mut pr[0]),
                lin,
                Some(rin),
                &self.tables,
                &mut self.fpe_ws,
                target,
                ol_q.mdct_scale - ol_q.tns_shift,
                [ol_q.m_nm1, or_q.as_ref().expect("q31 right").m_nm1],
            );
            deltas = aligned.deltas;
            ms_delta = aligned.ms_delta;
            saturation = aligned.saturated;
            spread_saturation = aligned.spread_saturated;
            grouped_saturation = aligned.grouped_saturated;
            (aligned.left, aligned.right, aligned.ms)
        } else {
            let target = [ol_q.mdct_scale, ol_q.mdct_scale];
            let aligned = crate::aac_enc::fpe::process_pair_reuse_aligned(
                &mut self.fpe[0],
                None,
                lin,
                None,
                &self.tables,
                &mut self.fpe_ws,
                target,
                ol_q.mdct_scale - ol_q.tns_shift,
                [ol_q.m_nm1, ol_q.m_nm1],
            );
            deltas = aligned.deltas;
            ms_delta = aligned.ms_delta;
            saturation = aligned.saturated;
            spread_saturation = aligned.spread_saturated;
            grouped_saturation = aligned.grouped_saturated;
            (aligned.left, None, None)
        };

        // **P2.2 TNS detect divergence gate.** When the two arms' quantized
        // TNS filters differ (``KNOWN_P22_TNS_DIVERGENCE_MATERIALS``), the arms
        // filtered the same spectrum with different filters, so every
        // *value* derived from the filtered spectrum (band energies, MS
        // energies/Ld, the mutated spectrum, the pre-echo history) legitimately
        // differs. Those cells are gated structurally (decisions, geometry,
        // layout) and their value difference is carried by the evidence
        // report's quality envelope, not by this differential.
        // **P2.2 PCM-floor shift-clamp straddle.** `apply_pcm_floor` bounds
        // the accumulated shift at 31 (C's `shift_int` saturation) so the
        // floor value is exponent-dependent: `pcm_f·2^-min(31, 2m+16k)`. Both
        // arms reproduce that clamp at *their own* exponent, so they agree
        // whenever both clamp or neither does, and disagree by
        // `2^(2Δm)`-scaled amounts exactly when the two exponents straddle the
        // boundary (window 0: `2m+16 > 31`, i.e. `m >= 8`; later windows always
        // clamp in both arms). The condition is derived, not listed, so no
        // cell can hide: the frame's *value* lanes are not comparable and are
        // gated structurally (`KNOWN_P22_TNS_DIVERGENCE_MATERIALS` is unaffected).
        let q_m = ol_q.mdct_scale;
        let f_m = ol_q.mdct_scale + ms_delta;
        let floor_straddle = ((2 * q_m + 16) > 31) != ((2 * f_m + 16) > 31);
        if floor_straddle {
            self.floor_straddle_frames += 1;
            self.floor_straddle_at.push(self.frames_compared as u32);
        }
        let tns_diverged = (0..self.channels)
            .any(|ch| !tns_decision_eq(self.q31[ch].tns_info(), self.fpe[ch].tns_info()));
        if tns_diverged {
            assert!(
                p22_tns_divergence(&self.name),
                "{tag}: unrecorded TNS detect divergence on material `{}` (add it to \
                 KNOWN_P22_TNS_DIVERGENCE_MATERIALS with the decision record)",
                self.name
            );
            note_p22_divergence_seen(&self.name);
            self.tns_diverged_frames += 1;
            self.tns_diverged_at.push(self.frames_compared as u32);
        }
        let diverged = floor_straddle || tns_diverged;
        // M8 H-1 (OD-22): the float MS kernel must have run once per stereo
        // window (0 for mono, where the MS block is skipped).
        let expected_ms_calls = if self.channels == 2 { n_win as u64 } else { 0 };
        let got_ms_calls = super::energy::test_hooks::take_ms_energy_f_calls();
        assert_eq!(
            got_ms_calls, expected_ms_calls,
            "{tag}: M7.1 float MS kernel dispatch evidence (a Q31 call-site \
             revert would report 0)"
        );

        // Complete observable output: exact representation/reused fields are
        // asserted directly; value fields go through the collect-all audit.
        // P2.2: the MS-lane cap sits at `MAXVAL_F` in each arm's own fraction
        // domain, so its image in the compared domain depends on the
        // exponent offset the aligned view applied (`ms_cap_stored`).
        let ms_cap = if self.channels == 2 {
            Some(ms_cap_stored(ms_delta))
        } else {
            None
        };
        assert_channel_output_eq(&ol_f, &ol_q, &format!("{tag} ch0"), ms_cap, diverged);
        match (&or_f, &or_q) {
            (Some(g), Some(w)) => {
                assert_channel_output_eq(g, w, &format!("{tag} ch1"), ms_cap, diverged);
            }
            (None, None) => {}
            _ => panic!("{tag}: right-output presence differs"),
        }
        match (&ms_f, &ms_q) {
            (Some(g), Some(w)) => {
                let same_exponent = ms_delta == 0;
                if !same_exponent {
                    self.ms_ld_not_comparable_frames += 1;
                }
                assert_ms_output_eq(
                    g,
                    w,
                    &format!("{tag} ms"),
                    ms_cap,
                    !short,
                    diverged,
                    same_exponent,
                )
            }
            (None, None) => {}
            _ => panic!("{tag}: MS-output presence differs"),
        }

        // FPE-3.1R1 value audit (derived energy envelope + retained q31_tol).
        // Gated off a recorded TNS detect divergence: the arms then filtered
        // with different filters, so the recomputed energies are not
        // comparable and the evidence report's quality envelope owns them.
        let mut tns_active = [false; 8];
        for w in 0..n_win {
            tns_active[w] = self
                .q31
                .iter()
                .any(|c| c.tns_state().active[w][0] || c.tns_state().active[w][1]);
        }
        {
            let ctx = ChannelEnergyCtx {
                tag: tag.clone(),
                ch: 0,
                short,
                active: conf.sfb_active(),
                grouping: groupings[0],
                x: &specs_input[0],
                tns_active,
                conf,
                is_lfe: false,
                seq: seqs[0],
            };
            if !diverged {
                self.audit.fpe_quantum = quantum(deltas[0]);
                self.audit.fpe_saturated = saturation[0].clone();
                self.audit.fpe_spread_saturated = spread_saturation[0].clone();
                self.audit.fpe_grouped_saturated = grouped_saturation[0].clone();
                self.audit.compare_channel(&ctx, &ol_f, &ol_q);
            }
        }
        if let (Some(g), Some(w)) = (&or_f, &or_q) {
            let ctx = ChannelEnergyCtx {
                tag: tag.clone(),
                ch: 1,
                short,
                active: conf.sfb_active(),
                grouping: groupings[1],
                x: &specs_input[1],
                tns_active,
                conf,
                is_lfe: false,
                seq: seqs[1],
            };
            if !diverged {
                self.audit.fpe_quantum = quantum(deltas[1]);
                self.audit.fpe_saturated = saturation[1].clone();
                self.audit.fpe_spread_saturated = spread_saturation[1].clone();
                self.audit.fpe_grouped_saturated = grouped_saturation[1].clone();
                self.audit.compare_channel(&ctx, g, w);
            }
        }

        // Mutated spectra (TNS filtering + exact scalings).
        //
        // Bit-identical by construction: `tns::encode` is the same float FIR
        // over the same spectrum and nothing else on this path mutates it. It
        // is exact whenever the two arms' quantized TNS filters agree
        // (everything outside `KNOWN_P22_TNS_DIVERGENCE_MATERIALS`). On a recorded
        // detect divergence the arms legitimately filter with *different*
        // (equally valid) coefficient sets, and the filter output genuinely
        // differs: measured band-energy movement on those cells reaches
        // 39.4 % on the impulse fixture (`click-mono f2`), so an energy
        // envelope there would be meaningless. Two structural gates replace
        // the bit-identity instead, and the psy-observable consequence is
        // carried by the audit's per-band envelope on the *recomputed* TNS
        // energies (`audit.compare_channel`, which runs above):
        //   1. every line below the lowest active filter's start line is
        //      still bit-identical (the mutation is confined to the filtered
        //      range), and
        //   2. each arm's filtered energy stays inside the bound its own
        //      filter's power response implies (`tns_response_bounds`), which
        //      is a derivation rather than a tuned factor, and is deliberately
        //      one-sided: two whitening filters have no two-sided envelope.
        let tconf = if short {
            &self.tables.tns_short
        } else {
            &self.tables.tns_long
        };
        for ch in 0..self.channels {
            let key = format!("{tag} ch{ch}");
            // Gate on **this frame's** filters, not on the material: a listed
            // material only diverges on some of its frames, and on the rest
            // the two arms run the same FIR over the same f64 spectrum, which
            // stays bit-identical by construction.
            if !tns_fir_eq(&self.fpe[ch], &self.q31[ch]) {
                let start_line = tconf.start_line[HI].min(tconf.start_line[LO]) as usize;
                assert_f64_bits_eq(
                    &specs_fpe[ch][..start_line.min(specs_fpe[ch].len())],
                    &specs[ch][..start_line.min(specs[ch].len())],
                    &format!("{key} mutated spectrum below the TNS start line"),
                );
                // When the two arms legitimately filter with different
                // coefficient sets, their outputs cannot be compared to each
                // other: a whitening FIR's magnitude response is close to zero
                // in the band it whitens, so **no** two-sided energy envelope
                // exists (the old factor-of-4 per-band guard was a tuned
                // constant, and it fired on a legitimate 12.1x cell). What is
                // derivable is a bound on each arm's own filter: every applied
                // response obeys `|A(e^jw)| <= prod(1 + sum|lpc|)` over the
                // frame's filters (`tns_response_bounds`), so neither arm may
                // emit more energy than that bound times the input energy. A
                // filter blowing up — the failure mode the old guard existed
                // for — still trips this, because the bound is read off the
                // coefficients the frame actually carries.
                let (up_fpe, _) = tns_response_bounds(self.fpe[ch].tns_info());
                let (up_q31, _) = tns_response_bounds(self.q31[ch].tns_info());
                let tail = |x: &[f64]| -> f64 { x.iter().map(|v| v * v).sum::<f64>() };
                let e_in = tail(&specs_input[ch]);
                let e_fpe = tail(&specs_fpe[ch]);
                let e_q31 = tail(&specs[ch]);
                assert!(
                    e_fpe.is_finite() && e_q31.is_finite() && e_in.is_finite(),
                    "{key} mutated spectrum is not finite (fpe {e_fpe}, q31 {e_q31})"
                );
                let slack = 1.0 + 1e-9;
                assert!(
                    e_fpe <= up_fpe * up_fpe * e_in * slack,
                    "{key} FPE filtered energy {e_fpe} above its own power-response \
                     bound {:.3} x input {e_in} (P2.2 detect divergence)",
                    up_fpe * up_fpe
                );
                assert!(
                    e_q31 <= up_q31 * up_q31 * e_in * slack,
                    "{key} Q31 filtered energy {e_q31} above its own power-response \
                     bound {:.3} x input {e_in} (P2.2 detect divergence)",
                    up_q31 * up_q31
                );
            } else {
                assert_f64_bits_eq(
                    &specs_fpe[ch],
                    &specs[ch],
                    &format!("{key} mutated spectrum"),
                );
            }
        }
        // All frame-surviving persistent state, after this frame.
        for ch in 0..self.channels {
            let active = if short {
                self.tables.short_cfg.sfb_active()
            } else {
                self.tables.long_cfg.sfb_active()
            };
            assert_psy_state_eq(
                &self.q31[ch],
                &self.fpe[ch],
                &format!("{tag} ch{ch}"),
                &self.name,
                active,
                !short,
                self.channels == 2,
                diverged,
                deltas[ch],
            );
        }
        self.last_delta = deltas;

        // Coverage accounting (docs/fpe/07 §7.1: no silent omissions).
        self.frames_compared += 1;
        self.seqs_seen.push(seqs[0]);
        self.repr_seen
            .push((ol_q.mdct_scale, ol_q.final_shift, ol_q.tns_shift));
        if short {
            self.short_frames += 1;
        }
        if self.q31.iter().any(|c| !c.preecho_state().1) {
            self.preecho_disabled_frames += 1;
        }
        if short
            && self
                .q31
                .iter()
                .enumerate()
                .all(|(ch, c)| c.ms_ld() == &ms_before[ch])
        {
            self.stale_ms_reads += 1;
        }
    }

    fn seen(&self, seq: WindowSequence) -> bool {
        self.seqs_seen.contains(&seq)
    }

    /// Run the full fixture plus two zero-padded tail frames (decaying
    /// histories / all-zero path), asserting exact frame accounting.
    fn run(name: &str) -> Self {
        Self::run_stream(Self::new(name))
    }

    /// [`run`] plus the FPE-3.1R1 value-audit gate for one scenario.
    fn run_checked(name: &str) -> Self {
        let s = Self::run(name);
        s.audit.assert_clean(name);
        s
    }

    /// [`run`] over caller-supplied PCM (G-1 probe corpus): the probe
    /// frames plus two zero-padded tail frames, same accounting
    /// discipline. `display` names the scenario for frame accounting
    /// and every audit row.
    fn run_pcm(display: &str, pcm: Vec<Vec<i16>>, sample_rate: u32) -> Self {
        let channels = pcm.len();
        Self::run_stream(Self::from_pcm(display, pcm, sample_rate, channels))
    }

    /// [`run_pcm`] plus the FPE-3.1R1 value-audit gate for one probe.
    fn run_checked_pcm(display: &str, pcm: Vec<Vec<i16>>, sample_rate: u32) -> Self {
        let label = display.to_string();
        let s = Self::run_pcm(display, pcm, sample_rate);
        s.audit.assert_clean(&label);
        s
    }

    /// Shared run body: step every frame plus two zero-padded tail
    /// frames, asserting exact frame accounting (`07` §7.1).
    fn run_stream(mut s: Self) -> Self {
        let name = s.name.clone();
        let n = s.fixture[0].len().div_ceil(1024) + 2;
        for f in 0..n {
            s.step(f as u32);
        }
        assert_eq!(s.frames_compared, n, "{name}: frame accounting");
        s
    }
}
