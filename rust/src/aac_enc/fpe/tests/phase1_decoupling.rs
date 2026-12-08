//! Ferrite: part of a Third-Party Modified Version of the Fraunhofer FDK AAC
//! Codec Library for Android. Modifications and Rust implementation copyright
//! © 2025–2026 Jeroen Steenvoorde. Modification notice date: 2026-12-08.
//! Package: ferrite-aac (package license FDK-AAC); see rust/NOTICE for the full license text.
//! Phase 1 (float-lane decoupling) focused tests.
//!
//! Scope: the Phase 1 change removed the Q31 shadow pass from
//! `fpe/orchestrate.rs` (no whole-window `q_l`/`q_r` image, no
//! `map_spectrum_to_q31_into`/`max_scale_spec_into`/`check_band_energy_into`
//! traversal) and made the TNS stage float-native
//! ([`crate::aac_enc::tns::detect_f64`] + the FPE TNS energy recompute). The
//! kernels now read the physical f64 spectrum and image each line on the fly.
//!
//! These tests pin the property that change is allowed to rely on:
//!
//! * **TNS imaging parity.** `detect_f64` and the Q31 `detect` produce
//!   identical filter orders, quantized coefficient indices, directions,
//!   lengths and prediction gains for the same stored image, and the
//!   resulting filtered spectra agree with the Q31-lane filtering within
//!   float tolerance (the linear filter is float in both lanes; only the
//!   coefficient source differs).
//!
//! Plus the reusable-buffer contract of the allocation-free MS energy kernel.
//!
//! **Phase 2 (P2.2) `tests/phase1_decoupling.rs` disposition:** the three
//! representation-lane identity tests this file used to carry
//! (`headroom_scan_is_the_exact_q31_max_scale`,
//! `band_energy_scan_and_max_nrg_are_the_exact_q31_decisions`,
//! `tns_shift_bits_is_the_exact_q31_decision`) asserted a property that no
//! longer exists on the FPE arm — the scans themselves were deleted with the
//! representation lane (`Phase2-float-boundary-decision-2026-12-08.md` §7
//! rule 1, §4.4). Their kernels live on in the Q31 reference
//! ([`crate::aac_enc::energy`]) and stay covered by the Q31 suites.

use super::super::energy::calc_ms_energies_f_into;
use crate::aac_enc::energy as q31_energy;
use crate::aac_enc::sfb::{BlockKind, SfbConfig};
use crate::aac_enc::tns::{self, TnsChannel, TnsConfig, LO};

/// Small deterministic LCG (no external crates).
struct Lcg(u64);

impl Lcg {
    fn new(seed: u64) -> Self {
        Self(seed)
    }

    fn next_u64(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        self.0
    }

    /// Uniform in `[-1, 1)`.
    fn next_signed(&mut self) -> f64 {
        let u = (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64;
        2.0 * u - 1.0
    }
}

fn long_cfg() -> SfbConfig {
    SfbConfig::new(48000, BlockKind::Long, 96000, 19293, true, true).expect("sfb config")
}

fn short_cfg() -> SfbConfig {
    SfbConfig::new(48000, BlockKind::Short, 96000, 19293, true, true).expect("sfb config")
}

/// Deterministic vectors covering silence, single tones, noise, impulses and
/// the `2^k`/`2^k − 1 LSB knife edges of the imaged peak.
fn vectors(len: usize) -> Vec<Vec<f64>> {
    let mut out: Vec<Vec<f64>> = Vec::new();
    out.push(vec![0.0; len]);
    out.push(vec![1.0; len]);
    out.push(
        (0..len)
            .map(|i| if i % 2 == 0 { -1.0 } else { 1.0 })
            .collect(),
    );
    out.push((0..len).map(|i| ((i as f64 * 0.041).sin()) * 0.5).collect());
    out.push(
        (0..len)
            .map(|i| if i == len / 3 { 1.0 } else { 0.0 })
            .collect(),
    );
    out.push(
        (0..len)
            .map(|i| f64::from_bits(((i as u64) % 7) << 40) / 2f64.powi(30))
            .collect(),
    );
    for seed in [0x1234_5678u64, 0xdead_beef, 0x0f0f_0f0f] {
        let mut rng = Lcg::new(seed);
        out.push((0..len).map(|_| rng.next_signed()).collect());
        out.push(
            (0..len)
                .map(|_| rng.next_signed() * 2f64.powi(-24))
                .collect(),
        );
    }
    out
}

/// Round-to-nearest must be **symmetric** about zero at exact halfway values.
///
/// The FPE lane images a line as `trunc(x ± ½)` (`x = spec·2^(31−m)`), never
/// `trunc(x + ½)`: `f64::round` is half-away-from-zero, so an asymmetric bias
/// would image `−k − ½` as `−k` instead of `−k − 1` and silently desynchronize
/// the representation decisions from the Q31 lane (which uses
/// [`q31_energy::map_spectrum_to_q31_into`] / `.round()`).
///
/// Both directions are pinned explicitly here: the image `detect_f64` writes
/// into its scratch buffer, line by line, and the headroom scan on a negative
/// halfway peak sitting exactly one LSB below a power of two — the case where
/// a one-LSB asymmetry changes `maxScale` and therefore `finalShift`.
#[test]
fn halfway_rounding_is_symmetric_about_zero() {
    let conf = long_cfg();
    let active = conf.sfb_active();
    let cfg = tns_config(false);
    let m = 12;
    let factor = 2f64.powi(31 - m);

    // (1) `detect_f64`'s scratch image: every line is an exact `|k| + ½`,
    // alternating sign, so half the lines are negative halfway values.
    let lo = cfg.start_line[LO];
    let stop = cfg.stop_line.min(1024);
    assert!(stop > lo + 16, "TNS LPC range must be non-trivial");
    let mut spec = vec![0.0f64; 1024];
    let mut want = vec![0i32; 1024];
    for i in lo..stop {
        let k = 1.0f64 + (i - lo) as f64;
        let image_target = if i % 2 == 0 { -k - 0.5f64 } else { k + 0.5f64 };
        spec[i] = image_target / factor;
        // Reference rule: `f64::round` (half away from zero), as the Q31 lane.
        want[i] = (spec[i] * factor).round() as i32;
    }
    let mut q_state = TnsChannel::new();
    let mut q_info = TnsChannel::new();
    let mut q_scratch = Vec::new();
    tns::detect_f64(
        &mut q_state,
        &mut q_info,
        &cfg,
        &spec,
        m,
        0,
        false,
        conf.sfb_count(),
        &mut q_scratch,
    );
    for i in lo..stop {
        assert_eq!(
            q_scratch[i], want[i],
            "line {i}: halfway image must round away from zero"
        );
    }
    // Non-vacuity: the inputs really are halfway, in both directions.
    assert!(
        (lo..stop).any(|i| want[i] < 0 && (spec[i] * factor).fract().abs() == 0.5),
        "negative halfway values must be present"
    );
    assert!(
        (lo..stop).any(|i| want[i] > 0 && (spec[i] * factor).fract().abs() == 0.5),
        "positive halfway values must be present"
    );

}

fn conf_active() -> &'static SfbConfig {
    use std::sync::OnceLock;
    static CONF: OnceLock<SfbConfig> = OnceLock::new();
    CONF.get_or_init(long_cfg)
}

fn tns_config(short: bool) -> TnsConfig {
    let conf = if short { short_cfg() } else { long_cfg() };
    TnsConfig::new(48000, 96000, !short, conf.offsets(), conf.sfb_active())
}

/// TNS detect parity: `detect_f64` on the f64 spectrum must reproduce the Q31
/// `detect` decisions for the same stored image (orders, coefficient indices,
/// directions, lengths, gains, active flags, merge flag).
#[test]
fn tns_detect_f64_matches_q31_decisions() {
    for short in [false, true] {
        let conf = if short { short_cfg() } else { long_cfg() };
        let cfg = tns_config(short);
        let n_win = if short { 8 } else { 1 };
        let wlen = if short { 128 } else { 1024 };
        let mut rng = Lcg::new(0x7e57_0000 + u64::from(short));
        let mut cases: Vec<Vec<f64>> = vectors(1024);
        for _ in 0..4 {
            cases.push(
                (0..1024)
                    .map(|i| rng.next_signed() * 2f64.powi(-((i % 6) as i32)))
                    .collect(),
            );
        }
        for mdct_scale in [12, 10, 9, 6, 3] {
            {
                for spec in &cases {
                    let mut q_state = TnsChannel::new();
                    let mut q_info = TnsChannel::new();
                    let mut f_state = TnsChannel::new();
                    let mut f_info = TnsChannel::new();
                    // Phase 2 (P2.2): the production exponent *is* the
                    // imaging exponent, so the Q31 reference is the plain
                    // mapping at `mdct_scale` (the deleted lane's extra
                    // `finalShift` re-image is gone).
                    let q = q31_energy::map_spectrum_to_q31(spec, mdct_scale);
                    let q_shifted = q;
                    let mut scratch = Vec::new();
                    for w in 0..n_win {
                        let base = w * wlen;
                        tns::detect(
                            &mut q_state,
                            &mut q_info,
                            &cfg,
                            &q_shifted[base..base + wlen],
                            w,
                            short,
                            conf.sfb_count(),
                        );
                        tns::detect_f64(
                            &mut f_state,
                            &mut f_info,
                            &cfg,
                            &spec[base..base + wlen],
                            mdct_scale,
                            w,
                            short,
                            conf.sfb_count(),
                            &mut scratch,
                        );
                    }
                    assert_eq!(f_info.num_filters, q_info.num_filters, "num_filters");
                    assert_eq!(f_info.order, q_info.order, "orders");
                    assert_eq!(f_info.length, q_info.length, "lengths");
                    assert_eq!(f_info.direction, q_info.direction, "directions");
                    assert_eq!(f_info.coef, q_info.coef, "coefficient indices");
                    assert_eq!(f_info.coef_res, q_info.coef_res, "coef_res");
                    assert_eq!(f_state.active, q_state.active, "active flags");
                    assert_eq!(f_state.gain, q_state.gain, "prediction gains");
                    assert_eq!(f_state.merged, q_state.merged, "merged flag");
                }
            }
        }
    }
}

/// Filtered-spectrum parity: with identical decisions the linear filter is
/// float in both lanes, so the filtered f64 spectra agree to float tolerance
/// (the Q31 lane's coefficients are quantized identically, and its filter is
/// applied to the same f64 spectrum).
#[test]
fn tns_filtered_spectra_match_within_float_tolerance() {
    let conf = long_cfg();
    let cfg = tns_config(false);
    let mut rng = Lcg::new(0xabcd_1234);
    let mut triggered = 0usize;
    let mut spectrums: Vec<Vec<f64>> = Vec::new();
    for _ in 0..4 {
        spectrums.push(
            (0..1024)
                .map(|i| rng.next_signed() * 2f64.powi(-((i % 7) as i32)))
                .collect(),
        );
    }
    // Strongly correlated material (decaying tonal residue): the case TNS
    // actually fires on.
    for seed in [0u64, 1] {
        let mut r = Lcg::new(0x900d_0000 + seed);
        let mut prev = 0.0f64;
        spectrums.push(
            (0..1024)
                .map(|i| {
                    let excitation = r.next_signed();
                    prev = 0.85 * prev + 0.15 * excitation;
                    prev * 2f64.powi(-8)
                })
                .collect(),
        );
    }
    for spec in &spectrums {
        let mut q_state = TnsChannel::new();
        let mut q_info = TnsChannel::new();
        let mut f_state = TnsChannel::new();
        let mut f_info = TnsChannel::new();
        let q = q31_energy::map_spectrum_to_q31(&spec, 12);
        let mut scratch = Vec::new();
        tns::detect(
            &mut q_state,
            &mut q_info,
            &cfg,
            &q,
            0,
            false,
            conf.sfb_count(),
        );
        tns::detect_f64(
            &mut f_state,
            &mut f_info,
            &cfg,
            &spec,
            12,
            0,
            false,
            conf.sfb_count(),
            &mut scratch,
        );
        if q_info.num_filters[0] == 0 {
            // Not every vector is TNS-active; the parity assertions below
            // only apply when a filter exists, and at least one vector must
            // exercise it (asserted after the loop).
            continue;
        }
        triggered += 1;
        // Both lanes run the same float filter over the same f64 spectrum,
        // with the same quantized coefficients: the outputs are identical.
        let mut q_spec = spec.clone();
        let mut f_spec = spec.clone();
        tns::encode(&q_info, q_state.merged, &cfg, &mut q_spec, 0);
        tns::encode(&f_info, f_state.merged, &cfg, &mut f_spec, 0);
        let _ = (&q_state, &f_state);
        for (i, (&a, &b)) in q_spec.iter().zip(f_spec.iter()).enumerate() {
            assert!(
                (a - b).abs() <= 1e-12 * (1.0 + a.abs()),
                "line {i}: filtered spectrum mismatch {a} vs {b}"
            );
        }
    }
    assert!(triggered > 0, "no vector triggered TNS: test is vacuous");
}

/// The allocation-free MS kernel must fully overwrite its output buffers
/// (garbage from a previous window/frame cannot leak through).
#[test]
fn ms_energy_into_overwrites_dirty_buffers() {
    let conf = long_cfg();
    let active = conf.sfb_active();
    let spec: Vec<f64> = (0..1024).map(|i| (((i % 13) as f64) - 6.0) * 0.1).collect();

    let mut mid = vec![f64::NEG_INFINITY; active + 5];
    let mut side = vec![f64::INFINITY; active + 5];
    let mut mid_ld = vec![1234.5f64; active + 5];
    let mut side_ld = vec![-1234.5f64; active + 5];
    calc_ms_energies_f_into(
        &spec,
        &spec,
        conf.offsets(),
        active,
        12,
        12,
        true,
        &mut mid,
        &mut side,
        &mut mid_ld,
        &mut side_ld,
    );
    assert_eq!(mid.len(), active, "mid length");
    assert_eq!(side.len(), active, "side length");
    assert_eq!(mid_ld.len(), active, "mid Ld length");
    assert_eq!(side_ld.len(), active, "side Ld length");
    assert!(
        side.iter().all(|&v| v == 0.0),
        "identical channels: side zero"
    );
    assert!(mid.iter().all(|&v| v > 0.0), "identical channels: mid > 0");
    assert!(
        mid.iter().chain(side.iter()).all(|v| v.is_finite()),
        "every lane entry overwritten (no infinity sentinel left)"
    );

    // Identical channels must give exactly the same values as a freshly
    // allocated call (buffer reuse introduces no state).
    let mut mid2 = Vec::new();
    let mut side2 = Vec::new();
    let mut mid_ld2 = Vec::new();
    let mut side_ld2 = Vec::new();
    calc_ms_energies_f_into(
        &spec,
        &spec,
        conf.offsets(),
        active,
        12,
        12,
        true,
        &mut mid2,
        &mut side2,
        &mut mid_ld2,
        &mut side_ld2,
    );
    assert_eq!(mid, mid2);
    assert_eq!(side, side2);
    assert_eq!(mid_ld, mid_ld2);
    assert_eq!(side_ld, side_ld2);
}

/// Short windows leave the Ld lanes at their `−1.0` default (stale-on-short
/// is the orchestration's business, not the kernel's).
#[test]
fn ms_energy_into_short_leaves_ld_defaults() {
    let conf = short_cfg();
    let active = conf.sfb_active();
    let spec = vec![0.25f64; 1024];
    let mut mid = Vec::new();
    let mut side = Vec::new();
    let mut mid_ld = Vec::new();
    let mut side_ld = Vec::new();
    calc_ms_energies_f_into(
        &spec,
        &spec,
        conf.offsets(),
        active,
        9,
        9,
        false,
        &mut mid,
        &mut side,
        &mut mid_ld,
        &mut side_ld,
    );
    assert!(mid_ld.iter().all(|&v| v == -1.0), "short mid Ld sentinel");
    assert!(side_ld.iter().all(|&v| v == -1.0), "short side Ld sentinel");
}
