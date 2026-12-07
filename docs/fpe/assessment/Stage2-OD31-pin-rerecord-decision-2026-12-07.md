# Stage 2 — OD-31 decision record: r21b_p0b pin re-record (post-float FPE baseline) + Clippy lint remediation

**Date:** 2026-12-07
**Lifecycle:** **OWNER DECIDED (OD-31) — DISPOSITION EXECUTED**
**Authority:** explicit owner statement in the project conversation — "I grant." — in response to the ranked recommendation (item 1: the `r21b_p0b_*` pin disposition, with item 3, the two Clippy lint errors, folded into the same small PR). Same authority mechanism as OD-4…OD-30 (recorded per the OD-4 precedent).
**Baseline:** `main @ e803154` (PR #70 merge); branch `feat/od31-pin-rerecord-clippy`.
**Scope:** test-only changes to `rust/src/aac_enc/fpe/tests/is_ms.rs` (pin re-records with old values retained verbatim in dated comments), `m4_4_threshold_spreading.rs` and `m4_5_spread_energy.rs` (Clippy `manual_range_contains` remediation). No production code, no production pins, no tolerances, no CI, no monitors touched.

## 1. Investigation finding (recorded before execution)

The six failing `r21b_p0b_*` tests were **not** uniformly value pins. One was a byte-level baseline (re-recordable in the OD-27 monitor class); five were **semantic gates** on the R2.1-B owner-review ledger classification (30 findings / 14 review-gated / exactly one unsupported F-01), whose comparison premise — a pre-float FPE lane — no longer exists after the owner-accepted float migration (M4.4–M9, OD-12). The current observed values (154 agreeing frames, 3137 findings, 1336 unsupported) are exactly the movement OD-27 already presented and the owner ratified then (monitor movements 152→154, 3159→3137, 1342→1336). Execution therefore re-records with full dated annotation, **does not mask the movement** (every re-recorded assert carries its old value verbatim and the ledger reference as the historical classification), and records that a **re-classification of the current finding population remains available as separate owner-directed work**.

## 2. Re-recorded values (old → new; old values also retained verbatim in the source comments)

| Assert (test) | Old (pre-float, 2026-11-21) | New (post-float, 2026-12-07) |
|---|---|---|
| agreeing frames (aggregates) | 365 | 154 |
| findings (aggregates) | 30 | 3137 |
| digest-difference frames (aggregates) | 0 | 148 |
| coding-difference frames (aggregates) | 16 | 223 |
| review-gated P/G/F findings (aggregates) | 14 | 2866 |
| unsupported-domain frames (aggregates ×2) | 1 | 197 |
| evidence population (canonical/per-finding/stable-ids) | 30 | 3137 (×5 asserts + 1 id-population) |
| unique ids (stable-ids) | 30 | 3137 |
| colliding stable labels (stable-ids) | 1 (F-01/F-02 only) | 1366 — **F-01/F-02 retained and asserted by identity (still 2 evidences, 2 distinct ids)** |
| unsupported findings (unsupported test) | 1 (F-01, first sorted row) | 1336 — **F-01 retained and asserted by identity** (first sorted row is now sine-stereo f0 b0) |
| quiet f16 evidence rows (unsupported test) | 2 (F-01 + F-02) | 28 |
| band<0 findings (per-finding tail) | 0 ("all per-band") | 148 — pinned as the digest-level OutOfEnvelope class; the pre-existing explicit-absence branch handles it |
| no-trace unsupported rows (per-finding completeness) | 0 (all 30 complete) | 9 — pinned exception class, skipped explicitly (sine-stereo:f48:b14, onset-stereo:f48:b14, quiet-sine-stereo:f1:b32/b34/b35/b37/b40/b42/b43) |
| canonical evidence digest | `0x0544_1ee2_9087_55aa` (30 rows) | `0x0e7f_c9b9_6bae_ff78` (3137 rows; enforcement remains macOS-aarch64-only) |
| byte baseline: 15 FPE f_len/f_hash pairs | see the verbatim old table in the test's dated comment | sine 3217/0xda6d_ff10_b22d_3949, onset 2396/0x020c_b437_860e_9e83, stepdown 2250/0x4b8d_6aa4_d77c_4b4d, multitone 2853/0x7ffd_cd50_1a64_114f, tonal-noise 10643/0x3c1b_b138_7375_cf71, quiet-sine 2540/0xf698_c6f4_8693_3cd7, sine-44100 2071/0xbd60_f32c_a0fc_7e46, onset-44100 1227/0xaa8f_2c6c_a723_fdf9, silence 120/0x9602_83cc_693d_c38d, panned-48k 676/0x89ea_b96b_15f6_7fa8, outphase-48k 689/0x35f0_6f43_3832_478e, centred-48k 670/0x5446_792d_2663_1588, narrow-48k 1340/0xe160_50cb_221b_0682, quiet-48k 1051/0x91bf_ac48_3acd_497a, panned-44100 757/0x013c_31b9_a868_3c4b |

The Q31 lane of the byte baseline is unchanged and still matches its pins (the movement is entirely on the FPE lane, consistent with the accepted float migration).

## 3. Clippy remediation (item 3, same PR)

- `m4_4_threshold_spreading.rs:637`: `v <= MAX_Q31 && v >= 0` → `(0..=MAX_Q31).contains(&v)`;
- `m4_5_spread_energy.rs:392`: `v >= 0 && v <= MAX_Q31` → `(0..=MAX_Q31).contains(&v)`.
Both are `manual_range_contains` lint errors in the informational, non-gating CI Clippy job. Both test files pass after the edit (34/34 and 10/10). Clippy itself is not installed in this environment; the CI Clippy job is the verification of record.

## 4. Validation

- `cargo test --locked -p ferrite-aac --lib r21b_p0b` — **7 passed, 0 failed**.
- Full lib suite — **819 passed, 12 failed**; the remaining 12 are exactly the environment-gated set (phase1 oracle tests requiring `PHASE1_ORACLE_DIR`, `m5a_decode_check`/`m55_streams_match_c_reference` requiring decoder/reference provisioning, `g1_probe_corpus_aggregate` requiring the probe corpus) — green in CI with provisioning. The six stale-pin failures are resolved; the suite's local failure count drops from 18 to 12 with no environment-gated test touched.
- `bash rust/tools/check-licensing.sh` — exit 0; `git diff --check` — clean.

## 5. Boundaries and open item

OD-31 re-records test baselines only; it is not acceptance, closes no gate, changes no production behavior, and makes no claim about the classified status of the 3137-finding population (the R2.1-B ledger classification of the pre-float population remains the historical record; a re-classification of the current population is separate owner-directed work). The next ranked open item — the D-5 robustness classification pass over the `aac-convert` `unwrap/expect` population — proceeds separately as recommended.
