# Phase 3 P3.2 — the ATH↔M/S anomaly: root cause, candidate comparison, recommendation

**Status:** EVIDENCE — report-only. No library or CLI default, pin, gate, test, or
disposition is changed by this record, and no shipped encoder behaviour changes. It
is **not** an acceptance, a quality claim, or a release gate.

**Baseline:** `main @ 192f538` (PR #98 merge).
**Branch:** `vibe/perceptual-polish-8ab5c6`.
**Date:** 2026-12-12.
**Artifact type:** reproducible measurement evidence (`docs/fpe/evidence/`).
**Raw output:** [`ms-ath-2026-12-12/`](ms-ath-2026-12-12/) (matrix log and decode log).

## 0. Request this answers

1. Trace exactly how ATH-floored thresholds flow into the M/S stereo decision, given
   the P3.2 matrix finding that the ATH raises `mask_ones` by `+15.3 %` … `+35.4 %` and
   bitrate by `+5.50 %` … `+11.92 %` on decorrelated tonal stereo (PR #95 already
   proved this is not an integer-MS-precision artifact).
2. Check whether the ATH is applied to the L/R thresholds differently from the M/S
   thresholds, and whether clamping L/R thresholds to the ATH floor distorts the
   M/S PE / min-threshold comparison.
3. Evaluate candidate fixes in a `#[cfg(test)]`-only experiment — bitrate, `mask_ones`,
   and perceptual MOS-LQO where the tooling exists — on the P3.2 cell and the four real
   stereo fixtures at VBR 2/4/6.
4. Recommend fix vs keep as-is.

## 1. Reproduction

```bash
cd rust
cargo test --locked -p ferrite-aac --lib ms_ath_anomaly_matrix -- --ignored --nocapture
AAC_DEC_BIN=<aac-dec> \
  cargo test --locked -p ferrite-aac --lib ms_ath_candidates_decode_cleanly -- --ignored --nocapture
```

Harness: `rust/src/aac_enc/fpe/tests/ms_ath.rs`. Both tests are `#[ignore]`d and assert
nothing about bitrate. Runtime **115 s** (debug) for the matrix (230 rows) and **98 s**
for the 60-arm decode pass. Every arm drives `PcmFeeder` + `StreamEncoder`, i.e. the
shipped encode path: gate `ms_ath::shipped_policy_matches_the_public_encoder` proves the
harness reproduces the public `Encoder` byte-for-byte. Two full runs produced identical
byte/mask rows.

Content: the P3.2 decorrelated tonal cell (`ath_matrix::generate(Tonal, 48 kHz, 0.7)` +
`decorrelate`, reused verbatim from PR #94 so the anomaly cell is the same content), and
the four committed 10 s 48 kHz stereo fixtures — `m7-music`, `eroica` (m8), `speech-clean`,
`speech-pauses`. All cells: 48 kHz, stereo, `tonality = 1.0`, `ath @ 96 dB SPL`,
`ath_max_db_re_fs = -40`, VBR 2/4/6. The only knob that differs between the two reference
arms is the ATH itself.

## 2. F1 — how the ATH reaches the decision (code trace)

**The ATH is a term of the PCM-floor kernel, applied per band and per channel, with the
same table, the same band layout and the same domain for both channels.** The band term
is `T_f[b] = max(T_f[b]/16, pcm_f[b]·2^(±es), ath_f[b])`
(`fpe/thresholds.rs:348-395`, the ATH term at `:381-389`); `ath_l` and `ath_r` are both
`AthParams::fractions_into(conf.ath_db(), …)` over the same `active` prefix
(`fpe/orchestrate.rs:812-817` and `:852-857`). There is **no second ATH path**, no
per-channel divergence, no double application, and the `ath_max_db_re_fs` cap is applied
once, in the fraction domain (`fpe/ath.rs`). The stored thresholds then become Ld vectors
with the C floor `fixMax(·, -0.515625)` (`stream_driver.rs:163-168`).

**The M/S side never gets its own thresholds.** After a band is switched, the mirror
copies `min(T_l, T_r)` into both channels (`stream_driver.rs:440-442`). The decision
itself (`stream_driver.rs:475-486`) compares, in Q31 Ld integers,

```text
pnlr = ½(T_l − max(E_l, T_l)) + ½(T_r − max(E_r, T_r))
pnms =      min(T_l,T_r) − ½max(E_m, min(T_l,T_r)) − ½max(E_s, min(T_l,T_r))
use_ms = allow_ms && pnms > pnlr
```

i.e. `use_ms ⇔ X_ms < X_lr` with `X = Σ max(0, E − T)`. So:

- the ATH enters the comparison **only** through the L/R thresholds — and there it enters
  the M/S side through `min(T_l,T_r)`, a *different function of the same two numbers*
  than the per-channel subtraction the L/R side applies;
- the energies are not floored at all. They are the half-sum / half-difference images
  `E_m = Σ(½(x_l+x_r))²`, `E_s = Σ(½(x_l−x_r))²` (`fpe/energy.rs:640-643`), which on a
  decorrelated pair gives `E_m ≈ E_s ≈ E/2`, i.e. **3.01 dB below** the channel energies.

**Direct answer to the request's second question:** the ATH is *not* applied to `thr_l`/
`thr_r` differently — identical call, table, band and domain — but clamping both channel
thresholds to one common ATH floor **does** distort the min-threshold comparison, for the
reason in F2. It is a basis mismatch between the two sides of the inequality, not a
missing or duplicated ATH application.

## 3. F2 — the basis mismatch, and its two regimes

A common floor `f` is not a common subtraction. Before the floor, the quieter channel
sets `min(T_l,T_r)`; the floor raises *both* thresholds to the same absolute `f` and so
raises the min (the M/S side's operand) by more than it raises the louder channel's
threshold. Meanwhile the comparison's two sides already sit 3.01 dB apart per term
(F1). The measured gap confirms it — `X_lr − X_ms` over bands where both excesses are
positive (harness rows `MSGAP`; Q31 Ld converted with `64/2^31` per LSB = 1.794e-7 dB):

| content | VBR | arm | bands both above | gap p10 | p50 | p90 |
|---|---|---|---|---|---|---|
| p32-tonal-decorrelated | 2 | ath off | 4071 | −29.4 | **+6.3** | +23.1 |
| p32-tonal-decorrelated | 2 | ath on | 3894 | −17.3 | **+8.0** | +23.5 |
| p32-tonal-decorrelated | 6 | ath off | 5132 | −27.3 | **−0.2** | +21.1 |
| m7-music | 4 | ath on | 18952 | −1.0 | +12.0 | +41.7 |
| eroica | 4 | ath on | 19277 | −2.0 | +9.3 | +16.3 |
| speech-clean | 4 | ath on | 15889 | +20.7 | +54.6 | +64.9 |

The median `+6.3 dB` on the decorrelated cell is the expected two-term sum of two 3.01 dB
conventions (`E_m`, `E_s` ≈ `E/2`), and it is what makes the floor *decisive* rather than
neutral.

Two regimes follow, and the measurement separates them (harness row `MSFLIP`: every band
verdict that differs between the two arms, split by whether the ATH is the binding floor
in the enabled arm and whether the floor left both channels on the same threshold):

| content | VBR | flips → MS | flips → L/R | →MS on a shared floor | →L/R on a shared floor |
|---|---|---|---|---|---|
| p32-tonal-decorrelated | 2 | **423** | 76 | 412 | 76 |
| p32-tonal-decorrelated | 4 | **663** | 75 | 627 | 75 |
| p32-tonal-decorrelated | 6 | **1046** | 98 | 1009 | 98 |
| m7-music | 6 | 232 | 299 | 205 | 285 |
| eroica | 6 | 825 | 344 | 562 | 324 |
| speech-clean | 2 | 159 | **700** | 154 | 673 |
| speech-clean | 6 | 117 | **1848** | 112 | 1817 |
| speech-pauses | 6 | 303 | **1775** | 297 | 1748 |

- **Regime A — "min raised".** The band's energy sits just above the floor: `X_lr > 0`
  while `X_ms` collapses to 0, because the floor lifted the *min* threshold (F1). Verdict
  flips to M/S. 96–98 % of the to-MS flips on the tonal bed are shared-floor bands
  (`floored_common`), which is exactly this case: the floor made `T_l == T_r`, and the
  M/S excess was the first to hit zero.
- **Regime B — "both masked".** The floor swallows the band: `X_lr = X_ms = 0`, a tie,
  and the shipped rule requires strict `pnms > pnlr`, so the verdict falls back to L/R.
  This is what dominates speech (700–1848 flips to L/R against 117–303 to MS).

So the ATH does not tilt the stereo decision one way; it *re-partitions* it, and which
regime dominates is a property of the content's energy distribution relative to the floor.
The aggregate `mask_ones` delta is the balance of the two.

## 4. F3 — the anomaly is real, and it is specific to the synthetic cell

The P3.2 numbers reproduce exactly (identical bytes and mask to PR #94):

| content | VBR | kbps off | kbps on | Δ% | mask off | mask on | Δ mask | MS frames none/some/all (off → on) |
|---|---|---|---|---|---|---|---|---|
| p32-tonal-decorrelated | 2 | 67.8 | 75.8 | **+11.92** | 2552 | 2943 | **+15.32** | 0/118/1 → 0/112/7 |
| p32-tonal-decorrelated | 4 | 77.6 | 84.8 | **+9.29** | 2702 | 3334 | **+23.39** | 0/117/2 → 0/111/8 |
| p32-tonal-decorrelated | 6 | 89.5 | 94.5 | **+5.50** | 2726 | 3691 | **+35.40** | 0/118/1 → 0/116/3 |

**On the four real stereo fixtures the anomaly does not reproduce.** Across the twelve
fixture × VBR cells the ATH saves bytes in **12/12** (`−0.02 %` … `−20.69 %`, mean
`−9.94 %`) and moves the mask by `+0.00 %` … `+4.96 %`:

| content | VBR | kbps off | kbps on | Δ% | mask off | mask on | Δ mask |
|---|---|---|---|---|---|---|---|
| m7-music | 2 | 90.3 | 88.9 | −1.61 | 16824 | 16847 | +0.14 |
| m7-music | 4 | 130.0 | 127.8 | −1.71 | 18730 | 18732 | +0.01 |
| m7-music | 6 | 208.6 | 194.2 | −6.92 | 20842 | 20910 | +0.33 |
| eroica | 2 | 88.9 | 88.9 | −0.02 | 17107 | 17142 | +0.20 |
| eroica | 4 | 124.7 | 124.6 | −0.10 | 18446 | 18788 | +1.85 |
| eroica | 6 | 185.2 | 174.7 | −5.69 | 19719 | 20698 | +4.96 |
| speech-clean | 2 | 60.4 | 51.4 | −14.90 | 17581 | 17581 | +0.00 |
| speech-clean | 4 | 78.2 | 62.0 | −20.69 | 19398 | 19417 | +0.10 |
| speech-clean | 6 | 99.9 | 79.7 | −20.20 | 21656 | 21686 | +0.14 |
| speech-pauses | 2 | 60.2 | 52.2 | −13.34 | 17528 | 17528 | +0.00 |
| speech-pauses | 4 | 77.2 | 64.1 | −16.93 | 19239 | 19408 | +0.88 |
| speech-pauses | 6 | 99.1 | 82.1 | −17.18 | 21325 | 21684 | +1.68 |

**Why the same mechanism is invisible there.** Real stereo material is already
MS-saturated at the *frame* level: 94–99 % of bands end up M/S and the `MS_ALL` upgrade
fires in **379–471 of 471 frames** (harness `MSATTR`). Because `MS_ALL` converts every
non-IS band regardless of its per-band verdict, the per-band flips of F2 can only move
`mask_ones` in the 70–90 non-`MS_ALL` frames, and there they largely cancel (`m7-music`
VBR-6: 232 flips to M/S against 299 to L/R; `eroica` VBR-2: 88 against 11). The
per-band verdict statistics still move underneath — on speech the ATH pushes floored
bands *out* of M/S (`speech-clean`: 70.6–74.7 % of floored bands M/S at pass 1 against
97.3–98.5 % of unfloored ones; `speech-pauses`: 67.7–70.3 % against 97.7–98.8 %) — but
the saturated frame-level rule hides it. On the decorrelated tonal bed the ATH raises the
*whole* pass-1 M/S rate from 50–58 % to 66–68 % with only 1–8 `MS_ALL` frames, so the same
re-partitioning moves the population by 15–35 %.

**`mask_ones` is a weak proxy, and this cell proves it.** It is dominated by the
frame-level rule `num_false == 0 || (num_false < max && num_false < 9)`
(`stream_driver.rs:509-533`): forcing floored bands out of M/S *without* counting them
makes `num_false` smaller, `MS_ALL` fires in 107/119 frames instead of 7, and the shipped
mask goes **up** (+19.3 % vs ATH-off) even though the per-band rule removed M/S bands.
Bitrate, not the mask count, is the measure to decide on.

## 5. F4 — candidate fixes

Three `#[cfg(test)]`-only rules, hooked at the one `use_ms` site and the one `MS_ALL`
upgrade loop (`stream_driver.rs` `ms_probe`), all inert with the ATH off (gate
`ms_ath::candidate_policies_are_inert_with_the_ath_off`). They share one premise: a band
that sits on the ATH floor in every window and both channels is inaudible, so it should
not become an M/S band — the ATH may save bits through the threshold lane but must not
re-decide the stereo representation.

| policy | rule |
|---|---|
| `Shipped` | shipped rule, no exclusion (reference) |
| `FloorNeutral` | floored bands never become M/S (pass 1 **and** the `MS_ALL` upgrade); they do **not** count toward `numFalse` |
| `FloorNeutralCount` | same exclusion, but forced-off bands **do** count toward `numFalse`, so the excluded population can block `MS_ALL` |
| `FloorNeutralAny` | as `FloorNeutral` with "floored" widened to "the ATH bound in at least one window or channel" |

Bitrate and mask, `Δ%` against the ATH-off reference (`ath-off`) and against the shipped
ATH-on arm (`ship`):

| content | VBR | shipped Δ vs off | `FloorNeutral` Δ vs off / ship | `FloorNeutralCount` Δ vs off / ship | `FloorNeutralAny` Δ vs off / ship |
|---|---|---|---|---|---|
| p32-tonal | 2 | **+11.92** | +6.62 / −4.73 | **−2.08 / −12.51** | +5.31 / −5.91 |
| p32-tonal | 4 | **+9.29** | +4.20 / −4.66 | **−1.15 / −9.55** | +3.33 / −5.45 |
| p32-tonal | 6 | **+5.50** | +0.03 / −5.18 | **−4.24 / −9.24** | −0.93 / −6.09 |
| m7-music | 2 | −1.61 | −0.44 / +1.18 | +0.06 / +1.69 | −0.47 / +1.16 |
| m7-music | 4 | −1.71 | −0.48 / +1.26 | −0.04 / +1.70 | −0.42 / +1.32 |
| m7-music | 6 | −6.92 | −4.35 / +2.76 | −3.81 / +3.34 | −3.84 / +3.31 |
| eroica | 2 | −0.02 | −0.07 / −0.05 | −0.03 / −0.01 | −0.25 / −0.24 |
| eroica | 4 | −0.10 | −0.90 / −0.80 | −0.05 / +0.05 | −1.37 / −1.27 |
| eroica | 6 | −5.69 | −6.54 / −0.90 | −5.00 / +0.72 | −6.32 / −0.67 |
| speech-clean | 2 | −14.90 | −12.10 / **+3.28** | −11.50 / **+3.99** | −12.10 / **+3.28** |
| speech-clean | 4 | −20.69 | −17.68 / **+3.79** | −15.86 / **+6.09** | −17.68 / **+3.79** |
| speech-clean | 6 | −20.20 | −16.79 / **+4.27** | −15.01 / **+6.50** | −16.13 / **+5.10** |
| speech-pauses | 2 | −13.34 | −10.99 / **+2.71** | −10.44 / **+3.35** | −10.99 / **+2.71** |
| speech-pauses | 4 | −16.93 | −14.09 / **+3.42** | −12.35 / **+5.51** | −14.09 / **+3.42** |
| speech-pauses | 6 | −17.18 | −13.96 / **+3.89** | −12.31 / **+5.88** | −13.53 / **+4.41** |

Across the twelve real-fixture cells: `FloorNeutral` −0.90 … **+4.27** % vs shipped (mean
**+2.07 %**), `FloorNeutralCount` −0.01 … **+6.50** % (mean **+3.23 %**),
`FloorNeutralAny` −1.27 … **+5.10** % (mean **+2.19 %**). So:

1. **The only rule that removes the synthetic penalty outright is also the most expensive
   one on real material** (`FloorNeutralCount`, −9.2 … −12.5 % on the anomaly cell but up
   to +6.50 % on `speech-clean` VBR-6).
2. **The cheapest rule on real material still costs there** (`FloorNeutral` is
   bit-cheaper on `eroica` at every mode, but `+2.7 … +4.3 %` on both speech fixtures and
   `+1.2 … +2.8 %` on `m7-music`).
3. **No candidate is Pareto-superior.** Every one of the twelve real cells that a
   candidate improves is paid for elsewhere, and none of the candidates carries any
   perceptual evidence.
4. **`mask_ones` is not the objective.** `FloorNeutral` lowers the mask by 14.9–29.1 % on
   speech *and* costs up to 4.3 % more bits — the mask and the bits disagree, confirming
   F3's note that the mask count is a frame-level artifact of `MS_ALL`.

## 6. F5 — decoder-backed validity

All four arms decode cleanly in the independently built FDK reference decoder
(`whepper/fdk-aac-reference`, `aac-dec`, CMake `Release`, `-DBUILD_PROGRAMS=ON`): **60/60
streams** (5 cells × VBR 2/4/6 × 4 arms), empty stderr, 2 channels, 48 kHz, 16 bit, and
the same decoded length in every arm of a cell (120 112 and 480 560 samples/channel). This
is stream validity, **not** a quality measurement.

## 7. What is not measured

- **Perceptual quality (ViSQOL MOS-LQO) — not available in this environment.** No
  `visqol` and no Bazel/bazelisk are provisioned, `pkg-config`, `apt` and `sudo` are
  absent, and direct outbound HTTP downloads are not available here, so the
  `google/visqol` build documented in the P3.2 perceptual matrix could not be reproduced.
  **No MOS-LQO number is reported and no SNR surrogate is substituted for one.** The P3.2
  perceptual matrix's own conclusion therefore stands unchanged for the real fixtures
  ("no perceptually resolvable difference", spread ≤ 0.035 MOS-LQO) and is *not* extended
  to the synthetic anomaly cell, which has never been scored perceptually.
- **Decoder-backed SNR / log-spectral distance against the source** (D-6, still open).
  Alignment is the blocker; this record does not attempt it.
- **Real wide/decorrelated tonal programme material.** The anomaly cell is deterministic
  synthetic content. Four real fixtures do not reproduce it, but a genuinely wide,
  dense, tonal stereo bed (a pad, a reverberant ensemble) is the case that would; none is
  in the corpus.
- **Other content classes under the same interaction.** Percussive/transient stereo and
  quiet-passage stereo were measured by PR #94 for bitrate but their flip structure under
  the ATH floor is not analysed here.
- **44.1 kHz.** Not measured; the P3.2 matrix showed the same band tables apply.

## 8. Recommendation — **keep as-is** (no fix authorized, none warranted yet)

1. **The mechanism is understood and it is not a defect in the ATH's application.** The
   ATH is applied once per band, identically on both channels (F1). What moves the stereo
   decision is the pre-existing 3.01 dB convention gap between the L/R and M/S energy
   images combined with `min(T_l,T_r)`, i.e. a property of the FDK M/S rule that the ATH
   merely excites. Fixing it means changing a shipped stereo rule for all arms, which is
   a far larger change than the anomaly justifies.
2. **The anomaly does not reproduce on real material**: −0.02 … −20.69 % bytes on the
   twelve real-fixture cells, mask movement ≤ +4.96 % (F3).
3. **Every candidate costs bits where the model is shipped and measured** (F4): up to
   +6.50 % on `speech-clean` VBR-6, mean +2.07 … +3.23 % across the real cells. Trading a
   measured real-material regression for an unmeasured synthetic gain is not a fix.
4. **The existing user knob already removes the effect**: the anomaly cell's shipped arm
   is up to 11.9 % larger than its own ATH-off arm, and `--no-ath` selects exactly that.
5. **No perceptual evidence exists for either side of the trade**, so a default change
   would be an unaudited quality bet (OD-11 remains the standing limitation).

**What would change this recommendation:** a perceptual (MOS-LQO) measurement on a real
wide/decorrelated tonal stereo item showing the ATH-arm regression there; or a candidate
that is non-regressive on all four fixtures *and* removes the synthetic penalty. Neither
exists in this environment. Follow-ups: keep the F4 anomaly as a *documented* limitation
of the P3.2 default; if the corpus later grows a wide tonal stereo item, rerun
`ms_ath_anomaly_matrix` against it before widening any default.

## 9. Shipped behaviour and gates

**No production behaviour changed.** The three candidate rules and both probes are
`#[cfg(test)]`-only; the default policy is `Shipped`, and gate
`shipped_policy_matches_the_public_encoder` proves the harness reproduces the public
`Encoder` byte-for-byte, so the shipped bitstream is bit-identical to `main`.

Also in this change: the PR #97 finding **D-1** is corrected — the `n < 2` guard's doc
comment in `rust/src/aac_enc/fpe/tonality.rs` now states that `tau = 0` is the noise end
of the shipped law (`+2.5 dB` loosening, gain `1.778`), not unity gain (`tau = 2.5/9`),
without touching runtime behaviour.

Verification on this branch:

| Check | Result |
|---|---|
| `cargo test -p ferrite-aac --lib aac_enc::fpe::` | **454 passed / 0 failed / 13 ignored** (baseline 451/0/12 + 3 new gates + 1 report-only harness) |
| `cargo test -p aac-convert` | green |
| `production_baseline` pins | unchanged, green |
| `rust/tools/check-licensing.sh` | exit 0 |
| `git diff --check` | clean |
| shipped output | bit-identical to `main` (gate + pin tests) |
