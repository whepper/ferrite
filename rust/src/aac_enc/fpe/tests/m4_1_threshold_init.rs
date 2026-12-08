//! Ferrite: part of a Third-Party Modified Version of the Fraunhofer FDK AAC
//! Codec Library for Android. Modifications and Rust implementation copyright
//! © 2025–2026 Jeroen Steenvoorde. Modification notice date: 2026-11-16.
//! Package: ferrite-aac (package license FDK-AAC); see rust/NOTICE for the full license text.
//! M4.1 (FPE-4.1a) focused tests — float threshold initialization.
//!
//! Scope: the f64 kernel `T_f = E_f · C_RATIO_F` (`docs/fpe/05` §6.3) and its
//! single `05` §7 boundary conversion, the Q31 reference comparison, the
//! retained `q31_tol` gate, the N-5 propagated bound
//! (`prop = ΔE·C_RATIO_F + 1`), boundary/representative energies, left/right
//! orchestration, multi-frame state propagation and determinism.
//!
//! The tests deliberately do not touch clip/spreading/PCM-floor/pre-echo
//! behaviour (M4.3–M4.5, M5, M6) and do not rebaseline any historical pin.

use super::*;
use crate::aac_enc::fpe::constants::{C_RATIO_F, MAXVAL_F};
use crate::aac_enc::fpe::output::fraction_to_stored;
use crate::aac_enc::fpe::thresholds::init_threshold_f;
use crate::aac_enc::thresholds::{init_threshold, C_RATIO_Q31};

const Q31_DENOM: f64 = 2_147_483_648.0;

/// Representative stored energies: zero, sub-LSB, small, exact powers of two,
/// the Q31 `C_RATIO` literal, and the saturation edge.
fn representative_stored_energies() -> Vec<i32> {
    vec![
        0,
        1,
        2,
        24,
        25,
        26,
        100,
        1_000,
        1 << 16,
        1 << 20,
        1 << 24,
        1 << 26,
        1 << 27,
        C_RATIO_Q31,
        1 << 30,
        (1 << 30) + 12_345,
        i32::MAX - 1,
        i32::MAX,
    ]
}

/// Float init against the Q31 reference on identical stored-energy images.
///
/// With `ΔE = 0` the only differences are the Q31 `fmult` floor and the
/// `05` §7 round-to-nearest boundary: the FPE result is never below Q31 and
/// never more than 1 LSB above it. Absolute and relative differences are
/// recorded in the assertion messages and the printed summary.
#[test]
fn float_init_matches_q31_reference_on_stored_energy_images() {
    let mut max_abs = 0i64;
    let mut max_rel = 0.0f64;
    let mut max_rel_large = 0.0f64;
    let mut max_abs_case = (0i32, 0i32, 0i32);
    for &e_st in &representative_stored_energies() {
        let e_f = e_st as f64 / Q31_DENOM;
        let t_f = fraction_to_stored(init_threshold_f(e_f));
        let t_q = init_threshold(e_st);
        let abs = (t_f as i64 - t_q as i64).abs();
        let rel = if t_q == 0 {
            abs as f64
        } else {
            abs as f64 / t_q as f64
        };
        assert!(
            t_f >= t_q,
            "init ΔE=0 must not go below Q31: E={e_st} FPE={t_f} Q31={t_q}"
        );
        assert!(
            abs <= 1,
            "init ΔE=0 exceeds 1 LSB: E={e_st} FPE={t_f} Q31={t_q} Δ={abs}"
        );
        if abs > max_abs {
            max_abs = abs;
            max_abs_case = (e_st, t_f, t_q);
        }
        max_rel = max_rel.max(rel);
        if t_q >= 1 << 20 {
            max_rel_large = max_rel_large.max(rel);
        }
    }
    println!(
        "M4.1 init ΔE=0: max |ΔT|={max_abs} (E={} FPE={} Q31={}), max rel={max_rel:.3e}, \
         max rel (T≥2^20)={max_rel_large:.3e}",
        max_abs_case.0, max_abs_case.1, max_abs_case.2
    );
    assert_eq!(max_abs, 1, "the +1 floor/round difference is exercised");
    assert!(
        max_rel_large <= 1.0 / (1 << 20) as f64 + f64::EPSILON,
        "large-threshold relative difference must be sub-LSB"
    );
}

/// Hand-computed boundary and representative values.
#[test]
fn float_init_boundary_values_are_hand_computed() {
    let check = |e_f: f64, want: i32, what: &str| {
        assert_eq!(
            fraction_to_stored(init_threshold_f(e_f)),
            want,
            "{what}: e_f={e_f:e}"
        );
    };

    // Zero and sub-LSB energies init to zero.
    check(0.0, 0, "zero");
    check(0.5 / Q31_DENOM, 0, "half-LSB energy");
    check(1.0 / Q31_DENOM, 0, "one-LSB energy");

    // Exact power-of-two fractions are exact integer thresholds while the
    // Q31 literal keeps its 2^4 factor.
    for k in 1..=4 {
        let want = C_RATIO_Q31 >> k;
        check(
            1.0 / (1u64 << k) as f64,
            want,
            "exact power-of-two fraction",
        );
        assert_eq!(
            init_threshold((1u64 << (31 - k)) as i32),
            want,
            "Q31 exact power-of-two reference k={k}"
        );
    }
    // k=0 saturates the stored energy to i32::MAX, so the Q31 reference is
    // one LSB below the exact `C_RATIO` product.
    check(1.0, C_RATIO_Q31, "fraction 1.0");
    assert_eq!(
        init_threshold(i32::MAX),
        C_RATIO_Q31 - 1,
        "Q31 MAXVAL reference"
    );

    // Exact half-LSB threshold: E_st = 2^26 makes E_st·C/D land on n+0.5;
    // the §7 boundary rounds away from zero, Q31 floors.
    let half_energy_stored = 1i32 << 26;
    check(
        half_energy_stored as f64 / Q31_DENOM,
        1_351_761,
        "round-half threshold",
    );
    assert_eq!(
        init_threshold(half_energy_stored),
        1_351_760,
        "Q31 floor at the same energy"
    );

    // Fraction saturation: the §7 clamp is structurally unreachable for
    // thresholds but the value is well defined and retained.
    check(MAXVAL_F, C_RATIO_Q31, "MAXVAL_f");
}

/// The init is a float product on the unrounded fraction energy, not a Q31
/// result converted back to f64.
///
/// At `E_f = 25.5` LSB the stored image is 26. The f64 product rounds to 1
/// while the Q31 `fmult` on the stored image floors to 0. This is the
/// sub-LSB information the M3 float energy lane carries; the test would fail
/// if the implementation first stored the energy and then multiplied.
#[test]
fn float_init_uses_unrounded_fraction_energy() {
    let e_f = 25.5 / Q31_DENOM;
    assert_eq!(fraction_to_stored(e_f), 26, "stored energy image");
    assert_eq!(init_threshold(26), 0, "Q31 fmult on the stored image");
    assert_eq!(
        fraction_to_stored(init_threshold_f(e_f)),
        1,
        "float init keeps the sub-LSB energy"
    );

    // Explicit non-round-trip check: a Q31 result converted to fraction and
    // passed through the boundary is not what the kernel produces.
    let q31_as_fraction = init_threshold(26) as f64 / Q31_DENOM;
    assert_ne!(
        fraction_to_stored(init_threshold_f(e_f)),
        fraction_to_stored(q31_as_fraction),
        "init must not be Q31-then-f64"
    );

    // The same energy rounded up by the boundary image does produce 1 in the
    // stored-image reference, documenting that the difference is purely the
    // unrounded input.
    assert_eq!(fraction_to_stored(init_threshold_f(26.0 / Q31_DENOM)), 1);
}

/// N-5 propagated bound `prop = ΔE·C_RATIO_F + 1` with the retained
/// `q31_tol` floor, exactly as the differential audit applies it.
///
/// For every pair that could pass the energy gate (`ΔE ≤ q31_tol(base)`),
/// the audit's effective gate `max(q31_tol, prop)` holds. Across the wider
/// synthetic sweep the raw +1 term can be exceeded by up to 0.5 LSB (the
/// round-half boundary alignment); that sub-LSB allowance matches the
/// derived `C_RATIO·ΔE + 1.5` envelope documented in the M4 plan §5.1.
#[test]
fn float_init_n5_propagated_bound_is_retained() {
    const BASES: &[i32] = &[
        1,
        1_000,
        25_000,
        1_000_000,
        67_108_864,
        100_000_000,
        247_554_500,
        1_000_000_000,
        2_147_000_000,
    ];
    const DELTAS: &[i32] = &[
        0, 1, 2, 3, 5, 10, 25, 41, 100, 420, 495, 1_000, 5_000, 10_000,
    ];

    let mut checked = 0usize;
    let mut physical = 0usize;
    let mut raw_over = 0usize;
    let mut max_raw_excess = 0.0f64;
    let mut widened = 0usize;
    for &base in BASES {
        for &de in DELTAS {
            for sign in [-1i32, 1] {
                let ref_e = base + sign * de;
                if !(0..=i32::MAX).contains(&ref_e) {
                    continue;
                }
                checked += 1;
                let e_f = base as f64 / Q31_DENOM;
                let t_f = fraction_to_stored(init_threshold_f(e_f));
                let t_q = init_threshold(ref_e);
                let abs = (t_f as i64 - t_q as i64).unsigned_abs() as f64;
                let prop = de as f64 * C_RATIO_F + 1.0;
                let q_tol = q31_tol(t_q) as f64;
                let gate = q_tol.max(prop);
                if i64::from(de) <= q31_tol(base) {
                    physical += 1;
                    assert!(
                        abs <= gate,
                        "N-5 gate failed: base={base} ΔE={de} sign={sign} \
                         FPE={t_f} Q31={t_q} |Δ|={abs} prop={prop} q31_tol={q_tol}"
                    );
                }
                assert!(
                    abs <= prop + 0.5 + 1e-9,
                    "N-5 +1.5 envelope failed: base={base} ΔE={de} sign={sign} \
                     FPE={t_f} Q31={t_q} |Δ|={abs} prop={prop}"
                );
                if abs > prop {
                    raw_over += 1;
                    max_raw_excess = max_raw_excess.max(abs - prop);
                }
                if prop > q_tol {
                    widened += 1;
                }
            }
        }
    }
    println!(
        "M4.1 N-5: checked={checked} (physical ΔE≤q31_tol(base): {physical}), \
         prop>q31_tol synthetic widenings={widened}, raw |Δ|>prop={raw_over} \
         (max excess {max_raw_excess:.6}), all within the +1.5 derivation"
    );
    assert!(physical >= 200, "N-5 physical coverage");
    assert!(
        max_raw_excess <= 0.5 + 1e-9,
        "raw +1 exceedance must stay sub-LSB (got {max_raw_excess})"
    );
}

// ---------------------------------------------------------------------------
// Orchestration-level checks (direct engine calls, identical inputs)
// ---------------------------------------------------------------------------

fn tables_48k() -> PsyTables {
    let ((lcfg, _), (scfg, _)) = testdata::load_cfg(48000, 96_000);
    PsyTables::for_rate(
        48_000,
        96_000,
        192_000,
        19_293,
        lcfg.min_snr_ld,
        scfg.min_snr_ld,
    )
    .expect("tables")
}

/// Run one stereo Long frame with distinct left/right constant spectra through
/// both engines and return `(q31_l, q31_r, fpe_l, fpe_r)`. All state is fresh,
/// so repeated runs are independent.
#[allow(clippy::type_complexity)]
fn stereo_long_frame(
    left: f64,
    right: f64,
    is_lfe: bool,
) -> (ChannelOutput, ChannelOutput, ChannelOutput, ChannelOutput) {
    let tables = tables_48k();
    let mut q31_l = PsyChannel::new(tables.long_cfg.pcm_quant_q31());
    let mut q31_r = PsyChannel::new(tables.long_cfg.pcm_quant_q31());
    let mut fpe_l = FpeChannel::new(tables.long_cfg.pcm_quant_q31());
    let mut fpe_r = FpeChannel::new(tables.long_cfg.pcm_quant_q31());
    let mut ws_q = PsyScratch::default();
    let mut ws_f = FpeScratch::without_perceptual_models();
    let mut spec_ql = [left; 1024];
    let mut spec_qr = [right; 1024];
    let mut spec_fl = [left; 1024];
    let mut spec_fr = [right; 1024];
    let grouping = (1, [1, 0, 0, 0]);

    let (ol_q, or_q, _) = {
        let lin = ChannelInput {
            spectrum: &mut spec_ql,
            seq: WindowSequence::Long,
            grouping,
            is_lfe,
        };
        let rin = ChannelInput {
            spectrum: &mut spec_qr,
            seq: WindowSequence::Long,
            grouping,
            is_lfe,
        };
        psy::process_pair_reuse(
            &mut q31_l,
            Some(&mut q31_r),
            lin,
            Some(rin),
            &tables,
            &mut ws_q,
        )
    };
    let (ol_f, or_f) = {
        let lin = ChannelInput {
            spectrum: &mut spec_fl,
            seq: WindowSequence::Long,
            grouping,
            is_lfe,
        };
        let rin = ChannelInput {
            spectrum: &mut spec_fr,
            seq: WindowSequence::Long,
            grouping,
            is_lfe,
        };
        // P2.2: the FPE arm's block exponent comes from the float peak rule,
        // not from the Q31 `finalShift` bookkeeping, so the stored view is
        // aligned to this reference's exponent before comparison (an exact
        // power of two; see `process_pair_reuse_aligned`).
        let target = [ol_q.mdct_scale, or_q.as_ref().expect("q31 right").mdct_scale];
        let aligned = crate::aac_enc::fpe::process_pair_reuse_aligned(
            &mut fpe_l,
            Some(&mut fpe_r),
            lin,
            Some(rin),
            &tables,
            &mut ws_f,
            target,
            ol_q.mdct_scale - ol_q.tns_shift,
            [ol_q.m_nm1, or_q.as_ref().expect("q31 right").m_nm1],
        );
        (aligned.left, aligned.right.expect("stereo right output"))
    };

    (
        ol_q,
        or_q.expect("stereo right output"),
        ol_f,
        or_f,
    )
}

/// Left/right channels are initialized independently and each matches its Q31
/// counterpart; the two channels are not cross-wired.
///
/// The element is flagged LFE so the delegated pre-echo control (which caps a
/// fresh channel's first-frame thresholds to the PCM-floor initializer) does
/// not mask the amplitude difference; the init call sites are the same.
#[test]
fn float_init_applies_to_both_channels_independently() {
    let (ol_q, or_q, ol_f, or_f) = stereo_long_frame(0.5, 0.05, true);

    // Exact representation/contract fields.
    assert_channel_output_eq(&ol_f, &ol_q, "stereo L", None, false);
    assert_channel_output_eq(&or_f, &or_q, "stereo R", None, false);

    // Value-level closeness to each channel's own reference (the retained
    // q31_tol gate; the full audit runs over the corpus).
    for (tag, got, want) in [("L", &ol_f, &ol_q), ("R", &or_f, &or_q)] {
        assert_i32_close(
            &got.thresholds[0],
            &want.thresholds[0],
            &format!("stereo {tag} thresholds"),
        );
        assert_i32_close(&got.nm1, &want.nm1, &format!("stereo {tag} nm1"));
    }
    // Distinct inputs must produce distinct thresholds; a swapped channel
    // would make the left output match the right reference instead.
    assert_ne!(
        ol_f.thresholds[0], or_f.thresholds[0],
        "left/right thresholds must not be cross-wired"
    );
    assert_ne!(
        ol_q.thresholds[0], or_q.thresholds[0],
        "Q31 reference channels are distinct"
    );
    // The left channel is much louder than the right, so its threshold is
    // larger on at least one band.
    assert!(
        ol_f.thresholds[0]
            .iter()
            .zip(or_f.thresholds[0].iter())
            .any(|(&l, &r)| l > r),
        "louder left channel must exceed the right somewhere"
    );
}

/// Output determinism: repeated fresh runs on identical inputs are
/// bit-identical.
#[test]
fn float_init_is_deterministic() {
    // Kernel-level bit determinism across repeated calls.
    for &e_st in &representative_stored_energies() {
        let e_f = e_st as f64 / Q31_DENOM;
        let a = init_threshold_f(e_f).to_bits();
        let b = init_threshold_f(e_f).to_bits();
        let c = fraction_to_stored(init_threshold_f(e_f));
        let d = fraction_to_stored(init_threshold_f(e_f));
        assert_eq!(a, b, "kernel f64 bits deterministic");
        assert_eq!(c, d, "boundary result deterministic");
    }

    // Orchestration-level: two fresh stereo frames produce identical stored
    // thresholds and persistent state.
    let (ol_q1, or_q1, ol_f1, or_f1) = stereo_long_frame(1_000.0, 100.0, false);
    let (ol_q2, or_q2, ol_f2, or_f2) = stereo_long_frame(1_000.0, 100.0, false);
    assert_i32_windows_eq(&ol_f1.thresholds, &ol_f2.thresholds, "det L thresholds");
    assert_i32_windows_eq(&or_f1.thresholds, &or_f2.thresholds, "det R thresholds");
    assert_i32_windows_eq(&ol_q1.thresholds, &ol_q2.thresholds, "det Q31 L");
    assert_i32_windows_eq(&or_q1.thresholds, &or_q2.thresholds, "det Q31 R");
    assert_eq!(ol_f1.energy_ld, ol_f2.energy_ld, "deterministic Ld vectors");
}

/// Multi-frame state propagation: the pre-echo history (`nm1`), scale flags,
/// TNS state and MS-Ld history stay bounded/equal across a long sequence that
/// includes long, short, START and STOP frames.
#[test]
fn float_init_multi_frame_state_propagation() {
    let s = DiffStream::run_checked("onset-stereo");
    assert!(s.frames_compared >= 10, "multi-frame coverage");
    assert!(s.seen(WindowSequence::Long), "long coverage");
    assert!(s.seen(WindowSequence::Short), "short coverage");
    assert!(s.seen(WindowSequence::Start), "START coverage");
    assert!(s.seen(WindowSequence::Stop), "STOP coverage");
    assert_eq!(
        s.audit.threshold_q31_failures, 0,
        "no threshold outside the retained q31_tol alone"
    );
    // Final persistent state after the last frame (the per-frame comparisons
    // already ran for every frame).
    for ch in 0..s.channels {
        // P2.2: the memorized thresholds are exponent-relative, so the final
        // check uses the same alignment rule as the per-frame one.
        assert_preecho_prev_eq(
            &s.q31[ch],
            &s.fpe[ch],
            &format!("final ch{ch}"),
            s.tables.long_cfg.sfb_active(),
            false,
        );
        // P2.2: `prev_scale` is the *writing frame's* block exponent, and the
        // two arms now carry different (equally valid) exponent trajectories,
        // so it is bookkeeping rather than a value. `enabled` is still exact;
        // the scale is bounded by the proven `mdct_scale` range, exactly as
        // `assert_psy_state_eq` does per frame.
        let (q_scale, q_enabled) = s.q31[ch].preecho_state();
        let (f_scale, f_enabled) = s.fpe[ch].preecho_state();
        assert_eq!(q_enabled, f_enabled, "final preecho.enabled ch{ch}");
        assert!(
            (f_scale - q_scale).abs() <= 8,
            "final preecho.prev_scale ch{ch}: got {f_scale} want {q_scale} \
             (P2.2 bound 8 steps)"
        );
        assert_eq!(
            s.q31[ch].tns_state().active,
            s.fpe[ch].tns_state().active,
            "final TNS active ch{ch}"
        );
        // M7.1 (OD-17) + P2.2: the MS-Ld history is written only on `calcLd`
        // (long) frames and carries the writing frame's exponent, so it is
        // compared through the shared policy helper rather than band by band.
        // History (pre-OD-17, retained verbatim):
        //   assert_f64_bits_eq(&s.q31[ch].ms_ld()[w], &s.fpe[ch].ms_ld()[w],
        //       &format!("final ms_ld ch{ch} w{w}"));
        assert_ms_ld_history_eq(
            &s.q31[ch],
            &s.fpe[ch],
            &format!("final ch{ch}"),
            s.tables.long_cfg.sfb_active(),
            s.seqs_seen.last() == Some(&WindowSequence::Long),
            s.channels == 2,
            s.last_delta[ch],
        );
    }
    // The pre-echo amplification path was actually observed by the audit on
    // this sequence when M4.1 init differences reach the state.
    println!(
        "M4.1 multi-frame: frames={}, preecho widenings={}, max term={:.1}",
        s.frames_compared, s.audit.threshold_preecho_widened, s.audit.max_threshold_preecho_term
    );
}

/// All-zero element shortcut: no init runs, thresholds/energies stay zero,
/// and both engines agree exactly.
#[test]
fn float_init_all_zero_path_is_unchanged() {
    let tables = tables_48k();
    let mut q31 = PsyChannel::new(tables.long_cfg.pcm_quant_q31());
    let mut fpe = FpeChannel::new(tables.long_cfg.pcm_quant_q31());
    let mut ws_q = PsyScratch::default();
    let mut ws_f = FpeScratch::without_perceptual_models();
    let mut spec_q = [0.0f64; 1024];
    let mut spec_f = [0.0f64; 1024];
    let grouping = (1, [1, 0, 0, 0]);
    let (oq, _, _) = {
        let lin = ChannelInput {
            spectrum: &mut spec_q,
            seq: WindowSequence::Long,
            grouping,
            is_lfe: false,
        };
        psy::process_pair_reuse(&mut q31, None, lin, None, &tables, &mut ws_q)
    };
    let (of, _, _) = {
        let lin = ChannelInput {
            spectrum: &mut spec_f,
            seq: WindowSequence::Long,
            grouping,
            is_lfe: false,
        };
        crate::aac_enc::fpe::process_pair_reuse(&mut fpe, None, lin, None, &tables, &mut ws_f)
    };
    assert_eq!(of.mdct_scale, 0, "all-zero mdctScale");
    assert_eq!(of.final_shift, 0, "all-zero finalShift");
    for w in 0..of.energies.len() {
        assert!(
            of.energies[w].iter().all(|&e| e == 0),
            "all-zero energies w{w}"
        );
    }
    // The all-zero shortcut performs no init (the pre-advance thresholds are
    // zero), so the PCM floor dominates every band.
    //
    // **M5 re-record (owner movement disposition, 2026-12-01 — explicit owner
    // statement in the project conversation, recorded per the OD-4 precedent;
    // see the M5 implementation report remediation section).** Law at this
    // site: with zero thresholds the floor term wins, `T_f = pcm_f·2^(−es)`
    // with `es = min(31, 2·0 + 16) = 16`; the Q31 kernel stores the truncated
    // image `pcm >> 16` while the FPE floor computes the value in f64 and
    // stores `fraction_to_stored` — round-to-nearest (half away from zero) at
    // the single `05` §7 boundary where the Q31 kernel truncates
    // (`>> THR_SHIFTBITS`). Per band the delta is exactly **+1 where the pcm
    // fraction is ≥ 0.5 (`pcm mod 2^16 ≥ 2^15`)** and 0 otherwise.
    //
    // Old assertions, retained verbatim:
    //   assert_eq!(of.thresholds, oq.thresholds, "all-zero FPE≡Q31 thresholds");
    //   assert_eq!(of.nm1, oq.nm1, "all-zero FPE≡Q31 nm1");
    let pcm_f = tables.long_cfg.pcm_quant();
    let pcm_q = tables.long_cfg.pcm_quant_q31();
    for b in 0..of.thresholds[0].len() {
        let want_f = fraction_to_stored(pcm_f[b] * 2f64.powi(-16));
        let want_q = pcm_q[b] >> 16;
        assert_eq!(
            of.thresholds[0][b], want_f,
            "all-zero w0 b{b}: FPE floor law round(pcm/2^16) at the §7 boundary"
        );
        assert_eq!(
            oq.thresholds[0][b], want_q,
            "all-zero w0 b{b}: Q31 floor law pcm>>16 (truncation)"
        );
        let d = of.thresholds[0][b] as i64 - oq.thresholds[0][b] as i64;
        assert!(
            (0..=1).contains(&d),
            "all-zero w0 b{b}: delta {d} outside the recorded law [0, +1]"
        );
        assert_eq!(
            d,
            i64::from(pcm_q[b] % 65_536 >= 32_768),
            "all-zero w0 b{b}: +1 exactly where pcm mod 2^16 >= 2^15"
        );
        // nm1 memorizes the pre-clamp (post-floor) value; the all-zero path
        // does not clamp, so it follows the same per-band law.
        assert_eq!(of.nm1[b], want_f, "all-zero b{b}: FPE nm1 = post-floor law");
        assert_eq!(oq.nm1[b], want_q, "all-zero b{b}: Q31 nm1 = pcm>>16");
    }
    // Recorded realization (pinned per band; any drift must be re-recorded
    // deliberately, never silently widened):
    // old Q31 image [337×10, 675×7, 1013×4, 1351×2, 1688×2, 2026×2, 2364×2, 2702×16]
    // new FPE image:
    assert_eq!(
        of.thresholds[0].as_slice(),
        &[
            338, 338, 338, 338, 338, 338, 338, 338, 338, 338, //
            676, 676, 676, 676, 676, 676, 676, //
            1013, 1013, 1013, 1013, //
            1351, 1351, //
            1689, 1689, //
            2027, 2027, //
            2364, 2364, //
            2702, 2702, 2702, 2702, 2702, 2702, 2702, 2702, //
            2702, 2702, 2702, 2702, 2702, 2702, 2702, 2702,
        ],
        "all-zero recorded FPE post-floor thresholds (was FPE≡Q31 bit-exact)"
    );
    assert_eq!(of.energies, oq.energies, "all-zero FPE≡Q31 energies");
    assert_eq!(of.m_nm1, oq.m_nm1, "all-zero pre-echo scale");
    assert_eq!(of.calc_pre_echo, oq.calc_pre_echo, "all-zero pre-echo flag");
}
