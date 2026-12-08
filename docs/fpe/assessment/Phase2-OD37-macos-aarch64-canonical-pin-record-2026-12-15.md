# OD-37 — macOS-aarch64 canonical FPE evidence record (digest and moved `f_hash`)

**Date:** 2026-12-15
**Lifecycle:** **DRAFT FOR OWNER REVIEW — RECORDED, NOT ACCEPTED.** No gate is closed and no acceptance is claimed.
**Authority:** explicit owner instruction for this pin-recording task — record the macOS-aarch64 canonical evidence
digest and the moved FPE `f_hash` values that OD-34, OD-35 and OD-36 left pending, in one commit, retaining every
superseded value verbatim.
**Baseline:** `main @ e67641b` (PR [#101](https://github.com/whepper/ferrite/pull/101) merge, P2.4 native `f64` TNS);
branch `chore/od-37-macos-aarch64-pins`.
**Scope:** the macOS-gated assertions in `rust/src/aac_enc/fpe/tests/is_ms.rs`, this record, and the index/status
registration. **No production arithmetic, no encoder source, no algorithm code, no benchmark and no CI workflow
changes. No Q31 `q_len`/`q_hash` literal, no `f_len` literal, no tolerance, no threshold, no Linux cross-check value
and no `production_baseline` pin is changed.**

---

## 1. What this record is, and what it is not

The `r21b_p0b` decision corpus encodes 381 frames and pins the resulting ADTS byte lengths and FNV-1a hashes. The
`f_hash` assertions and the two canonical-evidence digest assertions are gated on
`cfg!(all(target_os = "macos", target_arch = "aarch64"))`, because the FPE lane's least-significant decisions are
documented as **not** a portable cross-architecture bit pattern.

OD-34 ([§6](Phase2-OD34-ms-float-pin-rerecord-2026-12-10.md)), OD-35 ([§8](Phase2-OD35-float-mdct-scale-pin-rerecord-2026-12-13.md))
and OD-36 ([§9](Phase2-OD36-float-tns-pin-rerecord-2026-12-14.md)) were each executed on a Linux x86-64 sandbox and
therefore could not measure those gated values. Each carried the item forward with a dated pending note naming the
exact update command, and each left the OD-31 digest `0x0e7f_c9b9_6bae_ff78` — a value describing a 3137-row
population — in place, failing closed on the reference platform by design.

**This record is the measurement that closes that pending item.** Every value below was read from an actual local
test run on this macOS-aarch64 machine. Nothing is estimated, copied from the Linux cross-check, or propagated from
an earlier record.

**This record does not** re-measure encoder quality, change encoder behaviour, or assert anything about why the values
are what they are. It records the macOS-aarch64 canonical representation of the already-merged P2.4 evidence.

## 2. Environment (reference platform)

| Item | Value |
|---|---|
| OS | macOS 27.0.1 (build 26A434), Darwin |
| Architecture | `arm64` (macOS aarch64) |
| `rustc` | 1.99.1 (58cf8f9c3 2026-10-13) |
| `cargo` | 1.99.1 (5f94df478 2026-08-27) |
| Workspace | `rust/` (package `ferrite-aac` v0.5.0), `--locked` |
| Corpus | `r21b_p0b`, 15 materials, 381 frames, 4 449 evidence rows |

## 3. Canonical evidence digest

Measured at both gated sites; the two printed digests agree, which is the invariant the update procedure requires.
The value was reproduced across two independent local runs.

| Site | Printed row | Old (OD-31) | New (OD-37, macOS-aarch64) |
|---|---|---|---|
| `r21b_p0b_byte_baseline_is_pinned` | `R21B-EVIDENCE-DIGEST rows=4449` | `0x0e7f_c9b9_6bae_ff78` (3137 rows) | **`0x4a75_9b85_b5ff_74a6`** |
| `r21b_p0b_canonical_evidence_is_emitted` | `R21B-CANONICAL-DIGEST rows=4449` | `0x0e7f_c9b9_6bae_ff78` (3137 rows) | **`0x4a75_9b85_b5ff_74a6`** |

The OD-31 literal `0x0e7f_c9b9_6bae_ff78` and the pre-float literal `0x0544_1ee2_9087_55aa` (30 rows) are both
retained verbatim in the dated `OD-37` comment beside each replacement.

## 4. Moved FPE `f_hash` values — eleven, not twelve

**Correction (owner-directed, recorded here).** OD-36 §4.3 and §9 stated that **twelve** FPE `f_hash` literals moved
and remained pending on macOS-aarch64. The macOS-aarch64 baseline measurement identifies **eleven** moved `f_hash`
values: 11 of the 15 FPE streams differ from their pinned literals. OD-36's original wording is retained verbatim and
amended in place with a dated OD-37 correction. **No twelfth hash was manufactured and no matching pin was altered**
to make the count agree with OD-36. The measured count is eleven.

The four materials whose pinned `f_hash` already matched the macOS-aarch64 baseline exactly — and which were
therefore **not** re-recorded — are `tonal-noise-stereo`, `quiet-sine-stereo`, `silence-stereo` and `probe-quiet-48k`.

| Material | Old (OD-35 literal) | New (OD-37, macOS-aarch64) | Site |
|---|---|---|---|
| sine-stereo | `0x6213_4709_3ba5_e7a4` | **`0x2ad1_d9f8_abf8_f956`** | `r21b_p0b_byte_baseline_is_pinned` |
| onset-stereo | `0x1632_ff42_feab_f1d7` | **`0x5702_bfff_fd17_9e6c`** | `r21b_p0b_byte_baseline_is_pinned` |
| stepdown-stereo | `0x8880_54c9_9cab_b471` | **`0x853a_e46a_48cd_c10b`** | `r21b_p0b_byte_baseline_is_pinned` |
| multitone-stereo | `0x46bb_8968_8eec_c77b` | **`0x1b57_41b3_6e58_b7a0`** | `r21b_p0b_byte_baseline_is_pinned` |
| sine-stereo-44100 | `0x571f_961d_e5a2_af43` | **`0x5a3e_ee02_d2cb_cd56`** | `r21b_p0b_byte_baseline_is_pinned` |
| onset-stereo-44100 | `0x7125_aae4_60fa_74ab` | **`0xc302_064b_5bde_84b1`** | `r21b_p0b_byte_baseline_is_pinned` |
| probe-panned-48k | `0x9d50_76d1_6f5b_b296` | **`0xc16a_9204_c8a0_3998`** | `r21b_p0b_byte_baseline_is_pinned` |
| probe-outphase-48k | `0x8566_d213_4132_d92a` | **`0x0f1d_75f4_c3b1_fe50`** | `r21b_p0b_byte_baseline_is_pinned` |
| probe-centred-48k | `0x9705_b2b2_906a_e09f` | **`0x7918_2141_12e0_5180`** | `r21b_p0b_byte_baseline_is_pinned` |
| probe-narrow-48k | `0xdc8b_e7c7_b088_574b` | **`0x1aea_f116_0bd5_9fe8`** | `r21b_p0b_byte_baseline_is_pinned` |
| probe-panned-44100 | `0x414a_3c15_4445_cc7b` | **`0x905d_90ea_8555_8c60`** | `r21b_p0b_byte_baseline_is_pinned` |

Not re-recorded (already matching on macOS-aarch64): `tonal-noise-stereo` `0x357d_7b36_dbaf_d5ca`,
`quiet-sine-stereo` `0xe9d6_a158_f3a5_1c8d`, `silence-stereo` `0x9602_83cc_693d_c38d`,
`probe-quiet-48k` `0x9c48_f3f2_62aa_fa47`.

Every superseded OD-35 value is preserved verbatim in a dated `OD-37` comment immediately beside its replacement in
`is_ms.rs`; the OD-36 block above the table continues to list the earlier OD-35 values as it did.

## 5. Observation flagged for owner disposition: the digest matches Linux

The measured macOS-aarch64 canonical evidence digest is **byte-identical** to the Linux x86-64 cross-check recorded
in OD-36 §9 and in the source comments for the same 4 449-row population:

```
R21B-CANONICAL-DIGEST rows=4449 fnv1a64=0x4a759b85b5ff74a6   (macOS-aarch64, this record)
R21B-EVIDENCE-DIGEST  rows=4449 fnv1a64=0x4a759b85b5ff74a6   (macOS-aarch64, this record)
Linux x86-64 cross-check, OD-36 §9                         0x4a759b85b5ff74a6
```

The value was reproduced across two independent local runs. This **appears to contradict the OD-36 §9 premise** that
the digest "cannot match on macOS either", while the eleven moved FPE ADTS `f_hash` values above **do** differ from
their Linux-recorded literals.

OD-37 states this as an observed, reproducible fact only. It **does not** claim the digest is portable, does not
assert a mechanism, and does not treat the OD-36 premise as disproven beyond this measurement. The Linux cross-check
comments and every Linux-recorded value are left untouched. **Disposition is the owner's.**

## 6. Non-regression

Verified programmatically against the measured rows, not assumed:

| Surface | Result |
|---|---|
| Q31 `q_len`/`q_hash` literals | **15/15 identical** to the pins; no literal changed |
| FPE `f_len` literals | **15/15 identical** to the measured rows; no literal changed |
| Linux digest cross-check comments | unchanged (`0x4a75_9b85_b5ff_74a6`, `0x2a89_4bfe_d24b_fbd6`, `0x11ee_129c_f9dd_ab2a`) |
| Production arithmetic / encoder source / algorithms | untouched |
| Benchmarks / CI workflow | untouched |

OD-37 changes a recording surface only. It does not re-measure encoder quality and does not change encoder behaviour.

## 7. Validation (this tree, macOS-aarch64)

| Check | Command | Result |
|---|---|---|
| Governed gates | the six `r21b_p0b_*` gates, each run individually | **6/6 pass** (1 passed / 0 failed each) |
| Full library | `cargo test --locked --lib` | **843 passed, 11 failed, 16 ignored** (870 run) — all 11 failures are names in the `ci.yml` `--skip` list, i.e. the standing environment-gated decoder/reference-parity set; **no FPE, `r21b_p0b` or other active test failed** |
| FPE suite | `cargo test -p ferrite-aac --lib aac_enc::fpe::` | **448 passed, 0 failed, 14 ignored** (as expected) |
| Public API | `cargo test -p ferrite-aac --test production_api` | **6 passed, 0 failed** (as expected) |
| Conversion app | `cargo test -p aac-convert` | **green** — 337 passed, 0 failed, 4 ignored across all targets |
| Lint | `cargo clippy --locked --all-targets` | **0 errors**; warnings 1 manifest + 101 lib + 3 + 2 examples + 392 lib-test (65 duplicates) = **434 distinct**. No warning is attributed to a line changed by this record |
| Formatting | `cargo fmt --all -- --check` | **exit 1 — pre-existing on `main`, not caused by OD-37.** 27 files differ at `e67641b`, none of them introduced here; `is_ms.rs` already had the same three hunks at HEAD (measured against `git show HEAD:`), and the changed lines fall inside the pre-existing unformatted array body |
| Licensing | `bash rust/tools/check-licensing.sh` | **exit 0** |
| Whitespace | `git diff --check` | **clean** |

The absolute full-library counts on this host differ from the Linux figures in OD-36 §10 (there, 852/11/16 on 879
tests) because some test modules are architecture-gated — for example `aac_enc::quant_avx2` is
`#[cfg(target_arch = "x86_64")]`. On this macOS-aarch64 host 870 tests run, and the pass/fail split keeps exactly the
same standing environment-gated failure set: the 11 failures are all `ci.yml` skip-list entries (`m5a_decode_check`
and ten `stream_driver` reference-parity tests), and the four remaining skip-list entries
(`intensity_probe_*`, `m511_profile_loop`) pass here.

## 8. Changes in this record

- `rust/src/aac_enc/fpe/tests/is_ms.rs` — the eleven moved `f_hash` literals, each with its superseded value
  retained verbatim in a dated `OD-37` comment; both canonical-evidence digest asserts re-recorded to
  `0x4a75_9b85_b5ff_74a6` with the OD-31 and pre-float values retained verbatim; the OD-36 pending notes replaced by
  the OD-37 recording statements; the stale "pending on macOS" docstring claim corrected.
- `docs/fpe/assessment/Phase2-OD36-float-tns-pin-rerecord-2026-12-14.md` — dated OD-37 corrections in §4.3 and §9
  (twelve → eleven, original wording retained verbatim), the §9 amendment recording the item as closed, and the
  lifecycle line.
- `docs/fpe/INDEX.md`, `docs/fpe/STATUS.md` — registration and removal of the stale "macOS-aarch64 pending" claims.
- This record.

**Not yet owner-accepted.** The PR carrying this record is a draft pending owner review.
