# Stage 2 — OD-32 Bounded Authorization Request: D-4′ malformed-container verification corpus (`aac-convert`)

**Date:** 2026-12-07
**Lifecycle:** **DRAFT — OWNER DECISION REQUESTED; NOT AUTHORIZED** — **SUPERSEDED (7 December 2026): OD-32 GRANTED — see §6**
**Public documentation baseline:** `main @ ef92bca` (PR #72 merge; the D-5 classification pass is registered)
**Production/default engine:** FPE (OD-12; unchanged — **no production change requested**)
**Precedent:** the bounded OD-4…OD-31 line (conversation-granted, recorded per the OD-4 precedent); structurally closest: the [OD-30 request](Stage2-OD30-post-deferral-work-package-request-2026-12-07.md) (measurement-only allowlist, loud discipline) and its D sub-item (docs-only survey). This request is the single follow-on the [D-5 classification register](../evidence/Stage2-D5-convert-panic-classification-2026-12-07.md) recommends (§3, D-4′).
**Bounding document:** the [D-5 register](../evidence/Stage2-D5-convert-panic-classification-2026-12-07.md) — D-3/D-5 close with no fix; **inspection found zero input-derived panic sites**, and this request converts that by-inspection result into a **tested contract**.

---

## 1. Decision requested

**OD-32: a bounded, test-only authorization to build and run the D-4′ malformed-container verification corpus** for the `aac-convert` input paths, consisting of:

1. **Deterministic corpus generation** (test-gated): malformed variants derived from valid containers produced by the project's own pipeline or committed fixtures —
   - **FLAC**: mutations of the committed `convert/tests/fixtures/*.flac` (and of a fixture produced by `generate.py` semantics where needed): truncations at structural boundaries (magic `fLaC`, metadata block headers, frame headers, mid-frame), corrupted magic, oversized/zero block lengths, oversized/zero frame block sizes, and mis-synced frame data;
   - **ADTS**: mutations of a valid ADTS stream produced by the Ferrite encoder: bad syncwords, truncated headers, truncated/oversized `aac_frame_length` fields, truncation mid-frame, and garbage payloads;
   - **MP4/M4A**: mutations of a valid M4A produced by the convert pipeline itself (in-test): corrupted `ftyp`/`moov` box sizes, oversized/zero box lengths (the `size32 == 0/1` large-size paths), box sizes exceeding the file, `mdat` beyond the declared length, and truncations at each top-level box boundary — exercising the `parse_top_boxes` paths the D-5 register classified.
   Every variant is deterministic (fixed offsets/mutations, no randomness), named, and reproducible from the test alone.
2. **The contract under test**: every corpus item, when run through the same public convert entry points the CLI uses, must produce a **typed `ConvertError`** — never a panic, never a silent success, never a hang. The harness runs each item under `catch_unwind` so a panic is detected, recorded as a **finding** (test failure), and never silently swallowed.
3. **Findings discipline**: any discovered panic is a finding — reported with a minimal deterministic reproducer, triaged in the report, and **fixed only via a separate owner-directed request** (this authorization makes no production change). An infinite-loop/hang risk is guarded by the single-item scope of each conversion (bounded by input length).
4. **Evidence**: a report under `docs/fpe/evidence/` with the corpus definition (per-item mutation table), the per-item outcome (typed-error variant), commands, baseline, and limitations; registered in INDEX/STATUS per the required update discipline.

## 2. Scope — the exact allowlist

**Test-only files (new or extended):**

- a test-gated corpus module under `rust/convert/` (e.g. `convert/tests/malformed_corpus.rs` or an equivalent in-tree location matching the repo's conventions), containing the deterministic generators, the per-item typed-error assertions, and the `catch_unwind` harness;
- `docs/fpe/evidence/` (the D-4′ report) and the matching INDEX/STATUS entries.

**Explicitly out of scope (unchanged):** production code of any kind (including `convert/src/**` and `rust/src/**`), the committed fixtures themselves (mutated copies are built in-test temp space), CLI behavior, pins, tolerances, CI workflows, monitors, license headers, OD-11, and **any fix for any finding the corpus surfaces** (separate request per finding class).

## 3. Stop conditions

- Any panic discovered → the item is recorded as a finding, the run continues over the remaining items (the full census is more valuable than an early stop), and the findings are reported; no fix under this authorization.
- A corpus item produces a **silent success** (an output file produced from a semantically invalid input without a typed error) → recorded as a finding with the output's disposition; never deleted silently, never presented as a pass.
- Any existing test, pin, or signature movement → recorded verbatim and presented to the owner before proceeding.
- Corpus determinism failure (two runs produce different variants or outcomes) → stop and investigate the harness before recording any finding.

## 4. Evidence and reporting

One report under `docs/fpe/evidence/` with: the corpus table (item id, container type, mutation, offsets), per-item outcomes (expected typed-error variant vs actual), findings (if any) with reproducers, commands, baseline (`main` SHA), and limitations. **A corpus with zero findings is a real result** — it converts the D-5 by-inspection classification into a tested contract on this corpus, stated per-corpus, never as a universal robustness proof. No perceptual claim, no interoperability claim, no production change.

## 5. Sequencing

This request completes the OD-30 D robustness thread as scoped by the D-5 register: D-3/D-5 closed with no fix; D-4′ closes with a tested contract. The remaining ranked open items (per-stage performance profiling; any future quality work) are untouched by this request.

## 6. Owner decision — OD-32 GRANTED (7 December 2026)

**OD-32 was granted 7 December 2026 by explicit owner statement in the
project conversation** (owner: Jeroen Steenvoorde; "merged. please
continue.", in response to the registered request — the same authority
mechanism as OD-4…OD-31, recorded per the OD-4 precedent). Granted as
requested: the test-only malformed-container verification corpus (§1.1–
1.4), bounded by the §2 allowlist (test-only files + evidence docs; no
production change), the §3 stop conditions (panics and silent successes
are recorded findings, fixed only via a separate request; the census
continues past findings), and the §4 reporting discipline. OD-32 is a
test-only authorization: not acceptance, no production change, no
perceptual/interoperability claim. The request's §1–§5 text is retained
verbatim above as the granted scope.
