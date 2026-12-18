//! Ferrite: part of a Third-Party Modified Version of the Fraunhofer FDK AAC
//! Codec Library for Android. Modifications and Rust implementation copyright
//! © 2025–2026 Jeroen Steenvoorde. Modification notice date: 2026-11-16.
//! Package: ferrite-aac (package license FDK-AAC); see rust/NOTICE for the full license text.
//! Q31↔FPE differential scenarios (roadmap M1 FPE-1.3, `docs/fpe/07`
//! §3.1/§5/§6): multi-frame sequences with per-frame complete-output and
//! persistent-state bit-identity, covering long/short transitions,
//! START/STOP, pre-echo enable/reset, and stale-on-short MS-Ld history,
//! plus the M1 edge-case fixtures and committed-vector single frames.
//!
//! Every scenario asserts exact frame accounting and that its intended
//! coverage paths actually executed (`docs/fpe/07` §7.1 — no silent
//! success). From M3 (FPE-3.1) exact fields remain bit-identical while the
//! float-energy value fields are checked by the FPE-3.1R1 term-separated
//! audit (`tests/audit.rs`): derived per-band envelope, collect-all failures,
//! energy-domain Ld comparison, sentinel classes and independent identity
//! gates.
//!
//! **Scope:** this is energy-value validation only. Downstream decision
//! safety (IS/MS/PE/ATS/S2/S4/S6/frame accounting) is **not** implemented
//! here; it remains required before FPE-3.1 acceptance and is FPE-3.1R2.

use super::*;

/// Pin the exact known-divergence census for one audited stream (owner
/// movement dispositions 2026-12-01 / OD-8 2026-12-02; `audit.rs`
/// test-only exact-match classification surface, gate active for every
/// other row). `m6` is the OD-8-classified M6 row count; `total` is the
/// full known-divergence census (M5 + M6 rows) for the stream.
///
/// **Phase 2 (P2.2) re-record.** The exact exponent alignment the differential
/// harness now applies (`process_pair_reuse_aligned`) removes the
/// exponent-domain mismatch that produced most of these rows: the FPE stored
/// lane is compared at the reference's own block exponent, an exact power of
/// two, so the remaining difference is only the `05` §7 boundary round.
/// Re-measured 2026-12-10 (same workflow as PR #95; not a silent rebaseline):
/// the old OD-8 values are retained verbatim at each call site and the new
/// count is recorded beside them. Every row that disappeared is a divergence
/// that the alignment *removed*; no new row appeared, which the pin still
/// enforces (any new divergence fails this assertion and `assert_clean`).
fn assert_known_divergences(s: &DiffStream, name: &str, m6: usize, total: usize) {
    assert_eq!(
        s.audit.m6_divergence_count(),
        m6,
        "{name}: exact M6 classified-divergence count (OD-8 2026-12-02, P2.2 re-record 2026-12-10)"
    );
    assert_eq!(
        s.audit.known_divergences.len(),
        total,
        "{name}: exact known-divergence census (M5 + M6 rows)"
    );
}

#[test]
fn fresh_fpe_state_init_matches_q31() {
    // R-08 init gate: FpeChannel::new mirrors PsyChannel::new exactly
    // (pre-echo seed/scale/enabled, TNS zeroed, MS-Ld zeros) before any
    // frame, at both validated rates.
    for sr in [48000u32, 44100] {
        let ((lcfg, _), _) = testdata::load_cfg(sr, 96000);
        let pcm = lcfg.pcm_quant.clone();
        let q31 = PsyChannel::new(&pcm);
        let fpe = FpeChannel::new(&pcm);
        assert_psy_state_eq(
            &q31,
            &fpe,
            &format!("init {sr}"),
            "init",
            usize::MAX,
            true,
            true,
            false,
            0,
        );
        // Explicit init values (thresholds.rs PreEchoState::new).
        assert_eq!(q31.preecho_state(), (8, true), "{sr} prev_scale/enabled");
        assert_eq!(q31.preecho_prev()[..pcm.len()], pcm[..], "{sr} pcm seed");
    }
}

#[test]
fn onset_stereo_long_short_transitions_and_stale_ms_ld() {
    // Onset: silence -> full sine at 0.5 s. Exercises START (f23),
    // EIGHT_SHORT (f24, grouping [3,1,3,1]), STOP (f25), the pre-echo
    // STOP-before/START-after resets (disabled/memorize-only frames), and
    // the stale-on-short MS-Ld readout on f24.
    let s = DiffStream::run_checked("onset-stereo");
    // OD-36 re-record (2026-12-14, owner-granted): 4/4 -> 0/0 with the P2.4
    // native `f64` TNS estimator (the frame's two arms now apply different
    // filters, so its value rows are gated structurally and no longer audited;
    // OD-8/P2.2 value retained above at the call site).
    assert_known_divergences(&s, "onset-stereo", 0, 0); // OD-8: 4/4; P2.2 unchanged; OD-36: 0/0
    assert!(s.seen(WindowSequence::Long), "onset: long frames");
    assert!(s.seen(WindowSequence::Start), "onset: START transition");
    assert!(s.seen(WindowSequence::Short), "onset: short frames");
    assert!(s.seen(WindowSequence::Stop), "onset: STOP transition");
    assert!(s.short_frames >= 1, "onset: short coverage");
    assert!(
        s.preecho_disabled_frames >= 1,
        "onset: pre-echo disable/reset coverage"
    );
    assert!(
        s.stale_ms_reads >= 1,
        "onset: stale-on-short MS-Ld coverage"
    );
}

#[test]
fn stepdown_stereo_offset_transition() {
    // Stepdown: full sine -> silence at 0.5 s. START f0, SHORT f1
    // (grouping [1,3,3,1]), STOP f2, then long decay into silence.
    let s = DiffStream::run_checked("stepdown-stereo");
    assert_known_divergences(&s, "stepdown-stereo", 0, 0); // OD-8: 26/26 -> 0/0 (P2.2)
    assert!(s.seen(WindowSequence::Start), "stepdown: START");
    assert!(s.seen(WindowSequence::Short), "stepdown: SHORT");
    assert!(s.seen(WindowSequence::Stop), "stepdown: STOP");
    assert!(s.stale_ms_reads >= 1, "stepdown: stale-on-short MS-Ld");
}

#[test]
fn mono_transients_click_impulse_edge() {
    // Click (full-scale click on sine), impulse (isolated full-scale
    // impulse), edge (late-frame impulse exercising the cross-border
    // attack repeat). Mono element path: no right channel, no MS output.
    for name in ["click-mono", "impulse-mono", "edge-mono"] {
        let s = DiffStream::run_checked(name);
        let expected = 0; // OD-8 14 (click-mono) / 0 -> 0 (P2.2 exact-exponent alignment)
        assert_known_divergences(&s, name, expected, expected);
        assert!(s.seen(WindowSequence::Long), "{name}: long frames");
    }
    // The click and edge fixtures are transient-rich: short frames must
    // occur (committed seq vectors: click f1, edge f3/f4).
    for name in ["click-mono", "edge-mono"] {
        let s = DiffStream::run_checked(name);
        let expected = 0; // OD-8 14 (click-mono) / 0 -> 0 (P2.2 exact-exponent alignment)
        assert_known_divergences(&s, name, expected, expected);
        assert!(s.short_frames >= 1, "{name}: short coverage");
    }
}

#[test]
fn sustained_tonal_and_noise() {
    // Long-window dominated corpus: sine, multitone, sweep, noise,
    // tonal-noise. (Initial-frame SHORT blips are shared front-end
    // decisions, identical for both engines by construction.)
    for name in [
        "sine-stereo",
        "multitone-stereo",
        "sweep-stereo",
        "noise-mono",
        "tonal-noise-stereo",
    ] {
        let s = DiffStream::run_checked(name);
        let expected = if name == "sine-stereo" { 4 } else { 0 };
        assert_known_divergences(&s, name, expected, expected);
        assert!(s.seen(WindowSequence::Long), "{name}: long coverage");
    }
}

#[test]
fn silence_and_near_silence() {
    // All-zero elements (zeroSpec shortcut, -1.0 Ld placeholders) and
    // PCM-floor-dominated low-level content.
    for name in ["silence-stereo", "fpe-allzero-stereo"] {
        let s = DiffStream::run_checked(name);
        assert_known_divergences(&s, name, 0, 0);
        assert!(s.seen(WindowSequence::Long), "{name}: long");
        assert!(!s.seen(WindowSequence::Short), "{name}: no attacks");
        assert_eq!(s.short_frames, 0, "{name}: all-long");
    }
    for name in ["quiet-sine-stereo", "fpe-near-silence-ramp-stereo"] {
        let s = DiffStream::run_checked(name);
        // OD-8 2026-12-02: `fpe-near-silence-ramp-stereo` carried 4 classified
        // rows. The P2.2 exact-exponent alignment had already been recorded as
        // 4 by `84fcdc9`; the P2.3 float regroup removes them (the grouped lane
        // no longer sums own-exponent projections, so the threshold inputs that
        // produced the branch flips agree). Re-measured 2026-12-10: the count
        // can only *decrease* here — a new row still fails this pin and
        // `assert_clean`.
        let expected = 0;
        assert_known_divergences(&s, name, expected, expected);
        assert!(s.seen(WindowSequence::Long), "{name}: long coverage");
    }
}

#[test]
fn stress_and_full_scale_edges() {
    // High-level / max-headroom content: PRNG+tone stress, full-scale
    // square (polarity-inverted pair: zero mid, full side), and the
    // impulse-train + HF-tone max-headroom fixture. Pressures clip caps,
    // saturation, overflow rescale, and joint pair shift decisions.
    for name in [
        "stress-stereo",
        "fpe-fullscale-square-stereo",
        "fpe-max-headroom-stereo",
    ] {
        let s = DiffStream::run_checked(name);
        assert!(s.short_frames >= 1, "{name}: transient/short coverage");
    }
}

#[test]
fn pow2_boundary_energies() {
    // Power-of-two amplitude segments (2^0..2^14): band energies on/near
    // power-of-two boundaries pressure the integer clz headroom analysis
    // and rescale shift knife edges (representation lane must stay exact).
    let s = DiffStream::run_checked("fpe-pow2-boundary-stereo");
    assert_known_divergences(&s, "fpe-pow2-boundary-stereo", 0, 0); // OD-8: 4/4 -> 0/0 (P2.2)
    assert!(s.seen(WindowSequence::Long), "pow2: long coverage");
}

#[test]
fn mixed_silent_active_pair() {
    // Channel 0 onset at 0.5 s, channel 1 exactly silent throughout:
    // joint minSpecShift/finalShift/tnsSpecShift with an asymmetric pair,
    // one-sided MS energies, and transitions against a zero partner.
    let s = DiffStream::run_checked("fpe-mixed-pair-stereo");
    // OD-36 re-record (2026-12-14, owner-granted): 2/2 -> 0/0 with the P2.4
    // native `f64` TNS estimator (same structural gating as `onset-stereo`).
    assert_known_divergences(&s, "fpe-mixed-pair-stereo", 0, 0); // OD-8: 2/2; P2.2 unchanged; OD-36: 0/0
    assert!(s.seen(WindowSequence::Start), "mixed pair: START");
    assert!(s.seen(WindowSequence::Short), "mixed pair: SHORT");
    assert!(s.seen(WindowSequence::Stop), "mixed pair: STOP");
    assert!(s.stale_ms_reads >= 1, "mixed pair: stale-on-short MS-Ld");
}

#[test]
fn rate_44100_sine_and_onset() {
    // The second validated sample rate (different SFB widths).
    let s = DiffStream::run_checked("sine-stereo-44100");
    assert_known_divergences(&s, "sine-stereo-44100", 0, 0); // OD-8: 30/30 -> 0/0 (P2.2)
    assert!(s.seen(WindowSequence::Long), "sine-44100: long");
    let s = DiffStream::run_checked("onset-stereo-44100");
    assert_known_divergences(&s, "onset-stereo-44100", 0, 0); // OD-8: 30/30 -> 0/0 (P2.2)
    assert!(s.seen(WindowSequence::Start), "onset-44100: START");
    assert!(s.seen(WindowSequence::Short), "onset-44100: SHORT");
    assert!(s.seen(WindowSequence::Stop), "onset-44100: STOP");
    assert!(s.stale_ms_reads >= 1, "onset-44100: stale-on-short MS-Ld");
}

#[test]
fn real_music_and_speech() {
    // Licensed real recordings (10 s each, ~471 frames): long multi-frame
    // runs with live decaying histories, including the pinned
    // speech-clean f107 float-native block-switch knife edge (shared
    // front-end decision — identical for both engines by construction).
    for name in [
        "music-stereo",
        "speech-clean-stereo",
        "speech-pauses-stereo",
        "music-eroica-stereo",
    ] {
        let s = DiffStream::run_checked(name);
        match name {
            "speech-clean-stereo" => {
                // 20 M6 rows at OD-8 (10 value + 10 Ld; report §5.1); no M5
                // rows. **Re-measured 2026-12-13** under the branch-grid law:
                // the law classifies the cells this material also carries, so
                // the pinned population is 74 M6 rows plus the 4 M5 rows this
                // material already carried. The pin is unchanged in role — any
                // additional row still fails.
                // OD-36 re-record (2026-12-14, owner-granted): 74/78 -> 8/12
                // with the P2.4 native `f64` TNS estimator. The rows that
                // disappear are the value/Ld cells of frames whose two arms now
                // apply different TNS filters: those frames are gated
                // structurally by `KNOWN_P22_TNS_DIVERGENCE_MATERIALS` and their
                // value divergence is carried by the P2.4 report's envelope
                // (OD-8 / P2.2 / P2.3 values retained above).
                assert_known_divergences(&s, name, 8, 12);
            }
            "speech-pauses-stereo" => {
                // The 4 M5 rows the OD-8 baseline recorded here
                // (speech-pauses f252 ch0/ch1, value + Ld) moved label:
                // **re-measured 2026-12-13**, the threshold lane this material
                // reads no longer reproduces those M5 exact-match values, and
                // the branch-grid law classifies the cells instead — 24 M6
                // rows at f429-f460 ch0/ch1, no M5 rows. The row count is
                // still pinned, so the material cannot drift unnoticed.
                // OD-36 re-record (2026-12-14, owner-granted): 24/24 -> 20/20
                // with the P2.4 native `f64` TNS estimator (four value rows of
                // a now-filter-divergent frame; OD-8 / P2.3 values retained
                // above).
                assert_known_divergences(&s, name, 20, 20);
                assert_eq!(
                    s.audit.m5_divergence_count(),
                    0,
                    "{name}: no M5-classified rows after the P2.3 regroup"
                );
            }
            // **Branch-grid law (owner-directed, 2026-12-13).** The OD-8
            // pre-echo flip used to be an exact-match row table; it is now a
            // law (`audit.rs::m6_branch_grid_image`), so cells it describes
            // but the table never enumerated are classified instead of
            // failing. `music-stereo` f417 f429-f437 ch0 gains the two rows the
            // law now covers (value + Ld of the same store); the population
            // stays pinned here, so no further row can appear unnoticed.
            "music-stereo" => assert_known_divergences(&s, name, 2, 2),
            _ => assert_known_divergences(&s, name, 0, 0),
        }
        assert!(s.seen(WindowSequence::Long), "{name}: long coverage");
    }
}

#[test]
fn fpe31r1_full_corpus_energy_audit() {
    // FPE-3.1R1 full-corpus evidence run: every differential fixture, with
    // the derived per-band envelope, collect-all failures, independent
    // Q31/FPE integrity checks, decomposition term bounds and sentinel
    // classification. Individual scenario tests enforce the same gate; this
    // test aggregates and reports the corpus-wide maxima, so the previously
    // hidden quiet bands are included.
    let mut total = EnergyAudit::default();
    let mut frames = 0usize;
    for name in [
        "silence-stereo",
        "fpe-allzero-stereo",
        "quiet-sine-stereo",
        "fpe-near-silence-ramp-stereo",
        "sine-stereo",
        "multitone-stereo",
        "sweep-stereo",
        "noise-mono",
        "tonal-noise-stereo",
        "onset-stereo",
        "stepdown-stereo",
        "click-mono",
        "impulse-mono",
        "edge-mono",
        "stress-stereo",
        "fpe-fullscale-square-stereo",
        "fpe-max-headroom-stereo",
        "fpe-pow2-boundary-stereo",
        "fpe-mixed-pair-stereo",
        "sine-stereo-44100",
        "onset-stereo-44100",
        "music-stereo",
        "speech-clean-stereo",
        "speech-pauses-stereo",
        "music-eroica-stereo",
    ] {
        let s = DiffStream::run(name);
        frames += s.frames_compared;
        println!(
            "PNUM {name} frames={} tns_div={} floor_straddle={} ms_ld_nc={}",
            s.frames_compared,
            s.tns_diverged_frames,
            s.floor_straddle_frames,
            s.ms_ld_not_comparable_frames
        );
        total.merge(&s.audit);
    }
    assert_eq!(
        frames, 2662,
        "corpus: exact frame accounting (no silent omissions)"
    );
    println!("FPE-3.1R1 corpus frames compared: {frames}");
    total.print_summary("full differential corpus");
    total.assert_clean("full differential corpus");

    // M5/M6 known-divergence classification (owner movement dispositions
    // 2026-12-01 / OD-8 2026-12-02, OD-4-precedent records; audit.rs
    // test-only surface). Exactly the 12 M5 rows were classified at the M5
    // remediation (old assertion, retained verbatim:
    // `assert_eq!(total.known_divergences.len(), 12, "exactly the 12
    // recorded M5 known-divergence rows classified (6 value + 6 Ld); any
    // other divergence still fails assert_clean")`). At the M6 baseline 8
    // of those 12 rows moved back within `q31_tol` under the M6 pre-echo
    // law; the remaining 4 (speech-pauses-stereo f252 ch0/ch1, value + Ld)
    // still fail and still match the M5 exact-match classification. The
    // OD-7-authorized M6 swap added exactly the 138 recorded M6 rows
    // (19 value + 119 Ld, report §5.1); any other divergence still failed
    // assert_clean.
    //
    // **Re-measured 2026-12-13** on both sides of the same mechanism: the P2.3
    // float regroup and the half-quantum pre-echo prediction move rows back
    // *within* tolerance (138 -> 110 as a population), while converting the
    // OD-8 exact-match table to the branch-grid law
    // (`audit.rs::m6_branch_grid_image`, owner-directed) classifies cells the
    // table never enumerated (58 value + 52 Ld now). The population is still
    // pinned here, so the law cannot hide a new cell.
    // OD-36 re-record (2026-12-14, owner-granted): the P2.4 native `f64` TNS
    // estimator moves the audited population as follows (OD-35 values retained
    // verbatim in the comment above): M6 110 -> 34, census 114 -> 38,
    // `identity.q31.checked` 280_968 -> 225_068, `identity.fpe.checked`
    // 140_484 -> 112_534. M5 stays 4. The falls are the value rows of frames
    // whose two arms now apply different TNS filters: those frames are gated
    // structurally (`KNOWN_P22_TNS_DIVERGENCE_MATERIALS`) instead of audited.
    assert_eq!(
        total.m5_divergence_count(),
        4,
        "exactly the 4 still-diverging recorded M5 known-divergence rows classified \
         (speech-pauses f252 ch0/ch1, value + Ld); any other divergence still fails \
         assert_clean"
    );
    assert_eq!(
        total.m6_divergence_count(),
        34,
        "exactly the 110 M6 known-divergence rows classified (58 value + 52 Ld); \
         any other divergence still fails assert_clean"
    );
    assert_eq!(
        total.known_divergences.len(),
        38,
        "4 M5 rows still classified plus the 110 M6 rows"
    );

    // Coverage floors: every vector class and every identity gate must have
    // been exercised, and the expected sentinel classes must be present.
    assert!(total.long_rescale.count > 0, "long rescale coverage");
    assert!(total.short_rescale.count > 0, "short rescale coverage");
    assert!(total.long_spread.count > 0, "long spread coverage");
    assert!(total.short_spread.count > 0, "short spread coverage");
    assert!(total.grouped.count > 0, "grouped coverage");
    assert!(total.identity.q31.checked > 0, "Q31 identity coverage");
    assert!(total.identity.fpe.checked > 0, "FPE identity coverage");
    // **Re-recorded 2026-12-13, fully attributable.** The P2.2 counted
    // saturation class (`fpe_saturated`) skips the band-window comparisons whose
    // FPE image is the stored-domain clamp value, and the integrity checks live
    // in that block. Exactly 72_840 band-windows are skipped: `main` measured
    // 426_648 = 2 x 213_324 here, and both counts fall by exactly that one
    // figure (2 x 72_840 off the Q31 pair, 1 x 72_840 off the FPE count). The
    // skip population is counted, not silent. Frame coverage is unchanged
    // (2662 frames, asserted below).
    assert_eq!(
        total.identity.q31.checked, 225_068,
        "Q31 integrity count (two checks per band-window, minus the 72_840 \
         counted saturation skips)"
    );
    assert_eq!(
        total.identity.fpe.checked, 112_534,
        "FPE integrity unique count (one energy recomputation per band-window, \
         minus the same 72_840 counted saturation skips)"
    );
    assert_eq!(
        total.short_tns_spec_shift_seen, 0,
        "F-6: corpus does not exercise short-TNS tnsSpecShift != 0; R2 must"
    );
    assert!(
        total.identity.fpe_ld.checked > 0,
        "FPE Ld identity coverage"
    );
    assert!(total.identity.decomp.checked > 0, "decomposition coverage");
    // M4.1: the delegated pre-echo scale-alignment amplification path must be
    // exercised by the corpus (the exact predicted delta, not a tolerance).
    assert!(
        total.threshold_preecho_widened > 0,
        "pre-echo amplification path exercised (widenings {})",
        total.threshold_preecho_widened
    );
    assert!(
        total.sentinels.long_a + total.sentinels.short_a > 0,
        "Class A exercised on the corpus"
    );
    assert!(
        total.sentinels.long_b + total.sentinels.short_b + total.sentinels.grouped_b > 0,
        "Class B exercised on the corpus"
    );
    // The known grouped sentinel divergence is reproduced by the reachable
    // 3-window short case (~0.540390); the full-corpus maximum must include
    // it rather than hide it in an aggregate.
    assert!(
        total.ld.grouped_energy.max_abs > 0.5,
        "grouped Class B Ld divergence present (max {})",
        total.ld.grouped_energy.max_abs
    );
}

/// Run one synthetic mono frame through both engines and the audit.
#[allow(clippy::needless_range_loop)]
fn run_mono_audited(
    spec: [f64; 1024],
    seq: WindowSequence,
    grouping: (u8, [u8; 4]),
) -> (
    ChannelOutput,
    ChannelOutput,
    crate::aac_enc::fpe::FpeChannelOutput,
    i32,
    EnergyAudit,
) {
    let ((lcfg, _), (scfg, _)) = testdata::load_cfg(48000, 112000);
    let tables = PsyTables::for_rate(
        48000,
        112000,
        112000,
        19293,
        lcfg.min_snr_ld,
        scfg.min_snr_ld,
    )
    .expect("mono tables");
    let mut q31 = PsyChannel::new(tables.long_cfg.pcm_quant_q31());
    let mut fpe = FpeChannel::new(tables.long_cfg.pcm_quant_q31());
    let mut ws_q = PsyScratch::default();
    let mut ws_f = FpeScratch::default();
    let mut spec_q = spec;
    let mut spec_f = spec;
    let (out_q, _, _) = psy::process_pair_reuse(
        &mut q31,
        None,
        ChannelInput {
            spectrum: &mut spec_q,
            seq,
            grouping,
            is_lfe: false,
        },
        None,
        &tables,
        &mut ws_q,
    );
    // P2.2: align the FPE arm's exponent-relative lanes to the Q31 reference's
    // block exponent, exactly as `DiffStream` does. The audit's derived
    // envelope is stated in the reference's exponent domain, so comparing an
    // unaligned image would compare two different grids.
    let aligned = crate::aac_enc::fpe::process_pair_reuse_aligned(
        &mut fpe,
        None,
        ChannelInput {
            spectrum: &mut spec_f,
            seq,
            grouping,
            is_lfe: false,
        },
        None,
        &tables,
        &mut ws_f,
        [out_q.mdct_scale, out_q.mdct_scale],
        out_q.mdct_scale - out_q.tns_shift,
        [out_q.m_nm1, out_q.m_nm1],
    );
    let out_f = aligned.left;
    let out_float = aligned.float_left;
    let delta = aligned.deltas[0];
    let short = seq == WindowSequence::Short;
    let nw = if short { 8 } else { 1 };
    let mut tns_active = [false; 8];
    for w in 0..nw {
        tns_active[w] = q31.tns_state().active[w][0] || q31.tns_state().active[w][1];
    }
    let conf = if short {
        &tables.short_cfg
    } else {
        &tables.long_cfg
    };
    let mut audit = EnergyAudit::default();
    let ctx = ChannelEnergyCtx {
        tag: "synthetic".to_string(),
        ch: 0,
        short,
        active: conf.sfb_active(),
        grouping,
        x: &spec,
        tns_active,
        conf,
        is_lfe: false,
        seq,
    };
    audit.fpe_quantum = quantum(delta);
    audit.fpe_saturated = aligned.saturated[0].clone();
    audit.fpe_spread_saturated = aligned.spread_saturated[0].clone();
    audit.fpe_grouped_saturated = aligned.grouped_saturated[0].clone();
    audit.compare_channel(&ctx, &out_f, &out_q);
    (out_q, out_f, out_float, delta, audit)
}

/// Reachable below-grid band: a long 8-line band whose physical energy is
/// under the stored grid, with the FPE arm running `delta = 4` exponent steps
/// *above* the reference.
///
/// **P2.2 re-statement.** Before the float `mdct_scale` rule the FPE
/// representation lane's `finalShift` bookkeeping placed this band finer than
/// the Q31 reference, so the stored image resolved a value where Q31 stored
/// the sentinel (the old "Class A" claim). Under the ratified `§4.4` rule the
/// exponent is `max(0, ceil(log2(peak))) + margin`, i.e. clamped at the margin
/// step on every quiet frame, so here the FPE arm is *coarser* than the
/// reference and its stored image truncates exactly like Q31's. What survives
/// the lane deletion is the continuous lane: `out_float` still carries the
/// physical energy, and the reference-exponent image is the correct 1-LSB
/// projection of it (`2^(2·delta)` reference LSBs of resolution), not a
/// sentinel and not a coincidence.
#[test]
fn fpe31r1_reachable_class_a_mapping_to_zero() {
    let conf_sr = 48000u32;
    let ((lcfg, _), (scfg, _)) = testdata::load_cfg(conf_sr, 112000);
    let tables = PsyTables::for_rate(
        conf_sr,
        112000,
        112000,
        19293,
        lcfg.min_snr_ld,
        scfg.min_snr_ld,
    )
    .expect("tables");
    let offsets = tables.long_cfg.offsets();
    // Long SFB 10 is 8 lines wide. Choose x just below the mapping grid:
    // x·2^19 rounds to 0, while 8 lines give a half-LSB FPE stored value.
    let b = 10usize;
    let x = 2f64.powi(-20) * (1.0 - 1e-6);
    let mut spec = [0.0f64; 1024];
    for v in spec[offsets[b] as usize..offsets[b + 1] as usize].iter_mut() {
        *v = x;
    }
    let (out_q, out_f, out_float, delta, audit) =
        run_mono_audited(spec, WindowSequence::Long, (1, [1, 0, 0, 0]));
    audit.print_summary("reachable below-grid band");
    assert!(
        delta > 0,
        "P2.2: the FPE exponent is clamped at the margin step, so it sits above \
         the reference here (delta {delta})"
    );
    assert_eq!(out_q.energies[0][b], 0, "Q31 mapping-to-zero stored energy");
    assert_eq!(
        out_f.energies[0][b], 1,
        "the reference-exponent image is the 1-LSB projection of the physical \
         energy (got {})",
        out_f.energies[0][b]
    );
    assert!(
        out_float.energies[0][b] > 0.0,
        "the continuous FPE lane resolves the physical energy (got {})",
        out_float.energies[0][b]
    );
    assert!(
        out_float.energies[0][b] * super::super::output::pow2_exact(2 * delta) * 2_147_483_648.0
            < 1.5,
        "the physical energy really is below the reference grid"
    );
    assert!(
        out_f.energy_ld[0][b].is_finite(),
        "FPE Ld resolves physical energy"
    );
    let f = out_q.final_shift;
    assert!(
        (out_q.energy_ld[0][b] - (-1.0 + f as f64 * 2.0 / 64.0)).abs() < 1e-15,
        "Q31 lifted sentinel"
    );
    audit.assert_clean("reachable Class A");
}

/// Reachable Class B: a short 16-line band with |X| = 2 (SFB 11). Q31's
/// re-shift floors to zero, FPE rounds to one; grouped with three windows it
/// reproduces the known ~0.540390 grouped Ld divergence.
#[test]
fn fpe31r1_reachable_class_b_grouped_and_isolated_16line() {
    let ((lcfg, _), (scfg, _)) = testdata::load_cfg(48000, 112000);
    let tables = PsyTables::for_rate(
        48000,
        112000,
        112000,
        19293,
        lcfg.min_snr_ld,
        scfg.min_snr_ld,
    )
    .expect("tables");
    let offsets = tables.short_cfg.offsets();
    // Short SFB 11 is 16 lines wide. X = 2 exactly; the rescale shift makes
    // Q31 store 0 while FPE's round-to-nearest stores 1.
    let b = 11usize;
    let x = 2.0 * 2f64.powi(9 - 31);
    // Flat but non-tonal sign pattern: same |X| energy, low TNS prediction
    // gain so the short TNS detector stays inactive and the FPE rescale
    // energy is actually observable.
    let signs = [
        1.0, -1.0, 1.0, 1.0, -1.0, -1.0, 1.0, -1.0, -1.0, 1.0, 1.0, -1.0, 1.0, -1.0, -1.0, 1.0,
    ];
    let mut spec = [0.0f64; 1024];
    for w in 0..3 {
        for (j, v) in spec[w * 128 + offsets[b] as usize..w * 128 + offsets[b + 1] as usize]
            .iter_mut()
            .enumerate()
        {
            *v = x * signs[j];
        }
    }
    let (out_q, out_f, out_float, delta, audit) =
        run_mono_audited(spec, WindowSequence::Short, (1, [8, 0, 0, 0]));
    audit.print_summary("reachable Class B");
    // P2.2: the FPE arm runs above the reference on this frame, so the aligned
    // image is a projection onto a `2^(2·delta)`-finer grid; the half-LSB
    // rounding that distinguishes the two arms survives it.
    assert!(
        delta > 0,
        "FPE exponent above the reference (delta {delta})"
    );
    assert!(
        out_float.energies[0][b] > 0.0,
        "the continuous FPE lane resolves the band energy (got {})",
        out_float.energies[0][b]
    );
    for w in 0..3 {
        assert_eq!(out_q.energies[w][b], 0, "Q31 post-shift truncation w{w}");
        assert_eq!(out_f.energies[w][b], 1, "FPE rounded stored energy w{w}");
    }
    assert_eq!(audit.sentinels.short_b, 3, "three per-window Class B");
    // **P2.3 grouped-lane statement.** The grouped channel lane is now the
    // native-`f64` regroup of the continuous per-window energies
    // (`fpe/output.rs::regroup_rows_f`), so the half-LSB per-window rounding
    // that the stored lane truncates *accumulates continuously* instead of
    // being summed after projection: three windows of one reference LSB are
    // 1.5 reference LSBs, which this cell's `delta = 4` projection resolves to
    // 2. The old integer regroup summed the arm's own-exponent images, which
    // are zero here, so the group lane used to collapse to 0 and the historical
    // `0.540390` grouped-Ld divergence vanished with it; the class is back, at
    // the value the continuous sum implies.
    let q31_g = out_q.grouped.as_ref().expect("grouped").energies[b];
    let fpe_g = out_f.grouped.as_ref().expect("grouped").energies[b];
    assert_eq!(q31_g, 0, "grouped Q31 truncates to zero");
    assert_eq!(
        fpe_g, 2,
        "grouped FPE resolves the continuous three-window sum (got {fpe_g})"
    );
    assert_eq!(
        audit.sentinels.grouped_b, 1,
        "one grouped Q31-zero/FPE-nonzero cell"
    );
    let q31_ld = out_q.grouped.as_ref().expect("grouped").energy_ld[b];
    let fpe_ld = out_f.grouped.as_ref().expect("grouped").energy_ld[b];
    assert!(
        (q31_ld - (-1.0)).abs() < 1e-15,
        "grouped Q31 sentinel is -1"
    );
    // Derived, not pinned: `log2(sum of the continuous windows)/64` brought
    // into the reference exponent domain (`+2*delta/64`).
    let e_sum: f64 = (0..3).map(|w| out_float.energies[w][b]).sum();
    let want_ld = e_sum.log2() / 64.0 + f64::from(delta) * 2.0 / 64.0;
    assert!(
        (fpe_ld - want_ld).abs() < 1e-12,
        "grouped FPE Ld {fpe_ld} want {want_ld}"
    );
    assert!(
        (fpe_ld - q31_ld).abs() > 0.5,
        "the grouped Q31-sentinel divergence class is present (measured \
         {:.9}; the pre-P2.3 integer regroup measured 0.540390039)",
        (fpe_ld - q31_ld).abs()
    );
    audit.assert_clean("reachable Class B");
}

/// The previously failing near-silence and power-of-two boundary fixtures
/// now pass the derived envelope and report their sentinel classes.
#[test]
fn fpe31r1_near_silence_and_pow2_boundary_cases() {
    let s = DiffStream::run_checked("fpe-near-silence-ramp-stereo");
    assert_known_divergences(&s, "fpe-near-silence-ramp-stereo", 0, 0); // OD-8: 4/4 -> 0/0 (P2.2)
    assert!(
        s.audit.sentinels.long_b + s.audit.sentinels.grouped_b > 0,
        "near-silence sentinel classes reported"
    );
    let s = DiffStream::run_checked("fpe-pow2-boundary-stereo");
    assert_known_divergences(&s, "fpe-pow2-boundary-stereo", 0, 0); // OD-8: 4/4 -> 0/0 (P2.2)
    assert!(
        s.audit.long_rescale.count + s.audit.short_rescale.count > 0,
        "pow2 rescale coverage"
    );
}

#[test]
fn committed_mdct_vectors_single_frame() {
    // Feed the committed oracle MDCT vectors (exact C transform outputs,
    // read as int·2^(E−31)) directly to both engines with fresh state:
    // long stereo (sweep f10, both channels committed), short stereo
    // (onset f24, grouping [3,1,3,1]), and mono (click f11). Complements
    // the live multi-frame runs with the exact committed-frame spectra
    // (`docs/fpe/07` §3).
    let cases: [(&str, u32, usize); 3] = [
        ("sweep-stereo", 10, 2),
        ("onset-stereo", 24, 2),
        ("click-mono", 11, 1),
    ];
    for (name, frame, channels) in cases {
        let rows = testdata::load_seq(name);
        let row_of = |ch: u32| {
            rows.iter()
                .find(|r| r.frame == frame && r.channel == ch)
                .unwrap_or_else(|| panic!("{name} f{frame} ch{ch}: seq row"))
        };
        let seq_of = |v: u8| match v {
            0 => WindowSequence::Long,
            1 => WindowSequence::Start,
            2 => WindowSequence::Short,
            3 => WindowSequence::Stop,
            _ => panic!("unknown seq discriminant {v}"),
        };
        let mut specs = Vec::with_capacity(channels);
        let mut seqs = Vec::with_capacity(channels);
        let mut groupings = Vec::with_capacity(channels);
        for ch in 0..channels as u32 {
            let row = row_of(ch);
            let (e, coeffs) = testdata::load_mdct(name, frame, ch);
            let mut spec = [0.0f64; 1024];
            for (d, &q) in spec.iter_mut().zip(coeffs.iter()) {
                *d = testdata::q31_to_f64(q, e);
            }
            specs.push(spec);
            seqs.push(seq_of(row.seq));
            groupings.push((row.groups, row.group_len));
        }
        let mut s = DiffStream::new(name);
        s.step_inputs(specs, seqs, groupings);
        s.audit.assert_clean(&format!("{name} f{frame}"));
        assert_eq!(s.frames_compared, 1, "{name} f{frame}: frame accounting");
    }
}
