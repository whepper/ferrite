# FPE M5 — Addendum to the merged OD-6 Authorization Request: §4.2 "Stays Green" Prediction Falsified at Implementation (1 December 2026)

**Date:** 1 December 2026.
**Subject:** falsification record for one prediction in
`assessment/M5-OD6-authorization-request-2026-12-01.md` (registered by
PR #27, `main @ dbf516c107dc8b5c2bec6d11604f183f12dcca0a`; the request file
is preserved byte-for-byte and unmodified — this addendum is a separate
document, per the historical-preservation rule).
**Authority:** OD-6 granted 1 December 2026 by explicit owner statement in
the project conversation (same authority mechanism as OD-4, OD-5 and
S1–S5), bounded by the merged request; the movement disposition for the
resulting stop-condition findings was likewise granted by explicit owner
statement in the project conversation on 1 December 2026 and is recorded
per the OD-4 precedent in the [M5 implementation report](M5-pcm-floor-implementation-report.md)
(remediation section), `docs/fpe/STATUS.md`, and `docs/fpe/INDEX.md`.
**Status:** documentation-only falsification/correction record. No gate is
closed, no acceptance is claimed, and Q31 remains the production default.

---

## 1. The falsified prediction

The OD-6 request §4.2 ("Expected pin-movement surfaces") row for
`m4_2_advance_mirror::m42_pcm_floor_energy_shift_accumulates_per_window`
stated:

> **expected to stay green** (zero thresholds → the floor term is an exact
> power-of-two scaling of the stored pcm table — bit-exact); verified at
> implementation — none expected; any failure is a stop condition.

At implementation (branch `feat/fpe-m5-pcm-floor`, HEAD `7731b9b`, the
bounded OD-6 swap) the test **failed** and was recorded as a stop-condition
finding (M5 implementation report §5.2). The prediction is **falsified**.

## 2. What held and what did not

The prediction's reasoning was correct for the **f64 scaling** and wrong for
the **stored image**:

- **Held (f64 scaling):** the float floor term `pcm_f·2^(−es)` is an exact
  power-of-two scaling (`2f64.powi`, bit-exact for every reachable integer
  shift, as in `clip_cap_f`); in the fraction domain the Q31 arithmetic
  shift `pcm >> es` and the f64 product `pcm_f·2^(−es)` carry the same
  information. With zero thresholds the floor term wins
  (`max(0/16, pcm_f·2^(−es))`), so the f64 value itself is not the source of
  the difference.
- **Falsified (stored image):** the M5 kernel re-quantizes at the **single
  `05` §7 boundary** per band — `fraction_to_stored` is round-to-nearest
  (half away from zero) — where the Q31 `apply_pcm_floor` kernel **truncates**
  (`shift_int(pcm, −es)`, arithmetic shift). The "bit-exact" claim therefore
  holds only for the f64 scaling, not for the stored image: where
  `pcm mod 2^es ≥ 2^(es−1)` the stored FPE value is exactly **+1 LSB** above
  the Q31 image.

**Confirmed realized row** (report §5.2; re-recorded in the test per the
owner movement disposition): `w0 b0 (m=0, es=16)`:

```
pcm[0] = 22_135_176 (48 kHz short-config tabulated PCM floor, band 0)
22_135_176 / 2^16 = 337.756        (exactly 337.7559814453125)
Q31:  shift_int(22_135_176, −16) = 22_135_176 >> 16 = 337   (truncation)
FPE:  fraction_to_stored(pcm_f[0]·2^(−16)) = round(337.756) = 338   (§7 round)
```

So the request's "bit-exact" prediction held for the f64 scaling but not
for the stored image: **337 → 338** at the single §7 boundary. The same
law (Q31 truncation vs FPE round at the §7 boundary, +1 where the fraction
is ≥ 0.5) accounts for every other §5 movement re-recorded under the owner
movement disposition (m4_1 all-zero per-band images 337→338, 675→676,
1688→1689, 2026→2027; m4_2 pre-echo 134217727→134217728; the m4_3 matrix
below-cap lane; the m4_4 exact-value cases 5→6 and
[52,3250,125000,19262,2870,438]→[52,3251,125000,19263,2870,439]; the m4_4
realized maxima 1→2 LSB; the s4_step3 region counts; the six `r21b_p0b_*`
monitor signatures; the 12 corpus-audit rows).

## 3. Disposition

The falsified row was a §4.2 stop condition ("any failure is a stop
condition"), presented to the owner with old and new values in the M5
implementation report §5.2. Under the owner's movement disposition (granted
in the project conversation, 1 December 2026; recorded per the OD-4
precedent), the affected tests were re-recorded with the new expected
values per the recorded M5 law, every old value and old assertion retained
verbatim in a comment at each site, the law stated at each site, and each
re-recorded value mutation-checked (each fails when perturbed by 1). No
test was deleted, no OD-2 quarantine body, pinned right value, or tolerance
was touched, and the Q31 kernel/composite/`sfb.rs` remain byte-identical —
Q31 stays the production default and numerical reference.

## 4. Boundary

This addendum changes no authorization, gate, acceptance, or milestone
status. M5 acceptance and independent review remain deferred to the
post-M6 bundle; M4.6 and M6+ remain unauthorized. The OD-6 request document
itself is preserved byte-for-byte (its §6 "DECISION PENDING / WITHHELD"
wording described the pre-grant state and is superseded on that single point
by the recorded OD-6 grant, as STATUS.md and INDEX.md already record).
