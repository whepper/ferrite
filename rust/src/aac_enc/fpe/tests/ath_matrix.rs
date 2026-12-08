//! Ferrite: part of a Third-Party Modified Version of the Fraunhofer FDK AAC
//! Codec Library for Android. Modifications and Rust implementation copyright
//! © 2025–2026 Jeroen Steenvoorde. Modification notice date: 2026-12-10.
//! Package: ferrite-aac (package license FDK-AAC); see rust/NOTICE for the full license text.
//!
//! **P3.2 ATH characterization matrix — report-only, never a gate.**
//!
//! [ADR-0006](../../../../../docs/fpe/adr/0006-fpe-perceptual-upgrades.md) §10
//! ships the ISO 226 absolute threshold of hearing as an opt-in term of the PCM
//! floor. The `aac-convert` default enables it (`tonality = 1.0`, `ath @ 96 dB
//! SPL`), but that default was ratified from **VBR-5/VBR-6, 48 kHz, stereo
//! fixture** measurements only. This module measures the same model across the
//! lower VBR profiles (1–4), the reference profiles (5–6) and the sample rates
//! the encoder accepts (8/16/22.05/32/44.1/48 kHz), against three content
//! classes, so a gating rule (if one is warranted) can be decided from data
//! rather than extrapolated.
//!
//! Nothing here changes a default, records a pin, or asserts a quality claim.
//! The test is `#[ignore]`d: it prints a table and passes unconditionally.
//!
//! ```text
//! cd rust
//! cargo test --locked -p ferrite-aac --lib ath_characterization_matrix -- --ignored --nocapture
//! ```
//!
//! ## What is measured, and what cannot be
//!
//! Per cell (`signal × rate × VBR mode × arm`):
//!
//! - **Bitrate** and its delta against the `tonality = 1.0, ath = off` arm, the
//!   only difference between the two arms.
//! - **Frame-size distribution** (min / median / p95 / max ADTS frame bytes) and
//!   the **minimum-size frame count**, the in-band signature of a frame whose
//!   bands were floored into silence.
//! - **Stream validity**: an independent ADTS walk (syncword, layer, profile,
//!   sampling-frequency index, channel configuration, `frame_length`
//!   accounting, exact byte coverage). This is structural only.
//! - **Band-level ATH impact**, taken at the one site that applies the term
//!   (`fpe::thresholds::apply_pcm_floor_f`, [`super::super::thresholds::ath_probe`]):
//!   how many band-windows the model floored, on which bands, and the largest
//!   threshold raise in dB.
//!
//! **Decode-backed SNR / log-spectral distance is not available in this
//! environment** — Ferrite is encoder-only and no AAC decoder is provisioned
//! (ADR-0006 D-6, `docs/fpe/STATUS.md`). The threshold raise in dB is reported
//! instead: it is the amount by which a band must exceed a higher floor before
//! it receives bits at all, so it bounds the spectral effect without a decoder.
//! Decoder-backed validation stays with the CI `Independent AAC decode
//! validation` job.

use crate::aac_enc::config::{EncoderConfig, PsyEngineKind, TransportType, VbrMode, FRAME_LENGTH};
use crate::aac_enc::encoder::Encoder;
use crate::aac_enc::fpe::ath::AthParams;
use crate::aac_enc::fpe::constants::C_RATIO_F;
use crate::aac_enc::fpe::thresholds::ath_probe;
use crate::aac_enc::pcm::{PcmFeeder, PcmFrame};
use crate::aac_enc::sfb::{BlockKind, SfbConfig};
use crate::aac_enc::stream_driver::StreamEncoder;

/// Sample rates under test: every rate the requested matrix names, all of them
/// in `SUPPORTED_SAMPLE_RATES`.
const RATES: [u32; 6] = [8_000, 16_000, 22_050, 32_000, 44_100, 48_000];

/// VBR profiles: the lower modes under investigation, plus 5–6 as reference.
const MODES: [u32; 6] = [1, 2, 3, 4, 5, 6];

/// Sample rates the encoder can actually produce. `SUPPORTED_SAMPLE_RATES`
/// lists twelve, but `Encoder::new` screens to 44.1/48 kHz and
/// `psy_config::cfg_text` carries committed snapshots only for those two, so
/// the requested lower rates have no encode path at all (see the module doc).
const ENCODABLE_RATES: [u32; 2] = [44_100, 48_000];

/// Seconds of content per cell. Long enough for ~90 frames at 48 kHz.
const SECONDS: f64 = 2.5;

/// Content classes the request names: speech, tonal/music, quiet passage.
const SIGNALS: [Signal; 3] = [Signal::Speech, Signal::Tonal, Signal::Quiet];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Signal {
    Speech,
    Tonal,
    Quiet,
}

impl Signal {
    pub(super) fn name(self) -> &'static str {
        match self {
            Signal::Speech => "speech",
            Signal::Tonal => "tonal",
            Signal::Quiet => "quiet",
        }
    }
}

/// Deterministic 64-bit LCG (Numerical Recipes constants). Reproducibility is
/// the point: the same seed must give the same content on every run and every
/// platform, so no OS entropy and no floating-point state is involved.
struct Lcg(u64);

impl Lcg {
    fn new(seed: u64) -> Self {
        Self(seed | 1)
    }

    /// 31 uniform bits.
    fn next(&mut self) -> u32 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) as u32
    }

    /// Uniform in `[-1, 1)`.
    fn uni(&mut self) -> f64 {
        f64::from(self.next()) / 1_073_741_824.0 - 1.0
    }
}

/// Gaussian-weighted formant weight for a harmonic at `f` Hz.
fn formant(f: f64, centre: f64, width: f64) -> f64 {
    let d = (f - centre) / width;
    (-d * d).exp()
}

/// Deterministic synthetic content at `rate`, peak-normalised to `peak`, as
/// interleaved 16-bit PCM. Seeded per (class, rate) so a cell is reproducible
/// on its own.
pub(super) fn generate(signal: Signal, rate: u32, peak: f64) -> Vec<i16> {
    let n = (SECONDS * f64::from(rate)) as usize;
    let nyq = f64::from(rate) / 2.0;
    let mut rng = Lcg::new(match signal {
        Signal::Speech => 0x5EED_0001 ^ u64::from(rate),
        Signal::Tonal => 0x5EED_0002 ^ u64::from(rate),
        Signal::Quiet => 0x5EED_0003 ^ u64::from(rate),
    });
    let mut raw = Vec::with_capacity(n);
    let mut noise_state = 0.0f64;
    for i in 0..n {
        let t = i as f64 / f64::from(rate);
        let v = match signal {
            Signal::Speech => {
                // Four syllables with gaps: voiced harmonic stack swept by
                // three formants, plus a fricative burst in syllable two.
                let phase = (t / SECONDS * 4.0 * std::f64::consts::PI).sin();
                // A floor keeps the pauses at a low level instead of digital
                // silence, so a minimum-size frame means the bands were floored
                // rather than that the input was empty.
                let env = (0.05 + 0.95 * phase.max(0.0)).powf(0.7);
                let f0 = 118.0 + 6.0 * (2.0 * std::f64::consts::PI * 0.7 * t).sin();
                let mut voiced = 0.0;
                let mut h = 1;
                while f0 * (h as f64) < nyq.min(6_000.0) {
                    let f = f0 * h as f64;
                    let a = (formant(f, 700.0, 130.0)
                        + 0.6 * formant(f, 1_220.0, 200.0)
                        + 0.35 * formant(f, 2_600.0, 350.0))
                        / h as f64;
                    voiced += a * (2.0 * std::f64::consts::PI * f * t).sin();
                    h += 1;
                }
                let fricative = if (0.70..0.85).contains(&(t / SECONDS)) {
                    let n = rng.uni();
                    let hp = n - noise_state;
                    noise_state = n;
                    0.35 * hp
                } else {
                    noise_state = rng.uni();
                    0.0
                };
                env * voiced + fricative
            }
            Signal::Tonal => {
                // Harmonic complex with slow vibrato, plus quiet high partials
                // that the ATH is supposed to be able to retire.
                let vib = 1.0 + 0.002 * (2.0 * std::f64::consts::PI * 5.0 * t).sin();
                let mut v = 0.0;
                for h in 1..=12 {
                    let f = 220.0 * h as f64 * vib;
                    if f >= nyq {
                        break;
                    }
                    let trem =
                        1.0 + 0.25 * (2.0 * std::f64::consts::PI * (0.3 * h as f64) * t).sin();
                    v += trem * (2.0 * std::f64::consts::PI * f * t).sin() / (h as f64).powf(0.8);
                }
                for (f, amp) in [(8_000.0, 0.018), (14_000.0, 0.006)] {
                    if f < nyq * 0.95 {
                        v += amp * (2.0 * std::f64::consts::PI * f * t).sin();
                    }
                }
                v
            }
            Signal::Quiet => {
                // A quiet passage: tonal content 45 dB below full scale over a
                // low-passed noise floor, plus a quiet high partial. This is the
                // content class where an ATH tuned for loud programme material
                // is most likely to be too aggressive.
                let n = rng.uni();
                noise_state = 0.995 * noise_state + 0.005 * n;
                let mut v = 4.0 * noise_state;
                for h in 1..=5 {
                    let f = 180.0 * h as f64;
                    if f < nyq {
                        v += (2.0 * std::f64::consts::PI * f * t).sin() / (h as f64);
                    }
                }
                if nyq * 0.6 < 12_000.0 {
                    v += 0.12 * (2.0 * std::f64::consts::PI * nyq * 0.6 * t).sin();
                }
                v
            }
        };
        raw.push(v);
    }
    // Peak-normalise so the only level variable is the content class.
    let peak_raw = raw.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    let g = if peak_raw > 0.0 { peak / peak_raw } else { 0.0 };
    raw.iter()
        .map(|v| ((v * g) * 32_767.0).round().clamp(-32_768.0, 32_767.0) as i16)
        .collect()
}

/// Interleaves `mono` into a decorrelated stereo pair: the right channel is a
/// delayed, attenuated copy plus independent noise. Duplicating the mono
/// channel instead would make the MS side channel digital silence, which the
/// ATH flattens for reasons that say nothing about real stereo material.
pub(super) fn decorrelate(mono: &[i16], rate: u32) -> Vec<i16> {
    let mut rng = Lcg::new(0x5EED_0100 ^ u64::from(rate));
    let delay = 97;
    let mut out = Vec::with_capacity(mono.len() * 2);
    for (i, &l) in mono.iter().enumerate() {
        let delayed = if i >= delay { mono[i - delay] } else { 0 };
        let r = (0.75 * f64::from(delayed) + 0.25 * f64::from(l) + 24.0 * rng.uni())
            .round()
            .clamp(-32_768.0, 32_767.0) as i16;
        out.push(l);
        out.push(r);
    }
    out
}

/// One encoded stream plus the per-frame sizes the stream declares.
struct Stream {
    bytes: Vec<u8>,
    frames: Vec<usize>,
    /// Frames in which the stereo MS decision ran, and the summed MS mask
    /// population: the readout that shows whether the ATH moved the stereo
    /// tools rather than only the thresholds.
    ms_frames: usize,
    mask_ones: i64,
    /// Frames that entered the bit-reservoir recovery path
    /// (`FrameSnapshot::crash != -1`). Recorded, never asserted: recovery is
    /// production behaviour, and whether the ATH pushes a profile into it is
    /// exactly the kind of thing this matrix is meant to show.
    crashes: usize,
}

/// ADTS walk result — an independent check of what the encoder emitted.
struct AdtsWalk {
    frames: usize,
    bad: Vec<String>,
}

impl AdtsWalk {
    /// Walks the ADTS stream structurally: syncword, ID/layer, LC profile,
    /// sampling-frequency index, channel configuration, `frame_length`
    /// accounting, and exact byte coverage. No decoding.
    fn walk(bytes: &[u8], rate: u32, channels: u32) -> Self {
        let sf_index = match rate {
            96_000 => 0,
            88_200 => 1,
            64_000 => 2,
            48_000 => 3,
            44_100 => 4,
            32_000 => 5,
            24_000 => 6,
            22_050 => 7,
            16_000 => 8,
            12_000 => 9,
            11_025 => 10,
            8_000 => 11,
            _ => 15,
        };
        let mut bad = Vec::new();
        let mut pos = 0usize;
        let mut frames = 0usize;
        while pos + 7 <= bytes.len() {
            let h = &bytes[pos..pos + 7];
            if h[0] != 0xFF || (h[1] & 0xF0) != 0xF0 {
                bad.push(format!("frame {frames} @{pos}: bad syncword"));
                break;
            }
            if h[1] & 0x06 != 0 {
                bad.push(format!("frame {frames} @{pos}: layer != 0"));
            }
            let profile = (h[2] >> 6) & 0x03;
            if profile != 1 {
                bad.push(format!("frame {frames} @{pos}: profile {profile} != LC"));
            }
            let sf = (h[2] >> 2) & 0x0F;
            if sf != sf_index {
                bad.push(format!("frame {frames} @{pos}: sf {sf} != {sf_index}"));
            }
            let ch = ((h[2] & 0x01) << 2) | (h[3] >> 6);
            if ch != channels as u8 {
                bad.push(format!("frame {frames} @{pos}: ch {ch} != {channels}"));
            }
            let len = (usize::from(h[3] & 0x03) << 11)
                | (usize::from(h[4]) << 3)
                | (usize::from(h[5]) >> 5);
            if len < 7 {
                bad.push(format!("frame {frames} @{pos}: length {len} < header"));
                break;
            }
            if pos + len > bytes.len() {
                bad.push(format!(
                    "frame {frames} @{pos}: truncated ({len} > {})",
                    bytes.len() - pos
                ));
                break;
            }
            pos += len;
            frames += 1;
        }
        if pos != bytes.len() {
            bad.push(format!("trailing bytes: {pos} of {}", bytes.len()));
        }
        Self { frames, bad }
    }
}

/// Encodes `pcm` (mono or stereo interleaved) and returns the stream.
fn encode(
    rate: u32,
    channels: u32,
    mode: VbrMode,
    tonality: f64,
    ath: bool,
    use_q31: bool,
    pcm: &[i16],
) -> Stream {
    let cfg = EncoderConfig::new_with_mode(rate, channels, FRAME_LENGTH, TransportType::Adts, mode)
        .expect("config")
        .with_tonality_strength(tonality)
        .with_ath(ath)
        .with_ath_level_reference(96.0)
        .with_ath_max_db_re_fs(-40.0);
    let cfg = if use_q31 {
        cfg.with_psy_engine(PsyEngineKind::Q31)
    } else {
        cfg
    };
    let mut feeder = PcmFeeder::new(cfg);
    let mut inner = StreamEncoder::with_config(cfg);
    let mut out = Stream {
        bytes: Vec::new(),
        frames: Vec::new(),
        ms_frames: 0,
        mask_ones: 0,
        crashes: 0,
    };
    let mut index = 0u32;
    for frame in feeder.push_interleaved(pcm).expect("push") {
        push_frame(&mut inner, &mut index, &mut out, &frame);
    }
    for frame in feeder.finish().expect("flush") {
        push_frame(&mut inner, &mut index, &mut out, &frame);
    }
    out
}

fn push_frame(inner: &mut StreamEncoder, index: &mut u32, out: &mut Stream, frame: &PcmFrame) {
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
        out.ms_frames += 1;
        out.mask_ones += i64::from(snap.mask_ones);
    }
    if snap.crash != -1 {
        out.crashes += 1;
    }
    out.frames.push(bytes.len());
    out.bytes.extend_from_slice(&bytes);
}

/// Whether the shipped encoder implements `rate`. Evidence: `Encoder::new`
/// (`encoder.rs:289-296`) and the committed psy-configuration snapshot set
/// (`psy_config.rs:83`), both of which stop at 44.1/48 kHz.
fn encodable(rate: u32) -> &'static str {
    if ENCODABLE_RATES.contains(&rate) {
        "yes"
    } else {
        "no"
    }
}

fn percentile(sorted: &[usize], q: f64) -> usize {
    if sorted.is_empty() {
        return 0;
    }
    let i = ((sorted.len() - 1) as f64 * q).round() as usize;
    sorted[i.min(sorted.len() - 1)]
}

/// Per-cell ATH evidence from [`ath_probe`], reduced for the long layout.
struct ProbeSummary {
    windows: u64,
    floored_band_windows: u64,
    band_window_total: u64,
    raise_max_db: f64,
    /// Centre frequency of the highest band the model floored, in Hz.
    top_band_hz: f64,
}

fn summarise(groups: &[ath_probe::Group], long_bands: usize, centres: &[f64]) -> ProbeSummary {
    let g = groups
        .iter()
        .find(|g| g.active == long_bands)
        .or_else(|| groups.first());
    match g {
        None => ProbeSummary {
            windows: 0,
            floored_band_windows: 0,
            band_window_total: 0,
            raise_max_db: 0.0,
            top_band_hz: 0.0,
        },
        Some(g) => {
            let mut top = 0.0f64;
            for (b, &c) in centres.iter().enumerate().take(g.active) {
                if g.band_binds[b] > 0 {
                    top = top.max(c);
                }
            }
            ProbeSummary {
                windows: g.windows,
                floored_band_windows: g.binds,
                band_window_total: g.windows * g.active as u64,
                raise_max_db: g.raise_max_db,
                top_band_hz: top,
            }
        }
    }
}

/// Long-layout band table for one configuration: index, arithmetic band centre
/// in Hz, tabulated ATH in dB SPL, its fraction image in dB re full scale, and
/// the band energy (dBFS) at which the term starts binding.
struct BandRow {
    index: usize,
    centre_hz: f64,
    ath_db: f64,
    ath_db_re_fs: f64,
    crossover_dbfs: f64,
}

fn band_table(rate: u32, cfg: &EncoderConfig) -> (Vec<BandRow>, usize) {
    let sfb = SfbConfig::new(
        rate,
        BlockKind::Long,
        cfg.channel_bitrate(),
        cfg.effective_bandwidth_hz(),
        true,
        true,
    )
    .expect("sfb config");
    let params = AthParams {
        enabled: true,
        l_ref_db: 96.0,
        max_db_re_fs: -40.0,
    };
    let offs = sfb.offsets();
    let active = sfb.sfb_active();
    let lines = sfb.lines() as f64;
    let mut rows = Vec::with_capacity(active);
    for b in 0..active {
        let lo = f64::from(offs[b]);
        let hi = f64::from(offs[b + 1]);
        // Arithmetic band centre in Hz: geometric means collapse band 0 to 0 Hz,
        // and the tabulated curve is sampled per band centre, not per edge.
        let centre = 0.5 * (lo + hi) * f64::from(rate) / (2.0 * lines);
        let ath_db = sfb.ath_db()[b];
        let frac = params.fraction(ath_db);
        let crossover = 16.0 * frac / C_RATIO_F;
        rows.push(BandRow {
            index: b,
            centre_hz: centre,
            ath_db,
            ath_db_re_fs: if frac > 0.0 {
                10.0 * frac.log10()
            } else {
                f64::NEG_INFINITY
            },
            crossover_dbfs: if crossover > 0.0 {
                10.0 * crossover.log10()
            } else {
                f64::NEG_INFINITY
            },
        });
    }
    (rows, active)
}

/// `ath = off` reference: the same perceptual configuration minus the ATH.
fn report_cell(signal: Signal, rate: u32, mode_num: u32, pcm: &[i16], channels: u32, layout: &str) {
    let mode = VbrMode::from_number(mode_num).expect("mode");
    let off = encode(rate, channels, mode, 1.0, false, false, pcm);
    let mut probe_cells = Vec::new();
    ath_probe::start();
    let on = encode(rate, channels, mode, 1.0, true, false, pcm);
    probe_cells.extend(ath_probe::stop());

    let walk_off = AdtsWalk::walk(&off.bytes, rate, channels);
    let walk_on = AdtsWalk::walk(&on.bytes, rate, channels);
    let mut off_sorted = off.frames.clone();
    off_sorted.sort_unstable();
    let mut on_sorted = on.frames.clone();
    on_sorted.sort_unstable();

    let cfg = EncoderConfig::new_with_mode(rate, channels, FRAME_LENGTH, TransportType::Adts, mode)
        .expect("config");
    let (rows, active) = band_table(rate, &cfg);
    let centres: Vec<f64> = rows.iter().map(|r| r.centre_hz).collect();
    let summary = summarise(&probe_cells, active, &centres);

    let secs = on.frames.len() as f64 * 1024.0 / f64::from(rate);
    let bps_off = off.bytes.len() as f64 * 8.0 / secs;
    let bps_on = on.bytes.len() as f64 * 8.0 / secs;
    let delta = if !off.bytes.is_empty() {
        100.0 * (on.bytes.len() as f64 - off.bytes.len() as f64) / off.bytes.len() as f64
    } else {
        0.0
    };
    let min_off = off_sorted.first().copied().unwrap_or(0);
    let min_on = on_sorted.first().copied().unwrap_or(0);
    let at_min_off = off.frames.iter().filter(|&&f| f == min_off).count();
    let at_min_on = on.frames.iter().filter(|&&f| f == min_on).count();

    if let Some(g) = probe_cells.iter().find(|g| g.active == active) {
        let mut hits = String::new();
        for b in 0..g.active.min(centres.len()) {
            if g.band_binds[b] > 0 {
                let mean = g.band_raise_db_sum[b] / g.band_binds[b] as f64;
                hits.push_str(&format!(
                    "{}:{:.0}:{:.1}:{:.0} ",
                    b, centres[b], g.band_binds[b] as f64, mean
                ));
            }
        }
        println!(
            "ATHHITS\tsig={}\trate={}\tlayout={}\tvbr={}\tbands_hit={}\tband:centre_hz:binds:mean_raise_db={}",
            signal.name(),
            rate,
            layout,
            mode_num,
            g.band_binds.iter().filter(|&&c| c > 0).count(),
            hits.trim_end(),
        );
    }
    println!(
        "ATHPROBE\tsig={}\trate={}\tlayout={}\tvbr={}\tgroups={}\tlong_bands={}\twindows={}",
        signal.name(),
        rate,
        layout,
        mode_num,
        probe_cells.len(),
        active,
        summary.windows,
    );

    let floored_pct = if summary.band_window_total > 0 {
        100.0 * summary.floored_band_windows as f64 / summary.band_window_total as f64
    } else {
        0.0
    };
    println!(
        "ATHM\tsig={}\trate={}\tlayout={}\tvbr={}\tbytes_off={}\tbytes_on={}\tframes={}\tbps_off={:.0}\tbps_on={:.0}\tdelta_pct={:.2}\toff_min={}\toff_p50={}\toff_p95={}\toff_max={}\ton_min={}\ton_p50={}\ton_p95={}\ton_max={}\toff_at_min={}\ton_at_min={}\toff_crash={}\ton_crash={}\toff_ms={}\ton_ms={}\toff_mask={}\ton_mask={}\tfloored_bw={}\tfloored_pct={:.1}\traise_max_db={:.1}\ttop_floored_hz={:.0}",
        signal.name(),
        rate,
        layout,
        mode_num,
        off.bytes.len(),
        on.bytes.len(),
        off.frames.len(),
        bps_off,
        bps_on,
        delta,
        min_off,
        percentile(&off_sorted, 0.5),
        percentile(&off_sorted, 0.95),
        off_sorted.last().copied().unwrap_or(0),
        min_on,
        percentile(&on_sorted, 0.5),
        percentile(&on_sorted, 0.95),
        on_sorted.last().copied().unwrap_or(0),
        at_min_off,
        at_min_on,
        off.crashes,
        on.crashes,
        off.ms_frames,
        on.ms_frames,
        off.mask_ones,
        on.mask_ones,
        summary.floored_band_windows,
        floored_pct,
        summary.raise_max_db,
        summary.top_band_hz,
    );

    if !walk_off.bad.is_empty() || !walk_on.bad.is_empty() {
        println!(
            "ATHWALK_FAIL\t{}\t{}\t{}\toff={:?}\ton={:?}",
            signal.name(),
            rate,
            mode_num,
            walk_off.bad,
            walk_on.bad
        );
    }
    println!(
        "ATHWALK\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
        signal.name(),
        rate,
        mode_num,
        walk_off.frames,
        walk_on.frames,
        if walk_off.bad.is_empty() { "ok" } else { "BAD" },
        if walk_on.bad.is_empty() { "ok" } else { "BAD" },
    );
}

/// The matrix drives `PcmFeeder` + `StreamEncoder` rather than the public
/// `Encoder`, because `Encoder::new` screens the sample rate to 44.1/48 kHz
/// (`encoder.rs:289-296`) while `SfbConfig` and the whole psy/frontend chain
/// tabulate all twelve `SUPPORTED_SAMPLE_RATES`. That is a real product
/// boundary, not a harness convenience, so the harness must prove it measures
/// the same pipeline the shipped API does wherever both are reachable.
#[test]
fn internal_drive_matches_the_public_encoder_at_48k() {
    let rate = 48_000u32;
    let pcm = generate(Signal::Tonal, rate, 0.5);
    let short = &pcm[..(rate as usize) / 5];
    let via_internal = encode(rate, 1, VbrMode::Vbr6, 1.0, true, false, short);

    let cfg =
        EncoderConfig::new_with_mode(rate, 1, FRAME_LENGTH, TransportType::Adts, VbrMode::Vbr6)
            .expect("config")
            .with_tonality_strength(1.0)
            .with_ath(true)
            .with_ath_level_reference(96.0)
            .with_ath_max_db_re_fs(-40.0);
    let mut enc = Encoder::new(cfg).expect("encoder");
    let mut bytes = Vec::new();
    for frame in enc.push(short).expect("push") {
        bytes.extend_from_slice(&frame.bytes);
    }
    for frame in enc.flush().expect("flush") {
        bytes.extend_from_slice(&frame.bytes);
    }

    assert_eq!(
        via_internal.bytes, bytes,
        "the characterization harness must drive the shipped encode path"
    );
}

#[test]
#[ignore = "report-only P3.2 ATH characterization matrix; run with `cargo test --locked -p ferrite-aac --lib ath_characterization_matrix -- --ignored --nocapture`"]
fn ath_characterization_matrix() {
    println!(
        "ATHRATES\trates={:?}\tmodes={:?}\tseconds={}\tsignals={:?}",
        RATES,
        MODES,
        SECONDS,
        SIGNALS.map(Signal::name)
    );

    for &rate in &RATES {
        let cfg =
            EncoderConfig::new_with_mode(rate, 1, FRAME_LENGTH, TransportType::Adts, VbrMode::Vbr6)
                .expect("config");
        let (rows, active) = band_table(rate, &cfg);
        let over = |db: f64| rows.iter().filter(|r| r.crossover_dbfs >= db).count();
        println!(
            "ATHBANDS_HEADER\trate={rate}\tencodable={}\tbands={active}\tbandwidth={}\tbinds_ge_ceiling=-40:{},-30:{},-20:{},-10:{}",
            encodable(rate),
            cfg.effective_bandwidth_hz(),
            over(-40.0),
            over(-30.0),
            over(-20.0),
            over(-10.0),
        );
        for r in &rows {
            println!(
                "ATHBAND\t{rate}\t{}\t{:.0}\t{:.1}\t{:.1}\t{:.1}",
                r.index, r.centre_hz, r.ath_db, r.ath_db_re_fs, r.crossover_dbfs
            );
        }
    }

    for &signal in &SIGNALS {
        let peak = match signal {
            Signal::Speech | Signal::Tonal => 0.7,
            Signal::Quiet => 0.0032,
        };
        for &rate in &ENCODABLE_RATES {
            let pcm = generate(signal, rate, peak);
            for &mode in &MODES {
                report_cell(signal, rate, mode, &pcm, 1, "mono");
            }
        }
    }

    for &signal in &SIGNALS {
        let peak = match signal {
            Signal::Speech | Signal::Tonal => 0.7,
            Signal::Quiet => 0.0032,
        };
        let rate = 48_000u32;
        let mono = generate(signal, rate, peak);
        let stereo = decorrelate(&mono, rate);
        for &mode in &[2u32, 4, 6] {
            report_cell(signal, rate, mode, &stereo, 2, "stereo");
        }
    }

    for &signal in &SIGNALS {
        let peak = match signal {
            Signal::Speech | Signal::Tonal => 0.7,
            Signal::Quiet => 0.0032,
        };
        for &rate in &ENCODABLE_RATES {
            let pcm = generate(signal, rate, peak);
            for &mode_num in &[4u32, 6] {
                let mode = VbrMode::from_number(mode_num).expect("mode");
                let stream = encode(rate, 1, mode, 0.0, false, true, &pcm);
                let walk = AdtsWalk::walk(&stream.bytes, rate, 1);
                println!(
                    "ATHQ31\tsig={}\trate={}\tvbr={}\tbytes={}\tframes={}\twalk={}\twalk_frames={}",
                    signal.name(),
                    rate,
                    mode_num,
                    stream.bytes.len(),
                    stream.frames.len(),
                    if walk.bad.is_empty() { "ok" } else { "BAD" },
                    walk.frames,
                );
            }
        }
    }
}
