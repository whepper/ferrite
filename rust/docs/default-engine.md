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
example `Ferrite 1.3.0 (FPE)` or `Ferrite 1.3.0 (Q31)`. The version comes from
Cargo package metadata (`CARGO_PKG_VERSION`), never a hardcoded string, and the
engine name is the lane the file was actually encoded with — including when it
differs from the default.

Since 0.5.0, the FPE lane also names the active perceptual models in that
field when they are opted in — e.g. `Ferrite 1.3.0 (FPE+tonality=1+ath@96)`
for the explicit opt-in pair. Both models are **off by default since OD-42
(18 December 2026)**, which reverses the OD-38 promotion of 16 December 2026
(`EncoderConfig::new` / `stereo_48k_adts`, and `aac-convert`'s
`PerceptualOptions::default` carried the promoted pair until then), so the
bare `(FPE)` label is once again both the default and the explicit opt-out
(`--no-perceptual`); under OD-38/OD-41 it identified only the opt-out.
Superseded OD-38 wording, retained verbatim:
*"The models are a property of the tool's FPE default, not of
`EncoderConfig::default()`, which stays default-off"* — that described the
pre-OD-38 arrangement, which OD-42 restores as the default. See
[ADR-0006](../../docs/fpe/adr/0006-fpe-perceptual-upgrades.md) §11, the
[OD-38 record](../../docs/fpe/assessment/Phase2-OD38-library-perceptual-default-2026-12-16.md),
and the
[OD-42 record](../../docs/fpe/assessment/ADR0006-OD42-perceptual-defaults-off-2026-12-18.md).

**ADTS limitation:** ADTS has no metadata container, so ADTS output carries no
encoder identity. For `--format adts` the identity appears only in the tool's
summary line (`encoder Ferrite 1.3.0 (FPE)` for the default lane); it is not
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
