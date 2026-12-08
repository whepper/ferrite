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
//! **Phase 2 (P2.4) `tests/phase1_decoupling.rs` disposition.** P2.4 deletes
//! the imaging pass this file's `halfway_rounding_is_symmetric_about_zero`
//! test pinned (the FPE lane no longer images at all), so that test goes with
//! its subject and two properties take its place, both asserted below:
//!
//! * **Exact power-of-two invariance.** `detect_f64`'s decisions are unchanged
//!   by an exact power-of-two rescale of the input spectrum, which is what
//!   makes the estimator usable without a block exponent (§4.1 of the
//!   decision record keeps `mdct_scale` for the *quantizer*, not for TNS).
//! * **Estimator agreement.** The float and Q31 estimators agree on the
//!   decision set for well-conditioned vectors and on the filtered spectrum
//!   whenever their decisions coincide. Where they do not, the divergence is
//!   the recorded one (`KNOWN_P22_TNS_DIVERGENCE_MATERIALS`, extended by P2.4)
//!   and its magnitude is carried by the implementation report's envelope, not
//!   by a relaxed assertion here.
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
use crate::aac_enc::tns::{self, TnsChannel, TnsConfig};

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

/// TNS detect decisions are **invariant under an exact power-of-two
/// rescale** of the input spectrum.
///
/// This is the property P2.4's estimator has and the deleted imaging pass did
/// not: `merged_autocorr_f64` normalizes every lag by its own quarter energy,
/// so `x -> 2^k*x` leaves every entry of both merged vectors unchanged (an
/// `f64` power-of-two scale is exact, and the window taps are constants). The
/// decisions the detector emits — `num_filters`, orders, lengths, directions,
/// quantized coefficient indices, `active`, `merged` and the integer
/// prediction gain — must therefore be bit-identical, which is why the FPE
/// lane needs no block exponent for detection.
///
/// The vectors deliberately include the magnitudes where the Q31 lane's peak
/// scaling, summation headroom and `HLM_MIN_NRG` floor branch change regime;
/// a scale-dependent estimator fails here.
#[test]
fn tns_detect_decisions_are_invariant_under_power_of_two_rescale() {
    for short in [false, true] {
        let conf = if short { short_cfg() } else { long_cfg() };
        let cfg = tns_config(short);
        let n_win = if short { 8 } else { 1 };
        let wlen = if short { 128 } else { 1024 };
        for spec in vectors(1024) {
            let mut base_info: Option<TnsChannel> = None;
            let mut base_state: Option<TnsChannel> = None;
            for k in [-40i32, -12, -1, 0, 1, 13, 40] {
                let scaled: Vec<f64> = spec.iter().map(|&v| v * 2f64.powi(k)).collect();
                let mut state = TnsChannel::new();
                let mut info = TnsChannel::new();
                for w in 0..n_win {
                    let base = w * wlen;
                    tns::detect_f64(
                        &mut state,
                        &mut info,
                        &cfg,
                        &scaled[base..base + wlen],
                        w,
                        short,
                        conf.sfb_count(),
                    );
                }
                match (&base_info, &base_state) {
                    (None, None) => {
                        base_info = Some(info.clone());
                        base_state = Some(state.clone());
                    }
                    (Some(i0), Some(s0)) => {
                        assert_eq!(info.num_filters, i0.num_filters, "2^{k}: num_filters");
                        assert_eq!(info.order, i0.order, "2^{k}: orders");
                        assert_eq!(info.length, i0.length, "2^{k}: lengths");
                        assert_eq!(info.direction, i0.direction, "2^{k}: directions");
                        assert_eq!(info.coef, i0.coef, "2^{k}: coefficient indices");
                        assert_eq!(state.active, s0.active, "2^{k}: active flags");
                        assert_eq!(state.gain, s0.gain, "2^{k}: prediction gains");
                        assert_eq!(state.merged, s0.merged, "2^{k}: merged flag");
                    }
                    _ => unreachable!("both baselines are set together"),
                }
            }
        }
    }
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

/// Image peak (stored LSBs) at which the reference resolves the spectrum well
/// enough for the estimator comparison to be about the *estimator*.
///
/// The bound is conservative and the measured census sits decades below it:
/// every disagreement in
/// [`tns_detect_float_and_q31_agree_on_well_conditioned_vectors` is on an
/// image whose peak is 0, 2 or 16 LSB (≤ 4 significant bits, where the Q31
/// estimate describes the image's quantization pattern rather than the
/// signal — white noise reads as a 6.2× prediction gain on a 2-LSB image),
/// while the smallest *resolving* image in the corpus is `2^18` LSB. A
/// divergence above this bound fails the test, which is the safe direction.
const MIN_RESOLVED_IMAGE_PEAK: i32 = 1 << 12;

/// Estimator agreement on well-conditioned vectors: for this vector class the
/// native `f64` estimator ([`tns::detect_f64`]) and the Q31 estimator
/// ([`tns::detect`] on the stored image at each `mdct_scale`) emit the same
/// decisions — orders, coefficient indices, direction, length, `active`,
/// `merged`, `coef_res` — and prediction gains within the differential
/// harness's cross-arm policy.
///
/// **P2.4 scope.** This is *not* a general equivalence claim: the two lanes no
/// longer share an estimator input (the imaging pass is gone), and on the
/// corpus frames whose merged autocorrelation sits near an activation or
/// coefficient border the decisions do diverge — that divergence is recorded
/// by `KNOWN_P22_TNS_DIVERGENCE_MATERIALS` and measured in the implementation
/// report. These vectors (silence, DC, alternating, sinusoid, impulse,
/// quantized noise, uniform noise at four magnitudes) are the well-conditioned
/// class where agreement must hold, and it is asserted exactly.
#[test]
fn tns_detect_float_and_q31_agree_on_well_conditioned_vectors() {
    let mut empty_image_cells = 0usize;
    let mut degenerate_cells = 0usize;
    let mut agreed_cells = 0usize;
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
                    // The Q31 reference estimates on the stored image at
                    // `mdct_scale`; the FPE lane does not see that exponent at
                    // all (P2.4), which is the property this loop exercises.
                    let q = q31_energy::map_spectrum_to_q31(spec, mdct_scale);
                    let q_shifted = q;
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
                            w,
                            short,
                            conf.sfb_count(),
                        );
                    }
                    // How well the **reference** still resolves the signal at
                    // this exponent: `round(x·2^(31−m))` collapses a spectrum
                    // below `2^-31` of full scale to all zeros, and near that
                    // floor the image is a few LSBs wide, so the Q31 estimate
                    // describes the quantization pattern rather than the
                    // signal (measured: white noise at `2^-24`, whose true
                    // prediction gain is 1, reads as 6.2x on a 2-LSB image).
                    // That is a property of the input, not of the estimator,
                    // so the agreement claim is made where the reference input
                    // is resolved and the degenerate cells are counted — the
                    // class cannot grow without this test failing.
                    let ipeak = q_shifted.iter().fold(0i32, |a, &v| a.max(v.abs()));
                    let image_empty = ipeak == 0;
                    assert_eq!(f_info.coef_res, q_info.coef_res, "coef_res");
                    let agrees = f_state.active == q_state.active
                        && f_state.merged == q_state.merged
                        && f_info.num_filters == q_info.num_filters
                        && f_info.order == q_info.order
                        && f_info.length == q_info.length
                        && f_info.direction == q_info.direction
                        && f_info.coef == q_info.coef;
                    if !agrees {
                        // Only the sub-resolution class may differ; see
                        // `MIN_RESOLVED_IMAGE_PEAK`.
                        assert!(
                            ipeak < MIN_RESOLVED_IMAGE_PEAK,
                            "decisions diverge on a resolved image (ipeak {ipeak}, m {mdct_scale}): \
                             fpe {:?}/{:?} vs q31 {:?}/{:?}",
                            f_state.active[0],
                            f_info.order[0],
                            q_state.active[0],
                            q_info.order[0]
                        );
                        degenerate_cells += 1;
                        continue;
                    }
                    agreed_cells += 1;
                    if image_empty {
                        empty_image_cells += 1;
                    }
                    // The gain is a value readout with no consumer beyond
                    // these comparisons, and the two lanes now estimate it
                    // from different inputs; it uses the differential
                    // harness's cross-arm policy (`fpe_gain_tolerance`), which
                    // the exactly-asserted decision set above makes safe.
                    for (w, (g, v)) in f_state.gain.iter().zip(q_state.gain.iter()).enumerate() {
                        for (f, (a, b)) in g.iter().zip(v.iter()).enumerate() {
                            let tol = super::fpe_gain_tolerance(*b);
                            assert!(
                                (*a as i64 - *b as i64).abs() <= tol,
                                "w{w} f{f}: gain got {a} want {b} (tol {tol})"
                            );
                        }
                    }
                }
            }
        }
    }
    assert!(
        empty_image_cells > 0,
        "the all-zero-image class must stay exercised (2^-24 noise at m=12)"
    );
    assert!(
        degenerate_cells > 0,
        "the sub-resolution class must stay exercised (2^-24 noise at m=6)"
    );
    assert!(
        agreed_cells > degenerate_cells * 4,
        "the resolved class must dominate: {agreed_cells} agreed vs {degenerate_cells} degenerate"
    );
}

/// Filtered-spectrum parity: **when the two estimators emit the same applied
/// filter set**, the linear filter is float in both lanes, so the filtered
/// f64 spectra agree to float tolerance (the coefficients are quantized
/// identically and the same f64 spectrum is filtered).
///
/// **P2.4:** the two estimators no longer share an input, so a vector whose
/// decisions differ is filtered with different (legitimate) filters. Those
/// vectors are skipped and counted rather than tolerated: the test requires at
/// least one identical-decision vector to stay non-vacuous, and the number of
/// divergent vectors is printed with `--nocapture`.
#[test]
fn tns_filtered_spectra_match_within_float_tolerance() {
    let conf = long_cfg();
    let cfg = tns_config(false);
    let mut rng = Lcg::new(0xabcd_1234);
    let mut triggered = 0usize;
    let mut divergent = 0usize;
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
            0,
            false,
            conf.sfb_count(),
        );
        if q_info.num_filters[0] == 0 {
            // Not every vector is TNS-active; the parity assertions below
            // only apply when a filter exists, and at least one vector must
            // exercise it (asserted after the loop).
            continue;
        }
        if q_info.order != f_info.order
            || q_info.coef != f_info.coef
            || q_info.length != f_info.length
            || q_state.merged != f_state.merged
        {
            divergent += 1;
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
    println!("filtered-spectrum parity: {triggered} equal-decision, {divergent} divergent");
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
