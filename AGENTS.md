# AGENTS.md — Ferrite repository guidance

Working directory: repo root. Production workspace is `rust/` (run `cd rust` first for all Cargo commands). See root `README.md` (“Build and test”, “Licensing, attribution, NOTICE guidance”) and `rust/README.md` for crate layout. CI is defined in `.github/workflows/ci.yml`.

## Licensing and Third-Party Notices

This section is an engineering and repository-maintenance rule, not a legal opinion. It preserves the existing licensing arrangement; it does not grant clearance. Open questions — how newly authored files relate to the FDK-AAC terms, how the license’s replacement-term requirement applies to each artifact, and what patent authorization any distribution needs — remain open until appropriately reviewed.

### Existing upstream-derived files

- Do not remove, shorten, rewrite, or reformat existing complete FDK-AAC license blocks (the `Software License for The Fraunhofer FDK AAC Codec Library for Android` text in per-file headers).
- Preserve upstream copyright notices and other provenance information verbatim.
- Preserve the existing prominent Ferrite modified-version notice and modification date (`2026-10-26`) wherever it appears.
- Do not perform bulk license-header rewrites without explicit approval. The existing per-file headers may be stricter than the minimum requirement; preserve them. In particular, do not touch the history of the 262-file licensing commit (`e3aeb7f`); do not amend or rewrite it.
- Do not change existing copyright years merely to make them consistent without establishing the correct provenance.
- Do not alter embedded upstream license text merely to change the product designation without explicit approval and qualified review.

### New Ferrite-authored files

- Do not copy the entire upstream FDK-AAC license block into every newly authored file.
- Existing header conventions in this repo (check before adding a header):
  - Upstream-derived `.rs` files use a block notice (`/* Ferrite: this file is part of a Third-Party Modified Version … See rust/NOTICE for the full license text. */`) followed by the complete license block.
  - Recently authored codec files (for example `rust/src/aac_enc/encoder.rs`) use a module-doc notice (`//! Ferrite: part of a Third-Party Modified Version … Package: ferrite-aac (package license FDK-AAC); see rust/NOTICE for the full license text.`). They do not currently carry an `SPDX-License-Identifier` line.
  - Match the surrounding file style (`//!` for module docs, `//` for plain files, `/* … */` for block headers) rather than mixing styles.
- Candidate notice for new Ferrite-authored Rust codec files (adapt comment markers to the file):

```rust
// SPDX-License-Identifier: FDK-AAC
//
// Part of Ferrite, a Third-Party Modified Version of the
// Fraunhofer FDK AAC Codec Library for Android.
// See rust/NOTICE and rust/LICENSE-FDK-AAC for the complete license text,
// modification notice, and date.
```

- `SPDX-License-Identifier: FDK-AAC` in that candidate records the project’s declared packaging identifier (the same `FDK-AAC` value used in the Cargo manifests). It is not independent proof that the file is correctly licensed, and a package-level `license = "FDK-AAC"` declaration must not be treated as a verified per-file licensing basis.
- Do not apply FDK-AAC notices automatically to standalone utilities, application code, research tools, or unrelated files (for example `rust/convert/src/*`, `rust/build.rs`, `tools/*`, test fixtures). Establish the file’s relationship to the codec first: only files that are part of or integrated with the modified codec carry the codec notice. When in doubt, leave the file unmarked and ask rather than inventing licensing permissions.

### Package-level distribution

- Preserve the complete license text in `rust/NOTICE` and `rust/LICENSE-FDK-AAC`. Do not remove or consolidate them. The root `NOTICE` preserves the upstream text; retain it as well.
- `ferrite-aac` (`rust/Cargo.toml`) declares `license = "FDK-AAC"` with `license-file = "LICENSE-FDK-AAC"` so the complete text ships in the Cargo source package; `NOTICE` is also included. Verify with `cargo package --locked -p ferrite-aac --list` from `rust/`.
- `aac-convert` (`rust/convert/Cargo.toml`) declares `license = "FDK-AAC"` and ships `THIRD-PARTY-NOTICES.md`, which documents the codec dependency and the FDK-AAC terms. Its own Cargo package does not currently bundle `LICENSE-FDK-AAC`/`NOTICE`; do not assume its package metadata alone settles its distribution obligations. Report any proposed manifest change for approval instead of changing it unilaterally.
- Keep the root `README.md` distribution guidance consistent with the actual packaging arrangement: binary distributions must include the appropriate notices and license text in documentation/materials and make the complete corresponding source available free of charge, charge no copyright license fees, and grant no patent license. Repository presence alone does not guarantee compliance for any future distribution method.

### Naming and attribution

- When identifying the modified codec, use the required designation: “Third-Party Modified Version of the Fraunhofer FDK AAC Codec Library for Android” (short form “Ferrite” only with that qualification nearby, as in `rust/NOTICE`).
- Do not imply Fraunhofer affiliation, sponsorship, or endorsement.
- Modifications and Rust implementation: copyright © 2025–2026 Jeroen Steenvoorde; modification notice date: 2026-10-26 (per `rust/NOTICE`).

### Validation

- Run `rust/tools/check-licensing.sh` (offline, read-only; never rewrites files) and `git diff --check` before sending changes for review.
- The check verifies package-level files exist, the prominent modified-version notice is intact, and every `rust/src/**/*.rs` file carries a Ferrite/Third-Party-Modified-Version notice (accepting either the full-block or concise form). It deliberately does not enforce the new-file template on `rust/convert/`, `tools/`, build scripts, or tests, and a text match is only a hygiene signal — not proof of legal compliance.

## Project Documentation and Artifact Discovery

### General rules

- Treat tracked repository documents as the default source of truth. A document mentioned in a prompt, prior session, worktree, scratch directory, or model transcript is not authoritative merely because it exists or has a newer-looking revision number.
- Before starting a non-trivial task, identify the applicable project documentation, current Git baseline, accepted decisions, review findings, and explicit scope/authorization boundary.
- Prefer exact paths and references supplied by the task or the relevant project index. Do not compensate for missing context with broad recursive searches across the repository, home directory, unrelated worktrees, or session history.
- If an expected artifact is missing, first inspect the relevant tracked index and its declared locations. Then use targeted Git checks (git status --short, git worktree list --porcelain, and git ls-files --others --exclude-standard) to identify relevant untracked work. Search only the specific worktree or directory indicated by those results.
- Do not silently promote an untracked file, scratch output, or model-generated document to authoritative status. Report its exact path, worktree, Git status, provenance, and relationship to the current baseline. Preserve it until its status is resolved.
- Do not delete, move, overwrite, rename, or rewrite user worktree artifacts as part of discovery. Do not clean worktrees or scratch directories.
- If two documents conflict, do not resolve the conflict by timestamp, filename, model identity, or revision number alone. Report the conflict and request an owner decision where authority is ambiguous.
- Every task handover that creates or revises a material specification, review, decision, acceptance record, or evidence package must update the relevant tracked index/status entry in the same documentation change.
- A critical project artifact must not remain available only in an untracked worktree, scratch directory, or model session. Once reviewed and approved for retention, promote it into the repository's canonical documentation/evidence structure with provenance and status recorded.

### FPE-specific discovery protocol

For any task involving the Ferrite Float Psychoacoustic Engine (FPE):

1. Read docs/fpe/INDEX.md first, then docs/fpe/STATUS.md.
2. Follow the index to the exact milestone specification, owner decisions, acceptance records, independent reviews, and evidence. Read only the material relevant to the assigned task.
3. Verify the current branch and HEAD, working-tree state, and whether the task's declared baseline is an ancestor/current accepted baseline. Do not assume a stale worktree is authoritative.
4. Confirm that every referenced artifact exists and record whether it is tracked, untracked, ignored, or external to the repository.
5. If an indexed artifact is missing or is only in an untracked worktree, stop broad searching. Inspect the declared worktree and its Git status using the targeted checks above. If the location is not declared, report the missing locator and ask the owner rather than searching the entire filesystem or session history.
6. Before implementation, verify the explicit owner authorization for that exact milestone and scope. A specification, review PASS, prior milestone acceptance, or proposed owner-decision record does not itself authorize implementation.
7. Preserve historical pins, assertions, review reports, and accepted records. Never silently rebaseline, weaken a gate, quarantine a test, or change a disposition.

If either FPE index file does not yet exist, do not invent project status. Report that the discovery entry point is missing and propose creating it from verified repository records and explicit owner decisions before continuing.

### Private FPE Workbench

The private companion repository is [whepper/ferrite-fpe-workbench](https://github.com/whepper/ferrite-fpe-workbench). It is the durable archive and working-evidence store for historical FPE drafts, original candidate files, independent reviews, remediation reports, decision-support material, and experimental evidence.

Authority is deliberately split:

- **Public `whepper/ferrite` remains authoritative** for accepted project state: accepted specifications and decisions, implementation, milestone status, release state, and explicit owner authorizations.
- **Private `whepper/ferrite-fpe-workbench` preserves provenance and working history.** Its contents do not silently supersede public Ferrite records, establish acceptance, close validation gates, or grant implementation authorization.
- When the two repositories contain different versions of a document, do not choose by timestamp, filename, revision number, or hash alone. Follow the public FPE index/status and report the discrepancy.

Workbench handling rules:

1. Preserve historical artifacts byte-for-byte. Create a new file/revision for substantive changes; do not rewrite historical records.
2. Maintain `MANIFEST.md` and `SHA256SUMS` for archived artifacts. Record original source path, artifact type, provenance, revision, applicable baseline, lifecycle status, and any corresponding public Ferrite path/hash.
3. Keep drafts, reviews, decisions, raw evidence, and accepted records clearly classified. A review verdict is not owner acceptance; owner acceptance is not implementation authorization.
4. Before synchronizing any Ferrite worktree to a newer public commit, inspect its complete Git status and identify untracked-file collisions with paths tracked by the target commit.
5. Never force a checkout, reset, clean, delete, rename, or overwrite a colliding artifact. First preserve the original outside the worktree (and, for material FPE artifacts, archive it in the private workbench), then verify byte identity and SHA-256 against the archive.
6. Keep temporary backups until the target checkout and post-sync preservation checks have succeeded. Record before/after HEAD, status, target commit, preserved paths, and hash-verification results.
7. Do not copy archived historical versions back over public registered files. If a historical version needs to be represented in public Ferrite, use a deliberate documentation change with provenance and owner disposition.
8. The private repository does not change the authorization boundary: verify explicit owner authorization for the exact milestone and scope in public project records before implementation. In particular, M4.4 remains unauthorized until explicit OD-4 authorization is recorded.

### FPE artifact lifecycle

- Canonical specifications belong under docs/fpe/specs/<milestone>/; owner decisions and acceptance records belong under docs/fpe/decisions/ or docs/fpe/assessment/; independent reviews and reproducible evidence belong under docs/fpe/evidence/<milestone>/. Follow an existing milestone's established structure where one exists and record any deliberate exception in the index.
- Each indexed artifact must have: repository-relative path (or explicit external locator while awaiting promotion), artifact type, revision/identifier, status, provenance/author, applicable baseline, and authority/limitations.
- Use explicit lifecycle labels: DRAFT, REVIEW REQUESTED, REVIEWED, OWNER ACCEPTED, SUPERSEDED, or REJECTED. A review verdict and owner acceptance are separate statuses.
- Keep scratch logs, raw outputs, and exploratory material distinct from normative specifications and owner decisions. Evidence must state the exact command, baseline, environment, inputs/fixtures, result, and any exclusions needed for reproduction.
- When a document is superseded, retain it where practical and mark it SUPERSEDED, linking the successor. Do not erase historical review or decision records.
