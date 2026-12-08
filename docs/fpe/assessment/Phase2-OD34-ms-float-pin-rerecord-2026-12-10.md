# OD-34 — Phase 2 P2.3 (native float M/S energies) FPE pin re-record

**Date:** 2026-12-10
**Lifecycle:** **OWNER DECIDED (OD-34) — DISPOSITION EXECUTED (one item outstanding on macOS, §6)**
**Authority:** explicit owner statement in the project conversation —

> "Keep PR #95 scoped strictly to P2.3 (native float M/S energies) — do not include P2.2 or P2.4 here."
> "Approved to re-record the P2.3 FPE pins (the 6 governed `r21b_p0b` gates + 3 `aac-convert` pins) under a new OD record (OD-34), retaining old values verbatim and noting the declared quality envelope. For the macOS-aarch64 canonical-evidence-digest pin that cannot be derived in the sandbox, leave a clear note with the exact command so I can update it on my Mac (or pull it from CI)."

Same authority mechanism as OD-4 … OD-33 (recorded per the OD-4 precedent).
**Baseline:** `main @ 251be60` (PR #94 merge); branch `vibe/p2-ms-float-energies-cc8e26`, PR
[#95](https://github.com/whepper/ferrite/pull/95).
**Scope:** test-only pin re-records in `rust/src/aac_enc/fpe/tests/is_ms.rs` (6 gates) and
`rust/convert/tests/batch.rs` (3 pins), plus this record and the index/status registration. **No production
code, no Q31 pin, no tolerance, no threshold, no CI workflow, and no `production_baseline` pin is changed.**

---

## 1. What is being re-recorded and why

The [P2.3 M/S implementation](Phase2-native-float-ms-energies-report-2026-12-10.md) removes the three remaining
integer round trips on the FPE stereo M/S path, so the grouped MS energies are the continuous `f64` sums of the
kernel's fraction energies and the grouped MS Ld is the native `log2(E_f)/64` law. That is a genuine numeric
upgrade of the FPE MS decision on short blocks, and it moves the FPE arm's output. The Q31 arm is unchanged.

The OD-31 pins described the previous post-float FPE baseline; OD-34 is the decision that re-records them for
this increment, following the OD-31/OD-33 precedent: **every old value is retained verbatim in a dated comment
next to its new value**, so the movement stays visible and greppable rather than erased.

## 2. Declared quality envelope (stated before the SNR measurement)

Per [P2.0](Phase2-float-boundary-decision-2026-12-08.md) acceptance criterion 3, the limits are declared first
and the worst case is named:

| Dimension | Declared limit | Status |
|---|---|---|
| FPE bitrate, per material vs the OD-31 pins | **\|Δ\| ≤ 3.0 %** | **measured, PASS — worst 2.906 %** (§3) |
| FPE bitrate, 15-material corpus aggregate | **≤ +0.5 %** | **measured, PASS — +0.1938 %** (§3) |
| Decode cleanliness / ADTS validity | zero new failures, no sync or length regressions | **measured, PASS** — the gate asserts ADTS validity on every frame of all 381 frames on both arms |
| Decoder-backed SNR / segmental SNR vs Q31 at matched operating points | within **±0.5 dB**, worst case named | **NOT MEASURED — blocked in this sandbox** (§4) |

## 3. Measured bitrate movement (FPE arm; the `r21b_p0b` corpus, 381 frames)

| Material | Frames | Bytes old → new | Bitrate old → new (bps) | Δ % |
|---|---|---|---|---|
| sine-stereo | 49 | 3217 → 3224 | 24 620 → 24 673 | **+0.218** |
| stepdown-stereo | 49 | 2250 → 2257 | 17 219 → 17 273 | **+0.311** |
| sine-stereo-44100 | 32 | 2071 → 2071 | 22 298 → 22 298 | 0.000 (hash-only move) |
| probe-panned-48k | 12 | 676 → 692 | 21 125 → 21 625 | **+2.367** |
| probe-outphase-48k | 12 | 689 → 702 | 21 531 → 21 938 | **+1.887** |
| probe-centred-48k | 12 | 670 → 668 | 20 938 → 20 875 | **−0.299** |
| probe-narrow-48k | 12 | 1340 → 1340 | 41 875 → 41 875 | 0.000 (hash-only move) |
| probe-panned-44100 | 12 | 757 → 779 | 21 734 → 22 366 | **+2.906** |
| 7 unchanged materials | — | unchanged | unchanged | 0.000 |
| **Corpus aggregate** | 381 | **32 500 → 32 563** | — | **+0.1938** |

**Worst case: `probe-panned-44100`, +2.906 %** — a 12-frame synthetic probe, i.e. the shortest material class,
where one changed MS decision is amortized over the fewest frames. On the 49-frame materials the movement is
+0.218 % / +0.311 %, and the aggregate is +0.19 %.

## 4. What is not measured here, and why

The decoder-backed SNR half of acceptance criterion 3 needs a decoder/reference provisioned output. That
provisioning is absent in the sandbox used for this re-record — the same absence that makes
`aac_enc::m5a_decode::m5a_tests::m5a_decode_check` and
`aac_enc::stream_driver::m52_tests::m55_streams_match_c_reference` part of the standing environment-gated
failure set (11 at this baseline). **No SNR claim is made by this record.** It must be run where the decoder is
available, using the OD-10 objective-metrics protocol (`tools/aac-enc-metrics/vbr5_metrics.py`,
`--rust-adts-dir` path), and the worst case named there.

## 5. Re-recorded values (old → new; old also retained verbatim in the source comments)

### 5.1 `r21b_p0b_aggregates_are_pinned`

| Assert | Old (OD-31) | New |
|---|---|---|
| findings | 3137 | **3135** |
| review-gated (P/G/F) | 2866 | **2864** |
| agreeing frames | 154 | 154 |
| digest-difference frames | 148 | 148 |
| coding-difference frames | 223 | 223 |
| unsupported-domain frames | 197 | 197 |

### 5.2 Evidence population, identifiers and classes

| Assert (test) | Old (OD-31) | New |
|---|---|---|
| evidence population (`per_finding`, `canonical`, `stable_identifiers`) | 3137 | **3135** |
| canonical rows (`byte_baseline`, `canonical`) | 3137 | **3135** |
| unique ids / distinct set (`stable_identifiers`) | 3137 / 3137 | **3135 / 3135** |
| colliding stable labels (`stable_identifiers`) | 1366 | **1365** |
| unsupported findings (`unsupported_frame`) | 1336 | **1335** |
| unsupported rows without trace chains (`per_finding`) | 9 | 9 |
| digest-level `band = -1` findings (`per_finding`) | 148 | 148 |
| quiet `quiet-sine-stereo` f16 evidence rows (`unsupported_frame`) | 28 | 28 |

The F-01 identity assertions (`quiet-sine-stereo` f16 b13, `DomainUnsupported`, `ms_supported = Some(false)`),
the F-01/F-02 collision identity, and every completeness/traceability predicate are **unchanged and still
asserted**; only the population counts move.

### 5.3 `r21b_p0b_byte_baseline_is_pinned` — FPE half only

| Material | f_len old → new | f_hash old → new |
|---|---|---|
| sine-stereo | 3217 → **3224** | `da6d_ff10_b22d_3949` → `bd98_3c7f_f044_3e74` |
| stepdown-stereo | 2250 → **2257** | `4b8d_6aa4_d77c_4b4d` → `3c14_57ac_525e_0582` |
| sine-stereo-44100 | 2071 → 2071 | `bd60_f32c_a0fc_7e46` → `9a0f_cbfb_aa9c_c3c4` |
| probe-panned-48k | 676 → **692** | `89ea_b96b_15f6_7fa8` → `07d6_7a52_5952_0100` |
| probe-outphase-48k | 689 → **702** | `35f0_6f43_3832_478e` → `b182_9629_0cd2_6878` |
| probe-centred-48k | 670 → **668** | `5446_792d_2663_1588` → `e6bb_a703_5cd3_e4ad` |
| probe-narrow-48k | 1340 → 1340 | `e160_50cb_221b_0682` → `26cf_b133_dd24_264a` |
| probe-panned-44100 | 757 → **779** | `013c_31b9_a868_3c4b` → `89a4_9343_5320_117f` |

**The 15 Q31 `q_len`/`q_hash` pairs are unchanged** — verified, not assumed: the gate asserts them and passes.

### 5.4 `aac-convert` batch pins

| Test | Old | New |
|---|---|---|
| `cli_batch_reports_ok_lines_and_summary_with_exit_zero` | `(14 frames, 1839 bytes)` | `(14 frames, 1837 bytes)` |
| `cli_batch_verbose_reports_ignores_and_details` | 1839 | **1837** |
| `cli_batch_no_perceptual_reproduces_the_baseline` | 1884 | **1886** |

The third is the documented historical `--no-perceptual` baseline; it moves because that lane is still the FPE
arm with the perceptual models switched off. The assertion's purpose — the opt-out must differ from the
perceptual-default lane — is preserved.

## 6. OUTSTANDING — canonical evidence digest (macOS-aarch64 only)

Both digest asserts (in `r21b_p0b_byte_baseline_is_pinned` and `r21b_p0b_canonical_evidence_is_emitted`) are
gated on `cfg!(all(target_os = "macos", target_arch = "aarch64"))`. The digest hashes integer-only canonical
rows, but the *underlying findings* are LSB-sensitive and the repo documents the FPE encoder's least-significant
decisions as **not** a portable cross-architecture bit pattern — so the 3135-row value cannot be derived on the
Linux sandbox used for this re-record.

- The **OD-31 value `0x0e7f_c9b9_6bae_ff78` is retained unchanged** in both asserts, with a dated `OD-34 …
  PENDING RE-RECORD ON macOS-aarch64` comment naming this record.
- Linux observed value, recorded for cross-check only: **`0x11ee_129c_f9dd_ab2a`** (3135 rows).
- Update procedure on the reference platform (macOS aarch64), exactly as written in the source comment:

  ```bash
  cd rust && cargo test --locked --lib r21b_p0b_canonical_evidence_is_emitted -- --nocapture
  cd rust && cargo test --locked --lib r21b_p0b_byte_baseline_is_pinned -- --nocapture
  ```

  Read `R21B-CANONICAL-DIGEST rows=3135 fnv1a64=0x…` and `R21B-EVIDENCE-DIGEST rows=3135 fnv1a64=0x…`
  (both must agree), then paste that value into both asserts and update this section.

Until then the macOS gate fails closed on this one pin; the Linux/CI gate is unaffected because the assert is
not compiled into the enforced path there.

## 7. Validation

| Check | Result |
|---|---|
| `cargo test -p ferrite-aac --lib r21b_p0b` | **7 passed, 0 failed** |
| `cargo test -p ferrite-aac --lib aac_enc::fpe::` | **447 passed, 0 failed**, 11 ignored |
| `cargo test -p ferrite-aac --lib` | **851 passed, 11 failed**, 13 ignored — the same 11 environment-gated failures as the pre-OD-34 baseline, plus the one new guard test |
| `cargo test -p aac-convert` | all 11 binaries green |
| `cargo fmt --check` | clean (0 diffs) |
| `bash rust/tools/check-licensing.sh` | exit 0 |
| `git diff --check` | clean |

## 8. Changes in this record

- `rust/src/aac_enc/fpe/tests/is_ms.rs` — the six gate re-records of §5.1–§5.3 plus the §6 pending note.
- `rust/convert/tests/batch.rs` — the three pins of §5.4.
- `docs/fpe/assessment/Phase2-native-float-ms-energies-report-2026-12-10.md` — §7 disposition updated.
- `docs/fpe/INDEX.md`, `docs/fpe/STATUS.md` — registration.
- This record.
