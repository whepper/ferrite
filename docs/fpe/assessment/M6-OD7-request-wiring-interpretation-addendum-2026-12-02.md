# FPE M6 — Addendum to the merged OD-7 Authorization Request: §2.1 Parameter-Re-Type Wording Unimplementable Within the One-File Allowlist; Owner-Accepted Variant Recorded (2 December 2026)

**Date:** 2 December 2026.
**Subject:** wiring-interpretation record for
`assessment/M6-OD7-authorization-request-2026-12-02.md` (registered by
PR #31, `main @ f9ca4589`; the request file is preserved byte-for-byte and
unmodified — this addendum is a separate document, per the
historical-preservation rule and the M5 falsification-addendum precedent).
**Authority:** OD-7 granted 2 December 2026 by explicit owner statement in
the project conversation (owner: Jeroen Steenvoorde; single-word grant; same
authority mechanism as OD-4, OD-5, OD-6 and S1–S5, recorded per the OD-4
precedent), bounded by the merged request. The owner's **OD-8 disposition**
(wiring interpretation accepted; movement accepted as the documented M6 law)
was likewise granted by explicit owner statement in the project conversation
and is recorded per the OD-4 precedent here, in the M6 implementation report
remediation section, `docs/fpe/STATUS.md`, and `docs/fpe/INDEX.md`.
**Status:** documentation-only wiring-interpretation/disposition record. No
gate is closed, no acceptance is claimed, and Q31 remains the production
default.

---

## 1. The wording at issue

The OD-7 request §2.1/§2.3 describes swapping the `advance_thresholds`
**parameter type** to `FpePreEchoState` (the request's §2.1 call-site block
shows `preecho.control(&mut thr[w], mdct_scale)` on a re-typed parameter, and
§2.3 lists "the `advance_thresholds` parameter and the pre-echo call-site
swap" inside the one-file production allowlist
`rust/src/aac_enc/fpe/thresholds.rs`).

That parameter re-type is **not implementable within the §2.3 one-file
production allowlist**. This was verified empirically before implementing
(scratch edit + `cargo check`, then restored byte-for-byte from `HEAD`); the
complete evidence is recorded in the [M6 implementation report](M6-preecho-state-implementation-report-2026-12-02.md)
§2.1: changing the parameter to `FpePreEchoState` fails the lib build at
`fpe/orchestrate.rs:646:9` and `:666:13` (`E0308: expected &mut
FpePreEchoState, found &mut PreEchoState` — `FpeChannel.preecho` is the Q31
type in `fpe/mod.rs:87`), fails `--all-targets` in five existing test files
(`m4_2_advance_mirror`, `m4_3_clip_cap`, `m4_4_threshold_spreading`,
`m4_5_spread_energy`, `m5_pcm_floor` — all pass a Q31 `PreEchoState` to the
mirror and read its Q31 accessors), and would additionally require
`fpe/mod.rs` (field type/constructor), `fpe/output.rs`
(`assemble_channel(&PreEchoState)` → `psy::finish_channel`, read-only, takes
`&PreEchoState`) and the `FpeChannel::new` call sites — the Q31 type has no
`prev` setter, so the nm1 readout cannot be re-typed without touching
read-only files.

## 2. The owner-accepted variant

The implemented variant — accepted by the owner's OD-8 disposition — is the
one the M4 plan already anticipated (M4 plan §4 row 10, `docs/fpe/
M4-architecture-and-implementation-plan.md:316`: "**Delegated inside the
mirror** (M6 floats state); `FpeChannel.preecho` keeps the Q31 type"):

- The `advance_thresholds` **parameter keeps the Q31 `PreEchoState` type**
  as the persistent nm1-readout holder (`FpeChannel.preecho`, `fpe/mod.rs:87`).
- The **value lane** is floated through `preecho_control_f`
  (`fpe/thresholds.rs`): the exact float image of the holder
  (`FpePreEchoState::from_stored`, lossless — `05` §1.3) runs the `05` §6.5
  float law with the single `05` §7 boundary per band at the stored write,
  and the Q31 holder is advanced **in lockstep** through the identical
  `control` call the Q31 composite makes, applied to a pre-clamp snapshot of
  the window lane, so the nm1/m_nm1/calc_pre_echo readout consumed by
  `psy::finish_channel` stays exact (m_nm1/calc_pre_echo bit-exact; nm1
  within the M5 floor image of the memorized input, ±1).

The residual deviation from the request's §2.1 parameter-swap wording is
therefore confined to wiring inside the authorized one-file allowlist; no
read-only file, Q31 kernel, or `sfb.rs` was touched, and the M4 plan §4
row 10 disposition is honored exactly.

## 3. Disposition

The wiring deviation and the §5 movement were presented for owner
disposition in the [M6 implementation report](M6-preecho-state-implementation-report-2026-12-02.md)
(§2.1 and §5, stop-condition findings, no edits made at presentation). The
owner **granted the OD-8 disposition by explicit owner statement in the
project conversation on 2 December 2026** (owner: Jeroen Steenvoorde; same
authority mechanism as OD-4, OD-5, OD-6, OD-7 and S1–S5; recorded per the
OD-4 precedent): the **wiring interpretation is accepted** (holder keeps the
Q31 type; float value lane via `preecho_control_f` with lockstep holder
sync), and the **movement is accepted as the documented M6 law** (the `05`
§7 round-vs-truncate stored image and the exact-vs-truncated `scaling+1`
shift-branch comparison, M6 implementation report §5/§7). The remediation
executed under that disposition is recorded in the M6 implementation report
remediation section: the M6 divergent audit rows classified in the audit's
test-only known-divergence surface (exact-match only, `q31_tol` untouched),
the six `r21b_p0b_*` monitor signatures re-recorded (PR #23 pattern; pinned
right values untouched), each classified row and signature
mutation-checked, and the documentation records updated. No quarantine
body, pinned right value, or tolerance was touched; the Q31
kernel/composite/`sfb.rs` remain byte-identical — Q31 stays the production
default and numerical reference.

## 4. Boundary

This addendum changes no authorization, gate, acceptance, or milestone
status beyond the recorded OD-8 disposition. OD-7 (and OD-8) are
implementation/remediation authorizations only — not acceptance, closing no
gate; M6 acceptance and independent review remain deferred to the post-M6
bundle; M4.6 (doc/test only) and M7+ remain unauthorized. The OD-7 request
document itself is preserved byte-for-byte (its "DRAFT — OWNER DECISION
REQUESTED; NOT AUTHORIZED" wording described the pre-grant state and is
superseded on that single point by the recorded OD-7 grant, as STATUS.md and
INDEX.md already record).
