# Stage 2 OD-32 — malformed-container verification corpus: report (zero findings; tested contract)

**Date:** 2026-12-07
**Lifecycle:** **IMPLEMENTED UNDER OD-32 (GRANTED 7 DECEMBER 2026) — TEST-ONLY; NOT ACCEPTANCE; NO PRODUCTION CHANGE**
**Authorization:** [OD-32 request §6 grant](../assessment/Stage2-OD32-malformed-container-corpus-request-2026-12-07.md) (owner: "merged. please continue.").
**Baseline:** `main @ dcdc74d` (PR #73 merge); branch `feat/od32-corpus` (first commit records the grant). Only test file added: `rust/convert/tests/malformed_corpus.rs`.

## 1. Corpus

24 deterministic items (no randomness; every offset located structurally in the test itself), through the same public entry point the CLI uses (`convert_file`), each under `catch_unwind`:

- **FLAC family (11 items)** — the deep input-parser surface: mutations of the committed `loud-clip-48k-16.flac` (magic corruption; truncations inside the magic, mid metadata header, inside STREAMINFO, mid audio stream; STREAMINFO block length oversized; first-frame and mid-stream frame sync corruption; PADDING block length oversized; mid-frame truncation + garbage tail; zero bytes).
- **ADTS family (6 items)** — input-rejection surface on encoder-produced streams: valid ADTS offered as input; syncword corrupted; truncated header; `aac_frame_length` zeroed and oversized; mid-frame truncation.
- **MP4/M4A family (7 items)** — input-rejection surface on pipeline-produced containers: valid M4A offered as input; `ftyp` size zero/oversized; `size32 == 1` large-size branch with no largesize; truncations exactly after the first and second top-level boxes (boundaries located by walking the boxes in-test); mid-box truncation + garbage tail.

## 2. Result — the census

**24/24 items produced a typed `ConvertError`; zero panics, zero silent successes, zero hangs.**

| Outcome class | Items |
|---|---|
| `ConvertError::InputNotFlac` (structural damage / non-FLAC input rejected) | 19 |
| `ConvertError::DecodeFailed` (mid-stream audio damage surfaced, not concealed) | 5 |
| Panic / silent success | **0** |

The damaged-audio items are the substantive ones: first-frame and mid-stream frame-sync corruption, mid-stream truncation, and garbage tails all surface as `DecodeFailed` — the pipeline **surfaces stream damage instead of silently concealing it**. Structural damage (bad magic, oversized metadata lengths, zero-size/oversized MP4 boxes) is rejected up front as `InputNotFlac`; every ADTS/M4A item is rejected as non-FLAC regardless of its internal structure.

## 3. Corpus-design correction (recorded honestly)

The first run flagged one "silent success" on the frame-sync item — **which was a corpus-design error, not a product finding**: the mutation targeted byte offset 100, which lies inside the fixture's 8192-byte **PADDING** metadata block (bytes 96–104 are zero; padding is semantically meaningless), so the successful conversion was **correct behavior**. The item was re-targeted at genuinely meaningful structures (the first audio frame's sync code, located by walking the metadata blocks in-test; a mid-stream frame sync; the PADDING block's length field), and the census re-run: all three corrected items produce typed errors (`DecodeFailed`, `DecodeFailed`, `InputNotFlac`).

## 4. Validation

- `cargo test --locked -p aac-convert --test malformed_corpus` — **1 passed** (the census test; 24 items, 0 findings; per-item rows printed for the report).
- `cargo test --locked -p aac-convert` — **321 passed, 0 failed** across all convert targets (no regression).
- Full ferrite-aac lib suite state unchanged (the 12 environment-gated failures documented at OD-31; nothing in this package touches them).
- `bash rust/tools/check-licensing.sh` — exit 0; `git diff --check` — clean.

## 5. Reading and limitations

This converts the D-5 by-inspection classification ("zero input-derived panic sites") into a **tested contract on this corpus**: every malformed item produced a typed error, and mid-stream damage is surfaced rather than concealed. It is a statement about this corpus and these input paths — **not a universal robustness proof**: the corpus is deterministic by design, not a fuzzer, and the M4A muxer's internal `parse_top_boxes` runs on pipeline-produced output rather than user input, so it is outside this input contract's reach (exercised only via the input-rejection items). No production change was made or is needed by this evidence; the OD-30 D robustness thread closes here with D-3/D-5 classified (no fix), D-4′ tested (zero findings).
