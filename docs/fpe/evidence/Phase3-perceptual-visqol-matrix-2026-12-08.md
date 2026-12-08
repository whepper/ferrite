# Phase 3 — perceptual quality matrix: ViSQOL MOS-LQO of the shipped encoder lanes

**Status:** EVIDENCE — report-only. No library or CLI default, pin, gate, test, or
disposition is changed by this record. It is **not** an acceptance, a release gate,
or a substitute for a listening test.

**Baseline:** `main @ c39839b403665c352c564b88348e4bd238bcbc16` (PR #97 merge).
**Branch:** `vibe/perceptual-visqol-matrix-1f41fe`.
**Date:** 2026-12-08.
**Artifact type:** reproducible measurement evidence (`docs/fpe/evidence/`).

## 0. Request this answers

Score the shipped `main` encoder lanes with an objective perceptual metric and answer
two questions:

1. Does `tonality = 1.0 + ath @ 96 dB SPL` (the `aac-convert` 0.5.0 FPE default)
   **preserve or improve** MOS-LQO while **saving bits**?
2. Are there **regressions at VBR 2–4**?

Lanes measured: `fpe` default (`tonality=1.0 + ath@96`), `fpe` with ATH off
(`--no-ath`, tonality still 1.0, isolating the ATH), `fpe --no-perceptual`
(tonality 0, ATH off), and `q31` (the selectable numerical reference). VBR 2, 4 and 6
over the four in-repo 48 kHz fixtures plus two deterministic controls.

## 1. Toolchain: what is available, what had to be built

| Tool | Status | Detail |
|---|---|---|
| `visqol` | **BUILT FROM SOURCE, VERIFIED** | `google/visqol` @ `aeb3559fa982b9c40f4d6251c1086ba7ad34cd11`, Bazel 5.3.2 via bazelisk 1.31.0, `-c opt`. Binary SHA-256 `f778e9e043b3ddd0b7cee63ef395aedab7ebde013bcd0dedcf1be7ed9c3fdacf`. Conformance number 333, audio mode, SVR model `model/libsvm_nu_svr_model.txt`. |
| `peaq` / `peaqb` / `gstpeaq` | **NOT AVAILABLE — no ODG column** | See §1.2. No PEAQ number is reported anywhere in this record and no surrogate was substituted for one. |
| `ffmpeg` | absent | Not installed; not needed. |
| `aac-dec` | **BUILT FROM SOURCE** | FDK reference decoder, `whepper/fdk-aac-reference` @ `026568cce3880c21dc745a85b004f902d819e62e`, CMake `Release`, `-DBUILD_PROGRAMS=ON`. Binary SHA-256 `bbdcdcc8dfd84656936b108cb57d9ca96711c5469d9bb68337e36f9ae464cd37`. |
| Encoder | shipped CLI | `aac-convert` 0.5.0, `cargo build --release -p aac-convert` at the baseline above. |

### 1.1 ViSQOL build validation

The metric is only worth citing if the build reproduces upstream. Both checks were run:

- Upstream's own conformance suite on our build: `bazel test -c opt //:conformance_test`
  → **Executed 1 out of 1 test: 1 test passes** (its tolerance is `kTolerance = 0.0001`
  on published MOS-LQO values, `tests/conformance_test.cc:28`).
- Determinism: the same pair scored twice in separate processes returns identical
  values (`m7-music.fpe-dflt.vbr4` → 3.93234 both times; `eroica.q31.vbr6` → 4.54414;
  `quiet-passage.fpe-athon.vbr2` → 4.29128).

**Score ceiling.** An *identical* reference/degraded pair scores **MOS-LQO 4.7321**, not
5.0 — this is the audio-mode SVR mapping's own maximum. Every number below is therefore
on a 0–4.7321 scale and cells near the top of the table are compressed by construction.

### 1.2 PEAQ is not available in this environment (exact blockers)

The only maintained open-source PEAQ is GstPEAQ (`HSU-ANT/gstpeaq`), and it cannot be
built here:

- `src/peaq.c` and `src/gstpeaqplugin.c` include `<gst/gst.h>` and
  `<gst/base/gstadapter.h>`; `src/fftearmodel.c` and `src/movs.c` include
  `<gst/fft/gstfftf64.h>` (the FFT kernel is GStreamer's `gstfft`).
- The model objects are GObject types: `earmodel.h`, `fbearmodel.h`, `leveladapter.h`,
  `modpatt.h`, `movaccum.h`, `gstpeaq.h` include `<glib-object.h>`, and the sources use
  `g_object_new`, `g_type_register_static`, `GTypeInfo`, `GParamSpec`, `GValue`.
- This image (Debian 13, non-root) has **no glib, glib-object or GStreamer** headers or
  libraries, **no `pkg-config`**, and **no `apt`/`sudo`** (`sudo: The "no new
  privileges" flag is set`). `ldconfig -p` shows no `libgst*` and no `libglib*`.
- Building the missing stack from source (pkgconf → glib → GStreamer core →
  gst-plugins-base `gstfft`) is a large cross-project chain, not a clean install.
  Substituting a hand-written GLib/GObject shim or a replacement FFT would change the
  reference implementation itself, which is exactly the kind of substitution this
  record must not present as PEAQ.

Also considered and rejected: `pip` has no `peaq`, `peaqb` or `visqol` distribution.
DaQual `pypesq`/`pesq` are narrowband speech-only PESQ, not an audio-quality model, so
they would be a crude substitute rather than a second opinion.

**Consequence:** this record reports **ViSQOL MOS-LQO only**. It makes no ODG claim. Had
ViSQOL also failed to build, the outcome would have been a report of exactly the
blockers above with no quality numbers at all, per the task's instruction not to
substitute unflagged SNR.

## 2. Reproduction

All steps run from `docs/fpe/evidence/perceptual-matrix-2026-12-08/`. Only `numpy`,
`scipy`-free `numpy.fft` and `soundfile` are needed.

```bash
export PERCEPTUAL_CONTROLS=/tmp/perf/wav  PERCEPTUAL_WORK=/tmp/perf/work
python3 controls.py /tmp/perf/wav         # deterministic control fixtures
python3 run_matrix.py                     # 72 encodes + 72 decodes + alignment
python3 verify_align.py                   # envelope / onset / wide residual checks
python3 score_visqol.py                   # ViSQOL batch, audio mode -> MOS-LQO
python3 summarize.py matrix.csv           # join -> the table shipped here
```

Tool locations are environment overrides (`PERCEPTUAL_CONV`, `PERCEPTUAL_DEC`,
`PERCEPTUAL_REPO`, `PERCEPTUAL_VISQOL`, `PERCEPTUAL_MODEL`); defaults are the paths of
this run. **Reproduction verified:** the committed scripts were rerun into a clean
scratch directory and `matrix.csv` came out **byte-identical** to the shipped copy.

`controls.py` uses an explicit LCG (constants `1664525`/`1013904223`) rather than a
library RNG, so the control PCM is reproducible from its seed alone; the generated WAVs
were confirmed identical across two independent generations.

### 2.1 Corpus (6 items, all 48 kHz stereo, 10.0 s)

| Item | Source | Notes |
|---|---|---|
| `m7-music` | `rust/src/aac_enc/testdata/m7-music-stereo-48k.wav` | in-repo fixture |
| `speech-clean` | `rust/src/aac_enc/testdata/m7-speech-clean-stereo-48k.wav` | in-repo fixture |
| `speech-pauses` | `rust/src/aac_enc/testdata/m7-speech-pauses-stereo-48k.wav` | in-repo fixture |
| `eroica` | `rust/src/aac_enc/testdata/m8-music-eroica-stereo-48k.wav` | in-repo fixture |
| `percussion-transient` | `controls.py`, seed 20261208 | castanet/percussion bursts + click train, −1.0 dBFS peak, −34.0 dBFS RMS |
| `quiet-passage` | `controls.py`, seed 20261209 | −43 dBFS peak / −58.0 dBFS RMS segments: quiet chords, −90 dBFS noise floor, low-level modulated noise |

Fixtures are converted to 16-bit FLAC and **verified bit-exact losslessly** back to the
fixture PCM before encoding, so the reference scored against is exactly the repository
fixture. (An earlier iteration round-tripped through float and moved two fixtures by
1 LSB; that was caught, fixed, and the whole matrix rerun.)

### 2.2 Lanes as actually invoked

| Lane label | `aac-convert` flags | Active models (from the summary line) |
|---|---|---|
| `fpe-dflt` | `--engine fpe` | `FPE+tonality=1+ath@96` |
| `fpe-athon` | `--engine fpe --no-ath` | `FPE+tonality=1` |
| `fpe-noperc` | `--engine fpe --no-perceptual` | `FPE` (tonality 0, ATH off) |
| `q31` | `--engine q31` | `Q31` |

The lane identity is taken from `aac-convert`'s own summary line, not assumed.

## 3. Alignment: measured, not assumed

Reference = FLAC PCM; degraded = `aac-dec` output. The decoder emits
`471 × 1024 − 1744 = 480560` frames against 480000 reference frames, so the priming
delay must be removed explicitly before scoring.

- Global waveform NCC over ±8192 samples finds **lag = 1600 samples for all 72 streams**,
  in every lane, VBR and item (one constant codec delay, as expected from one
  encoder/decoder pair).
- After trimming, an independent residual search over **±4096 samples on the first 2 s**
  returns **argmax = 0 for 72/72** streams — the aligned pairs are not off by even one
  sample.
- 1 ms RMS-envelope cross-correlation of the aligned pairs peaks at **|lag| ≤ 4 ms**
  (72/72), which is the check that stays meaningful on noise-like percussion, where
  waveform NCC is legitimately weak (`ncc` 0.137–0.791 for `percussion-transient`
  against ≥ 0.940 for every other item).
- Onset agreement (first 1 ms frame above −30 dB re peak) is **0 ms for 66/72** streams.

The six exception cells are `percussion-transient` at VBR 2 and VBR 4, where the
detected onset lands 82–83 ms late and envelope NCC drops to 0.446–0.463. **This is
coding damage, not misalignment**, and it was verified as such: those same trimmed pairs
have residual lag 0 over ±4096 samples, so nothing is shifted; the first transient is
genuinely smeared below the detection threshold, because VBR hands this sparse content
only 17.1–24.0 kbps (§4). It is reported as a property of the measurement, not hidden.

## 4. Matrix: bitrate and ViSQOL MOS-LQO

Bitrate = ADTS bytes × 8 / 10 s. Every stream's ADTS was walked independently
(471 frames, 0 sync errors, walk terminated exactly at end-of-file) and decoded by
`aac-dec` with exit 0 and **empty stderr**.

| Item | VBR | fpe dflt kbps | MOS-LQO | fpe ath-off kbps | MOS-LQO | fpe --no-perceptual kbps | MOS-LQO | q31 kbps | MOS-LQO |
|---|---|---|---|---|---|---|---|---|---|
| `m7-music` | 2 | 89.61 | 3.1664 | 91.07 | 3.1659 | 90.27 | 3.1700 | 90.37 | 3.1697 |
| `m7-music` | 4 | 128.81 | 3.9323 | 131.05 | 3.9344 | 129.15 | 3.9306 | 129.54 | 3.9316 |
| `m7-music` | 6 | 195.75 | 4.6912 | 210.30 | 4.7143 | 205.18 | 4.7132 | 206.10 | 4.7144 |
| `speech-clean` | 2 | 51.78 | 4.6088 | 60.85 | 4.6126 | 62.80 | 4.6143 | 63.60 | 4.6161 |
| `speech-clean` | 4 | 62.52 | 4.6142 | 78.82 | 4.6247 | 81.41 | 4.6257 | 81.29 | 4.6254 |
| `speech-clean` | 6 | 80.38 | 4.7244 | 100.73 | 4.7292 | 104.46 | 4.7286 | 103.81 | 4.7290 |
| `speech-pauses` | 2 | 52.59 | 4.6338 | 60.69 | 4.6413 | 62.57 | 4.6442 | 63.11 | 4.6455 |
| `speech-pauses` | 4 | 64.61 | 4.6432 | 77.78 | 4.6517 | 80.26 | 4.6534 | 79.78 | 4.6536 |
| `speech-pauses` | 6 | 82.73 | 4.7198 | 99.90 | 4.7282 | 103.23 | 4.7277 | 102.20 | 4.7277 |
| `eroica` | 2 | 89.62 | 3.5344 | 89.64 | 3.5348 | 91.12 | 3.5365 | 91.13 | 3.5370 |
| `eroica` | 4 | 125.64 | 4.1460 | 125.77 | 4.1458 | 128.11 | 4.1408 | 128.18 | 4.1402 |
| `eroica` | 6 | 176.09 | 4.5094 | 186.70 | 4.5394 | 192.69 | 4.5433 | 193.46 | 4.5442 |
| `percussion-transient` | 2 | 17.05 | 2.1143 | 17.08 | 2.1143 | 17.45 | 2.1299 | 17.45 | 2.1299 |
| `percussion-transient` | 4 | 23.11 | 2.1407 | 23.22 | 2.1406 | 23.98 | 2.1439 | 23.98 | 2.1439 |
| `percussion-transient` | 6 | 67.56 | 4.6087 | 69.90 | 4.6099 | 72.48 | 4.6046 | 72.63 | 4.6048 |
| `quiet-passage` | 2 | 53.96 | 4.2913 | 53.98 | 4.2913 | 55.14 | 4.2923 | 55.15 | 4.2923 |
| `quiet-passage` | 4 | 71.11 | 4.5170 | 71.12 | 4.5170 | 72.46 | 4.5163 | 72.50 | 4.5163 |
| `quiet-passage` | 6 | 89.69 | 4.6271 | 91.90 | 4.6271 | 93.33 | 4.6278 | 93.39 | 4.6278 |

### 4.1 Deltas of the shipped default (`fpe-dflt`)

| Item | VBR | Δbits vs ath-off | ΔMOS-LQO vs ath-off | Δbits vs q31 | ΔMOS-LQO vs q31 |
|---|---|---|---|---|---|
| `m7-music` | 2 | -1.6 % | +0.0005 | -0.8 % | -0.0034 |
| `m7-music` | 4 | -1.7 % | -0.0021 | -0.6 % | +0.0007 |
| `m7-music` | 6 | -6.9 % | -0.0231 | -5.0 % | -0.0232 |
| `speech-clean` | 2 | -14.9 % | -0.0038 | -18.6 % | -0.0072 |
| `speech-clean` | 4 | -20.7 % | -0.0104 | -23.1 % | -0.0111 |
| `speech-clean` | 6 | -20.2 % | -0.0047 | -22.6 % | -0.0046 |
| `speech-pauses` | 2 | -13.3 % | -0.0075 | -16.7 % | -0.0117 |
| `speech-pauses` | 4 | -16.9 % | -0.0085 | -19.0 % | -0.0104 |
| `speech-pauses` | 6 | -17.2 % | -0.0084 | -19.0 % | -0.0079 |
| `eroica` | 2 | -0.0 % | -0.0004 | -1.7 % | -0.0025 |
| `eroica` | 4 | -0.1 % | +0.0001 | -2.0 % | +0.0058 |
| `eroica` | 6 | -5.7 % | -0.0301 | -9.0 % | -0.0348 |
| `percussion-transient` | 2 | -0.2 % | -0.0000 | -2.3 % | -0.0156 |
| `percussion-transient` | 4 | -0.5 % | +0.0001 | -3.7 % | -0.0031 |
| `percussion-transient` | 6 | -3.3 % | -0.0012 | -7.0 % | +0.0039 |
| `quiet-passage` | 2 | -0.0 % | +0.0000 | -2.2 % | -0.0010 |
| `quiet-passage` | 4 | -0.0 % | +0.0000 | -1.9 % | +0.0007 |
| `quiet-passage` | 6 | -2.4 % | -0.0000 | -4.0 % | -0.0007 |

## 5. Findings

**F1 — ViSQOL is available and validated; PEAQ is not, and no substitute was used.**
Built from source and confirmed against upstream's conformance suite (1/1 pass, 1e-4
tolerance) and by determinism. GstPEAQ's blockers are the exact missing
dependencies in §1.2. There is **no ODG column in this record**.

**F2 — The ATH saves bits in 18 of 18 cells and never improves MOS-LQO measurably.**
Isolated against the same-tonality lane (`fpe-dflt` vs `fpe-athon`): bitrate falls in
every cell (−0.0 % … −20.7 %; by VBR, median −0.9 % / −1.1 % / −6.3 %), while MOS-LQO
moves within **−0.0301 … +0.0005** (medians −0.0002 / −0.0010 / −0.0066). So the correct
statement is **"preserves quality while saving bits"** — with a systematic, very small
negative lean — and **not** "improves quality". The single largest MOS-LQO gain anywhere
in the matrix is +0.0058 (`eroica` VBR-4 vs q31), which is at the metric's noise level.

**F3 — Speech is where the ATH pays, and it pays there for free.**
`speech-clean` and `speech-pauses` give up **13.3–20.7 %** of bitrate for
**−0.0038 … −0.0104** MOS-LQO. This reproduces the P3.2 band-level result
([ATH matrix](Phase3-ATH-characterization-matrix-2026-12-10.md), F2: −18.8…−22.8 %) on
an independent metric, and shows the removed bands were inaudible to ViSQOL as well as
to the model.

**F4 — On music the ATH only bites at VBR-6, and that is where it costs the most.**
At VBR 2/4 on `m7-music` and `eroica` the ATH changes almost nothing (−1.7 % … −0.0 %
bits, |ΔMOS-LQO| ≤ 0.0021). At VBR-6 it removes 5.7–6.9 % of the bitrate and is
responsible for the largest single degradation in the whole matrix:
**−0.0301** (`eroica` VBR-6) and **−0.0231** (`m7-music` VBR-6). The direction matches
P3.2 F3/F4, which found the ATH perturbing the (dense, decorrelated) stereo music case
rather than only floored bands.

**F5 — Against `q31`, the shipped default is cheaper in 18 of 18 cells.**
`fpe-dflt` vs `q31`: −0.6 % … −23.1 % (medians −2.2 % / −2.8 % / −8.0 %) for
ΔMOS-LQO **−0.0348 … +0.0058** (medians −0.0053 / −0.0012 / −0.0062). Decomposing the
saving shows the ATH, not the tonality model, is doing the work:

- On speech the same-tonality/ATH-off lane is only 2.3–4.3 % cheaper than `q31`, while
the ATH adds a further 13.3–20.7 %, i.e. **≈ 70–90 % of the total saving versus `q31` is
  the ATH**.
- On `m7-music` the ATH-off lane is actually **0.8–2.0 % more expensive** than `q31`
  (`fpe-noperc` is 0.1–0.4 % cheaper, `|ΔMOS-LQO| ≤ 0.002`), so there the ATH is what
  turns a cost into a −0.6…−5.0 % saving.
- On `eroica`, `percussion-transient` and `quiet-passage` the ATH-off lane is already
  1.6–3.8 % below `q31` and the ATH adds 0.0–3.8 % on top.

**F6 — No material regression at VBR 2–4.**
Direct answer to question 2: nothing at VBR 2 or 4 is a regression in any meaningful
sense.

- Music at VBR-4 is **neutral to slightly positive**: `eroica` +0.0058, `m7-music`
  +0.0007 vs `q31`, at −2.0 % / −0.6 % bits.
- The worst VBR 2–4 cell in the matrix is **−0.0156** MOS-LQO
  (`percussion-transient` VBR-2 vs `q31`) for −2.3 % bits. Note both non-ATH lanes sit
  at that same value (2.1299), i.e. the gap is the model's, and this content is being
  starved to 17 kbps regardless of lane (§3).
- Speech at VBR 2/4 pays **−0.0072 … −0.0117** for **16.7–23.1 %** fewer bits, which is
  the intended trade and the best ratio in the matrix.

**F7 — What these numbers can and cannot say.** ViSQOL audio mode is deterministic
(repeat runs are identical, §1.1), so these orderings are real and reproducible. But the
SVR mapping is a *prediction* of subjective MOS with an error an order of magnitude
larger than every delta here: the spread between the worst and best lane in any single
cell is ≤ 0.035 MOS-LQO, and its ceiling for a perfect signal is 4.7321. The defensible
reading of F2–F6 is therefore **"no perceptually resolvable difference"**, not "quality
improved" and not "quality regressed". The bitrate differences, by contrast, are exact.

## 6. Recommendation

- **Keep the shipped default as-is.** Nothing here justifies a change, and nothing here
  justifies widening the models either. `tonality=1.0 + ath@96` buys 13–21 % on speech
  and 5–7 % on music at VBR-6 at a MOS-LQO cost that the metric cannot separate from
  zero.
- **If VBR-6 music quality matters more than bits**, `--no-ath` is the knob that
  recovers the largest measured MOS-LQO delta (up to +0.030 on `eroica`) for 5.7 % more
  bits. That is a user-facing option already, not a default change.
- **This record does not close D-6** (decoder-backed validation). It adds a perceptual
  metric to the decoder-backed evidence, but one metric, no ODG, no listening test, and
  6 items cannot close a validation gate.
- The follow-up that would actually settle F4 is PEAQ/ODG plus a listening test on real
  stereo music, i.e. the same conclusion P3.2 reached.

## 7. What is not measured

- **PEAQ / ODG** — unavailable (§1.2). No substitute reported as PEAQ.
- **Any listening test.** MOS-LQO is a prediction, not a subjective score.
- **`fono`-style or speech-mode ViSQOL.** Audio mode only; the lattice model is
  speech-mode-only and was not used.
- **44.1 kHz, mono, VBR 1/3/5, other bitrates.** Out of the requested matrix.
- **Statistical confidence intervals.** 6 items × 3 modes is a characterization grid,
  not a sample from a population; no CI is claimed. The per-cell metric is exact and
  deterministic, the corpus is not.
- **The FPE-vs-Q31 numeric difference on its own.** `fpe-noperc` is the closest lane to
  `q31`, and the two differ slightly (not bit-identically) in every cell; separating
  that from coding decisions is out of scope here.
- **Why** the ATH helps music at VBR-6 but costs MOS-LQO there. P3.2 F4 identified the
  MS-mask (`mask_ones` +15.3…+35.4 %) as the mechanism; this record measures the
  perceptual outcome and does not re-derive the mechanism.

## 8. Shipped behaviour and gates

**No production, test, pin, tolerance, CI or documentation-status file is modified by
this record** beyond adding this evidence page, its index/status registration, and the
reproducible harness directory. No default is changed; `aac-convert` 0.5.0 defaults and
ADR-0006 §9/§10 remain as they were.

Gates run on this branch (all green, recorded in the PR):

- `cargo test -p ferrite-aac --lib aac_enc::fpe::`
- `cargo test -p aac-convert`
- `rust/tools/check-licensing.sh`
- `git diff --check`

## 9. Provenance

| Field | Value |
|---|---|
| Baseline | `whepper/ferrite` `main @ c39839b403665c352c564b88348e4bd238bcbc16` |
| Branch | `vibe/perceptual-visqol-matrix-1f41fe` |
| Encoder | `aac-convert` 0.5.0 (`cargo build --release -p aac-convert`) |
| Decoder | `aac-dec`, `whepper/fdk-aac-reference @ 026568cce3880c21dc745a85b004f902d819e62e`, SHA-256 `bbdcdcc8dfd84656936b108cb57d9ca96711c5469d9bb68337e36f9ae464cd37` |
| Metric | ViSQOL `aeb3559fa982b9c40f4d6251c1086ba7ad34cd11`, conformance 333, audio mode + SVR, SHA-256 `f778e9e043b3ddd0b7cee63ef395aedab7ebde013bcd0dedcf1be7ed9c3fdacf` |
| Build | Bazel 5.3.2 (bazelisk 1.31.0), `-c opt`; GCC 14; Rust 1.100.0 |
| Environment | Debian 13 trixie container, 5 CPUs, non-root, no `apt`/`sudo` |
| Runs | 72 encodes, 72 `aac-dec` decodes, 72 aligned pairs, 72 ViSQOL scores; harness rerun reproduced `matrix.csv` byte-identically |
| Data | [`perceptual-matrix-2026-12-08/matrix.csv`](perceptual-matrix-2026-12-08/matrix.csv) (72 rows, all per-stream diagnostics) |
