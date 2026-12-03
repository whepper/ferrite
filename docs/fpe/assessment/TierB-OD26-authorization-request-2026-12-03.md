# Tier-B harness completion — OD-26 Bounded Authorization Request (C↔FPE comparison stages S2–S8, tag→stage mapping, full corpus, `tol_C_FPE` envelope)

**Date:** 2026-12-03
**Lifecycle:** **DRAFT — OWNER DECISION REQUESTED; NOT AUTHORIZED**
**Public documentation baseline:** `main @ bcb1fd8ac988a2bac638cc500a87d7f4c261132c` (PR #48 merge; green CI)
**Production/default engine:** FPE (OD-12, 2 December 2026; unchanged by this request — **no production change**)
**Precedent:** the bounded OD-4…OD-25 line (conversation-granted, recorded per the OD-4 precedent); structurally closest: the [M6 OD-7 request](M6-OD7-authorization-request-2026-12-02.md) (single-allowlist call-site swap) and the [M8 OD-21 request](M8-OD21-authorization-request-2026-12-03.md) (bounded validation harness work, test-only).
**Bounding documents:** the [Tier-B provisioning proposal](Tier-B-provisioning-proposal-2026-12-03.md) (§2 Option A, §5 guardrails, §6 harness changes, §8 stop conditions) and the [Tier-B provisioning result](Tier-B-provisioning-result-2026-12-03.md) (§4 what remains, §4 stage-mapping note). This request is the bounded authorization those documents anticipate; it does not modify them.

---

## 1. Decision requested

The owner is asked to decide **OD-26: a bounded, test-only authorization to complete the C↔FPE Tier-B comparison harness** under Option A of the Tier-B provisioning proposal, consisting of:

1. **the S2 oracle-tag→stage mapping** as its own explicit deliverable (the known blocker recorded in the provisioning result's stage-mapping note: `THR0`/`THR1`, `PSY THR`/`PSY NRG`, and the S1 block's `PTHLD`/`SENL`/`WTHLD`/`WENLD` tags must be mapped to their exact pipeline stages before any S2+ assertion is written);
2. **the S2–S8 stage comparisons** (`THR*`, `S3Q`, `S4Q`, `S5QMAX`, `S6FINAL`, `S8FINAL` oracle tags) on the **full `07` §6 corpus** (the 15 deterministic fixtures plus the committed music/speech set), replacing the first stage's structural bounds with the documented **`tol_C_FPE = q31_tol + Q_b + T_b + 1.5` per-band envelope** (`07` §5);
3. **a loud skip discipline** for all opt-in Tier-B tests (env-gated via the existing `PHASE1_ORACLE_DIR`/`FDK_REF_DIR` pattern; **SKIP ≠ PASS**, exit 2, per `07` §7.1) and a **preflight that fails loudly** on missing reference/dumps/decoder — never a silent skip;
4. **triage and evidence**: every out-of-envelope or new-flip finding triaged as residue vs structural, pinned only with a further owner approval; a Tier-B report registered under `docs/fpe/evidence/` with exact commands, baseline, reference commit/tree hash, corpus identity, results, and limitations; raw dumps/logs + SHA-256 manifest archived in the private workbench (batch to be recorded).

This is an authorization request, not an authorization record: until a separate explicit owner decision is recorded, **the Tier-B harness completion remains NOT AUTHORIZED**. Nothing in this request claims a G1/G2 pass; G1/G2 close only on a full §6-corpus run with an accepted report.

## 2. Scope — the exact allowlist

**Test-only files (new or extended):**

- `rust/src/aac_enc/fpe/tests/m9_tierb_fpe.rs` (existing opt-in S1/frontend test, extended), and/or a new sibling `fpe/tests/` Tier-B test module (e.g. `m9_tierb_stages.rs`) reading the oracle dumps;
- `rust/tools/run-reference-validation.sh` (add an `--fpe` arm or a wrapper feeding the FPE outputs to the same oracle comparison; no change to its existing Q31 behavior or exit semantics);
- `docs/fpe/evidence/` (the new Tier-B report + the tag→stage mapping section within it) and the matching `docs/fpe/STATUS.md` registration entries.

**Explicitly out of scope (unchanged):** production code (`rust/src/aac_enc/**` outside `cfg(test)` harness additions), Q31 kernels, test pins, tolerances (`q31_tol`/`tol_ld`/`tol_C_FPE` values are consumed, never widened), CI workflows and skip lists, monitors, license headers, the pinned reference revision file, and the upstream C tree (never edited, never vendored).

**IS-probe disposition (§4) is a separate sub-decision inside the same grant**; the harness work proceeds on the 13/15 subset either way and the driver keeps reporting INCOMPLETE while the skips remain.

## 3. Reference provisioning facts (updated since the proposal)

The proposal's open question 2 (network availability vs the Option C archive fallback) is resolved and does not require a decision:

- The pinned reference commit **`f14ad40a574a4132df947d15e9fb14bee91cc8a5`** is available in the published remote [`whepper/fdk-aac-reference`](https://github.com/whepper/fdk-aac-reference), where it is an ancestor of `main` (verified in this session: the published `main` is exactly one publication-prep commit, `026568c`, ahead of the pin).
- Provisioning therefore follows the proposal's Option A as already executed in the first result: checkout at the pinned commit outside the Ferrite tree, `rust/tools/check-reference.sh --ref-dir` identity check (stop on mismatch), CMake build of the reference library + `enc_oracle`, dump generation for the §6 corpus. `FDK_REF_DIR` is a session-only environment variable; nothing is vendored into the public repo.
- Option B (containerized periodic re-run) is **deferred**, per the recommendation the owner accepted: decide only after the first full pass. No CI change is requested now.

## 4. IS-probe disposition — sub-decision requested

The Q31 Tier-B run is INCOMPLETE (13 pass / 2 skip / 0 fail) because `intensity_probe_c_oracle_parity` and `intensity_probe_wav_parity` need the opt-in `IS_PROBE_WAV`/`IS_C_ORACLE` inputs, which are not generated by repo tooling. Two dispositions are offered; either is compatible with OD-26:

- **(a) Provision the inputs:** the owner supplies (or points to) the IS-probe WAV fixture and the C-oracle dump for it; the two tests are then executed. No repo change is needed — they are already opt-in env-gated.
- **(b) Record a skip disposition:** the owner records a dated disposition accepting the two skips as a documented limitation (the Q31 Tier-B clause then closes as "13/15 with accepted skips" on that evidence, with the driver's SKIP ≠ PASS semantics retained verbatim in the report).

Default if the owner grants OD-26 without specifying: **(b)**, recorded as an owner disposition per the OD-5a/OD-6a precedent, with the option to switch to (a) later.

## 5. Stop conditions

- Reference identity mismatch or missing files → stop (`check-reference.sh`); no force-checkout/reset/clean.
- Oracle build or toolchain drift → record versions and stop for an owner decision (Option B is the eventual remedy, not assumed here).
- Dump/corpus identity drift → hash fixtures and dumps; stop on mismatch rather than re-generate silently.
- Any out-of-envelope or new-flip finding → triage (residue vs structural); pin only with a further owner approval; no tolerance is widened silently.
- Any movement in existing active tests, pins, monitors, or signatures → record old and new values verbatim and present the disposition to the owner before proceeding (the M5 §5/M6 §5 precedent).
- Missing IS-probe inputs remain skips (exit 2); they are never converted to passes or removed.

## 6. Validation plan (on grant)

- New/extended Tier-B tests are opt-in and skip loudly when the reference/dumps are absent; the standard CI matrix, its skip lists, and the R2.2 baseline monitor are untouched and stay green.
- `cargo test --locked --lib` focused + Tier-A runs on the reference platform, with counts recorded before/after (new tests are additive; no existing test may move).
- `git diff --check` and `rust/tools/check-licensing.sh` clean.
- A Tier-B report is registered under `docs/fpe/evidence/` and the `docs/fpe/STATUS.md` / index entries are updated in the same documentation change.

## 7. Effort estimate (from the proposal §7, adjusted for completed provisioning)

| Step | Estimate |
|---|---|
| S2 tag→stage mapping (analysis + written mapping section) | 0.5–1 day |
| S2–S8 comparisons + `tol_C_FPE` envelope + preflight (Rust-side, test-only) | 1–2 days |
| Full §6-corpus run + triage | 1–2 days |
| Report + evidence archive + registration | 0.5 day |

**Total: ~3–5 days** to a complete G1/G2 evidence run for the owner to accept or reject on its recorded evidence.

## 8. Not authorized by this request

G1/G2 closure, any gate claim, any production change, any tolerance/pin/monitor/CI change, Option B containerization, the OD-11 listening trials (separate outstanding task), and any new milestone beyond the Tier-B harness completion itself. A Tier-B pass is claimed only by a later accepted report, never by this authorization.
