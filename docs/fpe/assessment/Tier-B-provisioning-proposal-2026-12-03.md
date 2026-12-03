# Proposal — solving C↔FPE Tier-B (2026-12-03)

**Status:** PROPOSAL — OWNER DECISION REQUESTED. No implementation is authorized by this document.

**Context:** G1/G2 (C↔FPE Tier-B) is the one remaining blocked gate (see the [M7/M8/M9 acceptance](M7-M9-owner-acceptance-2026-12-03.md) and `docs/fpe/07` §7). The environment currently has no reference checkout (`FDK_REF_DIR` unset), no `cpp/` tree, and no `AAC_DEC_BIN`. This proposal lists concrete options to unblock it.

## 1. What Tier-B actually requires

| Requirement | Source | Current state |
|---|---|---|
| Pinned FDK-AAC reference checkout at `f14ad40a574a4132df947d15e9fb14bee91cc8a5` | `docs/reference/fdk-aac-reference-revision.txt` | absent |
| `enc_oracle` built from `tools/enc-oracle` | `tools/enc-oracle/README.md` | not built (needs the reference) |
| Per-frame oracle dumps (`.s*.txt`) for the §6 corpus | `07` §4 | not generated |
| `run-reference-validation.sh --validate --ref-dir PATH` | `rust/tools/` | cannot run without `--ref-dir` |
| Independent AAC decoder for G5 | CI `aac-dec` (`da00af1...`) | available in CI only |
| Rust-side FPE arm reading the oracle dumps | `07` §7 option 1 | harness extension needed |

## 2. Option A (recommended) — pinned external checkout + Rust-side comparison

**Provision once, keep outside the public repo.**

1. **Obtain the reference** at the exact pinned commit (clone upstream FDK-AAC, `git checkout f14ad40a...`; record `git rev-parse HEAD` and the tree hash). Suggested location: `~/Documents/VSCode/fdk-aac-reference` (outside the Ferrite worktrees) or a container volume; set `FDK_REF_DIR` for the session only.
2. **Verify identity/completeness:** `rust/tools/check-reference.sh --ref-dir "$FDK_REF_DIR"` (source-only; no build required). Stop on any mismatch.
3. **Build the oracle:** follow `tools/enc-oracle/README.md` with CMake; record compiler/CMake versions. The oracle is test tooling, not shipped.
4. **Generate the dumps** for the §6 corpus (`07` §4) into an evidence directory (private workbench, not the public repo): `<stem>.s1.txt` … per frame/channel.
5. **Extend the Tier-B harness (Rust-side, no C changes):** add an FPE arm that reads the committed/generated `.s*.txt` dumps and compares the FPE stage outputs against the oracle with `tol_C_FPE = q31_tol + Q_b + T_b + 1.5` (`07` §5). This is the spec's option 1 and avoids touching upstream C.
6. **Run once, triage, pin:** record every out-of-envelope/new-flip finding (residue vs structural), pin classified exceptions with owner approval, and archive the raw logs + manifest in the private workbench.
7. **Record:** a Tier-B report under `docs/fpe/evidence/` with the exact commands, baseline, reference commit/hash, corpus identity, results, and limitations.

**Pros:** no vendoring, license-clean, reproducible from a pinned commit, no upstream C edits.
**Cons:** requires a one-time external checkout/build; the harness extension is new code (test-only).

## 3. Option B — containerized reference (reproducibility / CI)

Build a Docker image from the pinned commit (CMake + `enc_oracle`), tag by digest, and run the Tier-B harness inside it (or mount the image's dumps). This removes host drift and makes the run repeatable in CI. It is Option A plus a container definition; recommended once Option A works and the result needs to be re-run periodically.

## 4. Option C — archived reference snapshot (private workbench)

If network access is restricted, archive the pinned source tree (tarball + SHA-256) and the oracle binary in the **private** workbench, never the public repo. The harness mounts/extracts it. This is the fallback if a live clone is not possible; document that the archive is a copy and re-verify hashes.

## 5. Licensing / provenance guardrails

- Keep the C reference **outside** the public Ferrite repo; do not vendor `cpp/` or upstream sources.
- Record the pinned commit, tree hash, oracle build provenance, and every generated dump's SHA-256 in the workbench manifest.
- Do not add upstream code or notices to the public tree; the existing FDK-AAC notices remain unchanged.
- Treat the dumps as evidence, not source; they live in the private workbench or a test-only evidence directory with provenance.

## 6. Harness changes required (test-only)

- New/extended `fpe/tests/` Tier-B test that reads oracle dumps (behind an opt-in env path, skipped loudly when absent — `SKIP ≠ PASS`, exit 2 per `07` §7.1).
- `run-reference-validation.sh`: add an `--fpe` arm or a wrapper that feeds the FPE outputs to the same oracle comparison.
- A preflight that fails loudly on missing reference/dumps/decoder; never silently skip.

## 7. Effort and sequencing

| Step | Estimate |
|---|---|
| Checkout + `check-reference.sh` | 1–2 h |
| Oracle build + corpus dump generation | 2–4 h |
| Harness extension (Rust-side reader) | 1–2 days |
| First full run + triage/pinning | 1–2 days |
| Report + evidence archive | 0.5 day |

Sequence: A (provision + first run) → triage → B (container/CI) only if periodic re-runs are wanted.

## 8. Risks / stop conditions

- Reference identity mismatch or missing files → stop (`check-reference.sh`).
- Oracle build/toolchain drift → record versions; prefer the container (B).
- Dump corpus identity drift → hash fixtures/dumps; `SKIP ≠ PASS`.
- New out-of-envelope findings → triage; pin only with owner approval; do not widen tolerances silently.
- No Tier-B pass is claimed until the full §6 corpus runs and the report is accepted.

## 9. Decision requested

1. Approve **Option A** (pinned external checkout + Rust-side harness) as the path.
2. Confirm the reference location and whether network access is available for the pinned clone (or whether Option C is needed).
3. Authorize the test-only harness extension under a bounded OD.
4. Decide whether a periodic container/CI re-run (Option B) is wanted after the first pass.

**This proposal does not authorize implementation, does not close G1/G2, and makes no equivalence claim.**