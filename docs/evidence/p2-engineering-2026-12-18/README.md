# Evidence: P2 engineering studies — platform determinism and evidence weight (2026-12-18)

Archived reports for the P2 engineering-health items of the critical review
(`docs/ferrite-critical-review-2026-12-17.md`). These are **report-only**
investigations: no FPE production code, pins, tolerances, governance records
or tracked evidence files were changed by them. They are not owner
acceptance and close no gate.

## Provenance

- **Run date:** 2026-12-18.
- **Baseline:** `main @ 5e94245c01c996e5747ddf76906773eb4d148c15`, branch
  `p2-investigate` (the accompanying release-hygiene/docs commit does not
  touch encoder code or pins).
- **Environment:** macOS arm64 (Rust 1.99.1) and Linux x86-64 in Docker
  (`rust:1.99.1`, Debian 13 glibc 2.41 under OrbStack/Rosetta; native x86
  hardware not used).
- **Archive note:** both files are byte-identical copies of the working
  reports. They are preserved verbatim and therefore still contain the
  original scratch working paths and raw log locations; those logs live
  outside the repository under the P2 work scratch tree.

## Headline findings

- **Platform determinism:** the review's "11 of 15 stream hashes differ
  between macOS arm64 and Linux" is not a same-commit platform comparison.
  At `5e94245` and at `e67641b` macOS arm64 and Linux x86-64 produce
  byte-identical `q_len`/`q_hash`/`f_len`/`f_hash` on all 15 `r21b_p0b`
  materials and the same canonical digest `0x4a75_9b85_b5ff_74a6`; the
  eleven moved hashes in OD-37 are the P2.4 code change compared against
  pre-P2.4 OD-35 literals left as Linux placeholders. Real last-bit libm
  differences exist on random inputs (`log2`/`ln`/`exp2`) and a scratch
  prototype replacing platform libm calls with the pure-Rust `libm` crate
  produced identical r21b hashes and zero pin movement on the checked
  suites; landing deterministic math would need owner/FPE approval and a
  full evidence rerun. Exact-hash assertions remain macOS-gated.
- **Evidence weight:** `docs/evidence` holds 1,033 files / 242.98 MB
  (231.72 MiB), 89.8% of tracked working-tree bytes and 98.1% raw
  measurement dumps; but compressed evidence blobs are only ~10.02 MiB and
  the full shared pack is ~28.62 MiB. Deleting files from HEAD does not
  shrink existing clones, and history rewrite is not authorized; the
  recommendation is to keep history/evidence and adopt a future-growth
  policy (summaries + manifests in git, bulk dumps archived externally).
