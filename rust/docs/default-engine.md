# Default psychoacoustic engine

**Status date:** 2026-12-02

**Decision:** OD-12 — owner promotion decision, granted 2 December 2026 by
explicit owner statement in the project conversation (owner: Jeroen
Steenvoorde). Full record:
[`docs/fpe/assessment/FPE-default-promotion-decision-2026-12-02.md`](../../docs/fpe/assessment/FPE-default-promotion-decision-2026-12-02.md).

## What the default is

The production encoder uses the **floating-point psychoacoustic engine (FPE)**
by default. The fixed-point **Q31** engine remains in the tree, fully
functional, and is kept as the **numerical reference**.

Both engines stay explicitly selectable:

| Mode | How to select | Result |
|---|---|---|
| Default | omit the flag (`EncoderConfig::new`, `Encoder::new`) | FPE |
| Explicit FPE | `--engine fpe`, `EncoderConfig::with_psy_engine(PsyEngineKind::Fpe)` | FPE |
| Explicit Q31 | `--engine q31`, `EncoderConfig::with_psy_engine(PsyEngineKind::Q31)` | Q31 |

`aac-convert` exposes the selection as `--engine fpe|q31`; the library exposes
it as `EncoderConfig::with_psy_engine`, and `Encoder::new` honours the
caller's choice.

## Encoder identification in output files

Every M4A file records `©too` = `Ferrite <crate version> (<engine>)`, for
example `Ferrite 2.0.2 (FPE)` or `Ferrite 2.0.2 (Q31)`. The version comes from
Cargo package metadata (`CARGO_PKG_VERSION`), never a hardcoded string, and the
engine name is the lane the file was actually encoded with — including when it
differs from the default.

The engine field is always the bare lane label (`Ferrite <version> (FPE)`
or `(Q31)`). The former Phase 3 models were removed entirely on
2026-12-18 (owner direction; SQAM matrix evidence in
`docs/evidence/sqam-matrix-2026-12-18/SUMMARY.md`), including their opt-in
flags and identification suffixes; they had been off by default since
OD-42, so default output is unchanged. The historical record of the
promotion and reversal lives in `docs/fpe/STATUS.md` and the OD-38 /
OD-41 / OD-42 records it indexes.

**ADTS limitation:** ADTS has no metadata container, so ADTS output carries no
encoder identity. For `--format adts` the identity appears only in the tool's
summary line (`encoder Ferrite 2.0.2 (FPE)` for the default lane); it is not
recoverable from the bitstream.

## Known limitation carried by the promotion

The promotion was decided on objective evidence (OD-10 objective metrics plus
the milestone evidence and independent reviews) and it is **not yet confirmed
by listening test**. The post-M6 listening confirmation remains open under the
**pre-registered OD-11 protocol**
([`docs/fpe/evidence/post-m6/FPE-OD11-listening-test-protocol-2026-12-02.md`](../../docs/fpe/evidence/post-m6/FPE-OD11-listening-test-protocol-2026-12-02.md)),
whose ABX code→lane key is sealed. Sealed key SHA-256:

```
de538e0825b538cd97f3d7336842f6b9c04136930ca0044819cac99401392ae9
```

No trials have been run and no results exist. If the listening phase finds a
perceptible regression, that finding is recorded under OD-11 and the default
selection is revisited; until then this limitation stands as a documented
deferral, not as a closed gate. OD-42 (2026-12-18) subsequently reversed the
promotion to opt-in pending corpus validation; this section is retained as
the promotion-era record.
