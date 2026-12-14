//! Ferrite: part of a Third-Party Modified Version of the Fraunhofer FDK AAC
//! Codec Library for Android. Modifications and Rust implementation copyright
//! © 2025–2026 Jeroen Steenvoorde. Modification notice date: 2026-10-26.
//! Package: ferrite-aac (package license FDK-AAC); see rust/NOTICE for the full license text.
//!
//! Phase 2 **P2.5a-3**: native `f64` S2 threshold adaptation (VBR reduction).
//!
//! A parallel float definition of every law in [`super::threshold_vbr`]. The
//! Q31 module is **not touched** — it keeps its integer path and its pins — so
//! this is the R3 dual path in its structural form: the two lanes exist side by
//! side and the Q31 arm stays byte-identical by construction.
//!
//! ## The one lane convention
//!
//! Every `f64` quantity holds the **same number** as its Q31 counterpart
//! divided by `2^31`, i.e. `lane(q) = q / 2^31`. Under that rule each fixed-point
//! primitive has an exact real equivalent, with no per-site scale archaeology:
//!
//! | Q31 | lane |
//! |---|---|
//! | `a + b`, `a - b` | `a + b`, `a - b` |
//! | `fmult(a, b) = (a*b) >> 31` | `a * b` |
//! | `fmult_div2(a, b) = (a*b) >> 32` | `a * b / 2` |
//! | `a >> k` / `a << k` | `a / 2^k` / `a * 2^k` |
//! | `calc_ld_data(x)` | `ld_f(x)` (`x` is already the real linear value) |
//! | `calc_inv_ld_data(ld)` | `inv_ld_f(ld) / 2^31` |
//!
//! The inverse-Ld row carries the only asymmetry, and it is a C artifact:
//! `CalcInvLdData` returns a **plain** number while every other lane quantity
//! is Q31-convention, so the conversion back is that one division. See
//! [`super::ld_float`] for the exact laws and their measured agreement.
//!
//! ## R3 dual path — the two non-exact `fLog2` sites
//!
//! The decision record's §5 escape hatch is exercised at exactly two sites,
//! both of which round-trip through the integer `fLog2` before inverting:
//!
//! 1. [`calc_thresh_exp_f64`] — `CalcInvLdData(threshold >> 2)`, i.e. the
//!    fourth root of the threshold. The Q31 arm keeps
//!    [`super::threshold_vbr::calc_thresh_exp`] verbatim.
//! 2. [`reduce_thresholds_vbr_f64`] — the chaos reduction
//!    `CalcInvLdData(CalcLdData(g) >> 2)`. The Q31 arm keeps
//!    [`super::threshold_vbr::reduce_thresholds_vbr`] verbatim.
//!
//! Both float sites use the exact [`inv_ld_f`] instead of the table, which is
//! where the float lane's numeric movement originates: the Q31 inverse-Ld table
//! is coarse at small arguments (**50 % at n=3**, `1/16` at n ≥ 16 — measured in
//! `ld_float`'s tests). That divergence is declared, not smoothed.
//!
//! **Consumption status.** These laws are validated against the recorded
//! C-oracle frames (`testdata::load_s1`/`load_s2`) but are **not yet wired into
//! `StreamEncoder`**: S2 consumes PE's outputs (`weighted_energy_ld`,
//! post-weighting `threshold_ld`, `enfac_ld`, `form_factor_ld`), which are still
//! Q31 until P2.5a-4 converts PE. Wiring S2 before PE would require converting
//! Q31 → float on entry and float → Q31 on exit, which removes no coupling —
//! exactly the double bridge this phase exists to eliminate. So both engines'
//! bitstreams are unchanged by this module.

use super::ld_float::{inv_ld_f, ld_f};
use super::pe::AtsElement;
#[cfg(test)]
use super::threshold_vbr::ah_probe;
use super::threshold_vbr::{SfbGeometry, AH_ACTIVE, AH_INACTIVE, NO_AH, SEQ_LONG};

const TWO31: f64 = 2_147_483_648.0;

/// Lane value of a Q31 integer: the same real number, `q / 2^31`.
#[inline]
fn lane(q: i32) -> f64 {
    q as f64 / TWO31
}

/// `CalcInvLdData` in lane terms, for the **negative-Ld branch** every S2 call
/// site uses.
///
/// C's `CalcInvLdData` is not one format: `ret = lookup<<3 >> exp` with
/// `exp = 31 - (x>>25)` for `x > 0` returns the *plain* value, while the
/// `x < 0` branch (`exp = -(x>>25)`) returns it *Q31-encoded*. Measured on the
/// corpus: `x = -206_424_195` (Ld -0.0961) returns `30_200_719`, i.e.
/// `Q31(2^-6.15)`. Every S2 argument here is a negative Ld (a threshold or an
/// energy Ld), so the Q31 branch is the one that applies and the lane value is
/// the real `2^(64·ld)` with no rescale — `inv_ld_f(ld)` directly.
#[inline]
fn inv_ld_lane(ld: f64) -> f64 {
    inv_ld_f(ld)
}

/// Lane value back to Q31, rounding to nearest and saturating. Used only for
/// state that stays Q31 (`ats.chaos_measure_old`, which is a fraction, not an
/// Ld) so the float lane and the Q31 lane share one `AtsElement` contract.
#[inline]
fn unlane(v: f64) -> i32 {
    if v.is_nan() {
        return 0;
    }
    let scaled = (v * TWO31).round();
    if scaled >= i32::MAX as f64 {
        i32::MAX
    } else if scaled <= i32::MIN as f64 {
        i32::MIN
    } else {
        scaled as i32
    }
}

// --- constants, in lane units -------------------------------------------------

const INV_INT_L: [i32; 8] = [
    0x7fffffff, 0x7fffffff, 0x40000000, 0x2aaaaaaa, 0x20000000, 0x19999999, 0x15555555, 0x12492492,
];
const INV_SQRT4_L: [i32; 8] = [
    0x7fffffff, 0x7fffffff, 0x6ba27e65, 0x61424bb5, 0x5a827999, 0x55994845, 0x51c8e33c, 0x4eb160d1,
];

const SNR_LD_MIN1: i32 = 0xfcad0ddfu32 as i32;
const SNR_LD_MIN2: i32 = 0x0351e1a2;
const SNR_LD_FAC: i32 = 0xff5b2c3eu32 as i32;
const SNR_LD_MIN3: i32 = 0xfe000000u32 as i32;
const SNR_LD_MIN4: i32 = 0x02000000;
const SNR_LD_MIN5: i32 = 0xfc000000u32 as i32;
const LIMIT_THR_REDUCED: i32 = 0x00008000;
const MIN_LDTHRESH: i32 = 0xbe000000u32 as i32;
const MSA_LIMIT: i32 = 0xff5b2c3eu32 as i32;
const AVG_COMP_Q31: i32 = 0x0c000000;
const MSA_RED_SCALE: i32 = 0x268826c0;
const SPREAD_SHORT_FAC: i32 = 0x50a3d700;
const SPREAD_MS_FAC: i32 = 0x73333300;
const CHAOS_SHORT: i32 = 0x40000000;
const CHAOS_AVG0: i32 = 0x20000000;
const CHAOS_AVG1: i32 = 0x60000000;
const CHAOS_BASE: i32 = 0x199999a0;
const CHAOS_SLOPE: i32 = 0x4aaaaa80;
const CHAOS_LO: i32 = 0x0cccccd0;
const SHORT_THR_FAC: i32 = 0x5a3d7080;
const THREE_QUARTERS: i32 = 0x60000000;

/// i32 constant difference without debug-overflow risk.
#[inline]
fn wdiff(a: i32, b: i32) -> i32 {
    (a as i64 - b as i64) as i32
}

#[inline]
fn neg_one() -> f64 {
    -1.0
}

#[inline]
fn one() -> f64 {
    lane(i32::MAX)
}

#[inline]
fn zero() -> f64 {
    0.0
}

/// `calcThreshExp` in the float lane (R3 site 1).
#[cfg(test)]
pub fn calc_thresh_exp_f64(threshold_ld: &[f64], geo: &SfbGeometry<'_>) -> Vec<f64> {
    let mut out = vec![0.0f64; geo.sfb_cnt];
    calc_thresh_exp_f64_into(threshold_ld, geo, &mut out);
    out
}

/// Step 3b in-place variant of [`calc_thresh_exp_f64`].
pub fn calc_thresh_exp_f64_into(threshold_ld: &[f64], geo: &SfbGeometry<'_>, out: &mut Vec<f64>) {
    out.clear();
    out.resize(geo.sfb_cnt, 0.0f64);
    let mut grp = 0;
    while grp < geo.sfb_cnt {
        for sfb in 0..geo.max_sfb_per_group {
            let s = grp + sfb;
            out[s] = inv_ld_lane(threshold_ld[s] / 4.0);
        }
        grp += geo.sfb_per_group;
    }
}

/// `adaptMinSnr` in the float lane.
pub fn adapt_min_snr_f64(
    energy_lin: &[f64],
    energy_ld: &[f64],
    min_snr: &mut [f64],
    geo: &SfbGeometry<'_>,
    ats: &AtsElement,
) {
    let mut n_sfb: i32 = 0;
    let mut accu: f64 = 0.0;
    let mut grp = 0;
    while grp < geo.sfb_cnt {
        n_sfb += geo.max_sfb_per_group as i32;
        for sfb in 0..geo.max_sfb_per_group {
            accu += energy_lin[grp + sfb] / 64.0;
        }
        grp += geo.sfb_per_group;
    }
    let avg_en_ld = if accu == 0.0 || n_sfb == 0 {
        neg_one()
    } else {
        ld_f(accu) + lane(AVG_COMP_Q31) - ld_f(n_sfb as f64)
    };
    let red_ratio_fac = lane(ats.msa_red_ratio_fac) * lane(MSA_RED_SCALE);
    let mut grp = 0;
    while grp < geo.sfb_cnt {
        for sfb in 0..geo.max_sfb_per_group {
            let s = grp + sfb;
            let db_ratio = avg_en_ld - energy_ld[s];
            let update = lane(ats.msa_start_ratio) < db_ratio;
            let mut red = lane(ats.msa_red_offs) + red_ratio_fac * db_ratio;
            red = red.max(lane(ats.msa_max_red));
            red = (min_snr[s] * red) * 64.0;
            red = red.min(lane(MSA_LIMIT));
            if update {
                min_snr[s] = red;
            }
        }
        grp += geo.sfb_per_group;
    }
}

/// Avoid-hole mono core in the float lane.
#[cfg(test)]
pub fn init_avoid_hole_flag_mono_f64(
    energy_lin: &[f64],
    energy_ld: &[f64],
    min_snr: &mut [f64],
    spread: &mut [f64],
    geo: &SfbGeometry<'_>,
    ats: &AtsElement,
) -> Vec<u8> {
    let mut ah = Vec::new();
    init_avoid_hole_flag_mono_f64_into(energy_lin, energy_ld, min_snr, spread, geo, ats, &mut ah);
    ah
}

/// Step 3b in-place variant of [`init_avoid_hole_flag_mono_f64`].
#[allow(clippy::too_many_arguments)]
pub fn init_avoid_hole_flag_mono_f64_into(
    energy_lin: &[f64],
    energy_ld: &[f64],
    min_snr: &mut [f64],
    spread: &mut [f64],
    geo: &SfbGeometry<'_>,
    ats: &AtsElement,
    ah_out: &mut Vec<u8>,
) {
    let mut grp = 0;
    while grp < geo.sfb_cnt {
        for sfb in 0..geo.max_sfb_per_group {
            let s = grp + sfb;
            if !geo.is_short() {
                spread[s] /= 2.0;
            } else {
                spread[s] = lane(SPREAD_SHORT_FAC) * spread[s];
            }
        }
        grp += geo.sfb_per_group;
    }
    if ats.ah_modify_min_snr != 0 {
        let mut grp = 0;
        while grp < geo.sfb_cnt {
            for sfb in 0..geo.max_sfb_per_group {
                let s = grp + sfb;
                let en_m1 = if sfb > 0 {
                    energy_lin[s - 1]
                } else {
                    energy_lin[s]
                };
                let en_p1 = if sfb + 1 < geo.max_sfb_per_group {
                    energy_lin[s + 1]
                } else {
                    energy_lin[s]
                };
                let avg_en = en_m1 / 2.0 + en_p1 / 2.0;
                let avg_ld = ld_f(avg_en);
                let en = energy_lin[s];
                let en_ld = energy_ld[s];
                #[cfg(test)]
                let before = min_snr[s];
                let peak = en > avg_en;
                #[cfg(test)]
                let mut peak_floor = 0.0f64;
                if peak {
                    let floor = if geo.seq == SEQ_LONG {
                        let hi = lane(wdiff(SNR_LD_MIN1, SNR_LD_FAC));
                        lane(SNR_LD_FAC) + (avg_ld - en_ld).max(hi)
                    } else {
                        let hi = lane(wdiff(SNR_LD_MIN3, SNR_LD_FAC));
                        lane(SNR_LD_FAC) + (avg_ld - en_ld).max(hi)
                    };
                    min_snr[s] = min_snr[s].min(floor);
                    #[cfg(test)]
                    {
                        peak_floor = floor;
                    }
                }
                #[cfg(test)]
                let after_peak = min_snr[s];
                let valley = en_ld + lane(SNR_LD_MIN4) < avg_ld && en > 0.0;
                #[cfg(test)]
                let mut valley_tmp = 0.0f64;
                if valley {
                    let tmp = avg_ld - en_ld - lane(SNR_LD_MIN4) + min_snr[s];
                    #[cfg(test)]
                    {
                        valley_tmp = tmp;
                    }
                    min_snr[s] = tmp
                        .min(lane(SNR_LD_FAC))
                        .min(min_snr[s] + lane(SNR_LD_MIN2));
                }
                #[cfg(test)]
                ah_probe::record_peak_valley(ah_probe::PeakValleyRec {
                    channel: ah_probe::current_channel(),
                    band: s,
                    seq_long: geo.seq == SEQ_LONG,
                    en: unlane(en),
                    en_m1: unlane(en_m1),
                    en_p1: unlane(en_p1),
                    avg_en: unlane(avg_en),
                    avg_ld: unlane(avg_ld),
                    en_ld: unlane(en_ld),
                    min_snr_before: unlane(before),
                    peak,
                    peak_floor: unlane(peak_floor),
                    after_peak: unlane(after_peak),
                    valley,
                    valley_tmp: unlane(valley_tmp),
                    after_valley: unlane(min_snr[s]),
                });
            }
            grp += geo.sfb_per_group;
        }
    }
    ah_out.clear();
    ah_out.resize(geo.sfb_cnt, NO_AH);
    let ah = &mut *ah_out;
    let mut grp = 0;
    while grp < geo.sfb_cnt {
        for sfb in 0..geo.max_sfb_per_group {
            let s = grp + sfb;
            ah[s] = if spread[s] > energy_lin[s] || min_snr[s] > 0.0 {
                NO_AH
            } else {
                AH_INACTIVE
            };
        }
        grp += geo.sfb_per_group;
    }
}

/// One channel's float working set for the stereo MS section.
pub struct StereoWorkF64<'a> {
    pub energy_lin_m: &'a [f64],
    pub energy_ld_m: &'a [f64],
    pub min_snr_m: &'a mut [f64],
    pub spread_m: &'a mut [f64],
    pub energy_lin_s: &'a [f64],
    pub energy_ld_s: &'a [f64],
    pub min_snr_s: &'a mut [f64],
    pub spread_s: &'a mut [f64],
    pub geo_m: SfbGeometry<'a>,
    pub ms_mask: &'a [i32],
}

/// Stereo MS section in the float lane.
pub fn init_avoid_hole_flag_ms_f64(st: &mut StereoWorkF64<'_>) {
    let (cnt, per, max) = (
        st.geo_m.sfb_cnt,
        st.geo_m.sfb_per_group,
        st.geo_m.max_sfb_per_group,
    );
    let mut grp = 0;
    while grp < cnt {
        for sfb in 0..max {
            let s = grp + sfb;
            if st.ms_mask[s] == 0 {
                continue;
            }
            #[cfg(test)]
            let (min_snr_m_before, min_snr_s_before, spread_m_before, spread_s_before) = (
                st.min_snr_m[s],
                st.min_snr_s[s],
                st.spread_m[s],
                st.spread_s[s],
            );
            let max_en_ld = st.energy_ld_m[s].max(st.energy_ld_s[s]);
            let max_thr_ld = if lane(SNR_LD_MIN5) / 2.0 + max_en_ld / 2.0 + st.min_snr_m[s] / 2.0
                <= -0.5
            {
                neg_one()
            } else {
                lane(SNR_LD_MIN5) + max_en_ld + st.min_snr_m[s]
            };
            if st.energy_lin_m[s] > 0.0 {
                st.min_snr_m[s] = st.min_snr_m[s].max(max_thr_ld - st.energy_ld_m[s]);
            } else {
                st.min_snr_m[s] = st.min_snr_m[s].max(zero());
            }
            if st.min_snr_m[s] <= 0.0 {
                st.min_snr_m[s] = st.min_snr_m[s].min(lane(SNR_LD_FAC));
            }
            if st.energy_lin_s[s] > 0.0 {
                st.min_snr_s[s] = st.min_snr_s[s].max(max_thr_ld - st.energy_ld_s[s]);
            } else {
                st.min_snr_s[s] = st.min_snr_s[s].max(zero());
            }
            if st.min_snr_s[s] <= 0.0 {
                st.min_snr_s[s] = st.min_snr_s[s].min(lane(SNR_LD_FAC));
            }
            if st.energy_lin_m[s] > st.spread_m[s] {
                st.spread_s[s] = st.energy_lin_s[s] * lane(SPREAD_MS_FAC);
            }
            #[cfg(test)]
            let spread_s_mid = st.spread_s[s];
            if st.energy_lin_s[s] > st.spread_s[s] {
                st.spread_m[s] = st.energy_lin_m[s] * lane(SPREAD_MS_FAC);
            }
            #[cfg(test)]
            ah_probe::record_ms(ah_probe::MsTweakRec {
                band: s,
                ms_mask: st.ms_mask[s],
                max_en_ld: unlane(max_en_ld),
                max_thr_ld: unlane(max_thr_ld),
                min_snr_m_before: unlane(min_snr_m_before),
                min_snr_m_after: unlane(st.min_snr_m[s]),
                min_snr_s_before: unlane(min_snr_s_before),
                min_snr_s_after: unlane(st.min_snr_s[s]),
                spread_m_before: unlane(spread_m_before),
                spread_m_after: unlane(st.spread_m[s]),
                spread_s_before: unlane(spread_s_before),
                spread_s_mid: unlane(spread_s_mid),
                spread_s_after: unlane(st.spread_s[s]),
                energy_lin_m: unlane(st.energy_lin_m[s]),
                energy_lin_s: unlane(st.energy_lin_s[s]),
            });
        }
        grp += per;
    }
}

/// `calcChaosMeasure` in the float lane.
pub fn calc_chaos_measure_f64(
    energy_lin: &[f64],
    energy_ld: &[f64],
    threshold_ld: &[f64],
    form_factor_ld: &[f64],
    geo: &SfbGeometry<'_>,
) -> f64 {
    let mut frame_form_factor: f64 = 0.0;
    let mut frame_energy: f64 = 0.0;
    let mut frame_n_lines: i64 = 0;
    let mut grp = 0;
    while grp < geo.sfb_cnt {
        for sfb in 0..geo.max_sfb_per_group {
            let s = grp + sfb;
            if energy_ld[s] > threshold_ld[s] {
                frame_form_factor += inv_ld_lane(form_factor_ld[s]) / 16.0;
                frame_n_lines += (geo.offsets[s + 1] - geo.offsets[s]) as i64;
                frame_energy += energy_lin[s] / 256.0;
            }
        }
        grp += geo.sfb_per_group;
    }
    if frame_n_lines > 0 {
        // `HEADROOM = -(((-4 + 2 - 6 + 12) << 25) >> 1)` = -67_108_864 (Q31).
        let headroom = -((((-4 + 2 - 6 + 12) as i64) << 25) >> 1) as f64 / TWO31;
        let t1 = ld_f(frame_form_factor) / 2.0;
        let t2 = ld_f(frame_energy) / 8.0;
        let t3 = lane(THREE_QUARTERS) * ld_f(frame_n_lines as f64 / 65536.0) / 2.0;
        let inner = t1 - t2 - (t3 - headroom);
        inv_ld_lane(inner * 2.0)
    } else {
        one()
    }
}

/// Step 3 (v0.8.0 Track 3): reusable reduction working buffers for
/// [`adapt_thresholds_vbr_f64_into`] (per-group energies and per-channel
/// totals), mirroring `threshold_vbr::S2Scratch` in the float lane.
#[derive(Debug, Default)]
pub struct S2ScratchF64 {
    group_energy: Vec<Vec<f64>>,
    ch_energy: Vec<f64>,
}

/// Reduction values and post-curve chaos from [`reduce_thresholds_vbr_f64`].
#[derive(Debug, Default)]
pub struct ReduceResultF64 {
    pub red_val: Vec<f64>,
    pub chaos_measure: f64,
}

/// `reduceThresholdsVBR` in the float lane (R3 site 2).
#[allow(clippy::too_many_arguments)]
#[allow(dead_code)] // kept for test suites; production uses the `_into` form
pub fn reduce_thresholds_vbr_f64(
    weighted_energy_ld: &[&[f64]],
    threshold_ld: &mut [&mut [f64]],
    thr_exp: &[Vec<f64>],
    min_snr_ld: &[Vec<f64>],
    energy_lin: &[&[f64]],
    energy_ld: &[&[f64]],
    form_factor_ld: &[&[f64]],
    geos: &[SfbGeometry<'_>],
    seqs_short: &[bool],
    seq0_short: bool,
    ah_flag: &mut [Vec<u8>],
    ats: &mut AtsElement,
) -> ReduceResultF64 {
    let mut scratch = S2ScratchF64::default();
    let mut red_val = Vec::new();
    let chaos_measure = reduce_thresholds_vbr_f64_into(
        weighted_energy_ld,
        threshold_ld,
        thr_exp,
        min_snr_ld,
        energy_lin,
        energy_ld,
        form_factor_ld,
        geos,
        seqs_short,
        seq0_short,
        ah_flag,
        ats,
        &mut red_val,
        &mut scratch,
    );
    ReduceResultF64 {
        red_val,
        chaos_measure,
    }
}

/// Step 3 in-place variant of [`reduce_thresholds_vbr_f64`]: identical
/// arithmetic and order, but `red_val` and the group/channel energies are
/// written into caller-owned buffers (capacity reused).
#[allow(clippy::too_many_arguments)]
fn reduce_thresholds_vbr_f64_into(
    weighted_energy_ld: &[&[f64]],
    threshold_ld: &mut [&mut [f64]],
    thr_exp: &[Vec<f64>],
    min_snr_ld: &[Vec<f64>],
    energy_lin: &[&[f64]],
    energy_ld: &[&[f64]],
    form_factor_ld: &[&[f64]],
    geos: &[SfbGeometry<'_>],
    seqs_short: &[bool],
    seq0_short: bool,
    ah_flag: &mut [Vec<u8>],
    ats: &mut AtsElement,
    red_val: &mut Vec<f64>,
    scratch: &mut S2ScratchF64,
) -> f64 {
    let nch = geos.len();
    scratch.group_energy.resize_with(nch, Vec::new);
    scratch.group_energy.truncate(nch);
    scratch.ch_energy.clear();
    for (ch, geo) in geos.iter().enumerate() {
        let groups = &mut scratch.group_energy[ch];
        groups.clear();
        let mut total: f64 = 0.0;
        let mut grp = 0;
        while grp < geo.sfb_cnt {
            let mut g: f64 = 0.0;
            for sfb in 0..geo.max_sfb_per_group {
                g += energy_lin[ch][grp + sfb] / 256.0;
            }
            total += g;
            groups.push(g);
            grp += geo.sfb_per_group;
        }
        scratch.ch_energy.push(total);
    }
    let group_energy = &scratch.group_energy;
    let ch_energy = &scratch.ch_energy;
    let frame_energy: f64 = ch_energy.iter().sum();
    let mut chaos: f64 = 0.0;
    for (ch, geo) in geos.iter().enumerate() {
        let ch_chaos = if seq0_short {
            lane(CHAOS_SHORT)
        } else {
            calc_chaos_measure_f64(
                energy_lin[ch],
                energy_ld[ch],
                threshold_ld[ch],
                form_factor_ld[ch],
                geo,
            )
        };
        chaos += ch_chaos * ch_energy[ch];
    }
    chaos = if frame_energy > chaos {
        chaos / frame_energy
    } else {
        one()
    };
    let avg = lane(CHAOS_AVG0) * chaos + lane(CHAOS_AVG1) * lane(ats.chaos_measure_old);
    chaos = chaos.min(avg);
    ats.chaos_measure_old = unlane(chaos);
    chaos = (lane(CHAOS_BASE) / 4.0) + lane(CHAOS_SLOPE) * (chaos - lane(CHAOS_BASE));
    chaos = (one() / 4.0).min((lane(CHAOS_LO) / 4.0).max(chaos)) * 4.0;
    red_val.clear();
    if seq0_short {
        let geo0 = &geos[0];
        let mut grp = 0;
        let mut group_cnt = 0;
        while grp < geo0.sfb_cnt {
            let mut g: f64 = 0.0;
            for ge in group_energy.iter().take(nch) {
                g += ge[group_cnt];
            }
            g *= lane(INV_INT_L[geo0.group_len[group_cnt] as usize]);
            g = g.min(frame_energy / 8.0);
            g /= 4.0;
            red_val.push((lane(ats.vbr_qual_factor) * chaos * inv_ld_lane(ld_f(g) / 4.0)) * 16.0);
            grp += geo0.sfb_per_group;
            group_cnt += 1;
        }
    } else {
        red_val.push(
            (lane(ats.vbr_qual_factor) * chaos * inv_ld_lane(ld_f(frame_energy) / 4.0)) * 4.0,
        );
    }
    for (ch, geo) in geos.iter().enumerate() {
        let short = seqs_short[ch];
        let w = weighted_energy_ld[ch];
        let m = &min_snr_ld[ch];
        let e = &thr_exp[ch];
        let (t, a) = (&mut threshold_ld[ch], &mut ah_flag[ch]);
        let mut grp = 0;
        while grp < geo.sfb_cnt {
            for sfb in 0..geo.max_sfb_per_group {
                let s = grp + sfb;
                let en_ld = w[s];
                let thr_ld = t[s];
                let thr_e = e[s];
                if thr_ld >= lane(MIN_LDTHRESH) && en_ld > thr_ld && a[s] != AH_ACTIVE {
                    let mut reduced: f64;
                    if short {
                        let group_number = sfb / geo.sfb_per_group;
                        let gl = geo.group_len[group_number] as usize;
                        let scaled = thr_e * (lane(SHORT_THR_FAC) * lane(INV_SQRT4_L[gl])) * 4.0;
                        if scaled <= lane(LIMIT_THR_REDUCED) - red_val[group_number] {
                            reduced = neg_one();
                        } else if red_val[group_number] >= one() - scaled {
                            reduced = zero();
                        } else {
                            reduced = ld_f(scaled + red_val[group_number]) * 4.0;
                        }
                        reduced += ld_f(geo.group_len[group_number] as f64) - lane(AVG_COMP_Q31);
                    } else if red_val[0] >= one() - thr_e {
                        reduced = zero();
                    } else {
                        reduced = ld_f(thr_e + red_val[0]) * 4.0;
                    }
                    if reduced - en_ld > m[s] && a[s] != NO_AH {
                        reduced = if m[s] > neg_one() - en_ld {
                            (m[s] + en_ld).max(thr_ld)
                        } else {
                            thr_ld
                        };
                        a[s] = AH_ACTIVE;
                    }
                    if reduced < -0.5 {
                        reduced = neg_one();
                    }
                    reduced = reduced.max(lane(MIN_LDTHRESH));
                    t[s] = reduced;
                }
            }
            grp += geo.sfb_per_group;
        }
    }
    chaos
}

/// One channel's S2 inputs in the float lane.
pub struct S2ChannelInputF64<'a> {
    pub energy_lin: &'a [f64],
    pub energy_ld: &'a [f64],
    pub weighted_energy_ld: &'a [f64],
    pub threshold_ld: &'a [f64],
    pub form_factor_ld: &'a [f64],
    pub enfac_ld: &'a [f64],
    pub min_snr_ld: &'a [f64],
    pub spread: &'a [f64],
    pub geo: SfbGeometry<'a>,
}

/// Full S2 orchestration in the float lane.
#[derive(Debug, Default)]
pub struct AdaptResultF64 {
    pub threshold_ld: Vec<Vec<f64>>,
    pub threshold_pre_enfac: Vec<Vec<f64>>,
    pub thr_exp: Vec<Vec<f64>>,
    pub min_snr_ld: Vec<Vec<f64>>,
    pub spread: Vec<Vec<f64>>,
    pub ah_flag: Vec<Vec<u8>>,
    pub reduce: ReduceResultF64,
}

#[cfg(test)]
pub fn adapt_thresholds_vbr_f64(
    channels: &[S2ChannelInputF64<'_>],
    ms_mask: Option<&[i32]>,
    ats: &mut AtsElement,
) -> AdaptResultF64 {
    let mut out = AdaptResultF64::default();
    let mut scratch = S2ScratchF64::default();
    adapt_thresholds_vbr_f64_into(channels, ms_mask, ats, &mut out, &mut scratch);
    out
}

/// Step 3b in-place variant of [`adapt_thresholds_vbr_f64`]: refills `out`'s
/// lanes (capacity-reused). Identical arithmetic and order. Step 3 also
/// stack-allocates the small ref-view arrays (`geos`/`wvecs`/…, channels
/// ≤ 2) and pools the reduction scratch.
pub fn adapt_thresholds_vbr_f64_into(
    channels: &[S2ChannelInputF64<'_>],
    ms_mask: Option<&[i32]>,
    ats: &mut AtsElement,
    out: &mut AdaptResultF64,
    scratch: &mut S2ScratchF64,
) {
    let nch = channels.len();
    out.thr_exp.resize_with(nch, Vec::new);
    out.thr_exp.truncate(nch);
    for (i, ch) in channels.iter().enumerate() {
        calc_thresh_exp_f64_into(ch.threshold_ld, &ch.geo, &mut out.thr_exp[i]);
    }
    out.min_snr_ld.resize_with(nch, Vec::new);
    out.min_snr_ld.truncate(nch);
    for (i, ch) in channels.iter().enumerate() {
        out.min_snr_ld[i].clear();
        out.min_snr_ld[i].extend_from_slice(ch.min_snr_ld);
    }
    for (i, ch) in channels.iter().enumerate() {
        adapt_min_snr_f64(
            ch.energy_lin,
            ch.energy_ld,
            &mut out.min_snr_ld[i],
            &ch.geo,
            ats,
        );
    }
    out.spread.resize_with(nch, Vec::new);
    out.spread.truncate(nch);
    for (i, ch) in channels.iter().enumerate() {
        out.spread[i].clear();
        out.spread[i].extend_from_slice(ch.spread);
    }
    out.ah_flag.resize_with(nch, Vec::new);
    out.ah_flag.truncate(nch);
    for (i, ch) in channels.iter().enumerate() {
        #[cfg(test)]
        ah_probe::set_channel(i);
        init_avoid_hole_flag_mono_f64_into(
            ch.energy_lin,
            ch.energy_ld,
            &mut out.min_snr_ld[i],
            &mut out.spread[i],
            &ch.geo,
            ats,
            &mut out.ah_flag[i],
        );
    }
    if nch == 2 {
        let (first, rest) = out.min_snr_ld.split_at_mut(1);
        let (spread_first, spread_rest) = out.spread.split_at_mut(1);
        let (c0, c1) = (&channels[0], &channels[1]);
        let mut work = StereoWorkF64 {
            energy_lin_m: c0.energy_lin,
            energy_ld_m: c0.energy_ld,
            min_snr_m: &mut first[0],
            spread_m: &mut spread_first[0],
            energy_lin_s: c1.energy_lin,
            energy_ld_s: c1.energy_ld,
            min_snr_s: &mut rest[0],
            spread_s: &mut spread_rest[0],
            geo_m: SfbGeometry {
                offsets: c0.geo.offsets,
                group_len: c0.geo.group_len,
                sfb_cnt: c0.geo.sfb_cnt,
                sfb_per_group: c0.geo.sfb_per_group,
                max_sfb_per_group: c0.geo.max_sfb_per_group,
                seq: c0.geo.seq,
            },
            ms_mask: ms_mask.expect("stereo needs ms_mask"),
        };
        init_avoid_hole_flag_ms_f64(&mut work);
    }
    out.threshold_ld.resize_with(nch, Vec::new);
    out.threshold_ld.truncate(nch);
    for (i, ch) in channels.iter().enumerate() {
        out.threshold_ld[i].clear();
        out.threshold_ld[i].extend_from_slice(ch.threshold_ld);
    }
    // Step 3: stack ref-views (nch ≤ 2; slots past `nch` are inert
    // dummies never read past `..nch`).
    debug_assert!(nch == 1 || nch == 2);
    let dummy_geo = SfbGeometry {
        offsets: &[],
        group_len: &[],
        sfb_cnt: 0,
        sfb_per_group: 0,
        max_sfb_per_group: 0,
        seq: 0,
    };
    let mut geos = [dummy_geo, dummy_geo];
    let mut seqs_short = [false; 2];
    let mut wvecs: [&[f64]; 2] = [&[], &[]];
    let mut evecs: [&[f64]; 2] = [&[], &[]];
    let mut lvecs: [&[f64]; 2] = [&[], &[]];
    let mut fvecs: [&[f64]; 2] = [&[], &[]];
    for i in 0..nch {
        let ch = &channels[i];
        geos[i] = SfbGeometry {
            offsets: ch.geo.offsets,
            group_len: ch.geo.group_len,
            sfb_cnt: ch.geo.sfb_cnt,
            sfb_per_group: ch.geo.sfb_per_group,
            max_sfb_per_group: ch.geo.max_sfb_per_group,
            seq: ch.geo.seq,
        };
        seqs_short[i] = ch.geo.is_short();
        wvecs[i] = ch.weighted_energy_ld;
        evecs[i] = ch.energy_lin;
        lvecs[i] = ch.energy_ld;
        fvecs[i] = ch.form_factor_ld;
    }
    let seq0_short = channels[0].geo.is_short();
    let mut dummy0: [f64; 0] = [];
    let mut dummy1: [f64; 0] = [];
    let mut trefs: [&mut [f64]; 2] = [&mut dummy0[..], &mut dummy1[..]];
    for (slot, lane) in trefs.iter_mut().zip(out.threshold_ld.iter_mut()) {
        *slot = lane.as_mut_slice();
    }
    out.reduce.chaos_measure = reduce_thresholds_vbr_f64_into(
        &wvecs[..nch],
        &mut trefs[..nch],
        &out.thr_exp,
        &out.min_snr_ld,
        &evecs[..nch],
        &lvecs[..nch],
        &fvecs[..nch],
        &geos[..nch],
        &seqs_short[..nch],
        seq0_short,
        &mut out.ah_flag,
        ats,
        &mut out.reduce.red_val,
        scratch,
    );
    out.threshold_pre_enfac.resize_with(nch, Vec::new);
    out.threshold_pre_enfac.truncate(nch);
    for i in 0..nch {
        out.threshold_pre_enfac[i].clear();
        out.threshold_pre_enfac[i].extend_from_slice(&out.threshold_ld[i]);
    }
    for (i, ch) in channels.iter().enumerate() {
        let mut grp = 0;
        while grp < ch.geo.sfb_cnt {
            for sfb in 0..ch.geo.max_sfb_per_group {
                let s = grp + sfb;
                out.threshold_ld[i][s] += ch.enfac_ld[s];
            }
            grp += ch.geo.sfb_per_group;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::aac_enc::testdata;
    use crate::aac_enc::threshold_vbr::{
        adapt_min_snr, adapt_thresholds_vbr, calc_chaos_measure, calc_thresh_exp,
        init_avoid_hole_flag_mono, S2ChannelInput,
    };

    /// Same committed S2 corpus as `threshold_vbr::tests::S2_CASES`.
    const S2_CASES: [(&str, u32); 19] = [
        ("silence-stereo", 5),
        ("sine-stereo", 1),
        ("sine-stereo", 5),
        ("onset-stereo", 22),
        ("onset-stereo", 23),
        ("onset-stereo", 24),
        ("onset-stereo", 25),
        ("onset-stereo", 26),
        ("stepdown-stereo", 2),
        ("click-mono", 11),
        ("impulse-mono", 5),
        ("edge-mono", 4),
        ("multitone-stereo", 1),
        ("sweep-stereo", 10),
        ("noise-mono", 5),
        ("tonal-noise-stereo", 5),
        ("quiet-sine-stereo", 5),
        ("sine-stereo-44100", 5),
        ("onset-stereo-44100", 22),
    ];

    fn to_lane(v: &[i32]) -> Vec<f64> {
        v.iter().map(|&x| x as f64 / TWO31).collect()
    }

    struct LaneVecs {
        senl: Vec<f64>,
        penld: Vec<f64>,
        wenld: Vec<f64>,
        wthld: Vec<f64>,
        ff: Vec<f64>,
        enfac: Vec<f64>,
        minsnr0: Vec<f64>,
        spread0: Vec<f64>,
    }

    struct Case {
        q31: Vec<S2ChannelInput<'static>>,
        flt: Vec<S2ChannelInputF64<'static>>,
        ms_mask: Option<Vec<i32>>,
        s2: &'static testdata::S2Frame,
        name: &'static str,
        frame: u32,
    }

    fn case(name: &'static str, frame: u32) -> Case {
        let s1: &'static testdata::S1Frame = Box::leak(Box::new(testdata::load_s1(name, frame)));
        let s2: &'static testdata::S2Frame = Box::leak(Box::new(testdata::load_s2(name, frame)));
        let lv: &'static Vec<LaneVecs> = Box::leak(Box::new(
            s1.ch
                .iter()
                .zip(s2.ch.iter())
                .map(|(c1, c2)| LaneVecs {
                    senl: to_lane(&c1.senl),
                    penld: to_lane(&c1.penld),
                    wenld: to_lane(&c1.wenld),
                    wthld: to_lane(&c1.wthld),
                    ff: to_lane(&c1.ff),
                    enfac: to_lane(&c1.enfac),
                    minsnr0: to_lane(&c2.minsnr0),
                    spread0: to_lane(&c2.spread0),
                })
                .collect::<Vec<_>>(),
        ));
        let mut q31 = Vec::new();
        let mut flt = Vec::new();
        for (c, (c1, c2)) in s1.ch.iter().zip(s2.ch.iter()).enumerate() {
            let l = &lv[c];
            let geo = SfbGeometry {
                offsets: &c1.offsets,
                group_len: &c2.group_len,
                sfb_cnt: c1.geo_cnt,
                sfb_per_group: c1.geo_per,
                max_sfb_per_group: c1.geo_max,
                seq: c1.geo_seq,
            };
            q31.push(S2ChannelInput {
                energy_lin: &c1.senl,
                energy_ld: &c1.penld,
                weighted_energy_ld: &c1.wenld,
                threshold_ld: &c1.wthld,
                form_factor_ld: &c1.ff,
                enfac_ld: &c1.enfac,
                min_snr_ld: &c2.minsnr0,
                spread: &c2.spread0,
                geo: SfbGeometry {
                    offsets: &c1.offsets,
                    group_len: &c2.group_len,
                    sfb_cnt: c1.geo_cnt,
                    sfb_per_group: c1.geo_per,
                    max_sfb_per_group: c1.geo_max,
                    seq: c1.geo_seq,
                },
            });
            flt.push(S2ChannelInputF64 {
                energy_lin: &l.senl,
                energy_ld: &l.penld,
                weighted_energy_ld: &l.wenld,
                threshold_ld: &l.wthld,
                form_factor_ld: &l.ff,
                enfac_ld: &l.enfac,
                min_snr_ld: &l.minsnr0,
                spread: &l.spread0,
                geo,
            });
        }
        let ms_mask = s1.msd.as_ref().map(|(_, m)| m.clone());
        Case {
            q31,
            flt,
            ms_mask,
            s2,
            name,
            frame,
        }
    }


    /// Whether the Q31 law takes its `accu == 0` sentinel branch: every active
    /// band's `energy_lin >> 6` truncates to zero. The f64 lane has no shift, so
    /// it computes the true (tiny) average instead of the `-1.0` sentinel. This
    /// is the one *explained* divergence source in `adaptMinSnr`, so the tests
    /// split on it rather than widening one tolerance over both.
    fn q31_avg_accumulator_is_zero(energy_lin: &[i32], geo: &SfbGeometry<'_>) -> bool {
        let mut accu: i32 = 0;
        let mut grp = 0;
        while grp < geo.sfb_cnt {
            for sfb in 0..geo.max_sfb_per_group {
                accu = accu.wrapping_add(energy_lin[grp + sfb] >> 6);
            }
            grp += geo.sfb_per_group;
        }
        accu == 0
    }

    fn abs_worst(got: &[f64], want_lane: &[f64]) -> (f64, usize) {
        let mut worst = 0.0f64;
        let mut idx = 0usize;
        for (i, (&g, &w)) in got.iter().zip(want_lane.iter()).enumerate() {
            let d = (g - w).abs();
            if d > worst {
                worst = d;
                idx = i;
            }
        }
        (worst, idx)
    }

    /// Law 1 -- `calcThreshExp`. R3 site 1: the float lane uses the exact
    /// inverse-Ld while the Q31 lane uses the table, so agreement is bounded
    /// by the table's own error. Measured and pinned, not assumed.
    #[test]
    fn thresh_exp_f64_declares_its_agreement() {
        let mut worst = 0.0f64;
        let mut tag = String::new();
        let mut n = 0usize;
        for (name, f) in S2_CASES {
            let c = case(name, f);
            for (ch, (q, fq)) in c.q31.iter().zip(c.flt.iter()).enumerate() {
                let got_q = calc_thresh_exp(q.threshold_ld, &q.geo);
                let got_f = calc_thresh_exp_f64(fq.threshold_ld, &fq.geo);
                let (w, idx) = abs_worst(&got_f, &to_lane(&got_q));
                n += 1;
                if w > worst {
                    worst = w;
                    tag = format!("{name} f{f} ch{ch} b{idx}");
                }
            }
        }
        println!("thresh_exp f64 vs q31: worst lane delta = {worst:.6e} ({tag}, {n} ch-frames)");
        assert!(n >= 19, "population too small");
        assert!(worst <= 0.02, "thresh_exp envelope widened: {worst:.6e} ({tag})");
    }

    /// Fraction of bands agreeing within `quantum`, plus the worst value.
    fn agreement(got: &[f64], want_lane: &[f64], quantum: f64) -> (f64, usize, usize) {
        let mut within = 0usize;
        let mut worst = 0.0f64;
        for (&g, &w) in got.iter().zip(want_lane.iter()) {
            let d = (g - w).abs();
            if d <= quantum {
                within += 1;
            }
            if d > worst {
                worst = d;
            }
        }
        (worst, within, got.len())
    }

    /// Law 2 -- `adaptMinSnr`.
    ///
    /// Gated on the distribution rather than one wide tolerance. Two declared
    /// mechanisms move a minority of bands beyond the Ld quantum:
    /// (M1) Q31's `energy >> 6` truncates near-silent band energies to exactly
    /// zero, so the Q31 law takes its `accu == 0` -> `-1.0` sentinel while the
    /// exact lane computes the true average;
    /// (M2) the coarse Q31 inverse-Ld table. Both are the divergences
    /// P2.5a-1 measured; neither is a transcription slack, so the bulk must
    /// stay at the quantum and the tail is bounded and named.
    #[test]
    fn min_snr_f64_declares_its_agreement() {
        let (mut worst, mut within, mut total) = (0.0f64, 0usize, 0usize);
        let (mut w_ns, mut n_ns, mut t_ns) = (0.0f64, 0usize, 0usize);
        let (mut w_s, mut n_s, mut t_s) = (0.0f64, 0usize, 0usize);
        let mut sentinel_cases = 0usize;
        let mut cases = 0usize;
        for (name, f) in S2_CASES {
            let c = case(name, f);
            let ats = AtsElement::new(0);
            for (q, fq) in c.q31.iter().zip(c.flt.iter()) {
                let mut ms_q = q.min_snr_ld.to_vec();
                let mut ms_f = fq.min_snr_ld.to_vec();
                adapt_min_snr(q.energy_lin, q.energy_ld, &mut ms_q, &q.geo, &ats);
                adapt_min_snr_f64(fq.energy_lin, fq.energy_ld, &mut ms_f, &fq.geo, &ats);
                let (w, n_in, n) = agreement(&ms_f, &to_lane(&ms_q), 1e-6);
                worst = worst.max(w);
                within += n_in;
                total += n;
                cases += 1;
                if q31_avg_accumulator_is_zero(q.energy_lin, &q.geo) {
                    sentinel_cases += 1;
                    w_s = w_s.max(w);
                    n_s += n_in;
                    t_s += n;
                } else {
                    w_ns = w_ns.max(w);
                    n_ns += n_in;
                    t_ns += n;
                }
            }
        }
        let pct = 100.0 * within as f64 / total as f64;
        println!(
            "min_snr f64 vs q31: overall {within}/{total} within 1e-6 ({pct:.2}%), \
             worst {worst:.6e}; non-sentinel {n_ns}/{t_ns} within 1e-6 \
             worst {w_ns:.6e}; sentinel {n_s}/{t_s} within 1e-6 worst {w_s:.6e} \
             ({sentinel_cases}/{cases} channels take the Q31 accu==0 branch)"
        );
        assert!(total > 500, "population too small: {total}");
        assert!(t_ns > 500 && t_s > 100, "split too small: {t_ns}/{t_s}");
        assert!(
            100.0 * n_ns as f64 / t_ns as f64 >= 99.5,
            "min_snr non-sentinel bulk fell to {:.2}%",
            100.0 * n_ns as f64 / t_ns as f64
        );
        assert!(w_ns <= 1e-3, "min_snr non-sentinel worst widened {w_ns:.6e}");
        assert!(w_s <= 0.5, "min_snr sentinel worst widened {w_s:.6e}");
    }

    /// Law 3 -- avoid-hole mono core: spread scaling, peak/valley minSnr
    /// adaptation and the AH classification flags.
    ///
    /// The peak/valley stage compares `(en_m1 >> 1) + (en_p1 >> 1)` against the
    /// band energy, so it inherits the same Q31 zero-truncation mechanism as
    /// Law 2 on near-silent bands: a truncated average is 0 in Q31 and
    /// non-zero in the exact lane, which flips the valley branch and can flip
    /// the AH classification. Gated on distribution + a declared flag budget.
    #[test]
    fn avoid_hole_f64_declares_its_agreement() {
        let (mut worst, mut within, mut total) = (0.0f64, 0usize, 0usize);
        let (mut w_ns, mut n_ns, mut t_ns) = (0.0f64, 0usize, 0usize);
        let mut spoiled = 0.0f64;
        let mut flag_mismatch = 0usize;
        let mut flag_total = 0usize;
        let mut tag = String::new();
        for (name, f) in S2_CASES {
            let c = case(name, f);
            let ats = AtsElement::new(0);
            for (ch, (q, fq)) in c.q31.iter().zip(c.flt.iter()).enumerate() {
                let mut ms_q = q.min_snr_ld.to_vec();
                let mut ms_f = fq.min_snr_ld.to_vec();
                adapt_min_snr(q.energy_lin, q.energy_ld, &mut ms_q, &q.geo, &ats);
                adapt_min_snr_f64(fq.energy_lin, fq.energy_ld, &mut ms_f, &fq.geo, &ats);
                let mut sp_q = q.spread.to_vec();
                let mut sp_f = fq.spread.to_vec();
                let ah_q = init_avoid_hole_flag_mono(
                    q.energy_lin, q.energy_ld, &mut ms_q, &mut sp_q, &q.geo, &ats,
                );
                let ah_f = init_avoid_hole_flag_mono_f64(
                    fq.energy_lin, fq.energy_ld, &mut ms_f, &mut sp_f, &fq.geo, &ats,
                );
                let (w, n_in, n) = agreement(&ms_f, &to_lane(&ms_q), 1e-6);
                let (ws, _, _) = agreement(&sp_f, &to_lane(&sp_q), 1e-6);
                worst = worst.max(w);
                spoiled = spoiled.max(ws);
                within += n_in;
                total += n;
                if !q31_avg_accumulator_is_zero(q.energy_lin, &q.geo) {
                    w_ns = w_ns.max(w);
                    n_ns += n_in;
                    t_ns += n;
                }
                for (i, (&a, &b)) in ah_f.iter().zip(ah_q.iter()).enumerate() {
                    flag_total += 1;
                    if a != b {
                        flag_mismatch += 1;
                        if tag.is_empty() {
                            tag = format!("{name} f{f} ch{ch} b{i} q31={b} f64={a}");
                        }
                    }
                }
            }
        }
        let pct = 100.0 * within as f64 / total as f64;
        let fpct = 100.0 * flag_mismatch as f64 / flag_total as f64;
        println!(
            "avoid_hole f64 vs q31: {within}/{total} bands within 1e-6 ({pct:.2}%), \
             worst {worst:.6e}, spread worst {spoiled:.6e}, AH flags \
             {flag_mismatch}/{flag_total} differ ({fpct:.3}%) ({tag})"
        );
        assert!(total > 500, "population too small: {total}");
        assert!(worst <= 0.5, "avoid-hole minSnr worst widened {worst:.6e}");
        assert!(spoiled <= 1e-6, "avoid-hole spread widened {spoiled:.6e}");
        assert!(fpct <= 2.0, "AH flag classification drifted to {fpct:.3}%");
    }

    /// Law 4 -- chaos measure.
    #[test]
    fn chaos_f64_declares_its_agreement() {
        let mut worst = 0.0f64;
        let mut tag = String::new();
        let mut n = 0usize;
        for (name, f) in S2_CASES {
            let c = case(name, f);
            for (ch, (q, fq)) in c.q31.iter().zip(c.flt.iter()).enumerate() {
                let got_q = calc_chaos_measure(
                    q.energy_lin, q.energy_ld, q.threshold_ld, q.form_factor_ld, &q.geo,
                );
                let got_f = calc_chaos_measure_f64(
                    fq.energy_lin, fq.energy_ld, fq.threshold_ld, fq.form_factor_ld, &fq.geo,
                );
                let w = (got_f - lane(got_q)).abs();
                n += 1;
                if w > worst {
                    worst = w;
                    tag = format!("{name} f{f} ch{ch}");
                }
            }
        }
        println!("chaos f64 vs q31: worst lane delta = {worst:.6e} ({tag}, {n} ch-frames)");
        assert!(n >= 19, "population too small");
        assert!(worst <= 0.05, "chaos envelope widened: {worst:.6e} ({tag})");
    }

    /// Law 5 -- full S2 orchestration, plus the dual-path guarantee that the
    /// Q31 lane still reproduces the recorded oracle byte-for-byte.
    ///
    /// `THRV` is the most branch-coupled output: `minSnr` (Law 2/3 mechanisms)
    /// decides the `reduced - en_ld > m[s]` branch, and `thrExp`/`redVal` (R3
    /// sites, mechanism M2) set the value that branch selects. So the bulk is
    /// gated at the Ld quantum and the tail is bounded and attributed, rather
    /// than widened into one tolerance that would hide a real regression.
    #[test]
    fn adapt_f64_declares_its_agreement_against_the_oracle() {
        let (mut worst_thr, mut within_thr, mut total_thr) = (0.0f64, 0usize, 0usize);
        let (mut worst_snr, mut worst_spread, mut worst_chaos) = (0.0f64, 0.0f64, 0.0f64);
        let mut tag = String::new();
        for (name, f) in S2_CASES {
            let c = case(name, f);
            let mut ats_q = AtsElement::new(0);
            ats_q.chaos_measure_old = c.s2.chaos_pre;
            let mut ats_f = AtsElement::new(0);
            ats_f.chaos_measure_old = c.s2.chaos_pre;
            let rq = adapt_thresholds_vbr(&c.q31, c.ms_mask.as_deref(), &mut ats_q);
            let rf = adapt_thresholds_vbr_f64(&c.flt, c.ms_mask.as_deref(), &mut ats_f);
            // The Q31 lane must still reproduce the recorded oracle exactly.
            for (ch, ch2) in c.s2.ch.iter().enumerate() {
                assert_eq!(rq.threshold_ld[ch], ch2.thrv, "{name} f{f} ch{ch} oracle THRV");
                assert_eq!(rq.min_snr_ld[ch], ch2.minsnr1, "{name} f{f} ch{ch} oracle MINSNR1");
                assert_eq!(rq.spread[ch], ch2.spread1, "{name} f{f} ch{ch} oracle SPREAD1");
            }
            assert_eq!(ats_q.chaos_measure_old, c.s2.chaos_post, "{name} f{f} oracle chaos");
            for ch in 0..c.q31.len() {
                let want = to_lane(&rq.threshold_ld[ch]);
                let (w, n_in, n) = agreement(&rf.threshold_ld[ch], &want, 1e-6);
                if w > worst_thr {
                    worst_thr = w;
                    let idx = rf.threshold_ld[ch]
                        .iter()
                        .zip(want.iter())
                        .enumerate()
                        .max_by(|a, b| {
                            (a.1 .0 - a.1 .1)
                                .abs()
                                .partial_cmp(&(b.1 .0 - b.1 .1).abs())
                                .unwrap()
                        })
                        .map(|(i, _)| i)
                        .unwrap_or(0);
                    tag = format!("{name} f{f} ch{ch} b{idx}");
                }
                within_thr += n_in;
                total_thr += n;
                worst_snr = worst_snr
                    .max(agreement(&rf.min_snr_ld[ch], &to_lane(&rq.min_snr_ld[ch]), 1e-6).0);
                worst_spread =
                    worst_spread.max(agreement(&rf.spread[ch], &to_lane(&rq.spread[ch]), 1e-6).0);
            }
            worst_chaos = worst_chaos
                .max((rf.reduce.chaos_measure - lane(rq.reduce.chaos_measure)).abs());
        }
        let pct = 100.0 * within_thr as f64 / total_thr as f64;
        println!(
            "adapt f64 vs q31: THRV {within_thr}/{total_thr} bands within 1e-6 ({pct:.2}%), \
             worst {worst_thr:.6e} ({tag}); MINSNR1 worst {worst_snr:.6e}, SPREAD1 worst \
             {worst_spread:.6e}, chaos worst {worst_chaos:.6e}"
        );
        assert!(total_thr > 500, "population too small: {total_thr}");
        assert!(pct >= 92.0, "THRV bulk agreement fell to {pct:.2}%");
        assert!(worst_thr <= 0.5, "THRV worst widened {worst_thr:.6e} ({tag})");
        assert!(worst_spread <= 1e-6, "SPREAD1 widened {worst_spread:.6e}");
        assert!(worst_chaos <= 0.05, "chaos widened {worst_chaos:.6e}");
    }
}
