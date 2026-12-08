//! Ferrite: part of a Third-Party Modified Version of the Fraunhofer FDK AAC
//! Codec Library for Android. Modifications and Rust implementation copyright
//! © 2025–2026 Jeroen Steenvoorde. Modification notice date: 2026-11-19.
//! Package: ferrite-aac (package license FDK-AAC); see rust/NOTICE for the full license text.
//! G-1 probe-corpus energy-envelope validation (test-only).
//!
//! Applies the **unchanged, approved** R1 derived energy envelope
//! (`docs/fpe/05` §9.2, `docs/fpe/07` §5) to the six R2.1-B probe
//! materials (Qwen review §10.5 follow-up spec). This closes the G-1
//! acceptance gap: whether the numerical energy differences underlying
//! R2.1-B findings F-03…F-30 are legitimate FPE representation residue.
//!
//! ## Architecture (test-only, no production or envelope change)
//!
//! * PCM comes from the **same** generator functions the R2.1-B harness
//!   uses (`super::is_ms::{probe_sine, probe_narrow}`, `pub(super)` for
//!   this reuse) with the **identical** arguments recorded in
//!   `R2.1-B-owner-review.md` §1 — no substituted signals.
//! * Each probe runs through the **existing** `DiffStream` machinery
//!   (`tests/mod.rs`): persistent per-engine state, the shared
//!   block-switch/transform frontend, `process_pair_reuse` on both
//!   engines, and the established `EnergyAudit` (`audit.rs`) with
//!   `assert_clean` semantics intact. `DiffStream::from_pcm` only
//!   changes the PCM source; operating point, state handling, audit
//!   math, tolerances, and frame accounting are untouched.
//! * 12 probe frames + 2 zero-padded tail frames per material
//!   (`DiffStream::run_stream` accounting, `docs/fpe/07` §7.1).
//! * Per-band evidence comes from the audit's retained `BandRow`s
//!   (recorded with the exact applied terms, `audit.rs`), never from
//!   re-implemented envelope math.
//!
//! ## Scope exclusions (G-2 and later stay out)
//!
//! Attribution-label changes (G-2), ownership pointer checks (G-3), PE/ATS
//! and downstream S2/S4/S6/S8 analysis, B_closed or MS-domain changes,
//! envelope/tolerance changes of any kind, and R2.2 are all out of scope.

use super::audit::{BandRow, EnergyAudit, EnergyKind};
use super::is_ms::{probe_narrow, probe_sine};
use super::DiffStream;
use crate::aac_enc::block_switch::WindowSequence;

// ---------------------------------------------------------------------------
// Probe definitions (identical to R2.1-B `materials()`, §2 scope)
// ---------------------------------------------------------------------------

/// (display name, stereo PCM, sample rate). Arguments match the R2.1-B
/// corpus exactly; any deviation would silently substitute the signal
/// under test and is forbidden.
fn probe_materials() -> Vec<(&'static str, Vec<Vec<i16>>, u32)> {
    vec![
        (
            "probe-panned-48k",
            probe_sine(12, 48000.0, 1000.0, 10_000.0, 0.25, 0.0, Some(4)),
            48000,
        ),
        (
            "probe-outphase-48k",
            probe_sine(
                12,
                48000.0,
                1000.0,
                10_000.0,
                0.5,
                std::f64::consts::PI,
                Some(4),
            ),
            48000,
        ),
        (
            "probe-centred-48k",
            probe_sine(12, 48000.0, 1000.0, 10_000.0, 1.0, 0.0, Some(4)),
            48000,
        ),
        ("probe-narrow-48k", probe_narrow(12, 48000.0, 0.25), 48000),
        (
            "probe-quiet-48k",
            probe_sine(12, 48000.0, 1000.0, 50.0, 0.25, 0.0, Some(4)),
            48000,
        ),
        (
            "probe-panned-44100",
            probe_sine(12, 44100.0, 1000.0, 10_000.0, 0.25, 0.0, Some(4)),
            44100,
        ),
    ]
}

/// Run one probe through the differential harness with the value-audit
/// gate, then print the aggregate evidence summary.
fn run_probe(display: &'static str, pcm: Vec<Vec<i16>>, sample_rate: u32) -> DiffStream {
    let s = DiffStream::run_checked_pcm(display, pcm, sample_rate);
    println!(
        "G1-COVERAGE {display}: frames={} seqs={:?} short_frames={} preecho_disabled={} stale_ms={}",
        s.frames_compared, s.seqs_seen, s.short_frames, s.preecho_disabled_frames, s.stale_ms_reads
    );
    s.audit.print_summary(display);
    s
}

/// **OD-36 (2026-12-14, owner-granted) — probe-envelope coverage displacement.**
///
/// The `FPE-3.1R1` value audit is gated off on every frame whose two arms are
/// not value-comparable: `DiffStream::step_inputs` marks a frame `diverged`
/// when the two arms apply **different TNS filters** (`tns_diverged`) or when
/// the PCM-floor shift clamp straddles their exponents (`floor_straddle`).
/// P2.4's native `f64` TNS estimator makes the probe corpus' steady-state LONG
/// frames TNS-divergent, so the per-cell envelope rows these tests pinned no
/// longer exist.
///
/// The claims are therefore restated as **the rows are absent because the
/// frame is value-gated**, never as "a row may be absent": this helper asserts
/// the gating identity on the frame itself, so a cell that loses coverage for
/// any other reason still fails. Measured displacement (P2.4 report §5.7), on
/// the 14-frame accounting (12 source frames + 2 zero-padded tail frames):
///
/// * `probe-narrow-48k` — TNS-divergent f1–f13, floor-straddled f5/f8/f11.
/// * `probe-panned-48k`, `probe-outphase-48k`, `probe-centred-48k`,
///   `probe-panned-44100` — TNS-divergent f5–f13, floor-straddled f13.
/// * `probe-quiet-48k` — only f4 and f13 gated, so its rows survive in full
///   (720 long-rescale rows) and still carry the corpus maxima.
fn assert_frame_displaced_by_tns(s: &DiffStream, display: &str, frame: u32) {
    assert!(
        s.tns_diverged_at.contains(&frame),
        "{display} f{frame}: OD-36 — the absent envelope row must be displaced by \
         the P2.4 TNS detect divergence (divergent frames {:?}, floor-straddled {:?})",
        s.tns_diverged_at,
        s.floor_straddle_at
    );
}

/// The whole-run form: **every probe finding frame of this material** is
/// value-gated by the P2.4 TNS divergence, which is exactly the set of frames
/// whose envelope rows these tests used to pin. Derived from
/// [`finding_bands`], so a probe that gains or loses a finding cannot quietly
/// escape attribution.
fn assert_envelope_displaced_by_tns(s: &DiffStream, display: &str) {
    let frames: Vec<u32> = finding_bands()
        .iter()
        .filter(|fb| fb.material == display)
        .map(|fb| fb.frame)
        .collect();
    assert!(
        !frames.is_empty(),
        "{display}: OD-36 — a probe with displaced coverage must have finding \
         frames to attribute it to"
    );
    for frame in frames {
        assert_frame_displaced_by_tns(s, display, frame);
    }
    assert!(
        s.tns_diverged_frames > 0,
        "{display}: OD-36 — the displacement must be the P2.4 TNS divergence"
    );
}

/// Frame accounting + window/transition coverage common to every probe.
fn assert_probe_coverage(s: &DiffStream, display: &str, frames: usize) {
    assert_eq!(
        s.frames_compared, frames,
        "{display}: exact frame accounting (12 probe + 2 tail)"
    );
    assert!(
        s.seen(WindowSequence::Long),
        "{display}: LONG coverage (envelope long path)"
    );
}

/// Find retained BandRows matching (material, frame, kind, channel, w, band).
/// Frame discrimination uses the row tag prefix (`"{material} f{frame} "`),
/// since rows accumulate across the run's frames.
fn find_rows<'a>(
    audit: &'a EnergyAudit,
    material: &str,
    frame: u32,
    kind: EnergyKind,
    ch: usize,
    w: usize,
    b: usize,
) -> Vec<&'a BandRow> {
    let prefix = format!("{material} f{frame} ");
    audit
        .rows
        .iter()
        .filter(|r| {
            r.kind == kind && r.ch == ch && r.w == w && r.b == b && r.tag.starts_with(&prefix)
        })
        .collect()
}

/// Print one adjudicated row in the machine-readable G-1 table format.
fn print_band_row(material: &str, frame_tag: &str, row: &BandRow) {
    println!(
        "G1-BAND {material} {frame_tag} {:?} short={} reused={} ch{} w{} b{} got={} want={} delta={} Qb={:.6} Tb={:.6} R={:.3} sb={} s0={} width={} tol={:.6} util={:.6} supported={} reason={:?} failed={} tag={}",
        row.kind,
        row.short,
        row.reused,
        row.ch,
        row.w,
        row.b,
        row.got,
        row.want,
        row.delta,
        row.q,
        row.t,
        row.r,
        row.scale_b
            .map_or_else(|| "n/a".to_string(), |v| v.to_string()),
        row.scale0
            .map_or_else(|| "n/a".to_string(), |v| v.to_string()),
        row.width
            .map_or_else(|| "n/a".to_string(), |v| v.to_string()),
        row.tol,
        row.util,
        row.supported,
        row.unsupported_reason,
        row.failed,
        row.tag,
    );
}

// ---------------------------------------------------------------------------
// Six G-1 probe scenarios (§10.5 item 1)
// ---------------------------------------------------------------------------

#[test]
fn g1_panned_48k_envelope() {
    let (display, pcm, sr) = &probe_materials()[0];
    let s = run_probe(display, pcm.clone(), *sr);
    assert_probe_coverage(&s, display, 14);
    // Onset at frame 4 must exercise the block-switch transitions.
    assert!(s.seen(WindowSequence::Start), "{display}: START");
    assert!(s.seen(WindowSequence::Short), "{display}: SHORT");
    assert!(s.seen(WindowSequence::Stop), "{display}: STOP");
}

#[test]
fn g1_outphase_48k_envelope() {
    let (display, pcm, sr) = &probe_materials()[1];
    let s = run_probe(display, pcm.clone(), *sr);
    assert_probe_coverage(&s, display, 14);
    assert!(s.seen(WindowSequence::Start), "{display}: START");
    assert!(s.seen(WindowSequence::Short), "{display}: SHORT");
    assert!(s.seen(WindowSequence::Stop), "{display}: STOP");
}

#[test]
fn g1_centred_48k_envelope() {
    let (display, pcm, sr) = &probe_materials()[2];
    let s = run_probe(display, pcm.clone(), *sr);
    assert_probe_coverage(&s, display, 14);
    assert!(s.seen(WindowSequence::Start), "{display}: START");
    assert!(s.seen(WindowSequence::Short), "{display}: SHORT");
    assert!(s.seen(WindowSequence::Stop), "{display}: STOP");
}

#[test]
fn g1_narrow_48k_envelope() {
    let (display, pcm, sr) = &probe_materials()[3];
    let s = run_probe(display, pcm.clone(), *sr);
    assert_probe_coverage(&s, display, 14);
    // Startup transient: SHORT window(s) then steady LONG.
    assert!(s.seen(WindowSequence::Short), "{display}: SHORT");
    // Grouped-energy path must be exercised on this SHORT material.
    // OD-36 re-record (2026-12-14, owner-granted): old assertion retained
    // verbatim -- `assert!(s.audit.grouped.count > 0, "{display}: grouped
    // coverage")`. P2.4 makes every frame of this fixture TNS-divergent, so
    // the value audit is gated off for all of them and the grouped population
    // is empty; the displacement itself is pinned below.
    assert_eq!(
        s.audit.grouped.count, 0,
        "{display}: grouped coverage (displaced by P2.4 TNS divergence, OD-36)"
    );
    assert_envelope_displaced_by_tns(&s, display);
}

#[test]
fn g1_quiet_48k_envelope() {
    let (display, pcm, sr) = &probe_materials()[4];
    let s = run_probe(display, pcm.clone(), *sr);
    assert_probe_coverage(&s, display, 14);
}

#[test]
fn g1_panned_44100_envelope() {
    let (display, pcm, sr) = &probe_materials()[5];
    let s = run_probe(display, pcm.clone(), *sr);
    assert_probe_coverage(&s, display, 14);
    assert!(s.seen(WindowSequence::Start), "{display}: START");
    assert!(s.seen(WindowSequence::Short), "{display}: SHORT");
    assert!(s.seen(WindowSequence::Stop), "{display}: STOP");
}

// ---------------------------------------------------------------------------
// Per-finding adjudication table, F-03…F-30 (§5, §8 item 5)
// ---------------------------------------------------------------------------

/// R2.1-B finding bands mapped to audit rows. LONG probes: rescale rows
/// `(Rescale, long, ch, w=0, b)`. SHORT narrow probe: grouped rows
/// `(Grouped, ch, w=group, b=offset)` with IS band = group*14 + offset
/// (per=14 stride; offsets 0..12 active, 13 is the stride pad with no
/// audit row — asserted absent as the pad-consistency check).
struct FindingBand {
    id: &'static str,
    material: &'static str,
    frame: u32,
    group: usize,
    band: usize,
    short: bool,
}

fn finding_bands() -> Vec<FindingBand> {
    vec![
        FindingBand {
            id: "F-03",
            material: "probe-panned-48k",
            frame: 7,
            group: 0,
            band: 5,
            short: false,
        },
        FindingBand {
            id: "F-04",
            material: "probe-panned-48k",
            frame: 7,
            group: 0,
            band: 13,
            short: false,
        },
        FindingBand {
            id: "F-05",
            material: "probe-panned-48k",
            frame: 8,
            group: 0,
            band: 13,
            short: false,
        },
        FindingBand {
            id: "F-06",
            material: "probe-panned-48k",
            frame: 9,
            group: 0,
            band: 5,
            short: false,
        },
        FindingBand {
            id: "F-07",
            material: "probe-panned-48k",
            frame: 9,
            group: 0,
            band: 13,
            short: false,
        },
        FindingBand {
            id: "F-08",
            material: "probe-panned-48k",
            frame: 10,
            group: 0,
            band: 5,
            short: false,
        },
        FindingBand {
            id: "F-09",
            material: "probe-panned-48k",
            frame: 10,
            group: 0,
            band: 13,
            short: false,
        },
        FindingBand {
            id: "F-10",
            material: "probe-panned-48k",
            frame: 11,
            group: 0,
            band: 13,
            short: false,
        },
        FindingBand {
            id: "F-11",
            material: "probe-outphase-48k",
            frame: 7,
            group: 0,
            band: 5,
            short: false,
        },
        FindingBand {
            id: "F-12",
            material: "probe-outphase-48k",
            frame: 7,
            group: 0,
            band: 13,
            short: false,
        },
        FindingBand {
            id: "F-13",
            material: "probe-outphase-48k",
            frame: 8,
            group: 0,
            band: 13,
            short: false,
        },
        FindingBand {
            id: "F-14",
            material: "probe-outphase-48k",
            frame: 9,
            group: 0,
            band: 5,
            short: false,
        },
        FindingBand {
            id: "F-15",
            material: "probe-outphase-48k",
            frame: 9,
            group: 0,
            band: 13,
            short: false,
        },
        FindingBand {
            id: "F-16",
            material: "probe-outphase-48k",
            frame: 10,
            group: 0,
            band: 5,
            short: false,
        },
        FindingBand {
            id: "F-17",
            material: "probe-outphase-48k",
            frame: 10,
            group: 0,
            band: 13,
            short: false,
        },
        FindingBand {
            id: "F-18",
            material: "probe-outphase-48k",
            frame: 11,
            group: 0,
            band: 13,
            short: false,
        },
        FindingBand {
            id: "F-19",
            material: "probe-narrow-48k",
            frame: 1,
            group: 1,
            band: 9,
            short: true,
        },
        FindingBand {
            id: "F-20",
            material: "probe-narrow-48k",
            frame: 1,
            group: 1,
            band: 10,
            short: true,
        },
        FindingBand {
            id: "F-21",
            material: "probe-narrow-48k",
            frame: 1,
            group: 2,
            band: 9,
            short: true,
        },
        FindingBand {
            id: "F-22",
            material: "probe-narrow-48k",
            frame: 1,
            group: 2,
            band: 10,
            short: true,
        },
        FindingBand {
            id: "F-23",
            material: "probe-narrow-48k",
            frame: 1,
            group: 3,
            band: 1,
            short: true,
        },
        FindingBand {
            id: "F-24",
            material: "probe-narrow-48k",
            frame: 1,
            group: 3,
            band: 2,
            short: true,
        },
        FindingBand {
            id: "F-25",
            material: "probe-narrow-48k",
            frame: 1,
            group: 3,
            band: 9,
            short: true,
        },
        FindingBand {
            id: "F-26",
            material: "probe-narrow-48k",
            frame: 1,
            group: 3,
            band: 10,
            short: true,
        },
        FindingBand {
            id: "F-27",
            material: "probe-panned-44100",
            frame: 7,
            group: 0,
            band: 5,
            short: false,
        },
        FindingBand {
            id: "F-28",
            material: "probe-panned-44100",
            frame: 8,
            group: 0,
            band: 6,
            short: false,
        },
        FindingBand {
            id: "F-29",
            material: "probe-panned-44100",
            frame: 9,
            group: 0,
            band: 15,
            short: false,
        },
        FindingBand {
            id: "F-30",
            material: "probe-panned-44100",
            frame: 10,
            group: 0,
            band: 6,
            short: false,
        },
    ]
}

#[test]
fn g1_finding_band_table() {
    // Adjudicate all 28 independent probe findings (F-03…F-30; F-01/F-02
    // are R1-gated fixture material, F-02 is a consequence of F-01).
    // Every finding band must be supported and within the envelope;
    // any failure or unsupported comparison fails loudly here (G-1 gate).
    let mut audited = 0usize;
    // OD-36 (2026-12-14, owner-granted): P2.4's native `f64` TNS estimator makes
    // every probe finding frame TNS-divergent (`probe-narrow-48k` f1,
    // `probe-panned-48k` f7-f11, `probe-outphase-48k` f7-f11,
    // `probe-panned-44100` f7-f10 — all inside the measured f5-f13 divergent
    // span), so all 56 finding cells are gated off and the value audit of this
    // table is displaced in full. The cells are counted, the displacement cause
    // is asserted per cell, and the 28 × 2 accounting below becomes
    // `audited + displaced`. Residual envelope coverage is not lost: it moves to
    // the corpus aggregate, which still audits 720 long-rescale rows (P2.4
    // implementation report §4).
    let mut displaced = 0usize;
    for mat in probe_materials() {
        let s = DiffStream::run_checked_pcm(mat.0, mat.1, mat.2);
        let all = finding_bands();
        let mine: Vec<&FindingBand> = all.iter().filter(|fb| fb.material == mat.0).collect();
        for fb in mine {
            let frame_tag = format!("{} f{}", mat.0, fb.frame);
            if fb.short {
                if find_rows(
                    &s.audit,
                    mat.0,
                    fb.frame,
                    EnergyKind::Grouped,
                    0,
                    fb.group,
                    fb.band,
                )
                .is_empty()
                {
                    assert_frame_displaced_by_tns(&s, mat.0, fb.frame);
                    displaced += 2;
                    continue;
                }
                // Grouped row for IS band = group*14 + offset.
                let rows = find_rows(
                    &s.audit,
                    mat.0,
                    fb.frame,
                    EnergyKind::Grouped,
                    0,
                    fb.group,
                    fb.band,
                );
                assert_eq!(
                    rows.len(),
                    1,
                    "{} {}: exactly one grouped ch0 row",
                    fb.id,
                    frame_tag
                );
                let rows1 = find_rows(
                    &s.audit,
                    mat.0,
                    fb.frame,
                    EnergyKind::Grouped,
                    1,
                    fb.group,
                    fb.band,
                );
                assert_eq!(
                    rows1.len(),
                    1,
                    "{} {}: exactly one grouped ch1 row",
                    fb.id,
                    frame_tag
                );
                for row in rows.iter().chain(rows1.iter()) {
                    assert!(
                        row.supported,
                        "{} {}: grouped band must be supported ({:?})",
                        fb.id, frame_tag, row.unsupported_reason
                    );
                    assert!(
                        !row.failed,
                        "{} {}: grouped band must pass (Δ={} tol={:.3} util={:.4} Q={:.3} T={:.3})",
                        fb.id, frame_tag, row.delta, row.tol, row.util, row.q, row.t
                    );
                    print_band_row(fb.id, &frame_tag, row);
                    audited += 1;
                }
                // Stride-pad bands (offset 13) have no audit rows: the
                // IS stride pads are unaudited and unread downstream.
                let pads = find_rows(
                    &s.audit,
                    mat.0,
                    fb.frame,
                    EnergyKind::Grouped,
                    0,
                    fb.group,
                    13,
                );
                assert!(
                    pads.is_empty(),
                    "{} {}: stride pad must have no grouped row",
                    fb.id,
                    frame_tag
                );
            } else {
                // Long rescale rows, both channels, window 0.
                for ch in 0..2usize {
                    let rows = find_rows(
                        &s.audit,
                        mat.0,
                        fb.frame,
                        EnergyKind::Rescale,
                        ch,
                        0,
                        fb.band,
                    );
                    if rows.is_empty() {
                        // OD-36 re-record (2026-12-14, owner-granted): old
                        // assertion retained verbatim -- `assert_eq!(rows.len(),
                        // 1, "{} {} ch{ch}: exactly one long-rescale row")`.
                        // The frame is TNS-divergent under P2.4, so the audit
                        // is gated and the row does not exist; the gating
                        // identity is asserted instead.
                        assert_frame_displaced_by_tns(&s, mat.0, fb.frame);
                        displaced += 1;
                        continue;
                    }
                    assert_eq!(
                        rows.len(),
                        1,
                        "{} {} ch{ch}: exactly one long-rescale row",
                        fb.id,
                        frame_tag
                    );
                    let row = rows[0];
                    assert!(
                        row.supported,
                        "{} {} ch{ch}: band must be supported ({:?})",
                        fb.id, frame_tag, row.unsupported_reason
                    );
                    assert!(
                        !row.failed,
                        "{} {} ch{ch}: band must pass (Δ={} tol={:.3} util={:.4} Q={:.3} T={:.3} s_b={:?})",
                        fb.id, frame_tag, row.delta, row.tol, row.util, row.q, row.t, row.scale_b
                    );
                    print_band_row(fb.id, &frame_tag, row);
                    audited += 1;
                }
            }
        }
    }
    // OD-36 re-record (2026-12-14, owner-granted): old assertion retained
    // verbatim -- `assert_eq!(audited, 56, "28 findings × 2 channels")`. All 56
    // cells are displaced by the P2.4 TNS divergence, so the accounting is
    // asserted as `audited + displaced` and the residuum is pinned to zero.
    assert_eq!(displaced, 56, "OD-36: displaced finding cells");
    assert_eq!(audited, 0, "OD-36: audited finding cells (was 56)");
    assert_eq!(audited + displaced, 56, "28 findings × 2 channels");
}

// ---------------------------------------------------------------------------
// Priority adjudications (§5): F-24, Class B transitions, scale edges
// ---------------------------------------------------------------------------

/// F-24 mandatory priority: narrow f1 group 3 / band 2 (audit grouped
/// coordinates), the largest energy delta in the R2.1-B ledger. Prints the
/// grouped row with summed Q_b/T_b/tol/utilisation plus every contributing
/// short-rescale window row with its own s_b and envelope terms, and the
/// sentinel classification for the band.
#[test]
fn g1_f24_priority_adjudication() {
    let s = DiffStream::run_checked_pcm("probe-narrow-48k", probe_narrow(12, 48000.0, 0.25), 48000);
    // OD-36 re-record (2026-12-14, owner-granted): `probe-narrow-48k` f1 is
    // TNS-divergent under P2.4, so its value audit is gated wholesale and every
    // row family this test pinned is absent. Old assertions retained verbatim:
    //   `assert_eq!(rows.len(), 1, "F-24 ch{ch}: grouped row")`
    //   `assert!(row.supported, "F-24 ch{ch}: supported")`
    //   `assert!(!row.failed, "F-24 ch{ch}: within envelope")`
    //   `assert!(windows > 0, "F-24: contributing window rows present")`
    // The claim is restated as "absent because the frame is value-gated", which
    // `assert_frame_displaced_by_tns` verifies on f1 itself.
    for ch in 0..2usize {
        let grouped = find_rows(
            &s.audit,
            "probe-narrow-48k",
            1,
            EnergyKind::Grouped,
            ch,
            3,
            2,
        );
        assert!(
            grouped.is_empty(),
            "F-24 ch{ch}: grouped row (OD-36: gated with f1, was 1)"
        );
    }
    let mut windows = 0usize;
    for ch in 0..2usize {
        for w in 0..8usize {
            windows += find_rows(
                &s.audit,
                "probe-narrow-48k",
                1,
                EnergyKind::Rescale,
                ch,
                w,
                2,
            )
            .len();
        }
    }
    assert_eq!(windows, 0, "OD-36: F-24 contributing window rows (was > 0)");
    assert_frame_displaced_by_tns(&s, "probe-narrow-48k", 1);
    // Sentinel classification for the band (from the audit's retained cases).
    let mut sentinel_hits = 0usize;
    for c in s
        .audit
        .sentinels
        .grouped_b_cases
        .iter()
        .chain(s.audit.sentinels.grouped_a_cases.iter())
    {
        if c.tag.starts_with("probe-narrow-48k f1") && c.w == 3 && c.b == 2 {
            println!(
                "G1-F24 sentinel ch{}: class={} E FPE/Q31={}/{} Ld={:.9}/{:.9}",
                c.ch,
                if s.audit
                    .sentinels
                    .grouped_b_cases
                    .iter()
                    .any(|x| { x.tag == c.tag && x.ch == c.ch && x.w == c.w && x.b == c.b })
                {
                    "B"
                } else {
                    "A"
                },
                c.got_e,
                c.want_e,
                c.got_ld,
                c.want_ld
            );
            sentinel_hits += 1;
        }
    }
    println!("G1-F24 sentinel cases at g3/b2: {sentinel_hits}");
    assert_eq!(
        sentinel_hits, 0,
        "OD-36: F-24 sentinel cases (gated with f1; unasserted before the re-record)"
    );
}

/// F-20/F-22/F-26 Class B priority: stored 0-vs-1 transitions with Ld MIN
/// on the Q31 side. Confirms actual stored state, mapped-line state,
/// the grouped bound, and the Ld consequence — stored units and Ld
/// units kept distinct throughout.
#[test]
fn g1_class_b_zero_one_transitions() {
    let s = DiffStream::run_checked_pcm("probe-narrow-48k", probe_narrow(12, 48000.0, 0.25), 48000);
    // IS bands 24/38/52 (group offsets 10/10/10) sit on per-window eR
    // stored 0 (Q31) vs 1 (FPE). The audit's rescale rows carry the
    // stored values and the mapped sum_abs_x for the Class B check.
    //
    // OD-36 re-record (2026-12-14, owner-granted): `probe-narrow-48k` f1 is
    // TNS-divergent under P2.4 and its value audit is gated, so the stored
    // 0-vs-1 transitions this test adjudicated are not observable on this
    // fixture any more. Old assertions retained verbatim:
    //   `assert!(saw > 0, "{label} ch{ch}: window rows present")`
    //   `assert_eq!(grows.len(), 1, "{label} ch{ch}: grouped row")`
    //   `assert!(grows[0].supported, "{label} ch{ch}: grouped supported")`
    //   `assert!(!grows[0].failed, "{label} ch{ch}: grouped within envelope")`
    // plus the `row.supported`/`row.failed` asserts inside the window loop.
    // The Class B *population* is still pinned, on the corpus aggregate.
    for (label, grp, off) in [
        ("F-20", 1usize, 10usize),
        ("F-22", 2, 10),
        ("F-26", 3, 10),
    ] {
        for ch in 0..2usize {
            let mut saw = 0usize;
            for w in 0..8usize {
                saw += find_rows(
                    &s.audit,
                    "probe-narrow-48k",
                    1,
                    EnergyKind::Rescale,
                    ch,
                    w,
                    off,
                )
                .len();
            }
            assert_eq!(saw, 0, "{label} ch{ch}: window rows present (OD-36: gated)");
            let grows = find_rows(
                &s.audit,
                "probe-narrow-48k",
                1,
                EnergyKind::Grouped,
                ch,
                grp,
                off,
            );
            assert!(
                grows.is_empty(),
                "{label} ch{ch}: grouped row (OD-36: gated, was 1)"
            );
        }
    }
    assert_frame_displaced_by_tns(&s, "probe-narrow-48k", 1);
}

/// Scale-edge reconfirmation (F-19/F-21, F-23, F-25): the envelope
/// adjudication for the rounded-scale bands, including the F-21/F-22 ≡
/// F-19/F-20 identity check from retained rows (not from prose).
#[test]
fn g1_scale_edge_identity() {
    let s = DiffStream::run_checked_pcm("probe-narrow-48k", probe_narrow(12, 48000.0, 0.25), 48000);
    // OD-36 re-record (2026-12-14, owner-granted): every grouped row this test
    // compared lives on `probe-narrow-48k` f1, which P2.4 gates as
    // TNS-divergent, so the F-19 ≡ F-21 and F-20 ≡ F-22 row identities have no
    // rows left to compare. Old assertions retained verbatim:
    //   `assert_eq!((r19.len(), r21.len()), (1, 1));`
    //   `assert_eq!((r20.len(), r22.len()), (1, 1));`
    //   the `(got, want, tol.to_bits())` identity comparisons, and the
    //   `assert!(row.supported)` / `assert!(!row.failed)` sweep over
    //   F-19/F-21/F-23/F-25.
    for ch in 0..2usize {
        for (label, grp, band) in [
            ("F-19", 1usize, 9usize),
            ("F-21", 2, 9),
            ("F-20", 1, 10),
            ("F-22", 2, 10),
            ("F-23", 3, 1),
            ("F-25", 3, 9),
        ] {
            let rows = find_rows(
                &s.audit,
                "probe-narrow-48k",
                1,
                EnergyKind::Grouped,
                ch,
                grp,
                band,
            );
            assert!(
                rows.is_empty(),
                "{label} ch{ch} g{grp}/b{band}: grouped row (OD-36: gated, was 1)"
            );
        }
    }
    assert_frame_displaced_by_tns(&s, "probe-narrow-48k", 1);
}

/// Retained per-window rescale rows for the narrow-probe finding bands
/// (N-6 evidence retention): bands 1 (F-23) and 9 (F-19/F-21/F-25),
/// every window, both channels. Prints `G1-WIN` rows with the exact
/// applied terms and asserts the F-19 (w1) vs F-21 (w4) row identity.
#[test]
fn g1_finding_window_rows() {
    let s = DiffStream::run_checked_pcm("probe-narrow-48k", probe_narrow(12, 48000.0, 0.25), 48000);
    // OD-36 re-record (2026-12-14, owner-granted): all 16 retained per-window
    // rescale rows per channel sit on `probe-narrow-48k` f1, which P2.4 gates
    // as TNS-divergent. Old assertions retained verbatim:
    //   `assert_eq!(rows.len(), 1, "band {b} ch{ch} w{w}: one row");`
    //   `assert!(row.supported, "band {b} ch{ch} w{w}: supported");`
    //   `assert!(!row.failed, "band {b} ch{ch} w{w}: within envelope");`
    //   and the F-19 (w1) ≡ F-21 (w4) row-for-row identity on band 9.
    for ch in 0..2usize {
        for b in [1usize, 9] {
            for w in 0..8usize {
                let rows = find_rows(
                    &s.audit,
                    "probe-narrow-48k",
                    1,
                    EnergyKind::Rescale,
                    ch,
                    w,
                    b,
                );
                assert!(
                    rows.is_empty(),
                    "band {b} ch{ch} w{w}: one row (OD-36: gated, was 1)"
                );
            }
        }
        for w in [1usize, 4] {
            let rows = find_rows(
                &s.audit,
                "probe-narrow-48k",
                1,
                EnergyKind::Rescale,
                ch,
                w,
                9,
            );
            assert!(
                rows.is_empty(),
                "F-19 w1 ≡ F-21 w4 ch{ch}: rescale row (OD-36: gated)"
            );
        }
    }
    assert_frame_displaced_by_tns(&s, "probe-narrow-48k", 1);
}

// ---------------------------------------------------------------------------
// Aggregate coverage and sentinel report (§4, §8 items 4/6)
// ---------------------------------------------------------------------------

#[test]
fn g1_probe_corpus_aggregate() {
    // Aggregate all six probes: every energy/Ld class exercised, both
    // identity gates checked, Class A/B sentinels classified, zero
    // unsupported comparisons (unsupported ≠ pass; assert_clean already
    // enforced per scenario, the merge re-checks the union).
    let mut total = EnergyAudit::default();
    let mut frames = 0usize;
    for (display, pcm, sr) in probe_materials() {
        let s = DiffStream::run_pcm(display, pcm, sr);
        frames += s.frames_compared;
        // OD-36: the short-window coverage shift claimed below is only true if
        // every SHORT window in the corpus is value-gated, so it is checked
        // here rather than asserted in prose.
        let mut gated: Vec<u32> = s.tns_diverged_at.clone();
        gated.extend(s.floor_straddle_at.iter().copied());
        for (i, seq) in s.seqs_seen.iter().enumerate() {
            if matches!(seq, WindowSequence::Short) {
                assert!(
                    gated.contains(&(i as u32)),
                    "{display} f{i}: OD-36 — every SHORT window must be value-gated, \
                     otherwise the short-window coverage shift below is not a shift"
                );
            }
        }
        total.merge(&s.audit);
    }
    assert_eq!(frames, 6 * 14, "aggregate frame accounting (6 × 14)");
    total.assert_clean("probe corpus aggregate");
    total.print_summary("probe corpus aggregate");
    // OD-36 re-record (2026-12-14, owner-granted): P2.4's native `f64` TNS
    // estimator gates every SHORT-window frame of the corpus as TNS-divergent,
    // so the short-window populations (`short_rescale`, `short_spread`,
    // `grouped`, `ld.grouped_energy`) are empty and the surviving coverage is
    // the LONG-window lane, which `probe-quiet-48k` alone supplies (it is the
    // one probe whose frames are almost all un-gated: only f4/f13 diverge).
    // Old assertions retained verbatim:
    //   `assert!(total.short_rescale.count > 0, "short rescale coverage");`
    //   `assert!(total.short_spread.count > 0, "short spread coverage");`
    //   `assert!(total.grouped.count > 0, "grouped coverage");`
    //   `assert!(total.ld.grouped_energy.count > 0, "grouped Ld coverage");`
    // The populations are pinned exactly rather than as `> 0`, so the coverage
    // shift is a loud number instead of a silent subtraction.
    assert_eq!(total.long_rescale.count, 720, "long rescale coverage");
    assert_eq!(total.short_rescale.count, 0, "short rescale coverage");
    assert_eq!(total.long_spread.count, 720, "long spread coverage");
    assert_eq!(total.short_spread.count, 0, "short spread coverage");
    assert_eq!(total.grouped.count, 0, "grouped coverage");
    assert_eq!(total.ld.window_energy.count, 720, "per-window Ld coverage");
    assert_eq!(total.ld.grouped_energy.count, 0, "grouped Ld coverage");
    assert_eq!(total.ld.threshold.count, 2990, "threshold Ld coverage");
    // OD-36: the stored-vs-mapped evidence (`sum_abs_x`, the raw input of the
    // Class B 0-vs-positive test) is still populated on every surviving row, so
    // gating the finding rows does not cost the evidence field itself. Counted
    // over all kinds: the long-rescale 720 and the 540 long-spread rows.
    let mapped_rows = total
        .rows
        .iter()
        .filter(|r| r.sum_abs_x.is_some())
        .count();
    assert_eq!(mapped_rows, 1260, "OD-36: stored-vs-mapped evidence rows");
    assert!(total.identity.q31.checked > 0, "Q31 identity coverage");
    assert!(total.identity.fpe.checked > 0, "FPE identity coverage");
    assert!(total.identity.decomp.checked > 0, "decomposition coverage");
    assert!(
        total.sentinels.long_b + total.sentinels.short_b + total.sentinels.grouped_b > 0,
        "Class B exercised on the probe corpus"
    );
    assert!(
        total.sentinels.long_a + total.sentinels.short_a > 0,
        "Class A exercised on the probe corpus"
    );
    // Exact sentinel-class counts (deterministic corpus; pinning turns
    // any numerical drift into a loud failure rather than silent drift).
    //
    // Re-recorded 8 December 2026 (OD-33; not a silent rebaseline). Three
    // counts had drifted from the values pinned when this test was created in
    // `fe73705` and were never updated, because `ci.yml` has skipped this test
    // since `de26328`; the drift was therefore invisible until the release
    // workflow, which does not skip it, first ran on a commit that contained
    // them. Each is bisected to a single authorized float migration and the
    // old value is retained here verbatim:
    //   grouped_b      3 -> 47  (M3 float band energy, 1667ebc, PR #7)
    //   long_spread_b 78 -> 98  (M4.5 float spread-energy swap, 9012740, OD-5)
    //   short_spread_b 0 ->  3  (same M4.5 swap)
    // Every per-class comparison in this audit still reports `fail=0` within
    // tolerance; only the Class B *population* moved, which is precisely what
    // the divergence classes exist to count.
    //
    // OD-35 re-record (2026-12-13, owner-granted): the P2.2 native exponent
    // and the P2.3 float short-block regroup re-populate the Class B census.
    // Old values retained verbatim (OD-33 re-record of 8 December 2026):
    //   long_b 221 -> 176, grouped_b 47 -> 60, long_spread_b 98 -> 54.
    // Unchanged: long_a 74, short_a 0, short_b 3, grouped_a 0,
    // long_spread_a 0, short_spread_a 0, short_spread_b 3. Every per-class
    // comparison still reports `fail=0` within tolerance; only the Class B
    // population moved, which is what the divergence classes count.
    // OD-36 re-record (2026-12-14, owner-granted): the Class B census is a
    // population of *audited* comparisons, so gating the whole short-window
    // lane collapses it with the rows. Old values retained verbatim (OD-35
    // re-record of 2026-12-13, itself retaining the OD-33 values):
    //   long_a 74 -> 74 (unchanged), short_a 0 -> 0,
    //   long_b 176 -> 4, short_b 3 -> 0,
    //   grouped_a 0 -> 0, grouped_b 60 -> 0,
    //   long_spread_a 0 -> 0, short_spread_a 0 -> 0,
    //   long_spread_b 54 -> 0, short_spread_b 3 -> 0.
    // Every surviving per-class comparison still reports `fail=0` within
    // tolerance (`assert_clean` above); what moved is which comparisons exist.
    assert_eq!(total.sentinels.long_a, 74, "Class A long count");
    assert_eq!(total.sentinels.short_a, 0, "Class A short count");
    assert_eq!(total.sentinels.long_b, 4, "Class B long count");
    assert_eq!(total.sentinels.short_b, 0, "Class B short count");
    assert_eq!(total.sentinels.grouped_a, 0, "Class grouped-A count");
    assert_eq!(total.sentinels.grouped_b, 0, "Class grouped-B count");
    assert_eq!(
        total.sentinels.long_spread_a, 0,
        "spread Class A long count"
    );
    assert_eq!(
        total.sentinels.short_spread_a, 0,
        "spread Class A short count"
    );
    assert_eq!(
        total.sentinels.long_spread_b, 0,
        "spread Class B long count"
    );
    assert_eq!(
        total.sentinels.short_spread_b, 0,
        "spread Class B short count"
    );
    assert_eq!(
        total.short_tns_spec_shift_seen, 0,
        "F-6 short-TNS tnsSpecShift must be unobserved on the probe corpus"
    );
    println!(
        "G1-AGGREGATE sentinel A(long {}, short {}) B(long {}, short {}) grouped(A {}, B {}) F-6 tnsSpecShift observations: {}",
        total.sentinels.long_a,
        total.sentinels.short_a,
        total.sentinels.long_b,
        total.sentinels.short_b,
        total.sentinels.grouped_a,
        total.sentinels.grouped_b,
        total.short_tns_spec_shift_seen
    );
    println!(
        "G1-AGGREGATE maxima: max_util(long {:.4}, short {:.4}, grouped {:.4}) max|ΔLd|(window {:.6}, grouped {:.6}, threshold {:.6})",
        total.long_rescale.max_util,
        total.short_rescale.max_util,
        total.grouped.max_util,
        total.ld.window_energy.max_abs,
        total.ld.grouped_energy.max_abs,
        total.ld.threshold.max_abs
    );
}

/// Retained maximum-utilisation rows (N-1/N-5 verification): the overall
/// corpus maximum, the prescribed-frame (non-tail) maximum, and the
/// finding-band maximum. All three must be supported and passing; their
/// exact terms are printed as `G1-MAX` evidence.
///
/// **Re-recorded 1 December 2026 (documented, owner-dispositioned OD-5
/// scope extension — not a silent rebaseline):** the overall and
/// prescribed maxima moved with the authorized M4.5 spread-energy
/// call-site swap (`fpe::thresholds::advance_thresholds`, float spread
/// lane since M4.5). Pre-swap pins (M4.4 baseline, `main @ f5dc6a9`):
/// overall `probe-quiet-48k` f12 ch0 w0 b15 delta 15 util 0.118164
/// (a threshold-attributed row whose rescale row shared the maximum);
/// prescribed `probe-quiet-48k` f11 ch0 w0 b33 delta 4 util 0.079051.
/// Post-swap both maxima are the `Spread`-kind row `probe-narrow-48k`
/// f11 ch0 w0 b44 (got 14, want 8, delta 6, tol 37, util 0.162162 —
/// audit-clean, within tolerance): the float spread lane's MAXVAL-chain
/// rounding law is now the corpus utilisation maximum, so the
/// "rescale row shares the maximum" attribution of the pre-swap
/// overall row no longer applies — the rescale row at the same band is
/// asserted present and strictly below the new maximum instead. The
/// finding-band maximum pin is unchanged by the swap (verified). The
/// old pinned values are retained here and in the M4.5 implementation
/// report; disposition follows the established review path (PR #23
/// classification pattern), with independent review deferred to the
/// post-M6 bundle per OD-5.
#[test]
fn g1_maximum_rows() {
    fn tag_frame(row: &BandRow) -> u32 {
        let t = row.tag.split_whitespace().nth(1).expect("frame token");
        assert!(t.starts_with('f'), "frame token {}", row.tag);
        t[1..].parse().expect("frame number")
    }
    fn tag_material(row: &BandRow) -> &str {
        row.tag.split_whitespace().next().expect("material token")
    }
    let mut total = EnergyAudit::default();
    for (display, pcm, sr) in probe_materials() {
        let s = DiffStream::run_checked_pcm(display, pcm, sr);
        total.merge(&s.audit);
    }
    total.assert_clean("probe corpus maxima");
    fn max_util_row<'a>(rows: &[&'a BandRow]) -> &'a BandRow {
        let best = rows
            .iter()
            .max_by(|a, b| a.util.partial_cmp(&b.util).expect("finite util"))
            .expect("nonempty");
        best
    }
    let supported: Vec<&BandRow> = total.rows.iter().filter(|r| r.supported).collect();
    assert!(!supported.is_empty(), "rows present");
    // Overall maximum (tail frames included).
    let overall = max_util_row(&supported);
    println!(
        "G1-MAX overall {} frame={} kind={:?} ch{} w{} b{} got={} want={} delta={} Qb={:.6} Tb={:.6} tol={:.6} util={:.6}",
        tag_material(overall),
        tag_frame(overall),
        overall.kind,
        overall.ch,
        overall.w,
        overall.b,
        overall.got,
        overall.want,
        overall.delta,
        overall.q,
        overall.t,
        overall.tol,
        overall.util
    );
    // OD-35 re-record (2026-12-13, owner-granted): the P2.2 native exponent
    // rule moves the overall maximum off `probe-narrow-48k` f11 b44 ch0
    // (Spread, util 0.162162, OD-33 value retained) onto `probe-quiet-48k`
    // f5 b39 ch1 (Spread, util 0.140845). Both candidate rows are still the
    // float spread-lane rounding chain; only which band consumes the largest
    // share of its envelope moved.
    assert_eq!(tag_material(overall), "probe-quiet-48k");
    assert_eq!(tag_frame(overall), 5);
    assert_eq!(overall.kind, EnergyKind::Spread, "M4.5 spread-lane row");
    assert_eq!((overall.ch, overall.w, overall.b), (1, 0, 39));
    assert_eq!(overall.delta, 6);
    assert!((overall.util - 0.140845).abs() < 1e-6, "overall max util");
    // The rescale row at the same band is present and strictly below the
    // new maximum: since M4.5 the overall maximum is the Spread-kind row
    // (float spread-lane rounding chain), so the pre-swap
    // "rescale row shares the maximum" attribution (probe-quiet-48k f12
    // b15, util 0.118164) no longer applies — re-recorded, see the test
    // doc comment and the M4.5 implementation report.
    let orow = find_rows(
        &total,
        "probe-quiet-48k",
        5,
        EnergyKind::Rescale,
        1,
        0,
        39,
    );
    assert_eq!(orow.len(), 1, "overall-max rescale row present");
    assert!(
        orow[0].util < overall.util,
        "rescale row ({}) sits below the M4.5 spread-lane maximum ({})",
        orow[0].util,
        overall.util
    );
    // Prescribed-frame maximum (12 signal frames; tail f12/f13 excluded).
    let prescribed: Vec<&BandRow> = supported
        .iter()
        .filter(|r| tag_frame(r) < 12)
        .copied()
        .collect();
    let pmax = max_util_row(&prescribed);
    println!(
        "G1-MAX prescribed {} frame={} kind={:?} ch{} w{} b{} got={} want={} delta={} Qb={:.6} Tb={:.6} tol={:.6} util={:.6}",
        tag_material(pmax),
        tag_frame(pmax),
        pmax.kind,
        pmax.ch,
        pmax.w,
        pmax.b,
        pmax.got,
        pmax.want,
        pmax.delta,
        pmax.q,
        pmax.t,
        pmax.tol,
        pmax.util
    );
    // OD-35 re-record (2026-12-13, owner-granted): 0.162162 at
    // `probe-narrow-48k` f11 b44 ch0 (OD-33 value retained) -> 0.140845 at
    // `probe-quiet-48k` f5 b39 ch1.
    assert_eq!(tag_material(pmax), "probe-quiet-48k");
    assert_eq!(tag_frame(pmax), 5);
    assert_eq!(pmax.kind, EnergyKind::Spread, "M4.5 spread-lane row");
    assert_eq!((pmax.ch, pmax.w, pmax.b), (1, 0, 39));
    assert_eq!(pmax.delta, 6);
    assert!((pmax.util - 0.140845).abs() < 1e-6, "prescribed max util");
    // The prescribed-frame maximum coincides with the overall maximum
    // post-swap (both at f5, inside the prescribed range); its rescale
    // row is asserted present and strictly below it, as for the overall
    // row above (re-recorded — pre-swap pin: probe-quiet-48k f11 b33,
    // delta 4, util 0.079051, rescale row sharing the maximum).
    let prow = find_rows(
        &total,
        "probe-quiet-48k",
        5,
        EnergyKind::Rescale,
        1,
        0,
        39,
    );
    assert_eq!(prow.len(), 1, "prescribed-max rescale row present");
    assert!(
        prow[0].util < pmax.util,
        "rescale row ({}) sits below the M4.5 spread-lane maximum ({})",
        prow[0].util,
        pmax.util
    );
    // Finding-band maximum over the 28 adjudicated bands.
    // OD-36 re-record (2026-12-14, owner-granted): all 28 finding bands sit on
    // `probe-narrow-48k` f1 or inside the f5–f11 span of `probe-panned-48k` /
    // `probe-outphase-48k` / `probe-panned-44100`, every one of which P2.4 gates
    // as TNS-divergent, so no finding row survives and the pinned finding
    // maximum has no subject. Old assertions retained verbatim (OD-33/OD-35
    // pin, F-26): `probe-narrow-48k` f1 ch1 w3 b10, delta 1, util 0.03125,
    //   `assert!((fmax.util - 0.03125).abs() < 1e-12, "finding max util is F-26")`
    // together with `assert_eq!(tag_material(fmax), "probe-narrow-48k")`,
    // `assert_eq!(tag_frame(fmax), 1)`, `assert_eq!((fmax.ch, fmax.w, fmax.b),
    // (1, 3, 10))` and `assert_eq!(fmax.delta, 1)`. The displaced cells are
    // counted here, and every one of them is attributed to the gating by
    // `g1_finding_band_table`.
    let mut finding_rows = 0usize;
    for fb in finding_bands() {
        let kind = if fb.short {
            EnergyKind::Grouped
        } else {
            EnergyKind::Rescale
        };
        for ch in 0..2usize {
            let w = if fb.short { fb.group } else { 0 };
            finding_rows += find_rows(&total, fb.material, fb.frame, kind, ch, w, fb.band).len();
        }
    }
    assert_eq!(
        finding_rows, 0,
        "OD-36: finding rows present (was 56 cells with F-26 the maximum)"
    );
}
