# Independent AI model review — FPE M7/M8 (2026-12-03)

**Status:** INDEPENDENT AI MODEL REVIEW — NOT HUMAN OR ORGANIZATIONAL APPROVAL; NOT OWNER ACCEPTANCE; CLOSES NO GATE. Review verdicts are not acceptance.

**Reviewer:** a fresh-context AI subagent (read-only), not the implementing session. **This is an AI model review, not perceptual evidence.**

**Baseline:** `feat/fpe-m8-validation` @ `0b636a7` (M8), with M7.1–M7.4 merged on `main` (`2d6994f`, `1d01f73`, `5ee81af`, `f77aa95`); `origin/main` = `f77aa95`.

**Artifacts reviewed:** `docs/fpe/INDEX.md`, `STATUS.md`, the M7 OD-16–OD-20 records, the M8 OD-21 records, `05` §6.6–§6.8, `07` §8; implementation `fpe/energy.rs`, `fpe/orchestrate.rs`, `fpe/output.rs`, `aac_enc/tns.rs`; suites `m7_1_ms_energies.rs`, `m7_2_grouping.rs`, `m7_3_tns_integration.rs`, `m7_4_output_ld.rs`, `m8_numerical_safety.rs`.

**Re-executed by the reviewer:** focused `fpe::` 400/7/10 (the 7 documented pre-existing red); Tier-A 780/0/12; `production_baseline` 2/2; R2.2 monitor 7/7 exit 0; `aac-convert` green; `production_api` 6/6; doc tests 19/19; licensing OK; `git diff --check` clean; `cargo package --list` exit 0. Counts matched the M8 report; no tracked files modified.

## Verdicts

| Area | Verdict |
|---|---|
| Correctness (M7.1–M7.4) | PASS WITH FINDINGS — no functional defect |
| Numerical safety (M8) | PASS WITH FINDINGS — property tests non-vacuity-insensitive; no NaN/Inf/full-encoder coverage |
| Test quality | PASS WITH FINDINGS — M7.1 call-site unguarded (HIGH) |
| Documentation/provenance | PASS WITH FINDINGS — gate labels overstate; stale module docs |
| **Overall** | **PASS WITH FINDINGS** — no BLOCKER; 2 HIGH (test coverage + gate reporting) |

## Findings (as raised)

**HIGH**
- **H-1** — M7.1's orchestration swap is unguarded: the suite tests the kernel directly and the differential envelope passes on exact equality, so a Q31 call-site revert would stay green. *Remediated under OD-22 with a test-only MS-lane dispatch counter asserted by the differential harness.*
- **H-2** — M8 "G3 PASS" is not the formal G3 (Tier-B blocked, `cargo package` not recorded). *Remediated by qualifying the gate table.*

**MEDIUM**
- **M-1** — M8 property tests non-vacuity-insensitive. *Remediated with positive/resolved-energy, mid/side, spread-propagation and pre-echo-change assertions.*
- **M-2** — "G4 PASS" overclaims the formal corpus/edge-fixture gate. *Qualified to the kernel-level property subset.*
- **M-3** — G5/G8 evidence not in the repo record; review artifact not at HEAD. *Review artifact registered; CI decode job cited.*
- **M-4** — M7.1 report header contradicts its §5. *Dated correction added.*
- **M-5** — stale FPE module docs (Q31 delegation/default). *Updated.*
- **M-6** — M7.3 suite omits the LFE/D-022 tests named in OD-19. *Dated scope amendment citing the existing `m2_stages` D-022 coverage.*

**LOW/INFO** — synthetic M7.2 inputs (amended); weak M7.4 floor test (exact-floor case added); `1e-300` not subnormal (fixed to a true subnormal); no NaN/Inf injection (semantics documented); OD-17 wording (addendum); kernel/TNS doc contradiction (fixed); stale STATUS (updated); cap nuance and a sample-arithmetic typo (INFO, no action).

## What the reviewer did not verify

C↔FPE Tier-B (G1/G2), the G5 CI job locally, G6/M9, a full `cargo package` build, independent reproduction of the M7.1 14-LSB sample, private-workbench artifacts, other platforms, or mutation testing of the new suites. The reviewer's own artifact is this document; it is an AI review, not acceptance.
