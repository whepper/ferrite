# FPE Baseline Re-record Ledger

Dated record of every governed pin re-record: one entry per test group,
with the cause, the old → new values (old values retained verbatim), and
the evidence pointer. This ledger does not itself grant authorization or
acceptance for any change; it records pin movements whose authorizing
records live in `INDEX.md` / `STATUS.md` and the cited ADRs.

## 2026-12-17 — Absolute-ATH lane-scaling fix (ADR-0006 §3.4 A-2 amendment)

**Cause.** Owner-authorised staged ATH fix (owner decision 2026-12-17,
digest card `ath-trade`: accept the absolute-ATH trade, re-record pins).
The ATH term is now scaled into the threshold lane by
`G·2^(−2·mdct_scale)` (`G = 2^21` long / `2^15` short) at the per-element
conversion, so it compares against absolute level instead of the frame
peak (ADR-0006 §3.4 amendment, 2026-12-17; `fpe/ath.rs` module doc).
Production change is confined to `fpe/ath.rs`, `fpe/constants.rs`,
`fpe/orchestrate.rs`; **Q31 rows in every table below are unchanged**
(verified byte-identical), and `--no-ath` output is byte-identical to
the pre-fix build.

**Evidence.** Scratch A/B (pristine `2100966` base vs ATH-patched tree;
lag-1600-aligned SNR over seconds 1–9, `ath-ab/work/ab_results.json`):
loud fixtures save 11–26 % bitrate at −0.79…−2.69 dB waveform SNR;
−40 dBFS-RMS quiet excerpts save 47–63 % at −10.5…−15.8 dB (by-design
sub-ATH removal). Pin actuals were measured from test assertion output
and scratch dump runs replicating the test computations (r21b canonical
digest, colliding-label count, cbr/vbr14 row tables, resample goldens
via the CLI validated against the old goldens on the base build);
every re-recorded test was then run green in the main tree.

### `r21b_p0b_aggregates_are_pinned` (`fpe/tests/is_ms.rs`)

| Aggregate | Old | New |
|---|---|---|
| agree_frames | 14 | 2 |
| findings | 8832 | 10079 |
| digest_diff_frames | 152 | 127 |
| coding_diff_frames | 350 | 356 |
| review_gated (P/G/F) | 6441 | 6233 |
| unsupported_band_frames | 348 | 360 |

Category breakdown of the +1247 findings (all Cause B): DomainUnsupported
3736 → 4227 (+491), OkPropagated 4024 → 4727 (+703), OutOfEnvelope
1072 → 1125 (+53); consequences L 2391 → 3846, P 3782 → 4485, F 2438 →
1559, G 221 → 189. Concentrated in quiet-sine-stereo (+325),
sine-stereo (+309), multitone-stereo (+181).

### `r21b_p0b_per_finding_evidence_is_complete_and_traceable`

| Pin | Old | New |
|---|---|---|
| evidence population | 8832 | 10079 |
| unsupported rows without trace chains | 29 | 30 |
| digest-level (band −1) findings | 152 | 127 |

### `r21b_p0b_unsupported_frame_is_explicit`

| Pin | Old | New |
|---|---|---|
| unsupported findings | 3736 | 4227 |
| unsupported_band_frames | 348 | 360 |
| quiet f16 evidence rows (frame_peers) | 28 | 36 |

Retained representative row: the pre-ATH F-01 row
(`quiet-sine-stereo:f16:b13`) no longer diverges post-fix; the asserted
retained row is now `quiet-sine-stereo:f16:b1` (same frame, same
DomainUnsupported class, `ms_supported = Some(false)`).

### `r21b_p0b_byte_baseline_is_pinned` (FPE rows; Q31 rows unchanged)

| Material | Old `f_len`/`f_hash` | New `f_len`/`f_hash` |
|---|---|---|
| sine-stereo | 2729/0xafe3_9ec8_7a14_2dcd | 2163/0x68a7_bea0_9049_f90b |
| onset-stereo | 2061/0x14cc_089f_4e2a_d38a | 1718/0xfaf9_0c05_8ea0_b7e9 |
| stepdown-stereo | 1967/0xc632_87ff_005e_1865 | 1642/0x8ead_1ad2_efe1_f104 |
| multitone-stereo | 2140/0xd3c6_19a1_2f24_7978 | 1978/0x3427_12c0_ecdb_b3e8 |
| tonal-noise-stereo | 10150/0x7ef0_96dd_3827_000b | 9828/0x457e_d6f0_358e_4019 |
| quiet-sine-stereo | 2515/0x6b6e_4924_75cb_8527 | 937/0xb4df_ef4d_0c02_cd38 |
| sine-stereo-44100 | 1496/0x7086_4817_c2d1_08de | 1382/0x800c_20a3_d77a_3de5 |
| onset-stereo-44100 | 975/0x9406_cbe2_c023_fe29 | 947/0x927a_5308_9ea4_a356 |
| silence-stereo | 120/0x9602_83cc_693d_c38d | unchanged |
| probe-panned-48k | 658/0xccd2_e3e8_6b47_9f44 | 603/0xe1bf_f04a_9953_9887 |
| probe-outphase-48k | 652/0x3e2b_645a_5830_9e5e | 611/0x90ec_8276_7d26_a9af |
| probe-centred-48k | 619/0x3b2e_c06d_3af0_c719 | 568/0x5d49_6a45_7ff6_afbf |
| probe-narrow-48k | 1167/0xe079_1807_c795_6bc3 | 1110/0xd070_86b0_84a9_a101 |
| probe-quiet-48k | 1036/0x2cad_a3d1_b34a_67fc | 377/0xb480_416d_a00e_b2e0 |
| probe-panned-44100 | 665/0xd518_7657_778a_3ba0 | 627/0xc336_9412_9636_7f36 |

Canonical evidence digest (both digest sites):
`0xd9c3_a757_e614_71a9` (8832 rows) → `0x17df_9af3_250c_8a3e` (10079 rows).

### `r21b_p0b_canonical_evidence_is_emitted` / `r21b_p0b_stable_identifiers_are_unique_and_deterministic`

| Pin | Old | New |
|---|---|---|
| evidence population (×2 sites) | 8832 | 10079 |
| canonical rows | 8832 | 10079 |
| canonical digest | 0xd9c3_a757_e614_71a9 | 0x17df_9af3_250c_8a3e |
| one id per finding / unique ids | 8832 | 10079 |
| colliding stable labels | 4110 | 4773 |

Retained collision pair: `quiet-sine-stereo:f16:b13` (pre-ATH F-01/F-02,
retained verbatim in-file) → `quiet-sine-stereo:f16:b1` (exactly two
evidences post-fix).

### `production_baseline::vbr14_tuning_preserves_q31_and_vbr56_bytes` (FPE rows only)

| Row | Old | New |
|---|---|---|
| FPE VBR-1 | 123_441 / 0x22a4_efb3_7336_4ce9 | 104_041 / 0x83be_2963_ed63_ce48 |
| FPE VBR-2 | 132_681 / 0xe028_d520_5023_b37c | 109_945 / 0xc91c_fcd6_4ee3_623d |
| FPE VBR-3 | 143_457 / 0x0786_7d84_7d0e_7588 | 116_548 / 0xe644_c568_7af8_7883 |
| FPE VBR-4 | 159_280 / 0xc61d_9746_a718_396d | 126_501 / 0xc6fb_7eec_d3e4_f88c |
| FPE VBR-5 | 235_064 / 0x785c_4c52_5d8d_0bbb | 175_822 / 0x6d9f_dbc7_daa4_70a4 |
| FPE VBR-6 | 236_950 / 0xb874_9af2_93a6_f33c | 175_945 / 0x92bb_1be8_c5fb_cb42 |

### `tests/cbr.rs::vbr_1_to_6_outputs_are_byte_identical_to_pre_cbr_baseline` (FPE rows only)

All 24 FPE rows (44.1/48 kHz × mono/stereo × VBR-1..6) re-recorded;
Q31 rows unchanged. Old values retained verbatim in the comment above
`VBR_BASELINE` in `rust/tests/cbr.rs`; new lengths:

| sr/ch | VBR-1 | VBR-2 | VBR-3 | VBR-4 | VBR-5 | VBR-6 |
|---|---|---|---|---|---|---|
| 44100/1 | 7692→7175 | 10701→9919 | 7952→7929 | 12111→11442 | 20382→19793 | 21198→20361 |
| 44100/2 | 12521→12381 | 18277→17637 | 13928→13854 | 19519→18804 | 36445→35521 | 37778→36573 |
| 48000/1 | 6946→6796 | 10038→9157 | 13268→12572 | 10444→10150 | 19560→18934 | 20090→19189 |
| 48000/2 | 12552→12574 | 16704→16382 | 22347→22225 | 17657→17461 | 35120→33791 | 35305→34058 |

### `convert/tests/batch.rs` (a.m4a byte-size pins)

`1865 → 1824` bytes in both
`cli_batch_reports_ok_lines_and_summary_with_exit_zero` and
`cli_batch_verbose_reports_ignores_and_details` (old value retained
verbatim in the dated comments beside each pin).

### `convert/tests/resample.rs` goldens (FPE default conversion)

| Fixture | Format | Old | New |
|---|---|---|---|
| stereo-48k-16 | ADTS | 8d60df88…a5175dae | e31f152f…d54ca7 |
| stereo-48k-16 | M4A | fb66115a…4f6a27 | 50bdfef3…7743543da |
| mono-441k-16 | ADTS | 56b02e5d…c4c00 | 10cdfd01…5cdd2b |
| mono-441k-16 | M4A | ae79e944…544e9a | 736dd7bf…b3c7c7ad |
| stereo-48k-24 | ADTS | 2f2e4e50…185c | 9572524d…f38b2 |
| stereo-48k-24 | M4A | 3748739f…57494c | 4141519e…a079b |
| tagged-full-48k-16 | ADTS | 8d60df88…a5175dae | e31f152f…d54ca7 |
| tagged-full-48k-16 | M4A | 86bfaae4…cf63f00b30 | b108227b…bde31836 |

Full hashes retained verbatim in the dated comment above `GOLDENS` in
`rust/convert/tests/resample.rs`.
