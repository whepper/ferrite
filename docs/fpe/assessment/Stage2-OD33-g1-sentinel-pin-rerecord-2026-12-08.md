# Stage 2 — OD-33 decision record: `g1_probe_corpus_aggregate` sentinel-pin re-record + CI re-enablement

**Date:** 2026-12-08
**Lifecycle:** **OWNER DECIDED (OD-33) — DISPOSITION EXECUTED**
**Authority:** explicit owner statement in the project conversation — "I follow your recommendations." — in response to the finding raised while preparing the `0.5.0` release: the tag was pushed, the release workflow failed closed at this test, and the `publish` job was skipped so nothing reached crates.io. The owner adopted the recommended remedy (re-record the drifted pins, re-enable the test in CI, do **not** widen the release workflow's skip set).
**Baseline:** `main @ 167afdd` (PR #91 merge); branch `vibe/od33-g1-pin-rerecord-3dbd01`.
**Scope:** test-only changes to `rust/src/aac_enc/fpe/tests/probe_envelope.rs` (three sentinel-count pins re-recorded with the old values retained verbatim in a dated comment), one CI skip removed from `.github/workflows/ci.yml`, plus this record and the index/status registration. **No production code, no production pins, no tolerances, and no `publish.yml` change.**

## 1. Why this surfaced only now

`probe_envelope::g1_probe_corpus_aggregate` asserts exact sentinel-class counts on the in-repo probe corpus. Its pins were correct when the test was created (`fe73705`) and passed there.

- `ci.yml` has **skipped** this test since `de26328` ("ci: classify known R2.2 baseline divergences", PR #8), so the drift never turned CI red.
- `publish.yml` **never** skipped it. Its skip list (15 entries) is narrower than `ci.yml`'s (22): it omits this test and the six `r21b_p0b_*` gates.
- The `v0.4.0` release tag predates `fe73705`, so the test did not exist when that release published. `v0.5.0` is the first tag-triggered release to contain it.

The test therefore failed for the first time in the release workflow:

```text
assertion `left == right` failed: Class grouped-B count
  left: 47
 right: 3
```

The `publish` job is gated on `validate`, so it was **skipped**: no crate was published and no partial release state was created. The workflow failed closed as designed.

## 2. Bisected attribution

Each drifted count was bisected to a single owner-authorized float migration, and verified by executing the test at both the parent and the child commit. The corpus and the audit harness are unchanged between those points, so the movement is attributable to the migration alone.

| Count | Before | After | Introduced by | Verification |
|---|---|---|---|---|
| `grouped_b` | 3 | 47 | **M3 float band energy** — `1667ebc` "Fpe/m3 baseline (#7)" | `1667ebc^` = `fe73705` → 3; `1667ebc` → 47 |
| `long_spread_b` | 78 | 98 | **M4.5 spread-energy float call-site swap** — `9012740` (OD-5) | `9012740^` = `59dc95e` → 78; `9012740` → 98 |
| `short_spread_b` | 0 | 3 | same M4.5 swap | `9012740^` = `59dc95e` → 0; `9012740` → 3 |

All other pinned counts (`long_a` 74, `short_a` 0, `long_b` 221, `short_b` 3, `grouped_a` 0, `long_spread_a` 0, `short_spread_a` 0, `short_tns_spec_shift_seen` 0) already match and are **not** touched.

The audit's own per-comparison results are clean at the re-recorded values: `grouped energy: n=520 fail=0 unsupported=0` and `failures: energy=0 value=0 Ld=0 identity=0 unsupported=0`. Only the **Class B population** moved, which is exactly the quantity the divergence classes exist to count — a row whose FPE/Q31 energies differ but remain inside the R2.2 bound. That is the expected fingerprint of a float migration, not a regression signal.

## 3. Re-recorded values (old → new)

| Assert | Old (at `fe73705`) | New | Retained in source |
|---|---|---|---|
| `Class grouped-B count` | 3 | 47 | old value verbatim in the dated comment |
| `spread Class B long count` | 78 | 98 | old value verbatim in the dated comment |
| `spread Class B short count` | 0 | 3 | old value verbatim in the dated comment |

## 4. CI re-enablement (the substantive fix)

The skip was removed from `.github/workflows/ci.yml`, so the test is enforced on every CI run. This is the part that prevents recurrence: the drift existed for eleven days of main-branch history and was invisible **because** CI skipped the test, not because the pin was hard to verify.

`publish.yml` is deliberately **not** changed: widening its skip set to match `ci.yml` would have unblocked the release while preserving the blind spot. The release gate found a real, if benign, drift that the ordinary gate had stopped looking for, and the correct response is to restore the ordinary gate rather than broaden the release exemption.

The six `r21b_p0b_*` gates remain skipped in `ci.yml` and remain enforced in `publish.yml`. They pass; they are out of scope here and are not altered.

## 5. Correction of a propagated mischaracterization

The OD-31 decision record states that the 12 remaining full-suite failures are "exactly the environment-gated set (… `g1_probe_corpus_aggregate` requiring the probe corpus) — green in CI with provisioning." **That is wrong for this test.** It requires no external provisioning: the probe corpus is generated in-repo and the test runs in ~0.1 s. It was failing on a stale assertion, and it is red in CI precisely because it was skipped rather than provisioned.

That wording was inherited into later reporting — including the `0.5.0` release notes, which describe all 12 local failures as environment-gated — and is corrected here and in those notes. Eleven of the twelve are genuinely environment-gated (`PHASE1_ORACLE_DIR` oracle dumps, decoder/reference provisioning); this one was not. The OD-31 record itself is retained unmodified as the historical record; this section is the correction of record.

## 6. Validation

- `cargo test --locked -p ferrite-aac --lib g1_probe_corpus_aggregate` — **1 passed, 0 failed** (this also proves no further stale assertion was hidden behind the first failure).
- Full lib suite — see the PR body for the measured counts on this branch.
- `.github/workflows/ci.yml` parses as YAML and the modified `run:` block passes `bash -n`.
- `bash rust/tools/check-licensing.sh` — exit 0; `git diff --check` — clean.

**This is not an acceptance of the R2.2 divergence population.** It records that three pins were stale relative to already-ratified migrations, and that the test is now enforced again. A re-classification of the Class B population remains separate owner-directed work.
