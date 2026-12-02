# OD-13 — R2.2 baseline monitor pin re-record (owner decision record)

**Artifact type:** owner decision record + implementation record
**Status:** **OWNER DECIDED** (OD-13 granted 2 December 2026) — executed on `feat/fpe-default-promotion` in `6634e58`; **not merged, not released**
**Owner:** Jeroen Steenvoorde
**Decision date:** 2 December 2026
**Revision:** Rev 1
**Applicable baseline:** `feat/fpe-default-promotion` @ `5f9f63aa39f2c7615345182ffe4604d5e4a1f1a0` (itself `origin/main` @ `0f5dce34e300412702c284d8335e37fb220d5b30`)
**Precedent:** recorded per the OD-4 precedent (explicit owner statement in the project conversation, written into a bounded repository record)

---

## 1. The decision

The owner **granted OD-13 on 2 December 2026 by explicit statement in the
project conversation**. It authorizes one bounded change and ratifies two items
already in the tree:

1. **Authorizes** the re-record of the six pinned panic **locations** in
   `.github/scripts/ci-baseline-monitor.sh` that the OD-12 lane-naming edits
   moved by +4 source lines.
2. **Ratifies** the **OD-12 split default design** recorded in
   [`FPE-default-promotion-implementation-report-2026-12-02.md`](FPE-default-promotion-implementation-report-2026-12-02.md)
   (production `EncoderConfig`/`Encoder` default to FPE; the crate-internal
   `StreamEncoder::new`/`with_mode` keep the Q31 reference lane).
3. **Ratifies** the **six test-only lane-naming edits** in
   `rust/src/aac_enc/fpe/tests/is_ms.rs` that caused that movement.

The decision is the disposition of the single item left open by OD-12
(implementation report §5.1). It is not a listening-test result, closes no
gate, and authorizes no release.

## 2. Exact scope

One file: `.github/scripts/ci-baseline-monitor.sh`. Six recorded panic
locations in the `known_failure_signature` table, nothing else:

| Test | Recorded | Re-recorded | Observed/pinned values (unchanged) |
|---|---|---|---|
| `r21b_p0b_aggregates_are_pinned` | `is_ms.rs:3463:9` | `is_ms.rs:3467:9` | `agreeing frames` 152 / 365 |
| `r21b_p0b_per_finding_evidence_is_complete_and_traceable` | `is_ms.rs:3500:9` | `is_ms.rs:3504:9` | `evidence population` 3138 / 30 |
| `r21b_p0b_unsupported_frame_is_explicit` | `is_ms.rs:3688:9` | `is_ms.rs:3692:9` | `exactly one unsupported finding (F-01)` 1330 / 1 |
| `r21b_p0b_byte_baseline_is_pinned` | `is_ms.rs:3966:13` | `is_ms.rs:3970:13` | `sine-stereo: FPE ADTS byte length` 3162 / 3147 (`f_len`=3162, `f_hash`=0x0b7a13e695cf6832) |
| `r21b_p0b_canonical_evidence_is_emitted` | `is_ms.rs:4037:9` | `is_ms.rs:4041:9` | `evidence population` 3138 / 30 |
| `r21b_p0b_stable_identifiers_are_unique_and_deterministic` | `is_ms.rs:4079:9` | `is_ms.rs:4083:9` | `evidence population` 3138 / 30 |

`probe_envelope.rs:982:5` (`Class grouped-B count` 47 / 3) is unaffected. The old
locations are retained verbatim in the script's history block for the six
entries (PR #23 precedent; the pre-change values also remain in the file's Git
history). No assertion, pinned (right) value, tolerance, skip rule, test, gate,
workflow, or quarantine was touched: the 22-rule `ci.yml` skip block is
byte-for-byte unchanged.

## 3. Validation

Reference platform aarch64-apple-darwin, Rust/Cargo 1.99.1, from `rust/`.

| Check | Command | Result |
|---|---|---|
| Monitor, before | `bash ../.github/scripts/ci-baseline-monitor.sh` | 6 `UNEXPECTED EXECUTION ERROR` + 1 expected, **exit 1** (actual panics at exactly the +4 locations) |
| Monitor, after | `bash ../.github/scripts/ci-baseline-monitor.sh` | **7/7 classified**, 0 unexpectedly passing, **exit 0** |
| Monitor, release | `bash ../.github/scripts/ci-baseline-monitor.sh --release -p ferrite-aac` (AVX2 workflow invocation) | green in CI |
| Focused | `cargo test --locked --lib aac_enc::fpe::` | **381 / 7 / 10** — unchanged, same 7 pre-existing pins |
| Tier-A | the unchanged 22-skip `ci.yml` "Run self-contained encoder tests" block | **761 / 0 / 12**, 22 filtered out |
| Hygiene | `git diff --check`, `rust/tools/check-licensing.sh`, `shellcheck` | clean |

CI on PR #37 (head `6634e58`): every check green, including both baseline-monitor
steps — `Build and self-contained tests (Rust 1.99.1)` and `Native AVX2
correctness (x86-64, Rust 1.99.1)`. The only red check is `Clippy
(informational, non-gating)`, the known pre-existing exception. Before this
change, the monitor step was the sole failing step of both jobs.

## 4. Authority boundary

- OD-13 authorizes a **location re-record only**. It does not rebaseline any
  observed (left) or pinned (right) value, tolerance, gate, CI skip rule,
  quarantine, or classification.
- It does **not** authorize a merge, a release, a version bump, or any change to
  M4.6/M7+. The owner merges.
- The OD-12 implementation report is a historical record and is **not** edited:
  its §5.1 continues to describe the state at its own baseline. This record
  supplies the closure.

## 5. Companion change (not part of OD-13's pin scope)

`80f27fb` re-aligns the oracle of
`.github/scripts/tests/ci-baseline-monitor-classifier-test.sh`, which duplicates
the monitor's signature table as its own fixtures. That oracle was last aligned
before M4.4 and still carried the pre-M4.4 observed values (357/129/3140/36), so
6 of its 35 checks failed **independently of and before** this re-record (no
workflow runs that script, so the drift was not visible in CI). The change is
test-only, alters no monitor pin, and leaves every negative fixture deviating
from the table in exactly one dimension. Result: 35 checks, 0 failures.

## 6. Provenance

| Item | Value |
|---|---|
| Monitor re-record commit | `6634e58e4d30278868e2475b080d552576c8a9b6` |
| Classifier-oracle commit | `80f27fbde5b0bad6fc4bb1349163ccd3553d7f3d` |
| Branch / PR | `feat/fpe-default-promotion` / [PR #37](https://github.com/whepper/ferrite/pull/37) (draft, unmerged) |
| Parent baseline | `5f9f63aa39f2c7615345182ffe4604d5e4a1f1a0` |
| Files changed by OD-13 | `.github/scripts/ci-baseline-monitor.sh` (only) |
