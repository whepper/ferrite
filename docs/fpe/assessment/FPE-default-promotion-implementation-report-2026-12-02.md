# FPE default promotion — implementation report (OD-12)

**Artifact type:** implementation + validation report
**Status:** **REVIEWED-NOT-YET** — implementation complete on `feat/fpe-default-promotion`; one open disposition (see §6)
**Author:** engineering agent session, 2 December 2026
**Baseline:** `origin/main` @ `0f5dce34e300412702c284d8335e37fb220d5b30`
**Authority:** [OD-12 decision record](FPE-default-promotion-decision-2026-12-02.md)
**Revision:** Rev 1

---

## 1. Summary

The production default psychoacoustic engine is now **FPE**; both engines stay
explicitly selectable; the conversion tool records `Ferrite <crate version>
(<engine>)` instead of bare `Ferrite`. **No pin, tolerance, CI skip rule, kernel
or monitor file was modified, and no recorded value was rebaselined.**

| Gate | Baseline | After | Verdict |
|---|---|---|---|
| Focused `--lib aac_enc::fpe::` | 381 / 7 / 10 | **381 / 7 / 10** | unchanged (same 7 pre-existing R2.2 pins) |
| Tier-A (exact `ci.yml` 22-skip invocation) | 759 / 0 / 12 | **761 / 0 / 12** | green; +2 = `N_new` |
| `production_baseline` | 2 / 2 | **2 / 2** | green, pins byte-identical |
| `m2_stages` | 8 | **8 / 8** | green |
| `m4_1_threshold_init` | 8 | **8 / 8** | green |
| `m4_2_advance_mirror` | 4 / 5 ignored | **4 / 5 ignored** | green |
| `m4_3_clip_cap` | 16 | **16 / 16** | green |
| `m4_4_threshold_spreading` | 34 | **34 / 34** | green |
| `m4_5_spread_energy` | 10 | **10 / 10** | green |
| `m5_pcm_floor` | 10 | **10 / 10** | green |
| `m6_preecho_state` | 14 | **14 / 14** | green |
| `aac-convert` (13 test binaries) | green | **13 / 13 ok** | green |
| `--test production_api` | 6 | **6 / 6** | green |
| `--doc` | 19 | **19 / 19** | green |
| Decode validation (pinned `aac-dec`) | 3 tests + evidence | **3 / 3 + evidence OK** | green |
| R2.2 baseline monitor | 7 classified, exit 0 | **1 classified, exit 1** | **open disposition — §6.1** |

## 2. Inventory findings

Recorded in full in the [decision record](FPE-default-promotion-decision-2026-12-02.md) §5.
In short:

1. **Selection surface:** `PsyEngineKind` (`config.rs:466`) with
   `#[derive(Default)]`; `EncoderConfig::new_with_mode` seeds `default()`. The
   minimal flip is the `#[default]` attribute.
2. **A real gap:** `Encoder::new` discarded `config.psy_engine()` by rebuilding
   from `new_with_mode(...)`, so explicit selection never reached the encoder
   through the public API. Two lines were required, not one.
3. **Explicit selection:** present at the config surface; **absent from the
   CLI** → `--engine fpe|q31` was the minimal addition.
4. **Tool:** ADTS **and** M4A. One identification site, the M4A `©too` atom at
   `convert/src/meta.rs:604`; `aac-convert <VERSION>` prints the app name only;
   `ConversionSummary` had no identification field; **ADTS has no container**.
5. **Version:** `env!("CARGO_PKG_VERSION")`, both crates at 0.4.0.

## 3. The diff

16 files modified, 2 added (`+386 / −87` in tracked files).

### 3.1 Selection (load-bearing changes, verbatim)

`rust/src/aac_enc/config.rs` — the default flips by moving one attribute, and
the doc now states the promotion and its authority:

```rust
pub enum PsyEngineKind {
    /// Floating-point psychoacoustic engine (FPE) — production default.
    #[default]
    Fpe,
    /// Validated Q31 fixed-point psychoacoustic engine (selectable
    /// numerical reference).
    Q31,
}
```

`rust/src/aac_enc/encoder.rs` — the production path now honours the selection
(this is the OD-10 §2.3 delta, previously harness-only):

```rust
         let cfg =
             EncoderConfig::new_with_mode(sr, ch, config.frame_length(), tp, config.vbr_mode())
-                .map_err(EncodeError::Config)?;
+                .map_err(EncodeError::Config)?
+                .with_psy_engine(config.psy_engine());
```

`rust/src/aac_enc/stream_driver.rs` — the crate-internal reference constructor
keeps the Q31 lane (documented as the reference arm, not a production
selection surface):

```rust
     pub(crate) fn with_mode(sample_rate: u32, channels: usize, vbr_mode: VbrMode) -> Self {
         let cfg = EncoderConfig::new_with_mode(/* … */)
             .expect("supported rate/channels")
+            .with_psy_engine(PsyEngineKind::Q31);
```

Test-only lane selectors so the recorded pins stay byte-identical:
`fpe/tests/is_ms.rs` (`R21BHarness::new` → explicit `Q31`) and
`aac_enc/m6_migration.rs` (public leg → explicit `Q31` to match the Q31 driver
reference).

### 3.2 Identification metadata

`rust/convert/src/meta.rs`:

```rust
 pub fn encoder_identification(engine: PsyEngineKind) -> String {
     format!("Ferrite {} ({})", env!("CARGO_PKG_VERSION"), engine_label(engine))
 }
```

`encoder_identification_atom(engine)` writes it to `©too`; the CLI prints the
same string in the single-file summary (`… encoder Ferrite 0.4.0 (FPE)`) and
names the lane in the batch header (`… recursive, FPE, 10 jobs`). ADTS carries
none of this in the bitstream — the `--help` text and both crates' docs state
that limitation explicitly.

### 3.3 Selection threading

`convert/src/lib.rs` adds
`convert_file_with_format_tags_and_cover_art_vbr_and_engine(…, engine)`; every
existing entry point delegates with `PsyEngineKind::default()`, so the public
API stays source-compatible. `BatchOptions` gains `engine`.
`convert/src/main.rs` adds `--engine fpe|q31` (and `--engine=`), parsed with a
usage error on anything else.

### 3.4 Docs

`README.md`, `rust/convert/README.md`, `rust/docs/user-manual.md`,
`rust/docs/aac-convert-integration-contract.md`, `rust/docs/default-engine.md`
(new), `rust/src/aac_enc/encoder.rs` module doc. The dated specification
`docs/fpe/06-encoder-integration.md` is **not rewritten**: it carries an
amendment banner marking its default-related statements SUPERSEDED by OD-12,
per the repository's preserve-and-mark rule.

## 4. Prediction vs observation

| Surface | Predicted | Observed | Assessment |
|---|---|---|---|
| Focused | `(381 + N_new) / 7 / 10` | **381 / 7 / 10** | the formula assumed the new tests land under the `aac_enc::fpe::` filter; both new library tests live in `config.rs`/`encoder.rs`, so they count in Tier-A instead. Explained, not a surprise. |
| Tier-A | `(759 + N_new) / 0 / 12` | **761 / 0 / 12** | matches with `N_new = 2` |
| `production_baseline` | characterized as **default-path**, so expected to move | **2 / 2, byte-identical** | the split design kept it on the Q31 reference lane, so the predicted movement did not occur |
| R2.2 seven pins | "lane-explicit, should not move" | **did not move** | but for a different reason than predicted — see §5 |
| differential audits | explicit both-lane, should not move | did not move | ✓ |
| `aac-convert` identification string | move | moved | expected (PART 1.3) |
| `aac-convert` CLI byte pins | not predicted | moved | see §6.2 |

`N_new = 3`: two library tests (`explicit_q31_selection_still_resolves_in_every_constructor`,
`default_engine_is_fpe_and_both_lanes_are_explicitly_selectable`) and one
`aac-convert` test (`encoder_identification_names_the_lane_actually_used`).

The selection test is **behavioural**: it encodes one fixture through the
production `Encoder` three ways and asserts
`default == explicit FPE` and `default != explicit Q31`. That is what proves the
removal of the `Encoder::new` gap; asserting the config field would have passed
even with the bug present.

## 5. Correction to the PART 2 prediction

The prediction treated the R2.2 pinned comparisons as "lane-explicit". They are
not: `q31_encoder()` in `fpe/tests/r22_capture.rs:916` is
`StreamEncoder::with_mode(...)`, i.e. the **default** lane. The same pattern
runs through the gate corpus, which is why the uniform flip moved 18 tests
rather than the handful predicted. This is recorded as a correction, not as a
reinterpretation of any pinned value.

## 6. Movement findings

### 6.1 R2.2 baseline monitor — exit 1, line-number drift only (OPEN)

The monitor hard-codes the **panic location** of each classification, e.g.
`src/aac_enc/fpe/tests/is_ms.rs:3463:9`. Naming the lane explicitly in
`R21BHarness::new` added **4 net lines** above those tests, so all six
`r21b_p0b_*` locations shifted uniformly by +4:

| Test | Recorded | Observed |
|---|---|---|
| `r21b_p0b_aggregates_are_pinned` | `:3463:9` | `:3467:9` |
| `r21b_p0b_per_finding_evidence_is_complete_and_traceable` | `:3500:9` | `:3504:9` |
| `r21b_p0b_unsupported_frame_is_explicit` | `:3688:9` | `:3692:9` |
| `r21b_p0b_byte_baseline_is_pinned` | `:3966:13` | `:3970:13` |
| `r21b_p0b_canonical_evidence_is_emitted` | `:4037:9` | `:4041:9` |
| `r21b_p0b_stable_identifiers_are_unique_and_deterministic` | `:4079:9` | `:4083:9` |

**Every assertion value is unchanged and matches the recorded classification**:
`agreeing frames 152 / 365`, `evidence population 3138 / 30`,
`sine-stereo: FPE ADTS byte length 3162 / 3147`,
`exactly one unsupported finding (F-01) 1330 / 1`. `probe_envelope` still
classifies (its file was not edited).

The monitor script is **not** in the authorized scope, so it was not edited.
Recommended disposition: re-record the six line numbers in a separate,
explicitly authorized change (the PR #23/#28 precedent re-records monitor
signatures); no assertion, tolerance, or expected value changes. This is the
only red gate on the branch.

### 6.2 `aac-convert` container-size pins — updated, recorded

The mandated identification change lengthens the `©too` atom by 3 bytes in the
fast-start layout, so two CLI output pins moved:

| Pin | Before | After |
|---|---|---|
| `convert/tests/batch.rs:1065` `ok a.flac -> a.m4a (14 frames, N bytes)` | 1889 | **1892** |
| `convert/tests/batch.rs:1550` same figure in the verbose line | 1889 | **1892** |
| batch header (3 tests) | `… recursive, {jobs}` | `… recursive, FPE, {jobs}` |

These are metadata-size pins derived from the identification string the task
required, not codec-numerical pins; the accompanying comments were updated to
explain the +3. The identification-string pin itself
(`convert/tests/metadata.rs`) moved from `Ferrite 0.4.0` to
`Ferrite 0.4.0 (FPE)` and gained a per-lane assertion.

### 6.3 Not moved

`production_baseline` (2/2, byte-identical: 256 763 B / `0xd6fc9d2c59cf5c36`;
`m2-silence-stereo-48k` `0x7713_057f_645e_a480`), the seven R2.2 pinned
comparisons, all milestone suites, the CI skip list (22 rules), the OD-2
quarantine, and the 10 `#[ignore]`s.

## 7. Limitations carried

- The promotion is **not listening-confirmed**. OD-11 stands as pre-registered,
  the key stays sealed
  (`de538e0825b538cd97f3d7336842f6b9c04136930ca0044819cac99401392ae9`), and no
  trials have been run.
- ADTS output carries no engine identity in the bitstream (documented
  limitation, not a defect fixed here).
- The monitor disposition in §6.1 is unresolved.
- Validation is local: macOS/aarch64, Rust 1.99.1, `--locked`. The x86-64-only
  platform-gated AVX2 tests were not exercised, and no CI run had completed at
  the time of writing.
