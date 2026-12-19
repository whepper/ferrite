# Evidence archive and evidence-growth policy

Maintained guidance for new evidence packages under `docs/evidence/`
(owner-adopted 2026-12-19). This policy applies to **new** evidence
additions only: existing evidence files and their Git history are
preserved as recorded, and **no history rewrite is authorized**.

## What to commit

- An evidence `README.md` with provenance (baseline commit, dates,
  worker/tool/host details, reviewer), status and authority limits,
  methods and scope limits, headline results, and any independent review
  findings with their disposition.
- A manifest of included files with byte sizes and SHA-256 hashes, plus a
  manifest covering external material that remains outside git.
- Normalized summaries and result tables (CSV/JSON/Markdown), small
  essential scripts/patches/probes needed to interpret or reproduce the
  results, and independent review reports (preserved verbatim).
- Only the small essential artifacts: keep the package proportionate to
  its results and avoid duplicating raw data already in the history.

## What stays external

- Bulk raw dumps, per-run or per-batch logs, large intermediate JSON/CSV,
  build trees, scratch source copies, regenerable binaries, and audio.
- Keep these in the private workbench (`whepper/ferrite-fpe-workbench`) or
  another approved external archive, with recorded SHA-256 hashes, byte
  sizes, source paths, and provenance in the evidence README or an
  external manifest.
- Do not commit held-out or copyrighted corpus audio; register private
  corpora in the existing held-out records instead (for example
  [`docs/sqam-heldout.md`](../sqam-heldout.md)).

## Status and authority

- Archiving evidence does **not** make it owner acceptance, close a gate,
  change a default or standard, or authorize implementation. State the
  status explicitly (for example report-only objective evidence, owner
  accepted, superseded) and follow the FPE index/status rules for FPE
  artifacts.
- Preserve historical reports and evidence verbatim; record new
  qualifications, corrections, or dispositions in a new archive README or
  addendum rather than rewriting the original text.
- Do not rewrite, squash, or force-push existing history to shrink or
  reorganize `docs/evidence/`. Add new manifests or follow-up records
  instead.

## Current examples

- [Float quantizer/SCF study (2026-12-19)](float-quantizer-2026-12-19/README.md) —
  reports, patches, selected result summaries, and a snapshot SHA-256
  manifest of external scratch files are committed; raw logs, scripts,
  and source copies remain external.
- [M4.4 WP1 full-domain re-validation with deterministic libm (2026-12-19)](m44-wp1-revalidation-2026-12-19/README.md) —
  report-only evidence package (README, manifest with included/external
  SHA-256, harness source, normalized summaries) accepted by owner addendum
  in the 2026-12-19 digest decision; the
  [owner acceptance addendum](../fpe/assessment/M4.4-WP1-revalidation-libm-owner-addendum-2026-12-19.md)
  records the acceptance and its limitations without modifying the package.
  The package's proposed addendum draft remains preserved verbatim (DRAFT).

For the documentation map and historical archive overview, see
[`docs/README.md`](../README.md).
