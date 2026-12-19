//! Ferrite: part of a Third-Party Modified Version of the Fraunhofer FDK AAC
//! Codec Library for Android. Modifications and Rust implementation copyright
//! © 2025–2026 Jeroen Steenvoorde. Modification notice date: 2026-11-16.
//! Package: ferrite-aac (package license FDK-AAC); see rust/NOTICE for the full license text.
//! FPE float band-energy kernels.
//!
//! **M3 (FPE-3.1): rescale band energy, long and short windows.** The
//! rescale-stage value arithmetic is native f64 in the Q31-fraction domain
//! (`docs/fpe/05` §1.3/§6.1); the boundary quantization that produces the
//! stored `i32` energies lives in [`super::output`] (`05` §7). The
//! representation lane (integer `maxScale`/`mdctScale`/`finalShift`/
//! `maxNrg`) is untouched and remains the Q31 engine's ([`crate::aac_enc::energy`],
//! ADR-0005).
//!
//! # Derivation (cross-checked against the Q31 mirror)
//!
//! C `FDKaacEnc_CheckBandEnergyOptim` (`band_nrg.cpp:140-184`) and the Q31
//! mirror [`crate::aac_enc::energy::check_band_energy_into`] accumulate
//! `fPow2AddDiv2` (`t += s²/2^32`) and finish with `<< 1`, so the raw sum is
//!
//! ```text
//! e_raw[b] = Σ_j (X[j]·2^scale0)² / 2^31,   scale0 = max(0, maxScale[b] − 4)
//! X[j]     = round(spec_f64[j]·2^(31−m))            (Q31 integer lane)
//! ```
//!
//! `psy_main.cpp:679-691` then re-shifts by `2(scale0 − finalShift)`:
//!
//! ```text
//! E_st[b] ≈ Σ_j X[j]² · 2^(2·finalShift) / 2^31
//!         ≈ E_real[b] · 2^(31 − 2m′),   m′ = m − finalShift
//! E_f[b]  = E_real[b] · 2^(−2m′) = E_st[b]/2^31
//! ```
//!
//! The per-band `scale0` scaffolding cancels in the net value; short
//! windows take the same rescale path (C uses `CheckBandEnergyOptim` for
//! both window types, and `psy_main.cpp:686-691` applies the same Ld
//! shift). The short-specific `CalcBandEnergyOptimShort` kernel
//! (`band_nrg.cpp:264-288`) belongs to the **TNS energy recompute** and is
//! FPE-3.2, not this task. Its net fraction energy reduces to the same
//! `E_real·2^(−2m)` (`05` §6.1), with the ±31 saturation handled by the
//! boundary clamp.
//!
//! # Ld conventions (`05` §6.8)
//!
//! [`crate::aac_enc::energy::rescale_ld_into`] computes, from the raw stored
//! int, `log2(e_raw/2^31)/64 − scale0·2/64` with the `e_raw <= 0 → −1.0`
//! sentinel, then adds `finalShift·2/64` **unconditionally** (lifting the
//! silent-band sentinel to `−1 + finalShift·2/64`). The float mirror uses the
//! pre-finalShift fraction energy `E_raw_f = E_real·2^(−2m+2scale0)` for the
//! base and preserves the guard and the unconditional correction exactly.
//!
//! # Phase 1 — FPE-owned representation scan
//!
//! The rescale-stage **decision** inputs (`maxScale`, the scaled band-energy
//! sums behind `maxNrg`, the TNS `shiftBits`) used to be produced by a Q31
//! shadow pass: both windows were imaged into `FpeScratch::q_l`/`q_r`, the
//! Q31 headroom and raw-energy kernels ran over them, and the same energies
//! were then recomputed in f64. Phase 1 removed that duplication. The
//! kernels below ([`headroom_scan_into`], [`band_energy_scan`],
//! [`max_nrg_for_shift`], [`rescale_shift`], [`tns_shift_bits`]) read the
//! physical f64 spectrum directly and image each line on the fly.
//!
//! **Why the stored domain remains.** The image is the contract, not a
//! leftover: the frontend re-images the (TNS-filtered) f64 spectrum with
//! [`crate::aac_enc::energy::map_spectrum_to_q31_into`] at the final
//! `mdctScale`, and the quantizer consumes those ints. `maxScale`,
//! `minSpecShift`, `maxNrg`, `finalShift` and `shiftBits` therefore have to
//! describe *that* image (ADR-0005), and the headroom/energy rules are the
//! FDK integer ones (clz headroom, halved-square accumulation, the `2/64`
//! step counter). What Phase 1 removes is the duplicated buffers and
//! traversals — including the Q31↔FPE mirror-then-replace discipline — not
//! the decision values. A pure-float headroom lane (`ilogb`/`frexp`) is the
//! remaining Stage-2 item recorded in ADR-0005; it changes observable
//! representation decisions and is out of scope here.
//!
//! Planned content still outstanding: **FPE-7.1** float MS energies
//! (`05` §6.6).
//!
//! **M3 (FPE-3.2): TNS energy recompute, long and short windows**
//! (`docs/fpe/05` §6.2). After the reused TNS filter mutates the physical
//! f64 spectrum in place, the per-band energy is recomputed as
//! `E_real[b] = Σ spec_f64_filtered[j]²` with `E_f = E_real·2^(−2m)` where
//! `m` is the current block exponent (post long pre-halving `m += 1`,
//! pre-overflow; the overflow `m += tnsSpecShift` is applied by the
//! unchanged integer [`crate::aac_enc::psy::overflow_rescale`]). Long
//! windows carry the integer-exact `shiftBits` (`nrgScaling`) from the
//! representation lane: the stored value is the `05` §7 boundary image of
//! `E_real·2^(−2(m+shiftBits))` and the Ld follows the guarded
//! `band_energy_long_into` convention. Short windows are energy-only (C
//! takes no Ld array; short Ld stays at rescale values).
//!
//! Upstream: `band_nrg.cpp:140-184/192-256/264-288/296-361`. Q31 mirrors
//! (read-only): `energy.rs:161/249/215/321`.

use super::constants::MAXVAL_F;

/// Exact power-of-two scaling for the small exponents of the fraction
/// domain. Every value produced here is a normal f64 power of two, so the
/// multiplication in the kernels below is exact (`05` §1.4).
///
/// Phase B (bit-identical optimization): construct the IEEE-754 normal
/// power-of-two directly from its exponent bits instead of calling
/// `2f64.powi` — identical results for the whole `[-1022, 1023]` range
/// (bias 1023, mantissa zero), no function call, with one release-active
/// range guard.
#[inline]
pub(super) fn pow2(exp: i32) -> f64 {
    // Release-active guard (review finding, 2026-12-08): the proven
    // production exponents are far inside the normal range, but an
    // out-of-range value would otherwise silently build a wrong f64 from
    // its exponent bits in release builds. Fail loudly instead, matching
    // the D-022 / `fraction_to_stored` convention.
    assert!(
        (-1022..=1023).contains(&exp),
        "FPE energy: power-of-two exponent {exp} outside normal f64 range"
    );
    f64::from_bits(((exp + 1023) as u64) << 52)
}

/// Native float `mdct_scale` rule (Phase 2 P2.2, decision record §4.4).
///
/// ```text
/// mdct_scale = max(0, ceil(log2(peak))) + MDCT_SCALE_MARGIN
/// ```
///
/// `peak` is the magnitude peak of the **final** (TNS-filtered) physical f64
/// spectrum over the whole element (every window of both channels), so the
/// rule is element-global exactly like the `finalShift` it replaces. It is
/// derived from the spectrum alone — no `maxScale` headroom scan, no
/// `maxNrg` energy scan and no shift accounting.
///
/// The stored Q31 image the quantizer consumes is
/// `round(spec · 2^(31 − mdct_scale))`, so this rule places its peak at
/// `2^29 … 2^30`: one bit of headroom below the saturating line by
/// construction, for every possible input. `MDCT_SCALE_MARGIN` is the
/// band-sum headroom step: the fraction energy of a band is bounded by
/// `width · peak^2`, and the extra exponent step keeps the loudest measured
/// band below the fraction-domain full scale (`1.0`) on the whole corpus
/// (worst measured `0.335`; without it, `21.6 %` of frames would clamp a
/// band at `MAXVAL_F`, worst `5.36`).
///
/// This is **not** value-identical to the deleted
/// `mdct_scale = m − finalShift` (decision record §4.4): that rule was
/// headroom-limited by `minSpecShift` and energy-limited by `maxNrg`, and
/// the two agree only where the peak constraint binds. Measured on the
/// 4-fixture × VBR-2/4/6 corpus it reproduces the integer value in
/// `73 %` of frames and moves by `±1` step in most of the rest.
///
/// Silent elements report `0` (the deleted lane's all-zero shortcut value);
/// callers apply that explicitly rather than relying on `log2(0)`.
pub(super) fn peak_exponent(peak: f64) -> i32 {
    if !(peak > 0.0) {
        return 0;
    }
    let ex = libm::log2(peak);
    // `ceil(log2(peak))`; an exact power of two takes its own integer step
    // (`libm::log2` of a power of two is exact in this range).
    let ceil = if ex.fract() == 0.0 { ex } else { ex.floor() + 1.0 };
    // Decision record §4.4 order: clamp `ceil(log2(peak))`, **then** add the
    // margin. The margin is a headroom step, so folding it in before the clamp
    // would silently drop it on every element whose peak is below `1.0` — and
    // that is exactly the regime where a band (or the spread chain, which
    // amplifies by up to ~9x) reaches the fraction-domain full scale and
    // saturates. Measured on `sweep-stereo f14`: without the margin the spread
    // lane pins at `1.0` while the reference sits at `0.31`, i.e. the lane
    // loses 19 % of its dynamic range.
    (ceil as i32).max(0) + MDCT_SCALE_MARGIN
}

/// Band-sum headroom step of [`peak_exponent`] (see its derivation).
const MDCT_SCALE_MARGIN: i32 = 1;

/// Magnitude peak of one spectrum segment.
#[inline]
pub(super) fn segment_peak(segment: &[f64]) -> f64 {
    let mut peak = 0.0f64;
    for &x in segment {
        peak = peak.max(x.abs());
    }
    peak
}

/// Rescale-stage band energy in the FPE fraction domain (`docs/fpe/05` §6.1).
///
/// Fills, for every active band `b`:
///
/// ```text
/// E_real[b] = Σ_j spec_f64[j]²
/// E_f[b]    = E_real[b] · 2^(−2·mdct_scale)
/// ld[b]     = E_f > 0 ? log2(E_f)/64 : −1.0
/// ```
///
/// `energies_f` receives `E_f` (f64, full precision, never quantized here);
/// the caller converts it at the output boundary (`05` §7) when a stored
/// lane is materialized. `ld` receives the `05` §6.8 Ld value.
///
/// **Phase 2 (P2.2):** the former `final_shift` and per-band `maxScale`
/// parameters are gone. Both only fed the representation lane's pre-shift
/// image of the same sum, and their corrections cancel exactly in the net
/// value: `log2(E_raw_f)/64 − scale0·2/64 + final_shift·2/64 ==
/// log2(E_f)/64` for every band with `E_f > 0`. The only value that moves is
/// the silent-band sentinel, which loses the unconditional
/// `final_shift·2/64` lift and is now the absolute `−1.0` of `05` §6.8.
///
/// `spectrum` is one window of the physical f64 spectrum (already
/// lowpass-zeroed) and `offsets` the channel's SFB offsets.
pub(super) fn rescale_band_energy_into(
    spectrum: &[f64],
    offsets: &[u16],
    active: usize,
    mdct_scale: i32,
    energies_f: &mut Vec<f64>,
    ld: &mut Vec<f64>,
) {
    debug_assert!(active < offsets.len(), "FPE energy: active bands");

    // The scaling is an exact power of two; the f64 sum keeps full precision.
    let energy_scale = pow2(-2 * mdct_scale);

    energies_f.clear();
    energies_f.reserve(active);
    ld.clear();
    ld.reserve(active);
    for b in 0..active {
        let mut e_real = 0.0f64;
        for &x in &spectrum[offsets[b] as usize..offsets[b + 1] as usize] {
            e_real += x * x;
        }
        energies_f.push(e_real * energy_scale);
        ld.push(ld_of_fraction(energies_f[b]));
    }
}

/// `05` §6.8 Ld of a fraction-domain energy: `log2(E_f)/64`, with the
/// Q31 `fLog2` sentinel `−1.0` for a non-positive input.
#[inline]
pub(super) fn ld_of_fraction(e_f: f64) -> f64 {
    if e_f <= 0.0 {
        -1.0
    } else {
        libm::log2(e_f) / 64.0
    }
}

/// TNS energy recompute in the FPE fraction domain (`docs/fpe/05` §6.2).
///
/// Recomputes the per-band energy over the **post-TNS filtered** physical f64
/// spectrum (the reused TNS filter has already mutated it in place):
///
/// ```text
/// E_real[b] = Σ spec_f64_filtered[j]²          (f64 accumulation)
/// E_f[b]    = E_real[b] · 2^(−2·mdct_scale)     (§6.2 net)
/// ld[b]     = E_f > 0 ? log2(E_f)/64 : −1.0       (long windows only)
/// ```
///
/// **Phase 2 (P2.2):** the kernel emits the continuous fraction energy
/// directly, so the TNS-active windows no longer round through the stored
/// `i32` image and the element-global overflow rescale that used to follow
/// (`m += tnsSpecShift`, `shiftBits` deltas on both lanes) is gone: the
/// caller simply re-derives `mdct_scale` from the filtered peak, which folds
/// the deleted pre-halving (`m += 1`) and overflow (`shiftBits`) steps into
/// one exact exponent. Short windows stay energy-only — C takes no Ld array
/// there, so this kernel leaves `ld` untouched for them and the rescale Ld
/// survives (the C quirk, preserved).
///
/// `energies_f` must have length `active` (overwritten in place by band
/// index); `ld` must have length `active` for long windows (overwritten in
/// place) and is not read or written for short windows.
pub(super) fn tns_recompute_energy_into(
    spectrum: &[f64],
    offsets: &[u16],
    active: usize,
    mdct_scale: i32,
    short: bool,
    energies_f: &mut Vec<f64>,
    ld: &mut Vec<f64>,
) {
    debug_assert!(active < offsets.len(), "FPE TNS energy: active bands");
    debug_assert!(
        energies_f.len() >= active,
        "FPE TNS energy: energies length"
    );
    if !short {
        debug_assert!(ld.len() >= active, "FPE TNS energy: Ld length");
    }
    // End of the recomputed window must lie inside the spectrum slice.
    debug_assert!(
        (offsets.get(active).copied().unwrap_or(0) as usize) <= spectrum.len(),
        "FPE TNS energy: offsets inside spectrum"
    );

    let energy_scale = pow2(-2 * mdct_scale);
    for b in 0..active {
        let mut e_real = 0.0f64;
        for &x in &spectrum[offsets[b] as usize..offsets[b + 1] as usize] {
            e_real += x * x;
        }
        let e_f = e_real * energy_scale;
        energies_f[b] = e_f;
        if !short {
            ld[b] = ld_of_fraction(e_f);
        }
    }
}

/// Float MS energies (`docs/fpe/05` §6.6, M7.1 / FPE-7.1).
///
/// Native-f64 mirror of [`crate::aac_enc::energy::calc_ms_energies`]:
///
/// ```text
/// x_f_l[j]  = spec_l[j]·2^(−m_l)          x_f_r[j] = spec_r[j]·2^(−m_r)
/// mid_f[b]  = min(Σ_j ((x_f_l[j] + x_f_r[j]) / 2)², MAXVAL_F)   // /4 convention
/// side_f[b] = min(Σ_j ((x_f_l[j] − x_f_r[j]) / 2)², MAXVAL_F)
/// ```
///
/// **P2.2–P2.4 increment (native float MS energies):** the kernel emits the
/// continuous fraction energies directly. It no longer applies
/// `fraction_to_stored` per band, so the MS lane never round-trips through
/// the stored `i32` image. The single remaining conversion is the per-band
/// seam (`fpe::output::stored_from_fraction`) applied where the MS decision
/// actually reads an operand, exactly as the long-block lane already worked.
///
/// The per-band `minScale` headroom scaffolding of the Q31 kernel cancels in
/// the net value (it is only a representation normalization); the float form
/// needs only each channel's block exponent. The `/4` factor is the
/// documented net convention of `(L±R)²` (`03` §4.12). `calc_ld` preserves
/// the long-fresh / short-stale discipline; the Ld convention is `05` §6.8:
/// `log2(mid_f)/64` with the sentinel `≤0 → −1`. The Q31 kernel's
/// `−scale/64` correction (where `scale = max(2·(min(maxScale_l,maxScale_r)
/// − 4), 0)`) cancels here because its base is the pre-shift (headroom-
/// restored) fraction, while `mid_f`/`side_f` are already the net
/// `E·2^(−2m)` values — so no correction is applied (see the body comment).
///
/// Non-finite inputs are not reachable from finite PCM (sums of squares of
/// finite values are finite); defensively, `.min(MAXVAL_F)` caps +Inf/NaN
/// (Rust `f64::min` returns the non-NaN operand), and the value seam
/// (`fraction_to_stored`) rejects a non-finite lane entry (e.g. −Inf) with
/// its release-active assertion.
///
/// **Phase 1 (float-lane decoupling):** the `_into` form writes into
/// caller-owned reusable buffers ([`super::FpeScratch`]'s `ms_mid_f` /
/// `ms_side_f` / `ms_mid_ld` / `ms_side_ld`) instead of allocating four
/// per-window `Vec`s; `clear` + `resize` reproduces the former
/// `vec![0.0; active]` / `vec![−1.0; active]` contents exactly, so values
/// are unchanged and the kernel no longer allocates.
#[allow(clippy::too_many_arguments)]
pub(super) fn calc_ms_energies_f_into(
    spec_l: &[f64],
    spec_r: &[f64],
    offsets: &[u16],
    active: usize,
    mdct_scale_l: i32,
    mdct_scale_r: i32,
    calc_ld: bool,
    mid_f: &mut Vec<f64>,
    side_f: &mut Vec<f64>,
    mid_ld: &mut Vec<f64>,
    side_ld: &mut Vec<f64>,
) {
    debug_assert!(active < offsets.len(), "FPE MS energy: active bands");
    debug_assert!(
        (offsets.get(active).copied().unwrap_or(0) as usize) <= spec_l.len(),
        "FPE MS energy: offsets inside left spectrum"
    );
    debug_assert!(
        (offsets.get(active).copied().unwrap_or(0) as usize) <= spec_r.len(),
        "FPE MS energy: offsets inside right spectrum"
    );

    #[cfg(test)]
    test_hooks::record_ms_energy_f_call();
    // Each channel's block exponent: x_f = spec·2^(−m) is the fraction
    // spectrum consumed by the §6.6 formula.
    let scale_l = pow2(-mdct_scale_l);
    let scale_r = pow2(-mdct_scale_r);
    // Reusable caller buffers (FPE scratch): `clear` + `resize` reproduces
    // the former fresh `vec![0.0f64; active]` / `vec![-1.0f64; active]`
    // contents exactly, so no per-window heap allocation happens here.
    mid_f.clear();
    mid_f.resize(active, 0.0);
    side_f.clear();
    side_f.resize(active, 0.0);
    mid_ld.clear();
    mid_ld.resize(active, -1.0);
    side_ld.clear();
    side_ld.resize(active, -1.0);
    for b in 0..active {
        let mut m_real = 0.0f64;
        let mut s_real = 0.0f64;
        for j in offsets[b] as usize..offsets[b + 1] as usize {
            let xl = spec_l[j] * scale_l;
            let xr = spec_r[j] * scale_r;
            let half_sum = 0.5 * (xl + xr);
            let half_diff = 0.5 * (xl - xr);
            m_real += half_sum * half_sum;
            s_real += half_diff * half_diff;
        }
        // Cap at MAXVAL_f mirrors the Q31 `fMin(Nrg, MAX>>1)<<1`
        // (unreachable for real signals; boundary clamp guards). The capped
        // fraction is the lane's value: no `fraction_to_stored` here any more.
        let mid_e = m_real.min(MAXVAL_F);
        let side_e = s_real.min(MAXVAL_F);
        #[cfg(test)]
        if m_real > MAXVAL_F || s_real > MAXVAL_F {
            test_hooks::record_ms_cap();
        }
        mid_f[b] = mid_e;
        side_f[b] = side_e;
        if calc_ld {
            // `05` §6.8 MS Ld (long, fresh): base from the **net** fraction
            // energy, sentinel `≤0 → −1`, no sentinel lift. The Q31 kernel's
            // `−scale/64` correction cancels here: its base is the pre-shift
            // (headroom-restored) fraction, while `mid_f`/`side_f` above are
            // already the net `E·2^(−2m)` values, so `log2(net)/64` is the
            // final Ld. (Phase 2 P2.2 removed the per-band `maxScale`
            // operands: they were representation scaffolding that cancels in
            // the net value.)
            let f = |v: f64| {
                if v <= 0.0 {
                    -1.0
                } else {
                    libm::log2(v) / 64.0
                }
            };
            mid_ld[b] = f(mid_e);
            side_ld[b] = f(side_e);
        }
    }
}

/// Q31-fraction log2 of a positive fraction energy (`log2(v_f)/64`), the
/// float-lane convention consumed by the §6.8 Ld vectors. Kept here for the
/// FPE energy unit tests and future kernels; the exact Q31 `calc_ld_data`
/// path stays in the Q31 module.
#[cfg(test)]
fn log2frac_f(e_f: f64) -> f64 {
    e_f.log2() / 64.0
}

/// Test-only MS-lane dispatch evidence (M8 H-1 remediation, OD-22): the
/// differential harness resets and then asserts this counter, so reverting
/// the `fpe/orchestrate.rs` MS call site to the Q31 kernel (which would
/// leave the numerical envelope green on exact equality) fails on the
/// dispatch evidence instead. Production never reads this.
#[cfg(test)]
pub(super) mod test_hooks {
    use std::cell::Cell;

    std::thread_local! {
        static MS_ENERGY_F_CALLS: Cell<u64> = const { Cell::new(0) };
    }

    pub(crate) fn record_ms_cap() {
        MS_CAP.with(|c| c.set(c.get() + 1));
    }

    pub(crate) fn take_ms_cap() -> u64 {
        MS_CAP.with(|c| c.replace(0))
    }

    std::thread_local! {
        static MS_CAP: Cell<u64> = const { Cell::new(0) };
    }

    pub(crate) fn record_ms_energy_f_call() {
        MS_ENERGY_F_CALLS.set(MS_ENERGY_F_CALLS.get() + 1);
    }

    pub(crate) fn reset_ms_energy_f_calls() {
        MS_ENERGY_F_CALLS.set(0);
    }

    pub(crate) fn take_ms_energy_f_calls() -> u64 {
        MS_ENERGY_F_CALLS.take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::aac_enc::energy as q31_energy;
    use crate::aac_enc::fpe::output::fraction_to_stored;

    /// Convenience wrapper for the rescale kernel (test-only allocation).
    fn energy(
        spectrum: &[f64],
        offsets: &[u16],
        active: usize,
        m: i32,
    ) -> (Vec<f64>, Vec<f64>) {
        let mut e = Vec::new();
        let mut ld = Vec::new();
        rescale_band_energy_into(spectrum, offsets, active, m, &mut e, &mut ld);
        (e, ld)
    }

    /// Convenience wrapper for the long TNS path (test-only allocation).
    fn tns_long(
        spectrum: &[f64],
        offsets: &[u16],
        active: usize,
        m: i32,
    ) -> (Vec<f64>, Vec<f64>) {
        let mut e = vec![0.0f64; active];
        let mut ld = vec![-1.0f64; active];
        tns_recompute_energy_into(spectrum, offsets, active, m, false, &mut e, &mut ld);
        (e, ld)
    }

    /// Convenience wrapper for the short TNS path (test-only allocation).
    /// `ld_init` is the caller-owned Ld vector; it must be untouched.
    fn tns_short(
        spectrum: &[f64],
        offsets: &[u16],
        active: usize,
        m: i32,
        ld_init: &mut Vec<f64>,
    ) -> Vec<f64> {
        let mut e = vec![0.0f64; active];
        tns_recompute_energy_into(spectrum, offsets, active, m, true, &mut e, ld_init);
        e
    }

    fn assert_close(got: f64, want: f64, tol: f64, what: &str) {
        assert!(
            (got - want).abs() <= tol,
            "{what}: got {got}, want {want} (tol {tol})"
        );
    }

    // --- Native float `mdct_scale` rule (P2.2) -----------------------------

    #[test]
    fn peak_exponent_keeps_the_stored_image_below_full_scale() {
        // The whole point of the rule: the Q31 image the quantizer consumes is
        // `round(spec * 2^(31 - mdct_scale))`, so its peak must stay under
        // 2^31 for every input. Above the clamp it lands in [2^29, 2^30] by
        // construction, one bit below the saturating line; below it the clamp
        // fixes the exponent and the image is smaller, so it can never
        // saturate either.
        let mut peaks = vec![
            1.0,
            1.000_000_1,
            1.5,
            2.0,
            3.0,
            7.9,
            8.0,
            1023.9,
            1024.0,
            65_536.0,
            1.0e9,
            1.0e30,
            1.0e-20,
            1.0e-40,
        ];
        for k in 0..14 {
            peaks.push(2f64.powi(k));
            peaks.push(2f64.powi(k) * 1.5);
            peaks.push(2f64.powi(-k));
        }
        for p in peaks {
            let m = peak_exponent(p);
            assert!(m >= 0, "peak {p:e}: negative exponent {m}");
            let image = p * pow2(31 - m);
            assert!(
                image <= pow2(30),
                "peak {p:e} m {m}: stored image {image:e} above 2^30"
            );
            if p >= 0.5 {
                assert!(
                    image >= pow2(29),
                    "peak {p:e} m {m}: stored image {image:e} below 2^29 (wasted precision)"
                );
            }
        }
    }

    #[test]
    fn peak_exponent_clamps_at_zero_and_handles_silence() {
        // A silent element never reaches the rule (the caller takes the
        // all-zero shortcut), but the rule itself must be total.
        assert_eq!(peak_exponent(0.0), 0);
        assert_eq!(peak_exponent(-0.0), 0);
        assert_eq!(peak_exponent(f64::NAN), 0);
        // §4.4 order: clamp `ceil(log2(peak))`, then add the margin, so every
        // sub-unity peak resolves to the margin step and never loses it.
        assert_eq!(peak_exponent(0.25), 1);
        assert_eq!(peak_exponent(0.5), 1);
        assert_eq!(peak_exponent(0.75), 1);
        assert_eq!(peak_exponent(1.0e-9), 1);
        // Unnormalized (raw MDCT domain) peaks carry the rule upward.
        assert_eq!(peak_exponent(1.0), 1);
        assert_eq!(peak_exponent(2.0), 2);
        assert_eq!(peak_exponent(1024.0), 11);
        assert_eq!(peak_exponent(1024.5), 12);
    }

    #[test]
    fn peak_exponent_is_one_step_per_octave() {
        // Sanity: a doubling of the peak moves the exponent by exactly one
        // (until the clamp), so the rule tracks level without a scan.
        for k in 1..20 {
            let p = 1.5 * 2f64.powi(k);
            assert_eq!(
                peak_exponent(p * 2.0),
                peak_exponent(p) + 1,
                "octave step at {p:e}"
            );
        }
    }

    #[test]
    fn segment_peak_is_the_magnitude_maximum() {
        assert_eq!(segment_peak(&[]), 0.0);
        assert_eq!(segment_peak(&[0.0, -0.0, 0.0]), 0.0);
        assert_eq!(segment_peak(&[1.0, -3.5, 2.0]), 3.5);
        assert_eq!(segment_peak(&[-7.25]), 7.25);
    }

    // --- Rescale band energy (`05` §6.1) -----------------------------------

    #[test]
    fn rescale_energy_hand_computed_sums() {
        // Two bands, four lines: [1,2]/16 and [3,4]/16 at m = 0.
        let spec = [0.0625, 0.125, 0.1875, 0.25];
        let (e, ld) = energy(&spec, &[0, 2, 4], 2, 0);
        assert_eq!(e.len(), 2);
        assert_eq!(e[0], 5.0 / 256.0);
        assert_eq!(e[1], 25.0 / 256.0);
        assert_close(ld[0], log2frac_f(5.0 / 256.0), 1e-15, "ld band 0");
        assert_close(ld[1], log2frac_f(25.0 / 256.0), 1e-15, "ld band 1");
        // Boundary: round-to-nearest of E_f·2^31 (exact here).
        assert_eq!(fraction_to_stored(e[0]), 5 << 23);
        assert_eq!(fraction_to_stored(e[1]), 25 << 23);
    }

    #[test]
    fn rescale_energy_silence_is_zero_and_sentinel() {
        // All-zero band: E_f = 0 and the Ld is the absolute `05` §6.8
        // sentinel. P2.2 deleted the `finalShift·2/64` lift the old lane
        // applied unconditionally to this sentinel.
        let spec = [0.0; 8];
        let (e, ld) = energy(&spec, &[0, 4, 8], 2, 12);
        assert_eq!(e, vec![0.0, 0.0]);
        assert_eq!(ld, vec![-1.0, -1.0]);
    }

    #[test]
    fn rescale_energy_full_scale_saturates_at_boundary() {
        // Full-scale lines at zero exponent: E_f = 4, so E_f·2^31 = 2^33
        // saturates at the non-negative boundary maximum.
        let spec = [1.0; 4];
        let (e, _ld) = energy(&spec, &[0, 4], 1, 0);
        assert_eq!(e[0], 4.0);
        assert_eq!(fraction_to_stored(e[0]), i32::MAX);
    }

    #[test]
    fn rescale_energy_long_window_1024() {
        // Long window (1024 lines), deterministic ramp; four hand-computed
        // bands. m = 0 makes E_f = E_real exactly.
        let mut spec = [0.0f64; 1024];
        for (j, v) in spec.iter_mut().enumerate() {
            *v = ((j % 7) as f64) - 3.0;
        }
        let offsets = [0u16, 3, 64, 500, 1024];
        let (e, _ld) = energy(&spec, &offsets, 4, 0);
        for b in 0..4 {
            let want: f64 = spec[offsets[b] as usize..offsets[b + 1] as usize]
                .iter()
                .map(|&x| x * x)
                .sum();
            assert_close(e[b], want, 1e-12, &format!("long band {b}"));
        }
        // m = 12 scales the same net energy by 2^(−24).
        let (e_shifted, _) = energy(&spec, &offsets, 4, 12);
        for b in 0..4 {
            assert_close(
                e_shifted[b],
                e[b] * pow2(-24),
                1e-18,
                &format!("long m12 band {b}"),
            );
        }
    }

    #[test]
    fn rescale_energy_short_window_128() {
        // Short windows (8 × 128 lines): per-window fraction energy
        // follows the same net formula. Use a window-varying signal and a
        // hand-computed two-band split.
        let mut spec = [0.0f64; 1024];
        for w in 0..8 {
            for j in 0..128 {
                spec[w * 128 + j] = if j < 2 {
                    (w + 1) as f64
                } else if j < 4 {
                    -1.0
                } else {
                    0.0
                };
            }
        }
        let offsets = [0u16, 2, 4];
        for w in 0..8 {
            let win = &spec[w * 128..(w + 1) * 128];
            let (e, ld) = energy(win, &offsets, 2, 0);
            let a = (w + 1) as f64;
            assert_close(e[0], 2.0 * a * a, 1e-12, &format!("short w{w} b0"));
            assert_close(e[1], 2.0, 1e-12, &format!("short w{w} b1"));
            assert_close(ld[0], log2frac_f(2.0 * a * a), 1e-15, "short ld0");
            assert_close(ld[1], log2frac_f(2.0), 1e-15, "short ld1");
        }
    }

    #[test]
    fn rescale_energy_exponent_steps_are_powers_of_two() {
        // Deleting `finalShift` relies on the exponent being a pure power-of-
        // two scale of the same physical energy: E_f(m + k) = E_f(m) · 2^(−2k)
        // and ld(m + k) = ld(m) − 2k/64, exactly.
        let spec = [0.0625, 0.125, 0.1875, 0.25, -1.5, 3.25];
        let offsets = [0u16, 3, 6];
        let (e0, ld0) = energy(&spec, &offsets, 2, 6);
        for k in 1..=6 {
            let (e1, ld1) = energy(&spec, &offsets, 2, 6 + k);
            for b in 0..2 {
                assert_eq!(e1[b], e0[b] * pow2(-2 * k), "band {b} k {k}: exact");
                assert_close(
                    ld1[b],
                    ld0[b] - k as f64 * 2.0 / 64.0,
                    1e-15,
                    &format!("band {b} k {k} Ld"),
                );
            }
        }
    }

    #[test]
    fn rescale_ld_is_the_log2_of_the_fraction_energy() {
        // The deleted representation lane computed
        // `log2(E_raw_f)/64 − scale0·2/64 + finalShift·2/64`; the two
        // corrections cancel exactly, so the surviving value is the plain
        // `log2(E_f)/64`. Anything else would move the threshold lane.
        let spec = [0.5, -0.25, 0.125, 0.0625, 1.0, -2.0, 3.0, 0.0];
        let offsets = [0u16, 2, 5, 8];
        let m = 7;
        let (e, ld) = energy(&spec, &offsets, 3, m);
        for b in 0..3 {
            assert_eq!(ld[b], ld_of_fraction(e[b]));
            if e[b] > 0.0 {
                assert_close(ld[b], e[b].log2() / 64.0, 0.0, &format!("band {b}"));
            }
        }
    }

    #[test]
    fn rescale_ld_matches_q31_mirror_on_clean_bands() {
        // Exponent-aligned Q31 mirror check: the Q31 raw scaled sum, brought
        // back to the physical energy and re-normalized at the same exponent,
        // must reproduce the float energy inside the `05` §9.2 envelope.
        // The Q31 lane's own `maxScale` scaffolding is a reference-side
        // quantity here, not an input to the float kernel.
        let spec = [0.5, -0.25, 0.125, 0.0625, 1.0, -2.0, 3.0, 0.25];
        let offsets = [0u16, 2, 5, 8];
        let m = 7;
        let active = 3;
        let q = q31_energy::map_spectrum_to_q31(&spec, m);
        let mut max_scale = Vec::new();
        q31_energy::max_scale_spec_into(&q, &offsets, active, &mut max_scale);
        let mut e_raw = Vec::new();
        q31_energy::check_band_energy_into(&q, &max_scale, &offsets, active, &mut e_raw);
        let (e_fpe, _ld) = energy(&spec, &offsets, active, m);
        for b in 0..active {
            // `E_real = e_raw · 2^(2m − 32 − 2·scale0)`; `E_f = E_real · 2^(−2m)`.
            let scale0 = (max_scale[b] - 4).max(0);
            let e_real_q31 = e_raw[b] as f64 * pow2(2 * m - 31 - 2 * scale0);
            let e_f_q31 = e_real_q31 * pow2(-2 * m);
            let sum_abs: f64 = q[offsets[b] as usize..offsets[b + 1] as usize]
                .iter()
                .map(|&v| (v as f64).abs())
                .sum();
            // Mapping/accumulation bound in stored units, carried into the
            // fraction energy domain through the same conversion.
            let n = (offsets[b + 1] - offsets[b]) as f64;
            let tol_stored = sum_abs * pow2(-30) + n * pow2(-32) + 1.5;
            let tol = tol_stored * pow2(2 * m - 31 - 2 * scale0) * pow2(-2 * m);
            assert!(
                (e_fpe[b] - e_f_q31).abs() <= tol.max(e_f_q31.abs() / 500.0 + 1e-30),
                "band {b}: fpe {:.9e} q31 {:.9e} (tol {:.3e})",
                e_fpe[b],
                e_f_q31,
                tol
            );
        }
    }

    #[test]
    fn rescale_ld_pins_q31_truncation_sentinel_divergence() {
        // Class A (mapping-to-zero): a physical band energy below half an LSB
        // of the Q31 image stores 0 on the Q31 side while the float lane keeps
        // the positive value and a finite Ld. The sentinel class is decided by
        // the stored state, never by an Ld crossing.
        let m = 12;
        let spec = [
            1.0 / 4_194_304.0,
            -1.0 / 4_194_304.0,
            0.5 / 4_194_304.0,
            0.0,
        ];
        let q = q31_energy::map_spectrum_to_q31(&spec, m);
        assert!(q.iter().all(|&v| v == 0), "class A setup: all lines zero");
        let (e_fpe, ld_fpe) = energy(&spec, &[0, 4], 1, m);
        assert!(e_fpe[0] > 0.0, "class A: float energy stays positive");
        assert!(ld_fpe[0].is_finite(), "class A: float Ld is finite");
        assert_eq!(
            fraction_to_stored(e_fpe[0]),
            0,
            "class A: the boundary image is still zero"
        );
    }

    // --- TNS energy recompute (`05` §6.2) ---------------------------------

    #[test]
    fn tns_long_hand_computed_sums() {
        // Two bands, four lines: [1,2]/16 and [3,4]/16 at m = 0.
        let spec = [0.0625, 0.125, 0.1875, 0.25];
        let (e, ld) = tns_long(&spec, &[0, 2, 4], 2, 0);
        assert_eq!(e.len(), 2);
        assert_close(e[0], 5.0 / 256.0, 1e-18, "tns long e0");
        assert_close(e[1], 25.0 / 256.0, 1e-18, "tns long e1");
        assert_close(ld[0], log2frac_f(5.0 / 256.0), 1e-15, "tns long ld0");
        assert_close(ld[1], log2frac_f(25.0 / 256.0), 1e-15, "tns long ld1");
        // Same exponent steps as the rescale kernel.
        let (e12, ld12) = tns_long(&spec, &[0, 2, 4], 2, 12);
        assert_eq!(e12[0], e[0] * pow2(-24));
        assert_close(ld12[0], ld[0] - 12.0 * 2.0 / 64.0, 1e-15, "tns m12 ld0");
    }

    #[test]
    fn tns_short_hand_computed_sums() {
        // Same spectrum as the long hand-computed case; short computes the
        // same net fraction energy and leaves the Ld lane untouched.
        let spec = [0.0625, 0.125, 0.1875, 0.25];
        let mut ld = vec![-0.25, 0.125];
        let before = ld.clone();
        let e = tns_short(&spec, &[0, 2, 4], 2, 0, &mut ld);
        assert_close(e[0], 5.0 / 256.0, 1e-18, "tns short e0");
        assert_close(e[1], 25.0 / 256.0, 1e-18, "tns short e1");
        assert_eq!(ld, before, "short leaves Ld untouched (C quirk)");
    }

    #[test]
    fn tns_silence_and_sentinel_cases() {
        // All-zero band: float energy 0; long Ld is the absolute sentinel.
        let spec = [0.0; 8];
        let (e, ld) = tns_long(&spec, &[0, 4, 8], 2, 12);
        assert_eq!(e, vec![0.0, 0.0]);
        assert_eq!(ld, vec![-1.0, -1.0]);
        // A single line: E_f is the square of that line at the exponent.
        let spec = [0.0, 0.0, 3.0, 0.0];
        let (e, ld) = tns_long(&spec, &[0, 4], 1, 3);
        assert_close(e[0], 9.0 * pow2(-6), 1e-18, "single line");
        assert_close(ld[0], (9.0 * pow2(-6)).log2() / 64.0, 1e-15, "single Ld");
    }

    #[test]
    fn tns_energy_is_the_pure_sum_of_squares() {
        // The kernel is exactly `\u03a3 x\u00b2 · 2^(−2m)`; no headroom
        // normalization, no shift accounting. Long and short agree on the
        // energy and differ only in the Ld lane.
        let mut spec = [0.0f64; 1024];
        for (j, v) in spec.iter_mut().enumerate() {
            *v = ((j % 11) as f64 - 5.0) * 0.375;
        }
        let offsets = [0u16, 16, 128, 700, 1024];
        let m = 9;
        for short in [false, true] {
            let mut e = vec![0.0f64; 4];
            let mut ld = vec![-1.0f64; 4];
            tns_recompute_energy_into(&spec, &offsets, 4, m, short, &mut e, &mut ld);
            for b in 0..4 {
                let want: f64 =
                    spec[offsets[b] as usize..offsets[b + 1] as usize]
                        .iter()
                        .map(|&x| x * x)
                        .sum::<f64>()
                        * pow2(-2 * m);
                assert_close(e[b], want, 0.0, &format!("b{b} short={short}"));
                if !short {
                    assert_eq!(ld[b], ld_of_fraction(e[b]));
                }
            }
            if short {
                assert_eq!(ld, vec![-1.0; 4], "short leaves Ld untouched");
            }
        }
    }

    #[test]
    fn tns_long_window_1024_and_short_window_128() {
        // Long and short window shapes take the same path; only the window
        // length and the Ld quirk differ.
        let mut long = [0.0f64; 1024];
        for (j, v) in long.iter_mut().enumerate() {
            *v = ((j % 9) as f64) - 4.0;
        }
        let loff = [0u16, 40, 400, 1024];
        let (e, ld) = tns_long(&long, &loff, 3, 11);
        for b in 0..3 {
            let want: f64 = long[loff[b] as usize..loff[b + 1] as usize]
                .iter()
                .map(|&x| x * x)
                .sum::<f64>()
                * pow2(-22);
            assert_close(e[b], want, 1e-16, &format!("long b{b}"));
            assert_eq!(ld[b], ld_of_fraction(e[b]));
        }
        let mut short = [0.0f64; 128];
        for (j, v) in short.iter_mut().enumerate() {
            *v = ((j % 5) as f64) - 2.0;
        }
        let soff = [0u16, 8, 16];
        let mut ld = vec![-1.0f64; 2];
        let e = tns_short(&short, &soff, 2, 9, &mut ld);
        for b in 0..2 {
            let want: f64 = short[soff[b] as usize..soff[b + 1] as usize]
                .iter()
                .map(|&x| x * x)
                .sum::<f64>()
                * pow2(-18);
            assert_close(e[b], want, 1e-16, &format!("short b{b}"));
        }
    }

    // --- Q31 differential (exponent-aligned) --------------------------------

    fn ld_to_e(ld: f64) -> f64 {
        if ld <= -1.0 {
            0.0
        } else {
            2f64.powf(ld * 64.0 + 31.0)
        }
    }

    /// Per-band derived tolerance in **stored** units, `05` §9.2 adapted to
    /// §6.2: the Q31 lane's own shift (`shift_bits`) and headroom
    /// (`max_scale`) are reference-side quantities used only to bound its
    /// arithmetic here.
    fn tns_tol(
        x_q31: &[i32],
        offsets: &[u16],
        band: usize,
        max_scale: i32,
        shift_bits: i32,
        short: bool,
        e_ref: i32,
    ) -> (f64, f64, f64, f64, i32, f64) {
        let n = (offsets[band + 1] - offsets[band]) as f64;
        let sum_abs: f64 = x_q31[offsets[band] as usize..offsets[band + 1] as usize]
            .iter()
            .map(|&v| (v as f64).abs())
            .sum();
        let (q, s_b) = if short {
            let s = (2 * (max_scale - 3) - 1).clamp(-31, 31);
            let q = sum_abs * pow2(-31) + n * pow2(-33);
            (q, s)
        } else {
            let leading = max_scale - 4;
            let s = (2 * (leading + shift_bits)).min(31);
            let q = sum_abs * pow2(-31 - 2 * shift_bits) + n * pow2(-33 - 2 * shift_bits);
            (q, s)
        };
        let t = 2.0 * n * pow2(-s_b);
        let r = 1.5;
        let tol = (32.0f64).max(q + t + r) + (e_ref as f64).abs() / 500.0;
        (tol, q, t, r, s_b, sum_abs)
    }

    #[test]
    fn tns_q31_fpe_differential_long_with_envelope_and_ld() {
        // The float lane has no shift accounting any more, so the differential
        // aligns the two domains by exact powers of two: the Q31 `shiftBits`
        // only decides the stored exponent, not the value.
        let spec: [f64; 16] = [
            0.0, 0.25, -0.5, 0.75, 1.0, 0.0, 0.0, 0.0, -0.5, 0.25, 0.125, 0.0, 0.0, 0.0, 0.0, 0.0,
        ];
        let offsets = [0u16, 4, 8, 16];
        let m = 12;
        let active = 3;
        let q = q31_energy::map_spectrum_to_q31(&spec, m);
        let mut max_scale = Vec::new();
        q31_energy::max_scale_spec_into(&q, &offsets, active, &mut max_scale);
        let mut e_q31 = Vec::new();
        let mut ld_q31 = Vec::new();
        let mut pre = Vec::new();
        let shift = q31_energy::band_energy_long_into(
            &q,
            &max_scale,
            &offsets,
            active,
            &mut pre,
            &mut e_q31,
            &mut ld_q31,
        );
        let (e_fpe, ld_fpe) = tns_long(&spec, &offsets, active, m);
        let mut max_util = 0.0f64;
        for b in 0..active {
            // Align the float energy to the Q31 stored exponent (`shift`).
            let e_aligned = fraction_to_stored(e_fpe[b] * pow2(-2 * shift));
            let delta = (e_aligned as i64 - e_q31[b] as i64).abs();
            let (tol, q_term, t_term, r_term, s_b, sum_abs) =
                tns_tol(&q, &offsets, b, max_scale[b], shift, false, e_q31[b]);
            let util = delta as f64 / tol;
            max_util = max_util.max(util);
            // The Q31 guarded Ld carries `−shiftBits·2/64`; the float Ld does
            // not, so compare after removing the exponent difference.
            let abs_ld = (ld_fpe[b] + shift as f64 * 2.0 / 64.0 - ld_q31[b]).abs();
            println!(
                "TNS-long diff b{b}: q31={} fpe_aligned={} delta={} tol={:.3} (Q={:.3} T={:.3} R={:.3} s_b={s_b} sum_abs={sum_abs:.0}) Ld q31={:.6} fpe={:.6} dLd={:.3e}",
                e_q31[b], e_aligned, delta, tol, q_term, t_term, r_term, ld_q31[b], ld_fpe[b], abs_ld
            );
            assert!(
                delta as f64 <= tol,
                "band {b}: delta {delta} exceeds N-4 tol {tol:.3} (q31 {} fpe {})",
                e_q31[b],
                e_aligned
            );
            assert!(
                (ld_to_e(ld_fpe[b] + shift as f64 * 2.0 / 64.0) - ld_to_e(ld_q31[b])).abs()
                    <= tol.max(32.0),
                "band {b}: Ld energy-domain divergence"
            );
            assert!(
                abs_ld < 1e-6,
                "band {b}: absolute Ld {abs_ld:.3e} exceeds clean-band bound"
            );
        }
        println!("TNS-long N-4 max_util={max_util:.6} shift={shift}");
        assert!(max_util < 1.0, "envelope must not be vacuous");
    }

    #[test]
    fn tns_q31_fpe_differential_short_with_envelope() {
        // Short differential: energy comparison with the N-4 envelope; the Ld
        // lane is asserted untouched on both sides.
        let spec: [f64; 8] = [0.5, -0.25, 0.125, 0.75, 1.0, -1.0, 0.5, 0.25];
        let offsets = [0u16, 4, 8];
        let m = 9;
        let active = 2;
        let q = q31_energy::map_spectrum_to_q31(&spec, m);
        let mut max_scale = Vec::new();
        q31_energy::max_scale_spec_into(&q, &offsets, active, &mut max_scale);
        let mut e_q31 = Vec::new();
        q31_energy::band_energy_short_into(&q, &max_scale, &offsets, active, &mut e_q31);
        let mut ld = vec![0.111, -0.222];
        let ld_before = ld.clone();
        let e_fpe = tns_short(&spec, &offsets, active, m, &mut ld);
        assert_eq!(ld, ld_before, "short Ld untouched in differential");
        let mut max_util = 0.0f64;
        for b in 0..active {
            let e_aligned = fraction_to_stored(e_fpe[b]);
            let delta = (i64::from(e_aligned) - i64::from(e_q31[b])).abs();
            let (tol, q_term, t_term, r_term, s_b, sum_abs) =
                tns_tol(&q, &offsets, b, max_scale[b], 0, true, e_q31[b]);
            let util = delta as f64 / tol;
            max_util = max_util.max(util);
            println!(
                "TNS-short diff b{b}: q31={} fpe_aligned={} delta={} tol={:.3} (Q={:.3} T={:.3} R={:.3} s_b={s_b} sum_abs={sum_abs:.0})",
                e_q31[b], e_aligned, delta, tol, q_term, t_term, r_term
            );
            assert!(
                delta as f64 <= tol,
                "short band {b}: delta {delta} exceeds tol {tol:.3}"
            );
        }
        println!("TNS-short N-4 max_util={max_util:.6}");
        assert!(max_util < 1.0);
    }

    #[test]
    fn tns_a17_fixture_exercises_short_window_tns_recompute() {

        // A-17 narrow scope: the resynthesized `fpe-tns-active-short-stereo`
        // fixture must genuinely drive short windows with TNS recompute
        // (element-global tns_active true on short windows). Additive check:
        // runs the Q31 reference engine over the fixture and asserts short
        // frames and TNS-active short windows are observed.
        use crate::aac_enc::block_switch::{BlockSwitch, WindowSequence};
        use crate::aac_enc::psy::{ChannelInput, PsyChannel, PsyScratch, PsyTables};
        use crate::aac_enc::testdata;
        use crate::aac_enc::transform::ChannelTransform;

        let name = "fpe-tns-active-short-stereo";
        let fixture = testdata::fixture_samples(name);
        assert_eq!(fixture.len(), 2, "stereo fixture");
        assert_eq!(fixture[0].len(), 48000, "1.0 s @48k");
        assert_eq!(fixture[1].len(), 48000);
        // Determinism probe: first sample is exact zero (gate open but the
        // 8 kHz sine starts at phase 0); the gate boundary at 4800 is
        // silence; a mid-gate off-zero-crossing sample carries the tone.
        assert_eq!(fixture[0][0], 0);
        assert_eq!(fixture[0][4800], 0, "gate boundary is silence");
        assert_ne!(fixture[0][1201], 0, "tone present inside gate");

        let channels = 2;
        let sr = testdata::fixture_sample_rate(name);
        assert_eq!(sr, 48000);
        let (ch_br, tns_br) = (96000, 192000);
        let ((lcfg, _), (scfg, _)) = testdata::load_cfg(sr, ch_br);
        let tables =
            PsyTables::for_rate(sr, ch_br, tns_br, 19293, lcfg.min_snr_ld, scfg.min_snr_ld)
                .expect("tables build");
        let mut switches: Vec<BlockSwitch> = (0..channels).map(|_| BlockSwitch::new()).collect();
        let mut transforms: Vec<ChannelTransform> =
            (0..channels).map(|_| ChannelTransform::new()).collect();
        let mut ch_state: Vec<PsyChannel> = (0..channels)
            .map(|_| PsyChannel::new(tables.long_cfg.pcm_quant_q31()))
            .collect();
        let mut ws = PsyScratch::default();
        let n = fixture[0].len().div_ceil(1024) + 2;
        let mut short_frames = 0usize;
        let mut tns_recompute_windows = 0usize;
        let mut tns_shift_nonzero = 0usize;
        for f in 0..n {
            let fresh: Vec<[i16; 1024]> = (0..channels)
                .map(|c| {
                    let mut block = [0i16; 1024];
                    for (i, v) in block.iter_mut().enumerate() {
                        let t = f * 1024 + i;
                        *v = if t < fixture[c].len() {
                            fixture[c][t]
                        } else {
                            0
                        };
                    }
                    block
                })
                .collect();
            for (sw, fr) in switches.iter_mut().zip(fresh.iter()) {
                sw.process(fr, false);
            }
            {
                let (l, r) = switches.split_at_mut(1);
                BlockSwitch::synchronize_pair(&mut l[0], &mut r[0]);
            }
            let mut specs: Vec<[f64; 1024]> = Vec::with_capacity(channels);
            let mut seqs = Vec::with_capacity(channels);
            let mut groupings = Vec::with_capacity(channels);
            for (ch, (tr, sw)) in transforms.iter_mut().zip(switches.iter()).enumerate() {
                let o = tr
                    .process(&fresh[ch], sw.sequence(), sw.shape())
                    .expect("mdct");
                let mut spec = [0.0f64; 1024];
                for (d, s) in spec.iter_mut().zip(o.iter()) {
                    *d = *s as f64;
                }
                specs.push(spec);
                seqs.push(sw.sequence());
                groupings.push(sw.grouping());
            }
            let (head, tail) = specs.split_at_mut(1);
            let lin = ChannelInput {
                spectrum: &mut head[0],
                seq: seqs[0],
                grouping: groupings[0],
                is_lfe: false,
            };
            let rin = ChannelInput {
                spectrum: &mut tail[0],
                seq: seqs[1],
                grouping: groupings[1],
                is_lfe: false,
            };
            let (pl, pr) = ch_state.split_at_mut(1);
            let (ol, _, _) = crate::aac_enc::psy::process_pair_reuse(
                &mut pl[0],
                Some(&mut pr[0]),
                lin,
                Some(rin),
                &tables,
                &mut ws,
            );
            if seqs[0] == WindowSequence::Short {
                short_frames += 1;
                // TNS recompute runs per TNS-active window; the Q31 output
                // exposes it via per-channel TNS state and nrgScaling.
                let active_any = pl[0]
                    .tns_state()
                    .active
                    .iter()
                    .chain(pr[0].tns_state().active.iter())
                    .any(|a| a[0] || a[1]);
                if active_any {
                    tns_recompute_windows += 1;
                }
            }
            if ol.tns_shift != 0 {
                tns_shift_nonzero += 1;
            }
        }
        println!(
            "A-17 {name}: frames={n} short={short_frames} tns_active_short_windows={tns_recompute_windows} tns_shift_nonzero={tns_shift_nonzero}"
        );
        assert!(
            short_frames > 0,
            "A-17: fixture must produce short windows (got 0)"
        );
        assert!(
            tns_recompute_windows > 0,
            "A-17: fixture must exercise short-window TNS recompute (got 0 TNS-active short windows)"
        );
        // Production reachability note (A-14/F-6): short elements never carry
        // a nonzero element-global tnsSpecShift; the TNS recompute still runs
        // per active window with shiftBits = 0.
        assert_eq!(
            tns_shift_nonzero, 0,
            "A-17: short-element tns_shift must stay 0 (structural)"
        );
    }
}
