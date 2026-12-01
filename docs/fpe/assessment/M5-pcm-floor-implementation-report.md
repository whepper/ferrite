# FPE M5 — Float PCM Floor: Implementation Report

**Task:** FPE-5.1 (M5, PCM-floor call site).
**Date:** 1 December 2026.
**Implementation starting point:** `main @ dbf516c107dc8b5c2bec6d11604f183f12dcca0a`
(PR #27 merge — the registered [OD-6 authorization request](M5-OD6-authorization-request-2026-12-01.md),
verified merged via `gh pr list`; PR #27 merge commit is an ancestor of
`origin/main`). Branch `feat/fpe-m5-pcm-floor` created from that commit.
**Authorization:** OD-6 granted by explicit owner statement in the project
conversation on 1 December 2026 (single-word grant; same authority mechanism
as OD-4, OD-5 and S1–S5), treated as authoritative and bounded by the merged
request. Q31 remains the production default; the authorization covers the M5
PCM-floor call-site swap only, not M4.6/M6+, and not acceptance.
**Status:** IMPLEMENTATION COMPLETE — validation executed per the request §4;
**acceptance and independent review deferred to the post-M6 bundle** per the
owner's direction. No gate is closed; no acceptance is claimed. **The §4.1
count predictions and the §4.2 "stays green" predictions are NOT met — every
discrepancy is recorded as a stop-condition finding in §5 with old and new
values; no test, pin, monitor, signature, or tolerance was edited.**

---

## 1. Task-issuance verification

- **PR #27 merged:** `gh pr list --state all` shows PR #27 "docs(fpe): prepare
  bounded M5 OD-6 PCM-floor authorization request" MERGED 2026-12-01T20:39:16Z,
  merge commit `dbf516c107dc8b5c2bec6d11604f183f12dcca0a`; verified an ancestor
  of `origin/main` (`git merge-base --is-ancestor`); `origin/main` HEAD =
  `dbf516c`. M5 baseline = `main @ dbf516c`.
- **Branch:** `feat/fpe-m5-pcm-floor` at `dbf516c`. Working tree at start:
  only the four untracked WP1/WP2 reports and `.DS_Store` files (untouched
  throughout); stashes `stash@{0}`/`stash@{1}` preserved, never touched.
- **Pristine baseline at start** (pre-change, this branch): focused
  `cargo test --locked --lib aac_enc::fpe::` → **357 / 7 / 10** (the 7 known
  R2.2 pins) — matches the request §4.1 anchor exactly.
- **Predictions recorded as predictions:** focused `(357 + N_new)/7/10`,
  Tier-A `(735 + N_new)/0/12`, `N_new` fixed 10–14 at implementation;
  `#[ignore]` unchanged at 10; CI skips unchanged at 22; M4.4 34/34, M4.5
  10/10, m4_2 4/5, production_baseline 2/2. "Any count discrepancy is a stop
  condition."

## 2. Exact changed files (allowlist check)

Production — exactly one file (the §2.3 allowlist), verified by
`git diff --stat` + line-level diff review (only doc lines, the import, the
`advance_thresholds` doc paragraph, and the single call site were removed):

| File | Change |
|---|---|
| `rust/src/aac_enc/fpe/thresholds.rs` | new `apply_pcm_floor_f` kernel (§3); PCM-floor call-site swap in `advance_thresholds`; `conf.pcm_quant()` binding; `apply_pcm_floor` import removed from the FPE path (replaced by `PCM_QUANT_THR_SCALE`); additive `cfg(test)` hook `PCM_FLOOR_F_CALLS` (`record_pcm_floor_f_call`/`take_pcm_floor_f_calls`) recorded at the call site; module-doc and `advance_thresholds`-doc updates per the M4.4/M4.5 pattern |

Test-only — additive:

| File | Change |
|---|---|
| `rust/src/aac_enc/fpe/tests/m5_pcm_floor.rs` | **new** focused M5 suite (**10 tests**, §6) |
| `rust/src/aac_enc/fpe/tests/mod.rs` | module registration only (`mod m5_pcm_floor;`, one line) |

Untouched as required: the Q31 kernel `thresholds::apply_pcm_floor`,
`shift_int`, `PCM_QUANT_THR_SCALE`, `THR_SHIFTBITS`, `psy.rs`, `sfb.rs`, the
OD-2 quarantine (7 tests, `#[ignore]` count 10, assertions verbatim), the
seven R2.2 pins, the baseline monitor (`.github/scripts/ci-baseline-monitor.sh`,
signatures, 22-rule CI skip list), CI workflows, all tolerances, and the four
untracked WP1/WP2 reports (still untracked, still untouched). No changes
outside the allowlist; the doc deliverables (this report, `STATUS.md`,
`INDEX.md`) are the task's own documentation deliverables.

## 3. The swap

Per the request §2.1/§2.3 and `docs/fpe/05` §6.4/§7: the PCM-floor stage of the
mirror now calls `apply_pcm_floor_f(&mut thr[w], conf.pcm_quant(), &mut energy_shift)`
instead of delegating to Q31 `apply_pcm_floor`. The float kernel:

- **Fraction restart:** each stored post-spreading threshold is read as its
  exact Q31 fraction image (`t as f64 / 2^31`, no rounding) — not re-derived.
- **Accumulator:** `energy_shift` keeps exact integer semantics inside the
  float kernel — `+= PCM_QUANT_THR_SCALE` (16) per window, then
  `es >= 0 → es = min(31, es), floor = pcm_f·2^(−es)`;
  `es < 0 → es = min(31, −es), floor = pcm_f·2^(+es)` — via exact
  `2f64.powi`, as in `clip_cap_f`.
- **Floor law:** `T_f[b] = max(T_f[b]/16.0, pcm_f[b]·2^(∓es))`, the fraction
  `/16.0` keeping the sub-LSB bits the C `>> THR_SHIFTBITS` truncates; a
  single `fraction_to_stored` per band out.
- **Full-window iteration:** the kernel zips the whole `thr` slice against
  the pcm table exactly as the Q31 kernel does (inactive tail included).
- **Floor source:** only the tabulated accessor `SfbConfig::pcm_quant()`
  (`sfb.rs:432`); never recomputed in float; `sfb.rs` untouched.

The Q31 kernel, the Q31 composite, and `sfb.rs` are byte-identical to
`dbf516c`; only the FPE-path delegation is removed.

## 4. Validation (reference platform: Rust/Cargo 1.99.1, aarch64-apple-darwin)

| Command | Prediction (request §4.1) | Realized |
|---|---|---|
| New suite `… aac_enc::fpe::tests::m5_pcm_floor` | — | **10 passed / 0 failed** (`N_new` = 10, within 10–14) |
| Focused `cargo test --locked --lib aac_enc::fpe::` | (357+10)/7/10 = 367/7/10 | **354 / 20 / 10 — count discrepancy** (7 pre-existing pins + 13 moved active tests, §5) |
| Tier-A (exact `ci.yml` 22-rule skip invocation, `--locked --lib`) | (735+10)/0/12 = 745/0/12 | **732 / 13 / 12, 22 skipped — not green** (same 13 moved tests; the 7 pins are skipped) |
| `… m4_4_threshold_spreading` | 34/34 | **31 / 3 / 0** |
| `… m4_5_spread_energy` | 10/10 | **10 / 10** ✓ |
| `… m4_2_advance_mirror` | 4 passed / 5 ignored | **2 passed / 2 failed / 5 ignored** |
| `… m4_3_clip_cap` | (surface §4.2, active 16/16) | **12 / 4 / 0** |
| `… production_baseline` | 2/2 | **2 / 2** ✓ |
| `#[ignore]` count (focused run) | unchanged at 10 | **10** ✓ |
| CI skip rules | unchanged at 22 | **22** ✓ |
| Baseline monitor (`bash .github/scripts/ci-baseline-monitor.sh` from `rust/`) | all signatures classified, no unclassified rows | **6 unclassified rows** (the six `r21b_p0b_*` signatures moved; `g1_probe_corpus_aggregate` still EXPECTED BASELINE FAILURE, grouped-B 47 unchanged) |
| Corpus/audit value rows (differential audits) | stay within retained `q31_tol`, widenings 0 | **`fpe31r1_full_corpus_energy_audit` and `real_music_and_speech` now fail: `value=6 Ld=6` each** — realized rows in §5.8 |

Count identity check: `354 + 13 = 367` passed-side; `732 + 13 = 745`
Tier-A-side — the arithmetic is exactly `N_new = 10` plus the 13 moved
tests; no test was added, removed, or ignored beyond the new suite.
Hygiene: `cargo build --locked` and `--no-default-features` green;
`git diff --check` clean; `rustfmt --check` clean on all changed/new files
(pre-existing repository drift in untouched files left alone);
`rust/tools/check-licensing.sh` OK (100 `rust/src` files carry the
modified-version notice).

## 5. Stop-condition findings — movement with old and new values

Per the request §4.2 and the task's stop conditions, every movement is
recorded below with old (pinned/pre-M5) and new (post-M5) values. **No test,
pin, monitor, signature, or tolerance was edited.** All are presented for
owner disposition; nothing is pre-authorized.

### 5.1 `m4_1_threshold_init::float_init_all_zero_path_is_unchanged`
All-zero thresholds FPE≡Q31 exact pin: per band, Q31 floor `p>>16` → FPE
`round(p/2^16)`: 337→**338**, 675→**676**, 1688→**1689**, 2026→**2027**
(+1 on bands whose pcm fraction ≥ 0.5; exact multiples unchanged, e.g.
1013, 1351, 2364, 2702).

### 5.2 `m4_2_advance_mirror::m42_pcm_floor_energy_shift_accumulates_per_window`
The request §4.2 predicted "expected to stay green (zero thresholds → exact
power-of-two scaling — bit-exact)"; **falsified at implementation**:
w0 b0 (m=0, es=16): want `shift_int(pcm,−16)` = **337**, got **338**
(round(22135176/2^16) = round(337.756) = 338). The f64 scaling
`pcm_f·2^(−es)` is bit-exact, but the single §7 boundary rounds to nearest
where the Q31 `>> es` truncates — the prediction's "bit-exact" holds only
for the f64 scaling, not for the stored image. Stop condition per §4.2
("any failure is a stop condition").

### 5.3 `m4_2_advance_mirror::m42_preecho_discipline_stop_before_start_after_and_set_enabled`
Memorized pre-echo history (post-floor values memorized pre-clamp):
**134217727 → 134217728** (2^27−1 → 2^27, +1 propagated through the Q31
pre-echo memorization).

### 5.4 `m4_3_clip_cap` (4 tests)
- `m43_clip_dispatch_discriminating_input`: uncapped branch zero-delta pin
  **134217727 → 134217728**.
- `m43_integration_consecutive_frames_cap_law`: frame 0 band 0 (m=8)
  **30517 → 30518**.
- `m43_integration_engine_first_frame_clipping_matches_hand_law`: band 0
  (m=8) **30517 → 30518**.
- `m43_mirror_vs_q31_composite_the_clip_contribution_is_bounded` (§4.2
  matrix surface): "below-cap must be exact" w0 b10
  (conf=long seq=Long lfe=false m=−3): **43232 → 43233**.

### 5.5 `m4_4_threshold_spreading` (3 tests — the §4.2 exact-value surfaces)
- `m44_dispatch_mirror_case_c_short`: Case C band 10 masked by the floor:
  **5 → 6**.
- `m44_mirror_mask_direction_asymmetric_exact_stored`: direction-asymmetric
  stored thresholds **[52, 3250, 125000, 19262, 2870, 438] → [52, 3251,
  125000, 19263, 2870, 439]** — exactly the request's predicted
  `52010 → 3250 vs 3251` case (`st mod 16 = 10 ≥ 8`).
- `m44_mirror_characterization_matrix_realized_maxima`: non-LFE recorded
  threshold-lane maximum **1 → 2 LSB** (at `48000 Long a45 Long m0
  decreasing ramp v1`, census [129522, 90798, 0, 0, 0]) — exactly the
  §4.2 prediction "the recorded threshold-lane 1 LSB plausibly grows to 2".

### 5.6 `s4_step3::tests::s4_step3_probe_records_step3_decisions`
`regions recorded` assertion: q_regions/f_regions were both > 0 for the
first probed S4 target; now one of them is **0** (the S4 step-3 region split
moved downstream of the floor).

### 5.7 is_ms R2.2 pins — baseline monitor rows (informational; skip list untouched)
The six `r21b_p0b_*` signatures moved (monitor now reports 6
"UNEXPECTED EXECUTION ERROR" rows instead of EXPECTED BASELINE FAILURE;
the monitor script itself is untouched). Old (post-M4.5 baseline, from the
monitor's `known_failure_signature` table) → new (post-M5), pinned (right)
values unchanged:

| Test | Field | old left | new left | pinned right |
|---|---|---|---|---|
| `r21b_p0b_aggregates_are_pinned` | agreeing frames | 348 | **156** | 365 |
| `r21b_p0b_canonical_evidence_is_emitted` | evidence population | 149 | **3128** | 30 |
| `r21b_p0b_byte_baseline_is_pinned` | sine-stereo FPE ADTS byte length | 3140 | **3128** | 3147 |
| `r21b_p0b_per_finding_evidence_is_complete_and_traceable` | evidence population | 149 | **3128** | 30 |
| `r21b_p0b_stable_identifiers_are_unique_and_deterministic` | evidence population | 149 | **3128** | 30 |
| `r21b_p0b_unsupported_frame_is_explicit` | unsupported findings | 37 | **1328** | 1 |

`g1_probe_corpus_aggregate`: grouped-B count **47 → 47 (unchanged)**, still
EXPECTED BASELINE FAILURE. `probe_envelope::g1_maximum_rows` (the §4.2
evidence row) **did not move** — still green (probe_envelope 12 passed /
1 failed = only the known g1 pin).

### 5.8 Corpus/audit value rows (realized, per the task's "record realized values")
`fpe31r1_full_corpus_energy_audit` and `real_music_and_speech`:
`failures: energy=0 value=6 Ld=6 identity=0 unsupported=0` (was 0/0 at
baseline). Realized threshold rows (got FPE vs want Q31, tol = retained
`q31_tol`; each appears on ch0 and ch1):

- `speech-clean-stereo f72 threshold[13]`: 128 → **163** (Δ35, tol 32.256)
- `speech-clean-stereo f421 threshold[13]`: 32 → **72** (Δ40, tol 32.064)
- `speech-pauses-stereo f252 threshold[9]`: 27776 → **27904** (Δ128, tol 87.552)

plus the matching 6 threshold-Ld rows (|ΔLd| 0.0001–0.0183). The +1 floor
difference is amplified by the (still Q31) pre-echo control's
branch/clamp paths on these frames — the deltas exceed `q31_tol` on these
3 frames × 2 channels, so the "stays within the retained `q31_tol` gate"
prediction is **not met** on the value rows. Recorded for owner
disposition; no tolerance touched.

## 6. New suite — `N_new` = 10 (within the predicted 10–14)

Reasoning: the M4.5 suite landed at 10 covering dispatch accounting,
value-level delegation discriminability, Q31-path isolation, all-rates
factor byte-match, copy/boundary/tail cases, determinism and a
realized-maxima matrix. M5 carries the same categories plus the shift law
(both sign branches, the 31 cap, cross-window accumulation) and the
`/16` vs `>>4` boundary, which the M4.5 shape did not need; 10 tests cover
them without redundancy:

1. `m5_dispatch_floor_lane_call_accounting` — two-lane dispatch accounting:
   floor lane = channels × windows (mono/stereo × long/short), other lanes
   (advance/clip/spreading/spr) unchanged.
2. `m5_dispatch_floor_lane_discriminates_q31_delegation_on_values` — **B-1
   lesson:** constant `st = 52010` (`st mod 16 = 10 ≥ 8`) through the
   production mirror: FPE **3251** vs Q31 **3250** on every tabulated band
   of every window, Q31 column cross-checked against the Q31 kernel — a
   call-site revert fails on **values**.
3. `m5_dispatch_q31_path_never_enters_floor_lane` — Q31 composite and Q31
   kernel leave every FPE lane counter at 0 (Q31-path isolation, D2/D6).
4. `m5_factor_pcm_quant_all_rates_byte_match` — `pcm_quant()` byte-match vs
   `pcm_quant_q31()/2^31` on all 12 rates × long/short (F3-style, extending
   the 48 kHz `constants.rs` gate).
5. `m5_shift_branch_cap_accumulation_law_vs_q31` — accumulator trajectory
   identical to the Q31 kernel's and to the hand law after every window
   over an `es0` sweep covering both sign branches and the 31 cap; per-band
   hand laws of both engines; deltas in [0,1].
6. `m5_floor_exact_half_fraction_boundary` — exact-half cases: `st = 52008`
   (`st/16 = 3250.5` → FPE 3251 vs Q31 3250) and floor term `pcm=1` at
   `es=1` (`2^(−32)` → FPE 1 vs Q31 0).
7. `m5_floor_full_window_inactive_tail` — 64-band window, `active=10`,
   49-entry pcm table: zip covers bands 0..49 (inactive tail floor-driven),
   bands 49..64 keep the poison on both lanes; per-band hand laws.
8. `m5_floor_determinism_double_run` — byte-identical double run.
9. `m5_floor_term_round_vs_shift_per_band` — zero thresholds over
   accumulator trajectories: Q31 `p>>es` vs FPE `round(p·2^(−es))` per band,
   delta ∈ [0,1], non-vacuous.
10. `m5_mirror_characterization_realized_maxima` — **H-1 lesson:** 232-case
    matrix (mirror-level m sweep over the proven `clip_cap_f` range + kernel
    accumulator sweep over both sign branches), 55,616 band comparisons,
    recorded realization **max |Δ| = 1** at `mirror 48000 Long m-3 a45 zeros`,
    all deltas non-negative, census `[49689, 5927, 0, 0]`, pinned as a
    recorded value + margin, non-vacuity asserted.

## 7. Limitations

1. The recorded realizations (M5 matrix max |Δ| = 1; §5 movement values) are
   reference-platform measurements for this commit; drift must be
   re-recorded deliberately, never silently widened.
2. All §5 movements are un-dispositioned stop-condition findings for the
   owner (per the request §4.2 routes); no test outside the allowlist was
   edited, and no pin, monitor, signature, or tolerance changed.
3. The negative-branch left-shift wrap-vs-saturate corner (Q31
   `wrapping_shl` vs the §7 saturation clamp) is unreachable in the proven
   `mdct_scale` range (the mirror's `clip_cap_f` guard) and is not
   exercised; the negative branch is covered at moderate shifts only.
4. Independent review of M5 is **not performed** (implementer is not an
   independent reviewer); deferred to the post-M6 bundle per the owner's
   direction.

## 8. Authorization boundary (unchanged)

Q31 remains the production default and numerical reference; M4.4 remains
the last accepted milestone; M4.5 is implemented (OD-5) with acceptance
deferred. OD-6 authorized only the M5 call-site swap; this report is
implementation evidence only — it closes no gate, grants no acceptance, and
authorizes nothing beyond M5. M4.6 and M6+ remain unauthorized pending
explicit owner decisions.

---

## 9. Remediation — owner movement disposition of the §5 stop-condition findings (1 December 2026)

**Disposition record.** The §5 findings were presented for owner disposition with old and new values and no edits. The owner **granted the movement disposition by explicit owner statement in the project conversation on 1 December 2026** (same authority mechanism as OD-4, OD-5, OD-6 and S1–S5; recorded here per the OD-4 precedent, which records conversation grants in STATUS.md/INDEX.md and the implementation report). The disposition authorizes exactly the re-recording of the recorded §5 movement surfaces per the recorded M5 law, with the M4.4-Addendum-2/M4.5/PR-#23 routes: old values and old assertions retained verbatim at each site, the law stated at each site, no quarantine body, pinned right value, or tolerance touched, Q31 still the production default. The OD-6 request's §4.2 falsified row (m4_2) is recorded in the dated [falsification addendum](M5-OD6-request-falsification-addendum-2026-12-01.md); the request file itself is preserved byte-for-byte.

**Recorded M5 law** (stated at every re-recorded site): the FPE floor stores `fraction_to_stored(max(T_f/16, pcm_f·2^(∓es)))` — round-to-nearest (half away from zero) at the single `05` §7 boundary — where the Q31 kernel truncates (`>> THR_SHIFTBITS` / arithmetic-shift floor). Per band the delta is exactly **+1 where the winning term's stored fraction is ≥ 0.5** (`st mod 16 ≥ 8` for the `/16` term; `pcm mod 2^es ≥ 2^(es−1)` for the floor term) and 0 otherwise; the M4.4 pre-floor +1 can additionally survive the round into the stored lane (matrix maxima 1→2 LSB).

### 9.1 What was re-recorded (13 moved tests + monitor + audit rows)

Test re-records (old assertion/value retained verbatim in a comment at each site; law stated at each site):

1. `m4_1_threshold_init::float_init_all_zero_path_is_unchanged` — the FPE≡Q31 equality assertions on `thresholds`/`nm1` replaced with the per-band documented law (`round(pcm/2^16)` vs `pcm>>16`, delta ∈ [0,+1], +1 exactly where `pcm mod 2^16 ≥ 2^15`); recorded FPE image pinned per band (337→338, 675→676, 1688→1689, 2026→2027; exact multiples unchanged).
2. `m4_2_advance_mirror::m42_pcm_floor_energy_shift_accumulates_per_window` — floor-accumulation `want` re-recorded to the FPE law `fraction_to_stored(pcm_f·2^(−es))` with the Q31 `shift_int` image kept as the delta reference; falsified §4.2 row pinned 337→**338** (22_135_176/2^16 = 337.756 → round 338).
3. `m4_2_advance_mirror::m42_preecho_discipline_stop_before_start_after_and_set_enabled` — `post_floor` re-recorded to the FPE floor law; pinned 134_217_727→**134_217_728** (round(MAX/16), MAX mod 16 = 15).
4. `m4_3_clip_cap::m43_clip_dispatch_discriminating_input` — uncapped-branch zero-delta assertion replaced with the per-band law; pinned 134_217_727→**134_217_728**.
5. `m4_3_clip_cap::m43_mirror_vs_q31_composite_the_clip_contribution_is_bounded` — matrix below-cap "bit-exact" contract re-characterized **in place** per the M4.5 precedent to the recorded M5 law (0 ≤ d ≤ 2: M4.4 pre-floor +1 preserved by the §7 round plus the floor's own ≤ +1); recorded realization **max +2** (39,069 nonzero bands) pinned; pre-echo tripwire ±4 and LFE ≤ 1 unchanged and still holding.
6. `m4_3_clip_cap::m43_integration_engine_first_frame_clipping_matches_hand_law` — hand law re-recorded to `fraction_to_stored(max(cap_f/16, pcm_f·2^(−es)))`; cap image pinned 30_517→**30_518**.
7. `m4_3_clip_cap::m43_integration_consecutive_frames_cap_law` — same law per frame; frame 0 band 0 pinned 30_517→**30_518**.
8. `m4_4_threshold_spreading::m44_dispatch_mirror_case_c_short` — Case C band 10 pinned 5→**6** (round(st/16), st mod 16 ≥ 8).
9. `m4_4_threshold_spreading::m44_mirror_mask_direction_asymmetric_exact_stored` — exact stored array pinned `[52,3250,125000,19262,2870,438]`→`[52,3251,125000,19263,2870,439]` with per-band FPE−Q31 deltas `[0,+1,0,+1,0,+1]` asserted.
10. `m4_4_threshold_spreading::m44_mirror_characterization_matrix_realized_maxima` — non-LFE recorded realized maximum pinned **1→2 LSB** (at `48000 Long a45 Long m0 decreasing ramp v1`, census `[129522, 90798, 0, 0, 0]`); bounds deliberately unchanged (no tripwire widening); LFE stays 1 LSB (census `[131892, 88428, 0, 0, 0]`).
11. `s4_step3::tests::s4_step3_probe_records_step3_decisions` — `regions recorded` assertion re-recorded: first probed target now records **q_regions = 0, f_regions = 0** (old: both > 0), pinned exactly.
12–13. `differential::fpe31r1_full_corpus_energy_audit` and `differential::real_music_and_speech` — via the audit known-divergence classification (below).

Monitor (PR #23 precedent): the six `r21b_p0b_*` observed (left) signatures in `.github/scripts/ci-baseline-monitor.sh` re-recorded (348→156, 149→3128, 3140→3128, 149→3128, 149→3128, 37→1328); pinned right values untouched; old signatures retained in an adjacent comment block above the table **and** in the table's git history, exactly as PR #23 did; `g1_probe_corpus_aggregate` (47/3) unchanged; 22-rule CI skip list unchanged.

Audit (test-only surface, additive): a minimal exact-match known-divergence classification was added to `tests/audit.rs` — `KNOWN_M5_VALUE_DIVERGENCES` (6 rows) and `KNOWN_M5_LD_DIVERGENCES` (6 rows) listing old (Q31) and new (FPE) values for the 3 frames × 2 channels of §5.8; a failing row is diverted only on an exact (tag, field, index, got, want) / (tag, class, rounded-energy pair) match into `EnergyAudit::known_divergences` (reported in `print_summary`, merged, and pinned `== 12` in the corpus test). `q31_tol`/`tol_ld` untouched and still applied; the gate stays active for every other row and frame.

### 9.2 Mutation-check results (pins non-vacuous)

Every re-recorded pin was perturbed by ±1 in a scratch copy and re-run; each must fail:

| Pin | Perturbation | Result |
|---|---|---|
| m4_1 recorded FPE array (338…) | first element 338→339 | FAILED (caught) |
| m4_2 floor w0 b0 m=0 es=16 | 338→339 | FAILED (caught) |
| m4_2 preecho post_floor | 134_217_728→134_217_729 | FAILED (caught) |
| m4_3 dispatch uncapped t1 | 134_217_728→134_217_729 | FAILED (caught) |
| m4_3 matrix below_cap_max | recorded 2→3 | FAILED (caught) |
| m4_3 first-frame cap_image | 30_518→30_519 | FAILED (caught) |
| m4_3 consecutive frame0 band0 | 30_518→30_519 | FAILED (caught) |
| m4_4 Case C band 10 | 6→7 | FAILED (caught) |
| m4_4 mask-direction array | 3_251→3_252 | FAILED (caught) |
| m4_4 matrix non-LFE recorded | 2→3 | FAILED (caught) |
| s4_step3 q_regions | 0→1 | FAILED (caught) |
| audit known-table value row | got 163→164 | corpus audit FAILED (caught) |
| audit known-table Ld row | e_got 27_904→27_905 | corpus audit FAILED (caught) |
| monitor signature `agreeing frames` | 156→157 | monitor exit 1, UNEXPECTED EXECUTION ERROR (caught) |

**14/14 caught, 0 not caught.** Scratch copies only; the working tree was restored byte-for-byte after each perturbation (verified by re-running the focused suite green afterwards).

### 9.3 Post-remediation validation (reference platform aarch64-apple-darwin, Rust/Cargo 1.99.1)

Focused `cargo test --locked --lib aac_enc::fpe::` → **367 / 7 / 10** (the same 7 pre-existing R2.2 pins; the 13 moved tests re-recorded green). Tier-A (exact `ci.yml` 22-rule skip invocation, `--locked --lib`) → **745 / 0 / 12** GREEN, 22 skipped. m4_4 **34/34**, m4_5 **10/10** (`N_new` stays 10), m4_3 **16/16**, m4_2 **4 passed / 5 ignored**, production_baseline **2/2**, `#[ignore]` unchanged at **10**, CI skips unchanged at **22**, baseline monitor all **7** signatures classified (exit 0, no unclassified rows). `cargo build --locked` and `--no-default-features` green; `git diff --check` clean; `rust/tools/check-licensing.sh` OK.

### 9.4 Boundary (unchanged)

The remediation is test/monitor/documentation-only: no production file, Q31 kernel, quarantine body, pinned right value, tolerance, gate, or CI rule changed; Q31 remains the production default and numerical reference. M5 acceptance and independent review remain deferred to the post-M6 bundle; no gate is closed and no acceptance is claimed; M4.6 and M6+ remain unauthorized.
