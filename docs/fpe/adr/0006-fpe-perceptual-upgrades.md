# ADR-0006 — FPE-only perceptual upgrades: per-band tonality and frequency-dependent ATH

Status: **REVIEW REQUESTED (DRAFT)**. Date: 2026-12-09.
Baseline: `main @ b44ffd7` (PR #83 merged).

**Implementation status (appended, history preserved):** Increment 1 (P3.1
tonality) shipped in PR #85 — see §9. Increment 2 (P3.2 ISO 226 ATH) is
implemented on `vibe/fpe-ath-iso226-3dbd01` from `main @ f28d33c` — see §10.
Both are **default-off, opt-in, DRAFT FOR REVIEW — NOT ACCEPTED**; neither
records a pin nor changes a gate. §10.1 additionally corrects the curve values
quoted in §3.2/§3.3 (ISO 226:1987-era numbers vs the shipped ISO 226:2003
Table 1); the superseded tables are retained verbatim.

**Status amended 2026-12-16 (append-only, OD-41): the "REVIEW REQUESTED
(DRAFT)" status above and the "DRAFT FOR REVIEW — NOT ACCEPTED" wording in
§9–§11 describe the state as recorded on 2026-12-09 and are SUPERSEDED as the
current status by [OD-41](../assessment/ADR0006-OD41-perceptual-default-acceptance-2026-12-16.md):
the owner accepted both increments **as the shipped FPE default configuration**
(the OD-38 promotion stands) with documented limitations, and dispositioned
**D-6** as satisfied in its decoder-backed form. The listening-confirmation
item (OD-11) remains open and is not closed by that acceptance. See §11.5.
All earlier text is retained verbatim as historical record.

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

> **Amendment (2026-12-17, owner-authorised staged ATH fix): A-2 SUPERSEDED.**
> The unscaled insertion shipped on the premise that `E_f` is a power fraction of
> full scale. It is not: after Phase 2 P2.2 (OD-35) the exponent is the native
> float peak rule, `E_f = E_real·2^(-2m)` with `m = mdct_scale` over the whole
> element spectrum, so the unscaled ATH was referenced to the frame peak —
> measured 2026-12-17: a −80 dBFS 16 kHz tone coded in full alone yet removed
> (−49 dB) next to a −6 dBFS 1 kHz tone (and restored by `--no-ath`), white noise
> at near-constant bitrate from −80 to −20 dBFS RMS. §3.1 above already flagged
> that absolute level is "recoverable but not currently plumbed"; this amendment
> plumbs it. Corrected lane conversion, once per element at the final post-TNS
> `m`: `ath_lane[b] = ath_fraction[b] · G · 2^(-2m)`, with `G = 2N²` the shipped
> MDCT's band-energy gain (`2^21` long, `2^15` short; `fpe/constants.rs`,
> derived by Parseval and verified against the shipped kernel on white noise for
> both window shapes). The `−40 dB` cap still applies to `ath_fraction` in the FS
> domain before scaling; the floor kernel (`apply_pcm_floor_f`) is unchanged, and
> the ATH still does not track the per-window `energy_shift` accumulator — only
> the element exponent the energies themselves carry. The physical crossover
> (band power `16·ath_fraction/C_RATIO_F`, e.g. −64.6 dBFS at 1 kHz @ `L_ref` 96)
> is now invariant at every frame peak. The original A-2 text above is retained
> verbatim as history.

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

---

## 10. Increment 2 status — P3.2 ISO 226 ATH (implemented 2026-12-09)

**Status: IMPLEMENTED, DRAFT FOR REVIEW — NOT ACCEPTED; NO PIN RECORDED.**
Branch `vibe/fpe-ath-iso226-3dbd01` from `main @ f28d33c`. Default is **off**:
`ath_enabled = false` reproduces the pre-Phase-3 law bit-identically and
allocation-identically, so nothing in §5.1's hard gate changes.

### 10.1 Curve correction (recorded, not silently rebaselined)

§3.2's comparison table and §3.3's "binds below" table quote a curve whose top
octave reads 31.0 / 45.0 / 78.0 dB SPL at 14 / 16 / 20 kHz. Those are
**ISO 226:1987-era** values. The shipped table is the **ISO 226:2003 Table 1
`Tf`** column (31 one-third-octave points, 20 Hz–20 kHz, 78.5 dB down to
−6.0 dB), whose top octave is 12.3 / 18.4 / **40.2** dB. Both §3.2/§3.3 tables
are retained verbatim above as the record; this section replaces them as the
quantitative basis for the measurements below.

The correction is material, and it runs the *opposite* way to the risk §3.3
warned about:

- the uncapped 20 kHz fraction is `10^((40.2−96)/10) = 2.63e-6`
  (−55.8 dB re FS), not the 1.6e-2 (−17.5 dB) that 78.0 dB would have given;
- the curve's **maximum sampled** value is at the *bottom* of the spectrum
  (46.1 dB SPL in the 47 Hz band), not at 20 kHz;
- and no 48 kHz long-block band centre is anywhere near 20 Hz, so the extreme
  table entry is never sampled at all.

### 10.2 The cap is a ceiling, and it is measurable

`ath_max_db_re_fs` bounds the floor from above:
`db_re_fs = min(ath_db − L_ref, cap)`, `fraction = 10^(db_re_fs/10)`. Per-band
values at `L_ref = 96` on the 49-band 48 kHz long layout (band centres
computed from `SfbConfig::offsets()`), i.e. the "binds only for bands quieter
than" form of §3.3:

| Band centre | ATH (dB SPL) | Fraction | Binds below `E_f` |
|---|---|---|---|
| 47 Hz (band 0) | 46.1 | 1.01e−5 | −49.9 dB re FS |
| 141 Hz (band 1) | 20.1 | 2.57e−8 | −75.9 dB |
| 516 Hz (band 5) | 4.2 | 6.63e−10 | −91.8 dB |
| 1.03 kHz (band 10) | 2.6 | 4.52e−10 | −93.4 dB |
| 3.94 kHz (band 22) | −5.4 | 7.18e−11 | −101.4 dB |
| 10.1 kHz (band 32) | 13.8 | 6.04e−9 | −82.2 dB |
| 16.1 kHz (band 40) | 19.2 | 2.07e−8 | −76.8 dB |
| 19.9 kHz (band 45) | 39.6 | 2.28e−6 | −56.4 dB |

Sampled range: **−5.9 dB SPL (3.2 kHz) … 46.1 dB SPL (47 Hz)**, fractions
7.2e−11 … 1.01e−5. Every one of those is below the default `−40 dB` cap, which
is why the measured cap sweep is **exactly flat from `0` to `−40 dB`** (identical
bitstreams, not merely similar ones) and starts moving at `−50`, where the cap
first clips the 47 Hz band (1.01e−5 ≈ −49.9 dB). The cap therefore protects
against the *lowest* octave at VBR-4..6 and only reaches the top octave below
`−56.4 dB`. It is a band-edge safety valve, not a routine limiter.

### 10.3 What shipped (P3.2)

- `sfb.rs` — `ISO226_ATH_DB` (ISO 226:2003 Table 1), `iso226_ath_db()`
  (log-frequency interpolation, ends clamped, never extrapolated),
  `SfbConfig::ath_db()`. The per-band table is a **fixed `[f64; MAX_SFB_BANDS]`
  array**, following `SfbConfig::offsets`, so building a configuration allocates
  nothing for a default-off feature.
- `fpe/ath.rs` (new, 5 unit tests) — `AthParams { enabled, l_ref_db,
  max_db_re_fs }`, `fraction()` (finite guards, cap, `min(1.0)`),
  `fractions_into()`.
- `fpe/thresholds.rs` — `apply_pcm_floor_f(thr, pcm_f, ath_f, energy_shift)`
  gains the third `max` term, **unscaled** (decision A-2); the `ath_f` slice is
  empty when the model is off, so the law is byte-for-byte the pre-Phase-3 one.
- `fpe/orchestrate.rs` — one conversion per channel element (the curve is a
  property of the band, not the window), shared by every window of the advance
  mirror.
- `fpe/mod.rs` — `FpeScratch::{ath, ath_f}`, `set_ath(enabled, l_ref, cap)`
  (validates and clamps internally).
- `EncoderConfig::{with_ath, with_ath_level_reference, with_ath_max_db_re_fs}`
  plus getters, **all three forwarded through `Encoder::new`'s config rebuild**
  (the §9.3 silent-no-op defect class: dropping the cap alone would leave the
  model "enabled" with its only bandwidth protection gone).
- `AAC_WAV_ATH` / `AAC_WAV_ATH_LREF` / `AAC_WAV_ATH_CAP` in `aac_bench_wav` and
  `m7_audit_spectral`.
- Tests: 5 in `fpe/ath.rs`, 2 in `sfb.rs` (table shape/interpolation and
  per-configuration finiteness over 7 rates × 2 block kinds), 2 in
  `m5_pcm_floor.rs`: `p3_2_empty_ath_lane_is_the_identity` (the default-off
  proof at kernel level, against the law spelled out by hand) and
  `p3_2_ath_term_is_unscaled_and_third_max` (a scaled ATH would fail its
  shift-independence sweep).

**Default-off identity, verified:** all five FPE VBR-6 pins
(`35c8167c9b8262d3`, `46900cd59ef17570`, `53cc26955da0f0bc`, `8d760a384343253c`,
`3d747d4c6d0c17a0`), the FPE VBR-5 hashes (`47177051c2ef4351`,
`6ad93d05bcc601ae`, `d16b416c67d28a5b`, `fff0d3570a756ef5`,
`b55c140e6f7929cb`), and the allocation counts `82 855 / 328 716` — all
byte-identical to `main` (`git stash` A/B on the same machine). `--engine q31`
still matches its committed pins at VBR-5 and VBR-6.

**Cost of enabling, isolated:** with the model enabled but inert
(`AAC_WAV_ATH_CAP=-1000`, output bit-identical to off) the allocation count is
**+1 per encode** — one `ath_f` sizing, reused for every frame — and the x4
fixture's median encode time is **−0.14 %** (6 alternating paired rounds × 8
reps on one pinned core; i.e. under the noise floor, as expected for 49·2
`powf` per element-frame ≈ 2 µs on a ≈210 µs frame).

### 10.4 Measured bitrate (cap `−40 dB`, `L_ref` 96)

Byte deltas vs the default-off baseline; `tonality` is §9's increment at
strength 1.0, measured in the same build:

| fixture | VBR-5 off | ATH | ATH+tonality | tonality | VBR-6 off | ATH | ATH+tonality | tonality |
|---|---|---|---|---|---|---|---|---|
| m7-music | 249 750 | −5.64 % | −3.45 % | +2.49 % | 255 570 | −6.74 % | −4.58 % | +2.49 % |
| m7-speech-clean | 128 503 | −19.62 % | −22.18 % | −3.57 % | 130 094 | −20.48 % | −23.02 % | −3.59 % |
| m7-speech-pauses | 126 964 | −16.62 % | −19.20 % | −3.28 % | 128 606 | −17.34 % | −19.85 % | −3.23 % |
| m8-music-eroica | 233 301 | −3.78 % | −6.38 % | −2.96 % | 240 063 | −6.09 % | −8.62 % | −3.11 % |
| m7-music ×4 | 993 713 | −5.50 % | −3.40 % | +2.38 % | 1 017 239 | −6.57 % | −4.47 % | +2.43 % |

The two models compose without interference (the ATH acts on the floor, the
tonality gain on the init ratio) and the combined arm is always cheaper than
either alone on speech and cheaper than off everywhere.

**These are not quality claims.** A −17…−20 % cut on speech is large, and
decoder-backed validation remains blocked (D-6). What the numbers do establish
is the mechanism: the ATH only raises floors for bands already below the
standard's hearing threshold at the assumed playback level, so the discarded
bits are the ones the model argues are inaudible — and the cap decides how
strongly it may argue.

**Cap sweep** (VBR-6 total bytes, same five fixtures): `0 dB` and `−20 dB` are
bit-identical to `−40 dB`; `−50` moves within ±3 bytes (the 47 Hz band);
`−60`, `−70`, `−80` recover 0.3 %, 2.1 %, 3.4 % of the baseline respectively
(e.g. m7-music 238 343 → 239 117 → 243 274 → 248 066 against 255 570 off).
The default therefore sits on a plateau; tightening the cap is a
bandwidth-safety dial, not a bitrate dial.

### 10.5 Top-octave retention

`m7_audit_spectral` (8 segmented sines, 10 kHz…20.2 kHz, VBR-6) moves
**11416 → 11200 bytes (−1.9 %)** at the default cap, and −2.0 % at every cap
from `−40` to `−80`: the probe is insensitive to the cap. Per-frame ADTS sizes
show the 19.8 kHz segment retaining ~99 % of its bytes, which is the expected
result and the important one — a 0.5-amplitude tone is far above the ATH, so
the model raises floors rather than deleting content. Per-segment spectral
attribution still needs the decoder (§5.3); the tool emits PCM offsets and its
decode-side analysis is external.

### 10.6 Still open

- **D-6 unchanged**: no decoder-backed quality validation has been run. The
  large speech bitrate cuts are the specific thing to check there first.
- Increment 2 is **DRAFT FOR REVIEW — NOT ACCEPTED**; no pin recorded, no gate
  changed.
- The cap default is the ratification value, not a tuned one. §10.4 says it sits
  on a plateau at 48 kHz; a low-rate configuration (8 kHz, where the first band
  centre is ~8 Hz) *does* reach the cap and is not covered by this measurement.
- P3.3 (envelope retune of `max_cut_db`/`max_boost_db`) remains unstarted.

---

## 11. `aac-convert` tool default (owner decision, 2026-12-09)

**Decision: the `aac-convert` CLI runs both models by default on its FPE arm
(`tonality_strength = 1.0`, ATH on, `L_ref = 96 dB SPL`), and keeps both off on
`--engine q31`.** This is a **tool-level default**, not a model acceptance and
not a change to the encoder library.

What this section records, and what it deliberately does not:

- **The library is unchanged.** `ferrite-aac`'s default constructors
  (`EncoderConfig::new` / `EncoderConfig::stereo_48k_adts`) and every
  `aac_convert` library entry point still build the baseline
  configuration. Only the CLI's argument resolution changed, so a library
  caller cannot be affected by this choice.
- **Increments 1 and 2 remain DRAFT FOR REVIEW — NOT ACCEPTED** (§9, §10). No
  gate is closed, no `q31_tol` or parity record is touched, and the
  decoder-backed validation item (D-6) is still open — which is why the opt-out
  exists and is byte-exact.
- **`--no-perceptual` is the documented route back to the pre-decision output**
  (`--tonality 0 --no-ath` is the equivalent spelling). It is verified
  byte-identical to the baseline in `rust/convert/tests` and, in this change,
  against a `main` build of the tool.
- **`--engine q31` is untouched**: with no perceptual flags it produces
  byte-identical output to the previous build and to the library reference.

### 11.1 The rebaselined pins (recorded, not silently updated)

Three `rust/convert/tests/batch.rs` `cli_*` assertions pinned the **default
output size** of the tool. They are the only pins affected, and each was
re-recorded with the new value while the historical value stays asserted through
`--no-perceptual` (`cli_batch_no_perceptual_reproduces_the_baseline`):

| Pin | Before | After | Baseline still pinned via |
|---|---|---|---|
| `batch:` header lane label | `FPE` | `FPE+tonality=1+ath@96` | `--no-perceptual` |
| `ok a.flac -> a.m4a` bytes (stereo fixture) | 1884 | 1839 | `--no-perceptual` |
| same, verbose `ok` line | 1884 | 1839 | `--no-perceptual` |

Two `metadata.rs` CLI tests that compared CLI output against the *library*
default now pass `--no-perceptual`, so they keep testing `--no-tags` semantics
against an apples-to-apples reference instead of silently re-pinning.

### 11.2 Behaviour table (what the CLI now does)

| Invocation | tonality | ATH | `©too` / summary label |
|---|---|---|---|
| *(no flags)* | 1.0 | on @96 | `Ferrite <v> (FPE+tonality=1+ath@96)` |
| `--ath-lref 108` | 1.0 | on @108 | `Ferrite <v> (FPE+tonality=1+ath@108)` |
| `--no-ath` | 1.0 | off | `Ferrite <v> (FPE+tonality=1)` |
| `--tonality 0` | 0.0 | on @96 | `Ferrite <v> (FPE+ath@96)` |
| `--no-perceptual`, `--tonality 0 --no-ath` | 0.0 | off | `Ferrite <v> (FPE)` |
| `--engine q31` | 0.0 | off | `Ferrite <v> (Q31)` |

Conflicting opt-outs are refused (exit 2, no output file): `--ath` with
`--no-ath`, `--ath-lref` while the ATH is off, `--no-perceptual` with any
explicit perceptual flag, and an explicit model request on `--engine q31`.

### 11.3 Open items (unchanged by this decision, now on the default path)

- **D-6**: no decoder-backed quality validation has been run. The default FPE
  arm now exercises both models on every conversion, so this is the item to
  close first; `--no-perceptual` is the escape hatch until then.
- The ATH cap (`-40 dB` re full scale) is not exposed as a CLI flag; §10.2
  explains why it does not bind at 48 kHz.
- P3.3 (envelope retune of `max_cut_db`/`max_boost_db`) remains unstarted, and
  would change the default arm's output when it lands.

---

### 11.4 Library-level promotion — OD-38 (2026-12-16, append-only)

**The `ferrite-aac` library default now carries both models, and §11's
"the library is unchanged" premise is SUPERSEDED by that owner decision.** The
OD-38 promotion sets `EncoderConfig::new` / `EncoderConfig::stereo_48k_adts`,
`TonalityParams::default` / `AthParams::default`, `FpeScratch`'s default and
`aac_convert::PerceptualOptions::default` to `tonality_strength = 1.0`, ATH on,
`L_ref = 96 dB SPL`. What changed is only the *default configuration*: no model,
constant, table, threshold law, rate-control rule or Q31 kernel was touched, and
§9/§10 stay DRAFT FOR REVIEW — NOT ACCEPTED. Q31 remains default-off for both
models and still refuses an explicit request. The opt-out
(`tonality_strength = 0.0` + ATH off, i.e. `aac-convert --no-perceptual`) is
asserted byte-identical to the pre-OD-38 FPE stream over the 15-material
`r21b_p0b` corpus and over the four committed 48 kHz WAV fixtures. Full record:
[`assessment/Phase2-OD38-library-perceptual-default-2026-12-16.md`](../assessment/Phase2-OD38-library-perceptual-default-2026-12-16.md).
§11's text above is retained verbatim as the 9 December 2026 record.

### 11.5 Acceptance of the increments as the shipped default — OD-41 (2026-12-16, append-only)

**Both increments are now OWNER ACCEPTED as the shipped FPE default
configuration, and §11.3's "D-6 remains open" bullet is DISPOSITIONED by this
acceptance.** The full record is
[`assessment/ADR0006-OD41-perceptual-default-acceptance-2026-12-16.md`](../assessment/ADR0006-OD41-perceptual-default-acceptance-2026-12-16.md).
In brief:

- **Default kept.** The OD-38 configuration (`tonality_strength = 1.0`, ATH on,
  `L_ref = 96 dB SPL`) for both the `ferrite-aac` library and `aac-convert`
  stands. Reverting to opt-in was considered and not chosen.
- **Evidence accepted as-is.** Phase 3 matrix: the ATH saves bits in 18/18
  cells for −0.0301…+0.0005 MOS-LQO movement; every lane spread ≤ 0.035 —
  "no perceptually resolvable difference", not an improvement claim. Known
  costs carried verbatim: ATH `eroica` VBR-6 −0.0301 MOS-LQO; speech pays
  13.3–20.7 % bitrate for ≤ 0.0104 MOS-LQO; tonality ≈ +5–6 % encode time.
- **D-6 closed in its decoder-backed form.** Its premise — validation blocked
  on decoder provisioning — no longer holds: the Phase 3 matrix was scored
  from reference-`aac-dec` decodes (72/72, residual lag 0), and CI now runs a
  gating decoder-backed job (`aac-dec` built from public history) plus
  FFmpeg decoded-fidelity regressions (PRs #168/#170). D-6 never covered
  listening confirmation; **OD-11 remains open** (no trials run, key sealed).
- **Limitations unchanged:** quality evidence is four 48 kHz stereo fixtures
  and one metric (ViSQOL); 44.1 kHz/mono perceptual quality unmeasured; the
  ATH↔M/S threshold-basis anomaly is root-caused and deliberately unfixed
  (`--no-ath` removes it); P3.3 remains unstarted and would need its own
  decision.
- **No code changed by this subsection.** §9/§10/§11.3 texts above are
  retained verbatim as the historical record of their dates.

## 12. Review notes (2026-12-08)

- **Tonality measurement point (deviation recorded).** §2.2 specifies spectral
  flatness on the **post-TNS** f64 spectrum. The shipped P3.1 measures SFM in
  the threshold-init loop of
  [`fpe/orchestrate.rs`](../../../rust/src/aac_enc/fpe/orchestrate.rs)
  (`sfm_tonality_into` runs before the TNS block), i.e. on the pre-TNS spectrum
  that the init consumes. This is recorded as a deviation, not changed here:
  moving the measurement would move the enabled arm's output and require
  re-measurement. The default/parity path is unaffected because the model is
  off. The same note is carried in `fpe/tonality.rs`'s module docs.
- **Record dates.** The Phase 3 entries are dated 2026-12-09 here and in
  STATUS.md, while the commits that carry them are timestamped 2026-12-07
  23:41 and 2026-12-08 00:52 (+01:00), and STATUS.md's header says
  2026-12-06. The dates are retained as recorded rather than silently
  rewritten; an owner correction should set the authoritative date.
