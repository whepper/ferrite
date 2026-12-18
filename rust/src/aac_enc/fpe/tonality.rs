//! Ferrite: part of a Third-Party Modified Version of the Fraunhofer FDK AAC
//! Codec Library for Android. Modifications and Rust implementation copyright
//! © 2025–2026 Jeroen Steenvoorde. Modification notice date: 2026-12-09.
//! Package: ferrite-aac (package license FDK-AAC); see rust/NOTICE for the full license text.
//!
//! FPE Phase 3 P3.1 — per-band tonality estimation (ADR-0006 §2).
//!
//! Measures how tonal each scalefactor band is and turns that into a bounded
//! multiplicative correction on the flat masking ratio `C_RATIO_F`
//! ([`super::thresholds::init_threshold_tonal_f`]). Tonal bands mask their
//! neighbours more effectively and must therefore be reconstructed more
//! accurately; noise-like bands can be coded more loosely.
//!
//! **FPE-only.** `--engine q31` never reaches this module. The model is off
//! by default since OD-42 (2026-12-18, reversing the OD-38 promotion;
//! [`TonalityParams::default`] is `strength = 0.0`), and
//! `with_tonality_strength(0.0)` — also what `aac-convert --no-perceptual`
//! resolves to — is the full opt-out: the whole measurement is skipped
//! (`enabled()` is false), so the threshold lane, the bitstream, and every
//! pre-Phase-3 pin are bit-identical to the pre-OD-38 default. The OD-38
//! default (`strength = 1.0`) remains reachable as the explicit opt-in.
//!
//! **Why spectral flatness and not the crest proxy of ADR-0006 §2.2.** The ADR
//! budgeted ~10–19 % of frame time for a per-line logarithm and proposed a
//! log-free peak-to-mean proxy to avoid it. Measured on the reference host
//! (`taskset -c 2`, release), `f64::log2` costs **3.1 ns**, so the stereo
//! long-block worst case (2048 calls) is only ~6.4 µs — the premise was off by
//! roughly 5×. True SFM is also preferred on correctness grounds: the crest
//! proxy needs a distributional calibration it cannot justify, because
//! `ln(crest)/ln(n)` maps the expected normalized peak of *Gaussian* noise
//! (~`2 ln n`) to a tonality of ~0.8, i.e. it classifies noise as strongly tonal.
//! Deviation from ADR-0006 §2.2 is recorded in the PR.
//!
//! **Measured cost of enabling the model** (paired A/B, `taskset -c 2`, 9
//! alternating rounds × 5 reps, median paired delta): **+5.10 % at VBR-6** and
//! **+6.18 % at VBR-5**. The micro-benchmark understated it because the real
//! scan is two passes over each band plus a per-band `ln` and per-window setup,
//! and short blocks repeat that eight times per frame; speech fixtures pay most
//! (+6.7…8.0 %) because they switch blocks more often. Isolating the gain
//! (`10^Δ`) showed it is negligible — measurement dominates. Disabled, the
//! model costs **nothing**: the orchestration skips it entirely.
//!
//! **Measure.** For one window's band `b` holding lines `x_j` (`n = N_b`, POWER
//! domain `p_j = x_j²`, all in the native f64 float lane, so no Q31 round trip
//! and no BFP normalization enters — SFM is scale-invariant within a band):
//!
//! ```text
//! SFM_b = geo_mean(p_j) / mean(p_j)                    in (0, 1]
//! tau_b = clamp((ln mean - mean ln) / (SFM_RANGE_DB·ln10/10), 0, 1)
//! ```
//!
//! `SFM = 1` (flat/white) → `tau = 0`; `SFM → 0` (single dominant line) → `tau
//! = 1`. The log form avoids the geometric-mean underflow of the direct
//! product.
//!
//! **Finite-value guards.** A band whose power sum is zero, non-finite, or has
//! fewer than two lines carries no tonality information and reports `tau = 0`.
//! `tau = 0` is the **noise end** of the shipped law, not neutral: it applies the
//! loosest correction (`K(0) = K_noise`, `+2.5 dB` at the default parameters,
//! `gain = 10^(2.5/10) = 1.778`). The unity-gain tonality is `2.5/9`
//! (`sfm_probe::NEUTRAL_TAU`), so "carries no tonality information" and
//! "leaves `C_RATIO_F` alone" are different readings of the same guard; this
//! module ships the **loosening** one and no candidate rule may assume the
//! other. Individual line powers
//! are floored at `mean·2^-40` before the logarithm so an exactly-zero line
//! cannot drive the geometric mean to `-inf` and spuriously flag the band as
//! perfectly tonal; a fully silent band is already caught by the sum guard.
//!
//! **Measurement point (recorded 2026-12-08):** the model is evaluated in the
//! orchestration's threshold-init loop, i.e. on the **pre-TNS** window spectrum
//! that the init consumes. ADR-0006 §2.2 describes the post-TNS spectrum; the
//! difference is recorded as a review note in ADR-0006 §12 rather than changed
//! here, because moving the measurement would change the enabled arm's output
//! and requires re-measurement. The opt-out path (`strength = 0.0`) is
//! unaffected (the model is off).

/// Tonality-dependent masking parameters (ADR-0006 §2.5).
///
/// `Default` is the **library default** since OD-42 (2026-12-18, reversing
/// the OD-38 promotion): `strength = 0.0` leaves the model off. `strength =
/// 1.0` — the OD-38 default — enables the full-strength model. `strength =
/// 0.0` — also the opt-out that `with_tonality_strength(0.0)` /
/// `aac-convert --no-perceptual` selects — makes [`Self::enabled`] false,
/// which skips the measurement and reproduces the flat `C_RATIO_F` law
/// exactly.
#[derive(Clone, Copy, Debug)]
pub(crate) struct TonalityParams {
    /// Scales the masking-index deviation in dB. `0.0` ⇒ feature off.
    pub(crate) strength: f64,
    /// Masking index the correction pivots around, in dB.
    pub(crate) k_neutral: f64,
    /// Johnston tonal-masker masking index, in dB.
    pub(crate) k_tonal: f64,
    /// Johnston noise-masker masking index, in dB.
    pub(crate) k_noise: f64,
    /// Lower bound on the dB deviation (tighter threshold on tonal bands).
    pub(crate) max_cut_db: f64,
    /// Upper bound on the dB deviation (looser threshold on noisy bands).
    pub(crate) max_boost_db: f64,
}

impl Default for TonalityParams {
    fn default() -> Self {
        Self {
            // OD-42 (2026-12-18): demoted from the OD-38 promotion back to
            // `0.0` — the pre-OD-38 default, also the
            // `with_tonality_strength(0.0)` opt-out — so the model is opt-in
            // again. The remaining factors keep their values for opt-in use.
            strength: 0.0,
            k_neutral: 8.0,
            k_tonal: 14.5,
            k_noise: 5.5,
            max_cut_db: 3.0,
            max_boost_db: 3.0,
        }
    }
}

impl TonalityParams {
    /// True when the correction is active. The orchestration uses this to skip
    /// the whole per-line measurement, so the opt-out path costs nothing.
    #[inline]
    pub(crate) fn enabled(&self) -> bool {
        self.strength > 0.0
    }

    /// Multiplicative correction on `C_RATIO_F` for tonality `tau` in `[0, 1]`.
    ///
    /// `K(tau) = tau·K_tonal + (1-tau)·K_noise`, and the correction is
    /// `10^(clamp(strength·(K_neutral - K(tau)), -max_cut, +max_boost)/10)`:
    /// tonal content (`tau = 1`) lands below `K_neutral` and tightens the
    /// threshold, noise-like content relaxes it. Returns exactly `1.0` when
    /// disabled, and falls back to `1.0` if the result is not a positive finite
    /// number, so a pathological `tau` can never amplify the lane.
    pub(crate) fn gain(&self, tau: f64) -> f64 {
        if !self.enabled() {
            return 1.0;
        }
        let tau = if tau.is_finite() {
            tau.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let k = tau * self.k_tonal + (1.0 - tau) * self.k_noise;
        let delta =
            (self.strength * (self.k_neutral - k)).clamp(-self.max_cut_db, self.max_boost_db);
        let gain = 10f64.powf(delta / 10.0);
        if gain.is_finite() && gain > 0.0 {
            gain
        } else {
            1.0
        }
    }
}

/// SFM dynamic range mapped onto `tau` (Johnston 1988).
const SFM_RANGE_DB: f64 = 60.0;
/// `SFM_RANGE_DB` converted from dB to natural-log units.
const SFM_RANGE_NATS: f64 = SFM_RANGE_DB * std::f64::consts::LN_10 / 10.0;
/// Per-line power floor, relative to the band mean (`2^-40` ≈ −120 dB), so a
/// zero line cannot send the geometric mean to `-inf`.
const LINE_FLOOR_REL: f64 = 9.094_947_017_728_e-13;
/// Lines in one short window (`FRAME_LENGTH / 8`). A window spectrum this long
/// is a short block; the long layout is `1024` lines at every sample rate. Used
/// only by the test-only narrow-band probe below to label a window's layout
/// without threading a block-kind flag through the kernel.
#[cfg(test)]
const SHORT_WINDOW_LINES: usize = 128;

/// Spectral-flatness tonality for one window, one entry per active band.
///
/// `spec` is the window's f64 spectrum (`>= offsets[active]` lines), `offsets`
/// the channel's band offsets. `tau` must hold at least `active` entries; it is
/// fully overwritten, so no state crosses windows or frames.
// `!(mean > 0.0)` is deliberate: it must reject NaN as well as zero, which
// `mean <= 0.0` would let through.
#[allow(clippy::neg_cmp_op_on_partial_ord)]
pub(crate) fn sfm_tonality_into(spec: &[f64], offsets: &[u16], active: usize, tau: &mut [f64]) {
    debug_assert!(tau.len() >= active, "tonality: tau length");
    debug_assert!(
        offsets.len() > active,
        "tonality: offsets must cover active + 1"
    );
    #[cfg(test)]
    let spec_is_short = spec.len() == SHORT_WINDOW_LINES;
    for (b, out) in tau.iter_mut().enumerate().take(active) {
        let lo = offsets[b] as usize;
        let hi = offsets[b + 1] as usize;
        let n = hi.saturating_sub(lo);
        let value = 'band: {
            // A single line has no flatness and a short band gives the measure
            // no usable dynamic range, so this guard reports `tau = 0` — the
            // noise end of the shipped law (`+2.5 dB` looser, gain `1.778`),
            // not unity gain (`tau = 2.5/9`).
            if n < 2 || hi > spec.len() {
                break 'band 0.0;
            }
            let lines = &spec[lo..hi];
            let mut sum = 0.0f64;
            for &x in lines {
                sum += x * x;
            }
            let mean = sum / n as f64;
            if !(mean > 0.0) || !mean.is_finite() {
                break 'band 0.0;
            }
            let floor = mean * LINE_FLOOR_REL;
            let mut ln_sum = 0.0f64;
            for &x in lines {
                ln_sum += (x * x).max(floor).ln();
            }
            let ln_mean = mean.ln();
            let ln_geo = ln_sum / n as f64;
            // `ln_mean >= ln_geo` by AM-GM; the clamp absorbs the rounding slack
            // at the flat end instead of producing a tiny negative.
            let flatness = ((ln_mean - ln_geo) / SFM_RANGE_NATS).clamp(0.0, 1.0);
            if flatness.is_finite() {
                flatness
            } else {
                0.0
            }
        };
        // Characterization-only narrow-band accounting and candidate rules
        // (report-only probe, `cfg(test)`; production takes neither).
        #[cfg(test)]
        let value = sfm_probe::apply_and_record(spec_is_short, n, value);
        *out = value;
    }
    #[cfg(test)]
    sfm_probe::record_window(spec_is_short);
}

/// **Characterization-only probe (P3.1 narrow-band SFM matrix, report-only,
/// never a gate).**
///
/// The narrow-band matrix needs "how often does a short window present a band of
/// `n` lines, what SFM did that band read, and what would a candidate rule have
/// done to it" per encode. Reproducing the measurement outside the encoder
/// would characterize a re-implementation, not the shipped chain, so both the
/// accounting and the candidate rules hook the one site that computes the value
/// ([`sfm_tonality_into`]) and are compiled only under `cfg(test)`.
///
/// Thread-local for the same reason as `thresholds::ath_probe`: the test binary
/// drives tests on parallel threads, and only the thread that called [`start`]
/// may accumulate. Production never reaches this module, so the default path
/// computes exactly the value it computed before the probe existed.
#[cfg(test)]
pub(crate) mod sfm_probe {
    use std::cell::RefCell;

    /// Band-width histogram bound (index `n`, capped at `16`; the widest short
    /// band in the shipped tables is `36`).
    pub(crate) const WIDTH_BUCKETS: usize = 17;
    /// Tonality histogram resolution (`0.1` wide).
    pub(crate) const TAU_BUCKETS: usize = 10;
    /// Band classes: `n <= 2`, `n == 3`, `n == 4`, `n >= 5`.
    pub(crate) const CLASSES: usize = 4;
    /// Window-layout groups: short, long.
    const GROUPS: usize = 2;

    /// The `tau` that maps to **unity gain** under the shipped law: the
    /// `TonalityParams` defaults solve `K(tau) = tau*14.5 + (1-tau)*5.5 = 8.0`
    /// at `tau = 2.5/9`, i.e. `10^(0/10) = 1`. This matters for every candidate
    /// rule that "skips" a band: `tau = 0` is the **noise end of the scale**, so
    /// it relaxes the threshold by `+2.5 dB` rather than leaving it alone.
    pub(crate) const NEUTRAL_TAU: f64 = 2.5 / 9.0;

    /// Candidate narrow-band rule under characterization. Every variant is a
    /// pure `(is_short, n, tau) -> tau` map, so an arm is a measurement of the
    /// shipped chain with one stated rule substituted, not a re-implementation.
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub(crate) enum Policy {
        /// The shipped law: every band with `n >= 2` is measured.
        Shipped,
        /// Bands of `<= k` lines report [`NEUTRAL_TAU`] (exactly unity gain).
        NeutralLe(usize),
        /// Bands of `<= k` lines report `tau = 0`, the noise end of the scale
        /// (`+2.5 dB` looser). This is what a naive `if width <= k { tau = 0 }`
        /// rule does, measured so the distinction is not left as a claim.
        ZeroLe(usize),
        /// Short-window tonality scaled by `w` (`0 <= w <= 1`); long untouched.
        DampShort(f64),
        /// Short-window tonality capped at `t`; long untouched.
        CapShort(f64),
    }

    /// Accumulated SFM evidence for one window layout (short or long).
    #[derive(Clone, Copy)]
    pub(crate) struct Group {
        pub(crate) short: bool,
        /// Windows observed (long frames contribute 1, short frames 8).
        pub(crate) windows: u64,
        /// Band-windows observed, i.e. the denominator of the hit rates.
        pub(crate) band_windows: u64,
        /// `width_hist[n]` for `n` in `0..=16`; index `0` is never used.
        pub(crate) width_hist: [u64; WIDTH_BUCKETS],
        pub(crate) class_band_windows: [u64; CLASSES],
        /// Summed computed (pre-rule) tonality per class.
        pub(crate) class_raw_tau_sum: [f64; CLASSES],
        /// Summed tonality the threshold lane actually consumed per class.
        pub(crate) class_eff_tau_sum: [f64; CLASSES],
        pub(crate) class_raw_tau_max: [f64; CLASSES],
        /// `class_hist_raw[c][i]` counts `i/10 <= tau < (i+1)/10`.
        pub(crate) class_hist_raw: [[u64; TAU_BUCKETS]; CLASSES],
        pub(crate) class_hist_eff: [[u64; TAU_BUCKETS]; CLASSES],
        /// Class bands whose computed tonality saturates the tonal end.
        pub(crate) class_raw_ge_090: [u64; CLASSES],
    }

    const EMPTY_GROUP: Group = Group {
        short: false,
        windows: 0,
        band_windows: 0,
        width_hist: [0; WIDTH_BUCKETS],
        class_band_windows: [0; CLASSES],
        class_raw_tau_sum: [0.0; CLASSES],
        class_eff_tau_sum: [0.0; CLASSES],
        class_raw_tau_max: [0.0; CLASSES],
        class_hist_raw: [[0; TAU_BUCKETS]; CLASSES],
        class_hist_eff: [[0; TAU_BUCKETS]; CLASSES],
        class_raw_ge_090: [0; CLASSES],
    };

    #[derive(Clone, Copy)]
    struct Data {
        active: bool,
        policy: Policy,
        groups: [Group; GROUPS],
    }

    const EMPTY: Data = Data {
        active: false,
        policy: Policy::Shipped,
        groups: [EMPTY_GROUP; GROUPS],
    };

    std::thread_local! {
        static PROBE: RefCell<Data> = const { RefCell::new(EMPTY) };
    }

    /// Start (and reset) accumulation with `policy` in force on this thread.
    pub(crate) fn start(policy: Policy) {
        PROBE.with(|p| {
            *p.borrow_mut() = Data {
                active: true,
                policy,
                ..EMPTY
            }
        });
    }

    /// Stop accumulation and return the layouts observed since [`start`].
    pub(crate) fn stop() -> Vec<Group> {
        PROBE.with(|p| {
            let mut d = p.borrow_mut();
            let out: Vec<Group> = d.groups.iter().copied().filter(|g| g.windows > 0).collect();
            *d = EMPTY;
            out
        })
    }

    /// `n <= 2` / `n == 3` / `n == 4` / `n >= 5`.
    fn class_of(n: usize) -> usize {
        match n {
            0..=2 => 0,
            3 => 1,
            4 => 2,
            _ => 3,
        }
    }

    fn tau_bucket(tau: f64) -> usize {
        ((tau * TAU_BUCKETS as f64) as usize).min(TAU_BUCKETS - 1)
    }

    /// One window: bump its layout's window count.
    pub(crate) fn record_window(is_short: bool) {
        PROBE.with(|p| {
            let mut d = p.borrow_mut();
            if !d.active {
                return;
            }
            let g = &mut d.groups[if is_short { 0 } else { 1 }];
            g.short = is_short;
            g.windows += 1;
        });
    }

    /// Apply the active candidate rule to one band's computed tonality and
    /// record both the computed and the consumed value.
    pub(crate) fn apply_and_record(is_short: bool, n: usize, raw: f64) -> f64 {
        PROBE.with(|p| {
            let mut d = p.borrow_mut();
            let eff = match d.policy {
                Policy::Shipped => raw,
                Policy::NeutralLe(k) => {
                    if n <= k {
                        NEUTRAL_TAU
                    } else {
                        raw
                    }
                }
                Policy::ZeroLe(k) => {
                    if n <= k {
                        0.0
                    } else {
                        raw
                    }
                }
                Policy::DampShort(w) => {
                    if is_short {
                        (raw * w).clamp(0.0, 1.0)
                    } else {
                        raw
                    }
                }
                Policy::CapShort(t) => {
                    if is_short {
                        raw.min(t)
                    } else {
                        raw
                    }
                }
            };
            if !d.active {
                return eff;
            }
            let g = &mut d.groups[if is_short { 0 } else { 1 }];
            let c = class_of(n);
            g.band_windows += 1;
            g.width_hist[n.min(WIDTH_BUCKETS - 1)] += 1;
            g.class_band_windows[c] += 1;
            g.class_raw_tau_sum[c] += raw;
            g.class_eff_tau_sum[c] += eff;
            if raw > g.class_raw_tau_max[c] {
                g.class_raw_tau_max[c] = raw;
            }
            g.class_hist_raw[c][tau_bucket(raw)] += 1;
            g.class_hist_eff[c][tau_bucket(eff)] += 1;
            if raw >= 0.9 {
                g.class_raw_ge_090[c] += 1;
            }
            eff
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Builds a `count`-line band layout of uniform width.
    fn uniform_offsets(count: usize, width: u16) -> Vec<u16> {
        (0..=count).map(|i| i as u16 * width).collect()
    }

    fn tone(n: usize, amp: f64) -> Vec<f64> {
        let mut v = vec![0.0; n];
        v[n / 2] = amp;
        v
    }

    /// Equal-magnitude lines: SFM == 1 by construction, i.e. maximally flat.
    fn flat_spectrum(n: usize) -> Vec<f64> {
        (0..n)
            .map(|i| if i % 2 == 0 { 1.0 } else { -1.0 })
            .collect()
    }

    /// Deterministic broadband pseudo-noise (uniform in [-1, 1]): the realistic
    /// "noise-like band" case, unlike a ramp.
    fn broadband_noise(n: usize, seed: u64) -> Vec<f64> {
        let mut state = seed | 1;
        (0..n)
            .map(|_| {
                state = state
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                ((state >> 33) as f64 / (1u64 << 31) as f64) - 1.0
            })
            .collect()
    }

    /// OD-42 (2026-12-18): the library default is the disabled model
    /// (`strength = 0.0`). This pins the demotion itself, so a silent return
    /// to `1.0` fails here. Superseded OD-38 default retained verbatim:
    /// `strength = 1.0` ("OD-38 default must enable the model").
    #[test]
    fn default_is_the_disabled_library_default() {
        let p = TonalityParams::default();
        assert!(!p.enabled(), "OD-42 default must disable the model");
        assert_eq!(p.strength.to_bits(), 0.0f64.to_bits());
        // The remaining factors are untouched by OD-42 (kept for opt-in).
        assert_eq!(p.k_neutral, 8.0);
        assert_eq!(p.k_tonal, 14.5);
        assert_eq!(p.k_noise, 5.5);
        assert_eq!(p.max_cut_db, 3.0);
        assert_eq!(p.max_boost_db, 3.0);
    }

    #[test]
    fn disabled_params_reproduce_unity_gain_and_skip_measurement() {
        let p = TonalityParams {
            strength: 0.0,
            ..TonalityParams::default()
        };
        assert!(!p.enabled());
        for tau in [0.0, 0.25, 0.5, 1.0, f64::NAN, f64::INFINITY, -1.0] {
            assert_eq!(p.gain(tau).to_bits(), 1.0f64.to_bits());
        }
    }

    #[test]
    fn tonal_band_tightens_and_noisy_band_relaxes() {
        let p = TonalityParams {
            strength: 1.0,
            ..TonalityParams::default()
        };
        let g_tonal = p.gain(1.0);
        let g_noise = p.gain(0.0);
        assert!(g_tonal < 1.0, "tonal must tighten: {g_tonal}");
        assert!(g_noise > 1.0, "noise must relax: {g_noise}");
        // Bounded by the ±max_cut/boost clamps.
        assert!(g_tonal >= 10f64.powf(-3.0 / 10.0) - 1e-12);
        assert!(g_noise <= 10f64.powf(3.0 / 10.0) + 1e-12);
    }

    #[test]
    fn strength_scales_the_deviation() {
        let full = TonalityParams {
            strength: 1.0,
            ..TonalityParams::default()
        };
        let half = TonalityParams {
            strength: 0.5,
            ..TonalityParams::default()
        };
        // tau = 0.5 keeps |delta| = 2*strength inside the +/-3 dB clamp, where
        // the deviation is exactly linear in the strength.
        let half_db = 10.0 * half.gain(0.5).log10();
        let full_db = 10.0 * full.gain(0.5).log10();
        assert!(
            (half_db - full_db / 2.0).abs() < 1e-12,
            "{half_db} vs {full_db}"
        );
        // At tau = 1 the full-strength deviation (-6.5 dB) saturates the clamp at
        // -3 dB, and half strength (-3.25 dB) already saturates too: the bound,
        // not the strength, is what decides.
        assert!((10.0 * half.gain(1.0).log10() - 10.0 * full.gain(1.0).log10()).abs() < 1e-12);
    }

    #[test]
    fn single_dominant_line_is_highly_tonal() {
        let width = 16u16;
        let off = uniform_offsets(1, width);
        let mut tau = [0.0f64; 1];
        sfm_tonality_into(&tone(width as usize, 1.0), &off, 1, &mut tau);
        assert!(tau[0] > 0.9, "pure tone tau = {}", tau[0]);
    }

    #[test]
    fn uniform_spectrum_is_not_tonal() {
        let width = 16u16;
        let off = uniform_offsets(1, width);
        let mut tau = [0.0f64; 1];
        sfm_tonality_into(&flat_spectrum(width as usize), &off, 1, &mut tau);
        assert!(tau[0] < 1e-9, "flat spectrum tau = {}", tau[0]);
    }

    #[test]
    fn tonality_orders_along_the_tonal_to_noise_axis() {
        let width = 32usize;
        let off = uniform_offsets(1, width as u16);
        let mut tau_tone = [0.0f64; 1];
        let mut tau_noise = [0.0f64; 1];
        let mut tau_flat = [0.0f64; 1];
        sfm_tonality_into(&tone(width, 1.0), &off, 1, &mut tau_tone);
        sfm_tonality_into(&broadband_noise(width, 0x5EED), &off, 1, &mut tau_noise);
        sfm_tonality_into(&flat_spectrum(width), &off, 1, &mut tau_flat);
        assert!(
            tau_tone[0] > 0.5,
            "a dominant line must read tonal: {}",
            tau_tone[0]
        );
        assert!(
            tau_flat[0] < tau_noise[0],
            "flat ({}) must sit below broadband ({})",
            tau_flat[0],
            tau_noise[0]
        );
        assert!(
            tau_noise[0] < tau_tone[0],
            "broadband ({}) must sit below tonal ({})",
            tau_noise[0],
            tau_tone[0]
        );
        // The realistic noise-like band must stay near the "no tonality" end so
        // it is coded loosely rather than tightened.
        assert!(
            tau_noise[0] < 0.25,
            "broadband noise should be near-flat: {}",
            tau_noise[0]
        );
    }

    #[test]
    fn silent_and_degenerate_bands_report_zero() {
        let off = [0u16, 8, 9];
        let mut tau = [1.0f64; 2];
        // Band 0 all zero (silent), band 1 single line (n < 2).
        let mut spec = vec![0.0f64; 9];
        spec[8] = 1.0;
        sfm_tonality_into(&spec, &off, 2, &mut tau);
        assert_eq!(tau[0], 0.0, "silent band");
        assert_eq!(tau[1], 0.0, "single-line band");
    }

    #[test]
    fn zero_line_does_not_force_full_tonality() {
        // One exactly-zero line among many equal lines must stay near-flat
        // rather than reporting a perfectly tonal band.
        let width = 16usize;
        let off = uniform_offsets(1, width as u16);
        let mut v = vec![1.0f64; width];
        v[3] = 0.0;
        let mut tau = [0.0f64; 1];
        sfm_tonality_into(&v, &off, 1, &mut tau);
        assert!(tau[0] < 0.35, "single zero line tau = {}", tau[0]);
    }

    #[test]
    fn measure_is_scale_invariant() {
        let width = 16u16;
        let off = uniform_offsets(1, width);
        let base = tone(width as usize, 1.0);
        let mut a = [0.0f64; 1];
        let mut b = [0.0f64; 1];
        sfm_tonality_into(&base, &off, 1, &mut a);
        let scaled: Vec<f64> = base.iter().map(|x| x * 1e6).collect();
        sfm_tonality_into(&scaled, &off, 1, &mut b);
        assert!((a[0] - b[0]).abs() < 1e-12, "{} vs {}", a[0], b[0]);
    }

    #[test]
    fn non_finite_input_reports_zero() {
        let off = uniform_offsets(1, 8);
        let mut tau = [1.0f64; 1];
        let mut spec = vec![0.0f64; 8];
        spec[0] = f64::INFINITY;
        sfm_tonality_into(&spec, &off, 1, &mut tau);
        assert_eq!(tau[0], 0.0);
    }
}
