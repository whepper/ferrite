# M8 OD-21 authorization request — full differential validation (DRAFT)

**Status:** DRAFT — OWNER DECISION REQUESTED; NOT AUTHORIZED.

**Baseline:** `main @ f77aa95` (M7.4 merged). Reference platform `aarch64-apple-darwin`, Rust/Cargo 1.99.1.

## 1. M8 tasks and feasibility at baseline

| Task | Feasibility |
|---|---|
| FPE-8.1 C↔FPE Tier-B every stage | **BLOCKED** — requires the pinned C checkout + oracle dumps + decoder (`07` §7: "Tier-B remains BLOCKED/INCOMPLETE without the reference checkout/oracle/decoder; no pass is claimed"). No committed oracle dumps; the reference validation is opt-in and not available in this environment. |
| FPE-8.2 triage/pin exceptions | only meaningful once 8.1 runs; the existing Q31↔FPE Tier-A envelope/triage is already green. |
| FPE-8.3 FPE-selected encode + decode | **already covered** — `production_api` exercises FPE encode; CI's `Independent AAC decode validation` decodes the corpus. |
| FPE-8.4 numerical-safety property/fuzz (G4) | **actionable** — add a deterministic property test over random/edge spectra asserting finite energies/Ld, non-negative thresholds, and no boundary panic. |
| FPE-8.5 licensing hygiene (G7) | **already covered** — `check-licensing.sh` + `git diff --check`. |
| FPE-8.6 public API exposure | **done** (PR #37) — `with_psy_engine`/`PsyEngineKind` public and documented. |
| G3 no regression | `production_baseline` 2/2 (default FPE path per OD-12; internal reference Q31). |
| G9 default unchanged | **superseded by OD-12** — the owner promoted FPE to the production default; Q31 remains the selectable numerical reference. |

## 2. Proposed bounded scope

- New `fpe/tests/m8_numerical_safety.rs`: deterministic property test over random and edge-case spectra (zeros, subnormals, full-scale, alternating, tiny bands, silent bands) through the float energy/threshold/MS kernels; assert finite energies and Ld, non-negative stored thresholds, the `fraction_to_stored` boundary contract, and no panic.
- A `m8` report recording: G3/G4/G5/G7 status, the Tier-B BLOCKED status with the exact reason, and the G9 supersession by OD-12.
- **Independent model review** of the M7/M8 work (the owner's explicit request), recorded as a review artifact; a review verdict is not acceptance and closes no gate.

**Production allowlist:** none (test/docs only). Test-only: `fpe/tests/m8_numerical_safety.rs` + `tests/mod.rs`.

## 3. Explicitly out of scope

- Any production arithmetic, Q31 kernel, representation, tolerance, pin, CI, or monitor change.
- Claiming G1/G2 (C↔FPE Tier-B) pass — it remains BLOCKED.
- M9 (performance, final audit), the OD-11 listening trials.
- Any default-engine change.

## 4. Expected movement

**None** — test/docs only.

## 5. Validation

- New M8 suite green.
- Focused `(397 + N_new)/7/10`, Tier-A `(777 + N_new)/0/12`, `production_baseline` 2/2, monitor 7/7 exit 0.
- Licensing + `git diff --check` clean.

## 6. Recommendation

Authorize the bounded M8 (property test + report + independent review). Record Tier-B as BLOCKED without the C reference rather than claiming a pass. The independent review substitutes for the listening phase per the owner's direction, but it is an AI model review, not human/organizational approval, and it does not establish perceptual equivalence.