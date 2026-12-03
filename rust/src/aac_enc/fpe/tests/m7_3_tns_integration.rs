//! Ferrite: part of a Third-Party Modified Version of the Fraunhofer FDK AAC
//! Codec Library for Android. Modifications and Rust implementation copyright
//! © 2025–2026 Jeroen Steenvoorde. Modification notice date: 2026-12-03.
//! Package: ferrite-aac (package license FDK-AAC); see rust/NOTICE for the full license text.
//! M7.3 (FPE-7.3) focused tests — TNS integration and the bit-identical
//! stack-array filter (OD-19).
//!
//! Scope: the M7.3 change replaced the per-filter `Vec<f64>` allocations in
//! [`crate::aac_enc::tns::encode`] / `parcor_to_lpc` with fixed `[f64; 12]`
//! stack arrays. These tests assert the filtered spectrum is **bit-identical**
//! to a reference implementation of the previous Vec-based algorithm for
//! several orders, and that the `num_filters == 0` early-out leaves the
//! spectrum untouched. The TNS value lane itself was already float (M3);
//! no numerical change is introduced.

use crate::aac_enc::sfb_tables::TNS_ENC_COEF_4;
use crate::aac_enc::tns::{self, TnsChannel, TnsConfig, HI, LO};

/// Reference implementation of the previous Vec-based `parcor_to_lpc`.
fn ref_parcor_to_lpc(parcor: &[f64], order: usize) -> Vec<f64> {
    let mut a = vec![0.0f64; order];
    if order == 0 {
        return a;
    }
    a[0] = parcor[0];
    for i in 1..order {
        for j in 0..i / 2 {
            let t1 = a[j];
            let t2 = a[i - 1 - j];
            a[j] = t1 + parcor[i] * t2;
            a[i - 1 - j] = t2 + parcor[i] * t1;
        }
        if i & 1 == 1 {
            let m = i / 2;
            a[m] += parcor[i] * a[m];
        }
        a[i] = parcor[i];
    }
    a
}

/// Reference implementation of the previous `encode` inner loop (one filter,
/// no merge), using the Vec-based LPC.
fn ref_encode(spectrum: &mut [f64], info: &TnsChannel, config: &TnsConfig) {
    let (s0, s1) = (config.start_line[HI], config.stop_line);
    let order = info.order[0][0];
    let mut parcor = [0.0f64; 12];
    for i in 0..order {
        parcor[i] = TNS_ENC_COEF_4[(info.coef[0][0][i] + 8) as usize];
    }
    let lpc = ref_parcor_to_lpc(&parcor, order);
    let mut hist = vec![0.0f64; order];
    for n in s0..s1.min(spectrum.len()) {
        let x = spectrum[n];
        let mut y = x;
        for m in 0..order {
            y += lpc[m] * hist[m];
        }
        for m in (1..order).rev() {
            hist[m] = hist[m - 1];
        }
        hist[0] = x;
        spectrum[n] = y;
    }
}

fn test_config() -> (TnsConfig, TnsChannel) {
    let sfb = crate::aac_enc::sfb::SfbConfig::new(
        48000,
        crate::aac_enc::sfb::BlockKind::Long,
        96000,
        19293,
        true,
        true,
    )
    .expect("sfb config");
    let config = TnsConfig::new(48000, 96000, true, sfb.offsets(), sfb.sfb_active());
    let mut info = TnsChannel::new();
    info.num_filters[0] = 1;
    info.coef_res[0] = 4;
    (config, info)
}

fn det_spectrum() -> [f64; 1024] {
    let mut s = [0.0f64; 1024];
    for (i, v) in s.iter_mut().enumerate() {
        *v = ((i % 29) as f64 - 14.0) * 0.001;
    }
    s
}

#[test]
fn m73_stack_filter_matches_reference_for_all_orders() {
    let (config, mut info) = test_config();
    for order in [1usize, 2, 3, 5, 8, 12] {
        info.order[0][0] = order;
        for i in 0..order {
            // Deterministic coefficient indices in the legal [-8, 8) range.
            info.coef[0][0][i] = ((i as i32 * 3 + 1) % 16) - 8;
        }
        let mut got = det_spectrum();
        let mut want = det_spectrum();
        tns::encode(&info, false, &config, &mut got, 0);
        ref_encode(&mut want, &info, &config);
        for (i, (&g, &w)) in got.iter().zip(want.iter()).enumerate() {
            assert_eq!(
                g.to_bits(),
                w.to_bits(),
                "order {order} line {i}: got {g} want {w}"
            );
        }
    }
}

#[test]
fn m73_zero_filter_early_out_leaves_spectrum_untouched() {
    let (config, mut info) = test_config();
    info.num_filters[0] = 0;
    let before = det_spectrum();
    let mut got = before;
    tns::encode(&info, false, &config, &mut got, 0);
    for (i, (&g, &b)) in got.iter().zip(before.iter()).enumerate() {
        assert_eq!(g.to_bits(), b.to_bits(), "line {i} untouched");
    }
}

#[test]
fn m73_merged_and_unmerged_ranges_are_distinct() {
    // Merged uses [LO, stop); unmerged uses [HI, stop). With HI > LO the
    // unfiltered head must remain bit-identical in the unmerged case.
    let (config, mut info) = test_config();
    info.order[0][0] = 2;
    info.coef[0][0][0] = 1;
    info.coef[0][0][1] = -1;
    let before = det_spectrum();

    let mut unmerged = before;
    tns::encode(&info, false, &config, &mut unmerged, 0);
    let hi = config.start_line[HI];
    for i in 0..hi {
        assert_eq!(
            unmerged[i].to_bits(),
            before[i].to_bits(),
            "unmerged head line {i} untouched"
        );
    }

    let mut merged = before;
    tns::encode(&info, true, &config, &mut merged, 0);
    let lo = config.start_line[LO];
    for i in 0..lo {
        assert_eq!(
            merged[i].to_bits(),
            before[i].to_bits(),
            "merged head line {i} untouched"
        );
    }
    // The merged range starts earlier, so at least one line differs.
    assert!(
        (lo..hi).any(|i| merged[i].to_bits() != before[i].to_bits()),
        "merged filter must touch the [LO, HI) range"
    );
}
