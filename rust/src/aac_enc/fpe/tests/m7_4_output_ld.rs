//! Ferrite: part of a Third-Party Modified Version of the Fraunhofer FDK AAC
//! Codec Library for Android. Modifications and Rust implementation copyright
//! © 2025–2026 Jeroen Steenvoorde. Modification notice date: 2026-12-03.
//! Package: ferrite-aac (package license FDK-AAC); see rust/NOTICE for the full license text.
//! M7.4 (FPE-7.4) focused tests — output Ld formulas and assembly (OD-20).
//!
//! Scope: verification only. The `05` §6.8 Ld conventions are already
//! implemented by `psy::grouped_ld` / `psy::grouped_ld_clamped` (the stored
//! `i32` is the §7 fraction image of `E_f`/`T_f`), and the long `maxSfb`
//! floor by `fpe/output.rs::assemble_channel` (M7.2). These tests pin the
//! formulas and the assembly rule; no production arithmetic changes.

use crate::aac_enc::psy::{grouped_ld, grouped_ld_clamped};
use crate::aac_enc::sfb::{BlockKind, SfbConfig, THRESHOLD_LD_FLOOR};
use crate::aac_enc::fpe::thresholds::FpePreEchoState;

use super::super::output::assemble_channel;

const Q31_DENOM: f64 = 2_147_483_648.0;

fn cfg(kind: BlockKind) -> SfbConfig {
    SfbConfig::new(48000, kind, 96000, 19293, true, true).expect("sfb config")
}

#[test]
fn m74_grouped_energy_ld_formula_and_sentinel() {
    let stored = [1i32, 2, 3, 1 << 20, i32::MAX, 0, -5];
    let ld = grouped_ld(&stored);
    for (i, &v) in stored.iter().enumerate() {
        if v <= 0 {
            assert_eq!(ld[i], -1.0, "stored {v} sentinel");
        } else {
            let want = (v as f64 / Q31_DENOM).log2() / 64.0;
            assert_eq!(ld[i].to_bits(), want.to_bits(), "stored {v} formula");
        }
    }
}

#[test]
fn m74_threshold_ld_floor() {
    // The threshold Ld is the energy Ld clamped at -33/64. Use tiny stored
    // values whose Ld is below the floor, and larger ones above it.
    let stored = [1i32, 2, 1 << 20, i32::MAX, 0];
    let ld = grouped_ld_clamped(&stored);
    for (i, &v) in stored.iter().enumerate() {
        let raw = if v <= 0 {
            -1.0
        } else {
            (v as f64 / Q31_DENOM).log2() / 64.0
        };
        let want = raw.max(THRESHOLD_LD_FLOOR);
        assert_eq!(ld[i].to_bits(), want.to_bits(), "stored {v} clamped");
        assert!(
            ld[i] >= THRESHOLD_LD_FLOOR,
            "stored {v}: Ld below the -33/64 floor"
        );
    }
    // Non-vacuity: at least one value must actually be clamped.
    assert!(
        ld.iter().any(|&v| v == THRESHOLD_LD_FLOOR),
        "test must exercise the floor"
    );
    // Exact clamped value for the zero sentinel (below-floor path).
    assert_eq!(
        grouped_ld_clamped(&[0, -1]),
        vec![THRESHOLD_LD_FLOOR, THRESHOLD_LD_FLOOR],
        "sentinel must clamp to the exact floor"
    );
}

fn assemble_long(spectrum: &[f64]) -> crate::aac_enc::psy::ChannelOutput {
    let conf = cfg(BlockKind::Long);
    let active = conf.sfb_active();
    let preecho_f = FpePreEchoState::new_from_stored_pcm(conf.pcm_quant_q31());
    let thr = vec![vec![1000i32; active]];
    let en = vec![vec![2000i32; active]];
    let spread = vec![vec![3000i32; active]];
    let maxsc = vec![vec![12i32; active]];
    let eld = vec![vec![-0.5f64; active]];
    let ms = vec![vec![0i32; active]];
    let min_snr = vec![0i32; conf.sfb_count()];
    assemble_channel(
        &preecho_f,
        &thr,
        &en,
        &eld,
        &spread,
        &maxsc,
        spectrum,
        &conf,
        false,
        active,
        12,
        0,
        0,
        (1u8, [1u8, 0, 0, 0]),
        &ms,
        &min_snr,
    )
}

#[test]
fn m74_long_max_sfb_floor_and_top_band() {
    let conf = cfg(BlockKind::Long);
    let active = conf.sfb_active();
    // All-zero spectrum: maxSfb is the min(5, active) floor.
    let zeros = vec![0.0f64; 1024];
    let out = assemble_long(&zeros);
    assert_eq!(
        out.max_sfb_per_group,
        5.min(active),
        "all-zero long maxSfb floor"
    );

    // Non-zero line in a high band: maxSfb = that band + 1.
    let k = (active - 1).min(20);
    let offsets = conf.offsets();
    let mut spec = vec![0.0f64; 1024];
    spec[offsets[k] as usize] = 1.0;
    let out = assemble_long(&spec);
    assert_eq!(out.max_sfb_per_group, k + 1, "top non-zero band maxSfb");
}

#[test]
fn m74_long_threshold_ld_is_present_and_floored() {
    let out = assemble_long(&vec![0.0f64; 1024]);
    let tld = out.threshold_ld.expect("long threshold_ld");
    assert_eq!(
        tld.len(),
        cfg(BlockKind::Long).sfb_active(),
        "threshold_ld len"
    );
    for (i, &v) in tld.iter().enumerate() {
        assert!(
            v >= THRESHOLD_LD_FLOOR,
            "threshold_ld[{i}] = {v} below the -33/64 floor"
        );
    }
}
