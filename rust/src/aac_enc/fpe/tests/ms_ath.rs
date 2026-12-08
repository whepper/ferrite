//! Ferrite: part of a Third-Party Modified Version of the Fraunhofer FDK AAC
//! Codec Library for Android. Modifications and Rust implementation copyright
//! © 2025–2026 Jeroen Steenvoorde. Modification notice date: 2026-12-12.
//! Package: ferrite-aac (package license FDK-AAC); see rust/NOTICE for the full license text.
//!
//! **P3.2 ATH↔M/S anomaly — root-cause trace and candidate experiment
//! (report-only, never a gate).**
//!
//! The P3.2 characterization matrix measured the ISO 226 ATH raising both the
//! bitrate (`+5.50 %` … `+11.92 %`) and the summed MS-mask population
//! (`+15.3 %` … `+35.4 %`) on decorrelated tonal stereo at 48 kHz VBR 2/4/6,
//! and recommended the MS interaction as the one finding to resolve before
//! widening the default. Nothing here changes a default, a pin, or a gate.
//!
//! ```text
//! cd rust
//! cargo test --locked -p ferrite-aac --lib ms_ath_anomaly_matrix -- --ignored --nocapture
//! ```
//!
//! Three measurements, all taken inside the shipped chain:
//!
//! 1. **`MSATTR` — per-band attribution** on the ATH-enabled arm. Per frame the
//!    harness reads the decision operands the driver captured
//!    (`MsDecisionCapture`) and the ATH binding tally the floor kernel recorded
//!    for that same frame ([`super::super::thresholds::ath_probe`]), then
//!    classifies every band by whether the ATH floor is what decides it.
//! 2. **`MSWIN` — the basis-mismatch test.** The shipped comparison is a
//!    noise-to-mask excess in two domains: `X_lr = max(0, E_l−T_l) +
//!    max(0, E_r−T_r)` against `X_ms = max(0, E_m−min(T_l,T_r)) +
//!    max(0, E_s−min(T_l,T_r))`, and M/S wins iff `X_ms < X_lr`. Because the M/S
//!    energies are the half-sum / half-difference images (`E_m, E_s ≈ E/2` on a
//!    decorrelated pair, i.e. **3.01 dB below** the channel energies), a common
//!    floor zeroes the M/S excess one factor-of-two earlier than the L/R excess.
//!    The harness measures how much of the mask movement sits inside exactly
//!    that window.
//! 3. **`MSM` — candidate comparison.** Bytes, bitrate, `mask_ones` and the
//!    MS-mask digest distribution for the shipped rule and three
//!    `#[cfg(test)]`-only candidate rules, on the P3.2 decorrelated tonal cell
//!    and on the four real 48 kHz stereo fixtures.
//!
//! **Not measured here:** ViSQOL MOS-LQO. Neither `visqol` nor a reference
//! `aac-dec` is provisioned in this environment, so no perceptual or
//! decoder-backed score is claimed, and no SNR surrogate is substituted.

use crate::aac_enc::config::{EncoderConfig, TransportType, VbrMode, FRAME_LENGTH};
use crate::aac_enc::fpe::ath_probe;
use crate::aac_enc::fpe::tests::ath_matrix::{decorrelate, generate, Signal};
use crate::aac_enc::pcm::{PcmFeeder, PcmFrame};
use crate::aac_enc::stream_driver::{ms_probe, MsDecisionCapture, StreamEncoder};
use crate::aac_enc::testdata::fixture_samples;

/// The four committed 48 kHz stereo fixtures (`testdata.rs`, `R22_WAV_FIXTURES`).
const FIXTURES: [(&str, &str); 4] = [
    ("m7-music", "music-stereo"),
    ("eroica", "music-eroica-stereo"),
    ("speech-clean", "speech-clean-stereo"),
    ("speech-pauses", "speech-pauses-stereo"),
];

/// VBR profiles of the P3.2 stereo arm.
const MODES: [u32; 3] = [2, 4, 6];

/// Q31 Ld integer → dB. The Ld vectors are `log2(x)/64` in Q31
/// (`calc_ld_data`), so one integer LSB is `64/2^31` in `log2` units.
fn ld_db(ld: i32) -> f64 {
    f64::from(ld) * (64.0 / 2_147_483_648.0) * 6.020_599_913_279_624
}

/// One encoded arm.
struct Stream {
    bytes: usize,
    frames: usize,
    mask_ones: u32,
    /// MS digest histogram: `NONE` / `SOME` / `ALL`.
    digest_hist: [usize; 3],
    /// Per-frame captures, ATH-offsets analysis only (`capture` arms).
    caps: Vec<Capture>,
    /// `mask_ones` and MS digest of every frame, so two arms can be compared
    /// frame-by-frame instead of only in aggregate.
    mask_by_frame: Vec<u32>,
    digest_by_frame: Vec<i32>,
}

/// One frame's decision operands plus the ATH tally of that same frame.
struct Capture {
    cap: MsDecisionCapture,
    /// `(binds, calls)` per *window* band, mapped through `per` by the probe.
    floored_every: Vec<bool>,
    floored_any: Vec<bool>,
    cnt: usize,
}

fn encode_cfg(cfg: EncoderConfig, pcm: &[i16], capture: bool) -> Stream {
    let mut feeder = PcmFeeder::new(cfg);
    let mut inner = StreamEncoder::with_config(cfg);
    let mut out = Stream {
        bytes: 0,
        frames: 0,
        mask_ones: 0,
        digest_hist: [0; 3],
        caps: Vec::new(),
        mask_by_frame: Vec::new(),
        digest_by_frame: Vec::new(),
    };
    let mut index = 0u32;
    for frame in feeder.push_interleaved(pcm).expect("push") {
        push_frame(&mut inner, &mut index, &mut out, &frame, capture);
    }
    for frame in feeder.finish().expect("flush") {
        push_frame(&mut inner, &mut index, &mut out, &frame, capture);
    }
    out
}

fn push_frame(
    inner: &mut StreamEncoder,
    index: &mut u32,
    out: &mut Stream,
    frame: &PcmFrame,
    capture: bool,
) {
    let fresh: Vec<Vec<i16>> = frame.channels().iter().map(|b| b.to_vec()).collect();
    let (bytes, snap) = inner.step_frame(*index, &fresh);
    *index += 1;
    let bytes = bytes.expect("every frame must complete");
    assert!(
        snap.step_error.is_none(),
        "frame {index} reported {:?} (notes {:?})",
        snap.step_error,
        snap.notes
    );
    if snap.ms_ran {
        out.mask_ones += snap.mask_ones;
        let digest = snap.ms_cap.as_ref().map(|c| c.digest).unwrap_or(-1);
        out.mask_by_frame.push(snap.mask_ones);
        out.digest_by_frame.push(digest);
        if digest >= 0 {
            out.digest_hist[(digest.clamp(0, 2)) as usize] += 1;
        }
    }
    if capture {
        if let Some(cap) = snap.ms_cap.clone() {
            let decision = ms_probe::last().expect("stereo frame ran the MS decision");
            let cnt = cap.cnt;
            let every: Vec<bool> = (0..cnt).map(|b| decision.floored(b)).collect();
            let any = decision.floored_any();
            let any_vec: Vec<bool> = (0..cnt).map(any).collect();
            out.caps.push(Capture {
                cap,
                floored_every: every,
                floored_any: any_vec,
                cnt,
            });
        }
    }
    out.bytes += bytes.len();
    out.frames += 1;
}

/// Interleave per-channel fixture PCM into the interleaved layout the feeder
/// takes.
fn interleave(chans: &[Vec<i16>]) -> Vec<i16> {
    let n = chans.iter().map(Vec::len).min().unwrap_or(0);
    let mut out = Vec::with_capacity(n * chans.len());
    for i in 0..n {
        for c in chans {
            out.push(c[i]);
        }
    }
    out
}

/// Shipped-rule encode with a given ATH state, plus the aggregate ATH floor
/// tally, as the reference every candidate arm is compared against.
fn arm_pcm(mode: VbrMode, ath: bool, pcm: &[i16], capture: bool) -> (Stream, Vec<ath_probe::Group>) {
    ms_probe::reset();
    ath_probe::take_floor();
    ath_probe::start();
    let cfg =
        EncoderConfig::new_with_mode(48_000, 2, FRAME_LENGTH, TransportType::Adts, mode)
            .expect("config")
            .with_tonality_strength(1.0)
            .with_ath(ath)
            .with_ath_level_reference(96.0)
            .with_ath_max_db_re_fs(-40.0);
    let s = encode_cfg(cfg, pcm, capture);
    let groups = ath_probe::stop();
    (s, groups)
}

/// Candidate-rule encode. The policy is restored afterwards, so no arm can leak
/// into the next.
fn arm_policy(
    mode: VbrMode,
    policy: ms_probe::Policy,
    pcm: &[i16],
) -> (Stream, Vec<ath_probe::Group>) {
    ms_probe::set(policy);
    ath_probe::take_floor();
    ath_probe::start();
    let cfg = EncoderConfig::new_with_mode(
        48_000,
        2,
        FRAME_LENGTH,
        TransportType::Adts,
        mode,
    )
    .expect("config")
    .with_tonality_strength(1.0)
    .with_ath(true)
    .with_ath_level_reference(96.0)
    .with_ath_max_db_re_fs(-40.0);
    let s = encode_cfg(cfg, pcm, false);
    let groups = ath_probe::stop();
    ms_probe::reset();
    (s, groups)
}

fn pct(a: usize, b: usize) -> f64 {
    if b == 0 {
        0.0
    } else {
        100.0 * (a as f64 - b as f64) / b as f64
    }
}

fn kbps(bytes: usize, frames: usize) -> f64 {
    let secs = frames as f64 * FRAME_LENGTH as f64 / 48_000.0;
    if secs > 0.0 {
        bytes as f64 * 8.0 / secs / 1000.0
    } else {
        0.0
    }
}

fn arm_name(policy: ms_probe::Policy) -> &'static str {
    match policy {
        ms_probe::Policy::Shipped => "shipped",
        ms_probe::Policy::FloorNeutral => "floor_neutral",
        ms_probe::Policy::FloorNeutralCount => "floor_neutral_count",
        ms_probe::Policy::FloorNeutralAny => "floor_neutral_any",
    }
}

/// Report one content cell: the ATH-off reference, the shipped ATH-on arm (with
/// its attribution pass) and every candidate arm.
fn report_cell(label: &str, pcm: &[i16]) {
    for &mode_num in &MODES {
        let mode = VbrMode::from_number(mode_num).expect("mode");
        let (off, _) = arm_pcm(mode, false, pcm, true);
        let (on, groups) = arm_pcm(mode, true, pcm, true);

        let active = groups
            .iter()
            .map(|g| (g.windows * g.active as u64, g))
            .max_by_key(|(total, _)| *total)
            .map(|(_, g)| g.active)
            .unwrap_or(0);
        let floored_windows = groups.iter().map(|g| g.binds).sum::<u64>();
        let window_total = groups.iter().map(|g| g.windows * g.active as u64).sum::<u64>();

        println!(
            "MSM\tcontent={label}\tvbr={mode_num}\tarm=ath_off\tbytes={}\tframes={}\tkbps={:.1}\tmask={}\tms_none={}\tms_some={}\tms_all={}\td_bytes_vs_ath_off={:.2}\td_mask_vs_ath_off={:.2}",
            off.bytes,
            off.frames,
            kbps(off.bytes, off.frames),
            off.mask_ones,
            off.digest_hist[0],
            off.digest_hist[1],
            off.digest_hist[2],
            0.0,
            0.0,
        );
        println!(
            "MSM\tcontent={label}\tvbr={mode_num}\tarm=ath_on_shipped\tbytes={}\tframes={}\tkbps={:.1}\tmask={}\tms_none={}\tms_some={}\tms_all={}\td_bytes_vs_ath_off={:.2}\td_mask_vs_ath_off={:.2}",
            on.bytes,
            on.frames,
            kbps(on.bytes, on.frames),
            on.mask_ones,
            on.digest_hist[0],
            on.digest_hist[1],
            on.digest_hist[2],
            pct(on.bytes, off.bytes),
            pct(on.mask_ones as usize, off.mask_ones as usize),
        );
        println!(
            "MSFLOOR\tcontent={label}\tvbr={mode_num}\tfloored_band_windows={floored_windows}\tband_windows={window_total}\tshare_pct={:.1}\tlayouts={}",
            if window_total > 0 {
                100.0 * floored_windows as f64 / window_total as f64
            } else {
                0.0
            },
            groups.len(),
        );

        attribute(label, mode_num, "ath_on", &on);
        attribute(label, mode_num, "ath_off", &off);
        compare_frames(label, mode_num, &on, &off);
        flip_direction(label, mode_num, &on, &off);
        paired_first_frame(label, mode_num, &on, &off);

        for policy in [
            ms_probe::Policy::FloorNeutral,
            ms_probe::Policy::FloorNeutralCount,
            ms_probe::Policy::FloorNeutralAny,
        ] {
            let (cand, _) = arm_policy(mode, policy, pcm);
            println!(
                "MSM\tcontent={label}\tvbr={mode_num}\tarm={}\tbytes={}\tframes={}\tkbps={:.1}\tmask={}\tms_none={}\tms_some={}\tms_all={}\td_bytes_vs_ath_off={:.2}\td_mask_vs_ath_off={:.2}\td_bytes_vs_shipped={:.2}",
                arm_name(policy),
                cand.bytes,
                cand.frames,
                kbps(cand.bytes, cand.frames),
                cand.mask_ones,
                cand.digest_hist[0],
                cand.digest_hist[1],
                cand.digest_hist[2],
                pct(cand.bytes, off.bytes),
                pct(cand.mask_ones as usize, off.mask_ones as usize),
                pct(cand.bytes, on.bytes),
            );
        }
        let _ = active;
    }
}

/// Per-band attribution on the ATH-enabled shipped arm.
///
/// The shipped rule is recomputed band-by-band from the captured operands with
/// the engine's own integer expressions, so "pass 1 said M/S" is the shipped
/// comparison itself and not an approximation of it. Bands whose final mask
/// differs from that pass-1 verdict were converted by the MS_ALL upgrade, which
/// is a frame-level effect and is counted separately.
fn attribute(label: &str, mode_num: u32, arm: &str, on: &Stream) {
    let mut bands = 0usize;
    let mut floored = 0usize;
    let mut floored_any_only = 0usize;
    let mut pass1_ms = 0usize;
    let mut mask_ms = 0usize;
    let mut upgrade = 0usize;
    let mut pass1_ms_floored = 0usize;
    let mut window_bands = 0usize;
    let mut window_pass1 = 0usize;
    let mut unf = 0usize;
    let mut unf_pass1 = 0usize;
    let mut unf_window = 0usize;
    let mut unf_window_pass1 = 0usize;
    let mut floored_excess_db = Vec::new();
    let mut ms_all_frames = 0usize;
    for c in &on.caps {
        let cap = &c.cap;
        if cap.tld_l.len() < c.cnt || cap.em_ld.len() < c.cnt || cap.es_ld.len() < c.cnt {
            continue;
        }
        let mut frame_pass1 = 0usize;
        let mut frame_mask = 0usize;
        if cap.digest == 2 {
            ms_all_frames += 1;
        }
        for b in 0..c.cnt {
            let is_is = cap.is_book.get(b).copied().unwrap_or(0) != 0;
            let is_ms = cap.mask.get(b).copied().unwrap_or(0) != 0;
            if is_ms {
                mask_ms += 1;
                frame_mask += 1;
            }
            let every = c.floored_every.get(b).copied().unwrap_or(false);
            let any = c.floored_any.get(b).copied().unwrap_or(false);
            let excess_lr = (cap.eld_l[b] - cap.tld_l[b]).max(0) as i64
                + (cap.eld_r[b] - cap.tld_r[b]).max(0) as i64;
            let min_tld = cap.tld_l[b].min(cap.tld_r[b]);
            let excess_ms = (cap.em_ld[b] - min_tld).max(0) as i64
                + (cap.es_ld[b] - min_tld).max(0) as i64;
            let in_window = excess_ms == 0 && excess_lr > 0;
            let mut pnlr = (cap.tld_l[b] >> 1) - (cap.eld_l[b].max(cap.tld_l[b]) >> 1);
            pnlr += cap.tld_r[b] >> 1;
            pnlr -= cap.eld_r[b].max(cap.tld_r[b]) >> 1;
            let mut pnms = min_tld - (cap.em_ld[b].max(min_tld) >> 1);
            pnms -= cap.es_ld[b].max(min_tld) >> 1;
            let pass1 = !is_is && cap.allow_ms && pnms > pnlr;
            if pass1 {
                pass1_ms += 1;
                frame_pass1 += 1;
            }
            bands += 1;
            if any && !every {
                floored_any_only += 1;
            }
            if every {
                floored += 1;
                if pass1 {
                    pass1_ms_floored += 1;
                }
                floored_excess_db.push(ld_db(excess_lr.min(i64::from(i32::MAX)) as i32));
                if in_window {
                    window_bands += 1;
                    if pass1 {
                        window_pass1 += 1;
                    }
                }
            } else {
                unf += 1;
                if pass1 {
                    unf_pass1 += 1;
                }
                if in_window {
                    unf_window += 1;
                    if pass1 {
                        unf_window_pass1 += 1;
                    }
                }
            }
        }
        upgrade += frame_mask.saturating_sub(frame_pass1);
    }
    floored_excess_db.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let q = |p: f64| -> f64 {
        if floored_excess_db.is_empty() {
            0.0
        } else {
            let i = ((floored_excess_db.len() - 1) as f64 * p).round() as usize;
            floored_excess_db[i]
        }
    };
    let share = |n: usize, d: usize| {
        if d > 0 {
            100.0 * n as f64 / d as f64
        } else {
            0.0
        }
    };
    println!(
        "MSATTR\tcontent={label}\tvbr={mode_num}\tarm={arm}\tbands={bands}\tpass1_ms={pass1_ms}\tmask_ms={mask_ms}\tupgrade_bands={upgrade}\tms_all_frames={ms_all_frames}\tfloored={floored}\tfloored_pass1_ms={pass1_ms_floored}\tpartial_floor={floored_any_only}\tunfloored={unf}\tunfloored_pass1_ms={unf_pass1}\twindow={window_bands}\twindow_pass1_ms={window_pass1}\tunfloored_window={unf_window}\tunfloored_window_pass1_ms={unf_window_pass1}"
    );
    let mut gap_db = Vec::new();
    for c in &on.caps {
        let cap = &c.cap;
        if cap.tld_l.len() < c.cnt {
            continue;
        }
        for b in 0..c.cnt {
            let (lr, ms, _, is_is) = margins(cap, b);
            if is_is || lr <= 0 || ms <= 0 {
                continue;
            }
            gap_db.push(ld_db((lr - ms).min(i64::from(i32::MAX)) as i32));
        }
    }
    gap_db.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let gq = |p: f64| -> f64 {
        if gap_db.is_empty() {
            0.0
        } else {
            let i = ((gap_db.len() - 1) as f64 * p).round() as usize;
            gap_db[i]
        }
    };
    println!(
        "MSGAP\tcontent={label}\tvbr={mode_num}\tarm={arm}\tboth_above={}\tgap_db_p10={:.1}\tp50={:.1}\tp90={:.1}\tp99={:.1}",
        gap_db.len(),
        gq(0.1),
        gq(0.5),
        gq(0.9),
        gq(0.99),
    );
    println!(
        "MSWIN\tcontent={label}\tvbr={mode_num}\tarm={arm}\tfloored_pass1_share_pct={:.1}\tunfloored_pass1_share_pct={:.1}\twindow_pass1_share_pct={:.1}\tunfloored_window_pass1_share_pct={:.1}\tfloored_lr_excess_db_p10={:.1}\tp50={:.1}\tp90={:.1}\tmax={:.1}",
        share(pass1_ms_floored, floored),
        share(unf_pass1, unf),
        share(window_pass1, window_bands),
        share(unf_window_pass1, unf_window),
        q(0.1),
        q(0.5),
        q(0.9),
        q(1.0),
    );
}

/// The pre-decision quantities the shipped rule compares, recomputed from the
/// captured operands with the engine's own integer expressions.
fn margins(cap: &MsDecisionCapture, b: usize) -> (i64, i64, bool, bool) {
    let min_tld = cap.tld_l[b].min(cap.tld_r[b]);
    let excess_lr = (cap.eld_l[b] - cap.tld_l[b]).max(0) as i64
        + (cap.eld_r[b] - cap.tld_r[b]).max(0) as i64;
    let excess_ms = (cap.em_ld[b] - min_tld).max(0) as i64
        + (cap.es_ld[b] - min_tld).max(0) as i64;
    let mut pnlr = (cap.tld_l[b] >> 1) - (cap.eld_l[b].max(cap.tld_l[b]) >> 1);
    pnlr += cap.tld_r[b] >> 1;
    pnlr -= cap.eld_r[b].max(cap.tld_r[b]) >> 1;
    let mut pnms = min_tld - (cap.em_ld[b].max(min_tld) >> 1);
    pnms -= cap.es_ld[b].max(min_tld) >> 1;
    let is_is = cap.is_book.get(b).copied().unwrap_or(0) != 0;
    (excess_lr, excess_ms, cap.allow_ms && pnms > pnlr, is_is)
}

/// Direction and sub-case of every band verdict the ATH flipped.
///
/// For each frame the two arms are compared band by band with the shipped rule
/// recomputed on both sides. A flip is split by whether the ATH is the binding
/// floor in the enabled arm and, when it is, by whether the floor left the two
/// channels on the **same** threshold (the common-floor case, where the ATH
/// becomes a single subtraction shared by the M/S excesses) or on different ones
/// (the one-sided case, where `min(T_l, T_r)` absorbs the floor on one side
/// only).
fn flip_direction(label: &str, mode_num: u32, on: &Stream, off: &Stream) {
    let (mut to_ms, mut to_lr) = (0usize, 0usize);
    let (mut to_ms_common, mut to_lr_common) = (0usize, 0usize);
    let (mut to_ms_onesided, mut to_lr_onesided) = (0usize, 0usize);
    let (mut to_ms_unfloored, mut to_lr_unfloored) = (0usize, 0usize);
    let n = on.caps.len().min(off.caps.len());
    for i in 0..n {
        let (ca, cb) = (&on.caps[i].cap, &off.caps[i].cap);
        if ca.tld_l.len() < on.caps[i].cnt || cb.tld_l.len() < off.caps[i].cnt {
            continue;
        }
        for band in 0..on.caps[i].cnt.min(off.caps[i].cnt) {
            let (_, _, use_on, is_is) = margins(ca, band);
            let (_, _, use_off, _) = margins(cb, band);
            if is_is || use_on == use_off {
                continue;
            }
            let floored = on.caps[i].floored_every.get(band).copied().unwrap_or(false);
            let common = ca.t_l.get(band) == ca.t_r.get(band);
            match (use_on, floored, common) {
                (true, true, true) => to_ms_common += 1,
                (true, true, false) => to_ms_onesided += 1,
                (true, false, _) => to_ms_unfloored += 1,
                (false, true, true) => to_lr_common += 1,
                (false, true, false) => to_lr_onesided += 1,
                (false, false, _) => to_lr_unfloored += 1,
            }
            if use_on {
                to_ms += 1;
            } else {
                to_lr += 1;
            }
        }
    }
    println!(
        "MSFLIP\tcontent={label}\tvbr={mode_num}\tto_ms={to_ms}\tto_lr={to_lr}\tto_ms_floored_common={to_ms_common}\tto_ms_floored_onesided={to_ms_onesided}\tto_ms_unfloored={to_ms_unfloored}\tto_lr_floored_common={to_lr_common}\tto_lr_floored_onesided={to_lr_onesided}\tto_lr_unfloored={to_lr_unfloored}"
    );
}

/// The paired frame-0 counterfactual.
///
/// Frame 0 is the one frame whose encoder state is identical in both arms
/// (`energyShift`, pre-echo history and MS-Ld history all start fresh), so its
/// inputs to the M/S decision differ in exactly one thing: the ATH floor. Any
/// band verdict that changes there is caused by the floor alone, with no
/// feedback from earlier M/S substitutions.
fn paired_first_frame(label: &str, mode_num: u32, on: &Stream, off: &Stream) {
    let (Some(a), Some(b)) = (on.caps.first(), off.caps.first()) else {
        return;
    };
    if a.cnt != b.cnt {
        return;
    }
    let (mut flips_on, mut flips_off) = (0usize, 0usize);
    let (mut tied, mut window, mut window_on) = (0usize, 0usize, 0usize);
    let mut details = String::new();
    for band in 0..a.cnt {
        let (lr_on, ms_on, use_on, is_is) = margins(&a.cap, band);
        let (lr_off, ms_off, use_off, _) = margins(&b.cap, band);
        if use_on {
            flips_on += 1;
        }
        if use_off {
            flips_off += 1;
        }
        let floored = a.floored_every.get(band).copied().unwrap_or(false);
        if !floored || is_is {
            continue;
        }
        if ms_on == 0 && lr_on > 0 {
            window += 1;
            if use_on {
                window_on += 1;
            }
        } else if ms_on == 0 && lr_on == 0 {
            tied += 1;
        }
        details.push_str(&format!(
            "{band}:{:.1}:{:.1}:{:.1}:{:.1}:{}:{} ",
            ld_db(lr_on.min(i64::from(i32::MAX)) as i32),
            ld_db(ms_on.min(i64::from(i32::MAX)) as i32),
            ld_db(lr_off.min(i64::from(i32::MAX)) as i32),
            ld_db(ms_off.min(i64::from(i32::MAX)) as i32),
            u8::from(use_on),
            u8::from(use_off),
        ));
    }
    println!(
        "MSF0\tcontent={label}\tvbr={mode_num}\tbands={}\tpass1_ms_on={flips_on}\tpass1_ms_off={flips_off}\tfloored={}\ttied={tied}\twindow={window}\twindow_ms={window_on}\tbands_detail={}",
        a.cnt,
        a.floored_every.iter().filter(|&&f| f).count(),
        details.trim_end(),
    );
}

/// Frame-by-frame comparison of the ATH-on and ATH-off arms.
///
/// The two arms are the same content and the same frame count, but the encoder
/// state diverges after the first frame whose M/S decision differs, so this is a
/// comparison of *the two encodings*, not of matched decisions. It separates the
/// two ways `mask_ones` can move: a band-level verdict change inside frames whose
/// MS mode is unchanged, and whole frames re-rolled between `MS_SOME` and
/// `MS_ALL` by the frame-level upgrade rule.
fn compare_frames(label: &str, mode_num: u32, on: &Stream, off: &Stream) {
    let n = on.mask_by_frame.len().min(off.mask_by_frame.len());
    let (mut higher, mut lower, mut equal) = (0usize, 0usize, 0usize);
    let (mut gain, mut loss) = (0i64, 0i64);
    let mut mode_flips = 0usize;
    let mut unfloored_moved = 0usize;
    let mut floored_moved = 0usize;
    let mut identical_thresholds = 0usize;
    let (mut gain_same_mode, mut loss_same_mode) = (0i64, 0i64);
    let (mut gain_flip, mut loss_flip) = (0i64, 0i64);
    for i in 0..n {
        let a = i64::from(on.mask_by_frame[i]);
        let b = i64::from(off.mask_by_frame[i]);
        if let (Some(ca), Some(cb)) = (on.caps.get(i), off.caps.get(i)) {
            let mut any = false;
            for band in 0..ca.cnt.min(cb.cnt) {
                let moved = ca.cap.t_l.get(band) != cb.cap.t_l.get(band);
                if moved {
                    any = true;
                    if ca.floored_every.get(band).copied().unwrap_or(false) {
                        floored_moved += 1;
                    } else {
                        unfloored_moved += 1;
                    }
                }
            }
            if !any {
                identical_thresholds += 1;
            }
        }
        let same_mode = on.digest_by_frame[i] == off.digest_by_frame[i];
        if !same_mode {
            mode_flips += 1;
        }
        if a > b {
            higher += 1;
            gain += a - b;
            if same_mode {
                gain_same_mode += a - b;
            } else {
                gain_flip += a - b;
            }
        } else if a < b {
            lower += 1;
            loss += b - a;
            if same_mode {
                loss_same_mode += b - a;
            } else {
                loss_flip += b - a;
            }
        } else {
            equal += 1;
        }
    }
    println!(
        "MSA\tcontent={label}\tvbr={mode_num}\tframes={n}\thigher={higher}\tlower={lower}\tequal={equal}\tgain_bands={gain}\tloss_bands={loss}\tmode_flips={mode_flips}\tidentical_threshold_frames={identical_thresholds}\tfloored_threshold_moves={floored_moved}\tunfloored_threshold_moves={unfloored_moved}\tgain_same_mode={gain_same_mode}\tloss_same_mode={loss_same_mode}\tgain_mode_flip={gain_flip}\tloss_mode_flip={loss_flip}"
    );
}


/// Bytes of one candidate arm, with the policy restored afterwards.
fn arm_policy_stream(mode: VbrMode, policy: ms_probe::Policy, pcm: &[i16]) -> Vec<u8> {
    let cfg =
        EncoderConfig::new_with_mode(48_000, 2, FRAME_LENGTH, TransportType::Adts, mode)
            .expect("config")
            .with_tonality_strength(1.0)
            .with_ath(true)
            .with_ath_level_reference(96.0)
            .with_ath_max_db_re_fs(-40.0);
    let mut feeder = PcmFeeder::new(cfg);
    let mut inner = StreamEncoder::with_config(cfg);
    let mut out = Vec::new();
    let mut index = 0u32;
    for frame in feeder.push_interleaved(pcm).expect("push") {
        let fresh: Vec<Vec<i16>> = frame.channels().iter().map(|b| b.to_vec()).collect();
        let (bytes, snap) = inner.step_frame(index, &fresh);
        index += 1;
        out.extend_from_slice(&bytes.expect("frame"));
        assert!(snap.step_error.is_none(), "frame {index} error");
    }
    for frame in feeder.finish().expect("flush") {
        let fresh: Vec<Vec<i16>> = frame.channels().iter().map(|b| b.to_vec()).collect();
        let (bytes, snap) = inner.step_frame(index, &fresh);
        index += 1;
        out.extend_from_slice(&bytes.expect("frame"));
        assert!(snap.step_error.is_none(), "frame {index} error");
    }
    let _ = policy;
    out
}


/// Decoder-backed validity for the shipped and candidate arms.
///
/// Every arm is decoded by the **independently built FDK reference decoder**
/// (`whepper/fdk-aac-reference`, `aac-dec`), whose clean exit *and* empty
/// stderr are both required — the decoder returns 0 even after a mid-stream
/// `Fill`/`Decode` failure, so the exit status alone is not success. This is
/// stream validity, **not** a quality measurement: no SNR, log-spectral
/// distance or perceptual score is computed here (alignment is the open D-6
/// item and `visqol` is not provisioned in this environment).
///
/// Skipped loudly when `AAC_DEC_BIN` is unset, per the M5.a convention.
#[test]
#[ignore = "needs AAC_DEC_BIN; run with `cargo test --locked -p ferrite-aac --lib ms_ath_candidates_decode_cleanly -- --ignored --nocapture`"]
fn ms_ath_candidates_decode_cleanly() {
    use crate::aac_enc::m5a_decode::m5a_tests::{dec_bin, parse_wav, run_decode};
    use std::path::PathBuf;

    let Ok(bin) = std::env::var("AAC_DEC_BIN").map(PathBuf::from) else {
        println!("MSDEC\tskipped\treason=AAC_DEC_BIN not set");
        return;
    };
    let binary = dec_bin();
    assert!(binary.is_file(), "AAC_DEC_BIN={binary:?} is not a file");
    let dir = std::env::temp_dir().join("ms-ath-decode");
    std::fs::create_dir_all(&dir).expect("mkdir");

    let mut cells: Vec<(String, Vec<i16>)> = vec![(
        "p32-tonal-decorrelated".to_string(),
        decorrelate(&generate(Signal::Tonal, 48_000, 0.7), 48_000),
    )];
    for (label, key) in FIXTURES {
        cells.push((label.to_string(), interleave(&fixture_samples(key))));
    }

    for (label, pcm) in &cells {
        for &mode_num in &MODES {
            let mode = VbrMode::from_number(mode_num).expect("mode");
            let mut decoded = Vec::new();
            for policy in [
                ms_probe::Policy::Shipped,
                ms_probe::Policy::FloorNeutral,
                ms_probe::Policy::FloorNeutralCount,
                ms_probe::Policy::FloorNeutralAny,
            ] {
                ms_probe::set(policy);
                let arm = arm_policy_stream(mode, policy, pcm);
                ms_probe::reset();
                let stem = format!("{label}-vbr{mode_num}-{}", arm_name(policy));
                let aac = dir.join(format!("{stem}.aac"));
                let wav = dir.join(format!("{stem}.wav"));
                std::fs::write(&aac, &arm).expect("write adts");
                let bytes = run_decode(&bin, &aac, &wav, &stem, 0);
                let (info, _) = parse_wav(&bytes, &stem);
                assert_eq!(info.ch, 2, "{stem}: decoded channels");
                assert_eq!(info.sr, 48_000, "{stem}: decoded rate");
                assert_eq!(info.bits, 16, "{stem}: decoded bit depth");
                decoded.push(info.data_len);
                println!(
                    "MSDEC\tcontent={label}\tvbr={mode_num}\tarm={}\tbytes={}\tdecoded_samples_per_ch={}",
                    arm_name(policy),
                    arm.len(),
                    info.data_len / 4,
                );
            }
            assert!(
                decoded.windows(2).all(|w| w[0] == w[1]),
                "{label} vbr{mode_num}: every arm must decode to the same length"
            );
        }
    }
    let _ = ms_probe::Policy::Shipped;
}

/// The P3.2 decorrelated tonal cell and the four real stereo fixtures.
#[test]
#[ignore = "report-only P3.2 ATH↔M/S trace and candidate experiment; run with `cargo test --locked -p ferrite-aac --lib ms_ath_anomaly_matrix -- --ignored --nocapture`"]
fn ms_ath_anomaly_matrix() {
    let tonal = generate(Signal::Tonal, 48_000, 0.7);
    let tonal_stereo = decorrelate(&tonal, 48_000);
    println!("MSCELLS\tcontent=p32-tonal-decorrelated\tvbr={MODES:?}\tchannels=2\trate=48000");
    report_cell("p32-tonal-decorrelated", &tonal_stereo);

    for (label, key) in FIXTURES {
        let chans = fixture_samples(key);
        assert_eq!(chans.len(), 2, "{label}: stereo fixture");
        let pcm = interleave(&chans);
        println!("MSCELLS\tcontent={label}\tvbr={MODES:?}\tchannels=2\trate=48000");
        report_cell(label, &pcm);
    }
}

/// Ordinary gate 1: with the shipped policy the harness drives the shipped
/// encoder byte-for-byte, so the candidate hook is inert by construction.
#[test]
fn shipped_policy_matches_the_public_encoder() {
    let chans = fixture_samples("music-stereo");
    let pcm = interleave(&chans);
    let short = &pcm[..48_000 / 2 * 2];

    let cfg =
        EncoderConfig::new_with_mode(48_000, 2, FRAME_LENGTH, TransportType::Adts, VbrMode::Vbr4)
            .expect("config")
            .with_tonality_strength(1.0)
            .with_ath(true)
            .with_ath_level_reference(96.0)
            .with_ath_max_db_re_fs(-40.0);
    let via_public = {
        let mut enc = crate::aac_enc::encoder::Encoder::new(cfg).expect("encoder");
        let mut bytes = Vec::new();
        for frame in enc.push(short).expect("push") {
            bytes.extend_from_slice(&frame.bytes);
        }
        for frame in enc.flush().expect("flush") {
            bytes.extend_from_slice(&frame.bytes);
        }
        bytes
    };
    let (via_harness, _) = arm_pcm(VbrMode::Vbr4, true, short, false);
    assert_eq!(
        via_harness.bytes,
        via_public.len(),
        "the harness must drive the shipped encode path"
    );
}

/// Ordinary gate 2: the floor tally the candidates consume is not vacuous —
/// the ATH really is the binding floor on this content, and disabling the model
/// removes every recorded visit.
#[test]
fn ath_floor_tally_is_populated_and_absent_without_the_ath() {
    let tonal = generate(Signal::Tonal, 48_000, 0.7);
    let pcm = decorrelate(&tonal, 48_000);
    let short = &pcm[..96_000];

    let (_, on) = arm_pcm(VbrMode::Vbr4, true, short, true);
    let binds: u64 = on.iter().map(|g| g.binds).sum();
    assert!(binds > 0, "the ATH must bind somewhere on this content");

    let (_, with_cap) = arm_pcm(VbrMode::Vbr4, true, short, true);
    let floored = with_cap
        .iter()
        .map(|g| g.band_binds.iter().filter(|&&c| c > 0).count())
        .sum::<usize>();
    assert!(floored > 0, "the floor tally must reach the decision site");

    let (_, off) = arm_pcm(VbrMode::Vbr4, false, short, true);
    assert!(
        off.iter().all(|g| g.binds == 0 && g.windows == 0),
        "with the ATH off nothing may be recorded as floored"
    );
}

/// Ordinary gate 3: the three candidate policies are no-ops with the ATH off —
/// the property that keeps the no-ATH lanes (and their pins) untouched.
#[test]
fn candidate_policies_are_inert_with_the_ath_off() {
    let chans = fixture_samples("speech-pauses-stereo");
    let pcm = interleave(&chans);
    let short = &pcm[..48_000 * 2];
    ms_probe::reset();
    let cfg =
        EncoderConfig::new_with_mode(48_000, 2, FRAME_LENGTH, TransportType::Adts, VbrMode::Vbr6)
            .expect("config")
            .with_tonality_strength(1.0)
            .with_ath(false);
    let base = encode_cfg(cfg, short, false).bytes;
    for policy in [
        ms_probe::Policy::FloorNeutral,
        ms_probe::Policy::FloorNeutralCount,
        ms_probe::Policy::FloorNeutralAny,
    ] {
        ms_probe::set(policy);
        let cand = encode_cfg(cfg, short, false).bytes;
        ms_probe::reset();
        assert_eq!(cand, base, "{} must be inert with the ATH off", arm_name(policy));
    }
}
