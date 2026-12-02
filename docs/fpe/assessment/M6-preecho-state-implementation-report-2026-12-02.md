# FPE M6 — Float Pre-Echo State / Call Site: Implementation Report

**Task:** M6 (FPE-6.1/6.2/6.3, pre-echo float temporal masking + call site).
**Date:** 2 December 2026.
**Implementation starting point:** `origin/main @ f9ca4589af97ebff4c3cc755ac52459776a00dc8`
(PR #31 merge — the registered [OD-7 authorization request](M6-OD7-authorization-request-2026-12-02.md);
`git ls-remote origin` shows `refs/heads/main = f9ca4589…`; local `origin/main` ref was stale at
`1367b0b` and refreshed with `git fetch origin main`, a remote-tracking update only). Branch
`feat/fpe-m6-preecho-state` created from that commit.
**Authorization:** OD-7 granted by explicit owner statement in the project conversation on
2 December 2026 (owner: Jeroen Steenvoorde; single-word grant; same authority mechanism as
OD-4, OD-5, OD-6 and S1–S5), treated as authoritative and bounded by the merged request.
Implementation authorization only — not acceptance, closing no gate; acceptance and independent
review are deferred to the post-M6 bundle. Q31 remains the production default.
**Status:** IMPLEMENTATION COMPLETE — validation executed per the request §4;
**the §4.1 count predictions are NOT met** — 15 pre-existing active tests moved and the six
`r21b_p0b_*` monitor signatures moved again; every discrepancy is recorded as a stop-condition
finding in §5 with old and new values; **no test, pin, monitor, signature, or tolerance was
edited.**

---

## 1. Task-issuance verification

- **Baseline:** `origin/main @ f9ca4589af97ebff4c3cc755ac52459776a00dc8` (PR #31 merge, verified
  via `git ls-remote origin` + `git fetch origin main` + `git rev-parse origin/main`).
  Branch `feat/fpe-m6-preecho-state` at `f9ca4589`. Working tree at start: only the four
  untracked WP1/WP2 reports and `.DS_Store` files (untouched throughout — they remain untracked
  and unmodified); stashes `stash@{0}`/`stash@{1}` preserved, never touched.
- **Pristine baseline at start** (pre-change, this branch, reference platform
  aarch64-apple-darwin, Rust/Cargo 1.99.1): focused `cargo test --locked --lib aac_enc::fpe::` →
  **367 / 7 / 10** — matches the request §4.1 anchor exactly.
- **Predictions recorded as predictions:** focused `(367 + N_new)/7/10`, Tier-A
  `(745 + N_new)/0/12` (x86-64 reads 754 + N_new via platform-gated AVX2 tests — not this
  platform), `N_new` fixed 12–16 at implementation; `#[ignore]` unchanged at 10; CI skips
  unchanged at 22; m4_4 34/34, m4_5 10/10, m5 10/10, m4_3 16/16, m4_2 4/5, production_baseline
  2/2; monitor all 7 classified. "Any count discrepancy is a stop condition."

## 2. Exact changed files (allowlist check)

Production — exactly one file (the request §2.3 allowlist), verified by `git status --short` +
`git diff --stat` + line-level diff review:

| File | Change |
|---|---|
| `rust/src/aac_enc/fpe/thresholds.rs` | new `FpePreEchoState` type + float `control`/`reset_for_transition`/`set_enabled`/`new`/`from_stored` API (§3); `preecho_control_f` call-site swap in `advance_thresholds`; `MIN_REMAINING_F` added to the constants import; additive `cfg(test)` hook `PRE_ECHO_F_CALLS` (`record_pre_echo_f_call`/`take_pre_echo_f_calls`) recorded at the call site; module-doc and `advance_thresholds`-doc updates per the M5 pattern |

Test-only — additive:

| File | Change |
|---|---|
| `rust/src/aac_enc/fpe/tests/m6_preecho_state.rs` | **new** focused M6 suite (**14 tests**, §6) |
| `rust/src/aac_enc/fpe/tests/mod.rs` | module registration only (`mod m6_preecho_state;`, one line) |

Untouched as required: the Q31 `PreEchoState` struct/kernel and all Q31 modules
(`thresholds.rs`, `q31.rs`, `psy.rs` — byte-identical to `f9ca4589`), `fpe/mod.rs`,
`fpe/orchestrate.rs`, `fpe/output.rs`, `fpe/preecho.rs`, `sfb.rs`, `fpe/constants.rs` (nothing
added — only the existing `MIN_REMAINING_F`/`MAXVAL_F` constants and `SfbConfig::pcm_quant()`
are consumed), the OD-2 quarantine (7 tests, `#[ignore]` count 10, assertions verbatim), the
seven R2.2 baseline pins, the baseline monitor (`.github/scripts/ci-baseline-monitor.sh`,
signatures, 22-rule CI skip list), CI workflows, all tolerances, and the four untracked
WP1/WP2 reports (still untracked, still untouched). No changes outside the allowlist; the doc
deliverables (this report, `STATUS.md`, `INDEX.md`) are the task's own documentation
deliverables.

### 2.1 Wiring-conflict evidence (presented, not widened)

The request §2.1/§2.3 describes swapping the `advance_thresholds` **parameter type** to
`FpePreEchoState`. That is not implementable within the §2.3 one-file production allowlist; this
was verified empirically before implementing (scratch edit + `cargo check`, then restored
byte-for-byte from `HEAD`): changing the parameter to a new `FpePreEchoState` type fails the
lib build at `fpe/orchestrate.rs:646:9` and `:666:13` (`E0308: expected &mut FpePreEchoState,
found &mut PreEchoState` — `FpeChannel.preecho` is the Q31 type in `fpe/mod.rs:87`), fails
`--all-targets` in five existing test files (`m4_2_advance_mirror`, `m4_3_clip_cap`,
`m4_4_threshold_spreading`, `m4_5_spread_energy`, `m5_pcm_floor` — all pass a Q31
`PreEchoState` to the mirror and read its Q31 accessors), and would additionally require
`fpe/mod.rs` (field type/constructor), `fpe/output.rs` (`assemble_channel(&PreEchoState)` →
`psy::finish_channel`, read-only, takes `&PreEchoState`) and the `FpeChannel::new` call sites —
the Q31 type has no `prev` setter, so the nm1 readout cannot be re-typed without touching
read-only files. Per the task's stop rule the scope was **not** widened: the implementation
keeps the `advance_thresholds` parameter as the Q31 `PreEchoState` persistent holder (the M4
plan §4 row 10 disposition: "`FpeChannel.preecho` keeps the Q31 type") and swaps the call site
only, with `FpePreEchoState` defined in `fpe/thresholds.rs` mirroring the Q31 public surface
(§3). The residual deviation from the request's §2.1 parameter-swap wording is recorded here
for owner disposition.

## 3. The swap

Per the request §2.1/§2.3 and `docs/fpe/05` §6.5/§7: the pre-echo block of the mirror
(`fpe/thresholds.rs`, the `:370-379` call site) now calls `preecho_control_f(preecho, &mut
thr[w], mdct_scale)` instead of delegating the value lane to Q31 `PreEchoState::control`. The
STOP-before/START-after `reset_for_transition` calls, `set_enabled(true)`, the LFE skip, and
the window iteration order are textually unchanged — the swap replaces the call site only.

- **Float state type:** `FpePreEchoState { prev_f: Vec<f64>, prev_scale: i32, enabled: bool }`
  in `fpe/thresholds.rs`, mirroring the Q31 `PreEchoState` public surface (`new` /
  `control` / `reset_for_transition` / `set_enabled` / `prev_f` / `prev_scale` /
  `is_enabled`). **Init** `new(pcm_f_long)`: `prev_f` = the tabulated `SfbConfig::pcm_quant()`
  long table (fraction, already `/2^31`), sized 51 per C `MAX_SFB`, `prev_scale =
  PCM_QUANT_THR_SCALE >> 1 = 8`, `enabled = true` — the float image of `PreEchoState::new`.
- **Float kernel** `FpePreEchoState::control` (`05` §6.5:312-325, memorize/clamp/floor order
  preserved exactly): fraction restart of the stored post-floor lane (`t as f64 / 2^31`,
  exact, `05` §1.3); disabled path memorizes only; `m > prev_scale` branch:
  `scaling = 2(m−prev_scale)`, `cap_f = 2.0·prev_f·2^(−scaling)` (exact `2f64.powi`),
  `floor_f = T_f·MIN_REMAINING_F`, memorize **pre-clamp**, `T_f = max(min(T_f, cap_f),
  floor_f)`; else branch: `scaling = 2(prev_scale−m)`, `cap_f = prev_f`
  (`(MAX_INCREASE>>1)=1`), memorize, the m_nm1 shift branch `if T_f·2^(−(scaling+1)) > cap_f
  { T_f = cap_f·2^(scaling+1) }` (an **exact f64 comparison** where Q31 compares the
  arithmetic-shift-truncated value), then `T_f = max(T_f, floor_f)`; `prev_scale = m`. The
  whole `thr` slice is zipped exactly as the Q31 kernel zips `prev`. The stored lane is
  written at the **single `05` §7 boundary per band** (`fraction_to_stored`,
  round-to-nearest) — exactly the M5 pattern.
- **Wiring (one file):** `preecho_control_f` reads the holder's exact float image
  (`from_stored`, lossless — every memorized image is the fraction image of a stored i32,
  `05` §1.3), runs the float kernel on the value lane, and advances the Q31 holder in
  lockstep through the identical `control` call the Q31 composite makes, applied to a
  pre-clamp snapshot of the window lane (the snapshot's Q31-clamped value is discarded). The
  holder is what `psy::finish_channel` reads nm1 from, so nm1/m_nm1/calc_pre_echo stay exact
  (m_nm1/calc_pre_echo bit-exact; nm1 within the M5 floor image of the memorized input, ±1 —
  see §5).
- **Consumed accessors only:** `SfbConfig::pcm_quant()` (`sfb.rs:432`),
  `MIN_REMAINING_F` (`fpe/constants.rs:59`), `MAXVAL_F` (`fpe/constants.rs:70`), the §7
  boundary `fraction_to_stored` (`fpe/output.rs`), and the already-imported
  `PCM_QUANT_THR_SCALE`. Nothing added to `sfb.rs` or `fpe/constants.rs`.
- **M5 falsification lesson applied:** no bit-exactness is claimed anywhere round-to-nearest
  meets truncation — documented in the module docs (§3 of the file) and characterized in the
  suite: the float cap/floor terms are correctly rounded where Q31 `shift_int`/`fmult_sgl`
  truncate (stored image +1/+2 LSB at the §7 boundary), and the exact-vs-truncated
  `scaling+1` comparison can flip the shift branch (band moves by up to `2^(scaling+1)` LSB).

The Q31 kernel, the Q31 composite, and `sfb.rs` are byte-identical to `f9ca4589`; only the
FPE-path value delegation is removed.

## 4. Validation (reference platform: Rust/Cargo 1.99.1, aarch64-apple-darwin)

| Command | Prediction (request §4.1) | Realized |
|---|---|---|
| New suite `… aac_enc::fpe::tests::m6_preecho_state` | — | **14 passed / 0 failed** (`N_new` = 14, within 12–16) |
| Focused `cargo test --locked --lib aac_enc::fpe::` | (367+14)/7/10 = 381/7/10 | **366 / 22 / 10 — count discrepancy** (7 pre-existing pins + 15 moved active tests, §5) |
| Tier-A (exact `ci.yml` 22-rule skip invocation, `--locked --lib`) | (745+14)/0/12 = 759/0/12 | **744 / 15 / 12, 22 skipped — not green** (same 15 moved tests; the 7 pins are skipped) |
| `… m4_4_threshold_spreading` | 34/34 | **34/34** ✓ |
| `… m4_5_spread_energy` | 10/10 | **10/10** ✓ |
| `… m5_pcm_floor` | 10/10 | **10/10** ✓ |
| `… m4_3_clip_cap` | 16/16 | **15 / 1 / 0** (moved: `m43_integration_multi_frame_differential_and_clip_accounting`) |
| `… m4_2_advance_mirror` | 4 passed / 5 ignored | **3 passed / 1 failed / 5 ignored** (moved: `m42_dispatch_multi_frame_accounting_and_state_equivalence`) |
| `… production_baseline` | 2/2 | **2/2** ✓ |
| `#[ignore]` count (focused run) | unchanged at 10 | **10** ✓ |
| CI skip rules | unchanged at 22 | **22** ✓ |
| Baseline monitor (`bash .github/scripts/ci-baseline-monitor.sh` from `rust/`) | all 7 signatures classified, no unclassified rows | **6 unclassified rows** — the six `r21b_p0b_*` signatures moved again (old M5-recorded → new below); `g1_probe_corpus_aggregate` still EXPECTED BASELINE FAILURE (classified, grouped-B 47/3 unchanged) |
| Corpus/audit value rows (differential audits) | stay within retained `q31_tol`, widenings 0 | **11 differential audit tests fail**: `value`/`Ld` rows beyond `q31_tol` (realized rows in §5.9) |

Count identity check: focused `366 + 15 = 381` passed-side, `22 = 7 + 15` failed-side — the
arithmetic is exactly `N_new = 14` plus the 15 moved tests; no test was added, removed, or
ignored beyond the new suite. Tier-A: `744 + 15 = 759` run-side — same identity.
Hygiene: `cargo build --locked` and `--no-default-features` green (27 lib warnings, none in
the changed file); `git diff --check` clean; `rustfmt --check` clean on the changed/new files
with the repo `rustfmt.toml` (pre-existing drift in untouched files left alone, e.g.
`tests/mod.rs`); `rust/tools/check-licensing.sh` OK (101 `rust/src` files carry the
modified-version notice, including the new suite).

## 5. Stop-condition findings — movement with old and new values

Per the request §4.2 and the task's stop conditions, every movement is recorded below with old
and new values. **No test, pin, monitor, signature, or tolerance was edited.** All are presented
for owner disposition; nothing is pre-authorized. Mechanism (uniform): the M6 pre-echo value
lane stores `round(·)` at the single §7 boundary where the Q31 kernel truncates
(`shift_int`/`fmult_sgl`), so a clamped band can sit +1/+2 stored LSB above the Q31 image; and
the `scaling+1` shift-branch comparison is exact in f64 where Q31 compares the
arithmetic-shift-truncated value, which can flip the branch and move the band by up to
`2^(scaling+1)` LSB. The threshold lane then propagates into S4 → IS/MS decisions and the
corpus audits. nm1/m_nm1/calc_pre_echo state stays exact (m_nm1/calc_pre_echo bit-exact; nm1
within the M5 floor image ±1 of the memorized input).

### 5.1 Moved active tests (15) — all fail inside the shared differential audit (`audit.rs:2016`)

- `differential::fpe31r1_full_corpus_energy_audit` — "full differential corpus: 0 energy,
  **19 value, 119 Ld**, 0 identity, 0 unsupported" (old: 0/0 — green within `q31_tol`).
- `differential::real_music_and_speech` — "speech-clean-stereo: 0 energy, **10 value, 10 Ld**"
  (e.g. f163 ch0 threshold[33]: got 1 want 114 tol 32.228; threshold[34]: got 0 want 39).
- `differential::fpe31r1_near_silence_and_pow2_boundary_cases`,
  `differential::silence_and_near_silence` — "fpe-near-silence-ramp-stereo: **2 value, 2 Ld**"
  (f48 ch0/ch1 threshold[5]: got 4736 want 4798 tol 41.596).
- `differential::mixed_silent_active_pair`, `differential::onset_stereo_long_short_transitions_and_stale_ms_ld`,
  `differential::sustained_tonal_and_noise` — "**2 value, 2 Ld**" (f48 ch0/ch1 threshold[5]:
  got 7296 want 7349 tol 46.698).
- `differential::fpe-pow2_boundary_energies` — "**2 value, 2 Ld**" (f48 threshold[5]: got 4864
  want 4932 tol 41.864).
- `differential::mono_transients_click_impulse_edge`, `differential::rate_44100_sine_and_onset`,
  `differential::stepdown_stereo_offset_transition` — Ld-only rows, e.g. "threshold-ld b31/b32:
  got −0.410079883 want −0.306252938 (E 27.000 vs 2702.000, tol 37.404)" (**14–30 Ld rows**).
- `m2_stages::representation_lane_exact_and_observable_across_transitions`,
  `m4_1_threshold_init::float_init_multi_frame_state_propagation`,
  `m4_2_advance_mirror::m42_dispatch_multi_frame_accounting_and_state_equivalence`,
  `m4_3_clip_cap::m43_integration_multi_frame_differential_and_clip_accounting` — all fail at
  the same audit with "onset-stereo f48 ch0/ch1 threshold[5]: got 7296 want 7349" (2 value,
  2 Ld).

### 5.2 Surfaces that stayed green as predicted

`m4_4` suite 34/34, `m4_5` 10/10, `m5` 10/10, the m4_2 preecho-variant mirror matrix and the
`m42_preecho_discipline_stop_before_start_after_and_set_enabled` discipline test (its pinned
134_217_728 post-floor values and hand clamp law still hold exactly), `s4_step3`,
`production_baseline` 2/2, `#[ignore]` 10, CI skips 22.

### 5.3 `is_ms` R2.2 monitor signatures (6 unclassified rows; pins/skip list untouched)

Old (M5-recorded observed left values, retained in the monitor's history block) → new
(observed at this branch, deterministic across repeat runs):

| Signature | old (M5) | new (M6) | pinned (right, untouched) |
|---|---|---|---|
| `r21b_p0b_aggregates_are_pinned` "agreeing frames" | 156 | **152** | 365 |
| `r21b_p0b_canonical_evidence_is_emitted` "evidence population" | 3128 | **3138** | 30 |
| `r21b_p0b_byte_baseline_is_pinned` sine-stereo FPE ADTS byte length | 3128 | **3162** (`f_len=3162 f_hash=0x0b7a13e695cf6832`) | 3147 |
| `r21b_p0b_per_finding_evidence_is_complete_and_traceable` "evidence population" | 3128 | **3138** | 30 |
| `r21b_p0b_stable_identifiers_are_unique_and_deterministic` "evidence population" | 3128 | **3138** | 30 |
| `r21b_p0b_unsupported_frame_is_explicit` "exactly one unsupported finding (F-01)" | 1328 | **1330** | 1 |

`g1_probe_corpus_aggregate` unchanged (47/3, still EXPECTED BASELINE FAILURE, classified).
Monitor, pins, and the 22-rule skip list are untouched; movement recorded for the established
review path (PR #23 pattern), never a silent rebaseline.

## 6. New suite — `N_new` = 14 (within the predicted 12–16)

`rust/src/aac_enc/fpe/tests/m6_preecho_state.rs`, registered by one line in `tests/mod.rs`.
Coverage per the request §4.1: two-lane dispatch accounting (`m6_dispatch_pre_echo_lane_call_accounting`:
1/2/8/16 per mono/stereo × long/short, LFE 0); Q31-path isolation
(`m6_dispatch_q31_path_never_enters_pre_echo_lane`: all FPE counters 0 on the Q31 composite,
Q31 kernel hand-law unchanged); init image `pcm_quant()` all-12-rates byte-match + 51-sizing +
`from_stored` round-trip (`m6_init_image_pcm_quant_all_rates_byte_match`); **value-level
delegation discriminability on identical state with exact stored values of both engines**
(B-1: `m6_value_level_delegation_discriminability_exact_stored_values` pins FPE and Q31
stored values on a found §7 boundary case and requires call-site value divergence);
disabled/memorize-only path; first-frame behavior from init, both m_nm1 branches
(`m6_first_frame_behavior_from_init_both_branches`, hand §6.5 law per band, prev exact vs
Q31); memorization-across-frames on multi-frame trajectories with a scale-change transition
covering both shift branches (`m6_memorization_across_frames_and_scale_change_both_branches`,
hand law per frame, flip/rounding census); the clamp law against the Q31 kernel over an
m×seed sweep (`m6_clamp_law_against_q31_kernel_m_seed_sweep`: 2475 bands, hand law exact,
max rounding delta 2, flips counted not equated); nm1 §7 readout quantization
(`m6_nm1_readout_quantization_at_s7_boundary`: round-trip exact + pinned Δ+1 boundary case —
band 1, FPE 172931 vs Q31 172930); LFE skip; the STOP-before/START-after + `set_enabled(true)`
discipline in float; mirror-level memorization across frames with exact state tracking
(prev_scale/enabled bit-exact, nm1 within the M5 floor image); determinism double-run;
and the characterization matrix over a frame sweep with recorded realized maxima and
non-vacuity assertions (H-1): 960 cases, coverage [432 above-cap, 480 short, 240 stop,
240 start, 480 LFE, 192 driven, 160 m<0, 1 boundary], max round delta **2**, flip cases 0 in
this sweep, and a pinned §7 round-vs-truncate boundary case asserted as the documented Δ+1
(rate=48000 Long m=−2 w0 b25: FPE 32425 vs Q31 32424), not equality.

`N_new` = 14 fixed. Reasoning: the request estimated 12–16 for the M5-shaped categories plus
cross-frame memorization, the clamp law, both m_nm1 shift branches, the disabled path,
STOP/START/LFE, and the nm1 §7 readout; 14 covers all of them (M4.5 and M5 each landed at 10
without the cross-frame dimensions).

## 7. Limitations

- The realized maxima in §4/§6 are recorded values on the reference platform
  (aarch64-apple-darwin, Rust/Cargo 1.99.1) for this commit; drift must be re-recorded
  deliberately, never silently widened.
- The wiring deviation in §2.1 (parameter kept as the Q31 holder; `FpePreEchoState` lives in
  `fpe/thresholds.rs` and is driven through `preecho_control_f`) is a deliberate consequence
  of the one-file allowlist plus the read-only `psy.rs`/`output.rs`/`mod.rs`/test wiring, and
  is presented for owner disposition (§2.1 evidence).
- The §5 movement is downstream of the documented M6 numerical difference (round-vs-truncate
  at the §7 boundary and the exact-vs-truncated `scaling+1` branch comparison); it is
  characterized, not hidden, and bounded per band by the cap/floor terms (≤ +2 LSB) except
  across a flipped shift branch (up to `2^(scaling+1)` LSB, counted in the suite).
- Acceptance and independent review of M6 are deferred to the post-M6 bundle; this report is
  implementation evidence only.

## 8. Authorization boundary (unchanged)

Q31 remains the production default and numerical reference; M4.4 remains the last accepted
milestone; M4.5 (OD-5) and M5 (OD-6) are implemented with acceptance deferred to the post-M6
bundle. OD-7 (granted 2 December 2026, bounded by the merged request) authorized this
implementation only — not acceptance, closing no gate. M4.6 (doc/test only) and M7+ are
neither touched nor authorized. The §5 findings are presented for owner disposition at the
stop condition; nothing in them is pre-authorized.

## 9. Commit list (branch `feat/fpe-m6-preecho-state`)

Stated explicitly in the PR body and in `STATUS.md`: the branch carries a single implementation
commit on top of `f9ca4589` (production swap + new suite + registration + the three
documentation deliverables: this report, the `STATUS.md` OD-7/M6 record, the `INDEX.md`
registration). No other commits; nothing merged; the owner merges only after independent
verification.

---

## 10. Remediation — owner OD-8 disposition of the §5 stop-condition findings (2 December 2026)

**Disposition record.** The §5 findings and the §2.1 wiring deviation were presented for owner
disposition with old and new values and **no edits made at presentation**. The owner **granted the
OD-8 disposition by explicit owner statement in the project conversation on 2 December 2026**
(owner: Jeroen Steenvoorde; same authority mechanism as OD-4, OD-5, OD-6, OD-7 and S1–S5; recorded
here per the OD-4 precedent, which records conversation grants in the implementation report,
STATUS.md and INDEX.md): the **wiring interpretation is accepted** — the
`advance_thresholds` parameter keeps the Q31 `PreEchoState` holder type; the float value lane runs
via `preecho_control_f` with lockstep holder sync, per the M4 plan §4 row 10 ("Delegated inside
the mirror (M6 floats state); `FpeChannel.preecho` keeps the Q31 type") — and the **movement is
accepted as the documented M6 law** (§5/§7). The OD-7 request's §2.1 parameter-re-type wording,
which is unimplementable within the §2.3 one-file allowlist (cargo-check evidence in §2.1), is
recorded in the dated [wiring-interpretation addendum](M6-OD7-request-wiring-interpretation-addendum-2026-12-02.md);
the request file itself is preserved byte-for-byte.

**Recorded M6 law** (stated at every classified row below; verified per row by direct kernel
instrumentation of `preecho_control_f` in a scratch build — the FPE `05` §6.5 kernel and the Q31
kernel were replayed on the identical input and holder state, and **every** classified row is a
DIRECT law divergence at its own band and frame): the `m_nm1` shift branch compares
`T_f·2^(−(scaling+1)) > cap_f` **exactly in f64** where the Q31 kernel compares the
arithmetic-shift-truncated `shift_int(T, −(scaling+1)) > cap`; where the exact value exceeds the
truncated one, the FPE lane takes the branch and stores `cap_f·2^(scaling+1)` (then the
`MIN_REMAINING_F` floor clamp at the single `05` §7 boundary) while the Q31 lane keeps `T`. The
realized rows are all shift-branch flips at two scalings:

- **scaling 6** (`m − m_nm1 = −3`, bound `2^7 = 128` stored LSB): the 19 value rows and their 19
  paired threshold-Ld rows — e.g. `onset-stereo f48 b5`: T = 7350, memorized prev = 57 → FPE
  57·2^7 = **7296** vs Q31 keeps 7350 (audit row 7296 vs 7349); `fpe-pow2-boundary-stereo f48 b5`:
  38·2^7 = **4864** vs 4932; `fpe-near-silence-ramp-stereo f48 b5`: 37·2^7 = **4736** vs 4798;
  `speech-clean-stereo f163 b33/b34, f197 b35, f430 b35/b36`: prev = 0 → FPE 0 then the floor clamp
  `round(T·MIN_REMAINING_F)` → **1/0/1/1/0** vs 114/39/51/92/36.
- **scaling 18** (`m = 0`, `m_nm1 = 9`, `cap = prev = 0`, bound `2^19`): the 100 Ld-only rows on
  **zero-energy frames** (the value gate is not evaluated on the zero-element path) —
  `click-mono f25 b31–b44` (14), `stepdown-stereo f25 b32–b44` (26), `sine-stereo-44100 f45
  b32–b46` (30), `onset-stereo-44100 f45 b32–b46` (30): FPE takes the branch
  (2702/2^19 > 0), stores 0, then the floor clamp `round(2702·MIN_REMAINING_F)` = **27** where the
  Q31 lane keeps T = **2702** (audit row 27 vs 2702, tol 37.404).

No classified row is a `05` §7 round-vs-truncate stored-image delta: those deltas (+1/+2 stored
LSB) all stay within the retained tolerances at this baseline.

### 10.1 What was re-recorded (classification + monitor; test/monitor/docs-only)

1. **Audit classification** (test-only surface, additive; the M5 mechanism extended in
   `tests/audit.rs`): `KNOWN_M6_VALUE_DIVERGENCES` (19 rows) and `KNOWN_M6_LD_DIVERGENCES`
   (119 rows), each row listing got (FPE) / want (Q31) with the retained tolerance recorded in the
   row comments and the per-row mechanism (`mech`) string, exactly as recorded above. A failing
   row is diverted only on an exact (tag, field, index, got, want) — value rows — or (tag, rounded
   stored-energy pair) — Ld rows — match into `EnergyAudit::known_divergences` (reported in
   `print_summary`, never hidden). `q31_tol`/`tol_ld` are untouched and still computed, recorded
   and applied; the gate stays active for every other row, frame and channel. The
   `threshold_q31_failures` reporting counter ("thresholds outside `q31_tol` alone") now excludes
   exact-match classified rows — those rows are reported through `known_divergences` instead —
   so consumers of the shared audit stay consistent; every unclassified row still counts.
2. **Per-test classified counts pinned** (`assert_known_divergences` in `tests/differential.rs`):
   the corpus test pins **M5 = 4, M6 = 138, total = 142** (the M5 census re-recorded: at the M6
   baseline **8 of the 12 M5 rows moved back within `q31_tol`** under the M6 pre-echo law — the
   M5 table itself is unchanged and still exact-matches the 4 still-diverging
   `speech-pauses-stereo f252` rows; the old `== 12` assertion is retained verbatim in the
   comment); per stream: speech-clean **20**, stepdown **26**, click **14** (per run),
   sine-44100 **30** + onset-44100 **30**, onset **4**, sine **4**, near-silence **4**, pow2
   **4**, mixed **2**, all other streams **0** (speech-pauses carries the 4 M5 rows).
3. **The moved `m2_stages::representation_lane_exact_and_observable_across_transitions`,
   `m4_1_threshold_init::float_init_multi_frame_state_propagation`,
   `m4_2_advance_mirror::m42_dispatch_multi_frame_accounting_and_state_equivalence` and
   `m4_3_clip_cap::m43_integration_multi_frame_differential_and_clip_accounting` tests go green
   through the shared classification alone** — no edit to any of those four test files.
4. **Monitor** (PR #23/#28 precedent): the six `r21b_p0b_*` observed (left) signatures in
   `.github/scripts/ci-baseline-monitor.sh` re-recorded — `agreeing frames` **156→152**,
   `evidence population` **3128→3138** (three signatures), `sine-stereo: FPE ADTS byte length`
   **3128→3162** (the byte-length row carries `f_len=3162 f_hash=0x0b7a13e695cf6832`), and
   `exactly one unsupported finding (F-01)` **1328→1330**; the pinned (right) values are
   untouched; the old values are retained in the adjacent history block (and in the table's git
   history); `g1_probe_corpus_aggregate` is unchanged (47/3, classified); the 22-rule CI skip
   list is unchanged.

### 10.2 Mutation-check results (rows non-vacuous)

Every classified row and every re-recorded signature was perturbed by +1 and re-run; each must
fail (per-row attribution: rows were perturbed one fixture group at a time and each perturbed
row's tag was required to appear in the covering test's `assert_clean` failure output; scratch
copies only, restored byte-for-byte afterwards, re-verified green):

| Perturbation | Result |
|---|---|
| all 19 M6 value rows (`got` +1) | 19/19 caught (covering test FAILED, every row listed) |
| all 119 M6 Ld rows (`e_got` +1) | 119/119 caught (covering test FAILED, every row listed) |
| monitor `agreeing frames` 152→153 | monitor exit 1, UNEXPECTED EXECUTION ERROR (caught) |
| monitor `evidence population` 3138→3139 (×3 signatures) | 3× caught |
| monitor byte length 3162→3163 | caught |
| monitor unsupported finding 1330→1331 | caught |

**144/144 caught, 0 not caught.**

### 10.3 Post-remediation validation (reference platform aarch64-apple-darwin, Rust/Cargo 1.99.1)

Focused `cargo test --locked --lib aac_enc::fpe::` → **381 / 7 / 10** (the same 7 pre-existing
R2.2 baseline pins; the 15 moved tests re-recorded green — `N_new` stays **14**). Tier-A (the
exact `ci.yml` 22-skip invocation, `--locked --lib`) → **759 / 0 / 12 GREEN**, 22 skipped. m4_4
**34/34**, m4_5 **10/10**, m5 **10/10**, m4_3 **16/16**, m4_2 **4 passed / 5 ignored**, m2_stages
green (**8 passed**), production_baseline **2/2**, `#[ignore]` unchanged at **10**, CI skips
unchanged at **22**, baseline monitor all **7** tests classified (exit 0, no unclassified rows,
`g1_probe_corpus_aggregate` still EXPECTED BASELINE FAILURE 47/3). `cargo build --locked` and
`--no-default-features` green; `git diff --check` clean; `rustfmt --check` clean on the
changed files; `rust/tools/check-licensing.sh` OK.

### 10.4 Boundary (unchanged)

The remediation is test/monitor/documentation-only: no production file, Q31 kernel, quarantine
body, pinned right value, tolerance, gate, or CI rule changed; Q31 remains the production default
and numerical reference. M6 acceptance and independent review remain deferred to the post-M6
bundle; no gate is closed and no acceptance is claimed; M4.6 (doc/test only) and M7+ remain
unauthorized. §9's "single implementation commit" statement described the pre-remediation branch
state and is **superseded on this single point**: the branch now carries this remediation as a
second commit on top of the implementation commit (the full commit list is stated in §9's
register — `STATUS.md` and the PR #32 body).
