# ADR-0005 — Retain the integer representation lane

Status: Proposed (Stage-1 authority retained). **Stage-2 note SUPERSEDED 2026-12-08** — see [ADR-0005 Stage-2 supersession](#adr-0005-stage-2-supersession-2026-12-08) below. Date: 2026-11-16.

## Context

FDK's block-floating-point machinery computes per-band headroom (`maxScale`),
`minSpecShift`, `nrgShift`, `finalShift`, TNS `shiftBits`/`tnsSpecShift`, and
the `mdctScale` trajectory. These exist to keep C's fixed-point arithmetic in
range. In a float engine they are numerically unnecessary (f64 has huge dynamic
range). **However, they are observable downstream**: `mdctScale` is part of the
output contract and drives the Q31 spectrum mapping used by quantization;
`finalShift`/`tnsShift`/`maxScale` are compared **exactly** in existing tests;
pre-echo aligns thresholds by `mdctScale`.

## Decision

FPE **retains the integer representation lane bit-exactly** in Stage 1: it
reuses the existing Q31 helpers (`map_spectrum_to_q31_into`,
`max_scale_spec_into`, integer raw sums + `max_nrg_for_shift`, `rescale_shifts`,
the integer `shiftBits` decision) to produce `mdctScale`/`finalShift`/
`tnsShift`/`nrgScaling`/`maxScale` identically to the Q31 engine. Only the
**value arithmetic** (energy sums, thresholds, spreading, PCM floor, pre-echo,
MS) becomes float in the **Q31-fraction domain** (`v_f = v_st/2^31`, `05` §1).
The value lane never feeds back into representation decisions (one-way
dependency).

## Consequences

- `mdctScale`/shifts/headroom match Q31 (and C) **bit-exactly**, so the existing
  exact-match assertions and downstream quantization behaviour are preserved.
- FPE differences are confined to value rounding ⇒ the tightest, cleanest
  differential surface; any deviation is attributable to float-vs-fixed-point
  value arithmetic alone.
- Some Q31 "scaffolding" remains (headroom/shift analysis). This is a
  deliberate fidelity choice, not an incomplete translation: the scaffolding
  produces observable representation decisions, while the psychoacoustic
  **model arithmetic** is fully float.
- **Authority and independence (FPE-3.1R1).** The integer representation lane
  remains authoritative for every representation decision (`maxScale`,
  `mdctScale`, `finalShift`, `tnsShift`, `nrgScaling`, `shiftBits`). Physical
  f64 energy is independent of Q31 input-mapping quantization: the value lane
  consumes `x_f = x·2^(−m)`, not the dequantized `X/2^31`. These are not
  required to be numerically identical; their difference is bounded by the
  derived Q31↔FPE energy envelope (`05` §9.2) and is never fed back into the
  lane. The lane's exactness requirements are unchanged.
- The integer raw-energy sums are computed for the maxNrg/shift decision; the
  float energy sums are computed for values. This is a small, bounded
  duplication (energy sums are cheap relative to TNS/quantization).

## Alternatives rejected

- **Pure-float headroom (ilog2/frexp), drop finalShift**: would let `mdctScale`
  drift by ±1 at power-of-two knife edges, changing the Q31 spectrum rounding
  and failing exact-match assertions; enlarges the validation surface to
  real-value equivalence everywhere. Defer to Stage 2 as a simplification
  research item with its own charter.
- **Skip representation decisions entirely (finalShift=0)**: same drift risk;
  breaks the observable contract.

## Stage-2 note

A pure-float representation lane (removing the integer headroom duplication)
is a legitimate future simplification, but it changes observable representation
decisions and requires re-validating downstream equivalence at the real-value
level. It is explicitly **out of Stage 1**.

---

## ADR-0005 Stage-2 supersession (2026-12-08)

**Status of this section: SUPERSEDES the [Stage-2 note](#stage-2-note) above. Nothing above is
rewritten or withdrawn; the Stage-1 decision it records remains the reason Phase 1 (#75) landed
bit-exactly.**

The Stage-2 note deferred a pure-float representation lane as "a legitimate future simplification
… explicitly out of Stage 1", pending "re-validating downstream equivalence at the real-value
level". The owner has now ratified that re-validation as **Phase 2** (issue
[#77](https://github.com/whepper/ferrite/issues/77)), with these decisions recorded verbatim in
[Phase 2 float-boundary decision record](../assessment/Phase2-float-boundary-decision-2026-12-08.md):

1. The quantizer (`quant.rs`, `quant_neon.rs`, `quant_avx2.rs`) keeps its Q31 spectrum +
   `mdctScale` contract; one clean conversion happens at that boundary.
2. The psy→frontend boundary becomes float-native (`f64` energies, thresholds, spread energies,
   MS energies and `log2` values).
3. `--engine q31` (`psy.rs`, the Q31 kernels and the Q31 output hashes) stays byte-identical.
4. Bit-exact Q31↔FPE differential tests are **gated or replaced, never silently rebaselined**.

Consequences for this ADR:

- The **retention** decision above is unchanged for Stage 1 and for the Q31 reference arm. It is
  the accepted description of the merged code up to and including Phase 1 (#75).
- The **deferral** is closed: a pure-float representation lane is now in scope. `maxScale`,
  `maxNrg`, `finalShift`, `nrgScaling`/`shiftBits` and `tnsShift` are scheduled for deletion from
  the FPE path; `mdctScale` survives as the single representation scalar because the quantizer
  contract requires it.
- The alternative rejected above ("pure-float headroom (`ilog2`/`frexp`), drop finalShift") is
  now the planned direction, and its stated cost — changing observable representation decisions
  and requiring real-value re-validation — is exactly what Phase 2 is chartered to pay.
- Implementation is **not** authorized by this ADR edit. It begins when the Phase 2 decision
  record's §5 architecture question (one float downstream path vs two) is answered, following the
  OD-4/OD-11/OD-12 precedent.

## ADR-0005 Stage-2 closure status (P2.5b, 2026-12-16)

**Status of this section: append-only status record. It rewrites nothing above and changes no
decision, gate or authorization.**

The [Stage-2 supersession](#adr-0005-stage-2-supersession-2026-12-08) closed the deferral and
named the deletions. The Phase 2 numeric work is now implemented through P2.5a-4b (form factor,
PE, S2 native `f64` on the FPE arm; `intensity_stereo` deliberately retained on Q31 under OD-39)
and, on branch `feat/p2-5b-float-scf-closure`, through P2.5b, which moves the S4/SCF Ld lanes
(`energy_ld`, `threshold_ld`, `form_factor_ld`) to native `f64` under the owner's R2(a) hybrid.

Two consequences are recorded here because they bound what this ADR now describes:

- **The retention decision continues to hold exactly as written.** `spectrum`, `scf`, the
  quantizer's `calcSfbDist`, `quant_spec` and the `DistCache` remain Q31 on both arms; that is the
  same boundary decision 1 of the Phase 2 record fixes, so S4 did not require a new ADR.
- **P2.5b is NOT accepted.** Its declared acceptance band is breached by a wide margin (FPE corpus
  −13.36 % against a `≤ +0.5 %` bound), so no closure claim is made for the Stage-2 work as a
  whole. The measured evidence, the withheld pin re-records and the remaining question (whether
  S4's count-valued and accumulated-sum Ld sites need the same C-table hybrid OD-39 chose for
  `prepareSfbPe`) are recorded in [STATUS.md](../STATUS.md), not here.

This section therefore records *progress*, not *completion*: the representation lane is retired
where the Phase 2 record scheduled it, and the FPE bitstream is still awaiting the owner decision
that would re-record its pins.

### OD-40 addendum (2026-12-16): band met

**Append-only. This addendum narrows the paragraph above; it rewrites nothing and changes no
decision, gate or authorization.**

The "P2.5b is NOT accepted" clause above stands, and the increment is still DRAFT FOR REVIEW. What
changed is the measurement it was based on: the −13.36 % corpus collapse recorded above has been
diagnosed and fixed under
[OD-40](../assessment/Phase2-OD40-float-scf-pin-rerecord-2026-12-16.md) (owner option 1, "do not
accept the collapse"). An A/B probe over the five ways the `f64` lane can differ from the Q31
reference showed that the collapse was **not** produced by the `invLd >> DIST_SHIFT` sites as first
suspected — forcing those onto C's table is identical to the exact law on every material — but by
two sites whose output is an **integer** (`calcSfbRelevantLines`' clamped line count and
`minSfMaxQuant`' scalefactor floor) plus the reference's truncating `>>`.

That is the same shape of finding as ADR-0005's original subject: the representation lane is not
just quantisation noise, it carries grain that downstream integer gates depend on. The retention
decision therefore extends beyond the quantizer boundary — **the Q31 Ld tables survive at exactly
the sites where the reference consumes an integer**, which is a narrower retention than this ADR's
Stage-1 text implies but a wider one than a pure-float stage would give.

After the hybrid the corpus is **+0.01 %** with **15/15** materials inside ±1.0 %, so the Stage-2
work no longer has an open band breach; it still has no owner acceptance, and the pins re-recorded
under OD-40 are test-only.
