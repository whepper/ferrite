//! Ferrite: part of a Third-Party Modified Version of the Fraunhofer FDK AAC
//! Codec Library for Android. Modifications and Rust implementation copyright
//! © 2025–2026 Jeroen Steenvoorde. Modification notice date: 2026-10-26.
//! Package: ferrite-aac (package license FDK-AAC); see rust/NOTICE for the full license text.
//!
//! Phase 2 **P2.5a-4**: native `f64` perceptual entropy (S1) and weighting.
//!
//! A parallel float definition of every law in [`super::pe`]. The Q31 module is
//! **not touched** — it keeps its integer path and its pins — so this is the R3
//! dual path in its structural form: the two lanes exist side by side and the
//! Q31 arm stays byte-identical by construction.
//!
//! ## The one lane convention
//!
//! As established in [`super::threshold_vbr_f64`]: every `f64` holds the same
//! number as its Q31 counterpart divided by `2^31`, `lane(q) = q / 2^31`. The
//! two primitive tables carry over unchanged:
//!
//! | Q31 | lane |
//! |---|---|
//! | `fmult(a, b) = (a*b) >> 31` | `a * b` |
//! | `fmult_div2(a, b) = (a*b) >> 32` | `a * b / 2` |
//! | `a >> k` | `a / 2^k` |
//! | `calc_ld_data(x)` | `ld_f(x)` |
//! | `calc_inv_ld_data(ld)` (negative branch) | `inv_ld_f(ld)` |
//!
//! ## The three quantities that are *not* Q31 lanes
//!
//! S1 mixes three integer domains with the Q31 fractions, and getting them
//! wrong is the whole risk of this conversion. Each is named explicitly below
//! and carries its own unit rule:
//!
//! 1. **Band line counts** (`nLines`, `nActiveLines`, `lines_sum`,
//!    `totalLines`, band `width`). Plain counts. The lane value is the count
//!    itself, *not* `count / 2^31`.
//! 2. **The PE line factor** `nLines << 23` (`line_pe.cpp:169`). A plain
//!    integer built from a plain count, so `fmult_div2(ratio, factor)` is
//!    `ratio · n · 2^22` in that same plain domain, and the trailing
//!    `>> 16` (`PE_CONSTPART_SHIFT`) turns the running sum into PE units.
//! 3. **`calc_ld_int(width)`** (`q31.rs:669`). `log2(width)/64` over the plain
//!    count `width`, so the exact law is `ld_f(width as f64)`. The Q31 form is
//!    a 193-entry table that returns `0` above index 192; band widths never
//!    reach that, and [`tests::corpus_band_widths_stay_inside_the_ld_int_table`]
//!    pins the bound so the substitution cannot silently leave its domain.
//!
//! ## Where the float lane deviates from C, by construction
//!
//! Three C approximations are replaced by their exact laws, exactly as P2.5a‑3
//! did for S2. None is a transcription slack:
//!
//! - `fLog2` (degree-10 Taylor) → `ld_f` (exact `log2`), in [`form_factor_f64`]
//!   and [`calc_weighting_f64`].
//! - `CalcInvLdData` (5-bit table) → `inv_ld_f` (exact `2^(64·ld)`), in
//!   [`calc_weighting_f64`].
//!
//! **`CalcInvLdData` in [`prepare_sfb_pe_f64`] is the single exception** and
//! keeps the Q31 table — see [`prepare_sfb_pe_f64`] and OD-39 ruling 1. It is
//! the one site in the float lane where the exact law is measurably worse,
//! because this law's output is a plain line count whose coarse resolution is
//! what the downstream gate comparison consumes.
//! - `sqrtFixp` (Newton via `invSqrtNorm2`) → exact `sqrt`, in
//!   [`form_factor_f64`].
//!
//! ## The one sign-branch fork, and why it is declared rather than smoothed
//!
//! `CalcInvLdData` is not one format (`q31.rs:439`): for `x > 0` it returns the
//! *plain* value, for `x < 0` the *Q31-encoded* one, and for `x == 0` the
//! `MAXVAL` "no data" sentinel. [`prepare_sfb_pe_f64`] is the only S1 site that
//! evaluates it on an argument of *either* sign, and its result is a plain line
//! count, so C's negative branch is implicitly scaled by `2^31` and then
//! silently clamps to the band width at the `fMin`. [`calc_weighting_f64`]'s
//! two sites always see a negative Ld (a band energy after `>> 1` / `>> 2`), so
//! there the Q31 form is Q31-encoded and `inv_ld_f` is the exact correspondence
//! — the same conclusion [`super::threshold_vbr_f64`] recorded.
//!
//! [`prepare_sfb_pe_f64`] therefore keeps the **table** law
//! (`min(width, CalcInvLdData(ld))`), which is what C evaluates, and the tests
//! pin its agreement band rather than measuring a divergence that the ruling
//! declined to accept.
//!
//! **Consumption status.** Wired into `StreamEncoder` on the `PsyEngineKind::Fpe`
//! arm by P2.5a-4b (OD-39 ruling 2); the Q31 arm keeps `super::pe` verbatim.

use super::ld_float::{inv_ld_f, ld_f, q31_of_ld_f, LD_SENTINEL_F};
use super::pe::AtsElement;

const TWO31: f64 = 2_147_483_648.0;

/// `LD_DATA_SHIFT` (`pe.rs` via `line_pe.cpp`): the Ld unit is `log2/64`.
const FORM_FAC_DIV: f64 = 64.0;

/// `PE_CONSTPART_SHIFT` (`line_pe.cpp:118`): the trailing `>> 16` on the PE
/// running sums (`FRACT_BITS`).
const PE_CONSTPART_SHIFT_DIV: f64 = 65_536.0;

/// `LINE_PE_FACTOR_SHIFT` (`line_pe.cpp:169`): `nLines << 23`.
const FACTOR_SHIFT_MUL: f64 = 8_388_608.0;

/// Lane value of a Q31 integer: the same real number, `q / 2^31`.
#[inline]
fn lane(q: i32) -> f64 {
    q as f64 / TWO31
}

/// Lane value back to Q31, rounding to nearest and saturating. Used only for
/// the fields that stay Q31 in the shared [`AtsElement`] contract
/// (`chaos_measure_en_fac`, which is a fraction, not an Ld), so the float lane
/// and the Q31 lane keep one element representation.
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

/// `sfbFormFactor` scale compensation (`line_pe.cpp:126-127`), `0x0C000000`.
const FORM_FAC_SCALE_LANE: f64 = 0.09375;
/// `C1 = log(8)/log(2)` in Ld units (`line_pe.cpp:109-113`), `0x06000000`.
const C1_LD_LANE: f64 = 0.046_875;
/// `C2 = log(2.5)/log(2)` in Ld units, `0x02A4D3C3`.
const C2_LD_Q31: i32 = 0x02A4_D3C3;
/// `C3 = 1 - C2/C1`, a **double** literal `0.5593573`, `0x4799051F`.
const C3_LANE: f64 = 0.559_357_3;
/// `chaosMeasureEnFac` floor (`adj_thr.cpp:822-824`), `0.1875`.
const ENFAC_FLOOR_LANE: f64 = 0.187_5;
/// EnFac patch arm gate (`adj_thr.cpp:826-853`), `0.78125`.
const PATCH_ARM_LANE: f64 = 0.781_25;
/// 3/4-energy exponent gate, `0.8125`.
const PATCH_HI_LANE: f64 = 0.812_5;
/// 2/4-energy exponent gate, `0.796875`.
const PATCH_MID_LANE: f64 = 0.796_875;
/// Short-element EnFac state (`adj_thr.cpp:873-875`), `0.75`.
const SHORT_ENFAC_LANE: f64 = 0.75;

/// C's `CalcInvLdData` table, carried into the float lane as an `f64`.
///
/// The Q31 form is not one representation (`q31.rs:439`): the positive branch
/// returns the plain value, the negative branch the Q31-encoded one, and
/// `ld == 0` the `MAXVAL` "no data" sentinel. All of that is preserved verbatim
/// because OD-39 ruling 1 keeps this law intact for the `prepareSfbPe` line
/// estimate. The result is consumed as a plain line count, so the negative
/// branch saturates to the band-width clamp exactly as C does.
#[inline]
fn table_inv_ld_lane(ld: f64) -> f64 {
    super::q31::calc_inv_ld_data(q31_of_ld_f(ld)) as f64
}

/// `FDKaacEnc_CalcFormFactor` in the float lane: per-band `sum(sqrt(|x|))/64`
/// accumulated in real arithmetic, then `ld_f`.
///
/// `spectrum` is the post-TNS float spectrum in lane units (`x / 2^31` where
/// `x` is the Q31 sample). The Q31 original is `sum(sqrt_fixp(|q|) >> 6)` over
/// the band's Q31 integers followed by `CalcLdData`; with
/// `sqrt_fixp(q) = Q31(sqrt(q/2^31))` each term's lane value is
/// `sqrt(|x|)/64`, so the accumulation is the real sum and the single division
/// stands in for the per-term truncating shift.
///
/// Bands past `max_sfb_per_group` read [`LD_SENTINEL_F`], the float spelling of
/// C's `LD_NEG_ONE_Q31` (the `FL2FXCONST_DBL(-1.0f)` debugging sentinel). A
/// zero-energy band reads `ld_f(0)`, which is the same sentinel — mirroring
/// `CalcLdData(0)`.
#[cfg(test)]
pub fn form_factor_f64(
    spectrum: &[f64],
    offsets: &[i32],
    sfb_cnt: usize,
    sfb_per_group: usize,
    max_sfb_per_group: usize,
) -> Vec<f64> {
    debug_assert!(sfb_per_group > 0 && max_sfb_per_group <= sfb_per_group);
    debug_assert!(offsets.len() > sfb_cnt);
    let mut out = vec![0.0f64; sfb_cnt];
    let mut grp = 0;
    while grp < sfb_cnt {
        for sfb in 0..max_sfb_per_group {
            let start = offsets[grp + sfb] as usize;
            let stop = offsets[grp + sfb + 1] as usize;
            let acc: f64 = spectrum[start..stop].iter().map(|x| x.abs().sqrt()).sum();
            out[grp + sfb] = ld_f(acc / FORM_FAC_DIV);
        }
        for sfb in max_sfb_per_group..sfb_per_group {
            out[grp + sfb] = LD_SENTINEL_F;
        }
        grp += sfb_per_group;
    }
    out
}

/// Step 3a in-place variant of [`form_factor_f64`]: fills `out` via
/// `clear` + `resize` + the identical accumulation loop, so the per-frame
/// `vec![0.0; sfb_cnt]` allocation disappears. Bit-identical by construction
/// (same reads, same writes, same order).
pub fn form_factor_f64_into(
    spectrum: &[f64],
    offsets: &[i32],
    sfb_cnt: usize,
    sfb_per_group: usize,
    max_sfb_per_group: usize,
    out: &mut Vec<f64>,
) {
    debug_assert!(sfb_per_group > 0 && max_sfb_per_group <= sfb_per_group);
    debug_assert!(offsets.len() > sfb_cnt);
    out.clear();
    out.resize(sfb_cnt, 0.0f64);
    let mut grp = 0;
    while grp < sfb_cnt {
        for sfb in 0..max_sfb_per_group {
            let start = offsets[grp + sfb] as usize;
            let stop = offsets[grp + sfb + 1] as usize;
            let acc: f64 = spectrum[start..stop].iter().map(|x| x.abs().sqrt()).sum();
            out[grp + sfb] = ld_f(acc / FORM_FAC_DIV);
        }
        for sfb in max_sfb_per_group..sfb_per_group {
            out[grp + sfb] = LD_SENTINEL_F;
        }
        grp += sfb_per_group;
    }
}

/// `FDKaacEnc_prepareSfbPe` in the float lane. Returns **plain line counts**,
/// not lanes — see the module docs on the three non-Q31 domains.
///
/// **This is the one sanctioned table hybrid in the float lane** (OD-39 ruling 1).
/// The estimate keeps C's `CalcInvLdData` table instead of the exact
/// [`inv_ld_f`], because this quantity is the single place where the exact law
/// is *worse*:
///
/// - Its result is a plain line count clamped to the band width, so the table's
///   coarse resolution is not lost information — C's negative-`ld` branch even
///   saturates to the clamp by construction.
/// - The count feeds `chaosMeasureEnFac = lines_sum / totalLines`, whose
///   resolution is one line out of the window total, and the flatness-patch
///   exponent gates are comparisons on that ratio.
/// - The exact law's extra precision therefore flips those gates on noise-like
///   material: measured on the committed corpus, replacing the table here moved
///   `tonal-noise-stereo` by **+17.9 %** bitrate and the corpus by **+5.8 %**,
///   outside the P2.5 acceptance band, while changing nothing elsewhere (see
///   P2.5a-4b verification). With the table retained the corpus sits at −0.5 %.
///
/// Every other float-lane site uses the exact `fLog2`/`CalcInvLdData`
/// replacements; only this estimate stays table-accurate.
#[cfg(test)]
pub fn prepare_sfb_pe_f64(
    energy_ld: &[f64],
    threshold_ld: &[f64],
    form_factor_ld: &[f64],
    offsets: &[i32],
    sfb_cnt: usize,
    sfb_per_group: usize,
    max_sfb_per_group: usize,
) -> Vec<f64> {
    let mut n_lines = vec![0.0f64; sfb_cnt];
    prepare_sfb_pe_f64_into(
        energy_ld,
        threshold_ld,
        form_factor_ld,
        offsets,
        sfb_cnt,
        sfb_per_group,
        max_sfb_per_group,
        &mut n_lines,
    );
    n_lines
}

/// Step 3b in-place variant of [`prepare_sfb_pe_f64`].
#[allow(clippy::too_many_arguments)]
pub fn prepare_sfb_pe_f64_into(
    energy_ld: &[f64],
    threshold_ld: &[f64],
    form_factor_ld: &[f64],
    offsets: &[i32],
    sfb_cnt: usize,
    sfb_per_group: usize,
    max_sfb_per_group: usize,
    n_lines: &mut Vec<f64>,
) {
    n_lines.clear();
    n_lines.resize(sfb_cnt, 0.0f64);
    let mut grp = 0;
    while grp < sfb_cnt {
        for sfb in 0..max_sfb_per_group {
            let s = grp + sfb;
            if energy_ld[s] > threshold_ld[s] {
                let width = (offsets[s + 1] - offsets[s]) as f64;
                let avg = ((-energy_ld[s]) / 2.0 + ld_f(width) / 2.0) / 2.0;
                let est = table_inv_ld_lane(form_factor_ld[s] + FORM_FAC_SCALE_LANE + avg);
                n_lines[s] = width.min(est);
            } else {
                n_lines[s] = 0.0;
            }
        }
        grp += sfb_per_group;
    }
}

/// One channel's `calcSfbPe` output in the float lane. `sfb_pe`,
/// `sfb_const_part` and `sfb_n_active_lines` are plain-domain values (the
/// trailing `>> 16` has already been applied to the sums), matching the Q31
/// struct's units band for band.
#[derive(Debug, Clone, Default)]
pub struct PeChannelDataF64 {
    pub sfb_n_lines: Vec<f64>,
    pub sfb_pe: Vec<f64>,
    pub sfb_const_part: Vec<f64>,
    pub sfb_n_active_lines: Vec<f64>,
    pub pe: f64,
    pub const_part: f64,
    pub n_active_lines: f64,
}

/// `FDKaacEnc_calcSfbPe` in the float lane.
///
/// The mixed domain is handled explicitly: `ratio` is a Q31 Ld lane, but
/// `factor = n << 23` is a plain integer built from a plain count, so
/// `fmult_div2(ratio, factor)` is `ratio · n · 2^22` and the band sums are
/// divided by `2^16` once at the end. `fmult_i(C3, n)` is a rounded
/// fractional-times-integer, i.e. `round(C3 · n)` in the plain count domain.
///
/// The `is_book`/`is_scale` branch is C's dead store (`line_pe.cpp:209-220`):
/// the intensity provisions are unconditionally overwritten with zeros, so
/// those bands contribute exactly 0 here too. The vectors are accepted so the
/// caller contract matches [`super::pe::calc_sfb_pe`].
#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub fn calc_sfb_pe_f64(
    n_lines: &[f64],
    weighted_energy_ld: &[f64],
    threshold_ld: &[f64],
    sfb_cnt: usize,
    sfb_per_group: usize,
    max_sfb_per_group: usize,
    is_book: &[i32],
    is_scale: &[i32],
) -> PeChannelDataF64 {
    let mut out = PeChannelDataF64::default();
    calc_sfb_pe_f64_into(
        n_lines,
        weighted_energy_ld,
        threshold_ld,
        sfb_cnt,
        sfb_per_group,
        max_sfb_per_group,
        is_book,
        is_scale,
        &mut out,
    );
    out
}

/// Step 3b in-place variant of [`calc_sfb_pe_f64`]: refills `out`'s lanes
/// (`clear` + `resize`; identical initial zeros, identical writes).
#[allow(clippy::too_many_arguments)]
pub fn calc_sfb_pe_f64_into(
    n_lines: &[f64],
    weighted_energy_ld: &[f64],
    threshold_ld: &[f64],
    sfb_cnt: usize,
    sfb_per_group: usize,
    max_sfb_per_group: usize,
    is_book: &[i32],
    is_scale: &[i32],
    out: &mut PeChannelDataF64,
) {
    let sfb_pe = &mut out.sfb_pe;
    let sfb_const = &mut out.sfb_const_part;
    let sfb_nact = &mut out.sfb_n_active_lines;
    sfb_pe.clear();
    sfb_pe.resize(sfb_cnt, 0.0f64);
    sfb_const.clear();
    sfb_const.resize(sfb_cnt, 0.0f64);
    sfb_nact.clear();
    sfb_nact.resize(sfb_cnt, 0.0f64);
    out.sfb_n_lines.clear();
    out.sfb_n_lines.extend_from_slice(n_lines);
    let mut pe: f64 = 0.0;
    let mut const_part: f64 = 0.0;
    let mut n_active: f64 = 0.0;
    let c2_lane = lane(C2_LD_Q31);
    let mut grp = 0;
    while grp < sfb_cnt {
        for sfb in 0..max_sfb_per_group {
            let s = grp + sfb;
            let mut tmp_pe = 0.0f64;
            let mut tmp_const = 0.0f64;
            let mut tmp_nact = 0.0f64;
            if weighted_energy_ld[s] > threshold_ld[s] {
                let ratio = weighted_energy_ld[s] - threshold_ld[s];
                let n = n_lines[s];
                let factor = n * FACTOR_SHIFT_MUL;
                if ratio >= C1_LD_LANE {
                    tmp_pe = ratio * factor / 2.0;
                    tmp_const = weighted_energy_ld[s] * factor / 2.0;
                    tmp_nact = n;
                } else {
                    tmp_pe = (c2_lane + C3_LANE * ratio) * factor / 2.0;
                    tmp_const = (c2_lane + C3_LANE * weighted_energy_ld[s]) * factor / 2.0;
                    tmp_nact = (C3_LANE * n).round();
                }
            } else if is_book[s] != 0 {
                let _ = is_scale[s];
            }
            sfb_pe[s] = tmp_pe;
            sfb_const[s] = tmp_const;
            sfb_nact[s] = tmp_nact;
            pe += tmp_pe;
            const_part += tmp_const;
            n_active += tmp_nact;
        }
        grp += sfb_per_group;
    }
    out.pe = pe / PE_CONSTPART_SHIFT_DIV;
    out.const_part = const_part / PE_CONSTPART_SHIFT_DIV;
    out.n_active_lines = n_active;
}

/// One channel's [`calc_weighting_f64`] input.
pub struct WeightingInputF64<'a> {
    pub n_lines: &'a [f64],
    pub energy_linear: &'a [f64],
    pub energy_ld: &'a [f64],
    pub offsets: &'a [i32],
    pub sfb_cnt: usize,
    pub sfb_per_group: usize,
    pub max_sfb_per_group: usize,
    pub short_block: bool,
}

/// `FDKaacEnc_calcWeighting` in the float lane: spectral-flatness energy factor
/// (`sfbEnFacLd`) per band. Output is lane Ld (non-positive).
///
/// Both `CalcInvLdData` sites see a negative Ld (`energy_ld >> 1` and
/// `>> 2`), so the Q31 form is Q31-encoded and `inv_ld_f` is the exact
/// correspondence with no rescale. `lines_sum`/`totalLines` are plain counts,
/// so `fdiv_norm`'s Q31 ratio is the real `lines_sum / totalLines` in lane
/// units. State evolves in `ats` exactly like the C `ATS_ELEMENT`, written back
/// through [`unlane`] so the shared element keeps its Q31 contract.
#[cfg(test)]
pub fn calc_weighting_f64(
    channels: &[WeightingInputF64<'_>],
    ms_mask: &[i32],
    ats: &mut AtsElement,
) -> Vec<Vec<f64>> {
    let mut enfac: Vec<Vec<f64>> = Vec::new();
    calc_weighting_f64_into(channels, ms_mask, ats, &mut enfac);
    enfac
}

/// Step 3b in-place variant of [`calc_weighting_f64`]: refills `out`
/// (`resize_with` + per-channel `clear` + `resize`, identical zeros).
pub fn calc_weighting_f64_into(
    channels: &[WeightingInputF64<'_>],
    ms_mask: &[i32],
    ats: &mut AtsElement,
    enfac: &mut Vec<Vec<f64>>,
) {
    let nch = channels.len();
    debug_assert!(nch == 1 || nch == 2);
    if nch == 2 {
        debug_assert!(ms_mask.len() >= channels[0].sfb_cnt);
    }
    enfac.resize_with(nch, Vec::new);
    enfac.truncate(nch);
    for (i, ch) in channels.iter().enumerate() {
        enfac[i].clear();
        enfac[i].resize(ch.sfb_cnt, 0.0f64);
    }
    let no_short = channels.iter().all(|ch| !ch.short_block);
    let mut exe_patch_m = 0;
    for (ci, ch) in channels.iter().enumerate() {
        if !no_short {
            ats.chaos_measure_en_fac[ci] = unlane(SHORT_ENFAC_LANE);
            ats.last_enfac_patch[ci] = 1;
            continue;
        }
        let mut lines_sum: f64 = 0.0;
        let mut nrg_total: f64 = 0.0;
        let mut sum12: f64 = 0.0;
        let mut sum14: f64 = 0.0;
        let mut sum34: f64 = 0.0;
        let mut grp = 0;
        while grp < ch.sfb_cnt {
            for sfb in 0..ch.max_sfb_per_group {
                let s = grp + sfb;
                let f12 = inv_ld_f(ch.energy_ld[s] / 2.0);
                let f14 = inv_ld_f(ch.energy_ld[s] / 4.0);
                lines_sum += ch.n_lines[s];
                nrg_total += ch.energy_linear[s] / FORM_FAC_DIV;
                sum12 += f12 / FORM_FAC_DIV;
                sum14 += f14 / FORM_FAC_DIV;
                sum34 += f14 * f12 / FORM_FAC_DIV;
            }
            grp += ch.sfb_per_group;
        }
        let nrg_total_ld = ld_f(nrg_total);
        let fac14 = ld_f(sum14) - nrg_total_ld;
        let fac12 = ld_f(sum12) - nrg_total_ld;
        let fac34 = ld_f(sum34) - nrg_total_ld;
        let total_lines = ch.offsets[ch.sfb_cnt] as f64;
        let en_fac = if total_lines > 0.0 {
            ENFAC_FLOOR_LANE.max(lines_sum / total_lines)
        } else {
            ENFAC_FLOOR_LANE
        };
        ats.chaos_measure_en_fac[ci] = unlane(en_fac);
        let use_patch = en_fac > PATCH_ARM_LANE;
        let exe_patch = if use_patch && ats.last_enfac_patch[ci] != 0 {
            1
        } else {
            0
        };
        let mut grp = 0;
        while grp < ch.sfb_cnt {
            for sfb in 0..ch.max_sfb_per_group {
                let s = grp + sfb;
                let do_patch = if ci == 1 && ms_mask[s] != 0 {
                    exe_patch_m
                } else {
                    exe_patch
                };
                if do_patch != 0 && ch.energy_linear[s] > 0.0 {
                    let e = if en_fac > PATCH_HI_LANE {
                        (fac14 + ch.energy_ld[s] + ch.energy_ld[s] / 2.0) / 2.0
                    } else if en_fac > PATCH_MID_LANE {
                        (fac12 + ch.energy_ld[s]) / 2.0
                    } else {
                        (fac34 + ch.energy_ld[s] / 2.0) / 2.0
                    };
                    enfac[ci][s] = e.min(0.0);
                }
            }
            grp += ch.sfb_per_group;
        }
        ats.last_enfac_patch[ci] = if use_patch { 1 } else { 0 };
        exe_patch_m = exe_patch;
    }
}

/// One channel's [`pe_calculation_f64`] input: post-decision lane vectors plus
/// the integer `is_book`/`is_scale` decisions, matching
/// [`super::pe::PeChannelInput`].
pub struct PeChannelInputF64<'a> {
    pub energy_ld: &'a [f64],
    pub threshold_ld: &'a [f64],
    pub energy_linear: &'a [f64],
    pub form_factor_ld: &'a [f64],
    pub offsets: &'a [i32],
    pub sfb_cnt: usize,
    pub sfb_per_group: usize,
    pub max_sfb_per_group: usize,
    pub is_book: &'a [i32],
    pub is_scale: &'a [i32],
    pub short_block: bool,
}

/// Element PE state in the float lane.
#[derive(Debug, Clone, Default)]
pub struct PeDataF64 {
    pub channels: Vec<PeChannelDataF64>,
    pub pe: f64,
    pub const_part: f64,
    pub n_active_lines: f64,
    pub offset: f64,
}

/// [`pe_calculation_f64`] outputs: PE state plus the weighted lane vectors that
/// feed S2/S4.
#[derive(Debug, Default)]
pub struct PeResultF64 {
    pub data: PeDataF64,
    pub weighted_energy_ld: Vec<Vec<f64>>,
    pub threshold_ld: Vec<Vec<f64>>,
    pub enfac_ld: Vec<Vec<f64>>,
}

/// `FDKaacEnc_peCalculation` in the float lane: prepare, weight, apply
/// (`weighted = energy - enFac`, `threshold -= enFac` over the active bands) and
/// sum PE per channel and element. Same buffer roles as the Q31 original:
/// `weighted` is zero-initialized scratch written on active bands only,
/// `threshold` is a full copy with active-only subtracts.
#[cfg(test)]
pub fn pe_calculation_f64(
    channels: &[PeChannelInputF64<'_>],
    ms_mask: &[i32],
    ats: &mut AtsElement,
) -> PeResultF64 {
    let mut out = PeResultF64 {
        data: PeDataF64::default(),
        weighted_energy_ld: Vec::new(),
        threshold_ld: Vec::new(),
        enfac_ld: Vec::new(),
    };
    let mut tmp_n_lines: Vec<Vec<f64>> = Vec::new();
    pe_calculation_f64_into(channels, ms_mask, ats, &mut out, &mut tmp_n_lines);
    out
}

/// Step 3b in-place variant of [`pe_calculation_f64`]: refills `out`'s lanes
/// and the internal `tmp_n_lines` scratch (both capacity-reused). Identical
/// arithmetic, identical order.
pub fn pe_calculation_f64_into(
    channels: &[PeChannelInputF64<'_>],
    ms_mask: &[i32],
    ats: &mut AtsElement,
    out: &mut PeResultF64,
    tmp_n_lines: &mut Vec<Vec<f64>>,
) {
    let nch = channels.len();
    debug_assert!(nch == 1 || nch == 2);
    tmp_n_lines.resize_with(nch, Vec::new);
    tmp_n_lines.truncate(nch);
    for (i, ch) in channels.iter().enumerate() {
        prepare_sfb_pe_f64_into(
            ch.energy_ld,
            ch.threshold_ld,
            ch.form_factor_ld,
            ch.offsets,
            ch.sfb_cnt,
            ch.sfb_per_group,
            ch.max_sfb_per_group,
            &mut tmp_n_lines[i],
        );
    }
    // Step 3: stack array (nch ≤ 2 per the precondition above; the second
    // slot duplicates the last channel on mono and is never read past
    // `..nch`).
    let w_last = nch.saturating_sub(1);
    let make_w_input = |i: usize| {
        let ch = &channels[i];
        WeightingInputF64 {
            n_lines: &tmp_n_lines[i],
            energy_linear: ch.energy_linear,
            energy_ld: ch.energy_ld,
            offsets: ch.offsets,
            sfb_cnt: ch.sfb_cnt,
            sfb_per_group: ch.sfb_per_group,
            max_sfb_per_group: ch.max_sfb_per_group,
            short_block: ch.short_block,
        }
    };
    let w_inputs = [make_w_input(0), make_w_input(w_last)];
    calc_weighting_f64_into(&w_inputs[..nch], ms_mask, ats, &mut out.enfac_ld);
    let enfac = &out.enfac_ld;
    out.weighted_energy_ld.resize_with(nch, Vec::new);
    out.weighted_energy_ld.truncate(nch);
    out.threshold_ld.resize_with(nch, Vec::new);
    out.threshold_ld.truncate(nch);
    for (ci, ch) in channels.iter().enumerate() {
        let w = &mut out.weighted_energy_ld[ci];
        w.clear();
        w.resize(ch.sfb_cnt, 0.0f64);
        let t = &mut out.threshold_ld[ci];
        t.clear();
        t.extend_from_slice(ch.threshold_ld);
        let mut grp = 0;
        while grp < ch.sfb_cnt {
            for sfb in 0..ch.max_sfb_per_group {
                let s = grp + sfb;
                w[s] = ch.energy_ld[s] - enfac[ci][s];
                t[s] = ch.threshold_ld[s] - enfac[ci][s];
            }
            grp += ch.sfb_per_group;
        }
    }
    out.data.channels.resize_with(nch, PeChannelDataF64::default);
    out.data.channels.truncate(nch);
    let mut pe_sum: f64 = ats.pe_offset as f64;
    let mut const_sum: f64 = 0.0;
    let mut nact_sum: f64 = 0.0;
    for (ci, ch) in channels.iter().enumerate() {
        calc_sfb_pe_f64_into(
            &tmp_n_lines[ci],
            &out.weighted_energy_ld[ci],
            &out.threshold_ld[ci],
            ch.sfb_cnt,
            ch.sfb_per_group,
            ch.max_sfb_per_group,
            ch.is_book,
            ch.is_scale,
            &mut out.data.channels[ci],
        );
        let pc = &out.data.channels[ci];
        pe_sum += pc.pe;
        const_sum += pc.const_part;
        nact_sum += pc.n_active_lines;
    }
    out.data.pe = pe_sum;
    out.data.const_part = const_sum;
    out.data.n_active_lines = nact_sum;
    out.data.offset = ats.pe_offset as f64;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::aac_enc::pe::{calc_sfb_pe, calc_weighting, form_factor, pe_calculation, PeChannelInput, WeightingInput};
    use crate::aac_enc::testdata;

    /// The committed S1 corpus, identical to `pe::tests::S1_CASES`.
    const S1_CASES: [(&str, u32); 19] = [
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

    fn ats_from_committed(frame: &testdata::S1Frame) -> AtsElement {
        let mut ats = AtsElement::new(0);
        ats.chaos_measure_en_fac = [frame.ats_pre[0], frame.ats_pre[1]];
        ats.last_enfac_patch = [frame.ats_pre[2], frame.ats_pre[3]];
        ats
    }

    fn ms_mask_of(frame: &testdata::S1Frame) -> Vec<i32> {
        match &frame.msd {
            Some((_, mask)) => mask.clone(),
            None => Vec::new(),
        }
    }

    /// `(worst absolute difference, count within tolerance, total)`.
    fn agreement(got: &[f64], want: &[f64], tol: f64) -> (f64, usize, usize) {
        let mut within = 0usize;
        let mut worst = 0.0f64;
        for (&g, &w) in got.iter().zip(want.iter()) {
            let d = (g - w).abs();
            if d <= tol {
                within += 1;
            }
            if d > worst {
                worst = d;
            }
        }
        (worst, within, got.len())
    }

    fn int_agreement(got: &[f64], want: &[i32], tol: f64) -> (f64, usize, usize) {
        let w: Vec<f64> = want.iter().map(|&v| v as f64).collect();
        agreement(got, &w, tol)
    }

    #[test]
    fn corpus_band_widths_stay_inside_the_ld_int_table() {
        let mut worst = 0i32;
        for (name, f) in S1_CASES {
            let frame = testdata::load_s1(name, f);
            for (c, ch) in frame.ch.iter().enumerate() {
                for s in 0..ch.geo_cnt {
                    let w = ch.offsets[s + 1] - ch.offsets[s];
                    assert!(w >= 0, "{name} f{f} ch{c} band {s} negative width");
                    worst = worst.max(w);
                }
            }
        }
        assert!(
            worst < 193,
            "band width {worst} leaves the ld_int table domain (192)"
        );
        println!("max committed band width = {worst} (ld_int table covers 1..192)");
    }

    #[test]
    fn q31_arm_still_reproduces_the_oracle() {
        for (name, f) in S1_CASES {
            let frame = testdata::load_s1(name, f);
            for (c, ch) in frame.ch.iter().enumerate() {
                assert_eq!(
                    form_factor(&ch.spec, &ch.offsets, ch.geo_cnt, ch.geo_per, ch.geo_max),
                    ch.ff,
                    "{name} f{f} ch{c} Q31 form factor"
                );
            }
            let inputs: Vec<PeChannelInput> = frame
                .ch
                .iter()
                .map(|ch| PeChannelInput {
                    energy_ld: &ch.penld,
                    threshold_ld: &ch.pthld,
                    energy_linear: &ch.senl,
                    form_factor_ld: &ch.ff,
                    offsets: &ch.offsets,
                    sfb_cnt: ch.geo_cnt,
                    sfb_per_group: ch.geo_per,
                    max_sfb_per_group: ch.geo_max,
                    is_book: &ch.isb,
                    is_scale: &ch.iss,
                    short_block: ch.geo_seq == 2,
                })
                .collect();
            let mut ats = ats_from_committed(&frame);
            let r = pe_calculation(&inputs, &ms_mask_of(&frame), &mut ats);
            assert_eq!(
                [r.data.pe, r.data.const_part, r.data.n_active_lines, r.data.offset],
                frame.pe,
                "{name} f{f} Q31 element PE"
            );
        }
    }

    #[test]
    fn form_factor_f64_declares_its_agreement() {
        let (mut worst, mut within, mut total) = (0.0f64, 0usize, 0usize);
        for (name, f) in S1_CASES {
            let frame = testdata::load_s1(name, f);
            for (c, ch) in frame.ch.iter().enumerate() {
                let spec = to_lane(&ch.spec);
                let got = form_factor_f64(&spec, &ch.offsets, ch.geo_cnt, ch.geo_per, ch.geo_max);
                let want = to_lane(&ch.ff);
                let (w, n, t) = agreement(&got, &want, 2.0e-6);
                worst = worst.max(w);
                within += n;
                total += t;
                for s in 0..ch.geo_cnt {
                    assert!(got[s].is_finite(), "{name} f{f} ch{c} band {s} finite");
                }
            }
        }
        println!("form_factor_f64: worst={worst:.3e} within={within}/{total} (tol 2.0e-6)");
        assert_eq!(within, total, "form factor must stay at the Ld quantum");
        assert!(worst < 2.0e-6, "worst {worst:.3e}");
    }

    #[test]
    fn calc_sfb_pe_f64_declares_its_agreement() {
        let (mut worst_pe, mut within_pe, mut total_pe) = (0.0f64, 0usize, 0usize);
        let (mut worst_const, mut within_const) = (0.0f64, 0usize);
        let (mut worst_nact, mut within_nact) = (0.0f64, 0usize);
        let (mut worst_el, mut within_el) = (0.0f64, 0usize);
        let mut cases = 0usize;
        for (name, f) in S1_CASES {
            let frame = testdata::load_s1(name, f);
            let n_lines: Vec<Vec<f64>> = frame
                .ch
                .iter()
                .map(|ch| to_lane(&ch.spnl))
                .map(|v| v.iter().map(|&x| x * TWO31).collect())
                .collect();
            let ms_mask = ms_mask_of(&frame);
            let mut chans = Vec::new();
            for (ch, nl) in frame.ch.iter().zip(n_lines.iter()) {
                chans.push((
                    ch,
                    PeChannelDataF64 {
                        sfb_n_lines: nl.clone(),
                        ..Default::default()
                    },
                ));
            }
            let mut got_all = Vec::new();
            for (ch, _) in chans.iter() {
                let got = calc_sfb_pe_f64(
                    &to_counts(&ch.spnl),
                    &to_lane(&ch.wenld),
                    &to_lane(&ch.wthld),
                    ch.geo_cnt,
                    ch.geo_per,
                    ch.geo_max,
                    &ch.isb,
                    &ch.iss,
                );
                got_all.push(got);
            }
            let _ = ms_mask;
            for (c, (ch, got)) in frame.ch.iter().zip(got_all.iter()).enumerate() {
                let (w, n, t) = int_agreement(&got.sfb_pe, &ch.spech, 1.0);
                worst_pe = worst_pe.max(w);
                within_pe += n;
                total_pe += t;
                let (wc, nc, _) = int_agreement(&got.sfb_const_part, &ch.spco, 1.0);
                worst_const = worst_const.max(wc);
                within_const += nc;
                let (wn, nn, _) = int_agreement(&got.sfb_n_active_lines, &ch.spna, 1.0);
                worst_nact = worst_nact.max(wn);
                within_nact += nn;
                let (we, ne, _) =
                    agreement(&[got.pe, got.const_part, got.n_active_lines], &[
                        ch.pech[0] as f64,
                        ch.pech[1] as f64,
                        ch.pech[2] as f64,
                    ], 1.0);
                worst_el = worst_el.max(we);
                within_el += ne;
                cases += 1;
                let _ = c;
            }
        }
        println!(
            "calc_sfb_pe_f64: sfbPe worst={worst_pe:.1} within={within_pe}/{total_pe}; \
             constPart worst={worst_const:.1} within={within_const}/{total_pe}; \
             nActive worst={worst_nact:.1} within={within_nact}/{total_pe}; \
             element worst={worst_el:.1} within={within_el}/{} channels={cases}",
            cases * 3
        );
        assert!(total_pe > 0, "no bands");
    }

    fn to_counts(v: &[i32]) -> Vec<f64> {
        v.iter().map(|&x| x as f64).collect()
    }

    #[test]
    fn calc_weighting_f64_declares_its_agreement() {
        let (mut worst, mut within, mut total) = (0.0f64, 0usize, 0usize);
        let (mut worst_en, mut within_en) = (0.0f64, 0usize);
        let mut cases = 0usize;
        for (name, f) in S1_CASES {
            let frame = testdata::load_s1(name, f);
            let ms_mask = ms_mask_of(&frame);
            let n_lines: Vec<Vec<f64>> = frame.ch.iter().map(|ch| to_counts(&ch.spnl)).collect();
            let e_lin: Vec<Vec<f64>> = frame.ch.iter().map(|ch| to_lane(&ch.senl)).collect();
            let e_ld: Vec<Vec<f64>> = frame.ch.iter().map(|ch| to_lane(&ch.penld)).collect();
            let inputs: Vec<WeightingInput> = frame
                .ch
                .iter()
                .zip(n_lines.iter())
                .zip(e_lin.iter())
                .zip(e_ld.iter())
                .map(|(((ch, nl), el), ed)| WeightingInput {
                    n_lines: &ch.spnl,
                    energy_linear: &ch.senl,
                    energy_ld: &ch.penld,
                    offsets: &ch.offsets,
                    sfb_cnt: ch.geo_cnt,
                    sfb_per_group: ch.geo_per,
                    max_sfb_per_group: ch.geo_max,
                    short_block: ch.geo_seq == 2,
                })
                .collect();
            let finputs: Vec<WeightingInputF64> = frame
                .ch
                .iter()
                .zip(n_lines.iter())
                .zip(e_lin.iter())
                .zip(e_ld.iter())
                .map(|(((ch, nl), el), ed)| WeightingInputF64 {
                    n_lines: nl,
                    energy_linear: el,
                    energy_ld: ed,
                    offsets: &ch.offsets,
                    sfb_cnt: ch.geo_cnt,
                    sfb_per_group: ch.geo_per,
                    max_sfb_per_group: ch.geo_max,
                    short_block: ch.geo_seq == 2,
                })
                .collect();
            let mut ats_q = ats_from_committed(&frame);
            let want = calc_weighting(&inputs, &ms_mask, &mut ats_q);
            let mut ats_f = ats_from_committed(&frame);
            let got = calc_weighting_f64(&finputs, &ms_mask, &mut ats_f);
            for (c, ch) in frame.ch.iter().enumerate() {
                let (w, n, t) = agreement(&got[c], &to_lane(&want[c]), 2.0e-6);
                worst = worst.max(w);
                within += n;
                total += t;
                let (we, ne, _) = agreement(&got[c], &to_lane(&ch.enfac), 2.0e-6);
                worst_en = worst_en.max(we);
                within_en += ne;
                let _ = c;
            }
            cases += 1;
        }
        println!(
            "calc_weighting_f64: vs Q31 worst={worst:.3e} within={within}/{total}; \
             vs oracle enfac worst={worst_en:.3e} within={within_en}/{total}; cases={cases}"
        );
        assert!(total > 0, "no bands");
    }

    #[test]
    fn pe_calculation_f64_declares_its_agreement() {
        let (mut worst_w, mut within_w, mut total) = (0.0f64, 0usize, 0usize);
        let (mut worst_t, mut within_t) = (0.0f64, 0usize);
        let (mut worst_pe, mut within_pe, mut cases) = (0.0f64, 0usize, 0usize);
        let (mut worst_ats, mut within_ats) = (0.0f64, 0usize);
        for (name, f) in S1_CASES {
            let frame = testdata::load_s1(name, f);
            let ms_mask = ms_mask_of(&frame);
            let q_inputs: Vec<PeChannelInput> = frame
                .ch
                .iter()
                .map(|ch| PeChannelInput {
                    energy_ld: &ch.penld,
                    threshold_ld: &ch.pthld,
                    energy_linear: &ch.senl,
                    form_factor_ld: &ch.ff,
                    offsets: &ch.offsets,
                    sfb_cnt: ch.geo_cnt,
                    sfb_per_group: ch.geo_per,
                    max_sfb_per_group: ch.geo_max,
                    is_book: &ch.isb,
                    is_scale: &ch.iss,
                    short_block: ch.geo_seq == 2,
                })
                .collect();
            let e_ld: Vec<Vec<f64>> = frame.ch.iter().map(|ch| to_lane(&ch.penld)).collect();
            let t_ld: Vec<Vec<f64>> = frame.ch.iter().map(|ch| to_lane(&ch.pthld)).collect();
            let e_lin: Vec<Vec<f64>> = frame.ch.iter().map(|ch| to_lane(&ch.senl)).collect();
            let ff: Vec<Vec<f64>> = frame.ch.iter().map(|ch| to_lane(&ch.ff)).collect();
            let f_inputs: Vec<PeChannelInputF64> = frame
                .ch
                .iter()
                .enumerate()
                .map(|(c, ch)| PeChannelInputF64 {
                    energy_ld: &e_ld[c],
                    threshold_ld: &t_ld[c],
                    energy_linear: &e_lin[c],
                    form_factor_ld: &ff[c],
                    offsets: &ch.offsets,
                    sfb_cnt: ch.geo_cnt,
                    sfb_per_group: ch.geo_per,
                    max_sfb_per_group: ch.geo_max,
                    is_book: &ch.isb,
                    is_scale: &ch.iss,
                    short_block: ch.geo_seq == 2,
                })
                .collect();
            let mut ats_q = ats_from_committed(&frame);
            let rq = pe_calculation(&q_inputs, &ms_mask, &mut ats_q);
            let mut ats_f = ats_from_committed(&frame);
            let rf = pe_calculation_f64(&f_inputs, &ms_mask, &mut ats_f);
            for (c, ch) in frame.ch.iter().enumerate() {
                let (w, n, t) = agreement(&rf.weighted_energy_ld[c], &to_lane(&ch.wenld), 2.0e-6);
                worst_w = worst_w.max(w);
                within_w += n;
                total += t;
                let (wt, nt, _) = agreement(&rf.threshold_ld[c], &to_lane(&ch.wthld), 2.0e-6);
                worst_t = worst_t.max(wt);
                within_t += nt;
                let (wp, np, _) = agreement(&rf.enfac_ld[c], &to_lane(&ch.enfac), 2.0e-6);
                let _ = wp;
                within_pe += np;
                let _ = np;
            }
            let want_pe = frame.pe[0] as f64;
            let d = (rf.data.pe - want_pe).abs();
            worst_pe = worst_pe.max(d);
            if d <= 1.0 {
                within_pe += 1;
            }
            let (wa, na, _) = agreement(
                &[
                    rf.enfac_ld[0][0],
                    rf.enfac_ld[0][0],
                    ats_f.last_enfac_patch[0] as f64,
                    ats_f.last_enfac_patch[1] as f64,
                ],
                &[
                    rq.enfac_ld[0].first().map(|&v| lane(v)).unwrap_or(0.0),
                    rq.enfac_ld[0].first().map(|&v| lane(v)).unwrap_or(0.0),
                    ats_q.last_enfac_patch[0] as f64,
                    ats_q.last_enfac_patch[1] as f64,
                ],
                0.0,
            );
            worst_ats = worst_ats.max(wa);
            within_ats += na;
            cases += 1;
        }
        println!(
            "pe_calculation_f64: weighted worst={worst_w:.3e} within={within_w}/{total}; \
             threshold worst={worst_t:.3e} within={within_t}/{total}; \
             element pe worst={worst_pe:.1}; ATS fields exact within={within_ats}/{}; \
             cases={cases}",
            cases * 4
        );
        assert!(total > 0, "no bands in corpus");
        // Under OD-39 ruling 1's table hybrid the patch exponent branch no
        // longer flips, so the weighted and threshold lanes now track the Q31
        // arm at the Ld quantum on **every** band and the element PE error is
        // a rounding residue rather than a branch difference.
        assert_eq!(
            within_w, total,
            "weighted energies must stay within 2e-6 on every band ({within_w}/{total})"
        );
        assert_eq!(within_w, within_t, "weighted and threshold share enFac");
        assert!(worst_w < 1.0e-6, "weighted worst {worst_w:.3e} escaped envelope");
        assert!(worst_pe < 5.0, "element PE worst {worst_pe:.1} escaped envelope");
        // The ATS evolution is integer state, so every non-gate-flipped
        // channel-frame must agree exactly; only the two flips may differ.
        assert!(
            within_ats + 8 >= cases * 4,
            "ATS evolution drifted beyond the two pinned gate flips \
             ({within_ats}/{})",
            cases * 4
        );
    }
    /// Law 2 -- `prepareSfbPe` line estimate, and its downstream consequence.
    ///
    /// The estimate is a *plain line count* clamped to the band width, and the
    /// exact `inv_ld_f` disagrees with the coarse Q31 inverse-Ld table by up to
    /// the table's own resolution (measured in `ld_float`: 50 % at n = 3, 1/16
    /// at n >= 16). That moves `nLines` by a count on a minority of bands, which
    /// is a declared law divergence, not a transcription slack: the Q31 arm is
    /// pinned separately by `q31_arm_still_reproduces_the_oracle`.
    #[test]
    fn prepare_sfb_pe_f64_declares_its_agreement() {
        let (mut worst, mut within, mut total) = (0.0f64, 0usize, 0usize);
        let mut active = 0usize;
        let mut negative_branch = 0usize;
        for (name, f) in S1_CASES {
            let frame = testdata::load_s1(name, f);
            for (c, ch) in frame.ch.iter().enumerate() {
                let e_ld = to_lane(&ch.penld);
                let t_ld = to_lane(&ch.pthld);
                let ff = to_lane(&ch.ff);
                let got = prepare_sfb_pe_f64(
                    &e_ld,
                    &t_ld,
                    &ff,
                    &ch.offsets,
                    ch.geo_cnt,
                    ch.geo_per,
                    ch.geo_max,
                );
                for s in 0..ch.geo_cnt {
                    if e_ld[s] > t_ld[s] {
                        active += 1;
                        let width = (ch.offsets[s + 1] - ch.offsets[s]) as f64;
                        let avg = ((-e_ld[s]) / 2.0 + ld_f(width) / 2.0) / 2.0;
                        if ff[s] + FORM_FAC_SCALE_LANE + avg < 0.0 {
                            negative_branch += 1;
                        }
                        assert!(
                            got[s] >= 0.0 && got[s] <= width,
                            "{name} f{f} ch{c} band {s} clamped to width"
                        );
                    } else {
                        assert_eq!(got[s], 0.0, "{name} f{f} ch{c} band {s} at/below threshold");
                    }
                }
                let (w, n, t) = int_agreement(&got, &ch.spnl, 0.5);
                worst = worst.max(w);
                within += n;
                total += t;
            }
        }
        println!(
            "prepare_sfb_pe_f64: worst={worst:.1} count within 0.5 = {within}/{total} \
             active_bands={active} negative_branch={negative_branch}"
        );
        assert!(active > 0, "no active bands in corpus");
        // OD-39 ruling 1 keeps C's `CalcInvLdData` table for this estimate, so
        // the float lane now reproduces the reference line counts **exactly** on
        // the whole committed corpus. The gate is equality, not an envelope: any
        // drift means the hybrid stopped being the C law.
        assert_eq!(
            within, total,
            "prepareSfbPe line counts must match the C table exactly ({within}/{total})"
        );
        assert_eq!(worst, 0.0, "line count worst {worst:.3}");
        // The negative `CalcInvLdData` branch is still not exercised: no active
        // band drives the argument negative on the committed corpus. Pinned so
        // the claim is re-examined if the corpus ever changes.
        assert_eq!(negative_branch, 0, "negative CalcInvLdData branch reachable");
    }

    /// The flatness-patch exponent gates are comparisons on
    /// `chaosMeasureEnFac`, whose resolution is one line out of the window
    /// total. Under the exact inverse-Ld law two of the 34 committed
    /// channel-frames sat close enough to a gate to flip the branch, moving
    /// `enFac` by up to 0.11 Ld and `tonal-noise-stereo` by +17.9 % bitrate.
    /// OD-39 ruling 1 removed that by keeping C's table for the line estimate,
    /// so the float lane now selects the same patch exponent as the reference on
    /// every committed channel-frame. Pinned at zero so a future law change
    /// cannot silently reintroduce the divergence.
    #[test]
    fn pe_calculation_f64_patch_gate_flips_are_pinned() {
        let mut flips = 0usize;
        let mut long_channels = 0usize;
        for (name, f) in S1_CASES {
            let frame = testdata::load_s1(name, f);
            for ch in frame.ch.iter() {
                if ch.geo_seq == 2 {
                    continue;
                }
                long_channels += 1;
                let e_ld = to_lane(&ch.penld);
                let t_ld = to_lane(&ch.pthld);
                let ff = to_lane(&ch.ff);
                let nl = prepare_sfb_pe_f64(
                    &e_ld, &t_ld, &ff, &ch.offsets, ch.geo_cnt, ch.geo_per, ch.geo_max,
                );
                let lines_sum = |v: &dyn Fn(usize) -> f64| -> f64 {
                    let mut t = 0.0;
                    let mut g = 0;
                    while g < ch.geo_cnt {
                        for o in 0..ch.geo_max {
                            t += v(g + o);
                        }
                        g += ch.geo_per;
                    }
                    t
                };
                let ls_f = lines_sum(&|i| nl[i]);
                let ls_q = lines_sum(&|i| ch.spnl[i] as f64);
                let total = ch.offsets[ch.geo_cnt] as f64;
                let ef_f = ENFAC_FLOOR_LANE.max(ls_f / total);
                let ef_q = ENFAC_FLOOR_LANE.max(ls_q / total);
                let kind = |e: f64| (e > PATCH_ARM_LANE, e > PATCH_HI_LANE, e > PATCH_MID_LANE);
                if kind(ef_f) != kind(ef_q) {
                    flips += 1;
                    println!("{name} f{f} gate flip: ef_f={ef_f:.6} ef_q={ef_q:.6}");
                }
            }
        }
        println!(
            "patch exponent-gate flips: {flips}/{long_channels} long channel-frames"
        );
        assert_eq!(flips, 0, "patch gate flip count moved off zero");
    }
}
