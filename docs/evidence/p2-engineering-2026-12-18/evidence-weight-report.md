# Evidence weight audit (P2 item B)

Date: 2026-12-18
Worktree: `/private/var/folders/6h/83xm7ljx4sz5njxdhkjsq53h0000gn/T/opencode/p2p3/p2-investigate`, branch `p2-investigate`, HEAD `5e94245` (only hygiene/docs commit `8e60484` on branch; **no evidence file was deleted, moved, or modified**).

Report-only. Scratch scripts/output are under `/private/var/folders/6h/83xm7ljx4sz5njxdhkjsq53h0000gn/T/opencode/p2p3/scratch-b/`.

---

## 1. Headline numbers

| Measure | Value |
|---|---|
| `docs/evidence` tracked files | **1,033** (all tracked; no untracked evidence) |
| `docs/evidence` uncompressed size | **242,975,744 B = 242.98 MB = 231.72 MiB** |
| All tracked HEAD files | 2,112 files, 270,584,553 B = 270.58 MB = 258.05 MiB |
| Evidence share of tracked working-tree bytes | **89.8%** |
| Evidence compressed size in git pack (`%(objectsize:disk)`) | **10,505,589 B ≈ 10.02 MiB** |
| Unique HEAD blob compressed size | 20,721,151 B ≈ 19.76 MiB (evidence = **50.7%**) |
| Shared `.git` pack size (`git count-objects -vH`) | 28.62 MiB (`size-pack`; full shared history, worktree `.git` is a 4 KB gitfile) |

The review's “1,017 files and 241.5 MB, 89.6% of tracked bytes” was slightly stale relative to this HEAD: the directory has grown to 1,033 files / 242.98 MB / 89.8%. The big picture is unchanged: ~90% of working-tree tracked bytes are evidence, and **98.1% of evidence bytes are raw measurement dumps** (847 files: `.json`, `.tsv`, `.txt`, `.log`, `.csv`).

Important distinction that the review's “241 MB of evidence files in git” blurs: **working-tree size is 234 MB, but compressed git object size for all evidence blobs in HEAD is only ~10.0 MiB** (text/JSON compresses ~23×). The checkout is heavy; clone/pack bandwidth is much smaller. The full shared pack (including history) is 28.62 MiB.

---

## 2. Per-directory breakdown

Top-level directories under `docs/evidence` (uncompressed; shares of the 242.98 MB total):

| Directory | Files | Bytes | MiB | Share | What it is |
|---|---:|---:|---:|---:|---|
| `fpe-r22-ac9` | 6 | 125,858,397 | 120.03 | 51.8% | Raw AC9 margins dump: `ac9-margins.json` 75.44 MB + `ac9-margins.tsv` 50.08 MB (same dataset in two formats) + `group-e-links.tsv` 0.33 MB + tiny README/MANIFEST/SHA256SUMS. |
| `fpe-r22` | 37 | 81,813,785 | 78.02 | 33.7% | Raw R2.2 bundle/OP dumps: `r22-bundle.json` 35.48 MB, `r22-bundle.tsv` 10.84 MB, `json/OP-*-R22-BAND.json` ~35.5 MB total, smaller frame JSONs + manifest/provenance text. |
| `aac-enc-performance` | 784 | 28,630,172 | 27.30 | 11.8% | 200+ dated performance experiments; mostly `*.sample.txt` / logs from profiling runs plus small summaries; contains many of the 32 duplicate-content groups across evidence (see §4). |
| `fpe-m1` | 66 | 2,335,776 | 2.23 | 1.0% | Independent review bundle: copied modified Rust source snapshots (e.g. `stream_driver.rs` 345 KB), diffs, validation logs, 6 small WAV fixtures. |
| `fpe-m2` | 78 | 2,317,481 | 2.21 | 1.0% | Same shape as fpe-m1 (patch files, source snapshots, validation logs). |
| `cbr-ratecontrol-2026-12-18` | 4 | 1,362,479 | 1.30 | 0.6% | `results.csv` 1.28 MB (2,592 candidate streams) + `results-summary.csv` 51 KB + `REPORT.md` / `README.md`. Mostly raw CSV; summary is small. |
| `fpe-r21b` | 6 | 269,206 | 0.26 | 0.1% | `canonical-evidence-snapshot.txt` 158 KB, `is_ms.rs.orig` 100 KB + provenance/checks. |
| `sqam-matrix-2026-12-18` | 11 | 93,940 | 0.09 | 0.0% | Small matrix summary + logs (`SUMMARY.md`, `results.csv`, logs). |
| `ferrite-critical-review-2026-12-17` | 1 | 5,127 | 0.005 | 0.0% | Public `README.md` pointing to private workbench raw review strands. |
| remainder (aac-enc-rate-control, block-switch, cross-frame-state-drift, minsnr1, tns, mdct-f64, tns-d013, provenance files) | 40 | 289,381 | 0.28 | 0.1% | Small focused evidence bundles. |

**Three directories hold 98% of the bytes:** `fpe-r22-ac9` + `fpe-r22` + `aac-enc-performance` = 236,302,354 B = 225.35 MiB = **97.3% of evidence bytes** (827 files = 80% of files). The two R2.2 directories alone are 85.5% of bytes; the huge `ac9-margins` JSON+TSV and `r22-bundle` JSON+TSV are the dominant duplicated raw dumps.

---

## 3. Per-file-type and raw-vs-summary breakdown

By extension:

| Extension | Files | Bytes | MiB | Share |
|---|---:|---:|---:|---:|
| `.json` | 36 | 146,408,393 | 139.63 | 60.3% |
| `.tsv` | 114 | 61,555,436 | 58.70 | 25.3% |
| `.txt` | 190 | 17,645,693 | 16.83 | 7.3% |
| `.log` | 503 | 11,345,607 | 10.82 | 4.7% |
| `.rs` | 46 | 1,950,252 | 1.86 | 0.8% |
| `.csv` | 4 | 1,339,776 | 1.28 | 0.6% |
| `.patch` | 21 | 862,835 | 0.82 | 0.4% |
| `.wav` | 6 | 816,264 | 0.78 | 0.3% |
| `.md` | 82 | 677,521 | 0.65 | 0.3% |
| `.diff` | 12 | 181,028 | 0.17 | 0.1% |
| other | 18 | ~154 KB | ~0.15 | 0.1% |

Raw-vs-summary classification:

| Category | Files | MiB | Share of evidence | Notes |
|---|---:|---:|---:|---|
| Raw measurement data (`.json`, `.tsv`, `.txt`, `.log`, `.csv`) | 847 | 227.26 | **98.1%** | Includes both genuine raw dumps and log/sample captures. |
| Source review snapshots (`.rs`, `.patch`, `.diff`, `.c`, `.cpp`) | 81 | 2.87 | 1.2% | fpe-m1/fpe-m2 copied source/diffs etc. |
| Audio fixtures (`.wav`) | 6 | 0.78 | 0.3% | Small WAVs inside fpe-m1 review bundle. |
| Markdown summaries (`.md`) | 82 | 0.65 | 0.3% | REPORT/README/SUMMARY/provenance docs. |
| Other | 17 | 0.17 | 0.1% | SHA256SUMS, small text files. |

Largest individual files (all raw dumps):

| Bytes | File | Comment |
|---:|---|---|
| 75,443,730 | `fpe-r22-ac9/ac9-margins.json` | Same margins dataset as the 50 MB TSV. |
| 50,084,252 | `fpe-r22-ac9/ac9-margins.tsv` | Duplicate format of the JSON. |
| 35,480,048 | `fpe-r22/r22-bundle.json` | Bundle data; also has a 10.8 MB TSV. |
| 13,810,139 | `fpe-r22/json/OP-4_R22-BAND.json` | Per-operator raw rows. |
| 12,646,821 | `fpe-r22/json/OP-3_R22-BAND.json` | Per-operator raw rows. |
| 10,844,537 | `fpe-r22/r22-bundle.tsv` | Bundle data in TSV. |
| 3,933,252 | `fpe-r22/json/OP-2_R22-BAND.json` | |
| 2,861,117 | `fpe-r22/json/OP-1_R22-BAND.json` | |
| 1,280,796 | `cbr-ratecontrol-2026-12-18/results.csv` | 2,592-stream matrix. |
| 695,290 | `fpe-r22/json/OP-5_R22-BAND.json` | |

The summaries themselves are tiny: 82 Markdown files total 0.65 MiB (0.3%). Reproducibility metadata (manifests, provenance, SHA256SUMS) is likewise small.

---

## 4. Duplicates / compressibility

- Within `docs/evidence`, `git ls-tree` + blob hashes found **32 duplicate-content blob groups** (multiple paths, identical blob). They account for **2,925,681 B ≈ 2.79 MiB extra uncompressed** content (213,694 B extra compressed disk). Biggest examples are repeated `.sample.txt` profiling captures under `aac-enc-performance` (e.g. `bit-path-.../onset.sample.txt` = `tns-scale-up-spectrum.../onset-after.sample.txt`, 353 KB each) and identical `stream_driver.rs` copies in `fpe-m1` and `fpe-m2` (345 KB).
- The more significant duplication is **format duplication inside the same directory** rather than identical blobs: `ac9-margins.json` + `.tsv` (125.9 MB combined) and `r22-bundle.json` + `.tsv` (46.3 MB combined) store the same measurement data twice. Keeping one canonical format per dataset would remove roughly half of those two directories' bytes (~86 MB raw) without losing information, though the JSON/TSV pair may serve different harness consumers.
- Git compression is already effective on the raw text: 242.98 MB working tree → **10.02 MiB packed disk** for evidence blobs; the full shared pack is 28.62 MiB.

---

## 5. What deleting from HEAD would and would not do

- **Existing clones / full clones do not shrink** when files are deleted in a new commit: git history still contains every old blob, and a fresh full clone downloads all reachable history. History rewrite (`filter-repo`/BFG) is **not authorized**, is prohibited by the project's history-preservation rules (AGENTS.md: preserve historical records/pins/evidence, never rewrite `e3aeb7f` or licensing history), and would break recorded pins, provenance hashes, and links across `docs/fpe` and `docs/evidence`.
- Deleting raw dumps from HEAD only helps **new shallow clones of the new HEAD** and working-tree checkout size; `--filter=blob:none` partial clones or sparse checkouts can already reduce local checkout weight without changing history.
- The public evidence bundle is referenced by audit/provenance records (`fpe-r22`, `fpe-r22-ac9` manifests/SHA256SUMS, R2.2 accepted evidence, etc.). Moving it out of the tracked tree would break public reproducibility unless archived elsewhere with manifests/hashes and accepted as a deliberate evidence-policy change.

---

## 6. Private workbench archive coverage

Checked via GitHub API tree/manifest (`whepper/ferrite-fpe-workbench`, private; `scratch-b/workbench-tree.json`, `MANIFEST.md`, `README.md`):

- Total: **567 blobs, 206,000,931 B = 196.46 MiB** raw.
- Breakdown:
  - `artifacts/sqam-tech3253`: 72 files, **170.38 MiB** (EBU Tech 3253 listening-test audio/handbook; private local validation material, deliberately not public).
  - `artifacts/personal-test-192kbps`: 27 files, **21.75 MiB** (private personal listening-test set).
  - `artifacts/ferrite-critical-review-2026-12-17`: 453 files, **3.31 MiB** (raw independent review strands/scripts/logs incl. `arch-report.md`, `arch/arm64_libm.txt`, `arch/x86_libm.txt`, stack/hash probes, blackbox/psy/rate/tools outputs). The public repo holds only the merged review and a 5 KB `docs/evidence/ferrite-critical-review-2026-12-17/README.md` pointer.
  - `artifacts/docs`: 12 files, **0.90 MiB** (historical FPE drafts/reviews/decisions; MANIFEST classifies them as original local candidates/reviews/remediation records/decision record; 7 have public registered counterparts at the baseline with small newline/editing differences, 5 have no public same-path counterpart).
- Integrity coverage: `MANIFEST.md` (44 KB, 23 `###` sections including 12 historical FPE docs, 7 raw review strands, private listening sets, SQAM Tech 3253 addendum) and `SHA256SUMS` (76 KB) cover every archived artifact; `README.md` documents `shasum -a 256 -c SHA256SUMS`. All 20 explicit archive-path entries in MANIFEST were present in the tree; directory sections summarize their contents (453 review files, 27 personal-test files, 72 sqam files).
- **Coverage gap for this audit:** the workbench does **not** mirror or archive the big public `docs/evidence` measurement dumps (`fpe-r22-ac9`, `fpe-r22`, `aac-enc-performance` profiling captures, `cbr-ratecontrol` CSV). It covers historical private FPE artifacts and the critical-review raw strands, not the public evidence corpus. Moving the 234 MB public evidence there would roughly more than double the private workbench (~196 → ~430 MB) and require a new archive batch + MANIFEST/SHA256SUMS update. It is not currently archived elsewhere either.

---

## 7. Options and recommendation

| Option | Effect | Effort | Risk / constraints | Verdict |
|---|---|---|---|---|
| **1. Keep current evidence and history; use sparse/partial clones for local disk relief** | No data loss; full clone history preserved; working-tree 234 MB stays. Document `git sparse-checkout` / `--filter=blob:none` for contributors if checkout disk matters. | S | None to history/records; no governance change. | **Recommended.** Compressed cost is only ~10 MiB evidence / ~29 MiB pack; the main cost is checkout disk, which sparse checkout addresses. |
| **2. Freeze growth policy going forward** | New evidence commits: commit summaries/REPORT.md + manifests/SHA256SUMS + regeneration commands/harnesses; put multi-MB raw dumps in the private workbench (or release assets) and reference them by path+SHA-256. Avoid storing same dataset in both JSON and TSV unless a consumer requires both. Do not touch existing files/history. | S (policy/docs + discipline per future evidence PR) | No existing pins/records change; preserves reproducibility via archive+hash; workbench growth manageable for future raw dumps. | **Recommended complement.** Highest value per risk. |
| **3. Prune raw dumps from HEAD (archive to workbench first, keep summary + hashes + regeneration instructions)** | Checkout drops ~230 MB; **full clone/pack does not shrink** because old history retains blobs; shallow clone of new HEAD shrinks. Requires copying files to workbench, new MANIFEST/SHA256SUMS, updating public pointers/provenance, owner approval, and risks breaking reproducibility for anyone relying on public raw evidence. | M (archive batch + manifest + doc updates + review) | High governance/audit risk; public accepted evidence/pins reference these paths; workbench would grow ~196→~430 MB; history still keeps blobs. | Not recommended now. |
| **4. Rewrite history to purge large blobs** | Would shrink future full clones. | L | **Not authorized**, violates project rules (preserve history/pins/records; no force/history rewrite), breaks hashes/links; requires coordinate force-push of all clones. | Reject. |
| **5. Git LFS / external artifact hosting** | Moves large binaries/data out of tree; adds infra, quotas, auth/offline issues, breaks plain git archive checksum workflows. | M | New external dependency; public audit reproducibility worsens; not suitable for text evidence that compresses well. | Not recommended. |

### Recommendation

Keep the existing evidence and history untouched. Treat the directory as an **archival evidence store** and adopt **option 2** for future additions: summaries, manifests, provenance, hashes and reproduction commands in git; bulky raw dumps archived outside the public tree (workbench or release assets) with exact SHA-256 references, and one canonical dump format per dataset instead of JSON+TSV duplicates where possible. For local working-tree size, document sparse/partial checkout rather than deleting files. If public raw reproducibility is considered essential (it is, per current FPE/R2.2 evidence practice), the ~10 MiB compressed git cost is small enough that pruning HEAD is not worth the provenance risk; the real action item is preventing future bloat and ensuring the workbench archive policy explicitly covers any future raw dumps. No evidence files were deleted or moved by this audit.

---

## 8. Reproduction notes

- Sizes/counts/per-directory/per-extension/raw-category tables: Python `os.walk` over `docs/evidence`; tracked-file and compressed-disk figures from `git ls-tree -r -l HEAD`, `git ls-tree -r HEAD docs/evidence` joined with `git cat-file --batch-check='%(objectname) %(objectsize) %(objectsize:disk)'`; pack size from `git count-objects -vH` (shared object store; worktree `.git` is a gitfile).
- Duplicate blobs: group by git blob SHA-1 from `git ls-tree`.
- Workbench coverage: `gh api repos/whepper/ferrite-fpe-workbench/git/trees/main?recursive=1`, raw `MANIFEST.md`/`README.md`; stats in `scratch-b/workbench_coverage.py`, `scratch-b/evidence_stats.py`.
