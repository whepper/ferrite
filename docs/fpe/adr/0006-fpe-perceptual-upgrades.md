# ADR-0006 — FPE-only perceptual upgrades: per-band tonality and frequency-dependent ATH

Status: **REVIEW REQUESTED (DRAFT)**. Date: 2026-12-09.
Baseline: `main @ b44ffd7` (PR #83 merged).

**This document proposes a design. It does not authorize implementation.** Per
[AGENTS.md](../../../AGENTS.md) and [INDEX.md](../INDEX.md), a specification or
review PASS is not an owner decision and owner acceptance is not implementation
authorization.

**Scope:** two opt-in, default-off, FPE-only changes to
[`rust/src/aac_enc/fpe/thresholds.rs`](../../../rust/src/aac_enc/fpe/thresholds.rs).
`--engine q31` (`psy.rs` and every Q31 kernel) is **untouched and remains the
bit-identical numerical reference**.

---

## 1. Why this needs a decision rather than a task

Both proposals are **model changes, not translations**, and they collide with two
standing records that must be dispositioned explicitly, not quietly worked around:

| Record | What it currently says | Conflict |
|---|---|---|
| [ADR-0005](0005-representation-lane-retention.md) | FPE retains the integer representation lane bit-exactly; only the **value arithmetic** moves to float, in the Q31-fraction domain (`v_f = v_st/2^31`) | Tonality modulation and ATH change the value law, so the FPE value lane stops being a rounding-image of the Q31 lane |
| [ADR-0004](0004-differential-validation.md) | Q31↔FPE differential parity, integer tolerance `q31_tol = 32 + \|ref\|/500` | With either feature on, the FPE threshold lane legitimately sits **outside** `q31_tol`; the gate cannot be "rebaselined" |

Two further records constrain the scope:

- [`docs/fpe/03` §4.2](../03-fdk-reference-analysis.md) — **tonality is genuinely
  absent from FDK-AAC-LC**: `FDKaacEnc_CalculateFullTonality` is entirely gated by
  `usePns` (`tonality.cpp:129`) and its output is consumed only by
  `FDKaacEnc_PnsDetect`. Ferrite runs LC with PNS off, so there is no reference
  implementation to port and no C oracle to differential against.
- [`docs/fpe/09` §M4, task FPE-4.3](../09-implementation-roadmap.md) — "**Assert no
  tonality symbol added**; document absence"; §M5 — "FDK has **no ATH table**; the
  PCM floor is the absolute floor (`03` §4.5)`.

So proposal 1 **supersedes** the FPE-4.3 absence assertion for the opt-in path
(while FPE-4.3 remains valid, and must remain enforced, for the default/parity
path), and proposal 2 introduces a floor that has never existed upstream. Both are
new model behaviour and need an owner decision of the same class as OD-11/OD-12.

### Precedent for the gate mechanics

The Phase 2 seam work already established the pattern this ADR assumes: when a
change intentionally diverges from Q31 parity, the Q31↔FPE bit-exact differential
tests are **scoped to the parity arm** and replaced on the diverging arm with
numerical-envelope plus decoder-backed validation — never silently relaxed. This
ADR asks for the same treatment, with one addition: because these features are
**default-off**, the parity arm and the bit-identical pins remain fully enforced
in CI at all times.

---

## 2. Proposal 1 — per-band tonality estimation

### 2.1 Intent

Replace the single flat masking ratio `C_RATIO_F` (`0x02940a10 / 2^31 =
0.0201428`, i.e. −16.96 dB re `E_f`) with a per-band ratio that depends on how
tonal the band's content is: tonal bands mask their neighbours more effectively
and must be **reconstructed more accurately** (tighter threshold); noise-like
bands mask less and can be coded more loosely.

### 2.2 Measure

Reference measure — spectral flatness (SFM), computed on the post-TNS,
post-rescale **f64** spectrum (available natively in FPE; this is one of the
concrete advantages of the float lane over the Q31 lane):

```text
SFM_b = geo_mean(|X_j|^2) / mean(|X_j|^2)   in [0, 1], j in band b
tau_b = clamp( -10*log10(SFM_b) / SFM_RANGE_DB , 0, 1 )        # Johnston 1988
```

`SFM = 1` (uniform/white) → `tau = 0`; `SFM -> 0` (single line) → `tau = 1`.
Guards (mandatory, matching the module's existing finite-value discipline):
a band with `mean(|X_j|^2) <= 0` or fewer than 2 lines gets `tau_b = 0` and a
unity gain; every `log10` result is clamped before use; `NaN`/`inf` can never
reach the gain.

**Cost problem and the production variant.** Naive SFM is `1024` `log2` calls per
window per channel, i.e. `2048`/frame for stereo long blocks. At ~10–20 ns per
`f64` logarithm that is **20–40 µs against a ~212 µs frame (10–19 % of encode
time)** — unacceptable for a perceptual refinement, and it would dominate the
win. The already-measured fast-`log2` item (performance backlog) would reduce but
not remove it.

Recommended production measure — **peak-to-mean power ratio (crest)**, which is
monotone in tonality and needs **no per-line logarithm**:

```text
peak_b = max_j |X_j|                      # same pass that already forms E_b
crest_b = peak_b^2 / (E_b / N_b)  in [1, N_b]
tau_b = clamp( log(crest_b) / log(N_b), 0, 1 )
```

`peak_b` is produced inside the existing per-band energy loop in
`fpe/energy.rs`, so the extra work is one compare per line and **one logarithm
per band** (~98/frame stereo) — comparable to a rounding error on frame time.
True SFM then becomes the **offline reference** used to show the crest proxy
tracks it (correlation + per-fixture `tau` histograms) rather than a runtime cost.

> Decision requested (T-1): accept the crest proxy as the production measure, or
> require true SFM and accept paying for a fast `log2` first.

### 2.3 Law

Textbook tonality-dependent masking index (Johnston): `K(tau) = tau*K_T +
(1-tau)*K_N`, with `K_T = 14.5 dB` (tonal masker) and `K_N = 5.5 dB` (noise
masker). Expressed as a bounded gain around a neutral point so that **strength 0
is exactly the current behaviour**:

```text
Delta_b = tonality_strength * clamp( K_NEUTRAL - K(tau_b), -max_cut_db, +max_boost_db )
T_f[b]  = E_f[b] * C_RATIO_F * 10^(Delta_b / 10)
```

`tonality_strength = 0` ⇒ `Delta_b = 0` ⇒ gain `= 1.0` exactly ⇒ `init_threshold_f`
reduces to today's single multiply, bit-for-bit. This is the rollout gate: the
existing pins must pass unchanged with the feature off.

### 2.4 Integration point

Inside `init_threshold_f`, i.e. **before** clip and before spreading — tonality
qualitatively changes how far a band's masking skirt reaches, so it belongs in the
masker term that `spreading_max_f` then propagates, not as a post-spreading
correction.

This keeps the seam small and the diff honest. `init_threshold_f` is **not** called
from `advance_thresholds_f`; it is called from the init loop in
[`fpe/orchestrate.rs`](../../../rust/src/aac_enc/fpe/orchestrate.rs) (`:423`/`:443`),
which already has the spectrum. So the signature becomes
`init_threshold_f(energy_f, tau_b)` and **`advance_thresholds_f` needs no tonality
parameter at all**: by the time the mirror runs, the modulated `T_f` is already in
the stored threshold lane. `thresholds.rs` therefore stays a pure function of its
inputs and acquires no spectrum dependency — and the clip / spreading / PCM-floor /
pre-echo stages are untouched by proposal 1.

Only the ATH (§3.4) adds anything to the chain, and it enters through
`conf` (a new table accessor), not through a new parameter.

Note the interaction chain: raising `T_f` (noise-like, up to `+max_boost_db`) can
push a band into the clip cap (`clip_cap_f`) — that is intended and benign, the
cap is a hard ceiling. Lowering `T_f` (tonal) makes the band more likely to be the
binding constraint in the S4/S6 search, which is exactly the mechanism by which
bits move toward tonal content.

### 2.5 Knobs

| Knob | Default | Meaning |
|---|---|---|
| `tonality_strength` | **0.0** (off) | Scales the dB deviation; `0` ⇒ bit-identical |
| `max_cut_db` / `max_boost_db` | **3.0** / **3.0** | First-landing clamp; full Johnston swing at strength 1, neutral 8 dB would be −6.5/+2.5 dB, deliberately not shipped in increment 1 |
| `K_T` / `K_N` / `K_NEUTRAL` | 14.5 / 5.5 / **8.0** | Masking-index endpoints and the neutral anchor |
| `SFM_RANGE_DB` | 60.0 | SFM dynamic range mapped onto `tau` |

---

## 3. Proposal 2 — frequency-dependent absolute threshold of hearing

### 3.1 The level-reference problem (read this first)

An ATH is defined in **dB SPL**; the threshold lane is a Q31 *fraction* of full
scale. Bridging them requires an explicit **`0 dBFS ≡ L_ref dB SPL`** convention,
which is a modelling assumption the codec cannot derive. This is the single most
consequential choice in proposal 2 and it is not a tuning detail: `L_ref` directly
sets how much of the spectrum is treated as inaudible.

There is a second, subtler point. `E_f = e_real * 2^(-2*(m - finalShift))` is
BFP-normalised, so **absolute level is recoverable but not currently plumbed**:
`advance_thresholds_f` receives `mdct_scale` but not `final_shift`. A truly
absolute ATH needs that scalar (one extra parameter — small, but it is an API
change to the mirror).

> Decision requested (A-1): adopt `L_ref` (proposed **96 dB SPL** at 0 dBFS), and
> approve plumbing the absolute-level scalar (`2^(-2*(mdct_scale - final_shift))`)
> into `advance_thresholds_f`.

### 3.2 Curve

Use a **tabulated ISO 226:2003 ATH** sampled at band centre frequencies (through
the existing `SfbConfig::bark()`/`offsets()`/`sample_rate()` accessors), precomputed
once per `SfbConfig` and stored alongside `pcm_quant`.

Do **not** use the Terhardt analytic form, despite its convenience. Its `10^-3 f^4`
term diverges in the top octave and would silently hard-zero the whole band edge:

| f | ISO 226 ATH | Terhardt f64 |
|---|---|---|
| 4 kHz | −5.0 dB SPL | −3.4 |
| 10 kHz | 12.0 | 10.6 |
| 14 kHz | 31.0 | **38.9** |
| 16 kHz | 45.0 | **65.9** |
| 20 kHz | 78.0 | **160.3** |

This is the same failure mode the repo already legislated against for Bark spread
factors (risk **R-05**: consume tabulated psychoacoustic factors, never recompute
an approximation in float).

### 3.3 Lane conversion and measured effect

Power fraction relative to full scale is `10^((ATH(f) - L_ref)/10)`. Because the
existing floor compares `T_f/16` against it, the ATH **binds only for bands quieter
than**:

| Band centre | ATH (dB SPL) | Fraction @ `L_ref`=96 | Binds below `E_f` |
|---|---|---|---|
| 100 Hz | 29.5 | 2.24e−7 | −37.5 dB re FS |
| 500 Hz | 8.5 | 1.78e−9 | −58.5 dB |
| 1 kHz | 5.0 | 7.94e−10 | −62.0 dB |
| 4 kHz | −5.0 | 7.94e−11 | −72.0 dB |
| 10 kHz | 12.0 | 3.98e−9 | −55.0 dB |
| 14 kHz | 31.0 | 3.16e−7 | −36.0 dB |
| 16 kHz | 45.0 | 7.94e−6 | −22.0 dB |
| 18 kHz | 61.0 | 3.16e−4 | −6.0 dB |
| 20 kHz | 78.0 | 1.59e−2 | **+11 dB (unconditional)** |

Read plainly: at `L_ref = 96` the ATH is **inert across 0.5–10 kHz for real
programme material** (it would require content below −55 dB re FS), becomes active
in the low end for quiet passages, and is **progressively severe above 14 kHz** —
at 20 kHz an uncapped ATH masks everything, unconditionally. That last row is the
mechanism by which "stop spending bits on inaudible extremes" actually happens at
VBR-4..6, and it is also the main risk. An `ath_max_db_re_fs` cap (proposed
**−40 dB**) bounds how large the ATH may ever get, so no band can be discarded
purely because of the curve's steep top octave.

### 3.4 Insertion point and the `es` scaling decision

The minimal-diff integration folds the ATH into the existing floor stage, which is a
single `max` with one shared `floor_scale`:

```text
floor_band_f = max( pcm_f[b], ath_f[b] * ath_scale )
T_f[b]       = max( T_f[b]/16.0, floor_band_f * 2^(-+es) )
```

`apply_pcm_floor_f` is otherwise unchanged; `pcm_quant()` gains a sibling accessor.

> Decision requested (A-2): should the ATH track `energy_shift` exactly like the PCM
> floor (`2^(-+es)`, zero extra code), or be applied **unscaled** in the lane so an
> acoustic threshold does not inherit the PCM quantizer's block-exponent
> bookkeeping? Recommendation: **unscaled** — the ATH is a property of the ear, not
> of the BFP representation; the PCM floor's `es` scaling exists because it models
> quantizer noise in the stored domain, which does not apply here. This is the one
> place where "just reuse the existing max" is the wrong answer for a subtle reason.

---

## 4. Interaction with the rest of the threshold chain

- **Clip (`clip_cap_f`)** — runs after init, so a boosted tonal/noise threshold is
  still capped. No change needed.
- **Spreading (`spreading_max_f`)** — unchanged; it propagates whatever init
  produced. Note tonality is not re-derived inside the spread loop, so a band can
  be *raised* by a neighbour's skirt even if it is itself tonal. Intended.
- **PCM floor** — receives the ATH term as above.
- **Pre-echo (`FpePreEchoState::control`, `MIN_REMAINING_F`)** — runs *after* the
  floor, and its whole job is capping a window's threshold against the previous
  window's. A raised ATH therefore reduces pre-echo activity at the extremes; the
  `m_nm1` shift branch and the `MIN_REMAINING_F` floor must be re-verified not to
  invert (`MIN_REMAINING_F` is an absolute lower bound; an ATH below it is
  harmless, an ATH above it changes the branch outcome and needs a unit test).
- **`stored_image_f` discipline** — untouched: the pre-echo history is still the
  stored §7 image, so no sub-LSB amplification is introduced.
- **`--engine q31`** — structurally impossible to affect: both features live in
  `fpe/`; `psy.rs`, `thresholds.rs` (Q31) and `sfb.rs` Q31 accessors are unchanged.

---

## 5. Validation plan

### 5.1 Default-off is bit-identical (hard gate)

`tonality_strength = 0` **and** `ath_enable = false` ⇒ byte- and hash-identical to
the current FPE arm on all five `aac_bench_wav` fixtures (VBR-5 *and* VBR-6 pins),
plus the Q31 arm's pinned hashes, plus allocation counts. This is the first
acceptance criterion and it must hold at every increment.

### 5.2 Differential tests must be gated, not weakened

- Q31↔FPE `THR`/`SPREAD` differential suites (`m4_4_threshold_spreading`,
  `m9_tierb_fpe`, `xarch_log2`) run **unchanged** on the parity arm.
- On the feature-on arm they are **replaced** by unit tests against an independent
  oracle: hand-computed `tau`/gain vectors, a Python SFM reference for the crest
  proxy, and the tabulated ATH curve checked against ISO 226 sample points.
- No test is deleted, quarantined, or silently rebaselined. Any test that can no
  longer hold on the feature-on arm is either scoped with an explicit
  cfg/feature gate (recorded here) or escalated to the owner.

### 5.3 Bitrate and quality

Per fixture, per mode, default-off vs A/B increments:

- **Bytes** at VBR-4/5/6 (`WAVBENCH_MEDIAN` field 7). Expectation from §3.3: a small
  *decrease* at VBR-4 (where the extremes are least affordable), near-zero at
  VBR-6 — and on noise-like content a **possible increase** from the tonality
  boost, which is the intended quality trade and must be reported, not hidden.
  Note `aac_bench_wav` currently accepts only `AAC_WAV_VBR=5|6`; VBR-4 needs the
  harness selector extended (no committed VBR-4 pins exist, so pins are skipped).
- **Decoder-backed quality**: `tools/aac-enc-metrics/vbr5_metrics.py` (structural
  decode, lag-aligned Rust-vs-source error, per-frame statistics). **Prerequisite,
  and a real blocker for this environment:** there is no AAC decoder in-repo
  (Ferrite is encoder-only) and no `ffmpeg`/`faad` in the sandbox; the metrics tool
  requires the recorded FDK decoder binary by SHA-256
  (`f361ba89d372cb…`), and `tools/aac-enc-metrics/README.md` records that the local
  reference checkout was emptied and needs re-provisioning. Until that is restored,
  only the following in-sandbox proxies are available and must be labelled as such:
  bitrate, per-band threshold and `tau` deltas, the `m7_audit_spectral` bandwidth
  probe (directly relevant: it measures whether high-frequency content actually
  survives), and the S4 `dist`/scalefactor traces.
- **Bandwidth**: explicit check that VBR-6's 20 kHz edge is not truncated below the
  `m7_audit_spectral` 19.8 kHz probe on content that should retain it — this is the
  guard against the §3.3 top-octave risk.

### 5.4 Cost

`calc_sfb_dist` is 17.5–23 % of encode; the threshold chain itself is small, so the
budget is: crest proxy + ATH lookup must stay under **1 %** of frame time
(paired A/B, `taskset -c 2`, 9 alternating rounds, noise floor ±0.5 %).

---

## 6. Risks

| # | Risk | Mitigation |
|---|---|---|
| P-01 | `L_ref` is unvalidated guesswork; wrong value silently discards audible HF | Default-off; `ath_max_db_re_fs` cap; `m7_audit_spectral` bandwidth gate; owner picks `L_ref` from §3.3 |
| P-02 | Tonality boost raises bitrate on noise-like content | Bounded ±3 dB in increment 1; report per-fixture byte delta honestly |
| P-03 | Crest proxy diverges from true SFM on sparse/noisy bands | Offline correlation study vs SFM before landing; `tau` clamped |
| P-04 | Q31↔FPE differential envelope breached | §5.2 gating; features default-off keeps CI parity arm green |
| P-05 | Pre-echo `MIN_REMAINING_F` / `m_nm1` branch inversion | Unit tests at the new floor; interaction case in the corpus audit |
| P-06 | Using Terhardt instead of ISO 226 table | Tabulated curve mandated (§3.2), consistent with R-05 |

---

## 7. Proposed staging

1. **P3.0 — docs/gates only.** This ADR accepted; FPE-4.3 supersession recorded for
   the opt-in path; default-off knobs plumbed with no behaviour change (bit-identical
   proof on all pins). No model change ships here.
2. **P3.1 — ATH.** Cheapest, best-understood, directly bitrate-positive. Lands the
   tabulated curve, `L_ref`, cap, and the bandwidth gate.
3. **P3.2 — tonality.** Crest proxy + `peak_b` in the energy loop; ±3 dB clamp first.
4. **P3.3 — envelope retune.** With decoder-backed metrics restored, move
   `max_cut_db`/`max_boost_db` toward the full Johnston swing and re-measure.

ADR-0004's parity harness stays authoritative for everything shipped under
ADR-0005; ADR-0006 governs only the opt-in perceptual arm.

---

## 8. Decisions requested

| ID | Decision |
|---|---|
| **D-1** | Accept that FPE gains an opt-in perceptual arm **outside** ADR-0005 parity and ADR-0004's `q31_tol` envelope, with the parity arm still enforced in CI |
| **D-2** | Approve superseding FPE-4.3's tonality-absence assertion for the opt-in path only |
| **D-3** | **T-1**: production tonality measure — crest proxy (recommended) or true SFM |
| **D-4** | **A-1**: `L_ref` for `0 dBFS` (proposed 96 dB SPL) and approval to plumb the absolute-level scalar |
| **D-5** | **A-2**: ATH scaled by `energy_shift` like the PCM floor, or unscaled (recommended) |
| **D-6** | Accept that decoder-backed validation is **blocked** until the FDK decoder binary is re-provisioned, and that increments 1–2 land on in-sandbox proxies only |

---

## 9. Implementation status — Increment 1 (P3.1 tonality)

### 9.1 Owner ratification (2026-12-09)

D-1 … D-6 were **ratified with the recommended defaults** (§8). This records the
decision only; it is not acceptance of the implementation.

### 9.2 §2.2 cost premise falsified — crest proxy SUPERSEDED by true SFM

The ADR budgeted **10–19 %** of frame time for a per-line logarithm and proposed
the log-free peak-to-mean crest proxy to avoid it. Measured on the reference host
(`taskset -c 2`, release), `f64::log2` costs **3.14 ns**, so the stereo long-block
worst case (2048 calls) is ~6.4 µs — the premise was **off by ~5×**.

Two consequences, both taken in Increment 1:

1. **True SFM replaces the crest proxy** as the production measure. It is
   distribution-independent and needs no calibration.
2. The proxy also had a **correctness** defect, found while designing against it:
   `tau = ln(crest)/ln(N)` maps the expected normalized peak of *Gaussian* noise
   (~`2 ln N`) to `tau ≈ 0.8`, i.e. it classifies noise-like bands as strongly
   tonal — the opposite of the intent. Calibrating it would have required an
   empirical noise-expectation fit with no principled basis.

§2.2's crest proxy is **SUPERSEDED** for the production measure; it remains in the
record as the rejected alternative. The `tau` law (§2.3), the gain, the knobs, the
insertion point (§2.4) and the ±3 dB clamp are unchanged.

### 9.3 What Increment 1 shipped (P3.1)

`rust/src/aac_enc/fpe/tonality.rs` (new, 10 unit tests), plus
`thresholds.rs::init_threshold_tonal_f`, the `orchestrate.rs` init-loop wiring,
`FpeScratch` tau lanes, `EncoderConfig::with_tonality_strength`, and the
`AAC_WAV_TONALITY` hook in `aac_bench_wav` / `m7_audit_spectral`.

**Default-off is bit-identical *and* allocation-identical**: `tonality_strength =
0.0` (the default) reproduces all five FPE VBR-6 pins, the FPE VBR-5 hashes,
**and the 82 855 / 328 716 allocation counts**. `--engine q31` is untouched and
still matches its pins byte-for-byte. The parity arm is unaffected in CI.

A defect worth recording: `Encoder::new` re-validates the config by rebuilding it
and previously carried only `psy_engine` forward, so the first implementation of
`with_tonality_strength` was a **silent no-op whose only symptom was output
matching the default** — exactly the failure mode a default-off feature hides.
`tonality_strength` is now carried across the re-validation explicitly.

### 9.4 Measured results (strength 1.0 unless stated)

Byte deltas, 5 committed fixtures:

| fixture | VBR-5 | VBR-6 |
|---|---|---|
| m7-music | +2.49 % | +2.49 % |
| m7-speech-clean | −3.57 % | −3.59 % |
| m7-speech-pauses | −3.28 % | −3.23 % |
| m8-music-eroica | −2.96 % | −3.11 % |
| m7-music ×4 | +2.42 % | +2.43 % |

Tonal music spends more (tighter thresholds on tonal bands) and speech spends
less; both are the intended direction. **No bitrate change is a quality claim** —
decoder-backed validation remains blocked (D-6).

`tau` by band-index third (m7-music): **0.118 / 0.300 / 0.393** (low/mid/high).
With `Δ = 2.5 − 9·tau` dB that is **+1.4 / −0.2 / −1.0 dB**: the high third is
*tightened*, so the model cannot by itself collapse the VBR-6 top octave. The
`m7_audit_spectral` segmented-sine probe moves **+2.0 %** in total bytes at both
VBR-5 and VBR-6 (more bits on pure tones, never fewer). Per-segment attribution
is not available in-sandbox — the tool emits PCM offsets and its decode-side
spectral analysis is external, so the 19.8 kHz retention check still needs the
decoder (§5.3).

**Cost of enabling** (paired A/B, `taskset -c 2`, 9 alternating rounds × 5 reps,
median paired delta): **+5.10 % VBR-6**, **+6.18 % VBR-5**; per fixture +4.1…+8.0 %,
worst on speech (more block switches). Isolating the `10^Δ` gain showed it is
negligible — the two-pass SFM scan dominates. This exceeds the ~3 % predicted
from the micro-benchmark; the honest figure is the end-to-end one. A single-pass
variant is available (fixed absolute floor, or decimated lines) if the owner wants
the cost under 4 %.

### 9.5 Still open

- **D-6 unchanged**: no decoder-backed quality validation has been run.
- Increment 1 is **DRAFT FOR REVIEW — NOT ACCEPTED**; no pin was recorded and no
  gate was changed.
- Increment 2 (ISO 226 ATH, §3) is unstarted and remains a separate PR.
