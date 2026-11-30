# FPE Documentation and Evidence Index

**Purpose:** Mandatory entry point for agents and reviewers working on the Ferrite Float Psychoacoustic Engine (FPE). Read this file and [STATUS.md](STATUS.md) before searching for or changing FPE artifacts.

## Discovery rules

- Tracked repository artifacts are authoritative only within the scope and status explicitly recorded here.
- Do not infer authority from filenames, timestamps, worktree names, model sessions, or revision numbers.
- Use exact paths in this index. Do not perform broad searches across the home directory, unrelated worktrees, or session history.
- If a listed artifact is missing, inspect only its declared location and report the exact path, Git status, provenance, and baseline. Do not silently substitute another revision.
- Untracked and scratch artifacts are working material until their provenance, contents, review status, and owner disposition are established and they are deliberately promoted.
- A review verdict is not owner acceptance; owner acceptance is not implementation authorization. Verify authorization for the exact milestone and scope.

## Private FPE Workbench and artifact provenance

The companion private repository is [`whepper/ferrite-fpe-workbench`](https://github.com/whepper/ferrite-fpe-workbench). Its initial archival commit is `c6a90d86a1f589b294e2296dbc83417d3d5ba7f6`.

Use the private workbench for historical drafts and original candidate files, review reports, remediation records, decision-support material, and experimental evidence that should be retained without making it part of the public implementation repository.

**Authority boundary:**

- This public repository and its tracked FPE index/status remain authoritative for accepted specifications, owner decisions, implementation, milestone state, and implementation authorization.
- The private workbench is an archival/provenance and working-evidence repository. Its contents do not supersede public records, constitute owner acceptance, close gates, or authorize implementation.
- When a private artifact differs from a public registered counterpart, preserve both and consult the manifest/provenance record. Do not resolve the discrepancy by timestamp, filename, revision number, or hash alone.

**Archive and synchronization protocol:**

- Preserve historical artifacts byte-for-byte. New revisions are separate files; do not rewrite historical records.
- Maintain the workbench `MANIFEST.md` and `SHA256SUMS`, including source paths, hashes, artifact classifications, provenance, baselines, and public counterpart relationships.
- Before moving a Ferrite worktree to a newer public commit, inspect the full worktree status and identify untracked paths that collide with files tracked by the target commit.
- Never force checkout, reset, clean, delete, rename, or overwrite colliding material. Archive and hash-verify originals first; retain temporary backups until synchronization and post-sync preservation checks succeed.
- Record the source and target HEADs, before/after status, preserved paths, and hash-verification results in the handover.

The workbench currently records the original M4.4 planning/review artifacts separately from the versions registered in this repository. Consult its manifest for exact hashes and relationships; do not substitute one version for another.

**This archive does not change M4.4 authority:** Q31 remains the production default, M4.3 remains the last accepted milestone, and M4.4 implementation remains **NOT AUTHORIZED** unless a separate explicit OD-4 owner authorization is recorded here.

## Tracked FPE planning package

| Artifact | Path | Status / authority |
|---|---|---|
| FPE planning package overview | [README.md](README.md) | Tracked architecture/planning package; read for architecture and document map. Its historical source anchors must not be mistaken for the current Git baseline. |
| M0 source/reference verification | [m0-verification.md](m0-verification.md) | Tracked historical evidence record; its host, HEAD, and temporary paths describe the recorded M0 run, not the current environment. |
| M4.1 owner decision | [assessment/m4-1-owner-decision.md](assessment/m4-1-owner-decision.md) | OWNER ACCEPTED — ACCEPT WITH DOCUMENTED LIMITATIONS. Does not authorize later M4 stages. |
| M4.2 owner acceptance | [assessment/m4-2-owner-acceptance.md](assessment/m4-2-owner-acceptance.md) | OWNER ACCEPTED — ACCEPT WITH DOCUMENTED LIMITATIONS. Does not itself authorize later stages. |
| M4.3 owner acceptance | [assessment/m4-3-owner-acceptance.md](assessment/m4-3-owner-acceptance.md) | OWNER ACCEPTED — ACCEPT WITH DOCUMENTED LIMITATIONS. Explicitly does not authorize M4.4 or later stages. |

## M4.4 — registered specification candidate and evidence

The current M4.4 specification candidate is **Rev 3.4**, an owner-authorized
documentation-only editorial successor to Rev 3.3 correcting the G-1/A-4
corpus-identity attribution (classification D (A + C); see the Rev 3.4
editorial remediation report). The independent Mistral Large 4 review of
Rev 3.4 is complete (**PASS WITH FINDINGS** — six findings, all LOW; no
BLOCKER, HIGH, or MEDIUM findings), and the focused Rev 3.4 consistency
check is complete (**PASS** — a consistency check, not an independent
review); the findings are dispositioned under the owner-accepted
documentation cleanup. Rev 3.4 remains a candidate pending formal
registration. Rev 3.3 is preserved
byte-for-byte. Neither revision is owner accepted or
implementation authorized.

| Artifact | Path | Status / authority |
|---|---|---|
| Current M4.4 specification | [Rev 3.4](M4.4-float-threshold-spreading-spec-rev3.4.md) | **CANDIDATE — PENDING FORMAL REGISTRATION** — documentation-only editorial successor to Rev 3.3 (G-1/A-4 corpus-identity remediation); independent Mistral Large 4 review complete (PASS WITH FINDINGS, six findings all LOW) and focused consistency check complete (PASS; a consistency check, not an independent review); not owner accepted or implementation authorized. SHA-256: `98e5b85cad071bbb88dfb96703b0eaad03e28da11daef7aa783e91d37da3b897`. |
| Rev 3.4 editorial remediation report | [Assessment](assessment/M4.4-rev3.4-editorial-remediation-report.md) | **REVIEWED-INTERNAL** — records the corpus-identity corrections E-01–E-04, the complete changed-line ledger, Rev 3.3 preservation verification, the corpus-reference consistency audit, and the post-review status update with the finding dispositions (§10). No gate or authorization changes. SHA-256: `e9f5e16cc5427578ce76f4978473a997789c4924d4411bde9f2333935e3b9ee8`. |
| Prior M4.4 specification (last reviewed candidate) | [Rev 3.3](M4.4-float-threshold-spreading-spec-rev3.3.md) | **REVIEWED** — focused consistency check PASS with one minor editorial note; superseded as current candidate by Rev 3.4; retained byte-for-byte. Public-file SHA-256: `537715aa92a41a8abc60fdb9fb3bf79f487477c40ac95946435195b177ac105a`; archived local original SHA-256: `1094c34813445537d8f1144660537f14a1e1369c97207d6f1c4bd69498f2d3bf`. |
| Rev 3.3 focused consistency review | [Assessment](assessment/M4.4-rev3.3-focused-consistency-review.md) | **REVIEWED** — PASS with one minor editorial note; not an independent Mistral review. |
| Rev 3.3 review-status addendum | [Assessment](assessment/M4.4-rev3.3-review-status-addendum.md) | **CURRENT STATUS CLARIFICATION** — records completion of the focused review and supersedes stale pending-review lifecycle wording in the immutable specification; no gate or authorization changes. |
| Rev 3.3 editorial remediation report | [Assessment](assessment/M4.4-rev3.3-editorial-remediation-report.md) | **REVIEWED** — records F-01–F-03 changes and preservation claims. Public-file SHA-256: `c7eba4367232199c526e2410441029ce19b8c9f2ba7008cf3ad073359c7b4873`; archived local original SHA-256: `82a74be241c963b3a2a1c85990f919cb138197a1bbcd572df3a8a3ad7e0ba6c5`. |
| Prior M4.4 specification | [Rev 3.2](M4.4-float-threshold-spreading-spec-rev3.2.md) | **SUPERSEDED** as current candidate; retained byte-for-byte for provenance. Archived local original (private workbench) SHA-256: `b9b04b6fa5339e81dcad58edc3155f8510098fdae41b029a89414b20f214d274`; public tracked blob at current HEAD (`c5beaaae51df8202c90b4ec71bcfbad8fcd3708c`) SHA-256: `e91eeb853a82803756aedcfa26cc832c9914e592254ee237af03822bc96ebf1a`. These two hashes label two distinct preserved artifacts (a pre-existing provenance discrepancy, Rev 3.4 review finding L-1), not two hashes of one file; neither artifact or hash is replaced. |
| Rev 3.2 independent Mistral review | [Evidence](evidence/m4.4/M4.4-rev3.2-independent-review.md) | **REVIEWED — PASS WITH FINDINGS**; applies to Rev 3.2 only, not Rev 3.3. SHA-256: `d77b9ae42eaa1d4cf78937820fbce67f237a332b7b3392410e3f7d379a04a943`. |
| OD-1 / OD-2 owner-decision record | [Assessment](assessment/M4.4-OD1-OD2-owner-decision.md) | **OWNER DECISIONS RECORDED** — OD-1 conditional approval and OD-2 approval with preservation conditions; OD-4 remains withheld. SHA-256: `ff80a84233f0088b70ca0d7c4a3bb2a2770a825f440832af495e76f4708304a3`. |
| M4.4 evidence work plan | [Assessment](assessment/M4.4-evidence-work-plan.md) | **PROPOSED — PLANNING ONLY**; decomposes WP0–WP9, dependencies, deliverables, and stop conditions. Does not close gates or authorize implementation; OD-4 remains withheld. |
| Rev 3.2 whole-document consistency audit | [Assessment](assessment/M4.4-rev3.2-consistency-audit.md) | Historical consistency evidence; no production code/tests executed. SHA-256: `25c08c8998f193038db0878701d442f35451049f172c9faba6a86415d9f1d8e2`. |
| Rev 3.2 remediation report | [Assessment](assessment/M4.4-rev3.2-remediation-report.md) | Historical change/provenance record. SHA-256: `a6f35f3dea9f6f6e143318a74b5fc169d3b5f34e80314f7c20bdd6a68fdf486a`. |
| Rev 3.2 contradiction closure matrix | [Assessment](assessment/M4.4-rev3.2-contradiction-closure-matrix.md) | Historical C1–C4/A1–A4 closure record; not owner acceptance. SHA-256: `2438dba0ac310cb9e304f529ab883d17441eb37b0fa75087173fb24860a1232e`. |

**Baseline note:** the M4.4 candidate/evidence registration was merged in PR #11 at `8c3aaab346ce8dd98963e42e5a858a64dfc1cbd1`. The current documentation-governance baseline after PR #14 is `c5beaaae51df8202c90b4ec71bcfbad8fcd3708c`; this Rev 3.4 registration preparation is based on that baseline. The Rev 3.2/3.3 analytical and review records retain their
historical baseline `8e8ca4941011c06d793f013ac8fd95a74f6cb2a4`; this is
provenance for those earlier activities, not the current repository HEAD.

**Authorization boundary:** Q31 remains the production default; M4.3 remains
the last accepted milestone; M4.4 implementation is **NOT AUTHORIZED**.
M4.5 and later remain outside the authorized scope. A separate explicit OD-4
owner decision is required before any M4.4 implementation task.

## Canonical structure for new M4 artifacts

Use this structure for new material unless a milestone already has a deliberate, documented convention:

- `specs/<milestone>/` — normative specifications and revision history.
- `decisions/` — owner decisions and explicit authorizations.
- `assessment/` — milestone acceptance records and assessment summaries.
- `evidence/<milestone>/` — independent reviews, reproducible test evidence, and validation reports.
- Keep raw exploratory/scratch output distinct from normative specifications and owner decisions.

For every artifact, record: exact repository-relative path, artifact type, revision or identifier, lifecycle status, author/provenance, applicable Git baseline, evidence inputs/environment, and authority/limitations. Retain superseded specifications and reviews; mark them SUPERSEDED and link their successors.

## Required update discipline

Whenever an FPE specification, review, owner decision, acceptance record, or evidence package is created or revised:

1. Add or update its row in this index.
2. Update [STATUS.md](STATUS.md) if the current milestone, authorization, blockers, or accepted baseline changed.
3. Record the exact Git commit/baseline and artifact hash where useful.
4. Distinguish verified repository facts from local-agent reports and unresolved locators.
5. Do not mark a document OWNER ACCEPTED or an implementation AUTHORIZED without the corresponding explicit owner decision.

## Starting a task

1. Read [STATUS.md](STATUS.md).
2. Read only the indexed artifacts relevant to the assigned milestone.
3. Verify current branch, HEAD, clean/dirty state, worktree list, and the task's declared baseline.
4. If an artifact is missing, follow the targeted discovery rules in the root [AGENTS.md](../../AGENTS.md); do not launch an unrestricted search.
5. Stop and report if authority, provenance, baseline, or implementation authorization cannot be established.
