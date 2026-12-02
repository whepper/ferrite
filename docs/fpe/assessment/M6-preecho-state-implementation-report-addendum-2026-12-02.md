# M6 Implementation Report — Dated Addendum

**Addendum date:** 2026-12-02
**Addends:** [M6-preecho-state-implementation-report-2026-12-02.md](M6-preecho-state-implementation-report-2026-12-02.md)
**Report status:** the report itself is preserved **byte-for-byte**; this addendum carries the
correction. Where this addendum and the report disagree, this addendum is the later record and the
report's wording is SUPERSEDED on exactly the points named here — no other part of the report is
changed or reinterpreted.
**Authorization:** OD-9 (granted 2 December 2026 by explicit owner statement in the project
conversation; recorded per the OD-4 precedent) — test and documentation only.
**Baseline:** `origin/main @ 14f1121` (the squash of PR #32), branch
`docs/fpe-m6-review-remediation`.
**Provenance:** post-M6 independent review (Muse 1.3 via OpenCode, read-only, 2026-12-02), finding
**MAJOR-1**. The review ran at `63cd6a5`, which has an identical tree to `14f1121`.

## 1. The corrected claim

Report §10 states (quoted verbatim):

> **Recorded M6 law** (stated at every classified row below; verified per row by direct kernel
> instrumentation of `preecho_control_f` in a scratch build — the FPE `05` §6.5 kernel and the Q31
> kernel were replayed on the identical input and holder state, and **every** classified row is a
> DIRECT law divergence at its own band and frame)

The claim that **every** classified row was replayed on identical input and holder state is
**incorrect**, and is corrected to:

- **120 of the 138** classified rows are **identical-input** rows: the FPE `05` §6.5 kernel and the
  Q31 kernel were replayed on the identical input and holder state, and identical-input
  verification holds for these rows. This covers the 100 scaling-18 Ld-only rows on zero-energy
  frames and the 20 remaining scaling-6 rows (10 value + 10 paired threshold-Ld, including the
  `4932`, `114`, `39`, `51` and `92` families).
- **18 of the 138** classified rows (9 value + 9 threshold-Ld) are **compound** rows. Their
  pre-clamp input lane already carries the documented **M5 floor image difference**
  (**FPE input = Q31 input + 1** at the `05` §7 boundary), and the M6 shift-branch flip then acts
  on the output. They are therefore **`M5-floor(input) + M6-flip(output)` compound divergences, not
  identical-input M6 flips**. Identical-input verification does **not** hold for these 18 rows.

The 18 compound rows are exactly those whose recorded mechanism string in `tests/audit.rs` had
cited the FPE lane's own pre-clamp value — one stored LSB above the audited T — as though the
comparison had been made on identical input:

| Family | Audited T | Audited row (got vs want) | Rows |
|---|---|---|---|
| `fpe-near-silence-ramp-stereo f48 b5` | **4798** | 4736 vs 4798 | 1 value + 1 Ld (ch0, ch1) |
| `sine-stereo f48 b5` | **7349** | 7296 vs 7349 | 1 value + 1 Ld (ch0, ch1) |
| `onset-stereo f48 b5` | **7349** | 7296 vs 7349 | 1 value + 1 Ld (ch0, ch1) |
| `fpe-mixed-pair-stereo f48 b5` | **7349** | 7296 vs 7349 | 1 value + 1 Ld (ch0 only) |
| `speech-clean-stereo f430 b36` | **36** | 0 vs 36 | 1 value + 1 Ld (ch0, ch1) |

Count: 9 value rows (2 + 5 + 2) and 9 threshold-Ld rows (2 + 5 + 2) = **18**.

## 2. The flip law is unchanged

The correction is to the **input-lane attribution and the cited T**, not to the law. The documented
M6 law stands exactly as recorded for **either** input value:

`T·2^-(scaling+1) > cap` is compared **exactly in f64** by the FPE lane, against the Q31 kernel's
arithmetic-shift-truncated `T >> (scaling+1) > cap`; where the exact value exceeds the truncated one
the FPE lane takes the branch and stores `cap·2^(scaling+1)` (then the `MIN_REMAINING_F` floor clamp
at the single `05` §7 boundary) while the Q31 lane keeps `T`.

Recomputed on the audited T values (scaling 6, bound `2^7 = 128`):

| Audited T | Exact compare | Truncated compare | Stored result |
|---|---|---|---|
| **4798** | `4798/2^7 = 37.48 > 37` → branch taken | `4798>>7 = 37`, not `> 37` → keeps `T` | `37·2^7 = 4736` |
| **7349** | `7349/2^7 = 57.41 > 57` → branch taken | `7349>>7 = 57`, not `> 57` → keeps `T` | `57·2^7 = 7296` |
| **36** | `36/2^7 = 0.28 > 0` → branch taken | `36>>7 = 0`, not `> 0` → keeps `T` | `0`, then floor clamp `round(36·MIN_REMAINING_F) = 0` |

(`MIN_REMAINING_F = 328/32768 = 0.010009765625`; `36·MIN_REMAINING_F = 0.3604`, `round` = 0.)

The pre-correction strings had computed the same law on `4799`, `7350` and `37` — the FPE lane's own
pre-clamp values. The corrected strings in `tests/audit.rs` state the audited T with the arithmetic
above, name the compound mechanism explicitly, and **retain each pre-correction string verbatim in
an adjacent comment**.

## 3. What changed, and what did not

Changed (test/documentation only):

1. `rust/src/aac_enc/fpe/tests/audit.rs` — the 18 `mech` strings corrected (9 value + 9 Ld) with the
   pre-correction strings retained verbatim alongside, and the M6 classification preamble corrected
   to distinguish the 120 identical-input rows from the 18 compound rows.
2. This addendum.

Not changed — and explicitly outside this addendum's scope: no `got`/`want` value, no tolerance
(`q31_tol` / `tol_ld`), no classification match rule, no production file, no quarantine body, no
pinned right value, no monitor signature, no pin count, and no CI rule. The classification gate
stays fully active: a row is diverted only on its exact match, so every other row, frame and
channel still fails `assert_clean`.

**Boundary (unchanged):** Q31 remains the production default and numerical reference. This addendum
is not M6 acceptance, closes no gate, and authorizes nothing beyond the OD-9 remediation scope. M6
acceptance and independent review remain deferred to the post-M6 bundle; M4.6 and M7+ remain
unauthorized.
