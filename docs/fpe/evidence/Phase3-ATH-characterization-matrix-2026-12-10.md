# Phase 3 P3.2 — ISO 226 ATH characterization matrix (VBR 1–6, sample rates, content classes)

**Status:** EVIDENCE — report-only. No default, pin, gate, test, disposition, or
encoder behaviour is changed by this record. It is **not** an acceptance, a
quality claim, or a release gate.

**Baseline:** `main @ 1daed67` (PR #93 merge).
**Branch:** `vibe/ath-characterization-3dbd01`.
**Date:** 2026-12-10.
**Artifact type:** reproducible measurement evidence (`docs/fpe/evidence/`).

## 0. Request this answers

Characterize `tonality = 1.0 + ath @ 96 dB SPL` against `tonality = 1.0, ath off`
(and Q31 where useful) across VBR 1–6 and 8 / 16 / 22.05 / 32 / 44.1 / 48 kHz on
speech, tonal/music, and quiet-passage content; measure bitrate delta, frame-size
distribution, decode validity, and band-level impact; report findings **before**
changing any default.

## 1. Reproduction

```bash
cd rust
cargo test --locked -p ferrite-aac --lib ath_characterization_matrix -- --ignored --nocapture
```

The harness is `rust/src/aac_enc/fpe/tests/ath_matrix.rs` and is `#[ignore]`d, so
it never runs in CI and asserts nothing about bitrate. Its one ordinary gate,
`ath_matrix::internal_drive_matches_the_public_encoder_at_48k`, proves the
harness drives the shipped encode path (byte-identical to `Encoder` at 48 kHz).
Runtime: **22.6 s** (debug) for the 45 encode cells plus the analytic tables.

Reference command for the Q31 arm in the same run: the `ATHQ31` rows.

## 2. Findings

**F1 — Four of the six requested sample rates cannot be encoded at all.** This is
the dominant result and it is a product boundary, not a harness limitation.
`EncoderConfig` accepts twelve rates (`SUPPORTED_SAMPLE_RATES`), but:

- `Encoder::new` (`rust/src/aac_enc/encoder.rs:289-296`) rejects anything other
  than 44 100 / 48 000 Hz and 1–2 channels, returning
  `EncodeError::UnsupportedConfiguration`.
- `psy_config::cfg_text` (`rust/src/aac_enc/psy_config.rs:64-85`) carries
  committed FDK init-time snapshots only for `(44100|48000, pch)`, and
  **panics** on any other pair: `no committed config snapshot for 8000 Hz /
  32000 bit/s`.
- `aac-convert` states the same limit in user-facing terms:
  `unsupported sample rate {rate} Hz; supported rates are 44100 and 48000 Hz`
  (`rust/convert/src/lib.rs:401`).

So the ATH cannot be characterized at 8 / 16 / 22.05 / 32 kHz, and it also cannot
be characterized at 44.1 kHz through `Encoder` in a build without the 44.1 kHz
snapshots — the shipped set covers both, so 44.1 and 48 kHz are the only arms.
Sections 4 and 5 therefore report the analytic model behaviour at all six rates
and the measured behaviour at the two encodable ones. **If the low-rate axis
matters, adding those rates is a separate, larger project** (four new snapshot
pairs per rate, oracle-driven) and is out of scope here.

**F2 — On speech the ATH removes ≈19–23 % of the bitrate at every VBR mode.**
Uniform across VBR 1–6 and both rates (−18.81 % … −22.78 % mono). It is *not* a
low-VBR phenomenon: the reduction is already at its plateau at VBR-1/2 and grows
only slightly with bandwidth. The mechanism is visible in §6: the model floors
the low-level bands of pauses and low-energy passages, so the saving scales with
how much near-silent content the signal contains, not with the bitrate budget.

**F3 — On tonal/music content the ATH is close to inert in mono (−0.7 … −2.6 %)**
and **can increase** the bitrate in stereo (+5.50 … +11.92 % at 48 kHz,
VBR 2/4/6). This is the one measured behaviour that runs against the model's
intent, and it has a mechanism with direct evidence (F4).

**F4 — The ATH perturbs the MS decision.** The summed MS-mask population
(`SI_MS_MASK_{NONE,SOME,ALL} = 0/1/2` per band, `FrameSnapshot::mask_ones`) rises
whenever the ATH is active on decorrelated stereo: tonal 2552→2943 (+15.3 %),
2702→3334 (+23.4 %), 2726→3691 (+35.4 %) at VBR 2/4/6. More bands move to MS
coding, which costs more bits per band than the joint alternative, and on dense
tonal material at low VBR that outweighs the threshold savings. Speech shows the
same mask movement (+3.1 … +12.5 %) but the threshold savings dominate. Quiet
content shows no mask movement at all (mask identical). **Hypothesis, not
established:** the raised thresholds change the band-energy ratio test that
drives the MS decision. Confirming it needs a capture-level trace and is a
separate investigation.

**F5 — Quiet passages are the one content class where the model is mode-dependent,
and the dependence is safe.** Δ is −0.01 … −0.18 % at VBR 1–4 (the ATH is inert:
1 floored band, the 43–47 Hz band, +3 dB) and −0.26 … −6.07 % at VBR 5–6 (the
model retires the top octave: 78–93 % of floored bands are above 10 kHz). So at
the modes where bitrate pressure is highest, the model does nothing; where it
acts, it acts on the band edge the `ath_max_db_re_fs` cap was designed to bound.
**There is no low-VBR over-suppression failure mode in this data.**

**F6 — No frame collapses and no recovery is introduced.** In all 45 cells the
minimum ADTS frame size occurs exactly once — the flush frame — in both arms; no
cell develops a cluster of minimum-size frames. One cell (speech, 48 kHz,
VBR-6, mono) entered bit-reservoir recovery **once with the ATH off and zero
times with it on**, i.e. the model removed the only recovery event observed.
Every stream passed the independent ADTS walk (syncword, LC profile,
sampling-frequency index, channel configuration, `frame_length` accounting,
exact byte coverage): **45/45 `ok`, 110 or 119 frames as expected**.

**F7 — The ATH's reach is a top-octave and sub-100 Hz effect, in that order.**
Per-band crossover energy (the band power at which the ATH becomes the binding
floor, `E_cross = 16·ath_f/C_RATIO_F`):

| rate | bands | crossovers ≥ −40 dBFS | ≥ −30 dBFS | ≥ −20 dBFS | worst bands |
|---|---|---|---|---|---|
| 8000 | 40 | 2 | 1 | 1 | b0 23 Hz −11.0, b1 70 Hz −32.3 |
| 16000 | 43 | 2 | 1 | 1 | b0 31 Hz −11.0, b1 94 Hz −39.1 |
| 22050 | 47 | 2 | 1 | 1 | b0 22 Hz −11.0, b1 65 Hz −30.1 |
| 32000 | 51 | 2 | 1 | 1 | b0 31 Hz −11.0, b1 94 Hz −39.1 |
| 44100 | 48 | 5 | 2 | 1 | b0 43 Hz −18.3, b47 19.6 kHz −28.6 |
| 48000 | 46 | 5 | 2 | 0 | b0 47 Hz −20.9, b45 19.9 kHz −27.4 |

At every rate the *aggressive* end is the bottom band (20–47 Hz, where ISO 226
peaks at 60–75 dB SPL). The 12–20 kHz peak only exists from 32 kHz upward and
only dominates at 44.1/48 kHz, which is also why F5's top-octave result appears
only at VBR 5–6 (the only profiles wide enough to reach it). **This is the
analytically checkable answer for the four unencodable rates:** below 32 kHz the
model would have essentially no high-frequency reach and its only aggressive band
would be the 20–30 Hz one, which sits below the hearing threshold at the assumed
playback level in any case.

## 3. Q31 reference

Same content, Q31 arm with both models off (the only arm Q31 accepts):

| content | rate | VBR | Q31 bytes | FPE ath-off bytes | FPE ath-on bytes |
|---|---|---|---|---|---|
| speech | 44100 | 4 | 18 905 | 19 599 | 15 678 |
| speech | 44100 | 6 | 24 493 | 25 466 | 20 012 |
| speech | 48000 | 4 | 19 567 | 20 188 | 15 892 |
| speech | 48000 | 6 | 25 005 | 25 746 | 20 154 |
| tonal | 48000 | 4 | 10 328 | 10 353 | 10 238 |
| tonal | 48000 | 6 | 11 809 | 11 873 | 11 711 |
| quiet | 48000 | 4 | 25 806 | 25 632 | 25 629 |
| quiet | 48000 | 6 | 33 584 | 33 405 | 31 376 |

FPE with the ATH off sits +3.0 % (speech), +0.4 % (tonal) and −0.5 % (quiet) from
Q31 on this content; the ATH moves speech 19.4 % below Q31 at VBR-6. These are
synthetic signals, so the figures are **not** comparable with the FDK-fixture
numbers in the ADR (`−20.48 %` speech-clean, `−6.74 %` music at VBR-6) — only the
ath-on vs ath-off difference within a cell is meaningful.

## 4. Matrix — mono

`kbps` is bytes × 8 / duration; `p50`/`p95` are ADTS frame bytes (7-byte header included) for each arm;
`floored` counts band-windows in which the ATH term was the binding floor over all
long-block band-windows (`n × active`); `raise` is the largest threshold raise in
dB the model induced.

| content | rate | VBR | kbps off | kbps on | Δ% | p50 off | p50 on | p95 off | p95 on | floored | raise dB |
|---|---|---|---|---|---|---|---|---|---|---|---|
| speech | 44100 | 1 | 49.7 | 40.3 | −18.81 | 140 | 118 | 223 | 222 | 1156 (28.2 %) | 65.9 |
| speech | 44100 | 2 | 49.0 | 39.7 | −19.04 | 139 | 118 | 218 | 216 | 1156 (28.2 %) | 65.9 |
| speech | 44100 | 3 | 54.8 | 42.7 | −22.03 | 155 | 128 | 257 | 249 | 1514 (33.4 %) | 65.9 |
| speech | 44100 | 4 | 61.4 | 49.1 | −20.01 | 163 | 130 | 334 | 326 | 1603 (34.5 %) | 65.9 |
| speech | 44100 | 5 | 77.8 | 61.7 | −20.73 | 185 | 142 | 491 | 488 | 1963 (38.7 %) | 65.9 |
| speech | 44100 | 6 | 79.8 | 62.7 | −21.42 | 190 | 142 | 507 | 502 | 2055 (39.6 %) | 65.9 |
| speech | 48000 | 1 | 51.1 | 41.1 | −19.57 | 132 | 114 | 200 | 200 | 1251 (28.9 %) | 63.2 |
| speech | 48000 | 2 | 50.5 | 40.5 | −19.89 | 130 | 113 | 194 | 193 | 1251 (28.9 %) | 63.2 |
| speech | 48000 | 3 | 56.9 | 43.9 | −22.78 | 145 | 115 | 242 | 234 | 1551 (33.1 %) | 63.2 |
| speech | 48000 | 4 | 63.6 | 50.1 | −21.28 | 154 | 123 | 315 | 304 | 1649 (34.4 %) | 63.2 |
| speech | 48000 | 5 | 79.5 | 62.5 | −21.46 | 173 | 129 | 452 | 444 | 2042 (38.8 %) | 63.2 |
| speech | 48000 | 6 | 81.1 | 63.5 | −21.72 | 176 | 129 | 463 | 459 | 2141 (39.8 %) | 63.2 |
| tonal | 44100 | 1 | 25.5 | 25.2 | −1.27 | 73 | 72 | 83 | 81 | 1170 (28.2 %) | 53.8 |
| tonal | 44100 | 2 | 24.7 | 24.4 | −1.29 | 71 | 70 | 80 | 78 | 1170 (28.2 %) | 53.8 |
| tonal | 44100 | 3 | 28.2 | 27.9 | −1.02 | 80 | 80 | 89 | 88 | 1520 (33.2 %) | 53.8 |
| tonal | 44100 | 4 | 31.6 | 31.4 | −0.67 | 91 | 90 | 100 | 99 | 1628 (34.7 %) | 53.8 |
| tonal | 44100 | 5 | 36.8 | 36.4 | −1.15 | 102 | 103 | 117 | 116 | 2060 (40.2 %) | 53.8 |
| tonal | 44100 | 6 | 36.9 | 36.4 | −1.33 | 102 | 103 | 117 | 116 | 2169 (41.5 %) | 53.8 |
| tonal | 48000 | 1 | 26.6 | 25.9 | −2.62 | 70 | 69 | 83 | 77 | 1264 (29.0 %) | 52.6 |
| tonal | 48000 | 2 | 25.9 | 25.2 | −2.61 | 68 | 67 | 81 | 76 | 1264 (29.0 %) | 52.6 |
| tonal | 48000 | 3 | 29.4 | 29.0 | −1.46 | 78 | 77 | 90 | 87 | 1507 (31.9 %) | 52.6 |
| tonal | 48000 | 4 | 32.6 | 32.3 | −1.11 | 87 | 86 | 97 | 95 | 1624 (33.6 %) | 52.6 |
| tonal | 48000 | 5 | 37.3 | 36.9 | −1.00 | 97 | 96 | 111 | 109 | 2092 (39.4 %) | 52.6 |
| tonal | 48000 | 6 | 37.4 | 36.9 | −1.36 | 97 | 96 | 111 | 109 | 2210 (40.7 %) | 52.6 |
| quiet | 44100 | 1 | 57.4 | 57.3 | −0.17 | 164 | 164 | 201 | 200 | 58 (1.4 %) | 14.1 |
| quiet | 44100 | 2 | 55.7 | 55.6 | −0.15 | 156 | 156 | 197 | 193 | 58 (1.4 %) | 14.1 |
| quiet | 44100 | 3 | 62.5 | 62.4 | −0.18 | 178 | 178 | 222 | 222 | 58 (1.3 %) | 14.1 |
| quiet | 44100 | 4 | 75.1 | 75.0 | −0.15 | 218 | 218 | 253 | 251 | 58 (1.2 %) | 14.1 |
| quiet | 44100 | 5 | 94.6 | 94.4 | −0.26 | 277 | 277 | 300 | 299 | 269 (5.2 %) | 14.1 |
| quiet | 44100 | 6 | 96.3 | 95.8 | −0.44 | 282 | 280 | 302 | 308 | 377 (7.1 %) | 14.1 |
| quiet | 48000 | 1 | 58.6 | 58.6 | −0.02 | 157 | 157 | 168 | 167 | 25 (0.6 %) | 9.6 |
| quiet | 48000 | 2 | 56.4 | 56.3 | −0.09 | 151 | 151 | 163 | 162 | 25 (0.6 %) | 9.6 |
| quiet | 48000 | 3 | 67.9 | 67.9 | −0.01 | 182 | 182 | 208 | 208 | 25 (0.5 %) | 9.6 |
| quiet | 48000 | 4 | 80.8 | 80.8 | −0.01 | 218 | 218 | 241 | 242 | 25 (0.5 %) | 9.6 |
| quiet | 48000 | 5 | 102.9 | 101.8 | −1.14 | 277 | 272 | 301 | 299 | 265 (4.9 %) | 10.9 |
| quiet | 48000 | 6 | 105.3 | 98.9 | −6.07 | 282 | 265 | 307 | 280 | 384 (7.0 %) | 14.6 |

## 5. Matrix — stereo (48 kHz, decorrelated pair)

| content | VBR | kbps off | kbps on | Δ% | MS mask off | MS mask on | Δ mask |
|---|---|---|---|---|---|---|---|
| speech | 2 | 109.1 | 95.2 | −12.70 | 2302 | 2376 | +3.2 % |
| speech | 4 | 156.3 | 130.5 | −16.55 | 2374 | 2447 | +3.1 % |
| speech | 6 | 222.0 | 176.8 | −20.36 | 2463 | 2772 | +12.5 % |
| tonal | 2 | 67.8 | 75.8 | **+11.92** | 2552 | 2943 | +15.3 % |
| tonal | 4 | 77.6 | 84.8 | **+9.29** | 2702 | 3334 | +23.4 % |
| tonal | 6 | 89.5 | 94.5 | **+5.50** | 2726 | 3691 | +35.4 % |
| quiet | 2 | 122.0 | 122.1 | +0.01 | 1061 | 1061 | +0.0 % |
| quiet | 4 | 176.7 | 176.7 | −0.00 | 1067 | 1067 | +0.0 % |
| quiet | 6 | 242.2 | 234.8 | −3.06 | 1060 | 1060 | +0.0 % |

The stereo arm decorrelates the pair (delayed, attenuated right channel plus
independent noise) rather than duplicating the mono channel: a duplicated pair
makes the MS side channel digital silence and produced unrepresentative −6.8 %
tonal figures in a first pass, which is why the earlier L=R construction was
replaced.

## 6. Band-level impact

Share of floored band-windows by region, and the most frequently floored band:

| content | rate | VBR | bands hit | share <500 Hz | 500 Hz–10 kHz | >10 kHz | dominant band |
|---|---|---|---|---|---|---|---|
| speech | 48000 | 1 | 18 | 28 % | 38 % | 35 % | b0 47 Hz (116 windows, +49 dB) |
| speech | 48000 | 4 | 22 | 22 % | 29 % | 50 % | b0 47 Hz (116 windows, +50 dB) |
| speech | 48000 | 6 | 27 | 17 % | 22 % | 61 % | b0 47 Hz (116 windows, +50 dB) |
| tonal | 48000 | 1 | 13 | 9 % | 45 % | 46 % | b0 47 Hz (117 windows, +33 dB) |
| tonal | 48000 | 6 | 22 | 5 % | 25 % | 69 % | b45 19.9 kHz (118 windows, +28 dB) |
| quiet | 48000 | 1 | 1 | 100 % | 0 % | 0 % | b0 47 Hz (25 windows, +3 dB) |
| quiet | 48000 | 6 | 5 | 7 % | 0 % | 93 % | b45 19.9 kHz (119 windows, +9 dB) |

Reading: the floored proportion of band-windows is high on loud content (28–41 %)
but that is **not** proportional to the bitrate saved — tonal content floors 40 %
of band-windows and loses 1 %. Those bands were already receiving no bits; the
raise only formalizes it. Conversely the top-octave share grows monotonically
with bandwidth (35 % → 61 % for speech from VBR-1 to VBR-6), which is where the
actual bit movement is.

## 7. What is not measured

- **Decode-backed SNR and log-spectral distance.** Ferrite is encoder-only and no
  AAC decoder is provisioned in this environment (ADR-0006 D-6). The threshold
  raise in dB is reported instead: it bounds the spectral effect (a band must
  exceed a higher floor before it receives any bits) without a decoder.
  Decoder-backed validation remains the CI `Independent AAC decode validation`
  job and the open D-6 item.
- **Real programme material.** All content here is deterministic synthetic
  (LCG-seeded formant speech, harmonic complex, low-level noise floor). It is
  reproducible and covers the three requested classes, but its VBR overshoot is
  much larger than the FDK fixtures (VBR-1 mono speech lands at 50 kbps against a
  32 kbps nominal), so absolute bitrates are not comparable to the ADR tables —
  only the ath-on/ath-off delta within a cell is.
- **Short-block band statistics.** The probe reports the long layout; 30 of 45
  cells also exercised a short layout, whose totals are excluded from the
  percentage columns.
- **Allocation and timing.** Not measured; the model is unchanged by this record
  and default-off remains allocation-identical per the P3.2 report.

## 8. Recommendation

1. **No gating rule is warranted for VBR 1–4 at 44.1/48 kHz on this data.** Quiet
   content is inert there (−0.01 … −0.18 %), the model cannot reach the top
   octave below VBR-5, and no cell produced a minimum-size frame cluster or a
   new recovery event. The suggestion that low VBR modes might be
   over-suppressed is not supported: the ATH's effect is flat in VBR and tracks
   near-silent content instead.
2. **The one anomaly to resolve before widening the default is F4**, the MS-mask
   interaction that turns the model into a +5.5 … +11.9 % bitrate *increase* on
   decorrelated tonal stereo at VBR 2–6. It is content- and layout-dependent and
   was not visible on the mono arms or on the shipped fixtures. Recommended next
   step: repeat the stereo tonal cells on real music from the fixture corpus with
   the same instrument, and if the direction holds, investigate the band-energy
   ratio test in the MS decision as a candidate cause.
3. **The low-rate axis stays unmeasurable and needs its own decision.** Four of
   the six requested rates have no encode path; §2 F7 gives the analytic answer
   in the meantime (bottom-band only, no top-octave reach).

## 9. Changes in this record

- `rust/src/aac_enc/fpe/tests/ath_matrix.rs` — new report-only harness plus the
  `internal_drive_matches_the_public_encoder_at_48k` equivalence gate.
- `rust/src/aac_enc/fpe/tests/mod.rs` — registers the module.
- `rust/src/aac_enc/fpe/thresholds.rs` — `#[cfg(test)]` band-level probe
  (`ath_probe`) and its hook in `apply_pcm_floor_f`. The production expression is
  untouched (`*t = (*t / 16.0).max(p * floor_scale).max(a)`), the hook is
  compiled out of non-test builds, the accumulator is thread-local (so parallel
  tests cannot interleave), and it is inactive unless a test calls `start()`.
  No production observability, allocation, or bitstream change.
