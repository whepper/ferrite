# PROPOSED OWNER DISPOSITION ADDENDUM — DRAFT ONLY

**DRAFT — PENDING OWNER ACCEPTANCE. NOT ACCEPTED. THIS IS NOT AN OWNER
DECISION, NOT AN ACCEPTANCE RECORD, NOT A GATE CLOSURE, AND NOT AN
AUTHORIZATION.**

This file is a proposed addendum/checklist for the owner's separate
disposition of the M4.4 WP1 full-domain re-validation evidence in this
directory. It has no effect unless and until the owner explicitly adopts it
in a dated owner statement and it is registered in the public FPE records.

## Subject

- **Evidence package:**
  `docs/evidence/m44-wp1-revalidation-2026-12-19/` (status: evidence
  delivered — pending owner acceptance by addendum).
- **Baseline:** Ferrite `main @ 6e01b078b6265dc68254da143a15efe995732ace`
  (2026-12-19; libm 0.2.16 deterministic rollout).
- **Scope:** M4.4 WP1 full-domain re-validation (`D = 0..=2^31−1`, Rev 3.6
  §7.5.2 item 4 / §7.5.3 D1/D2) with current production `libm` semantics.
- **Primary result:** variant `libm-exp2-stored` — two complete,
  byte-identical runs; 2,147,483,648 values evaluated; 0 recovery failures;
  0 cap violations; measured max `|error| = 1.19209289550781250e-7` stored LSB
  at `st = 721653899` (cap `2^−16`, margin 128.0×); `st = 0` exact `0.25`
  with recovered `0`; 94/94 boundary probes ok; comparison variants
  `libm-exp2-arg31`, `powf-arg31`, `hist-stdlib-powf` also pass (max
  `2.62260437011718750e-6`, margin 5.818182×). Limitations are recorded in
  the package README (reference-platform-only; re-implementation, not
  instrumentation; A1–A6 conditional; rerun required on any
  toolchain/platform/libm change; two-run determinism on this machine only).

## Proposed disposition language (owner to approve, modify, or reject)

- [ ] **Owner accepts** the M4.4 WP1 full-domain re-validation evidence
  package `docs/evidence/m44-wp1-revalidation-2026-12-19/` as post-libm
  re-validation evidence for continued project use, within its recorded
  limitations, without reopening or altering the 1 December 2026 M4.4 owner
  acceptance, its documented limitations, or any gate/authorization.
- [ ] Or: owner requests an independent review before disposition (not yet
  performed).
- [ ] Or: owner rejects or requests additional scope; state exact reason.

## Proposed bookkeeping if accepted

- [ ] Register a dated owner addendum referencing this package and the
  2026-12-19 digest approval of the re-validation scope.
- [ ] Record that the re-validation was executed with the reference-platform
  environment (macOS 27.0.1 arm64, Rust/Cargo 1.99.1, libm 0.2.16) and
  carries the recorded limitations verbatim.
- [ ] Confirm no production code, test, tolerance, pin, CI skip, default,
  gate, milestone acceptance/limitation, or authorization changes.
- [ ] Keep the proposed package's raw-artifact hash manifest external as
  recorded; do not rewrite historical WP2 or M4.4 records.

## Signature block (to be completed only by the owner)

- Owner disposition: ____________________ (pending)
- Date: ____________________
