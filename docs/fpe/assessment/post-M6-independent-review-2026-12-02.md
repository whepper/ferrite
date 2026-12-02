# Post-M6 Independent Review — M4.5 / M5 / M6 (2026-12-02)

**Document type:** independent review record — registered evidence, **not owner acceptance**
**Reviewer:** Muse 1.3 (`muse-spark-1.3-contributor`, via OpenCode), read-only
**Review date:** 2026-12-02 · **Registered:** 2026-12-02 under OD-9
**Verdicts:** **M4.5 ACCEPT · M5 ACCEPT · M6 ACCEPT WITH OBSERVATIONS**
**Verbatim source:** OpenCode session `ses_dc91f6582ffecSvCW7umTNyYti`, message
`msg_2372b82eb001xiaKLW8BEtYRgX`. The reviewer's text is reproduced **byte-for-byte** below the
header notes: 18,570 bytes, SHA-256 `ffbff2f920160d5eb12f3137a8eb41365a563cd65add23e383979a83657690b4`.

## Header notes (added on registration; not part of the reviewer's text)

**NIT-1 clarification — closed.** The review was tasked against a revision cited as `14f1121`,
which did not exist in the local repository at review time, so the reviewer correctly recorded
NIT-1 and reviewed at the actual HEAD `63cd6a5`. The absence was a **stale local `main` ref**, not a
missing change: `14f1121` is the **`origin/main` squash-merge of PR #32**, and its tree is
**identical** to `63cd6a5` — both `fc25930815a67b1edb7394303a152af18779f27c`. Every M6 finding in
this review therefore applies unchanged to `14f1121`. NIT-1 is closed by this clarification; no
review finding, verdict or conclusion is affected, and the reviewer's note is preserved verbatim.

**Disposition of the accepted findings (OD-9, 2026-12-02).**

- **MAJOR-1 — dispositioned.** The 18 `mech` strings (9 value + 9 threshold-Ld) in
  `rust/src/aac_enc/fpe/tests/audit.rs` are corrected to the audited T values (**4798, 7349, 36**)
  with the flip arithmetic recomputed on them, each **pre-correction string retained verbatim** in
  an adjacent comment, and the **compound** mechanism stated: these rows are
  **M5-floor(input) + M6-flip(output)** divergences, not identical-input M6 flips. The report's
  "identical input and holder state … every classified row" claim is corrected by the dated
  [addendum](M6-preecho-state-implementation-report-addendum-2026-12-02.md).
- **OBSERVATION-1 — dispositioned.** [STATUS.md](../STATUS.md) gains a retrospective disposition
  ledger numbering the previously unnumbered grants (**OD-5a**, **OD-6a**) and this remediation
  (**OD-9**), with a going-forward rule that every disposition is numbered at the time it is
  recorded.
- **OBSERVATION-2 — dispositioned.** The frame-sweep matrix in
  `rust/src/aac_enc/fpe/tests/m6_preecho_state.rs` now pins `max_round_delta <= 2` with the
  recorded realized value (2 over 960 cases) in the assertion message; the pre-remediation form is
  retained in a comment.
- **OBSERVATION-3** records an analysis of overflow semantics on a path shown to be unreachable; it
  requires no change and is recorded for a future range-widening. **NIT-1** is closed above.

**Placement decision.** This record is registered **in the repository** under OD-9 by **explicit
owner direction** (2026-12-02), superseding the workbench-fallback instruction in the original
review tasking: the review is the acceptance evidence of record for three milestones, so it is kept
in-repo and made tamper-evident by the INDEX SHA-256 rather than parked as working material. A
workbench mirror may be added later from the identical bytes; the SHA-256 above makes any such copy
verifiable.

**Scope.** This record is independent-review evidence only: it is not owner acceptance, closes no
gate, and authorizes nothing. Q31 remains the production default.

---

**The reviewer's text follows verbatim.**

# Ferrite FPE M4.5 / M5 / M6 — Independent Review

**Reviewer role:** independent (did not write the code). Read-only against `~/Documents/VSCode/fdk-aac/fdk-aac` at `main @ 63cd6a5`. No edits, commits, or pushes in the ferrite repo (verified `git status --short` clean apart from pre-existing untracked `.DS_Store`/WP1-WP2 files; `cargo test` only wrote `target/`, which is git-ignored). The private workbench `whepper/ferrite-fpe-workbench` is not checked out locally (`~/Documents/ferrite` is empty; no `*workbench*` dir found), so per the tasking the full document is output here instead of being pushed.

**Baselines reviewed:**
- M4.5: `9012740` (spread-energy swap) — `rust/src/aac_enc/fpe/thresholds.rs`, `m4_5_spread_energy.rs`, `M4.5-spread-energy-implementation-report.md`.
- M5: `8da5278` (PCM-floor swap) + `1367b0b` (remediation) — `apply_pcm_floor_f`, `m5_pcm_floor.rs`, `M5-pcm-floor-implementation-report.md`, `M5-OD6-request-falsification-addendum-2026-12-01.md`.
- M6: `7ddaf63` (pre-echo swap) + `63cd6a5` (OD-8 remediation) — `FpePreEchoState`, `preecho_control_f`, `m6_preecho_state.rs`, `M6-preecho-state-implementation-report-2026-12-02.md`, `M6-OD7-request-wiring-interpretation-addendum-2026-12-02.md`.

Note: the tasking cites “M6 main commit 14f1121”. That revision does not exist in the repo (`fatal: ambiguous argument '14f1121'`). The actual M6 main commits are `7ddaf63` + `63cd6a5` (HEAD). All M6 findings below are against HEAD `63cd6a5`.

**References used:** `docs/fpe/05-floating-point-translation-spec.md` §§6.3–6.5, 7; Q31 kernels `rust/src/aac_enc/thresholds.rs:137-246`, `rust/src/aac_enc/psy.rs:1256-1291`, `rust/src/aac_enc/q31.rs:131-224`; float lane `rust/src/aac_enc/fpe/thresholds.rs:1-732`, `rust/src/aac_enc/fpe/output.rs:140-154`, `rust/src/aac_enc/sfb.rs:292-304,330-342`; audit `rust/src/aac_enc/fpe/tests/audit.rs`, differential `rust/src/aac_enc/fpe/tests/differential.rs`; OD requests `M5-OD6-…`, `M6-OD7-…`; INDEX/STATUS.

**Method:** line-by-line Q31-vs-float comparison for each kernel (accumulator semantics, sign branches, caps, clamp/floor laws, iteration domains); §7 boundary audit on every path (disabled, LFE, STOP/START, window transitions); lockstep re-read analysis frame-to-frame; hand arithmetic on 12 classified rows (including `got 1 want 114` and `got 27 want 2702`); `git diff --stat` allowlist checks; one read-only `cargo test` rerun of the corpus audit (passed, output quoted below).

---

## Verdicts

- **M4.5 spread energy: ACCEPT.** Kernel law exact, single §7 write holds, no hidden rounding, no desync (stateless), no audit masking, allowlist respected.
- **M5 PCM floor: ACCEPT.** Kernel law exact including `energyShift` caps/branches and full-window zip; falsification addendum correctly diagnoses round-vs-truncate; 12-row classification exact-match with gate active; pins non-vacuous.
- **M6 pre-echo: ACCEPT WITH OBSERVATIONS.** Value kernel and lockstep design are correct and the §7 single-write claim holds on all paths. **However, 18/138 classified rows carry mechanism strings that misstate the threshold by 1 LSB** (see MAJOR-1), contradicting the report’s “verified per row by direct kernel instrumentation on identical input” claim. The gate itself is sound (exact-match, tolerances untouched, 144/144 mutations caught), but the mechanism strings must be corrected before any acceptance bundle claims per-row verification. No kernel BLOCKER found.

---

## Findings

### MAJOR-1 — M6 mechanism strings misstate T by 1 LSB on 9 distinct bands (18/138 rows), contradicting the “identical-input instrumentation” claim

**Files/lines:**
- `rust/src/aac_enc/fpe/tests/audit.rs:293-308` (near-silence f48 b5, 2 value rows), `:310-325` (sine f48 b5, 2 rows), `:328-342` (onset f48 b5, 2 rows), `:361-368` (mixed-pair f48 b5, 1 row), `:432-439,450-457` (speech-clean f430 b36, 2 rows + 2 ch1 duplicates).
- Paired Ld rows: `:463-474` (near-silence), `:476-500` (sine/onset/mixed), `:1170-1187` (f430 b36). Total 9 value + 9 Ld = 18 rows.
- Report claim: `M6-preecho-state-implementation-report-2026-12-02.md:307-309,335-341` (“verified per row by direct kernel instrumentation … replayed on the identical input and holder state, and every row below is a DIRECT divergence”).

**Evidence:**
Parsed the 19 value rows mechanically: 9 have `mech keep T != want` (script below). Examples:
- near-silence: `got 4736 want 4798` but mech says `stores 37*2^7=4736; Q31 … keeps T=4799` and `4799/2^7=37.49`. Actual want is 4798, not 4799.
- sine/onset/mixed: `got 7296 want 7349` but mech says `keeps T=7350`, `7350/2^7=57.42`. Actual want 7349.
- f430 b36: `got 0 want 36` but mech says `keeps T=37`, `37/2^7=0.29`. Actual want 36.

Reproduction (read-only, ran in place):
```
python3 -c "
import re
text=open('/Users/jeroen/Documents/VSCode/fdk-aac/fdk-aac/rust/src/aac_enc/fpe/tests/audit.rs').read()
pat=re.compile(r'KnownM6ValueDivergence\s*\{\s*tag:\s*\"([^\"]+)\".*?index:\s*(\d+).*?got:\s*(\d+).*?want:\s*(\d+).*?mech:\s*\"([^\"]+)\"', re.DOTALL)
for tag,i,got,want,mech in pat.findall(text):
    import re as R
    keep=R.search(r'keeps\s+T\s*=\s*(\d+)',mech)
    if keep and int(keep.group(1))!=int(want):
        print(f'MISMATCH {tag} b{i}: got={got} want={want} mech_keep={keep.group(1)}')
"
# output (9 value rows):
# MISMATCH fpe-near-silence-ramp-stereo f48 ch0 b5: got=4736 want=4798 mech_keep=4799
# MISMATCH sine-stereo f48 ch0 b5: got=7296 want=7349 mech_keep=7350
# ... (same for ch1, onset ch0/ch1, mixed ch0, f430 b36 ch0/ch1)
```
Same script on `KnownM6LdDivergence` gives 9/119 Ld mismatches with identical T offsets. Live `cargo test` output confirms the audited values (e.g. `VALUE speech-clean-stereo f430 ch0 threshold[36]: got 0 want 36 … keeps T = 37`).

**Hand arithmetic (flip law itself holds for either T, but the cited T is wrong):**
- `4799/128=37.492>37`, `4799>>7=37` → 4736; but `4798/128=37.484>37`, `4798>>7=37` → also 4736. Either T flips; the audited Q31 input is 4798, not 4799.
- `7350/128=57.422>57`, `7350>>7=57` → 7296; `7349/128=57.414>57`, `7349>>7=57` → also 7296. Audited want is 7349.
- `37/128=0.289>0` vs `36/128=0.281>0`: both flip to 0 with floor `round(37*328/32768)=0` / `round(36*328/32768)=0`. Audited want is 36.
- Correct rows for contrast: pow2 `4932/128=38.531>38`, `4932>>7=38` → 4864 vs 4932 (matches); f163 b33 `114/128=0.891>0`, `114>>7=0` → 0 then floor `round(114*328/32768)=round(1.141)=1` vs 114 (matches, Δ113); scaling-18 `2702/524288=0.00515>0`, `2702>>19=0` → 0 then floor `round(2702*328/32768)=round(27.046)=27` vs 2702 (matches, Δ2675).

**Argument:** The flip conclusion survives (both candidate T values flip), but the report’s stronger claim — every row verified by replaying *identical* input and state — is false for these 18 rows: no identical-input replay can yield both the cited T and the audited `want` simultaneously (Q31 keeps T, so identical-input Q31 output would be the cited T, not `want`). The production divergence is therefore M5-floor (±1) *plus* M6 flip, not pure M6 on identical inputs. This does not hide a kernel defect and does not break the exact-match gate, but the evidence overstates verification. Fix: correct the 18 `mech` strings to the audited T values (4798, 7349, 36) and amend report §10 to state the M5-floor ±1 pre-existing input difference (holder `prev`/post-floor lane within the documented M5 image) instead of claiming identical inputs throughout.

### OBSERVATION-1 — M4.5/M5 remediations rest on unnumbered conversation dispositions, not OD-5..OD-8

**Files:** `docs/fpe/STATUS.md:26-27,32-34`, `docs/fpe/INDEX.md:132-133,152-154`, `M4.5-…-report.md:80-86`, `M5-…-report.md:283-288`.

M4.5’s two test-only scope extensions (m4_3 matrix re-characterisation, `g1_maximum_rows` re-record) and M5’s 13-test + monitor + audit remediation were authorised by “owner delegated/disposition in the project conversation” recorded per the OD-4 precedent — not by a numbered OD-5..OD-8 grant. M6 remediation is OD-8 (numbered). As an independent reviewer I cannot verify conversation grants from the repo alone; I verified only that (a) production diffs stay within the one-file allowlists (see `git diff --stat` below), (b) tolerances/pins/skip-lists are untouched except as recorded, and (c) old values are retained verbatim. Recommend numbered ODs (or OD-8-style addenda) for any future test/pin/monitor remediation so the OD-5..OD-8 boundary is self-contained in-repo. No unauthorised production change found:

- `9012740`: production `fpe/thresholds.rs` only (+ tests/docs).
- `8da5278`: production `fpe/thresholds.rs` only (+ new suite/docs).
- `1367b0b`: tests + `ci-baseline-monitor.sh` + `audit.rs`/`differential.rs` only.
- `7ddaf63`: production `fpe/thresholds.rs` only (+ new suite/docs).
- `63cd6a5`: tests + monitor + docs only. `q31_tol`/`tol_ld` untouched (only additive exact-match branches).

### OBSERVATION-2 — M6 characterisation matrix pins the boundary case but not the realised maxima

**File:** `rust/src/aac_enc/fpe/tests/m6_preecho_state.rs:1068-1221` (esp. `:1202-1220`).

The frame-sweep matrix (960 cases) records `max_round_delta`, `flip_cases`, `max_flip_delta` and prints them, but asserts only `cases_run>500`, full `coverage`, and existence of a Δ+1 boundary pin. A future change raising round delta 2→5 would not fail this test (the per-band `d<=2` assert lives in the standalone `m6_clamp_law…` sweep `:666-700` and `m6_memorization…`, which do gate it — so coverage exists, just split across tests). Not vacuous (a Q31-delegation revert yields zero divergence → `boundary_pin.expect` fails via B-1), and mutation checks (144/144) confirm the pins trip on ±1. Recommend pinning `max_round_delta==2` (or ≤2 with recorded value) in the matrix itself before acceptance, for the same H-1 reasons M5 pinned `max|Δ|=1`.

### OBSERVATION-3 — Overflow semantics (Q31 wrap vs FPE saturate) analysed unreachable on the enabled path

**Files:** `rust/src/aac_enc/thresholds.rs:227,236-240`, `rust/src/aac_enc/fpe/thresholds.rs:416,427-440`.

- `>` branch: `MAX_INCREASE.wrapping_mul(shift_int(p,-scaling))` with `scaling≥2` (since `m>prev_scale` ⇒ diff≥1 ⇒ scaling≥2); `shift≤MAX/4`, `*2` cannot wrap. FPE `2.0*prev_f*2^-scaling` exact (pow2). No divergence beyond the documented ≤+2 LSB.
- `else` branch shift `shift_int(cap,scaling+1)` wraps on overflow while FPE `cap_f*2^(scaling+1)` saturates via `fraction_to_stored`. Branch-taken requires `T/2^(scaling+1)>cap`, i.e. `cap<T/2^(scaling+1)≤MAX/2^(scaling+1)`, so `cap*2^(scaling+1)≤MAX` — no overflow when taken; when not taken no shift executes. Large `scaling` (up to 41 from the proven `m∈[-3,17]` range) with large `cap` never takes the branch. Corpus confirms: only scalings 6 and 18 occur; tests pass. No code change needed; recording here so a future range-widening re-opens the `clip_cap_f` guard argument explicitly.

### NIT-1 — Tasking commit reference `14f1121` does not exist

`git -C … show 14f1121` → `unknown revision`. Reviewed M6 at the actual main HEAD `63cd6a5` (`7ddaf63` + `63cd6a5`). Suggest correcting the tasking record.

---

## Detailed verification notes (summary of line-by-line checks)

**Q1 — Kernel laws:**
- *Spread (M4.5, spec §6.4:300-302):* Q31 `psy.rs:1288-1289` (`copy + spreading_max(active,spr_lo,spr_hi)`) vs FPE `fpe/thresholds.rs:612-621` (`S_f=E_f` exact image, `spreading_max_f(active,spr_lo_f,spr_hi_f)`, single boundary). Factor order verified against `sfb.rs:457-464` (`mask_factors_spr()->(hi,lo)` destructured as `(spr_hi_f,spr_lo_f)` then passed `(lo,hi)` — matches Q31 `(spr_hi,spr_lo)` → `(lo,hi)`). Traversal identical to `thresholds.rs:149-161` with `f64` products; no in-kernel rounding; tail beyond `active` untouched in both (vectors sized `active`, `advance_thresholds` loops `..active`). FPE≥Q31 holds (round≥floor, non-negative). No defect.
- *PCM floor (M5, spec §6.4:293-298):* `apply_pcm_floor_f:301-318` reproduces `thresholds.rs:167-180` exactly: `es+=16`, `es≥0→min(31,es), floor=pcm_f·2^-es` / `else min(31,-es), floor=pcm_f·2^+es` via exact `2f64.powi`; `max(T_f/16, floor)` with `/16` exact; full-slice zip (lengths: `thr` len `active ≤ cnt == pcm len`, so zip covers exactly `active` — matches Q31). Floor source `pcm_quant()` is `pcm_q31/2^31` exact (`sfb.rs:301-304`). Stored-image +1 law confirmed: `22135176/2^16=337.756→338 vs 337`; `st mod16≥8→round(st/16)=(st>>4)+1`. The falsification addendum’s diagnosis (f64 scaling exact, stored image rounds where Q31 truncates) is correct.
- *Pre-echo (M6, spec §6.5:312-328):* `FpePreEchoState:336-465` mirrors `PreEchoState:184-267` field-for-field (`new` pcm image +51 sizing +`prev_scale=8`/`enabled=true`; `reset_for_transition` MAX/0/false; disabled memorize-only; `>` branch `scaling=2(m-prev_scale)`, `cap=2·prev·2^-scaling`, `floor=T·MIN_REMAINING`, memorize pre-clamp, `max(min(tmp,cap),floor)`; `else` branch `scaling=2(prev_scale-m)`, `cap=prev`, memorize, `if T·2^-(scaling+1)>cap {T=cap·2^(scaling+1)}`, `max(T,floor)`; `prev_scale=m`). `preecho_control_f:482-493` runs the float kernel on the value lane and advances the Q31 holder on a pre-clamp snapshot via the identical `control` call. Memorise/clamp/floor order preserved; `2f64.powi` alignments exact; `fmult_sgl`/`shift_int` truncation vs round correctly characterised as ≤+2 LSB plus exact-vs-truncated branch flips. Init images byte-match across all 12 rates (test `m6_init_image…:334-379`).

**Q2 — §7 single-write:** `fraction_to_stored` (`output.rs:140-154`) is the sole rounding point per kernel (`round(v·2^31)`, clamp, release-active finite assert). `from_stored` (`fpe/thresholds.rs:367-377`) is lossless (every `i32` exact in `f64`, `/2^31` exact pow2). `stored_pre` clone and holder `control` on the snapshot introduce no float rounding on the value lane; the snapshot’s clamped output is discarded. Disabled path does no boundary write (memorize only, both engines); LFE skips the block entirely (counter asserts 0 in `m6_lfe_skip…:776-825`); STOP-before/START-after operate on the holder before/after `from_stored`, so the float temp always reads post-reset state; `FpePreEchoState::reset_for_transition` is dead in production (`allow(dead_code)`, only holder resets in the mirror) — correct, no hidden rounding. Spread/PCM lanes write `..active` only, matching Q31 vector sizes.

**Q3 — Lockstep:** holder persists (`FpeChannel.preecho: Q31`, `fpe/mod.rs:87`; read out in `psy::finish_channel:1461-1463` via `assemble_channel:748-768`); float temp is per-window (`from_stored` each `preecho_control_f` call). Both memorize the same pre-clamp stored values (float exact image vs integer copy), both set `prev_scale=m`, `enabled` unchanged by `control` (outer `set_enabled(true)`/resets act on the holder only). Tail beyond `active` untouched in both; `active` changes (long/short/LFE) affect both identically since temp is re-created from the holder each window. Multi-window short frames (8×) evolve identically window-by-window. `m6_memorization_across_frames_mirror_state_exact:932-994` asserts holder `prev` within the M5 image (±1, the memorised post-floor input difference), `prev_scale`/`enabled` exact — consistent with the design. No desync path found.

**Q4 — 12 hand-checked rows** (10 required; all using recorded `mech` strings plus audit `got/want/tol`):
1. near-silence f48 b5: `4799/128=37.49>37` vs `4799>>7=37` → 4736 (mech T=4799, want 4798 — mismatch, see MAJOR-1).
2. sine f48 b5: `7350/128=57.42>57` → 7296 (mech 7350, want 7349 — mismatch).
3. onset f48 b5: same as (2) — mismatch.
4. pow2 f48 b5: `4932/128=38.53>38` → 4864 vs 4932 — match.
5. mixed-pair f48 b5: same as (2), single ch0 value row — mismatch.
6. speech f163 b33: `114/128=0.89>0` → 0, floor `round(114·328/32768)=1` vs 114, tol 32.228 — match (large Δ113).
7. speech f163 b34: `39/128=0.30>0` → 0, floor 0 vs 39 — match.
8. speech f197 b35: `51/128=0.40>0` → 0, floor `round(0.510)=1` vs 51 — match.
9. speech f430 b35: `92/128=0.72>0` → 0, floor 1 vs 92 — match.
10. speech f430 b36: mech `37/128=0.29>0` → 0 vs mech-keep 37, but want 36 — mismatch.
11. stepdown f25 b32 (scaling 18): `2702/524288=0.0052>0`, `2702>>19=0` → 0, floor `round(27.046)=27` vs 2702, tol 37.404 — match (large Δ2675, value gate correctly unevaluated on the zero-element path since threshold comparison is skipped after the early `zero_element` return while threshold-Ld before it is still compared).
12. M5 falsification: `22135176/65536=337.756→round 338 vs >>16=337` — match.

All 100 scaling-18 Ld rows (`27 vs 2702`) and the 10 zero-`prev` scaling-6 rows verify exactly as written; only the 9 non-zero-`prev` scaling-6 bands + f430-b36 (value + paired Ld) carry the 1-LSB T overstatement.

**Q5 — Classifications/pins:** M5 12 rows (6 value + 6 Ld) and M6 138 rows (19 + 119) are exact-match only (`audit.rs:209-225,1189-1209`), `q31_tol`/`tol_ld` computed/recorded/applied unchanged, gate fails any other row (`assert_clean` green in the rerun above). `threshold_q31_failures` counter excludes exact matches but reports them via `known_divergences` — reporting only, no gate weakening. Per-stream `assert_known_divergences` counts pinned (e.g. `differential.rs:307-325`: M5==4, M6==138, total==142 with the old `==12` retained verbatim in comments); perturbing any `got`/`e_got` or monitor left value breaks exact-match → test/monitor fails (reported 14/14 and 144/144 mutation catches; rerun confirms `known M6 divergence` lines list every row). Not vacuous. The 8 M5 rows returning within `q31_tol` under the M6 law (leaving 4 `speech-pauses f252` rows) is plausible given pre-echo re-targeting; the census re-record is explicit.

**Q6 — Process:** covered in OBSERVATION-1; no production/tolerance/skip-list changes outside the recorded dispositions; monitor re-records (`156→152`, `3128→3138×3`, `3128→3162+f_hash`, `1328→1330`) follow the PR-#23 pattern with pinned rights untouched and history retained.

---

## Reproduction commands (all read-only)

```sh
git -C ~/Documents/VSCode/fdk-aac/fdk-aac status --short
git -C ~/Documents/VSCode/fdk-aac/fdk-aac log --oneline -8
git -C ~/Documents/VSCode/fdk-aac/fdk-aac diff --stat 9012740^..9012740 8da5278^..8da5278 1367b0b^..1367b0b 7ddaf63^..7ddaf63 63cd6a5^..63cd6a5
cd ~/Documents/VSCode/fdk-aac/fdk-aac/rust && cargo test --locked --lib aac_enc::fpe::tests::differential::fpe31r1_full_corpus_energy_audit -- --nocapture
```

---

*End of review. No ferrite files were modified. Workbench checkout absent, so the full document is delivered here per the tasking.*
