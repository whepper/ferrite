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

**This archive does not change M4.4 authority:** Q31 remains the production default, M4.3 remains the last accepted milestone, and M4.4 authority is governed solely by the owner decisions recorded in this index: OD-4 was granted 1 December 2026 (bounded by PR #18 + Rev 3.6) and the bounded implementation was executed — see [STATUS.md](STATUS.md). (Corrected 1 December 2026 from the earlier *M4.4 implementation remains NOT AUTHORIZED* wording — residual of Gate 10 review finding M-2.)

## Tracked FPE planning package

| Artifact | Path | Status / authority |
|---|---|---|
| FPE planning package overview | [README.md](README.md) | Tracked architecture/planning package; read for architecture and document map. Its historical source anchors must not be mistaken for the current Git baseline. |
| M0 source/reference verification | [m0-verification.md](m0-verification.md) | Tracked historical evidence record; its host, HEAD, and temporary paths describe the recorded M0 run, not the current environment. |
| M4.1 owner decision | [assessment/m4-1-owner-decision.md](assessment/m4-1-owner-decision.md) | OWNER ACCEPTED — ACCEPT WITH DOCUMENTED LIMITATIONS. Does not authorize later M4 stages. |
| M4.2 owner acceptance | [assessment/m4-2-owner-acceptance.md](assessment/m4-2-owner-acceptance.md) | OWNER ACCEPTED — ACCEPT WITH DOCUMENTED LIMITATIONS. Does not itself authorize later stages. |
| M4.3 owner acceptance | [assessment/m4-3-owner-acceptance.md](assessment/m4-3-owner-acceptance.md) | OWNER ACCEPTED — ACCEPT WITH DOCUMENTED LIMITATIONS. Explicitly does not authorize M4.4 or later stages. |

## M4.4 — Rev 3.6 registration candidate and evidence

The current M4.4 specification candidate is **Rev 3.6**, an owner-decision archival
candidate based on Rev 3.5 registering the explicit owner decisions of 30 November 2026:
**D1 ACCEPTED** and **D2 ACCEPTED** (single end-to-end numerical-accuracy criterion
`|ld_to_e(ld(st)) − st|` with the `2^−16` / exact-`0.25` cap; see the Rev 3.6 provenance block
and the WP2 mathematical review); **D3 EVIDENCE ACCEPTED; PRIOR AUTHORIZATION NOT
ESTABLISHED** (completed WP2 exhaustive evidence accepted for continued use with limitations;
no prior execution authorization established; subsequent acceptance is not retroactive authorization);
and the **missing-proposal provenance gap ACCEPTED** (proposal SHA-256
`167029f3f135d2333d93c30f072dc35be3e5c74ce027fd6d2306d650942366f3` unavailable).
Rev 3.5 is preserved byte-for-byte; Rev 3.4 is preserved byte-for-byte.
The independent Mistral Large 4 review of Rev 3.4 is complete (**PASS WITH FINDINGS** — six findings, all LOW; no
BLOCKER, HIGH, or MEDIUM findings), and the focused Rev 3.4 consistency
check is complete (**PASS** — a consistency check, not an independent
review); the findings are dispositioned under the owner-accepted
documentation cleanup. The WP2 mathematical review of the D1/D2 clarification
proposal is complete (**PASS WITH FINDINGS** — F1 LOW, F2 LOW, F3 LOW
editorial, F4 INFO; no material defect); F3 is incorporated in Rev 3.5/Rev 3.6
§7.5.3(b). The WP2 exhaustive evidence is accepted for continued use subject to
documented limitations (conditional A1–A6; reference-platform-only; re-implementation,
not instrumentation); this acceptance is not gate closure and not implementation
authorization. Rev 3.6 was registered by the merge of PR #16 (merge commit `7c705d1796b7530433cde74b94fa513d18b1d9fc`). Rev 3.4 remains preserved byte-for-byte as the predecessor, but is superseded as the registered specification. Rev 3.3 is preserved
byte-for-byte. No revision is owner accepted or
implementation authorized. M4.3 remains the last accepted milestone; Q31 remains the
production default. **Correction (1 December 2026 — residual of Gate 10 review finding
M-2):** the registration-time authorization wording this paragraph carried — *M4.4
implementation remains NOT AUTHORIZED; OD-1 conditions 4–7, OD-2 condition 6, OD-3,
and Gate 10 remain open; OD-4 remains withheld* — is **SUPERSEDED**. Current state,
per [STATUS.md](STATUS.md): OD-4 was granted 1 December 2026 (bounded by PR #18 +
Rev 3.6) and the bounded implementation was executed from `main @ 95c79de`; the WP4b
corpus reruns executed green 1 December 2026 (OD-1 condition 4 satisfied on that
evidence); Gate 4, Gate 5, and Gate 10 await owner disposition; M4.4 owner acceptance
remains PENDING.

| Artifact | Path | Status / authority |
|---|---|---|
| Rev 3.6 registration candidate | [Rev 3.6](M4.4-float-threshold-spreading-spec-rev3.6.md) | **REGISTERED — PR #16 merged; Rev 3.6 is the current registered specification** — owner-decision archival based on Rev 3.5 (SHA-256 `94eb82d04e6c30e31eba2b98bcba03da9f168e760d3308c911e0cf3b5d3eaab5`, preserved byte-for-byte); D1 ACCEPTED, D2 ACCEPTED (end-to-end `|ld_to_e(ld(st)) − st|`, exact-`st` reference, stored-LSB unit; cap `2^−16` for `st ≥ 1`, exact `0.25` at `st = 0`; recovery invariant retained; A1–A6; platform limitations retained); D3 EVIDENCE ACCEPTED without prior authorization; missing-proposal gap (SHA-256 `167029f3f135d2333d93c30f072dc35be3e5c74ce027fd6d2306d650942366f3` unavailable) ACCEPTED; D3 wording corrected; scope/stop rules and outstanding conditions retained; OD-4 withheld; implementation remains NOT AUTHORIZED. SHA-256: `f61d3de38b9af692258bfffe70f3a923a7e815405feeaebbaddcd1a4287bc7fc`. |
| WP2 mathematical review (D1/D2 proposal) | [Private workbench archive](https://github.com/whepper/ferrite-fpe-workbench/blob/f1d43a892daee0448ea116f6b487ad9ba3a36aa1/artifacts/docs/fpe/reviews/M4.4-WP2-independent-mathematical-review.md) | **PRIVATE ARCHIVE — REVIEWED, PASS WITH FINDINGS** (F1 LOW, F2 LOW, F3 LOW editorial, F4 INFO; no material defect); applies to the WP2 clarification proposal Rev 2 only. Not included in the public Ferrite tree. SHA-256: `3a3caee3ba93a90225a86663199f6f2793e0014adcb82dc4bb829f00930570eb`. |
| WP2 exhaustive validation report | [Private workbench archive](https://github.com/whepper/ferrite-fpe-workbench/blob/f1d43a892daee0448ea116f6b487ad9ba3a36aa1/artifacts/docs/fpe/assessment/M4.4-WP2-completion-report.md) | **PRIVATE ARCHIVE — EVIDENCE ACCEPTED FOR CONTINUED USE WITH LIMITATIONS** — two complete runs, deterministic; full domain `0..=2^31−1`, 0 recovery failures, 0 cap violations, max `2.62e-6` LSB at `st=2023184933`, `st=0` exact `0.25`; `chunks.txt`/`summary.json` byte-identical. Accepted 30 Nov 2026 for continued use and subsequent decisions; prior execution authorization NOT established (D3 correction by addendum); conditional A1–A6, reference-platform-only, re-implementation not instrumentation. Does not close OD-1 (conditions 4–7 open), OD-2 condition 6, OD-3, or Gate 10; does not grant OD-4; does not authorize implementation. Not included in the public Ferrite tree; see the public completion-report addendum. SHA-256: `8bcb9a9e84edd77a58b781ef5e46b84df867bd0d2712fe0330cad77dd6858047` (preserved byte-for-byte). |
| Prior M4.4 specification | [Rev 3.5](M4.4-float-threshold-spreading-spec-rev3.5.md) | **SUPERSEDED** as current candidate by Rev 3.6; retained byte-for-byte. SHA-256: `94eb82d04e6c30e31eba2b98bcba03da9f168e760d3308c911e0cf3b5d3eaab5`. |
| Prior M4.4 specification | [Rev 3.4](M4.4-float-threshold-spreading-spec-rev3.4.md) | **SUPERSEDED** as current candidate by Rev 3.6; retained byte-for-byte. SHA-256: `98e5b85cad071bbb88dfb96703b0eaad03e28da11daef7aa783e91d37da3b897`. |
| Rev 3.4 editorial remediation report | [Assessment](assessment/M4.4-rev3.4-editorial-remediation-report.md) | **REVIEWED-INTERNAL** — records the corpus-identity corrections E-01–E-04, the complete changed-line ledger, Rev 3.3 preservation verification, the corpus-reference consistency audit, and the post-review status update with the finding dispositions (§10). No gate or authorization changes. SHA-256: `e9f5e16cc5427578ce76f4978473a997789c4924d4411bde9f2333935e3b9ee8`. |
| Prior M4.4 specification (last reviewed candidate) | [Rev 3.3](M4.4-float-threshold-spreading-spec-rev3.3.md) | **REVIEWED** — focused consistency check PASS with one minor editorial note; superseded as current candidate by Rev 3.4; retained byte-for-byte. Public-file SHA-256: `537715aa92a41a8abc60fdb9fb3bf79f487477c40ac95946435195b177ac105a`; archived local original SHA-256: `1094c34813445537d8f1144660537f14a1e1369c97207d6f1c4bd69498f2d3bf`. |
| Rev 3.3 focused consistency review | [Assessment](assessment/M4.4-rev3.3-focused-consistency-review.md) | **REVIEWED** — PASS with one minor editorial note; not an independent Mistral review. |
| Rev 3.3 review-status addendum | [Assessment](assessment/M4.4-rev3.3-review-status-addendum.md) | **CURRENT STATUS CLARIFICATION** — records completion of the focused review and supersedes stale pending-review lifecycle wording in the immutable specification; no gate or authorization changes. |
| Rev 3.3 editorial remediation report | [Assessment](assessment/M4.4-rev3.3-editorial-remediation-report.md) | **REVIEWED** — records F-01–F-03 changes and preservation claims. Public-file SHA-256: `c7eba4367232199c526e2410441029ce19b8c9f2ba7008cf3ad073359c7b4873`; archived local original SHA-256: `82a74be241c963b3a2a1c85990f919cb138197a1bbcd572df3a8a3ad7e0ba6c5`. |
| Prior M4.4 specification | [Rev 3.2](M4.4-float-threshold-spreading-spec-rev3.2.md) | **SUPERSEDED** as current candidate; retained byte-for-byte for provenance. Archived local original (private workbench) SHA-256: `b9b04b6fa5339e81dcad58edc3155f8510098fdae41b029a89414b20f214d274`; public tracked blob at current HEAD (`c5beaaae51df8202c90b4ec71bcfbad8fcd3708c`) SHA-256: `e91eeb853a82803756aedcfa26cc832c9914e592254ee237af03822bc96ebf1a`. These two hashes label two distinct preserved artifacts (a pre-existing provenance discrepancy, Rev 3.4 review finding L-1), not two hashes of one file; neither artifact or hash is replaced. |
| Rev 3.2 independent Mistral review | [Evidence](evidence/m4.4/M4.4-rev3.2-independent-review.md) | **REVIEWED — PASS WITH FINDINGS**; applies to Rev 3.2 only, not Rev 3.3. SHA-256: `d77b9ae42eaa1d4cf78937820fbce67f237a332b7b3392410e3f7d379a04a943`. |
| OD-1 / OD-2 owner-decision record | [Assessment](assessment/M4.4-OD1-OD2-owner-decision.md) | **OWNER DECISIONS RECORDED** — OD-1 conditional approval and OD-2 approval with preservation conditions; OD-4 remains withheld. SHA-256: `ff80a84233f0088b70ca0d7c4a3bb2a2770a825f440832af495e76f4708304a3`. |
| D1/D2/D3/provenance owner-decision (30 Nov 2026) | [Assessment](assessment/M4.4-WP2-D1-D2-D3-provenance-owner-decision-2026-11-30.md) | **OWNER DECISIONS RECORDED 30 NOV 2026** — D1 ACCEPTED, D2 ACCEPTED, D3 EVIDENCE ACCEPTED without prior authorization, missing-proposal gap ACCEPTED; acceptance of evidence is not implementation authorization; OD-1 conditions 4–7, OD-2 condition 6, OD-3, Gate 10 open; OD-4 withheld; M4.4 NOT AUTHORIZED. SHA-256: `fc3b3090ad7b3d146dcbe3502c91b909e9ca8becd2022c0ef44c3967a874ffcb`. |
| WP2 completion-report addendum (30 Nov 2026) | [Assessment](assessment/M4.4-WP2-completion-report-addendum-2026-11-30.md) | **CORRECTION RECORD** — corrects inaccurate D3 authorization claim; original preserved byte-for-byte; distinguishes authorized/executed/accepted/limitations; no gate closed; no authorization granted. SHA-256: `d0f481f5ec6b7936868760977164ff618089e70a63dfc13312f63c396e5e2b73`. |
| WP1 evidence reconciliation report | [Assessment](assessment/M4.4-WP1-evidence-reconciliation.md) | **RECONCILIATION RECORD — DOCUMENTATION ONLY** — reconciles the accepted WP2 full-domain exhaustive evidence (private workbench `f1d43a892daee0448ea116f6b487ad9ba3a36aa1`, branch `archive/wp2-m44-2026-11-30`; report SHA-256 `8bcb9a9e84edd77a58b781ef5e46b84df867bd0d2712fe0330cad77dd6858047`) against Rev 3.6 §7.5.2/§7.5.3 and the evidence work plan. Concludes the full-domain recovery invariant and the D1/D2 cap are supported as accepted evidence with recorded limitations (reference-platform-only; re-implementation, not instrumentation; A1–A6 conditional), that no third exhaustive run is needed absent a demonstrated defect, and that OD-1 conditions 4–7, OD-2 condition 6, OD-3, Gate 10, and OD-4 remain open. No gate closed; no authorization granted. SHA-256: `5643a96eecce55195b2955042bd933169fb4b28fe181d661bb03c3fe3075c719`. |
| WP0 implementation-baseline owner decision (1 Dec 2026) | [Assessment](assessment/M4.4-WP0-implementation-baseline-owner-decision-2026-12-01.md) | **OWNER APPROVED — BASELINE SELECTION ONLY** — WP0 PASS WITH FINDINGS; approves implementation baseline `8e8ca4941011c06d793f013ac8fd95a74f6cb2a4`, anchored to accepted M4.3 commit `ab3b64471d35322a8340581f8f843b502241bc8a` (identical full-tree hash `7da58ed300a79cc4010345ba80a86bae6d5f14a6`). Does not authorize implementation, close gates, or grant OD-4. |
| OD-4 implementation authorization request | [Assessment](assessment/M4.4-OD4-authorization-request.md) | **DRAFT — OWNER DECISION REQUEST; NOT AUTHORIZED** — proposes a bounded M4.4 WP3–WP7 scope, exclusions, and stop rules. WP0 is PASS WITH FINDINGS and baseline `8e8ca4941011c06d793f013ac8fd95a74f6cb2a4` is owner-approved; remaining provenance findings are retained. A separate explicit OD-4 decision is still required; this request does not authorize implementation. OD-4 was subsequently granted 1 Dec 2026 by explicit owner statement in the project conversation (bounded by PR #18 + Rev 3.6); see STATUS.md and the implementation report. |
| M4.4 threshold-spreading implementation report | [Assessment](assessment/M4.4-threshold-spreading-implementation-report.md) | **IMPLEMENTATION EVIDENCE — NOT ACCEPTANCE** — authorized kernel + WP4a/WP3/WP5 executed from `main @ 95c79de` (rust identical to `8e8ca49`); as implemented focused 340/7/10, Tier-A 718/0/12 GREEN (`N_new` = 27); WP4b BLOCKED on corpus-identity; Gate 10 OUTSTANDING; owner acceptance PENDING. Dated correction addendum (1 Dec 2026) appended; original text preserved byte-for-byte: corrects the §2 working-tree scope (`docs/fpe/STATUS.md`, `INDEX.md`, `README.md` also modified by later docs-only edits) and the `constants.rs` path (`rust/src/aac_enc/fpe/constants.rs`). **Addendum 2 (1 Dec 2026) REGISTERED — Gate 10 remediation, TEST-ONLY** — 7 tests added and 5 rewritten in `m4_4_threshold_spreading.rs`, plus `EnergyAudit::compare_ld` visibility (`fn` → `pub(super) fn`) and a doc comment in `audit.rs` (comparison, `LdClass` gate, tolerance and recording unchanged); no production, CI, tolerance, gate, pin or quarantine change; addresses B-1 and H-1…H-7; the review's four mutations M1–M4 now fail 5/5/3/3 tests (previously 3 counter-only failures, 0, 0, 0); re-executed suite 34 tests, focused 347/7/10 (the same 7 pre-existing pins), Tier-A 725/0/12 GREEN (12 ignored, 22 CI skips), m4_3 16/16, production_baseline 2/2. Closes no gate: Gate 3/Gate 5 now have executing evidence but closure is an owner disposition, Gate 4 condition 4 (WP4b) remains BLOCKED, Gate 10 remains OUTSTANDING, owner acceptance PENDING. The owner has **accepted the Addendum 2 remediation evidence**; that acceptance is not gate closure and not M4.4 acceptance. |
| M4.4 Gate 10 independent review (1 Dec 2026) | [Assessment](assessment/M4.4-Gate10-independent-review-mistral-vibe-2026-12-01.md) | **REVIEWED — INDEPENDENT AI MODEL REVIEW; NOT HUMAN OR ORGANIZATIONAL APPROVAL; NOT OWNER ACCEPTANCE** — reviews `main @ 56ae513` (diff `95c79de..56ae513`) against Rev 3.6 §§4.1–4.2, 7.5, 8–11. **Verdict: production kernel PASS WITH FINDINGS** (faithful Q31 traversal, direction conventions, no in-kernel rounding, single §7 boundary per band, `[f64; 64]` correctly sized for `active ≤ 51`, inactive tail exact; no unauthorized change; OD-2 six conditions verified verbatim). **Evidence bundle: NOT READY FOR ACCEPTANCE** — 1 BLOCKER (dispatch D4 assertion vacuous; Gate 5 cannot close), 7 HIGH (mirror characterization measured max |Δ| = 0 and far below the §8.3 matrix; no mirror-level numerical assertion; suite insensitive to a `mask_hi`/`mask_lo` call-site swap — 27/27 still green; OD-1 probes do not constrain `audit.rs` — pass with the diff reverted or the boundary operator flipped; D2/D5/D6 absent; §5.3/§5.4 and Gate 3 realized maxima missing; misleading K6/K8 docstrings), 6 MEDIUM, 6 LOW, 11 INFO. Reproduced execution: M4.4 27/27, focused 340/7/10, Tier-A 718/0/12, m4_3 16/16, baseline `95c79de` 320/7/3 (same 7 pre-existing pins); D1/D2 anchors and cap independently reproduced. Closes no gate; does not accept, authorize, or authorize remediation. |
| WP4b corpus-identity proposal (1 Dec 2026) | [Assessment](assessment/M4.4-WP4b-corpus-identity-proposal.md) | **DRAFT — OWNER DECISION REQUIRED** — draft committed-fixture inventory, per-file manifest (4 WAVs + consumed cfg snapshots, SHA-256), generator/source hashes, and exact test-input record for the two WP4b corpus audits, prepared per OD-4 request §4.B; carries the open WP0 finding #2 hash-semantics decision for procedural PCM. Does not close WP4b, OD-1 condition 4, or Gate 4; no rerun executed; no authorization granted or changed. **Owner sign-off items S1–S5 (§5) remain PENDING**; OD-1 condition 4 and Gate 4 stay BLOCKED until that sign-off and the executed rerun evidence exist. SHA-256: `8efb68f0f2de0ee2338f7558251d3fcc1ada22368c6b15880de3aa170c61624e`. |
| WP4b corpus-identity owner decision (1 Dec 2026) | [Assessment](assessment/M4.4-WP4b-corpus-identity-owner-decision-2026-12-01.md) | **OWNER DECIDED — S1–S5 SIGNED OFF** — owner statement in the project conversation, 1 Dec 2026 (same authority mechanism as OD-4). S1 ACCEPTED (§2.4/§3.1–§3.2 inventory + per-file manifest, WAV/config SHA-256 canonical; `m8-music-eroica` provenance limitations accepted as recorded); S2 ACCEPTED (§3.3–§3.4 generator/source hashes incl. working-tree/HEAD distinction); S3 ACCEPTED (§2 exact test-input record); S4 **OPTION (a)** — procedural-fixture identity = §3.4 generator/source hashes + §4.1 resynthesis anchoring, PCM identified as generated, no PCM-content hash canonical, four-ring-case anchoring and R-12 `fpe-*` oracle gap retained as documented limitation/future work, not a WP4b blocker; S5 ACCEPTED — prerequisite satisfied for the two WP4b reruns only, all other gates/findings/authorizations untouched. **Closes no gate by itself**: Gate 4 is evaluated only on the executed rerun evidence; OD-1 condition 4 remains open until those results are recorded and reviewed. Changes no corpus, test, tolerance, gate, pin, CI or production file. SHA-256: `5b6798450d1d9cfec2e01f8764bc13e7d1b933717de287ca2bd51ccc2ff889a5`. |
| WP4b completion report (1 Dec 2026) | [Assessment](assessment/M4.4-WP4b-completion-report-2026-12-01.md) | **EVIDENCE COMPLETE — BOTH RERUNS GREEN; OD-1 CONDITION 4 SATISFIED ON THIS EVIDENCE; GATE 4 CLOSURE SUBJECT TO OWNER REVIEW** — executed at `06193e1` (`rust/` identical to `9dd9e034`) with WP4a active (`audit.rs:652`, `LdClass::Threshold` only) under the [S1–S5 owner decision](assessment/M4.4-WP4b-corpus-identity-owner-decision-2026-12-01.md). `fpe31r1_full_corpus_energy_audit` PASS (2662 frames; `Ld threshold n=237641 fail=0`; widening counters pre-echo 17 / propagated-bound 48 / outside `q31_tol` 17; `threshold max |Δ|=512 LSB, max utilisation=1.000000`; `failures: energy=0 value=0 Ld=0 identity=0 unsupported=0`); `real_music_and_speech` PASS (4 WAVs, 1884 frames, `assert_clean` per fixture). Matches the work-plan WP4 expected result exactly; deterministic across two runs. Manifest: 15/19 recorded hashes reproduce; **F-WP4b-1** three defective hash strings in the proposal (`cfg_48000_112000.txt` 63 chars, `make_fixtures.py` 66 chars, `extract_testdata.py` single-character typo — files byte-identical by git blob, so a documentation defect, not corpus drift; proposal preserved byte-for-byte, not edited); **F-WP4b-2** `audit.rs` hash superseded by the test-only `9dd9e034` visibility + doc-comment change. Closes no gate: Gate 4 awaits owner disposition, Gate 5 and Gate 10 untouched (Gate 10 OUTSTANDING), M4.4 acceptance PENDING. No corpus, test, tolerance, gate, pin, CI or production change. SHA-256: `b8b91dc3d8e97bd82ea2291075db232faec98b3c3ccb8f7ee4a1d8aaaf8fb336`. |
| WP4b corpus-identity correction record (1 Dec 2026) | [Assessment](assessment/M4.4-WP4b-corpus-identity-correction-2026-12-01.md) | **CORRECTION RECORD — DOCUMENTATION ONLY** — corrects, for completion-report findings **F-WP4b-1** and **F-WP4b-2**, the printed hash strings of the [WP4b corpus-identity proposal](assessment/M4.4-WP4b-corpus-identity-proposal.md), which is preserved byte-for-byte (SHA-256 re-verified `8efb68f0f2de0ee2338f7558251d3fcc1ada22368c6b15880de3aa170c61624e`). F-WP4b-1: three SHA-256 strings do not reproduce as printed (`cfg_48000_112000.txt` 63 chars, `make_fixtures.py` 66 chars, `extract_testdata.py` one-character typo at position 58); the corrected recomputed SHA-256 values are printed, and each file is verified byte-identical to the proposal baseline across `main @ 95c79de` / `56ae513` / HEAD `ce64676` by git blob identity and size — a documentation defect in the printed strings only, **not** corpus drift; the S1–S5 owner decision stands with the corrected strings. F-WP4b-2: the proposal's `audit.rs` hash is correct for `56ae513` and is superseded by the test-only `9dd9e034` change (doc comment plus `fn` → `pub(super) fn`; comparison, `LdClass` gate, tolerance and recording unchanged); the current `audit.rs` SHA-256 is recorded. Closes no gate: Gate 4, Gate 5, and Gate 10 await owner disposition; M4.4 owner acceptance PENDING. No corpus, test, tolerance, gate, pin, CI or production change. SHA-256: `8e90d0ab622b98085b93476c7e980896fe78be190be29f85bb5317de9bf92fc8`. |
| M4.4 evidence work plan | [Assessment](assessment/M4.4-evidence-work-plan.md) | **PROPOSED — PLANNING ONLY**; decomposes WP0–WP9, dependencies, deliverables, and stop conditions. Rev 3.6 alignment note added (documentation-only): D1/D2 are the current numerical criteria, the ≤2 ULP wording is historical, and existing full-domain evidence is to be evaluated for reuse rather than automatically repeated; WP3–WP9 unchanged. Does not close gates or authorize implementation; OD-4 remains withheld. |
| Rev 3.2 whole-document consistency audit | [Assessment](assessment/M4.4-rev3.2-consistency-audit.md) | Historical consistency evidence; no production code/tests executed. SHA-256: `25c08c8998f193038db0878701d442f35451049f172c9faba6a86415d9f1d8e2`. |
| Rev 3.2 remediation report | [Assessment](assessment/M4.4-rev3.2-remediation-report.md) | Historical change/provenance record. SHA-256: `a6f35f3dea9f6f6e143318a74b5fc169d3b5f34e80314f7c20bdd6a68fdf486a`. |
| Rev 3.2 contradiction closure matrix | [Assessment](assessment/M4.4-rev3.2-contradiction-closure-matrix.md) | Historical C1–C4/A1–A4 closure record; not owner acceptance. SHA-256: `2438dba0ac310cb9e304f529ab883d17441eb37b0fa75087173fb24860a1232e`. |

**Registration baseline (Rev 3.6 / PR #16):** the M4.4 candidate/evidence registration was merged in PR #11 at `8c3aaab346ce8dd98963e42e5a858a64dfc1cbd1`. Rev 3.4 was registered in PR #15 at `3e0c0d06eb19b020c19e0f708c5c7084154b6182`; PR #16 is based on that public baseline. PR #16 merged at `7c705d1796b7530433cde74b94fa513d18b1d9fc`, registering Rev 3.6. Rev 3.4 remains preserved byte-for-byte as the predecessor. The Rev 3.2/3.3 analytical and review records retain their
historical baseline `8e8ca4941011c06d793f013ac8fd95a74f6cb2a4`; this is
provenance for those earlier activities, not the current repository HEAD.

**Authorization boundary:** Q31 remains the production default; M4.3 remains
the last accepted milestone; M4.4 implementation was authorized by OD-4
(granted 1 Dec 2026, bounded by PR #18 + Rev 3.6) and is now IMPLEMENTATION
COMPLETE pending Gate 10 and owner acceptance; M4.4 acceptance remains
PENDING and requires a separate explicit owner decision.
M4.5 and later remain outside the authorized scope.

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
