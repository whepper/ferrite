# FPE Baseline Re-record Ledger

Dated record of every governed pin re-record: one entry per test group,
with the cause, the old → new values (old values retained verbatim), and
the evidence pointer. This ledger does not itself grant authorization or
acceptance for any change; it records pin movements whose authorizing
records live in `INDEX.md` / `STATUS.md` and the cited ADRs.

## 2026-12-18 — FPE CBR rate-control policy (owner-authorized)

**Cause.** Owner authorization 2026-12-18 ("I follow your recommendation
here", following the cbr-diagnosis FPE CBR rate-control recommendation and
the `8abdcd5` CBR mapping fix): the FPE CBR lane adopts the bounded
root-cause rate-control policy — `FPE_CBR_RESERVOIR_BITS_PER_EFF_CHAN =
6144`, raw frame envelope capped at `MIN_BUFSIZE_PER_EFF_CHAN * channels`,
48 gain iterations, 100 outer passes, smooth no-crash-drop gain bumps, and
up to 16 filler-to-quantization spend steps. Q31 CBR keeps the baseline
1,024-bit/effective-channel reservoir, 5 iterations, 25 outer passes,
crash-recovery band drop and fill-only padding; every VBR path is outside
the policy.

**Pin movement: none (no FPE CBR golden/hash pin existed to move).** In-tree
FPE CBR tests (`rust/tests/cbr.rs`, `rust/convert/tests/cbr.rs`) assert
delivered-rate tolerance and ADTS/output validity, not exact bytes; they
still pass (in-tree boundary matrix worst delivered-rate error 4.61% on
2-second cells, within the existing 5% tolerance, and all structural,
silence/tone and determinism checks pass). FPE CBR streams intentionally
change; no FPE CBR bytes are pinned. New invariance pins were added in
`rust/tests/cbr.rs` for lanes that must not change, recorded from the
`8abdcd5` baseline binary with the deterministic programme generator (no
existing value changed): 26 Q31 CBR rows (64–320 kbit/s × 44.1/48 kHz ×
mono/stereo; 26/26 equal to baseline) and 4 FPE VBR-7 rows (4/4 equal);
Q31 VBR-1..6 and FPE VBR-1..6 remain covered unchanged by `VBR_BASELINE`
(48/48 pass). Evidence: archived prototype evaluation report
`docs/evidence/cbr-ratecontrol-2026-12-18/REPORT.md` (with
`README.md`, `results-summary.csv` and `results.csv`)
— all 2,592 candidate-matrix streams ADTS-valid, Q31 CBR/VBR and FPE
VBR6/VBR7 sample hashes equal to baseline, finalist FPE CBR delivered kbps
within 0.83% of target across tested targets, peak ADTS frame 1,526 bytes
(baseline 1,185), crash-recovery band drops 0% (baseline up to 20.31%),
filler reduced (e.g. SQAM CBR-192 19.54% → 11.21%, CBR-256 32.58% →
11.56%), ViSQOL CBR-192 +0.027/+0.004/+0.132 on SQAM16/fixtures/Personal,
CBR-256 beating VBR-6 on all three sets, and encode CPU sum +22% on the
96-stream matrix.

## 2026-12-18 — Perceptual models removed entirely (owner direction)

**Cause.** Owner direction 2026-12-18 (SQAM matrix evidence,
`docs/evidence/sqam-matrix-2026-12-18/SUMMARY.md`): both Phase 3 models are
deleted from the library, CLI and GUI — config fields/builders, the
ATH stage and the tonality component, and the `--ath`, `--no-ath`,
`--ath-lref`, `--tonality`, `--no-perceptual` flags. The FPE threshold
lane keeps exactly its former both-off arithmetic (the only behaviour
since OD-42); the encoder identification is always the bare lane label.

**Pin movement: none.** Every governed pin below retains its OD-42
value: removal deletes only the opt-in paths that no pinned default
exercised, so default FPE and Q31 streams are byte-identical to the
pre-removal defaults (verified by re-encode comparison against the
1.3.0 defaults on SQAM track 44 and the m7 music fixture, both
engines). Tests that exercised only the removed opt-ins are deleted
with the models (listed in the change report); no pin, tolerance or
golden was re-recorded.

## 2026-12-18 — Perceptual models off by default (OD-42, reversing OD-38)

**Cause.** Owner decision 2026-12-18 reversing the OD-38 default promotion
(OD-41 acceptance retained as history):
`docs/fpe/assessment/ADR0006-OD42-perceptual-defaults-off-2026-12-18.md`.
Both Phase 3 models default off at every construction path
(`EncoderConfig::new`/`stereo_48k_adts` tonality `1.0 → 0.0`, ATH
`true → false`; `AthParams`/`TonalityParams` defaults likewise;
`PerceptualOptions::default` and settings resolution likewise, CLI and GUI
included). No model law changes; opt-in (`--ath`, `--tonality 1`, builders)
reproduces the superseded stream byte-for-byte; **Q31 rows in every table
below are unchanged** (verified: production_baseline Q31 6/6, r21b
`q_len`/`q_hash` 15/15, cbr Q31 24/24, all byte-identical). Default FPE
output is now byte-identical to `--no-perceptual` output.

**Evidence.** Attribution cross-checks measured in the change: r21b
aggregates and evidence counts return *exactly* to the retained OD-36
(pre-OD-38) values; all 15 FPE byte-baseline streams return exactly to the
retained opt-out table; the canonical digest returns exactly to the
OD-37-recorded 4449-row value `0x4a75_9b85_b5ff_74a6`; CLI scratch smoke on
−80 dBFS noise: default 64 973 bytes (plain `(FPE)`, byte-identical to
`--no-perceptual`) vs opt-in 2 815 bytes (`(FPE+tonality=1+ath@96)`).
Corpus perceptual validation of the absolute ATH remains pending (OD-42 §4);
this entry records pin movement only.

### `r21b_p0b_aggregates_are_pinned` (`fpe/tests/is_ms.rs`)

| Aggregate | Old | New |
|---|---|---|
| agree_frames | 2 | 99 |
| findings | 10079 | 4449 |
| digest_diff_frames | 127 | 154 |
| coding_diff_frames | 356 | 278 |
| review_gated (P/G/F) | 6233 | 2798 |
| unsupported_band_frames | 360 | 257 |

### `r21b_p0b_per_finding_evidence_is_complete_and_traceable`

| Pin | Old | New |
|---|---|---|
| evidence population | 10079 | 4449 |
| unsupported rows without trace chains | 30 | 11 |
| digest-level (band −1) findings | 127 | 154 |

### `r21b_p0b_unsupported_frame_is_explicit`

| Pin | Old | New |
|---|---|---|
| unsupported findings | 4227 | 1893 |
| unsupported_band_frames | 360 | 257 |
| quiet f16 evidence rows (frame_peers) | 36 | 28 |

Retained representative row: `quiet-sine-stereo:f16:b1` (ATH-era) →
`quiet-sine-stereo:f16:b13` (pre-ATH F-01 row restored).

### `r21b_p0b_byte_baseline_is_pinned` (FPE rows; Q31 rows unchanged)

| Material | Old `f_len`/`f_hash` | New `f_len`/`f_hash` |
|---|---|---|
| sine-stereo | 2163/0x68a7_bea0_9049_f90b | 3212/0xfc8d_790a_061a_0a17 |
| onset-stereo | 1718/0xfaf9_0c05_8ea0_b7e9 | 2475/0x65ff_92d9_10f6_f532 |
| stepdown-stereo | 1642/0x8ead_1ad2_efe1_f104 | 2326/0x4b4d_b955_8488_da8e |
| multitone-stereo | 1978/0x3427_12c0_ecdb_b3e8 | 2312/0xa558_0fd0_2113_2b70 |
| tonal-noise-stereo | 9828/0x457e_d6f0_358e_4019 | 10750/0x357d_7b36_dbaf_d5ca |
| quiet-sine-stereo | 937/0xb4df_ef4d_0c02_cd38 | 2543/0x726c_1f49_4738_200c |
| sine-stereo-44100 | 1382/0x800c_20a3_d77a_3de5 | 1697/0x72b2_b55f_4e96_1385 |
| onset-stereo-44100 | 947/0x927a_5308_9ea4_a356 | 1120/0x2bde_f625_08ff_28de |
| silence-stereo | 120/0x9602_83cc_693d_c38d | unchanged |
| probe-panned-48k | 603/0xe1bf_f04a_9953_9887 | 726/0x3694_a7bd_2ded_8e6b |
| probe-outphase-48k | 611/0x90ec_8276_7d26_a9af | 714/0x23d2_57de_0db8_a6e1 |
| probe-centred-48k | 568/0x5d49_6a45_7ff6_afbf | 681/0x37dd_ac23_eef2_ba05 |
| probe-narrow-48k | 1110/0xd070_86b0_84a9_a101 | 1303/0x7542_9a91_125a_b941 |
| probe-quiet-48k | 377/0xb480_416d_a00e_b2e0 | 1048/0x9c48_f3f2_62aa_fa47 |
| probe-panned-44100 | 627/0xc336_9412_9636_7f36 | 706/0xf47d_5a32_3c85_8417 |

Canonical evidence digest (both digest sites):
`0x17df_9af3_250c_8a3e` (10079 rows) → `0x4a75_9b85_b5ff_74a6` (4449 rows).

### `r21b_p0b_canonical_evidence_is_emitted` / `r21b_p0b_stable_identifiers_are_unique_and_deterministic`

| Pin | Old | New |
|---|---|---|
| evidence population (×2 sites) | 10079 | 4449 |
| canonical rows | 10079 | 4449 |
| canonical digest | 0x17df_9af3_250c_8a3e | 0x4a75_9b85_b5ff_74a6 |
| one id per finding / unique ids | 10079 | 4449 |
| colliding stable labels | 4773 | 1999 |

Retained collision pair: `quiet-sine-stereo:f16:b1` (ATH-era) →
`quiet-sine-stereo:f16:b13` (pre-ATH F-01/F-02 label restored).

### `production_baseline::vbr14_tuning_preserves_q31_and_vbr56_bytes` (FPE rows only)

| Row | Old | New |
|---|---|---|
| FPE VBR-1 | 104_041 / 0x83be_2963_ed63_ce48 | 128_153 / 0xde6a_4bb9_2f74_eeec |
| FPE VBR-2 | 109_945 / 0xc91c_fcd6_4ee3_623d | 137_903 / 0x6392_cb53_917c_5b2b |
| FPE VBR-3 | 116_548 / 0xe644_c568_7af8_7883 | 149_153 / 0x6e10_e0bc_84ee_81ab |
| FPE VBR-4 | 126_501 / 0xc6fb_7eec_d3e4_f88c | 168_733 / 0xbed0_434f_9964_a19c |
| FPE VBR-5 | 175_822 / 0x6d9f_dbc7_daa4_70a4 | 249_250 / 0xd2b4_1a78_3477_161c |
| FPE VBR-6 | 175_945 / 0x92bb_1be8_c5fb_cb42 | 255_079 / 0xad39_9832_b407_7489 |

### `tests/cbr.rs::vbr_1_to_6_outputs_are_byte_identical_to_pre_cbr_baseline` (FPE rows only)

All 24 FPE rows re-recorded; Q31 rows unchanged (24/24 verified). Old
values retained verbatim in the comment above `VBR_BASELINE`; new lengths:

| sr/ch | VBR-1 | VBR-2 | VBR-3 | VBR-4 | VBR-5 | VBR-6 |
|---|---|---|---|---|---|---|
| 44100/1 | 7175→8086 | 9919→11597 | 7929→8549 | 11442→12749 | 19793→21629 | 20361→22458 |
| 44100/2 | 12381→13744 | 17637→20376 | 13854→14053 | 18804→22101 | 35521→38913 | 36573→40715 |
| 48000/1 | 6796→7399 | 9157→10926 | 12572→14239 | 10150→11116 | 18934→20989 | 19189→21545 |
| 48000/2 | 12574→12711 | 16382→17806 | 22225→24880 | 17461→18647 | 33791→37329 | 34058→38015 |

### Convert-side pins (default FPE conversion)

- Encoder identification (default): `Ferrite 1.3.0 (FPE+tonality=1+ath@96)` →
  `Ferrite 1.3.0 (FPE)` in `©too`, CLI summary, and batch header.
- `convert/tests/batch.rs`: `1824 → 1920` bytes in both byte-size pins
  (landing exactly on the `--no-perceptual` baseline pin).
- `convert/tests/resample.rs` goldens:

| Fixture | Format | Old | New |
|---|---|---|---|
| stereo-48k-16 | ADTS | e31f152f…d54ca7 | 93c09cc3…df6162 |
| stereo-48k-16 | M4A | f9571711…14ee27 | 0ced1b78…9b9c62 |
| mono-441k-16 | ADTS | 10cdfd01…5cdd2b | ac2716d1…fb64b |
| mono-441k-16 | M4A | 9ca116fc…a1e6d | 47bc0505…c9d85e |
| stereo-48k-24 | ADTS | 9572524d…f38b2 | a321b7bb…286d4 |
| stereo-48k-24 | M4A | 5591fefa…6250a860 | 00d768d3…8eddc3 |
| tagged-full-48k-16 | ADTS | e31f152f…d54ca7 | 93c09cc3…df6162 |
| tagged-full-48k-16 | M4A | 482bfe3b…30cb02 | d06e56c8…af2834 |

Full hashes retained verbatim in the dated comment above `GOLDENS` in
`rust/convert/tests/resample.rs`. Default-expectation unit tests (ATH/
tonality `Default` pins, `PerceptualOptions` defaults/suffix, settings
resolution, GUI settings defaults) were likewise re-recorded to the
both-off default with the superseded OD-38 expectations retained verbatim
in dated comments.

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
