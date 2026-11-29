# FPE Documentation and Evidence Index

**Purpose:** Mandatory entry point for agents and reviewers working on the Ferrite Float Psychoacoustic Engine (FPE). Read this file and [STATUS.md](STATUS.md) before searching for or changing FPE artifacts.

## Discovery rules

- Tracked repository artifacts are authoritative only within the scope and status explicitly recorded here.
- Do not infer authority from filenames, timestamps, worktree names, model sessions, or revision numbers.
- Use exact paths in this index. Do not perform broad searches across the home directory, unrelated worktrees, or session history.
- If a listed artifact is missing, inspect only its declared location and report the exact path, Git status, provenance, and baseline. Do not silently substitute another revision.
- Untracked and scratch artifacts are working material until their provenance, contents, review status, and owner disposition are established and they are deliberately promoted.
- A review verdict is not owner acceptance; owner acceptance is not implementation authorization. Verify authorization for the exact milestone and scope.

## Tracked FPE planning package

| Artifact | Path | Status / authority |
|---|---|---|
| FPE planning package overview | [README.md](README.md) | Tracked architecture/planning package; read for architecture and document map. Its historical source anchors must not be mistaken for the current Git baseline. |
| M0 source/reference verification | [m0-verification.md](m0-verification.md) | Tracked historical evidence record; its host, HEAD, and temporary paths describe the recorded M0 run, not the current environment. |
| M4.1 owner decision | [assessment/m4-1-owner-decision.md](assessment/m4-1-owner-decision.md) | OWNER ACCEPTED — ACCEPT WITH DOCUMENTED LIMITATIONS. Does not authorize later M4 stages. |
| M4.2 owner acceptance | [assessment/m4-2-owner-acceptance.md](assessment/m4-2-owner-acceptance.md) | OWNER ACCEPTED — ACCEPT WITH DOCUMENTED LIMITATIONS. Does not itself authorize later stages. |
| M4.3 owner acceptance | [assessment/m4-3-owner-acceptance.md](assessment/m4-3-owner-acceptance.md) | OWNER ACCEPTED — ACCEPT WITH DOCUMENTED LIMITATIONS. Explicitly does not authorize M4.4 or later stages. |

## M4.4 artifact discovery and promotion queue

The following artifacts have been reported in a local, untracked worktree, but are **not yet established as canonical tracked repository artifacts by this index**:

| Reported artifact | Reported location | Current status | Required action |
|---|---|---|---|
| M4.4 specification Rev 2.1 | Worktree named `shiny-moon` (exact absolute path and Git status must be verified locally) | DISCOVERED BY LOCAL AGENT; NOT YET PROMOTED / authority not established by this index | Verify exact path, file hash, revision header, provenance, baseline, and relationship to earlier Rev 2 / Rev 2.1 copies. Then preserve and promote the selected authoritative copy after owner confirmation. |
| Independent Review 2 report | Review-session/worktree location not yet recorded here | LOCATOR NOT RECORDED; authority not established by this index | Identify the exact report and supporting evidence; record path, hash, author/model, date, baseline, verdict, and findings. |
| Rev 2 / Rev 2.1 scratch experiments and logs | Local scratch/worktree locations not yet recorded here | EVIDENCE LOCATORS NOT RECORDED | Inventory only the specific declared worktree and scratch paths. Separate reproducible evidence from exploratory output; do not discard raw logs. |

**Important:** The current owner has approved the proposed OD-1 and OD-2 dispositions discussed for M4.4 Rev 2. This approval is limited to those decision items and their stated conditions. It does not establish that Rev 2.1 incorporates them, does not constitute acceptance of a revised specification, and does not authorize M4.4 implementation.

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
