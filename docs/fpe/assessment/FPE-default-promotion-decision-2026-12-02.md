# OD-12 — FPE default promotion (owner decision record)

**Artifact type:** owner decision record + implementation basis
**Status:** **OWNER DECIDED** (OD-12 granted 2 December 2026) — implementation executed on `feat/fpe-default-promotion`; **not merged, not released**
**Owner:** Jeroen Steenvoorde
**Decision date:** 2 December 2026
**Revision:** Rev 1
**Applicable baseline:** `origin/main` @ `0f5dce34e300412702c284d8335e37fb220d5b30`
**Precedent:** recorded per the OD-4 precedent (explicit owner statement in the project conversation, written into a bounded repository record)

---

## 1. The decision

The owner **granted OD-12 on 2 December 2026 by explicit statement in the project
conversation**: promote the floating-point psychoacoustic engine (FPE) to the
production default **now**, accepting the engineering agent's path-1
recommendation, with the post-M6 listening-test confirmation recorded as a
**deferred limitation** under the **pre-registered OD-11 protocol**.

Scope, extended in the same conversation by the owner:

1. the production default engine becomes **FPE**;
2. **both engines remain explicitly selectable**;
3. the encoder/conversion tool identifies **the engine and the version** it used
   in its metadata, not just "Ferrite".

This record is not a listening-test result, not a gate closure, and not a
release authorization. It records the promotion decision, its evidence basis,
its scope, the limitation it carries, and the inventory on which the
implementation was built.

## 2. Evidence basis

### 2.1 Objective metrics (OD-10)

[`../evidence/post-m6/FPE-OD10-objective-metrics-report-2026-12-02.md`](../evidence/post-m6/FPE-OD10-objective-metrics-report-2026-12-02.md)
(Rev 2), measured through the production `Encoder` path against the Q31
reference on the committed corpus:

| Metric (FPE − Q31) | n | median | mean | pos/neg/zero |
|---|---|---|---|---|
| actual bitrate (kbps) | 162 | −0.032 | −0.258 | 29/90/43 |
| SNR (dB) | 150 | 0.000000 | −0.00427 | 35/67/48 |
| segmental SNR, mean (dB) | 150 | 0.000000 | −0.0214 | 38/65/47 |
| encode time (ms) | 162 | +0.026 | +0.0803 | 125/35/2 |

Relative form: bitrate −0.074 % median, encode time +1.60 % median. Every
"non-timing" metric is reproducible: 0 / 324 differences in ADTS SHA-256,
decoded-WAV SHA-256, source PCM SHA-256 and 0 / 324 × 16 non-timing fields
between the two runs.

The large-magnitude SNR movements are concentrated on the items where the audit
harness records threshold-Ld divergence (median |ΔSNR| 0.00087 dB for items
with ≥ 4 audit rows vs 0.000034 dB for the rest). The worst individual case is
`onset-mono-44100` VBR-6 at **−1.06 dB**; the largest gain is
`sine-stereo-44100` VBR-6 at **+1.25 dB**. The audit harness reports
`fail = 0` for every energy class (long/short rescale and spread, grouped), with
`121` threshold-Ld rows classified under the owner's OD-8 disposition.

### 2.2 Independent reviews

| Review | Verdict |
|---|---|
| [M4.4 Gate 10 independent review](../assessment/M4.4-Gate10-independent-review-mistral-vibe-2026-12-01.md) | production kernel **PASS WITH FINDINGS**; evidence bundle not ready as then submitted (B-1 BLOCKER, H-1–H-7 HIGH) — remediated test-only, remediation accepted by the owner |
| [M4.4 Gate 10 closing review, independent model family](../assessment/M4.4-Gate10-closing-review-independent-model-2026-12-01.md) | no BLOCKER/HIGH; one new MEDIUM documentation finding plus carried LOW/INFO — all four first-review mutations re-caught |

Both reviews are **independent AI model reviews**, and the owner consciously
accepted that standard for the M4.4 acceptance of 1 December 2026. Neither is
human or organizational approval, and neither is owner acceptance.

### 2.3 What the evidence does **not** establish

No listening test has been run. The objective metrics are not a perceptual
result, and this record does not claim perceptual equivalence or improvement.

## 3. The deferred listening limitation

The post-M6 listening confirmation remains **open** under the **pre-registered**
[OD-11 listening-test protocol](../evidence/post-m6/FPE-OD11-listening-test-protocol-2026-12-02.md)
(SHA-256 `b046468d2412d9ce19359598b5f5dc35e9bb797864cca3665cf91176b9297662`):

- ABX, double-blind, FPE vs Q31 at identical settings, through the production
  `Encoder` path, six pre-registered conditions, 16 trials per condition per
  listener, opaque file codes;
- the code→lane key is **sealed**; its published SHA-256 is
  `de538e0825b538cd97f3d7336842f6b9c04136930ca0044819cac99401392ae9`;
- **no trials have been run and no results exist or were analyzed.** The
  protocol and key remain exactly as pre-registered; the promotion does not
  amend them.

If the listening phase later finds a perceptible regression, that finding is
recorded under OD-11 and the default selection is revisited. Until then this
limitation stands as a **documented deferral**, not as a closed gate and not as
a silent omission.

## 4. Promotion scope as implemented

| Element | Change |
|---|---|
| Selection default | `PsyEngineKind::default()` is now `Fpe`; `EncoderConfig::new` / `new_with_mode` therefore produce FPE |
| Production selection surface | `Encoder::new` now **preserves** the caller's `with_psy_engine` selection instead of rebuilding from the constructor default — previously it discarded the choice, so the knob had no effect through the public API (exactly the one-line delta OD-10 report §2.3 recorded) |
| Explicit selection | both lanes selectable end to end: `PsyEngineKind::{Fpe, Q31}` + `EncoderConfig::with_psy_engine`; CLI `--engine fpe\|q31` on `aac-convert` |
| Q31 | remains in the tree, fully functional, byte-identical, and is the **numerical reference**; its recorded pins were not rebaselined |
| Encoder metadata | M4A `©too` = `Ferrite <crate version> (<engine>)`, version from `env!("CARGO_PKG_VERSION")`, engine = the lane actually used; CLI summary carries the same string |
| ADTS limitation | ADTS has no metadata container, so the identity is reported only in the tool's output and is **not** recoverable from the bitstream — documented in the tool's `--help`, the crates' docs and the user manual |

### 4.1 Design decision taken inside the scope (owner-delegated)

PART 0 of the task surfaced that the codebase uses the Q31 default as an
*implicit Q31 selector* across the differential/gate corpus, and that a uniform
default flip therefore moves 18 gate tests (measured: Tier-A 742/18/12). Two
designs were measured before any choice was made:

| Design | Tier-A (22 skips) | `production_baseline` | Residual work |
|---|---|---|---|
| A — uniform flip | 742 / 18 / 12 | **0/2**, Q31 pins move (256 763 → 255 417 B; silence hash `0x7713_057f_645e_a480` → `0xa6d58ed0d8183690`) | 18 tests, most outside the allowlist; pins would need rebaselining |
| B — split default | 752 / 8 / 12 | **2/2**, pins byte-identical | 8 tests, all needing an explicit lane |

The owner answered all three outstanding questions with "I follow your
recommendation"; the adopted recommendation is:

- **Design B — split default.** The *production* surface (`EncoderConfig`,
  `Encoder`) defaults to FPE. The crate-internal `StreamEncoder::new` /
  `with_mode` constructors — the reference arm of the in-binary Q31↔FPE
  differential corpus, not reachable outside the crate — keep the Q31 lane and
  are documented as the reference arm.
- **Test-only lane selectors.** The six harness/gate/migration sites that read
  the default as "Q31" now name their lane explicitly
  (`fpe/tests/is_ms.rs` `R21BHarness`, `aac_enc/m6_migration.rs`), so the
  recorded pins stay byte-identical.
- **No pin rebaselined.** `production_baseline`'s two Q31 pins and the R2.2
  seven pinned comparisons are untouched and green.

This split is recorded here explicitly rather than left implicit: "the default"
means the production API default, and the internal reference constructor is a
different, documented thing.

## 5. Inventory findings (PART 0)

| # | Question | Finding |
|---|---|---|
| 1 | Default-lane selection surface | `rust/src/aac_enc/config.rs`: `pub enum PsyEngineKind { Q31, Fpe }` (`:466`), `#[derive(Default)]` with `#[default]` on the variant; `EncoderConfig::new_with_mode` sets `psy_engine: PsyEngineKind::default()`; `new` delegates. **Minimal flip = move the `#[default]` attribute.** |
| 1b | Surface gap | `Encoder::new` re-validated through `EncoderConfig::new_with_mode(...)` and discarded `config.psy_engine()`, so explicit selection was inoperative through the production API. PART 1.2 required the one-line propagation (the OD-10 §2.3 harness delta). |
| 2 | Explicit selection of both engines | Config/API surface: **already present** (`with_psy_engine` + `psy_engine`), publicly reachable via `ferrite_aac::aac_enc::config` (`#[doc(hidden)]` hides docs only). CLI: **absent** → minimal addition `--engine fpe\|q31`. |
| 3 | Tool output formats and "Ferrite" identification | `aac-convert` emits **both** ADTS and M4A. Single container identification: `©too` = `format!("Ferrite {}", env!("CARGO_PKG_VERSION"))` at `convert/src/meta.rs:604`, written for every M4A file including `--no-tags`. `aac-convert <VERSION>` is printed in usage (`main.rs:82`), `--version` (`:209`) and the batch header (`:404`) — app name only. `ConversionSummary` carries no identification field. **ADTS has no metadata container.** |
| 4 | Version source | `env!("CARGO_PKG_VERSION")` in both crates; `ferrite-aac` 0.4.0 and `aac-convert` 0.4.0. No hardcoded string. |

## 6. Authority and limitations of this record

- OD-12 is an **owner promotion decision**. It authorized the default flip, the
  explicit-selection surface, and the engine-and-version metadata.
- It does **not** close the listening phase (OD-11), and it does not amend,
  weaken or rebaseline any tolerance, pin, gate, or CI skip rule.
- It does not authorize a release, a version bump, or a merge: the branch
  awaits independent verification and the owner's merge.
- The evidence cited is objective metrics plus AI-model independent reviews under
  the owner's conscious acceptance of that standard; no perceptual claim is
  made.
