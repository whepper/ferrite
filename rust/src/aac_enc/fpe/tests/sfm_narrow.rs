//! Ferrite: part of a Third-Party Modified Version of the Fraunhofer FDK AAC
//! Codec Library for Android. Modifications and Rust implementation copyright
//! © 2025–2026 Jeroen Steenvoorde. Modification notice date: 2026-12-11.
//! Package: ferrite-aac (package license FDK-AAC); see rust/NOTICE for the full license text.
//!
//! **P3.1 narrow-band SFM characterization — report-only, never a gate.**
//!
//! [ADR-0006](../../../../../docs/fpe/adr/0006-fpe-perceptual-upgrades.md) §2.2
//! defines tonality as spectral flatness (SFM) per scalefactor band and §2.3
//! turns it into a bounded ±3 dB correction of `C_RATIO_F`. SFM over a band of
//! `n` lines has only `n − 1` degrees of freedom, so the narrow bands of the
//! short-window layouts are the least trustworthy place in the model: with two
//! lines a band can read almost perfectly tonal from a single dominant line, and
//! it can read perfectly flat from two comparable ones. This module measures
//! what the shipped chain actually does there on transient-heavy material, and
//! what the candidate `band_width <= k` tunings would change.
//!
//! **Nothing here changes a default, records a pin, or asserts a quality
//! claim.** The matrix test is `#[ignore]`d: it prints rows and passes
//! unconditionally. The three ordinary gates in this module assert only
//! structural facts (the shipped band-width floor, the bit-identity of the
//! no-op candidate rules, and that the harness drives the shipped encode path).
//!
//! ```text
//! cd rust
//! cargo test --locked -p ferrite-aac --lib narrow_band_sfm_characterization_matrix -- --ignored --nocapture
//! ```
//!
//! ## What is measured
//!
//! Per cell (fixture × VBR mode × arm):
//!
//! - **Bitrate deltas** against two references: `tonal_off` (no tonality model
//!   at all, so the model's total cost is visible) and `tonal1_ath_off` (the
//!   shipped model with the ATH arm off, so a candidate rule's effect is not
//!   confounded with the P3.2 floor).
//! - **Short-block coverage** — short windows and derived short frames, from the
//!   test-only [`sfm_probe`] hook at the one site that computes SFM, so the
//!   counts describe the shipped measurement rather than a re-implementation.
//! - **Narrow-band hit rates** — the share of band-windows with `n = 2`,
//!   `n = 3`, `n = 4`, and the `n >= 5` remainder, per window layout.
//! - **Tonality distribution on the narrowest bands** — computed `tau` mean /
//!   max / `>= 0.9` share per band class, its 0.1-wide histogram, and the
//!   threshold shift in dB that `tonality = 1.0` applies for that `tau`.
//! - **Independent decode validity** — every emitted stream is decoded by the
//!   pinned reference `aac-dec` (`AAC_DEC_BIN`, the M5.a discipline: clean exit
//!   **and** empty stderr **and** a structurally valid WAV). Where the decoder
//!   is provisioned, the delay-aligned error against the source and the
//!   pre-onset error of the transient fixtures are reported as well, which is
//!   the over-masking / pre-echo axis the SFM model can move.
//!
//! Without `AAC_DEC_BIN` every cell prints `dec=skip` and the module still
//! produces the structural ADTS walk, exactly as the P3.2 ATH matrix does.

use crate::aac_enc::config::{EncoderConfig, TransportType, VbrMode, FRAME_LENGTH};
use crate::aac_enc::encoder::Encoder;
use crate::aac_enc::fpe::tonality::sfm_probe::{self, Group, Policy};
use crate::aac_enc::fpe::tonality::TonalityParams;
use crate::aac_enc::m5a_decode::m5a_tests::{parse_wav, run_decode};
use crate::aac_enc::pcm::{PcmFeeder, PcmFrame};
use crate::aac_enc::sfb::{BlockKind, SfbConfig};
use crate::aac_enc::stream_driver::StreamEncoder;
use crate::aac_enc::testdata;

/// Sample rate of every cell. 44.1/48 kHz are the only encodable rates (see the
/// P3.2 ATH matrix, F1); 48 kHz is used so the short layout has the widest band
/// set (`SHORT_48000`, 14 bands) and the `n = 4` head bands are present.
const RATE: u32 = 48_000;

/// VBR profiles under test.
const MODES: [u32; 3] = [2, 4, 6];

/// Seconds of synthetic content per cell.
const SECONDS: f64 = 2.5;

/// Samples taken from each committed 10 s WAV fixture (the P3.2 matrix length,
/// so the two evidence sets are comparable; only deltas are read from it).
const REPO_SLICE: usize = 120_000;

/// Arms. `policy` is the test-only narrow-band rule under characterization.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Arm {
    name: &'static str,
    strength: f64,
    ath: bool,
    policy: PolicyEq,
}

/// `sfm_probe::Policy` is not `Eq` (it carries floats); this wrapper makes the
/// arm table a plain `const` and reproduces the policy at use sites.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum PolicyEq {
    Shipped,
    NeutralLe(usize),
    ZeroLe(usize),
    DampShort(u32),
    CapShort(u32),
}

impl PolicyEq {
    fn policy(self) -> Policy {
        match self {
            PolicyEq::Shipped => Policy::Shipped,
            PolicyEq::NeutralLe(k) => Policy::NeutralLe(k),
            PolicyEq::ZeroLe(k) => Policy::ZeroLe(k),
            PolicyEq::DampShort(p) => Policy::DampShort(f64::from(p) / 100.0),
            PolicyEq::CapShort(p) => Policy::CapShort(f64::from(p) / 100.0),
        }
    }

    fn label(self) -> String {
        match self {
            PolicyEq::Shipped => "shipped".to_string(),
            PolicyEq::NeutralLe(k) => format!("neutral_le_{k}"),
            PolicyEq::ZeroLe(k) => format!("zero_le_{k}"),
            PolicyEq::DampShort(p) => format!("damp_short_{p}e-2"),
            PolicyEq::CapShort(p) => format!("cap_short_{p}e-2"),
        }
    }
}

/// `tonal_off` is the no-model reference; `tonal1_off` / `tonal1_ath96` are the
/// two shipped arms the request names. The candidates are the two readings of
/// "skip narrow bands to neutral" (`neutral_le_*` = exactly unity gain,
/// `zero_le_4` = `tau = 0`, which is the *noise* end and therefore the loosest
/// setting), the two damped short-block variants, and the neutral rule applied
/// on top of the shipped `aac-convert` default.
const ARMS: [Arm; 10] = [
    Arm {
        name: "tonal_off",
        strength: 0.0,
        ath: false,
        policy: PolicyEq::Shipped,
    },
    Arm {
        name: "tonal1_ath_off",
        strength: 1.0,
        ath: false,
        policy: PolicyEq::Shipped,
    },
    Arm {
        name: "tonal1_ath96",
        strength: 1.0,
        ath: true,
        policy: PolicyEq::Shipped,
    },
    Arm {
        name: "neutral_le_2",
        strength: 1.0,
        ath: false,
        policy: PolicyEq::NeutralLe(2),
    },
    Arm {
        name: "neutral_le_3",
        strength: 1.0,
        ath: false,
        policy: PolicyEq::NeutralLe(3),
    },
    Arm {
        name: "neutral_le_4",
        strength: 1.0,
        ath: false,
        policy: PolicyEq::NeutralLe(4),
    },
    Arm {
        name: "zero_le_4",
        strength: 1.0,
        ath: false,
        policy: PolicyEq::ZeroLe(4),
    },
    Arm {
        name: "damp_short_50",
        strength: 1.0,
        ath: false,
        policy: PolicyEq::DampShort(50),
    },
    Arm {
        name: "cap_short_50",
        strength: 1.0,
        ath: false,
        policy: PolicyEq::CapShort(50),
    },
    Arm {
        name: "neutral_le_4_ath96",
        strength: 1.0,
        ath: true,
        policy: PolicyEq::NeutralLe(4),
    },
];

/// Deterministic 64-bit LCG (Numerical Recipes constants): the same seed must
/// give the same content on every run and platform, so no OS entropy and no
/// floating-point state is involved.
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

/// Content classes. The first three are the transient-heavy material the
/// request names; the last two are the steady-state controls.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Signal {
    Castanets,
    ImpulseTrain,
    Percussive,
    Tonal,
    Speech,
}

impl Signal {
    fn name(self) -> &'static str {
        match self {
            Signal::Castanets => "castanets",
            Signal::ImpulseTrain => "impulse-train",
            Signal::Percussive => "percussive",
            Signal::Tonal => "tonal",
            Signal::Speech => "speech",
        }
    }

    fn transient(self) -> bool {
        matches!(
            self,
            Signal::Castanets | Signal::ImpulseTrain | Signal::Percussive
        )
    }
}

/// One fixture: interleaved 16-bit PCM plus the exact attack positions (in
/// per-channel samples) the pre-onset error is measured against.
struct Fixture {
    name: String,
    channels: u32,
    rate: u32,
    interleaved: Vec<i16>,
    /// Per-channel sample index of each attack onset.
    attacks: Vec<usize>,
    /// True when the material is transient-heavy by construction.
    transient: bool,
}

impl Fixture {
    fn per_channel(&self) -> usize {
        self.interleaved.len() / self.channels as usize
    }
}

/// Deterministic synthetic transient and control material at `RATE`, peak
/// normalised to `peak`. Returns mono samples plus the attack positions.
fn synthetic(signal: Signal, peak: f64) -> (Vec<f64>, Vec<usize>) {
    let rate = f64::from(RATE);
    let n = (SECONDS * rate) as usize;
    let mut rng = Lcg::new(match signal {
        Signal::Castanets => 0x5EED_0011,
        Signal::ImpulseTrain => 0x5EED_0012,
        Signal::Percussive => 0x5EED_0013,
        Signal::Tonal => 0x5EED_0014,
        Signal::Speech => 0x5EED_0015,
    });
    let mut raw = vec![0.0f64; n];
    let mut attacks = Vec::new();
    // High-passed noise state, shared by the transient classes so each burst is
    // broadband rather than low-heavy.
    let mut prev_noise = 0.0f64;
    match signal {
        Signal::Castanets => {
            // Castanets: a dense stream of sharp broadband clicks (~6.5 Hz) with
            // a fast-decaying resonant body. Every hit is a fresh attack, which
            // is exactly the material the short-block switch is designed for.
            let period = (rate / 6.5) as usize;
            let mut t0 = 300usize;
            while t0 < n {
                attacks.push(t0);
                let amp = if attacks.len() % 3 == 0 { 0.55 } else { 1.0 };
                let body = [
                    (2_600.0, 0.55, 0.045),
                    (4_100.0, 0.35, 0.030),
                    (6_800.0, 0.22, 0.018),
                ];
                for i in 0..(rate * 0.12) as usize {
                    let t = t0 + i;
                    if t >= n {
                        break;
                    }
                    let local = i as f64 / rate;
                    let mut v = 0.0;
                    for (f, a, tau) in body {
                        let decay = (-local / tau).exp();
                        v += a * decay * (2.0 * std::f64::consts::PI * f * local).sin();
                    }
                    if i < 96 {
                        let nz = rng.uni();
                        let hp = nz - prev_noise;
                        prev_noise = nz;
                        v += 1.4 * (-local / 0.0015).exp() * hp;
                    }
                    raw[t] += amp * v;
                }
                t0 += (period as f64 * (1.0 + 0.18 * rng.uni())) as usize;
            }
        }
        Signal::ImpulseTrain => {
            // Sharp impulse train: single-sample clicks with alternating level,
            // the worst case for a flatness measure (a perfectly flat spectrum
            // window, i.e. tau ~ 0, i.e. the maximally "noise-like" reading).
            let period = 1_500usize;
            let mut t0 = 200usize;
            while t0 < n {
                attacks.push(t0);
                raw[t0] += if attacks.len() % 2 == 0 { 0.45 } else { 1.0 };
                t0 += period;
            }
        }
        Signal::Percussive => {
            // Percussive attacks: a low thump plus a mid crack and a short
            // high-passed noise burst, every ~250 ms.
            let period = (rate * 0.25) as usize;
            let mut t0 = 500usize;
            while t0 < n {
                attacks.push(t0);
                let amp = if attacks.len() % 4 == 0 { 0.7 } else { 1.0 };
                for i in 0..(rate * 0.16) as usize {
                    let t = t0 + i;
                    if t >= n {
                        break;
                    }
                    let local = i as f64 / rate;
                    let thump = (-local / 0.055).exp();
                    let crack = (-local / 0.02).exp();
                    let mut v = 0.9 * thump * (2.0 * std::f64::consts::PI * 65.0 * local).sin();
                    v += 0.4 * crack * (2.0 * std::f64::consts::PI * 410.0 * local).sin();
                    if i < 480 {
                        let nz = rng.uni();
                        let hp = nz - prev_noise;
                        prev_noise = nz;
                        v += 0.8 * (-local / 0.008).exp() * hp;
                    }
                    raw[t] += amp * v;
                }
                t0 += period;
            }
        }
        Signal::Tonal => {
            // Steady-state tonal control: a 12-partial harmonic complex with
            // slow vibrato and no transients at all.
            for i in 0..n {
                let t = i as f64 / rate;
                let vib = 1.0 + 0.002 * (2.0 * std::f64::consts::PI * 5.0 * t).sin();
                let mut v = 0.0;
                for h in 1..=12 {
                    let f = 220.0 * h as f64 * vib;
                    if f >= rate / 2.0 {
                        break;
                    }
                    v += (2.0 * std::f64::consts::PI * f * t).sin() / (h as f64).powf(0.8);
                }
                raw[i] = v;
            }
        }
        Signal::Speech => {
            // Speech control: four syllables with gaps, a voiced harmonic stack
            // shaped by three formants plus a fricative burst in syllable two;
            // the pauses keep a low noise floor so a small frame means floored
            // bands rather than an empty input.
            let mut lp = 0.0f64;
            for i in 0..n {
                let t = i as f64 / rate;
                let phase = (t / SECONDS * 4.0 * std::f64::consts::PI).sin();
                let env = (0.05 + 0.95 * phase.max(0.0)).powf(0.7);
                let f0 = 118.0 + 6.0 * (2.0 * std::f64::consts::PI * 0.7 * t).sin();
                let mut voiced = 0.0;
                let mut h = 1;
                while f0 * (h as f64) < rate / 2.0 && f0 * (h as f64) < 6_000.0 {
                    let f = f0 * h as f64;
                    let fm = |c: f64, w: f64| {
                        let d = (f - c) / w;
                        (-d * d).exp()
                    };
                    let shaped =
                        fm(700.0, 130.0) + 0.6 * fm(1_220.0, 200.0) + 0.35 * fm(2_600.0, 350.0);
                    let a = shaped / h as f64;
                    voiced += a * (2.0 * std::f64::consts::PI * f * t).sin();
                    h += 1;
                }
                let nz = rng.uni();
                let hp = nz - lp;
                lp = nz;
                let fricative = if (0.70..0.85).contains(&(t / SECONDS)) {
                    0.35 * hp
                } else {
                    0.0
                };
                raw[i] = env * voiced + fricative;
            }
        }
    }
    let peak_raw = raw.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    let g = if peak_raw > 0.0 { peak / peak_raw } else { 0.0 };
    for v in raw.iter_mut() {
        *v *= g;
    }
    (raw, attacks)
}

/// Mono synthetic fixture.
fn synthetic_fixture(signal: Signal, peak: f64) -> Fixture {
    let (raw, attacks) = synthetic(signal, peak);
    Fixture {
        name: signal.name().to_string(),
        channels: 1,
        rate: RATE,
        interleaved: raw
            .iter()
            .map(|v| (v * 32_767.0).round().clamp(-32_768.0, 32_767.0) as i16)
            .collect(),
        attacks,
        transient: signal.transient(),
    }
}

/// In-repo fixture (the corner of the committed corpus that drives short
/// blocks), interleaved and truncated to [`REPO_SLICE`] per channel.
fn repo_fixture(key: &str) -> Fixture {
    let pcm = testdata::fixture_samples(key);
    let channels = pcm.len() as u32;
    let per = pcm[0].len().min(REPO_SLICE);
    let mut interleaved = Vec::with_capacity(per * channels as usize);
    for i in 0..per {
        for ch in &pcm {
            interleaved.push(ch[i]);
        }
    }
    Fixture {
        name: key.to_string(),
        channels,
        rate: testdata::fixture_sample_rate(key),
        interleaved,
        attacks: Vec::new(),
        transient: true,
    }
}

/// One encoded stream plus its probe groups.
struct Stream {
    bytes: Vec<usize>,
    raw: Vec<u8>,
    frames: usize,
    groups: Vec<Group>,
    crashes: usize,
    short_windows: u64,
}

/// Encodes `pcm` with one arm and returns the stream plus its probe groups.
fn encode(channels: u32, mode: VbrMode, arm: &Arm, interleaved: &[i16]) -> (Stream, Vec<u8>) {
    let cfg = EncoderConfig::new_with_mode(RATE, channels, FRAME_LENGTH, TransportType::Adts, mode)
        .expect("config")
        .with_tonality_strength(arm.strength)
        .with_ath(arm.ath)
        .with_ath_level_reference(96.0)
        .with_ath_max_db_re_fs(-40.0);
    let mut feeder = PcmFeeder::new(cfg);
    let mut inner = StreamEncoder::with_config(cfg);
    let mut out = Stream {
        bytes: Vec::new(),
        raw: Vec::new(),
        frames: 0,
        groups: Vec::new(),
        crashes: 0,
        short_windows: 0,
    };
    let mut index = 0u32;
    sfm_probe::start(arm.policy.policy());
    for frame in feeder.push_interleaved(interleaved).expect("push") {
        push_frame(&mut inner, &mut index, &mut out, &frame);
    }
    for frame in feeder.finish().expect("flush") {
        push_frame(&mut inner, &mut index, &mut out, &frame);
    }
    out.groups = sfm_probe::stop();
    out.short_windows = out
        .groups
        .iter()
        .find(|g| g.short)
        .map(|g| g.windows)
        .unwrap_or(0);
    let raw = out.raw.clone();
    (out, raw)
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
    if snap.crash != -1 {
        out.crashes += 1;
    }
    out.frames += 1;
    out.bytes.push(bytes.len());
    out.raw.extend_from_slice(&bytes);
}

/// Independent ADTS walk: syncword, layer, LC profile, sampling-frequency
/// index, channel configuration, `frame_length` accounting, exact coverage.
fn adts_walk(bytes: &[u8], channels: u32) -> Result<usize, String> {
    let sf_index = match RATE {
        48_000 => 3,
        44_100 => 4,
        _ => 15,
    };
    let mut pos = 0usize;
    let mut frames = 0usize;
    while pos + 7 <= bytes.len() {
        let h = &bytes[pos..pos + 7];
        if h[0] != 0xFF || (h[1] & 0xF0) != 0xF0 {
            return Err(format!("frame {frames} @{pos}: bad syncword"));
        }
        if h[1] & 0x06 != 0 {
            return Err(format!("frame {frames} @{pos}: layer != 0"));
        }
        let profile = (h[2] >> 6) & 0x03;
        if profile != 1 {
            return Err(format!("frame {frames} @{pos}: profile {profile} != LC"));
        }
        let sf = (h[2] >> 2) & 0x0F;
        if sf != sf_index {
            return Err(format!("frame {frames} @{pos}: sf {sf} != {sf_index}"));
        }
        let ch = ((h[2] & 0x01) << 2) | (h[3] >> 6);
        if ch != channels as u8 {
            return Err(format!("frame {frames} @{pos}: ch {ch} != {channels}"));
        }
        let len =
            (usize::from(h[3] & 0x03) << 11) | (usize::from(h[4]) << 3) | (usize::from(h[5]) >> 5);
        if len < 7 || pos + len > bytes.len() {
            return Err(format!("frame {frames} @{pos}: bad length {len}"));
        }
        pos += len;
        frames += 1;
    }
    if pos != bytes.len() {
        return Err(format!("trailing bytes: {pos} of {}", bytes.len()));
    }
    Ok(frames)
}

/// Decoded PCM per channel, or `None` when no decoder is provisioned.
fn decode(stream: &[u8], channels: u32, tag: &str, run: u32) -> Option<Vec<Vec<i32>>> {
    let bin = std::env::var("AAC_DEC_BIN").ok()?;
    let bin = std::path::PathBuf::from(bin);
    assert!(bin.is_file(), "AAC_DEC_BIN={bin:?} is not a file");
    let dir = std::env::temp_dir().join(format!("sfm-narrow-{run}"));
    std::fs::create_dir_all(&dir).expect("mkdir sfm-narrow");
    let aac = dir.join(format!("{tag}.aac"));
    let wav = dir.join(format!("{tag}.wav"));
    std::fs::write(&aac, stream).expect("write adts");
    let bytes = run_decode(&bin, &aac, &wav, tag, run);
    let (info, off) = parse_wav(&bytes, tag);
    assert_eq!(u32::from(info.ch), channels, "{tag}: decoded channels");
    assert_eq!(info.sr, RATE, "{tag}: decoded rate");
    assert_eq!(info.bits, 16, "{tag}: decoded bit depth");
    let mut out = vec![Vec::new(); channels as usize];
    for fr in bytes[off..].chunks_exact(4) {
        let l = i16::from_le_bytes([fr[0], fr[1]]) as i32;
        let r = i16::from_le_bytes([fr[2], fr[3]]) as i32;
        if channels == 1 {
            out[0].push(l);
        } else {
            out[0].push(l);
            out[1].push(r);
        }
    }
    Some(out)
}

/// Delay-compensating integer lag between `src` and `dec`, minimized over a
/// search prefix. The encoder/decoder delay is a property of the pipeline, not
/// of the tonality arm, so the reference arm's lag is reused for every arm of
/// the same fixture.
fn find_best_lag(src: &[Vec<i32>], dec: &[Vec<i32>], search_len: usize) -> i64 {
    let mut best_lag = 0i64;
    let mut best_err = u128::MAX;
    for lag in -2_048i64..=2_048i64 {
        let mut sse = 0u128;
        let mut count = 0usize;
        for (sc, dc) in src.iter().zip(dec.iter()) {
            for i in 0..search_len.min(sc.len()) {
                let j = i as i64 + lag;
                if j < 0 || j as usize >= dc.len() {
                    continue;
                }
                let d = (sc[i] - dc[j as usize]) as i64;
                sse += (d * d) as u128;
                count += 1;
            }
        }
        if count > 0 && sse < best_err {
            best_err = sse;
            best_lag = lag;
        }
    }
    best_lag
}

/// Aligned error RMS (in source LSBs) over the whole fixture.
fn aligned_rms(src: &[Vec<i32>], dec: &[Vec<i32>], lag: i64) -> f64 {
    let mut sse = 0u128;
    let mut count = 0usize;
    for (sc, dc) in src.iter().zip(dec.iter()) {
        for (i, &s) in sc.iter().enumerate() {
            let j = i as i64 + lag;
            if j < 0 || j as usize >= dc.len() {
                continue;
            }
            let d = (s - dc[j as usize]) as i64;
            sse += (d * d) as u128;
            count += 1;
        }
    }
    if count == 0 {
        0.0
    } else {
        (sse as f64 / count as f64).sqrt()
    }
}

/// Aligned error RMS restricted to the `lead` samples immediately before each
/// attack: the window where a loosened threshold shows up as pre-echo.
fn pre_onset_rms(
    src: &[Vec<i32>],
    dec: &[Vec<i32>],
    lag: i64,
    attacks: &[usize],
    lead: usize,
) -> f64 {
    let mut sse = 0u128;
    let mut count = 0usize;
    for &a in attacks {
        let lo = a.saturating_sub(lead);
        for (sc, dc) in src.iter().zip(dec.iter()) {
            for i in lo..a {
                let j = i as i64 + lag;
                if j < 0 || j as usize >= dc.len() || i >= sc.len() {
                    continue;
                }
                let d = (sc[i] - dc[j as usize]) as i64;
                sse += (d * d) as u128;
                count += 1;
            }
        }
    }
    if count == 0 {
        0.0
    } else {
        (sse as f64 / count as f64).sqrt()
    }
}

/// RMS of the sample-wise difference between two decodes over their common
/// length: an alignment-free measure of how far an arm moved the decoded
/// signal, valid because every arm decodes through the same pipeline.
fn rms_difference(a: &[Vec<i32>], b: &[Vec<i32>]) -> f64 {
    let mut sse = 0u128;
    let mut count = 0usize;
    for (ac, bc) in a.iter().zip(b.iter()) {
        for (&x, &y) in ac.iter().zip(bc.iter()) {
            let d = (x - y) as i64;
            sse += (d * d) as u128;
            count += 1;
        }
    }
    if count == 0 {
        0.0
    } else {
        (sse as f64 / count as f64).sqrt()
    }
}

/// Threshold shift in dB that `tonality = strength 1.0` applies for `tau`
/// (the `TonalityParams::gain` law, restated so the report can print dB).
fn delta_db(tau: f64) -> f64 {
    let k = tau * 14.5 + (1.0 - tau) * 5.5;
    (8.0 - k).clamp(-3.0, 3.0)
}

fn pct(part: u64, whole: u64) -> f64 {
    if whole == 0 {
        0.0
    } else {
        100.0 * part as f64 / whole as f64
    }
}

fn mean(sum: f64, count: u64) -> f64 {
    if count == 0 {
        0.0
    } else {
        sum / count as f64
    }
}

/// Histogram as `bucket:percent` pairs, skipping empty buckets.
fn hist_text(hist: &[u64], total: u64) -> String {
    let mut out = String::new();
    for (i, &c) in hist.iter().enumerate() {
        if c > 0 {
            out.push_str(&format!("{:.1}:{:.0} ", i as f64 / 10.0, pct(c, total)));
        }
    }
    out.trim_end().to_string()
}

/// Narrow-band evidence for one group (one window layout).
fn narrow_text(g: &Group) -> String {
    let bw = g.band_windows;
    let n2 = g.width_hist[2];
    let n3 = g.width_hist[3];
    let n4 = g.width_hist[4];
    let narrow = g.class_band_windows[0] + g.class_band_windows[1] + g.class_band_windows[2];
    let mut min_width = 0usize;
    for (w, &c) in g.width_hist.iter().enumerate().skip(1) {
        if c > 0 {
            min_width = w;
            break;
        }
    }
    format!(
        "bw={bw} min_w={min_width} n2={n2} n3={n3} n4={n4} n2_pct={:.3} n3_pct={:.3} n4_pct={:.2} narrow_pct={:.2}",
        pct(n2, bw),
        pct(n3, bw),
        pct(n4, bw),
        pct(narrow, bw),
    )
}

/// Computed-tonality evidence per band class, with the dB shift the shipped
/// `tonality = 1.0` law derives from it.
fn tau_text(g: &Group) -> String {
    let mut out = String::new();
    for c in 0..g.class_band_windows.len() {
        let cnt = g.class_band_windows[c];
        if cnt == 0 {
            continue;
        }
        out.push_str(&format!(
            " c{c}[n={cnt} mean_tau={:.3} mean_shift_db={:+.2} max_tau={:.3} ge090_pct={:.1} eff_mean={:.3} raw_hist={}]",
            mean(g.class_raw_tau_sum[c], cnt),
            delta_db(mean(g.class_raw_tau_sum[c], cnt)),
            g.class_raw_tau_max[c],
            pct(g.class_raw_ge_090[c], cnt),
            mean(g.class_eff_tau_sum[c], cnt),
            hist_text(&g.class_hist_raw[c], cnt),
        ));
    }
    out.trim_start().to_string()
}

fn group_of<'a>(groups: &'a [Group], short: bool) -> Option<&'a Group> {
    groups.iter().find(|g| g.short == short)
}

/// The matrix. Report-only: prints rows, asserts nothing about bitrate.
#[test]
#[ignore = "report-only P3.1 narrow-band SFM matrix; run with `cargo test --locked -p ferrite-aac --lib narrow_band_sfm_characterization_matrix -- --ignored --nocapture`"]
fn narrow_band_sfm_characterization_matrix() {
    let have_decoder = std::env::var("AAC_DEC_BIN").is_ok();
    println!(
        "SFMHEAD\tarms={:?}\tmodes={:?}\trate={RATE}\tseconds={SECONDS}\trepo_slice={REPO_SLICE}\tdecoder={}",
        ARMS.map(|a| a.name),
        MODES,
        if have_decoder { "on" } else { "skip" }
    );

    let mut fixtures: Vec<Fixture> = [
        Signal::Castanets,
        Signal::ImpulseTrain,
        Signal::Percussive,
        Signal::Tonal,
        Signal::Speech,
    ]
    .iter()
    .map(|&s| synthetic_fixture(s, 0.7))
    .collect();
    for key in [
        "click-mono",
        "impulse-mono",
        "edge-mono",
        "onset-stereo",
        "music-stereo",
        "speech-clean-stereo",
        "speech-pauses-stereo",
        "music-eroica-stereo",
    ] {
        fixtures.push(repo_fixture(key));
    }

    let mut run = 0u32;
    for fx in &fixtures {
        assert_eq!(fx.rate, RATE, "{}: fixture rate", fx.name);
        let per = fx.per_channel();
        let src: Vec<Vec<i32>> = (0..fx.channels as usize)
            .map(|c| {
                (0..per)
                    .map(|i| fx.interleaved[i * fx.channels as usize + c] as i32)
                    .collect()
            })
            .collect();
        for &mode_num in &MODES {
            let mode = VbrMode::from_number(mode_num).expect("mode");
            // Reference arm for the lag and the bitrate baselines.
            let mut model_dec: Option<Vec<Vec<i32>>> = None;
            let mut lag = 0i64;
            let mut bytes_off = 0usize;
            let mut bytes_model = 0usize;
            for (ai, arm) in ARMS.iter().enumerate() {
                run += 1;
                let (stream, raw) = encode(fx.channels, mode, arm, &fx.interleaved);
                let tag = format!("{}-v{mode_num}-{}", fx.name, arm.name);
                let walk = adts_walk(&raw, fx.channels);
                let decoded = decode(&raw, fx.channels, &tag, run);
                if ai == 0 {
                    bytes_off = raw.len();
                }
                if ai == 1 {
                    bytes_model = raw.len();
                }
                if let Some(d) = decoded.as_ref() {
                    if ai == 0 {
                        lag = find_best_lag(&src, d, 4_096);
                    }
                    if ai == 1 {
                        model_dec = Some(d.clone());
                    }
                }
                let (ident, diff_rms) = match (decoded.as_ref(), model_dec.as_ref()) {
                    (Some(d), Some(m)) => (d == m, rms_difference(d, m)),
                    _ => (false, f64::NAN),
                };
                let (snr, pre) = match (decoded.as_ref(), model_dec.as_ref()) {
                    (Some(d), Some(_)) => {
                        let rms = aligned_rms(&src, d, lag);
                        let sig: f64 = {
                            let mut sse = 0.0;
                            let mut c = 0usize;
                            for sc in &src {
                                for &s in sc {
                                    sse += f64::from(s) * f64::from(s);
                                    c += 1;
                                }
                            }
                            if c == 0 {
                                0.0
                            } else {
                                (sse / c as f64).sqrt()
                            }
                        };
                        let snr = if rms > 0.0 {
                            20.0 * (sig / rms).log10()
                        } else {
                            199.0
                        };
                        let pre = if !fx.transient || fx.attacks.is_empty() {
                            f64::NAN
                        } else {
                            pre_onset_rms(&src, d, lag, &fx.attacks, 512)
                        };
                        (snr, pre)
                    }
                    _ => (f64::NAN, f64::NAN),
                };
                let short = group_of(&stream.groups, true);
                let long = group_of(&stream.groups, false);
                let delta_off = if bytes_off > 0 {
                    100.0 * (raw.len() as f64 - bytes_off as f64) / bytes_off as f64
                } else {
                    0.0
                };
                let delta_model = if bytes_model > 0 {
                    100.0 * (raw.len() as f64 - bytes_model as f64) / bytes_model as f64
                } else {
                    0.0
                };
                println!(
                    "SFM\tfx={}\tch={}\tvbr={}\tarm={}\tpolicy={}\tbytes={}\tframes={}\tdelta_off_pct={:+.2}\tdelta_model_pct={:+.2}\tshort_win={}\tshort_frames={:.1}\tshort_win_pct={:.1}\tcrash={}\twalk={}\tdec={}\tdec_ident_model={}\tdec_diff_rms={:.2}\tsnr_db={:.2}\tpre_onset_rms={:.1}",
                    fx.name,
                    fx.channels,
                    mode_num,
                    arm.name,
                    arm.policy.label(),
                    raw.len(),
                    stream.frames,
                    delta_off,
                    delta_model,
                    stream.short_windows,
                    stream.short_windows as f64 / 8.0,
                    pct(
                        stream.short_windows,
                        stream.short_windows + long.map(|g| g.windows).unwrap_or(0)
                    ),
                    stream.crashes,
                    match &walk {
                        Ok(n) => format!("ok{n}"),
                        Err(e) => format!("BAD:{e}"),
                    },
                    if have_decoder { "ok" } else { "skip" },
                    ident,
                    diff_rms,
                    snr,
                    pre,
                );
                if let Some(g) = short {
                    println!(
                        "SFMSHORT\tfx={}\tvbr={}\tarm={}\t{}",
                        fx.name,
                        mode_num,
                        arm.name,
                        narrow_text(g)
                    );
                    println!(
                        "SFMTAU\tfx={}\tvbr={}\tarm={}\tshort\t{}",
                        fx.name,
                        mode_num,
                        arm.name,
                        tau_text(g)
                    );
                }
                if let Some(g) = long {
                    println!(
                        "SFMLONG\tfx={}\tvbr={}\tarm={}\t{}",
                        fx.name,
                        mode_num,
                        arm.name,
                        narrow_text(g)
                    );
                    println!(
                        "SFMTAULONG\tfx={}\tvbr={}\tarm={}\tlong\t{}",
                        fx.name,
                        mode_num,
                        arm.name,
                        tau_text(g)
                    );
                }
            }
        }
    }
    println!("SFMEND");
}

/// Gate: "skip this band to neutral" cannot be spelled `tau = 0`. The shipped
/// law maps `tau = 0` to the noise end of the masking-index range, i.e. a
/// `+2.5 dB` threshold relaxation, while the true unity-gain point is
/// `tau = 2.5/9`. Pinned so the distinction cannot silently regress in a future
/// candidate rule.
#[test]
fn neutral_tonality_is_not_the_zero_end_of_the_scale() {
    let p = TonalityParams {
        strength: 1.0,
        ..TonalityParams::default()
    };
    assert_eq!(
        p.gain(sfm_probe::NEUTRAL_TAU).to_bits(),
        1.0f64.to_bits(),
        "neutral tau must be exactly unity gain"
    );
    let zero = p.gain(0.0);
    assert!(
        (zero - 10f64.powf(2.5 / 10.0)).abs() < 1e-12,
        "tau = 0 must be the +2.5 dB noise end, got {zero}"
    );
    assert!(zero > 1.7, "tau = 0 loosens by 2.5 dB, got {zero}");
}

/// Structural gate: no shipped scalefactor-band layout presents a band narrower
/// than four lines, so a `band_width <= 2` (or `<= 3`) rule cannot fire.
#[test]
fn shipped_layouts_have_no_band_narrower_than_four_lines() {
    let rates = [
        8_000u32, 11_025, 12_000, 16_000, 22_050, 24_000, 32_000, 44_100, 48_000, 64_000, 88_200,
        96_000,
    ];
    let bitrates = [8_000u32, 20_000, 32_000, 48_000, 96_000, 112_000, 320_000];
    let mut min_short = u16::MAX;
    let mut min_long = u16::MAX;
    for &rate in &rates {
        for &bitrate in &bitrates {
            for &bandwidth in &[6_000u32, 12_000, 16_000, 19_293, rate / 2] {
                for kind in [BlockKind::Long, BlockKind::Short] {
                    let Ok(cfg) = SfbConfig::new(rate, kind, bitrate, bandwidth, true, true) else {
                        continue;
                    };
                    let offs = cfg.offsets();
                    let active = cfg.sfb_active();
                    for b in 0..active {
                        let w = offs[b + 1] - offs[b];
                        assert!(
                            w >= 4,
                            "{rate} Hz {kind:?} br={bitrate} bw={bandwidth} band {b}: width {w} < 4"
                        );
                        match kind {
                            BlockKind::Long => min_long = min_long.min(w),
                            BlockKind::Short => min_short = min_short.min(w),
                        }
                    }
                }
            }
        }
    }
    println!("SFMFLOOR min_short_width={min_short} min_long_width={min_long}");
    assert_eq!(min_short, 4, "short layout band-width floor moved");
}

/// Structural gate: the narrow-band candidate rules are exact no-ops on the
/// shipped layouts, so their streams must be byte-identical to the shipped arm.
#[test]
fn narrow_skip_rules_leave_the_stream_bit_identical() {
    let fx = synthetic_fixture(Signal::Castanets, 0.7);
    let mode = VbrMode::Vbr4;
    let shipped = ARMS[1];
    let (base, base_bytes) = encode(fx.channels, mode, &shipped, &fx.interleaved);
    for k in [2usize, 3] {
        for policy in [PolicyEq::NeutralLe(k), PolicyEq::ZeroLe(k)] {
            let arm = Arm {
                name: "candidate",
                strength: 1.0,
                ath: false,
                policy,
            };
            let (cand, cand_bytes) = encode(fx.channels, mode, &arm, &fx.interleaved);
            assert_eq!(
                cand_bytes,
                base_bytes,
                "{} must be bit-identical to the shipped arm",
                policy.label()
            );
            for g in &cand.groups {
                let hit: u64 = g.width_hist.iter().take(k + 1).sum();
                assert_eq!(
                    hit,
                    0,
                    "{} fired {} times on the {:?} layout",
                    policy.label(),
                    hit,
                    if g.short { "short" } else { "long" }
                );
            }
        }
    }
    assert!(
        base.short_windows > 0,
        "the gate fixture must exercise short windows"
    );
}

/// Gate: the harness drives the shipped encode path. `EncoderConfig` + the
/// internal feeder/stream pair must produce exactly what the public `Encoder`
/// API produces for the same input and arm.
#[test]
fn harness_drives_the_public_encoder_at_48k() {
    let fx = synthetic_fixture(Signal::Percussive, 0.7);
    let mode = VbrMode::Vbr6;
    let arm = ARMS[2];
    let (_, via_internal) = encode(fx.channels, mode, &arm, &fx.interleaved);

    let cfg =
        EncoderConfig::new_with_mode(RATE, fx.channels, FRAME_LENGTH, TransportType::Adts, mode)
            .expect("config")
            .with_tonality_strength(arm.strength)
            .with_ath(arm.ath)
            .with_ath_level_reference(96.0)
            .with_ath_max_db_re_fs(-40.0);
    let mut enc = Encoder::new(cfg).expect("encoder");
    let mut bytes = Vec::new();
    for frame in enc.push(&fx.interleaved).expect("push") {
        bytes.extend_from_slice(&frame.bytes);
    }
    for frame in enc.flush().expect("flush") {
        bytes.extend_from_slice(&frame.bytes);
    }
    assert_eq!(
        via_internal, bytes,
        "the characterization harness must drive the shipped encode path"
    );
}
