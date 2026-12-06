//! Ferrite: part of a Third-Party Modified Version of the Fraunhofer FDK AAC
//! Codec Library for Android. Modifications and Rust implementation copyright
//! © 2025–2026 Jeroen Steenvoorde. Modification notice date: 2026-12-03.
//! Package: ferrite-aac (package license FDK-AAC); see rust/NOTICE for the full license text.
//! M7.2 (FPE-7.2) focused tests — FPE-owned grouping/output assembly
//! (`docs/fpe/05` §6.7; OD-18 bounded decision).
//!
//! Scope: the M7.2 swap moved the assembly flow into
//! [`super::super::output::assemble_channel`], reusing the exact integer
//! regroup ([`crate::aac_enc::psy::group_short_channel`]), the exact
//! `calc_ld_data` grouped MS-Ld, and the shared grouped-Ld helpers. The
//! path is **bit-identical by construction** to
//! [`crate::aac_enc::psy::finish_channel`]; these tests assert that on
//! short and long, mono and stereo-shaped inputs.

use crate::aac_enc::psy::{finish_channel, ChannelOutput, GroupedOutput};
use crate::aac_enc::sfb::{BlockKind, SfbConfig};
use crate::aac_enc::fpe::thresholds::FpePreEchoState;
use crate::aac_enc::thresholds::PreEchoState;

use super::super::output::assemble_channel;

fn cfg(kind: BlockKind) -> SfbConfig {
    SfbConfig::new(48000, kind, 96000, 19293, true, true).expect("sfb config")
}

fn assert_grouped_bit_eq(a: &GroupedOutput, b: &GroupedOutput, tag: &str) {
    assert_eq!(a.energies, b.energies, "{tag} grouped.energies");
    assert_eq!(a.thresholds, b.thresholds, "{tag} grouped.thresholds");
    assert_eq!(a.spread, b.spread, "{tag} grouped.spread");
    assert_eq!(a.offsets, b.offsets, "{tag} grouped.offsets");
    assert_eq!(a.min_snr, b.min_snr, "{tag} grouped.min_snr");
    assert_eq!(
        a.max_sfb_per_group, b.max_sfb_per_group,
        "{tag} grouped.max_sfb_per_group"
    );
    assert_eq!(a.ms_energies, b.ms_energies, "{tag} grouped.ms_energies");
    assert_eq!(a.ms_ld, b.ms_ld, "{tag} grouped.ms_ld");
    assert_eq!(a.spectrum, b.spectrum, "{tag} grouped.spectrum");
    for (i, (&x, &y)) in a.energy_ld.iter().zip(b.energy_ld.iter()).enumerate() {
        assert_eq!(x.to_bits(), y.to_bits(), "{tag} grouped.energy_ld[{i}]");
    }
    for (i, (&x, &y)) in a.threshold_ld.iter().zip(b.threshold_ld.iter()).enumerate() {
        assert_eq!(x.to_bits(), y.to_bits(), "{tag} grouped.threshold_ld[{i}]");
    }
}

fn assert_channel_bit_eq(a: &ChannelOutput, b: &ChannelOutput, tag: &str) {
    assert_eq!(a.mdct_scale, b.mdct_scale, "{tag} mdct_scale");
    assert_eq!(a.final_shift, b.final_shift, "{tag} final_shift");
    assert_eq!(a.tns_shift, b.tns_shift, "{tag} tns_shift");
    assert_eq!(a.nrg_scaling, b.nrg_scaling, "{tag} nrg_scaling");
    assert_eq!(a.maxscale, b.maxscale, "{tag} maxscale");
    assert_eq!(a.energies, b.energies, "{tag} energies");
    assert_eq!(a.thresholds, b.thresholds, "{tag} thresholds");
    assert_eq!(a.spread, b.spread, "{tag} spread");
    assert_eq!(a.nm1, b.nm1, "{tag} nm1");
    assert_eq!(a.m_nm1, b.m_nm1, "{tag} m_nm1");
    assert_eq!(a.calc_pre_echo, b.calc_pre_echo, "{tag} calc_pre_echo");
    assert_eq!(
        a.max_sfb_per_group, b.max_sfb_per_group,
        "{tag} max_sfb_per_group"
    );
    for (w, (x, y)) in a.energy_ld.iter().zip(b.energy_ld.iter()).enumerate() {
        for (i, (&g, &h)) in x.iter().zip(y.iter()).enumerate() {
            assert_eq!(g.to_bits(), h.to_bits(), "{tag} energy_ld w{w}[{i}]");
        }
    }
    match (&a.grouped, &b.grouped) {
        (Some(g), Some(h)) => assert_grouped_bit_eq(g, h, tag),
        (None, None) => {}
        _ => panic!("{tag}: grouped presence differs"),
    }
    match (&a.threshold_ld, &b.threshold_ld) {
        (Some(x), Some(y)) => {
            for (i, (&g, &h)) in x.iter().zip(y.iter()).enumerate() {
                assert_eq!(g.to_bits(), h.to_bits(), "{tag} threshold_ld[{i}]");
            }
        }
        (None, None) => {}
        _ => panic!("{tag}: threshold_ld presence differs"),
    }
}

fn det_i32(len: usize, seed: i32) -> Vec<i32> {
    (0..len)
        .map(|i| ((i as i32 * 37 + seed).rem_euclid(1_000_000)) + 1)
        .collect()
}

fn det_f64(len: usize, seed: i32) -> Vec<f64> {
    (0..len)
        .map(|i| ((i as i32 * 53 + seed).rem_euclid(1_000_000)) as f64 / 1_000_000.0)
        .collect()
}

#[test]
fn m72_short_assembly_is_bit_identical() {
    let conf = cfg(BlockKind::Short);
    let long = cfg(BlockKind::Long);
    let active = conf.sfb_active();
    let sfb_cnt = conf.sfb_count();
    let preecho = PreEchoState::new(long.pcm_quant_q31());
    let preecho_f = FpePreEchoState::new_from_stored_pcm(long.pcm_quant_q31());

    let n_win = 8;
    let thr: Vec<Vec<i32>> = (0..n_win)
        .map(|w| det_i32(active, 100 + w as i32))
        .collect();
    let en: Vec<Vec<i32>> = (0..n_win)
        .map(|w| det_i32(active, 200 + w as i32))
        .collect();
    let spread: Vec<Vec<i32>> = (0..n_win)
        .map(|w| det_i32(active, 300 + w as i32))
        .collect();
    let ms: Vec<Vec<i32>> = (0..n_win)
        .map(|w| det_i32(active, 400 + w as i32))
        .collect();
    let maxsc: Vec<Vec<i32>> = (0..n_win)
        .map(|w| vec![12 - (w as i32 % 4); active])
        .collect();
    let eld: Vec<Vec<f64>> = (0..n_win)
        .map(|w| {
            det_f64(active, 500 + w as i32)
                .iter()
                .map(|v| v - 0.5)
                .collect()
        })
        .collect();
    let mut spectrum = vec![0.0f64; 1024];
    for (i, v) in spectrum.iter_mut().enumerate() {
        *v = ((i % 17) as f64 - 8.0) * 0.01;
    }
    let grouping = (2u8, [4u8, 4, 0, 0]);
    let min_snr = vec![0i32; sfb_cnt];

    let a = assemble_channel(
        &preecho_f, &thr, &en, &eld, &spread, &maxsc, &spectrum, &conf, true, active, 9, 0, 0,
        grouping, &ms, &min_snr,
    );
    let b = finish_channel(
        &preecho, &thr, &en, &eld, &spread, &maxsc, &spectrum, &conf, true, active, 9, 0, 0,
        grouping, &ms, &min_snr,
    );
    assert_channel_bit_eq(&a, &b, "m72 short");
}

#[test]
fn m72_long_assembly_is_bit_identical() {
    let conf = cfg(BlockKind::Long);
    let active = conf.sfb_active();
    let preecho = PreEchoState::new(conf.pcm_quant_q31());
    let preecho_f = FpePreEchoState::new_from_stored_pcm(conf.pcm_quant_q31());

    let thr = vec![det_i32(active, 700)];
    let en = vec![det_i32(active, 800)];
    let spread = vec![det_i32(active, 900)];
    let maxsc = vec![vec![12i32; active]];
    let eld = vec![det_f64(active, 1000).iter().map(|v| v - 0.5).collect()];
    let mut spectrum = vec![0.0f64; 1024];
    for (i, v) in spectrum.iter_mut().enumerate() {
        *v = ((i % 13) as f64 - 6.0) * 0.01;
    }
    let grouping = (1u8, [1u8, 0, 0, 0]);
    let ms = vec![det_i32(active, 1100)];
    let min_snr = vec![0i32; conf.sfb_count()];

    let a = assemble_channel(
        &preecho_f, &thr, &en, &eld, &spread, &maxsc, &spectrum, &conf, false, active, 12, 0, 0,
        grouping, &ms, &min_snr,
    );
    let b = finish_channel(
        &preecho, &thr, &en, &eld, &spread, &maxsc, &spectrum, &conf, false, active, 12, 0, 0,
        grouping, &ms, &min_snr,
    );
    assert_channel_bit_eq(&a, &b, "m72 long");
}

#[test]
fn m72_short_grouped_offsets_and_ms_ld_are_exact() {
    // The grouped MS-Ld must be the exact integer `calc_ld_data` of the
    // grouped stored sums (never a float round trip), and the offsets must
    // be the integer regroup layout.
    let conf = cfg(BlockKind::Short);
    let long = cfg(BlockKind::Long);
    let active = conf.sfb_active();
    let preecho_f = FpePreEchoState::new_from_stored_pcm(long.pcm_quant_q31());
    let n_win = 8;
    let thr: Vec<Vec<i32>> = (0..n_win)
        .map(|w| vec![10_000 + w as i32; active])
        .collect();
    let en: Vec<Vec<i32>> = (0..n_win)
        .map(|w| vec![20_000 + w as i32; active])
        .collect();
    let spread: Vec<Vec<i32>> = (0..n_win)
        .map(|w| vec![30_000 + w as i32; active])
        .collect();
    let ms: Vec<Vec<i32>> = (0..n_win)
        .map(|w| vec![40_000 + w as i32; active])
        .collect();
    let maxsc: Vec<Vec<i32>> = (0..n_win).map(|_| vec![9i32; active]).collect();
    let eld: Vec<Vec<f64>> = (0..n_win)
        .map(|w| vec![-0.5 + w as f64 * 0.001; active])
        .collect();
    let spectrum = vec![0.0f64; 1024];
    let grouping = (2u8, [4u8, 4, 0, 0]);
    let min_snr = vec![0i32; conf.sfb_count()];
    let out = assemble_channel(
        &preecho_f, &thr, &en, &eld, &spread, &maxsc, &spectrum, &conf, true, active, 9, 0, 0,
        grouping, &ms, &min_snr,
    );
    let g = out.grouped.expect("grouped");
    assert_eq!(g.offsets.len(), 2 * conf.sfb_count() + 1, "offset length");
    assert_eq!(g.ms_ld.len(), g.ms_energies.len(), "ms_ld length");
    for (i, (&e, &ld)) in g.ms_energies.iter().zip(g.ms_ld.iter()).enumerate() {
        assert_eq!(ld, crate::aac_enc::q31::calc_ld_data(e), "ms_ld[{i}] exact");
    }
}
