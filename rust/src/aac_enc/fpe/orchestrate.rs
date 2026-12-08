//! Ferrite: part of a Third-Party Modified Version of the Fraunhofer FDK AAC
//! Codec Library for Android. Modifications and Rust implementation copyright
//! © 2025–2026 Jeroen Steenvoorde. Modification notice date: 2026-11-16.
//! Package: ferrite-aac (package license FDK-AAC); see rust/NOTICE for the full license text.
//! FPE per-pair frame orchestration — explicit mirror of the Q31 order.
//!
//! **M2 (FPE-2.2) and M3 (FPE-3.1):** this module is a stage-by-stage mirror
//! of `psy::process_pair_reuse` (`psy.rs:509-1130`). It owns the FPE
//! processing sequence — the stage ordering, the conditional behaviour, the
//! element-global (joint-over-the-pair) representation decisions, the
//! channel-pair semantics, and the scratch reset discipline — and operates
//! on FPE-owned state ([`super::FpeChannel`]) and scratch
//! ([`super::FpeScratch`]).
//!
//! **M3 value-lane status (FPE-3.1 + FPE-3.2), M4.1 (FPE-4.1a) and M4.2
//! (A-13 seam):** the
//! rescale-stage band energies and their Ld vector are native f64
//! ([`super::energy::rescale_band_energy_into`]) in the Q31-fraction domain,
//! converted to stored `i32` at the `05` §7 boundary
//! ([`super::output::fraction_to_stored`]), and the TNS energy recompute is
//! likewise floated ([`super::energy::tns_recompute_energy_into`], `05`
//! §6.2). From M4.1 the
//! rescale-site threshold initialization is also native f64
//! ([`super::thresholds::init_threshold_f`], `T_f = E_f·C_RATIO_F`) and is
//! converted at the same §7 boundary; it no longer consumes the stored
//! energy or the Q31 `fmult`. From M4.2 (A-13 seam) the threshold-advance
//! stage runs the FPE-owned composite mirror
//! ([`super::thresholds::advance_thresholds`]) instead of the Q31
//! composite `psy::advance_thresholds`; the mirror owns the sequencing
//! and integration boundary. Since M4.3 (FPE-4.1b) the mirror's clip
//! stage is FPE-native ([`super::thresholds::clip_cap_f`]: fraction
//! restart, f64 `min`, single `05` §7 boundary round — a capped band can
//! sit one stored LSB above the Q31 arithmetic-shift floor, the
//! documented M4.3 numerical difference). **Current state (M7):** every
//! threshold value stage is FPE-float (clip, spreading, spread-energy,
//! PCM floor, pre-echo), the MS energies are float (M7.1), the grouping
//! and output assembly are FPE-owned with the exact integer regroup
//! (M7.2), and the TNS orchestration is integrated (M7.3). The Q31
//! kernels remain the selectable numerical reference for `--engine q31`.
//!
//! **Phase 1 (float-lane decoupling):** this module no longer runs a Q31
//! shadow pass. Three things changed, all value-preserving:
//!
//! 1. **No Q31 spectrum buffers.** The old path imaged both windows into
//!    `FpeScratch::q_l`/`q_r`, ran `energy::max_scale_spec_into` and
//!    `energy::check_band_energy_into` over them, then recomputed the same
//!    energies in f64. Now [`super::energy::headroom_scan_into`] and
//!    [`super::energy::band_energy_scan`] read the f64 spectrum and image
//!    each line on the fly, and the joint decisions come from FPE-owned
//!    [`super::energy::max_nrg_for_shift`] / [`super::energy::rescale_shift`]
//!    (see the "Stored domain" note in [`super::energy`]).
//! 2. **TNS is float-native.** Detection runs [`crate::aac_enc::tns::detect_f64`]
//!    on the f64 spectrum (the LPC band range is imaged into
//!    `FpeScratch::tns_q` for the exact fixed-point merge), and the
//!    encode/energy stage is this module's own loop: filter, recompute
//!    headroom, decide `shiftBits` ([`super::energy::tns_shift_bits`]),
//!    recompute energies in f64. The former
//!    `psy::tns_encode_channel` + `tns_recompute_energy_into` +
//!    `psy::overflow_rescale` mirror-then-replace triple is gone; the
//!    overflow rescale is now a pure representation shift here.
//! 3. **No per-window MS allocations** ([`super::energy::calc_ms_energies_f_into`]
//!    writes into FPE scratch).
//!
//! The value lane still never feeds back into representation decisions
//! (one-way dependency, ADR-0005). The representation **values**
//! (`maxScale`/`minSpecShift`/`maxNrg`/`finalShift`/`nrgScaling`/
//! `tnsSpecShift`/`mdctScale`) are still the exact Q31 decisions, because the
//! frontend re-images the filtered f64 spectrum to Q31 for quantization and
//! those decisions must describe that image; the Q31 lane's own buffers and
//! duplicated traversals are what this change removes.
//!
//! ## Stage correspondence (FPE ↔ Q31 `psy.rs` ↔ upstream `psy_main.cpp`)
//!
//! | FPE stage (below) | Q31 counterpart | Upstream |
//! |---|---|---|
//! | D-022 preconditions | `psy.rs:521-546` | caller contract |
//! | Per-channel config selection | `psy.rs:548-626` | `psy_main.cpp:552-629` |
//! | Lowpass + zeroSpec + initial exponents | `psy.rs:628-642` | `psy_main.cpp:584-614` |
//! | (Q31 map of both spectra — removed in Phase 1; the scans below image on the fly) | `psy.rs:644-648` | (stored ints) |
//! | Rescale: headroom + joint minSpecShift (`energy::headroom_scan_into`) | `psy.rs:650-685` | `psy_main.cpp:631-668` |
//! | Rescale: raw energies + joint maxNrg (`energy::band_energy_scan`, `max_nrg_for_shift`) | `psy.rs:687-733` | `band_nrg.cpp:140-184` |
//! | zero_elem shortcut / `rescale_shift` / thr init / repr shift | `psy.rs:734-811` | `psy_main.cpp:669-749` |
//! | TNS `detect_f64` / sync / active-OR / float encode+recompute / repr overflow shift | `psy.rs:813-963` | `psy_main.cpp:766-920` |
//! | Threshold advance — FPE-owned mirror `super::thresholds::advance_thresholds` (M4.2; from M4.3–M6 every value stage FPE-native: clip, spreading, spread-energy, PCM floor, pre-echo) | `psy.rs:965-1006` | `psy_main.cpp:922-1019` |
//! | MS energies + stale-on-short Ld history | `psy.rs:1008-1057` | `psy_main.cpp:1021-1037` |
//! | Grouping + output assembly | `psy.rs:1059-1129` | `psy_main.cpp:1039-1130` |
//!
//! Upstream counterpart: `FDKaacEnc_psyMain` (`psy_main.cpp:407-1298`);
//! Q31 mirror: `psy.rs:509-1130` (`docs/fpe/03` §2/§3).

use super::energy as fpe_energy;
use super::output;
use super::output::{FpeChannelOutput, FpeMsOutput};
use super::{FpeChannel, FpeScratch, FpeTables};
use crate::aac_enc::block_switch::WindowSequence;
use crate::aac_enc::psy::{self, ChannelInput, MDCT_SCALE_LONG, MDCT_SCALE_SHORT};
use crate::aac_enc::q31::shift_int;
use crate::aac_enc::tns;

use super::thresholds::{advance_thresholds_f, init_threshold_tonal_f};
use super::tonality;

/// Window count of a short-block sequence, the maximum any FPE per-window
/// scratch lane has to hold. Keeping the outer lane at this size means a
/// long/short alternation only ever re-runs the inner `resize` and reuses the
/// buffers instead of freeing them (the `tau_l` pattern).
const MAX_WIN: usize = 8;

/// Upper bound on the active band count ([`crate::aac_enc::sfb::MAX_SFB_BANDS`]).
/// The per-band ATH lane is sized to this once so a long/short block switch,
/// which changes `sfb_active`, never reallocates it.
const MAX_ACTIVE: usize = crate::aac_enc::sfb::MAX_SFB_BANDS;

/// Per-pair orchestration entry (called by [`super::process_pair_reuse`]).
///
/// Explicit FPE processing sequence mirroring `psy::process_pair_reuse`
/// stage-for-stage over FPE-owned state and scratch. From M3 (FPE-3.1 +
/// FPE-3.2) the rescale band energies with their Ld vector and the TNS
/// recomputed energies (long stored + Ld, short stored only) are
/// float-derived; from M4.1 (FPE-4.1a) the rescale-site thresholds are the
/// f64 `E_f·C_RATIO_F` product boundary-quantized at the §7 boundary; from
/// M4.2 (A-13 seam) the threshold-advance stage runs the FPE-owned
/// composite mirror `super::thresholds::advance_thresholds` (sequencing
/// FPE-owned); since M4.3 (FPE-4.1b) that mirror's clip stage is FPE-native
/// (`super::thresholds::clip_cap_f`, with the documented one-stored-LSB
/// rounding difference on capped bands), and since M4.4/M4.5/M5/M6 its
/// spreading, spread-energy, PCM-floor and pre-echo stages are FPE-native
/// as well — the unchanged Q31 kernels remain the selectable numerical
/// reference (FPE is the production default since OD-12, 2 December 2026).
/// **Phase 1** removed the Q31 shadow pass from this function (no shadow
/// spectra, float-native TNS, allocation-free MS energies); every
/// representation decision is still the exact Q31 value, now computed from
/// the f64 spectrum by the FPE-owned scans in [`super::energy`].
pub(super) fn process_pair(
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
    let mut right = right;
    let stereo = right.is_some();
    assert_eq!(stereo, rin.is_some(), "channel/state pairing");

    // --- D-022 robustness preconditions (ordinary assert!, active in release
    // builds), identical to `psy.rs:521-546`. Structural caller-contract
    // violations, not numerical noise (`docs/fpe/06` §6). ---
    // 1. LFE window invariant: every channel marked LFE must have an
    //    effective Long window sequence. Block switching forces LFE to
    //    Long, but pair synchronization can merge an LFE Long with a
    //    partner Short into Short; reject that for both left and right.
    assert!(
        !(lin.is_lfe && lin.seq == WindowSequence::Short),
        "D-022: LFE channel must not enter psy with an effective Short window \
         sequence (block-switch forced Long merged with partner Short)"
    );
    if let Some(rin) = rin.as_ref() {
        assert!(
            !(rin.is_lfe && rin.seq == WindowSequence::Short),
            "D-022: LFE channel must not enter psy with an effective Short window \
             sequence (block-switch forced Long merged with partner Short)"
        );
    }
    // 2. CPE sequence invariant: left and right effective window sequences
    //    must match before MS-energy cross-indexing and regrouping.
    if let Some(rin) = rin.as_ref() {
        assert_eq!(
            lin.seq, rin.seq,
            "D-022: CPE left and right window sequences must match before \
             MS-energy and regrouping"
        );
    }

    // --- Per-channel static selection (`psy.rs:548-626`). ---
    let short_l = lin.seq == WindowSequence::Short;
    let short_r = rin
        .as_ref()
        .map(|r| r.seq == WindowSequence::Short)
        .unwrap_or(false);
    // C uses isShortWindow[0] element-globally for nrgShift (psy_main:676);
    // CPE pairs always agree post-sync.
    let short_elem = short_l;
    let conf_l = if short_l {
        &tables.short_cfg
    } else {
        &tables.long_cfg
    };
    let conf_r = if short_r {
        &tables.short_cfg
    } else {
        &tables.long_cfg
    };
    let tconf_l = if short_l {
        &tables.tns_short
    } else {
        &tables.tns_long
    };
    let tconf_r = if short_r {
        &tables.tns_short
    } else {
        &tables.tns_long
    };
    let n_win_l = if short_l { 8 } else { 1 };
    // Mono elements have no right channel: zero windows keeps every
    // right-side loop (maxscale, energies, thresholds, MS) a no-op.
    let n_win_r = if stereo {
        if short_r {
            8
        } else {
            1
        }
    } else {
        0
    };
    let wlen_l = if short_l { 128 } else { 1024 };
    let wlen_r = if short_r { 128 } else { 1024 };
    let active_l = if lin.is_lfe {
        conf_l.sfb_active_lfe()
    } else {
        conf_l.sfb_active()
    };
    let lowpass_l = if lin.is_lfe {
        conf_l.lowpass_line_lfe()
    } else {
        conf_l.lowpass_line()
    };
    let (active_r, lowpass_r) = match &rin {
        Some(r) => (
            if r.is_lfe {
                conf_r.sfb_active_lfe()
            } else {
                conf_r.sfb_active()
            },
            if r.is_lfe {
                conf_r.lowpass_line_lfe()
            } else {
                conf_r.lowpass_line()
            },
        ),
        None => (0, 0),
    };
    // Copy Probe flags first (Copy types, no borrow retained), then split
    // the spectrum borrows.
    let (rseq, rlfe, rgroup) = match &rin {
        Some(r) => (r.seq, r.is_lfe, r.grouping),
        None => (WindowSequence::Long, false, (1, [1, 0, 0, 0])),
    };
    let spec_l: &mut [f64] = &mut lin.spectrum[..];
    let mut rin_opt = rin;
    let mut spec_r_opt: Option<&mut [f64]> = rin_opt.as_mut().map(|r| &mut r.spectrum[..]);

    // --- Lowpass + zeroSpec + initial exponents (`psy.rs:628-642`). ---
    let zero_l = psy::lowpass_and_zero_check(spec_l, n_win_l, wlen_l, lowpass_l);
    let zero_r = spec_r_opt
        .as_deref_mut()
        .map(|s| psy::lowpass_and_zero_check(s, n_win_r, wlen_r, lowpass_r));
    let mut m_l = if short_l {
        MDCT_SCALE_SHORT
    } else {
        MDCT_SCALE_LONG
    };
    let mut m_r = if short_r {
        MDCT_SCALE_SHORT
    } else {
        MDCT_SCALE_LONG
    };

    // --- Rescale stage, joint over the element (`psy.rs:650-685`). ---
    // NOTE: maxScale/energies run unconditionally (zero spectra yield 30s
    // and zeros naturally); the all-zero shortcut below applies per C only
    // when the whole element is silent (mixed elements take the full path,
    // including the Ld offset on zero bands).
    //
    // Phase 1 (float-lane decoupling): the Q31 shadow spectrum is gone. The
    // headroom scan and the band-energy scan read the f64 spectrum directly
    // and image each line once on the fly (`fpe_energy::headroom_scan_into`,
    // `fpe_energy::band_energy_scan`), so `maxScale`/`minSpecShift`/`maxNrg`
    // are the exact Q31 values the frontend's Q31 quantization image implies
    // (ADR-0005) with no integer buffer and no duplicate traversal.
    ws.maxsc_l.resize(n_win_l, Vec::new());
    let mut min_spec_shift = i32::MAX;
    for w in 0..n_win_l {
        fpe_energy::headroom_scan_into(
            &spec_l[w * wlen_l..(w + 1) * wlen_l],
            m_l,
            conf_l.offsets(),
            active_l,
            &mut ws.maxsc_l[w],
        );
        for &m in ws.maxsc_l[w].iter() {
            min_spec_shift = min_spec_shift.min(m);
        }
    }
    // Right channel contributes to the global minimum (when present).
    ws.maxsc_r.resize(n_win_r, Vec::new());
    if let Some(spec_r) = spec_r_opt.as_deref() {
        for w in 0..n_win_r {
            fpe_energy::headroom_scan_into(
                &spec_r[w * wlen_r..(w + 1) * wlen_r],
                m_r,
                conf_r.offsets(),
                active_r,
                &mut ws.maxsc_r[w],
            );
            for &m in ws.maxsc_r[w].iter() {
                min_spec_shift = min_spec_shift.min(m);
            }
        }
    }

    // --- Energies (stored ints) + joint maxNrg (`psy.rs:687-733`). Log
    // energies derive from the stored values after the re-shift below. The
    // `e_*` are fully overwritten by the helpers; the `eld_*` placeholders
    // (-1.0) are read on the all-zero path, so both are reset to the exact
    // former `vec![...]` contents; inner lengths stay exactly `active_*`. ---
    ws.e_l.resize(n_win_l, Vec::new());
    ws.eld_l.resize(n_win_l, Vec::new());
    for w in 0..n_win_l {
        ws.e_l[w].clear();
        ws.e_l[w].resize(active_l, 0);
        ws.eld_l[w].clear();
        ws.eld_l[w].resize(active_l, -1.0);
    }
    // FPE-3.1 float rescale energies (fully overwritten per window in the
    // non-zero path; never read on the all-zero shortcut).
    ws.ef_l.resize(n_win_l, Vec::new());
    ws.e_r.resize(n_win_r, Vec::new());
    ws.eld_r.resize(n_win_r, Vec::new());
    for w in 0..n_win_r {
        ws.e_r[w].clear();
        ws.e_r[w].resize(active_r, 0);
        ws.eld_r[w].clear();
        ws.eld_r[w].resize(active_r, -1.0);
    }
    ws.ef_r.resize(n_win_r, Vec::new());
    // Deferred `maxNrg` operands (one per window, on the stack): the band
    // whose Ld is largest and its raw scaled sum. The selection is
    // independent of the joint `minSpecShift`, so it is resolved here and
    // only the final scale correction waits for the element-global minimum.
    let mut nrg_band_l = [(0i32, 0i32); 8];
    let mut nrg_band_r = [(0i32, 0i32); 8];
    for w in 0..n_win_l {
        nrg_band_l[w] = fpe_energy::band_energy_scan(
            &spec_l[w * wlen_l..(w + 1) * wlen_l],
            m_l,
            conf_l.offsets(),
            active_l,
            &ws.maxsc_l[w],
        );
    }
    if let Some(spec_r) = spec_r_opt.as_deref() {
        for w in 0..n_win_r {
            nrg_band_r[w] = fpe_energy::band_energy_scan(
                &spec_r[w * wlen_r..(w + 1) * wlen_r],
                m_r,
                conf_r.offsets(),
                active_r,
                &ws.maxsc_r[w],
            );
        }
    }
    let mut max_nrg = 0i32;
    for band in nrg_band_l.iter().take(n_win_l) {
        max_nrg = max_nrg.max(fpe_energy::max_nrg_for_shift(*band, min_spec_shift));
    }
    if spec_r_opt.is_some() {
        for band in nrg_band_r.iter().take(n_win_r) {
            max_nrg = max_nrg.max(fpe_energy::max_nrg_for_shift(*band, min_spec_shift));
        }
    }
    // All-zero shortcut is element-global (psy_main:732): blanks and
    // mdctScale 0 only when every channel is silent; otherwise the full
    // path runs (zero channels get natural zeros plus the Ld offset).
    let zero_elem = zero_l && (!stereo || zero_r == Some(true));
    // `t_*` initial zeros are observable on the all-zero path (they are
    // the `thresholds` outputs there), so reset to exact length+zeros.
    ws.t_l.resize(n_win_l, Vec::new());
    for w in 0..n_win_l {
        ws.t_l[w].clear();
        ws.t_l[w].resize(active_l, 0);
    }
    ws.t_r.resize(n_win_r, Vec::new());
    for w in 0..n_win_r {
        ws.t_r[w].clear();
        ws.t_r[w].resize(active_r, 0);
    }
    // P3.1 tonality lanes. Sized only when the model is enabled: the feature is
    // default-off, and sizing these unconditionally costs allocations on every
    // block-switch frame for lanes that are never read (measured: +412 allocs on
    // the m7-music fixture). Disabled ⇒ no extra memory and no extra work at all.
    if ws.tonality.enabled() {
        // Kept at the short-block maximum so a long/short alternation never
        // shrinks the outer vector and frees the inner buffers: only the inner
        // `resize` runs, and that reuses capacity. Entries past `n_win` keep
        // stale values that no reader reaches.
        ws.tau_l.resize(MAX_WIN, Vec::new());
        for lane in ws.tau_l.iter_mut().take(n_win_l) {
            lane.resize(active_l, 0.0);
        }
        ws.tau_r.resize(MAX_WIN, Vec::new());
        for lane in ws.tau_r.iter_mut().take(n_win_r) {
            lane.resize(active_r, 0.0);
        }
    }
    let final_shift = if zero_elem {
        for w in 0..n_win_l {
            ws.maxsc_l[w].clear();
            ws.maxsc_l[w].resize(active_l, 0);
            // Silent element: the float energy lane is the exact zero the
            // non-zero path would have produced (`E_f = 0`).
            ws.ef_l[w].clear();
            ws.ef_l[w].resize(active_l, 0.0);
        }
        for w in 0..n_win_r {
            ws.maxsc_r[w].clear();
            ws.maxsc_r[w].resize(active_r, 0);
            ws.ef_r[w].clear();
            ws.ef_r[w].resize(active_r, 0.0);
        }
        m_l = 0;
        m_r = 0;
        0
    } else {
        let f = fpe_energy::rescale_shift(max_nrg, min_spec_shift, short_elem, m_l);
        // Value lane (FPE-3.1): native f64 rescale band energy in the
        // fraction domain (`docs/fpe/05` §6.1). The integer raw sums above
        // feed ONLY the joint maxNrg/finalShift decision (ADR-0005); the
        // stored energy written here is the `05` §7 boundary image of the
        // float sum, and the Ld vector follows the `05` §6.8 rescale
        // conventions. The C re-shift scaffolding (`scale0` and the
        // `2(scale0−f)` right shift) cancels in the net fraction value, so
        // the float form needs only `m′ = mdctScale − finalShift`.
        // P3.1: the tonality model is constant for the encoder's lifetime and
        // copying it keeps the disjoint-field borrows of `ws` intact below.
        let tonality = ws.tonality;
        for w in 0..n_win_l {
            let win = &spec_l[w * wlen_l..(w + 1) * wlen_l];
            fpe_energy::rescale_band_energy_into(
                win,
                conf_l.offsets(),
                active_l,
                m_l,
                f,
                &ws.maxsc_l[w],
                &mut ws.ef_l[w],
                &mut ws.eld_l[w],
            );
            // P3.1 per-band tonality (ADR-0006 §2.2). Skipped entirely when the
            // model is off, so the default path is unchanged and costs nothing.
            if tonality.enabled() {
                tonality::sfm_tonality_into(win, conf_l.offsets(), active_l, &mut ws.tau_l[w]);
            }
            for b in 0..active_l {
                ws.e_l[w][b] = output::fraction_to_stored(ws.ef_l[w][b]);
                // M4.1 (FPE-4.1a): float threshold init on the native
                // fraction energy; stored only at the §7 boundary. P3.1 adds
                // the tonality gain on top (identity when the model is off).
                let tau = if tonality.enabled() {
                    ws.tau_l[w][b]
                } else {
                    0.0
                };
                ws.t_l[w][b] = output::fraction_to_stored(init_threshold_tonal_f(
                    ws.ef_l[w][b],
                    &tonality,
                    tau,
                ));
            }
        }
        if stereo {
            // Copy Probe flags / spectrum ends before the TNS block reborrows.
            let spec_r = spec_r_opt.as_deref().expect("stereo spectrum");
            let tonality = ws.tonality;
            for w in 0..n_win_r {
                let win = &spec_r[w * wlen_r..(w + 1) * wlen_r];
                fpe_energy::rescale_band_energy_into(
                    win,
                    conf_r.offsets(),
                    active_r,
                    m_r,
                    f,
                    &ws.maxsc_r[w],
                    &mut ws.ef_r[w],
                    &mut ws.eld_r[w],
                );
                // P3.1 per-band tonality, right channel.
                if tonality.enabled() {
                    tonality::sfm_tonality_into(win, conf_r.offsets(), active_r, &mut ws.tau_r[w]);
                }
                for b in 0..active_r {
                    ws.e_r[w][b] = output::fraction_to_stored(ws.ef_r[w][b]);
                    // M4.1 (FPE-4.1a): same float init, right channel; P3.1
                    // tonality gain on top (identity when the model is off).
                    let tau = if tonality.enabled() {
                        ws.tau_r[w][b]
                    } else {
                        0.0
                    };
                    ws.t_r[w][b] = output::fraction_to_stored(init_threshold_tonal_f(
                        ws.ef_r[w][b],
                        &tonality,
                        tau,
                    ));
                }
            }
        }
        // Representation shift (C shifts the stored spectrum and tracks it
        // in `mdctScale`; the f64 lane and the already-boundary-quantized
        // energies need no rescale, so only the exponent bookkeeping moves).
        if f != 0 {
            for w in 0..n_win_l {
                for m in ws.maxsc_l[w].iter_mut() {
                    *m -= f;
                }
            }
            m_l -= f;
            if spec_r_opt.is_some() {
                for w in 0..n_win_r {
                    for m in ws.maxsc_r[w].iter_mut() {
                        *m -= f;
                    }
                }
                m_r -= f;
            }
        }
        f
    };

    // --- TNS block (skipped for LFE elements, mirroring isLFE[0])
    // (`psy.rs:813-963`). ---
    let tns_on = tconf_l.active || tconf_r.active;
    let mut tns_active = [false; 8];
    let mut nrg_scaling = [0i32; 2];
    let mut tns_spec_shift = 0i32;
    if !lin.is_lfe && tns_on {
        // Detect per channel/window on the physical f64 spectrum
        // ([`tns::detect_f64`]): the LPC band range is imaged into
        // `ws.tns_q` and the unchanged exact merge runs on it — no Q31
        // shadow spectrum.
        for w in 0..n_win_l {
            let base = w * wlen_l;
            tns::detect_f64(
                &mut left.tns_state,
                &mut left.tns_info,
                tconf_l,
                &spec_l[base..base + wlen_l],
                m_l,
                final_shift,
                w,
                short_l,
                conf_l.sfb_count(),
                &mut ws.tns_q,
            );
        }
        if stereo {
            let (rstate, rinfo) = right
                .as_deref_mut()
                .map(|r| (&mut r.tns_state, &mut r.tns_info))
                .expect("stereo state");
            let spec_r = spec_r_opt.as_deref().expect("stereo spectrum");
            for w in 0..n_win_r {
                let base = w * wlen_r;
                tns::detect_f64(
                    rstate,
                    rinfo,
                    tconf_r,
                    &spec_r[base..base + wlen_r],
                    m_r,
                    final_shift,
                    w,
                    short_r,
                    conf_r.sfb_count(),
                    &mut ws.tns_q,
                );
            }
            // Sync ch1 <- ch0 with ch1's config (psy_main:783-791).
            tns::synchronize_pair(
                rstate,
                rinfo,
                &left.tns_state,
                &left.tns_info,
                tconf_r,
                short_r,
                short_l,
            );
        }
        // Active flags OR over the element (psy_main:793-816).
        let nw = if short_l { 8 } else { 1 };
        for w in 0..nw {
            let l = left.tns_state.active[w];
            let r = right
                .as_deref()
                .map(|r| r.tns_state.active[w])
                .unwrap_or([false, false]);
            // Long windows read subblock 0; short read per-window.
            tns_active[w] = l[0] || l[1] || r[0] || r[1];
        }
        // Pre-encode scaling + filtering + energy recompute, per channel.
        // (Two loops mirror C: encode/energy for all channels first so the
        // element-global tnsSpecShift is final before the overflow rescale.)
        //
        // Phase 1 (M2): the float lane runs its own TNS stage — no
        // `psy::tns_encode_channel` mirror call and no post-hoc value
        // replacement. Per window: filter the f64 spectrum, recompute the
        // headroom from the filtered spectrum, decide `shiftBits` (long) in
        // the FPE lane and recompute the band energies directly in f64.
        //
        // Left channel.
        if tns_active[0] && !short_l {
            // Pre-encode scaling (`psy_main.cpp:818-839`): threshold
            // quartering and the `mdctScale` step. The C stored-int halving
            // is representation-only and has no f64 counterpart (the TNS
            // analysis and the linear filter are scale-invariant).
            for t in ws.t_l[0][..active_l].iter_mut() {
                *t = shift_int(*t, -2);
            }
            m_l += 1;
        }
        for w in 0..n_win_l {
            let base = w * wlen_l;
            tns::encode(
                &left.tns_info,
                left.tns_state.merged,
                tconf_l,
                &mut spec_l[base..base + wlen_l],
                w,
            );
            if !tns_active[w] {
                continue;
            }
            // Recompute headroom on the filtered spectrum
            // (`psy_main:860-863`), then the energies. Short windows are
            // energy-only (C takes no Ld array; short Ld stays at the
            // rescale values).
            fpe_energy::headroom_scan_into(
                &spec_l[base..base + wlen_l],
                m_l,
                conf_l.offsets(),
                active_l,
                &mut ws.maxsc_l[w],
            );
            let shift_bits = if short_l {
                0
            } else {
                let k = fpe_energy::tns_shift_bits(
                    &spec_l[base..base + wlen_l],
                    m_l,
                    conf_l.offsets(),
                    active_l,
                    &ws.maxsc_l[w],
                );
                nrg_scaling[0] = k;
                tns_spec_shift = tns_spec_shift.max(k);
                k
            };
            fpe_energy::tns_recompute_energy_into(
                &spec_l[base..base + wlen_l],
                conf_l.offsets(),
                active_l,
                m_l,
                &ws.maxsc_l[w],
                shift_bits,
                short_l,
                &mut ws.e_l[w],
                &mut ws.eld_l[w],
            );
        }
        // Right channel.
        if stereo {
            let (rstate, rinfo) = right
                .as_deref_mut()
                .map(|r| (&mut r.tns_state, &mut r.tns_info))
                .expect("stereo state");
            if tns_active[0] && !short_r {
                for t in ws.t_r[0][..active_r].iter_mut() {
                    *t = shift_int(*t, -2);
                }
                m_r += 1;
            }
            for w in 0..n_win_r {
                let base = w * wlen_r;
                let spec_r = spec_r_opt.as_deref_mut().expect("stereo spectrum");
                tns::encode(
                    rinfo,
                    rstate.merged,
                    tconf_r,
                    &mut spec_r[base..base + wlen_r],
                    w,
                );
                if !tns_active[w] {
                    continue;
                }
                let spec_r = spec_r_opt.as_deref().expect("stereo spectrum");
                fpe_energy::headroom_scan_into(
                    &spec_r[base..base + wlen_r],
                    m_r,
                    conf_r.offsets(),
                    active_r,
                    &mut ws.maxsc_r[w],
                );
                let shift_bits = if short_r {
                    0
                } else {
                    let k = fpe_energy::tns_shift_bits(
                        &spec_r[base..base + wlen_r],
                        m_r,
                        conf_r.offsets(),
                        active_r,
                        &ws.maxsc_r[w],
                    );
                    nrg_scaling[1] = k;
                    tns_spec_shift = tns_spec_shift.max(k);
                    k
                };
                fpe_energy::tns_recompute_energy_into(
                    &spec_r[base..base + wlen_r],
                    conf_r.offsets(),
                    active_r,
                    m_r,
                    &ws.maxsc_r[w],
                    shift_bits,
                    short_r,
                    &mut ws.e_r[w],
                    &mut ws.eld_r[w],
                );
            }
        }
    } else {
        // TNS globally inactive: clear runtime decisions (psy_main:915-919).
        // tnsInfo keeps detect-written fields (none ran); info stays as-is.
        left.tns_state.clear_runtime();
        if let Some(r) = right.as_deref_mut() {
            r.tns_state.clear_runtime();
        }
    }
    // Overflow rescale AFTER all channels (element-global tnsSpecShift,
    // `psy_main.cpp:893-912`). Representation-only in the float lane: the
    // f64 spectrum carries real values and needs no shift, so only the
    // stored ints and the block exponent move.
    if tns_spec_shift != 0 {
        let scale = (tns_spec_shift - nrg_scaling[0]) << 1;
        for b in 0..active_l {
            ws.e_l[0][b] = shift_int(ws.e_l[0][b], -scale);
            ws.t_l[0][b] = shift_int(ws.t_l[0][b], -(tns_spec_shift << 1));
            ws.eld_l[0][b] -= scale as f64 / 64.0;
        }
        m_l += tns_spec_shift;
        if stereo {
            let scale = (tns_spec_shift - nrg_scaling[1]) << 1;
            for b in 0..active_r {
                ws.e_r[0][b] = shift_int(ws.e_r[0][b], -scale);
                ws.t_r[0][b] = shift_int(ws.t_r[0][b], -(tns_spec_shift << 1));
                ws.eld_r[0][b] -= scale as f64 / 64.0;
            }
            m_r += tns_spec_shift;
        }
    }

    // P2.1 float-lane sync: a TNS-active window rewrites its stored energy
    // through the integer `shiftBits`/overflow lane (`tns_recompute_energy_into`
    // + the representation shift above), which has no continuous pre-rounding
    // value left. Those windows carry the stored image scaled back into the
    // fraction domain (exact: `2^31` is a power of two) until P2.2 deletes the
    // representation lane; every other window keeps the continuous `E_f`
    // value. (Documented in the Phase 2 P2.1 note.)
    if !lin.is_lfe && tns_on {
        for w in 0..n_win_l {
            if tns_active[w] {
                for b in 0..active_l {
                    ws.ef_l[w][b] = f64::from(ws.e_l[w][b]) / 2_147_483_648.0;
                }
            }
        }
        if stereo {
            for w in 0..n_win_r {
                if tns_active[w] {
                    for b in 0..active_r {
                        ws.ef_r[w][b] = f64::from(ws.e_r[w][b]) / 2_147_483_648.0;
                    }
                }
            }
        }
    }

    // --- Threshold advance per channel (`psy.rs:965-1006`,
    // psy_main:922-1019 minus MS). M4.2 (A-13 seam): the FPE-owned
    // composite mirror `super::thresholds::advance_thresholds` owns the
    // sequencing. Since M4.3/M4.4/M4.5/M5/M6 every value stage inside it is
    // FPE-native (clip, spreading, spread-energy, PCM floor, pre-echo; the
    // documented per-stage rounding differences are characterized by the
    // M4.3–M6 suites). `spread_*` placeholders
    // are fully overwritten per band by the advance mirror, reset here to
    // the exact former zeros and exact length. ---
    ws.spread_l.resize(n_win_l, Vec::new());
    if ws.tf_l.len() < n_win_l {
        ws.tf_l.resize(n_win_l, Vec::new());
    }
    if ws.spreadf_l.len() < n_win_l {
        ws.spreadf_l.resize(n_win_l, Vec::new());
    }
    // P3.2 absolute threshold of hearing (ADR-0006 §3.4). The curve is a
    // property of the band, not the window, so the conversion is computed once
    // per channel element and shared by every window of the advance mirror.
    // Skipped entirely when the model is off: the default path neither sizes
    // (`ath_f` stays empty ⇒ the kernel's `unwrap_or(0.0)` identity) nor fills
    // the lane, so it allocates nothing and reads nothing.
    if ws.ath.enabled() {
        ws.ath_f.resize(MAX_ACTIVE, 0.0);
        ws.ath
            .fractions_into(conf_l.ath_db(), active_l, &mut ws.ath_f);
    }
    let ath_l = &ws.ath_f[..active_l.min(ws.ath_f.len())];
    for w in 0..n_win_l {
        ws.spread_l[w].clear();
        ws.spread_l[w].resize(active_l, 0);
        ws.tf_l[w].clear();
        ws.tf_l[w].resize(active_l, 0.0);
        ws.spreadf_l[w].clear();
        ws.spreadf_l[w].resize(active_l, 0.0);
    }
    advance_thresholds_f(
        &mut left.preecho,
        &mut ws.t_l,
        &mut ws.tf_l,
        &mut ws.spread_l,
        &mut ws.spreadf_l,
        &ws.e_l,
        ath_l,
        conf_l,
        active_l,
        m_l,
        short_l,
        lin.seq,
        lin.is_lfe,
    );
    ws.spread_r.clear();
    if stereo {
        ws.spread_r.resize(n_win_r, Vec::new());
        if ws.tf_r.len() < n_win_r {
            ws.tf_r.resize(n_win_r, Vec::new());
        }
        if ws.spreadf_r.len() < n_win_r {
            ws.spreadf_r.resize(n_win_r, Vec::new());
        }
        // P3.2: per-element conversion again on the right channel's own band
        // layout (a long/short pair can carry different band counts and centres).
        if ws.ath.enabled() {
            ws.ath_f.resize(MAX_ACTIVE, 0.0);
            ws.ath
                .fractions_into(conf_r.ath_db(), active_r, &mut ws.ath_f);
        }
        let ath_r = &ws.ath_f[..active_r.min(ws.ath_f.len())];
        for w in 0..n_win_r {
            ws.spread_r[w].clear();
            ws.spread_r[w].resize(active_r, 0);
            ws.tf_r[w].clear();
            ws.tf_r[w].resize(active_r, 0.0);
            ws.spreadf_r[w].clear();
            ws.spreadf_r[w].resize(active_r, 0.0);
        }
        let rstate = right.as_deref_mut().expect("stereo state");
        advance_thresholds_f(
            &mut rstate.preecho,
            &mut ws.t_r,
            &mut ws.tf_r,
            &mut ws.spread_r,
            &mut ws.spreadf_r,
            &ws.e_r,
            ath_r,
            conf_r,
            active_r,
            m_r,
            short_r,
            rseq,
            rlfe,
        );
    }

    // --- MS energies (stereo element-level, `psy.rs:1008-1057`,
    // psy_main:1021-1037). ---
    // The integer MS sums are still what the short-block regroup consumes
    // (`psy::group_short_channel` is `i32`/`nrgAddSaturate` until P2.3); that
    // lane is therefore built only on short frames, and the float lane is the
    // product the boundary hands over.
    // The integer MS sums exist only for the short-block regroup, so they are
    // sized to the short-block maximum in scratch (the `tau_l` pattern) and
    // borrowed by the grouping stage below: no per-window `clone`.
    if stereo && short_r {
        ws.ms_mid_lane.resize(MAX_WIN, Vec::new());
        for lane in ws.ms_mid_lane.iter_mut().take(n_win_r) {
            lane.clear();
            lane.resize(active_l, 0);
        }
        ws.ms_side_lane.resize(MAX_WIN, Vec::new());
        for lane in ws.ms_side_lane.iter_mut().take(n_win_r) {
            lane.clear();
            lane.resize(active_l, 0);
        }
    }
    let ms_out = if stereo {
        // M7.1 (FPE-7.1): native-f64 MS energies (`05` §6.6) from the
        // physical spectra and each channel's block exponent. The Q31
        // remap (`map_spectrum_to_q31_into`) is no longer on this path —
        // the float kernel consumes the f64 spectrum directly.
        let spec_r_ms = spec_r_opt.as_deref().expect("stereo spectrum");
        let calc_ld = rseq != WindowSequence::Short;
        // Recycled storage: the lane is returned by value, so it cannot live in
        // scratch, but refilling the previous frame's vectors in place keeps
        // the four per-window lanes allocation-free in steady state.
        let mut ms_lane = ws.ms_out_pool.take().unwrap_or_default();
        for lane in [
            &mut ms_lane.mid,
            &mut ms_lane.side,
            &mut ms_lane.mid_ld,
            &mut ms_lane.side_ld,
        ] {
            lane.resize(n_win_r, Vec::new());
        }
        for w in 0..n_win_r {
            // Phase 1 (M1): the kernel writes into FPE scratch buffers, so
            // only the `MsOutput`-owned copies allocate here.
            fpe_energy::calc_ms_energies_f_into(
                &spec_l[w * wlen_l..(w + 1) * wlen_l],
                &spec_r_ms[w * wlen_r..(w + 1) * wlen_r],
                conf_r.offsets(),
                active_l,
                m_l,
                m_r,
                &ws.maxsc_l[w],
                &ws.maxsc_r[w],
                calc_ld,
                &mut ws.ms_mid,
                &mut ws.ms_side,
                &mut ws.ms_mid_ld,
                &mut ws.ms_side_ld,
            );
            // The float lane is the product; the stored lane is built only
            // when the short-block regroup (still `i32`, P2.3) will read it.
            ms_lane.mid[w].clear();
            ms_lane.mid[w].extend(ws.ms_mid.iter().map(|&v| f64::from(v) / 2_147_483_648.0));
            ms_lane.side[w].clear();
            ms_lane.side[w].extend(ws.ms_side.iter().map(|&v| f64::from(v) / 2_147_483_648.0));
            if short_r {
                ws.ms_mid_lane[w].copy_from_slice(&ws.ms_mid);
                ws.ms_side_lane[w].copy_from_slice(&ws.ms_side);
            }
            // C leaves msLd STALE unless calcLd: store on write, read the
            // persistent arrays for output (both short-stale and init-zero
            // mirror C exactly). FPE-owned history.
            if calc_ld {
                left.ms_ld[w][..active_l].copy_from_slice(&ws.ms_mid_ld);
                let rstate = right.as_deref_mut().expect("stereo state");
                rstate.ms_ld[w][..active_l].copy_from_slice(&ws.ms_side_ld);
            }
        }
        let rstate = right.as_deref().expect("stereo state");
        for w in 0..n_win_r {
            ms_lane.mid_ld[w].clear();
            ms_lane.mid_ld[w].extend_from_slice(&left.ms_ld[w][..active_l]);
            ms_lane.side_ld[w].clear();
            ms_lane.side_ld[w].extend_from_slice(&rstate.ms_ld[w][..active_l]);
        }
        // P2.1 placeholder: the MS energies are still the integer
        // `nrgAddSaturate` results, carried in the fraction domain exactly
        // (`/ 2^31`); the Ld lanes are already float. P2.3 replaces the
        // integer MS energies with their continuous float sums.
        Some(ms_lane)
    } else {
        None
    };

    // --- Grouping + outputs per channel (`psy.rs:1059-1129`). ---
    // MS vectors per channel for short-block regrouping (mid ch0/side ch1).
    // Mono MS buffers stay zero (never written in C either).
    ws.ms_zeros_l.resize(n_win_l, Vec::new());
    for w in 0..n_win_l {
        ws.ms_zeros_l[w].clear();
        ws.ms_zeros_l[w].resize(active_l, 0);
    }
    ws.ms_zeros_r.resize(n_win_r, Vec::new());
    for w in 0..n_win_r {
        ws.ms_zeros_r[w].clear();
        ws.ms_zeros_r[w].resize(active_r, 0);
    }
    // The regroup consumes the integer MS lane directly (P2.3 moves it to
    // float); mono elements keep the zero placeholder.
    // Short stereo frames pass the scratch lanes; every other shape passes the
    // same empty/zero views as before (`stereo` + long previously passed the
    // empty per-frame vectors, which this preserves).
    let n_ms = if stereo && short_r { n_win_r } else { 0 };
    let (ms_l, ms_r): (&[Vec<i32>], &[Vec<i32>]) = if stereo {
        (&ws.ms_mid_lane[..n_ms], &ws.ms_side_lane[..n_ms])
    } else {
        (&ws.ms_zeros_l, &ws.ms_zeros_r)
    };
    let mut left_out = output::assemble_channel_f(
        &left.preecho,
        &ws.t_l,
        &ws.e_l,
        &ws.eld_l,
        &ws.spread_l,
        &ws.ef_l,
        &ws.tf_l[..n_win_l],
        &ws.spreadf_l[..n_win_l],
        &ws.maxsc_l,
        spec_l,
        conf_l,
        short_l,
        active_l,
        m_l,
        final_shift,
        tns_spec_shift,
        lin.grouping,
        ms_l,
        if short_l {
            &tables.min_snr_short
        } else {
            &tables.min_snr_long
        },
    );
    let mut right_out = if stereo {
        let rstate = right.as_deref_mut().expect("stereo state");
        Some(output::assemble_channel_f(
            &rstate.preecho,
            &ws.t_r,
            &ws.e_r,
            &ws.eld_r,
            &ws.spread_r,
            &ws.ef_r,
            &ws.tf_r[..n_win_r],
            &ws.spreadf_r[..n_win_r],
            &ws.maxsc_r,
            spec_r_opt.as_deref().expect("stereo spectrum"),
            conf_r,
            short_r,
            active_r,
            m_r,
            final_shift,
            tns_spec_shift,
            rgroup,
            ms_r,
            if short_r {
                &tables.min_snr_short
            } else {
                &tables.min_snr_long
            },
        ))
    } else {
        None
    };
    left_out.repr.nrg_scaling = nrg_scaling[0];
    if let Some(ref mut r) = right_out {
        r.repr.nrg_scaling = nrg_scaling[1];
    }
    (left_out, right_out, ms_out)
}
