# FPE M6 — OD-7 Bounded Authorization Request (pre-echo state type / call site)

**Date:** 2026-12-02
**Lifecycle:** **DRAFT — OWNER DECISION REQUESTED; NOT AUTHORIZED**
**Public documentation baseline:** `main @ 1367b0b364e66a816cdea6835d0f784c3a3ce313` (post-M5-remediation merge, PR #30, green CI — the executed post-remediation baseline)
**Last accepted milestone:** M4.4 — ACCEPT WITH DOCUMENTED LIMITATIONS (owner decision 2026-12-01, [owner acceptance record](M4.4-owner-acceptance-2026-12-01.md))
**Implemented, unaccepted milestones:** M4.5 (OD-5) and M5 (OD-6), both bounded; acceptance and independent review of both are deferred to the post-M6 bundle
**Production/default engine:** Q31 (unchanged by this request)
**Precedent:** [M5 OD-6 authorization request](M5-OD6-authorization-request-2026-12-01.md) and its [falsification addendum](M5-OD6-request-falsification-addendum-2026-12-01.md) (the structural precedent, including the §7 stored-image rounding lesson applied in §4), the [M4.5 OD-5 request](M4.5-OD5-authorization-request-2026-12-01.md), and the [M5 implementation report](M5-pcm-floor-implementation-report.md) §§5/9 (movement and disposition precedent) — proportionate: one call-site swap, no work packages, no gates, no acceptance record.

**Naming note:** M6 is the **pre-echo float state** stage (M4 plan §1 item 3 / §2.5 / §4 stage-10 row; roadmap `09` M6; translation spec `05` §6.5). **M4.6 is a different roadmap item** (FPE-4.3 — tonality absence + module docs, doc/test only) and is neither touched nor authorized by this request.

---

## 1. Decision requested

The owner is asked to decide **OD-7: a bounded authorization to float the pre-echo control call site** in the FPE advance-thresholds composite mirror (`fpe::thresholds::advance_thresholds`) — **the last Q31 delegation in the composite mirror** — per the spec's pre-echo section (`docs/fpe/05` §6.5), **including the float pre-echo state type** `FpePreEchoState` (the nm1 memorization, m_nm1 scale, calc_pre_echo enabled flag), with the **STOP-before/START-after discipline, `set_enabled(true)`, LFE handling, and window iteration order unchanged** (§2). This is an authorization request, not an authorization record: until a separate explicit owner decision is recorded, **M6 implementation remains NOT AUTHORIZED**.

## 2. Scope — the pre-echo call site and the exact file allowlist

### 2.1 The call site

The pre-echo control is the fourth stage of the per-window loop in
`fpe::thresholds::advance_thresholds` (after M4.3 clip, M4.4 threshold
spreading, M5 PCM floor; before the M4.5 spread-energy stage), currently the
block at `rust/src/aac_enc/fpe/thresholds.rs:370-379` inside the
`for w in 0..thr.len()` loop:

```rust
if !is_lfe {
    if seq == WindowSequence::Stop {
        preecho.reset_for_transition(active);
    }
    preecho.control(&mut thr[w], mdct_scale);
    preecho.set_enabled(true);
    if seq == WindowSequence::Start {
        preecho.reset_for_transition(active);
    }
}
```

with the state passed as `preecho: &mut PreEchoState` (the mirror signature,
`fpe/thresholds.rs:314-325`, parameter at `:315`). Under OD-7 this stage
becomes the FPE-native float pre-echo per `docs/fpe/05` §6.5 (lines 306-330):

- **Float state type:** `FpePreEchoState { prev_f: Vec<f64> (fraction at
  prev_scale), prev_scale: i32, enabled: bool }` (`05` §6.5:308), defined in
  `fpe/thresholds.rs` alongside the other FPE kernels. **Init:** `prev_f =
  pcm_f_long` — the tabulated `SfbConfig::pcm_quant()` long table, the float
  image of `PreEchoState::new`'s stored PCM floors (`thresholds.rs:194-202`;
  `05` §6.5:309-311) — `prev_scale = 8`, `enabled = true`.
- **Per-window law (`05` §6.5:312-325), memorize/clamp/floor order preserved
  exactly:** fraction restart of the post-floor stored thresholds (`05` §1.3
  — every `i32` is exact in f64 and the `/2^31` exponent shift rounds
  nowhere); disabled path memorizes only (`prev_f = T_f`, `prev_scale = m`);
  `m > prev_scale` branch: `scaling = 2·(m−prev_scale)`, `cap_f =
  2.0·prev_f[b]·2^(−scaling)`, `floor_f = T_f[b]·MIN_REMAINING_F`, memorize
  **pre-clamp**, `T_f[b] = max(min(tmp, cap_f), floor_f)`; else branch:
  `scaling = 2·(prev_scale−m)`, `cap_f = 1.0·prev_f[b]`
  (`(MAX_INCREASE>>1)=1`), `floor_f = T_f[b]·MIN_REMAINING_F`, memorize, the
  **m_nm1 shift branch** `if T_f[b]·2^(−(scaling+1)) > cap_f { T_f[b] =
  cap_f·2^(scaling+1) }`, then `T_f[b] = max(T_f[b], floor_f)`;
  `prev_scale = m`. Scale alignments are exact power-of-two (`2f64.powi`,
  bit-exact as in `clip_cap_f`/`apply_pcm_floor_f`); a single `05` §7 boundary
  per band on the stored threshold lane out (`fraction_to_stored`).
- **Discipline unchanged:** STOP-reset-before / START-reset-after identical
  to `thresholds.rs:207-213` (`05` §6.5:326-328: `prev_f = MAXVAL_f`,
  `prev_scale = 0`, `enabled = false`), `set_enabled(true)` between them, the
  whole block skipped for LFE, and the window iteration order untouched —
  the swap replaces the call site only.
- **nm1 readout:** the fraction history is quantized to stored `i32` for the
  nm1 readout at the `05` §7 boundary (`05` §7:396); m_nm1 (`prev_scale`) and
  calc_pre_echo (`enabled`) stay exact integer/bool.

### 2.2 Inventory — what exists; nothing must be added to `sfb.rs` or `constants`

- **The Q31 `PreEchoState` struct and its accessors already exist**
  (`rust/src/aac_enc/thresholds.rs:184-267`): `new` (`:194-202` — prev =
  long PCM floors, `prev_scale = PCM_QUANT_THR_SCALE >> 1 = 8`, enabled),
  `reset_for_transition` (`:207-213`), `control` (`:216-247` — both m_nm1
  branches, the `MAX_INCREASE.wrapping_mul(shift_int(p, −scaling))` cap, the
  `fmult_sgl(MIN_REMAINING_Q15, c)` floor, pre-clamp memorization), and the
  test accessors `prev()` / `prev_scale()` / `set_enabled()` / `is_enabled()`
  (`:250-267`); Q31 unit coverage `pre_echo_bypass_clamp_floor_memorize`
  (`thresholds.rs:328+`). Q31 constants `MIN_REMAINING_Q15` (`:120`),
  `MAX_INCREASE` (`:123`), `MAX_Q31` (`:125`); primitives `fmult_sgl`
  (`q31.rs:137`), `shift_int` (`q31.rs:218`). All read-only; Q31 stays the
  production default and numerical reference.
- **The float lane already has every constant and accessor it would consume —
  stated plainly: nothing must be added to `sfb.rs` or `fpe/constants.rs`:**
  `SfbConfig::pcm_quant()` (`sfb.rs:432`, constructed as the exact `/2^31`
  image of `pcm_quant_q31()` at `sfb.rs:298-304`, byte-match gated in the
  `fpe/constants.rs` tests — the same position it held for the M5 floor);
  `MIN_REMAINING_F` (`fpe/constants.rs:59`, the exact image of
  `MIN_REMAINING_Q15/2^15`); `MAXVAL_F` (`fpe/constants.rs:70`); and the `05`
  §7 boundary `fraction_to_stored` (`fpe/output.rs`). The float pre-echo
  consumes the existing tabulated accessor and constants only; no accessor or
  constant is added, and `sfb.rs` is not touched.
- **Existing wiring and test coverage of the discipline:** the state is held
  by `FpeChannel.preecho` (`fpe/mod.rs:87`, constructed at `:105`; test
  accessors `preecho_prev` / `preecho_state` at `:121-128`), passed to the
  mirror at `fpe/orchestrate.rs:646/:666` and read out at `fpe/output.rs:80`
  → the shared `psy::finish_channel` (nm1/m_nm1/calc_pre_echo). Existing test
  coverage: `m4_2_advance_mirror::m42_preecho_discipline_stop_before_start_after_and_set_enabled`
  (`fpe/tests/m4_2_advance_mirror.rs:1113` — Long/Stop/Start/LFE cases with
  the post-floor hand law, pre-clamp memorization, prev_scale and enabled
  pins; M5-re-recorded `134_217_727 → 134_217_728`), the preecho-variant
  mirror matrix (`m4_2_advance_mirror.rs:731+`), and the differential
  harness's per-frame state comparison (`:252-253`) and `nm1`/`m_nm1`/
  `calc_pre_echo` output comparison (`:177-179`).
- What M6 actually adds is therefore only the **`FpePreEchoState` type + the
  float control kernel in `fpe/thresholds.rs`**, the call-site swap in
  `advance_thresholds` (§2.1), and the test suite.

### 2.3 Exact file allowlist

**Production — exactly one file:**

- `rust/src/aac_enc/fpe/thresholds.rs` — the `FpePreEchoState` type and its
  float `control` / `reset_for_transition` / `set_enabled` API per `05` §6.5;
  the `advance_thresholds` parameter and the pre-echo call-site swap at
  `:370-379` (§2.1); removal of the `PreEchoState` delegation from the FPE
  path only; an additive `cfg(test)` hook (a pre-echo-lane call counter in
  the existing `test_hooks` style) if dispatch counts need separating; the
  module-doc update.

**Test-only — additive changes only:**

- `rust/src/aac_enc/fpe/tests/m6_preecho_state.rs` — new focused M6 suite.
- `rust/src/aac_enc/fpe/tests/mod.rs` — module registration only.

No other production, test, CI, workflow, monitor, manifest, dependency,
pin, tolerance, or documentation path is in scope. The exact diff must be
checked against this allowlist before any commit; any diff outside it is out
of scope and a stop condition.

## 3. What stays untouched

- The **Q31 pre-echo kernel and state**
  `thresholds::PreEchoState::{new, control, reset_for_transition, set_enabled}`
  (`rust/src/aac_enc/thresholds.rs:184-267`), `MIN_REMAINING_Q15`,
  `MAX_INCREASE`, `MAX_Q31`, `fmult_sgl`, `shift_int` — read-only; Q31 stays
  the production default and numerical reference. The Q31 composite
  (`psy.rs`), `finish_channel`, and `sfb.rs` are untouched.
- All other FPE stages: threshold init (M4.1), the mirror orchestration
  (M4.2), the clip cap (M4.3), threshold spreading (M4.4), spread energy
  (M4.5), and the PCM floor (M5) — the STOP-before/START-after discipline,
  `set_enabled(true)`, LFE handling, and window iteration order are
  unchanged by this request.
- **M4.6 (FPE-4.3 tonality absence, doc/test only) and M7+** — neither
  touched nor authorized by this request.
- The OD-2 quarantine (seven approved tests, `#[ignore]` count 10, original
  assertions verbatim), the seven R2.2 baseline pins, the baseline monitor
  (`.github/scripts/ci-baseline-monitor.sh`, its signature list and the
  22-rule CI skip list), CI workflows, tolerances (`q31_tol`, `tol_ld`, all
  `LdClass` comparisons), and any default-engine promotion.

## 4. Test and validation plan

### 4.1 Predicted counts, anchored to the executed baseline

Executed post-remediation baseline at `main @ 1367b0b` (M5 implementation
report §9.3; reference platform aarch64-apple-darwin, Rust/Cargo 1.99.1):
focused **367/7/10** (the same 7 pre-existing R2.2 pins), Tier-A
**745/0/12 GREEN** (22 CI skips; on x86-64 the Tier-A pass count reads **754**
owing to platform-gated AVX2 tests), m4_4 **34/34**, m4_5 **10/10**, m4_3
**16/16**, m4_2 **4 passed / 5 ignored**, production_baseline **2/2**,
`#[ignore]` 10, baseline monitor 7/7 classified.

- Focused predicted **(367 + N_new)/7/10**; Tier-A predicted
  **(745 + N_new)/0/12** (x86-64: **754 + N_new**); the 7 focused failures
  remain the same pre-existing pins; `#[ignore]` unchanged at 10; CI skips
  unchanged at 22; m4_4 34/34, m4_5 10/10, m4_3 16/16, m4_2 4/5,
  production_baseline 2/2 must stay green and unchanged in count. **Any count
  discrepancy is a stop condition** (escalated to the owner with evidence,
  per the M4.5 §4 / M5 precedent — not silently dispositioned).
- **`N_new` estimate: 12–16** (fixed at implementation). Reasoning: M4.5
  landed at 10 (predicted 8–12) and M5 at 10 (predicted 10–14), both covering
  dispatch accounting, value-level delegation discriminability, Q31-path
  isolation, accessor byte-match, boundary/copy/tail cases, determinism, and
  a realized-maxima matrix. M6 carries those same categories **plus**
  dimensions M4.5/M5 lacked: **memorization-across-frames** (multi-frame
  history — the float `prev_f` accumulates the memorized pre-clamp post-floor
  values frame over frame; NM1/NM1STATE-style cross-frame differential),
  **the clamp law** (`cap_f = 2·prev_f·2^(−scaling)` in the `m > m_nm1` branch
  against the Q31 `MAX_INCREASE.wrapping_mul(shift_int(…))`;
  `cap_f = prev_f` in the else branch; `floor_f = T_f·MIN_REMAINING_F`
  against the Q31 `fmult_sgl` floor), and **the m_nm1 shift branches** (both
  scaling directions plus the `T_f·2^(−(scaling+1)) > cap_f →
  cap_f·2^(scaling+1)` branch — an exact f64 comparison where Q31 compares an
  arithmetic-shift-truncated value), plus the disabled/memorize-only path,
  the STOP/START resets, the LFE skip, and the nm1 §7 quantization readout —
  roughly two to six additional tests over the M5 shape.
- **Falsification lesson applied (M5 OD-6 request falsification addendum):**
  every "stays green" prediction below accounts for the **single `05` §7
  boundary at the stored image**, not merely the bit-exactness of the f64
  scaling. The `2f64.powi` scale alignments are bit-exact, but
  `fraction_to_stored` is round-to-nearest (half away from zero) where the
  Q31 pre-echo kernel truncates (`shift_int`, the `fmult` floor), and
  `T_f·MIN_REMAINING_F` is correctly rounded where `fmult_sgl(MIN_REMAINING_Q15,
  c)` floors — so the stored FPE image can sit **+1 stored LSB** above the
  Q31 image wherever the winning term's fraction is ≥ 0.5, and the
  truncated-vs-exact `scaling+1` comparison can flip a branch by one
  truncated LSB. **No bit-exactness is claimed anywhere round-to-nearest
  meets truncation.**
- Suite content (modelled on `m4_4`/`m4_5`/`m5_pcm_floor`): two-lane
  dispatch accounting; a **value-level** Q31-delegation discriminability test
  (B-1 lesson: exact stored values of both engines on identical state);
  Q31-path isolation; the init image `pcm_quant()` all-rates byte-match
  (extending the `constants.rs` gate, as M5 did); both m_nm1 branches + the
  scaling+1 branch + the clamp/floor law against the Q31 kernel on identical
  state trajectories over an `m`/seed sweep; the disabled/memorize-only
  path; STOP-before/START-after/LFE discipline in float (mirror of the m4_2
  discipline test); cross-frame memorization (multi-frame runs; history
  within envelope, transitions exact); the nm1 §7 readout quantization;
  determinism double-run; a mirror-characterization matrix with **recorded
  realized maxima and a non-vacuity assertion** (H-1 lesson).

### 4.2 Expected pin-movement surfaces — stated up front

The pre-echo control **memorizes and clamps every band of every window across
frames**, so downstream movement is at least as likely as at M5 (which
touched one lane of one stage per window). The known surfaces, with the
disposition route for each — **documented re-record with old values
retained, or in-place re-characterization to the recorded M6 law, per the
M4.4-Addendum-2/M4.5/M5 precedent, in every case subject to owner disposition
at the stop condition** (this request pre-authorizes nothing):

| Surface | Status today | Expected under the swap | Disposition route |
|---|---|---|---|
| `m4_2_advance_mirror::m42_preecho_discipline_stop_before_start_after_and_set_enabled` (active; M5-re-recorded post-floor 134_217_728) | pins the post-floor hand law, pre-clamp memorization, prev_scale, enabled for Long/Stop/Start/LFE | plausibly moves: the float clamp law and memorization re-derive these values with the §7 round vs the Q31 truncating cap/floor | documented re-record with old values/assertions retained verbatim and the M6 law stated at each site; owner disposition at the stop condition |
| `m4_2` preecho-variant mirror matrix (active, `m4_2_advance_mirror.rs:731+`) | asserts exact FPE≡Q31 `prev`/`prev_scale`/`enabled` per frame | the nm1 stored image can differ +1 at the §7 boundary; m_nm1/calc_pre_echo stay exact | documented re-record of the affected pinned values with old values retained; owner disposition |
| differential harness persistent-state + output comparison (`nm1`/`m_nm1`/`calc_pre_echo`, `m4_2_advance_mirror.rs:177-179/:252-253`) | `==` on the nm1 stored history | the nm1 comparison plausibly re-characterizes to the recorded law (±1 at §7); representation fields and flags stay exact | in-place re-characterization with the old assertion retained; owner disposition |
| `m4_3_clip_cap` characterization matrices (active, 16/16; below-cap contract already re-characterized to the M5 law 0 ≤ d ≤ 2) | threshold-lane matrix runs through the full mirror including pre-echo | the pre-echo clamp/memorize adds its own §7-boundary term on top of the M5 law | in-place re-characterization to the recorded M6 law, test stays active; owner disposition |
| `m4_4_threshold_spreading` exact-value surfaces (active, 34/34; mask-direction array, Case C, realized maxima 2 LSB — all M5-moved) | exact stored values downstream of the floor, consumed and memorized by pre-echo | plausibly move again via the memorized-history feedback across frames | documented re-record with old values retained; owner disposition |
| `m4_5_spread_energy` suite (active, 10/10) | the spread-energy lane sits after pre-echo in the window loop but operates on the energy lane | **expected to stay green** for the energy-lane assertions — but per the M5 falsification lesson this prediction is bounded by the §7 stored-image boundary on any threshold/nm1-touching assertion, not by f64 bit-exactness; verified at implementation | none expected; any failure is a stop condition |
| `s4_step3::tests::s4_step3_probe_records_step3_decisions` (active; region counts M5-moved) | S4 step-3 decisions downstream of the thresholds | plausibly moves again (pre-echo clamps thresholds every band, every frame) | documented re-record; owner disposition |
| `is_ms` R2.2 monitor pins + sentinel signatures (already failing; skipped in Tier-A; informational monitor; six `r21b_p0b_*` signatures re-recorded at M5) | 7 known pins | plausibly move again (pre-echo → thresholds → S4 → IS/MS decisions) | **monitor, pins and skip list untouched**; movement recorded as a finding for the established review path; never a silent rebaseline (PR #23 pattern) |
| corpus/audit value rows (`fpe31r1_full_corpus_energy_audit`, `real_music_and_speech`; 12 `KNOWN_M5_*` rows classified) | within the retained `q31_tol` gate except the classified rows; NM1 within `q31_tol` | expected to stay green within tolerance; NM1 maxima may move ≤ +1 | realized values recorded in the suite/report; any new exact-match divergence classified additively in the audit's test-only surface (`q31_tol` untouched); widenings target 0; owner disposition |

## 5. Acceptance boundary

- Implementation is authorized **only on an explicit owner grant of OD-7**
  recorded as a separate decision; this request authorizes nothing by
  itself. OD-7 would be an implementation authorization only — not
  acceptance, closing no gate.
- **Acceptance and independent review of M6 are deferred to the post-M6
  bundle** per the owner's standing direction (M4.5/M5 precedent): no
  standalone M6 acceptance record and no M6 independent review is created at
  implementation time; M6 evidence is registered and rolled into the post-M6
  bundle.
- Q31 remains the production default throughout; an OD-7 grant does not
  authorize M4.6 (a separate doc/test-only milestone), M7+, or any
  default-engine promotion.

## 6. Proposed owner decision record

Do not treat a draft, PR approval, merge, or review verdict as
authorization; the owner replaces this section only through a separate
explicit decision record.

**Decision:** OD-7 DECISION PENDING
**OD-7:** WITHHELD
**Authorized scope:** NONE
**Conditions:** a separate explicit OD-7 owner decision is required before
any M6 implementation begins; the allowlist in §2.3 bounds that scope if
granted; the §4.2 movement surfaces are dispositioned only through owner
decisions at the stop condition.

## 7. Governing records

- Translation spec: `docs/fpe/05-floating-point-translation-spec.md` §6.5
  (pre-echo float temporal masking — `FpePreEchoState`, init, both m_nm1
  branches, memorize-pre-clamp order, STOP/START reset note; lines 306-330),
  §6.0 domain-table pre-echo row (line 220), §7 (output boundary; the nm1
  quantization readout at line 396), §1.3 (fraction image, line 50), §9
  (`q31_tol` retained, line 526).
- M4 plan: `docs/fpe/M4-architecture-and-implementation-plan.md` §1 item 3
  (M6 replaces the state type), §2.5 migration-boundary row (`PreEchoState`
  delegated inside the mirror; `FpeChannel.preecho` keeps the Q31 type in
  M4), §4 function-level migration map stage-10 row
  (`PreEchoState::{new, control, reset_for_transition, set_enabled}`,
  `thresholds.rs:176-267`, "Delegated inside the mirror (M6 floats state)"),
  §6 deferred-work line (pre-echo float state = M6).
- Roadmap: `docs/fpe/09-implementation-roadmap.md` M6 section (FPE-6.1/6.2/
  6.3 — `FpePreEchoState`, resets/enabled transitions, nm1/m_nm1/
  calc_pre_echo readout).
- M5 OD-6 request (direct structural precedent):
  [M5-OD6-authorization-request-2026-12-01.md](M5-OD6-authorization-request-2026-12-01.md),
  and its [falsification addendum](M5-OD6-request-falsification-addendum-2026-12-01.md)
  (the §7 stored-image rounding lesson applied in §4.1/§4.2 above).
- M4.5 OD-5 request:
  [M4.5-OD5-authorization-request-2026-12-01.md](M4.5-OD5-authorization-request-2026-12-01.md).
- M5 implementation report (movement and disposition precedent, §§5/9):
  [M5-pcm-floor-implementation-report.md](M5-pcm-floor-implementation-report.md);
  M4.5:
  [M4.5-spread-energy-implementation-report.md](M4.5-spread-energy-implementation-report.md).
- M4.4 owner acceptance (boundary):
  [M4.4-owner-acceptance-2026-12-01.md](M4.4-owner-acceptance-2026-12-01.md).
- Current status and authority boundary: `docs/fpe/STATUS.md`,
  `docs/fpe/INDEX.md`.

**Current authority statement:** Q31 remains the production default; M4.4
is the last accepted milestone; M4.5 (OD-5) and M5 (OD-6) are implemented
with acceptance deferred to the post-M6 bundle; **M6 remains NOT AUTHORIZED
and OD-7 remains WITHHELD pending a separate explicit owner decision.**
