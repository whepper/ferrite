# Stage 2 D-5 — `aac-convert` panic-site classification pass (complete population)

**Date:** 2026-12-07
**Lifecycle:** **DOCS-ONLY CLASSIFICATION PASS (OD-30 §1.D follow-on, ranked item 2 granted with OD-31) — NO FIX MADE OR AUTHORIZED**
**Baseline:** `main @ a4542d4` (PR #71 merge); branch `feat/d5-convert-classification`.
**Method:** every `unwrap()`/`expect()`/`panic!` site in `convert/src/*.rs` (12 files) enumerated programmatically, with `#[cfg(test)]` module spans resolved by brace matching so test code is separated exactly (not by sampling). Each production site then read in context and classified.

## 1. Population

| Class | Sites | Meaning |
|---|---|---|
| T — test code | **139** | Inside `#[cfg(test)]` modules; irrelevant to robustness. |
| I — infallible by construction | 15 (all production sites) | The panic cannot fire under any input: the value is bounded by a fixed stack array, an already-executed probe, or a produced-only-internal state. |
| C — caller-invariant (documented coupling) | 2 of the 15 (`batch.rs:1846`, `batch.rs:1849`) | Sound while the caller's invariant holds; the coupling is now documented below. |
| X — input-derived panic on malformed input | **0** | — |

## 2. The 15 production sites, classified

| Site | Expect message | Class | Basis |
|---|---|---|---|
| `m4a.rs:272` | `"slice len 4"` | I | **Survey correction:** the OD-30 register flagged this as the D-4 exemplar; per-site verification shows it slices a fixed `[u8; 8]` stack array — always exactly 4 bytes; bounded by construction, not by input. |
| `m4a.rs:89` | `"validated sample rate is nonzero"` | I | `NonZeroU32::new` on a value validated upstream in the same pipeline. |
| `m4a.rs:450` | `"mdat found above"` | I | The box was probed by the preceding code in the same function. |
| `main.rs:713` | `"conversions always have a destination"` | I | Internal planner-produced state, not user input. |
| `main.rs:737` | `"planned items always have a destination"` | I | Same. |
| `main.rs:753` | `"skipped items always have a destination"` | I | Same. |
| `output.rs:111/121/132/144/159` (×5) | `"temporary output is open until publish"` | I | Publish state-machine invariant; the holder is open until the same state machine closes it. |
| `parallel.rs:121/214` (×2) | `"every worker task sends exactly one result"` | I | Worker-protocol invariant. Note: if a worker panics, the missing slot surfaces as a panic here — **loud, not silent**, which is the intended failure shape. |
| `batch.rs:1846` | `"planned inputs always have a file name"` | C | `map_relative_output` runs on relative paths produced by the input-root directory walk; walk entries always have a final-component file name (`.`/`..` cannot be directory-entry names). The coupling to the walk-produced candidate set is the documented invariant; the function itself would panic on a caller-supplied path ending in `..`. |
| `batch.rs:1849` | `"a .flac file name always has a stem"` | C | Same walk-produced invariant; Rust's `file_stem` returns `Some` for dotfile-style names (e.g. `.flac` → stem `.flac`), so the walk population cannot violate it. |

## 3. Sharpened D-3/D-4 conclusions

- **D-3 (validated-invariant `expect`s):** the full population is now classified. Every site is Class I with local, verifiable bases, or Class C with the caller coupling documented. **No fix is warranted by inspection**; the optional hardening candidate (converting the two Class C sites in `map_relative_output` to typed errors with the walk-invariant documented at the function boundary) is a cosmetic-contract improvement, not a defect repair. Owner decision, low priority.
- **D-4 (parse-path slice `expect`s / malformed input):** the OD-30 exemplar site is re-classified to Class I after verification — **inspection finds no input-derived panic site in the production paths of `aac-convert`**. What remains valuable is not a fix but a **verification request**: a test-gated malformed-container corpus (truncated/oversized/mis-synced MP4, FLAC, and ADTS inputs) asserting typed `ConvertError` outcomes rather than panics. That converts this classification's by-inspection result into a tested contract. It is owner-directed, bounded, and does not touch production code unless a test finds a real panic.

## 4. Recommendation

Close D-3/D-5 as classified with no fix; keep D-4′ (the malformed-container verification corpus) as the single worthwhile follow-on, as a bounded owner-directed request. No data-loss or security-impact defect was found; the OD-30 §3 immediate-report clause was not triggered.

## 5. Limitations

The classification covers `unwrap()`/`expect()`/`panic!` in `convert/src/*.rs` only; it does not audit implicit panics (indexing, slicing, arithmetic) — that is exactly what the D-4′ verification corpus would exercise behaviorally. It is a statement about this revision of these files, by inspection; the verification request is the mechanism that turns it into a tested property.
