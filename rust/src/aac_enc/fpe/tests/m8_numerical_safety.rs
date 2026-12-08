//! Ferrite: part of a Third-Party Modified Version of the Fraunhofer FDK AAC
//! Codec Library for Android. Modifications and Rust implementation copyright
//! © 2025–2026 Jeroen Steenvoorde. Modification notice date: 2026-12-03.
//! Package: ferrite-aac (package license FDK-AAC); see rust/NOTICE for the full license text.
//! M8 (G4) numerical-safety property tests (OD-21).
//!
//! Deterministic property test over random and edge-case spectra through the
//! FPE float kernels: energies and Ld must stay finite, stored energies
//! non-negative, the §7 boundary must not panic on the realistic stored
//! domain, and the threshold chain must stay non-negative. No production
//! code is exercised differently; this is a test-only safety net.

use super::super::energy::{
    calc_ms_energies_f_into, rescale_band_energy_into, tns_recompute_energy_into,
};
use super::super::output::fraction_to_stored;
use super::super::thresholds::{apply_pcm_floor_f, clip_cap_f, spreading_max_f, FpePreEchoState};
use crate::aac_enc::sfb::{BlockKind, SfbConfig};

const Q31_DENOM: f64 = 2_147_483_648.0;

/// Test-local wrapper around the allocation-free [`calc_ms_energies_f_into`]
/// kernel (fresh output buffers, former call shape).
#[allow(clippy::too_many_arguments)]
fn calc_ms_energies_f(
    spec_l: &[f64],
    spec_r: &[f64],
    offsets: &[u16],
    active: usize,
    mdct_scale_l: i32,
    mdct_scale_r: i32,
    max_sc_l: &[i32],
    max_sc_r: &[i32],
    calc_ld: bool,
) -> (Vec<i32>, Vec<i32>, Vec<f64>, Vec<f64>) {
    let mut mid_f = Vec::new();
    let mut side_f = Vec::new();
    let mut mid_ld = Vec::new();
    let mut side_ld = Vec::new();
    calc_ms_energies_f_into(
        spec_l,
        spec_r,
        offsets,
        active,
        mdct_scale_l,
        mdct_scale_r,
        max_sc_l,
        max_sc_r,
        calc_ld,
        &mut mid_f,
        &mut side_f,
        &mut mid_ld,
        &mut side_ld,
    );
    // The kernel emits the native fraction energies; the Q31-shaped
    // comparison image is the single §7 seam applied here.
    let stored = |lane: &[f64]| -> Vec<i32> {
        lane.iter().map(|&v| fraction_to_stored(v)).collect()
    };
    (stored(&mid_f), stored(&side_f), mid_ld, side_ld)
}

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
    /// Uniform in [0, 1).
    fn unit(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }
    /// Uniform in [-1, 1).
    fn bipolar(&mut self) -> f64 {
        self.unit() * 2.0 - 1.0
    }
}

fn cfg(kind: BlockKind) -> SfbConfig {
    SfbConfig::new(48000, kind, 96000, 19293, true, true).expect("sfb config")
}

fn random_spectrum(rng: &mut Lcg, len: usize) -> Vec<f64> {
    (0..len).map(|_| rng.bipolar()).collect()
}

fn edge_spectra(len: usize) -> Vec<Vec<f64>> {
    let mut out = Vec::new();
    out.push(vec![0.0; len]);
    out.push(vec![1.0; len]);
    out.push(vec![-1.0; len]);
    out.push(
        (0..len)
            .map(|i| if i % 2 == 0 { 1.0 } else { -1.0 })
            .collect(),
    );
    out.push(
        (0..len)
            .map(|i| {
                if i % 3 == 0 {
                    // True subnormal (the previous value was a normal f64).
                    f64::MIN_POSITIVE / 2.0
                } else {
                    0.0
                }
            })
            .collect(),
    );
    let mut one = vec![0.0; len];
    one[0] = 1.0;
    out.push(one);
    out
}

fn assert_energy_sane(e: &[f64], ld: &[f64], tag: &str) {
    for (b, &v) in e.iter().enumerate() {
        assert!(v.is_finite(), "{tag}: energy[{b}] non-finite {v}");
        assert!(v >= 0.0, "{tag}: energy[{b}] negative {v}");
        // Boundary conversion must not panic and must be non-negative.
        let st = fraction_to_stored(v);
        assert!(st >= 0, "{tag}: stored[{b}] negative {st}");
    }
    for (b, &v) in ld.iter().enumerate() {
        assert!(v.is_finite(), "{tag}: Ld[{b}] non-finite {v}");
    }
}

#[test]
fn m8_energy_kernels_are_finite_on_random_and_edge_spectra() {
    for kind in [BlockKind::Long, BlockKind::Short] {
        let conf = cfg(kind);
        let active = conf.sfb_active();
        let n_win = if matches!(kind, BlockKind::Short) {
            8
        } else {
            1
        };
        let wlen = if matches!(kind, BlockKind::Short) {
            128
        } else {
            1024
        };
        let mut rng = Lcg::new(0x5eed_1234);

        let mut cases = edge_spectra(wlen * n_win);
        for _ in 0..50 {
            cases.push(random_spectrum(&mut rng, wlen * n_win));
        }

        for (ci, spec) in cases.iter().enumerate() {
            for w in 0..n_win {
                let win = &spec[w * wlen..(w + 1) * wlen];
                let max_scale: Vec<i32> =
                    (0..active).map(|_| (rng.next_u64() % 31) as i32).collect();
                let m = 12;
                let f = 0;
                let mut ef = Vec::new();
                let mut ld = Vec::new();
                rescale_band_energy_into(
                    win,
                    conf.offsets(),
                    active,
                    m,
                    f,
                    &max_scale,
                    &mut ef,
                    &mut ld,
                );
                assert_energy_sane(&ef, &ld, &format!("{kind:?} rescale case {ci} w{w}"));

                let mut e_st = vec![0i32; active];
                let mut tld = vec![0.0f64; active];
                tns_recompute_energy_into(
                    win,
                    conf.offsets(),
                    active,
                    m,
                    &max_scale,
                    0,
                    matches!(kind, BlockKind::Short),
                    &mut e_st,
                    &mut tld,
                );
                for (b, &v) in e_st.iter().enumerate() {
                    assert!(v >= 0, "{kind:?} tns case {ci} w{w} b{b}: {v}");
                }
                if !matches!(kind, BlockKind::Short) {
                    for (b, &v) in tld.iter().enumerate() {
                        assert!(v.is_finite(), "{kind:?} tns Ld case {ci} w{w} b{b}: {v}");
                    }
                }
            }
        }

        // Non-vacuity (M8 M-1, OD-22): the all-ones spectrum must produce
        // positive energy and a resolved (non-sentinel) Ld, and the all-zero
        // spectrum must produce zeros. A kernel returning zeros/`−1` for
        // every input would fail this.
        let ones: Vec<f64> = vec![1.0; wlen * n_win];
        let ms: Vec<i32> = vec![12; active];
        let mut ef = Vec::new();
        let mut ld = Vec::new();
        rescale_band_energy_into(&ones, conf.offsets(), active, 12, 0, &ms, &mut ef, &mut ld);
        assert!(
            ef.iter().any(|&v| v > 0.0),
            "{kind:?}: non-vacuity — all-ones energy must be positive"
        );
        assert!(
            ld.iter().any(|&v| v > -1.0),
            "{kind:?}: non-vacuity — all-ones Ld must resolve above the sentinel"
        );
        let zeros: Vec<f64> = vec![0.0; wlen * n_win];
        let mut ef0 = Vec::new();
        let mut ld0 = Vec::new();
        rescale_band_energy_into(
            &zeros,
            conf.offsets(),
            active,
            12,
            0,
            &ms,
            &mut ef0,
            &mut ld0,
        );
        assert!(
            ef0.iter().all(|&v| v == 0.0),
            "{kind:?}: zeros must stay zero"
        );
    }
}

#[test]
fn m8_ms_kernel_is_finite_on_random_and_edge_pairs() {
    let conf = cfg(BlockKind::Long);
    let active = conf.sfb_active();
    let mut rng = Lcg::new(0xabcd_9876);
    let mut cases: Vec<(Vec<f64>, Vec<f64>)> = Vec::new();
    cases.push((vec![0.0; 1024], vec![0.0; 1024]));
    cases.push((vec![1.0; 1024], vec![-1.0; 1024]));
    cases.push((
        vec![f64::MIN_POSITIVE / 2.0; 1024],
        vec![f64::MIN_POSITIVE / 2.0; 1024],
    ));
    for _ in 0..50 {
        cases.push((
            random_spectrum(&mut rng, 1024),
            random_spectrum(&mut rng, 1024),
        ));
    }
    for (ci, (l, r)) in cases.iter().enumerate() {
        let max_scale: Vec<i32> = (0..active).map(|_| (rng.next_u64() % 31) as i32).collect();
        let (mid, side, mid_ld, side_ld) = calc_ms_energies_f(
            l,
            r,
            conf.offsets(),
            active,
            12,
            12,
            &max_scale,
            &max_scale,
            true,
        );
        for (b, (&m, &s)) in mid.iter().zip(side.iter()).enumerate() {
            assert!(m >= 0, "case {ci} b{b}: mid {m}");
            assert!(s >= 0, "case {ci} b{b}: side {s}");
            assert!(mid_ld[b].is_finite(), "case {ci} b{b}: mid Ld");
            assert!(side_ld[b].is_finite(), "case {ci} b{b}: side Ld");
        }
    }

    // Non-vacuity (M8 M-1, OD-22): identical channels must give mid > 0 and
    // side == 0; opposite polarity must give mid == 0 and side > 0.
    let ones = vec![1.0f64; 1024];
    let neg = vec![-1.0f64; 1024];
    let ms = vec![12i32; active];
    let (mid, side, _ml, _sl) =
        calc_ms_energies_f(&ones, &ones, conf.offsets(), active, 12, 12, &ms, &ms, true);
    assert!(mid.iter().any(|&v| v > 0), "non-vacuity: identical mid");
    assert!(side.iter().all(|&v| v == 0), "identical side must be zero");
    let (mid2, side2, _ml, _sl) =
        calc_ms_energies_f(&ones, &neg, conf.offsets(), active, 12, 12, &ms, &ms, true);
    assert!(mid2.iter().all(|&v| v == 0), "opposite mid must be zero");
    assert!(side2.iter().any(|&v| v > 0), "non-vacuity: opposite side");
}

#[test]
fn m8_threshold_chain_stays_nonnegative_and_finite() {
    let conf = cfg(BlockKind::Long);
    let active = conf.sfb_active();
    let mut rng = Lcg::new(0x1357_9bdf);
    let (mask_hi, mask_lo) = conf.mask_factors();
    let (spr_hi, spr_lo) = conf.mask_factors_spr();
    let pcm = conf.pcm_quant();

    for ci in 0..100 {
        let mut thr: Vec<i32> = (0..active)
            .map(|_| (rng.next_u64() % (i32::MAX as u64)) as i32)
            .collect();
        let cap = clip_cap_f(conf.clip_energy(), (rng.next_u64() % 21) as i32 - 3, false);
        assert!(cap.is_finite(), "case {ci}: cap non-finite");
        for t in thr.iter_mut() {
            let tf = *t as f64 / Q31_DENOM;
            *t = fraction_to_stored(tf.min(cap));
            assert!(*t >= 0, "case {ci}: clip negative");
        }
        let mut buf: Vec<f64> = thr.iter().map(|&t| t as f64 / Q31_DENOM).collect();
        spreading_max_f(active, mask_lo, mask_hi, &mut buf);
        for (b, &v) in buf.iter().enumerate() {
            assert!(v.is_finite(), "case {ci} b{b}: spread non-finite");
        }
        for (t, &v) in thr.iter_mut().zip(buf.iter()) {
            *t = fraction_to_stored(v);
            assert!(*t >= 0, "case {ci}: spread stored negative");
        }
        let mut es = (rng.next_u64() % 41) as i32 - 20;
        let mut thr_f: Vec<f64> = thr.iter().map(|&t| t as f64 / Q31_DENOM).collect();
        apply_pcm_floor_f(&mut thr_f, pcm, &[], &mut es);
        for (b, &t) in thr_f.iter().enumerate() {
            assert!(t >= 0.0, "case {ci} b{b}: floor lane negative {t}");
        }
        let thr: Vec<i32> = thr_f.iter().map(|&v| fraction_to_stored(v)).collect();

        // Pre-echo: both branches (scale up and down) and the disabled path.
        let mut state = FpePreEchoState::new(pcm);
        let mut pre: Vec<f64> = thr.iter().map(|&t| t as f64 / Q31_DENOM).collect();
        state.control(&mut pre, (rng.next_u64() % 21) as i32 - 3);
        for (b, &t) in pre.iter().enumerate() {
            assert!(t >= 0.0, "case {ci} b{b}: pre-echo lane negative {t}");
        }
        state.set_enabled(false);
        state.control(&mut pre, 12);
        state.set_enabled(true);
        state.control(&mut pre, 12);
        for (b, &t) in pre.iter().enumerate() {
            assert!(t >= 0.0, "case {ci} b{b}: re-enabled lane negative {t}");
        }

        // Spread-energy lane.
        let mut spr: Vec<f64> = thr.iter().map(|&t| t as f64 / Q31_DENOM).collect();
        spreading_max_f(active, spr_lo, spr_hi, &mut spr);
        for (b, &v) in spr.iter().enumerate() {
            assert!(v.is_finite(), "case {ci} b{b}: spr non-finite");
        }
    }

    // Non-vacuity (M8 M-1, OD-22): a tonal spike must spread into at least
    // one neighbour band, and the pre-echo control must change at least one
    // threshold. A no-op kernel would fail both.
    let mut spike = vec![0i32; active];
    spike[active / 2] = 1 << 30;
    let mut buf: Vec<f64> = spike.iter().map(|&t| t as f64 / Q31_DENOM).collect();
    spreading_max_f(active, mask_lo, mask_hi, &mut buf);
    assert!(
        buf.iter()
            .enumerate()
            .any(|(i, &v)| v > 0.0 && i != active / 2),
        "non-vacuity: threshold spreading must propagate to a neighbour"
    );
    let mut thr: Vec<f64> = buf.clone();
    let pre_before = thr.clone();
    let mut state = FpePreEchoState::new(pcm);
    // mdct_scale 9 > prev_scale 8: the cap branch binds for a large spike.
    state.control(&mut thr, 9);
    assert!(
        thr != pre_before,
        "non-vacuity: pre-echo control must change at least one threshold"
    );
}
