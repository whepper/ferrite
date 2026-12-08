# Phase 3 P3.1 — narrow-band SFM characterization on short-window bands (VBR 2/4/6, transient-heavy material)

**Status:** EVIDENCE — report-only. No default, pin, gate, disposition, or encoder
behaviour is changed by this record. It is **not** an acceptance, a quality claim,
or a release gate.

**Baseline:** `main @ 8739351` (PR #95 merge).
**Branch:** `vibe/fpe-short-block-sfm-9b9503`.
**Date:** 2026-12-11.
**Artifact type:** reproducible measurement evidence (`docs/fpe/evidence/`).

## 0. Request this answers

Characterize the P3.1 SFM tonality model
([ADR-0006](../adr/0006-fpe-perceptual-upgrades.md) §2.2/§2.3) on the narrow
short-window bands — specifically the hypothesized `n = 2` bin bands — on
transient-heavy material, and compare the shipped behaviour against candidate
`band_width <= k` rules before any default moves.

## 1. Reproduction

```bash
cd rust

# Characterization matrix (report-only, ignored by default; asserts nothing).
cargo test --locked -p ferrite-aac --lib narrow_band_sfm_characterization_matrix \
    -- --ignored --nocapture

# Same matrix with the independent decoder arm.
AAC_DEC_BIN=/tmp/decoder-build/aac-dec \
cargo test --locked -p ferrite-aac --lib narrow_band_sfm_characterization_matrix \
    -- --ignored --nocapture
```

The harness is `rust/src/aac_enc/fpe/tests/sfm_narrow.rs`. It is `#[ignore]`d and
prints rows; the four ordinary gates in the same module run in default CI and
assert only structural facts (see §8). Runtime: **96.2 s** and **95.3 s** in two
complete runs (debug, 390 encode cells, 390 decodes, 13 fixtures × 3 VBR modes × 10 arms); every data row was
byte-identical between the two runs.

**Independent decoder provenance.** `aac-dec` was built from the published
reference clone `whepper/fdk-aac-reference` at
`026568cce3880c21dc745a85b004f902d819e62e`
(`cmake -S . -B /tmp/decoder-build -DCMAKE_BUILD_TYPE=Release -DBUILD_PROGRAMS=ON -DBUILD_SHARED_LIBS=OFF &&
cmake --build /tmp/decoder-build --target aac-dec -j 5`), binary SHA-256
`807ef849f0b6bbd87536575b7c624743a59d15439d5036bf2fc8c617395cff64`. This is the
same FDK lineage the CI `Independent AAC decode validation` job builds; it is
**not** byte-identical to that job's binary (different source commit and
platform), so the CI job remains the authority for release decode validation.
Decode success here requires a clean exit status **and** empty stderr **and** a
structurally valid 16-bit WAV with the expected rate/channel count (the M5.a
discipline, `rust/src/aac_enc/m5a_decode.rs`).

**Fixtures (all 48 kHz).**

| Fixture | Kind | Length | Channel count |
|---|---|---|---|
| `castanets` | synthetic, transient-heavy: ~6.5 Hz broadband clicks + 2.6/4.1/6.8 kHz decaying body | 2.5 s | 1 |
| `impulse-train` | synthetic, transient-heavy: single-sample impulses at 32 Hz, alternating level | 2.5 s | 1 |
| `percussive` | synthetic, transient-heavy: 65 Hz thump + 410 Hz crack + high-passed noise burst, 4 Hz | 2.5 s | 1 |
| `tonal` | control, steady state: 12-partial harmonic complex, slow vibrato, no transients | 2.5 s | 1 |
| `speech` | control: four syllables, three formants, fricative burst, noise-floored pauses | 2.5 s | 1 |
| `click-mono`, `impulse-mono`, `edge-mono`, `onset-stereo` | committed corpus transients | 0.5 s / 0.2 s / 0.25 s / 1.0 s | 1 / 1 / 1 / 2 |
| `music-stereo`, `speech-clean-stereo`, `speech-pauses-stereo`, `music-eroica-stereo` | committed corpus, first **120 000 samples/ch = 2.5 s** of each 10 s fixture | 2.5 s | 2 |

Synthetic content is LCG-seeded and peak-normalised (0.7 FS); a cell is
reproducible in isolation. The 2.5 s corpus slice matches the P3.2 ATH matrix
length so the two evidence sets are comparable; only **deltas** are read from it.

**Arms.** `tonal_off` (model off) and `tonal1_ath_off` / `tonal1_ath96`
(`tonality = 1.0` with the ATH arm off / the shipped `aac-convert` default at
96 dB SPL) are the references the request names. Candidates:
`neutral_le_2`, `neutral_le_3`, `neutral_le_4` (bands of `<= k` lines report the
**unity-gain** tonality `tau = 2.5/9`), `zero_le_4` (the same rule spelled
`tau = 0`, which is the *noise* end of the scale — the naive reading),
`damp_short_50` (short-window `tau × 0.5`), `cap_short_50` (short-window
`tau <= 0.5`), and `neutral_le_4_ath96` (the neutral rule on top of the shipped
default).

Every arm is the shipped chain with one **stated `tau` map** substituted at the
one site that computes the value, so no arm is a re-implementation:
`sfm_probe::start(policy)` installs a `#[cfg(test)]`-only thread-local policy that
`sfm_tonality_into` applies to the value it just computed
(`rust/src/aac_enc/fpe/tonality.rs:227`, `:370`). Production never compiles the
probe, and the shipped default path performs exactly the arithmetic it performed
before this record (proven by the pinned-hash gates in §7).

## 2. What the shipped code actually does on short-window bands

Path: `fpe/orchestrate.rs:456` (left) / `:493` (right) →
`tonality::sfm_tonality_into` → `thresholds::init_threshold_tonal_f` →
`TonalityParams::gain`.

1. **No short-block special case exists.** `sfm_tonality_into`
   (`fpe/tonality.rs:159`) is called once per window with that window's
   `wlen`-line spectrum (`128` lines short, `1024` long) and the same
   `&[u16]` band offsets the long path uses. The only difference between a short
   and a long band is `n = offsets[b+1] - offsets[b]`.
2. **Measure.** For band lines `x_j` (f64 power domain, scale-invariant):
   `SFM = geo_mean(x²)/mean(x²)`, `tau = clamp(ln(mean/geo)/(60 dB in nats), 0, 1)`
   (`fpe/tonality.rs:138-143`). Per-line powers are floored at
   `mean·2^-40` before the logarithm (`LINE_FLOOR_REL`), so one dominant line in a
   narrow band drives the geometric mean to the floor and `tau` toward 1.
3. **Guards.** `n < 2` (and a non-positive/non-finite power sum) short-circuit to
   `tau = 0` (`fpe/tonality.rs:174`).
4. **Law.** `K(tau) = tau·14.5 + (1-tau)·5.5`,
   `gain = 10^(clamp(1.0·(8.0 − K(tau)), −3, +3)/10)` (`fpe/tonality.rs:116`).
   The threshold lane computes `T_f = E_f · C_RATIO_F · gain`
   (`fpe/thresholds.rs:183`). `tau = 1` ⇒ **−3 dB** (tighter, bit cost);
   `tau = 0` ⇒ **+2.5 dB** (looser, masking risk); `tau = 2.5/9 ≈ 0.2778` ⇒
   **exactly 0 dB**.
5. **Measurement point.** Pre-TNS window spectrum, as recorded in the module doc
   (ADR-0006 §12 note); unchanged by this work.

### 2.1 Why `n = 2` was the suspected failure mode, and why it cannot occur

With `n` lines and one dominant line (the rest at the `mean·2^-40` floor) the
largest achievable `tau` is

```text
tau_max(n) = [ 40·(n−1)/n·ln2 − (1/n)·ln n ] / (60·ln10/10)
n = 2 → 0.978      n = 3 → 1.31 → clamped 1.0      n = 4 → 1.48 → clamped 1.0
```

so a 2-line band is *not* structurally prevented from reading "fully tonal"; the
question was whether real code ever hands it 2 lines. **It does not.** Every
scalefactor-band table in the repository has a minimum width of 4 lines, at every
supported rate and both block kinds:

```text
rate       long widths (min / first 6)      short widths (min / first 6)
8000       12  [12,12,12,12,12,12]          4   [4,4,4,4,4,4]
11025/12000/16000  8  [8,8,8,8,8,8]         4   [4,4,4,4,4,4]
22050/24000/32000/44100/48000/64000/88200/96000  4  [4,4,4,4,4,4]   4  [4,4,4,4,4,4(,8)]
```

`SfbConfig::new` (`sfb.rs:269-303`) derives offsets from those tables and only
truncates the **band count** at the lowpass line — it never narrows a band. The
exhaustive sweep in `shipped_layouts_have_no_band_narrower_than_four_lines`
(12 rates × 7 bitrates × 5 bandwidths × 2 block kinds) confirms
`min_short_width = 4`, `min_long_width = 4`.

## 3. Findings

**F1 — `n = 2` (and `n = 3`) short-window bands are structurally unreachable, so
both requested "skip" rules are exact no-ops.** 390/390 encode cells report
`n2 = 0` and `n3 = 0` band-windows on the short layout, and the candidate arms
`neutral_le_2` / `neutral_le_3` are **bit-identical to the shipped arm in 39/39
fixture × mode cells** (0.00 % bitrate delta, identical decoded PCM). This is a
structural result, not a coincidence of the fixtures: it follows from the tables
(§2.1) and is pinned by a gate. **A `band_width <= 2` or `<= 3` tuning rule
cannot change a single bit of output on any shipped configuration.**

**F2 — The narrowest reachable short bands are `n = 4`, they are 41.7–45.5 % of
all short band-windows, and they never read tonal.** At 48 kHz the first five
bands of `SHORT_48000` are 4 lines wide (5 of 12 active bands at VBR-4, 5 of 11 at
VBR-2). Measured over the short layout (`tonal1_ath_off` arm):

| Fixture | VBR | `n=4` mean `tau` | mean threshold shift | max `tau` | `tau>=0.9` |
|---|---|---|---|---|---|
| castanets | 2/4/6 | 0.050 | **+2.05 dB** | 0.329 | 0.0 % |
| impulse-train | 2/4/6 | 0.009 | **+2.42 dB** | 0.195 | 0.0 % |
| percussive | 2/4/6 | 0.042 | **+2.12 dB** | 0.392 | 0.0 % |
| music-stereo | 2/4/6 | 0.104 | **+1.56 dB** | 0.419 | 0.0 % |
| speech-clean-stereo | 2/4/6 | 0.080 | **+1.78 dB** | 0.278 | 0.0 % |
| music-eroica-stereo | 2/4/6 | 0.093 | **+1.66 dB** | 0.293 | 0.0 % |
| tonal (control) | 2/4/6 | 0.074 | **+1.83 dB** | 0.259 | 0.0 % |
| speech (control) | 2/4/6 | 0.110 | **+1.51 dB** | 0.368 | 0.0 % |
| click-mono / impulse-mono / edge-mono / onset-stereo | 2/4/6 | 0.002–0.105 | **+1.55…+2.49 dB** | ≤ 0.264 | 0.0 % |

The full 39-row table (every fixture × mode) is the `SFMTAU` output of the
reproduction command. **The `n = 4` class never exceeds `tau = 0.42`
(⇒ at most −1.3 dB of tightening) and never reaches the −3 dB tonal clamp.** The
hypothesized `tonality = 1.0` failure on narrow bands does not occur. What does
occur is the opposite: because a 4-line band of a percussive/impulsive window is
spectrally **flat**, SFM reads it as noise-like and the model **loosens those
bands by +1.5…+2.5 dB** — the maximum-boost direction. This is the model working
as designed (noise masks less, so code it coarser), and it is exactly where an
over-masking / pre-echo question belongs, because those are the lowest-frequency
bands of a transient window.

**F3 — Wide short bands are where the tonal clamp is actually reached, and only
at VBR 2/4.** On `n >= 5` short bands, 1.8–16.7 % of band-windows read
`tau >= 0.9` (⇒ −3 dB) at VBR-2/VBR-4 and 0.0 % at VBR-6, with mean `tau`
0.018–0.280. So the tight-threshold (bit-cost) side of the model lives on the
wide bands, and the loose side lives on the narrow ones.

**F4 — "Skip to neutral" must not be spelled `tau = 0`.** The shipped law maps
`tau = 0` to the **noise** end: `gain = 10^(2.5/10) = 1.778`, i.e. a **+2.5 dB**
relaxation. The exact unity-gain point is `tau = (k_neutral − k_noise)/(k_tonal −
k_noise) = 2.5/9 ≈ 0.2778`. The module documentation for the `n < 2` guard states
that such a band "reports `tau = 0` (unity gain: the flat ratio is left exactly
as-is)" (`fpe/tonality.rs`, guard at `:174`) — **that claim does not hold**: the
guarded band is relaxed by +2.5 dB, not left alone. The two readings of the same
candidate rule therefore move bitrate in **opposite directions** (measured, §4.2):
`neutral_le_4` **+0.30 %** median on transient material (removes the loosening,
costs bits), `zero_le_4` **−1.08…+0.28 %** (adds loosening, spends fewer bits).
Gate `neutral_tonality_is_not_the_zero_end_of_the_scale` pins the distinction.
**The documentation claim is reported here, not changed** — a doc/behaviour
correction to the guard is a shipped-source change and is not authorized by this
characterization request.

**F5 — Every real candidate's bitrate effect is small, and the model's own cost
is larger than any tuning's.** Per-arm ranges over the 39 fixture × mode cells
(delta against `tonal1_ath_off`):

| Arm | transient min / median / max | control min / median / max | decoded PCM identical to shipped |
|---|---|---|---|
| `neutral_le_2` | +0.00 / +0.00 / +0.00 | +0.00 / +0.00 / +0.00 | 39/39 |
| `neutral_le_3` | +0.00 / +0.00 / +0.00 | +0.00 / +0.00 / +0.00 | 39/39 |
| `neutral_le_4` | +0.00 / **+0.30** / +1.60 | −0.04 / **+0.29** / +0.59 | 6/39 |
| `zero_le_4` | −1.08 / +0.00 / +0.28 | −0.27 / −0.17 / +0.04 | 6/39 |
| `damp_short_50` | −0.59 / +0.00 / +0.04 | −0.11 / +0.00 / +0.02 | 30/39 |
| `cap_short_50` | +0.00 / +0.00 / +0.00 | +0.00 / +0.00 / +0.00 | 39/39 |
| `tonal1_ath96` (shipped default vs shipped model-off arm) | −32.95 / −4.45 / +0.00 | −21.68 / −10.87 / +0.01 | 6/39 |

For scale: the P3.1 model itself costs `−5.69…+1.39 %` (transient) and
`−3.90…+1.35 %` (control) against `tonal_off`, and the P3.2 ATH moves the same
cells by up to `−34.6 %`. **Any narrow-band tuning is an order of magnitude
smaller than the term it would be tuning, and two orders smaller than the ATH.**

**F6 — Independent decode validity holds for every cell and every arm; the
real candidates that do change output change very little.** 390/390 streams pass
the structural ADTS walk (no failures, no trailing bytes) and 390/390 decode
cleanly with the pinned reference `aac-dec` (empty stderr, valid 16-bit WAV,
correct rate/channels). Decoded-PCM identity against `tonal1_ath_off` and the
largest per-sample difference over the common length:

| Arm | identical cells | max diff RMS (LSB) | cell |
|---|---|---|---|
| `tonal_off` | n/a | not comparable: the comparison reference is arm index 1, which is encoded after `tonal_off` | — |
| `neutral_le_2`, `neutral_le_3`, `cap_short_50` | 39/39 | 0.00 | — |
| `damp_short_50` | 30/39 | 25.69 | impulse-train / VBR-6 |
| `zero_le_4` | 6/39 | 146.00 | music-eroica-stereo / VBR-2 |
| `neutral_le_4` | 6/39 | 215.52 | music-eroica-stereo / VBR-2 |
| `tonal1_ath96` | 6/39 | 684.48 | tonal / VBR-2 |

**F7 — Delay-aligned SNR and pre-onset error are not a usable discriminator on
this material, and that is recorded rather than hidden.** The aligned-SNR arm is
degenerate on impulses/percussive content: several low-VBR transient cells encode
to silence (SNR 0.00 dB by construction) and the global lag that minimises
squared error sits on a different local minimum than the perceptual alignment, so
castanets reads −1.4…−2.6 dB at every arm. The reported pre-onset RMS (512-sample
lead before each known attack) likewise moves by < 1 % between arms
(castanets ≈ 1293–1305 LSB, percussive ≈ 487–530 LSB). **Decoder-backed SNR/LSD
against the source stays unmeasurable in this environment** (D-6); the alignment-
free arm-to-arm decoded difference in F6 is the objective substitute, and it says
the tuning arms move the decoded signal only on cells that are already quiet
enough to matter little. Bit-reservoir recovery: 8 events, all on `speech` /
VBR-6, all on arms **including** `tonal_off` ⇒ not tuning-induced.

## 4. Data

### 4.1 Short-block coverage and narrow-band hit rates (`tonal1_ath_off`, VBR-4)

| Fixture | frames | short windows | short share | short band-windows | `n=2` | `n=3` | `n=4` (share) |
|---|---|---|---|---|---|---|---|
| castanets | 119 | 136 | 58.1 % | 1632 | 0 (0.000 %) | 0 (0.000 %) | 680 (41.67 %) |
| impulse-train | 119 | 728 | 100.0 % | 8736 | 0 | 0 | 3640 (41.67 %) |
| percussive | 119 | 80 | 49.7 % | 960 | 0 | 0 | 400 (41.67 %) |
| music-stereo | 119 | 160 | 42.6 % | 1920 | 0 | 0 | 800 (41.67 %) |
| speech-clean-stereo | 119 | 112 | 33.3 % | 1344 | 0 | 0 | 560 (41.67 %) |
| click-mono | 25 | 8 | 25.8 % | 96 | 0 | 0 | 40 (41.67 %) |
| onset-stereo | 49 | 16 | 25.0 % | 192 | 0 | 0 | 80 (41.67 %) |
| speech-pauses-stereo | 119 | 48 | 17.3 % | 576 | 0 | 0 | 240 (41.67 %) |
| speech | 119 | 16 | 12.1 % | 192 | 0 | 0 | 80 (41.67 %) |
| tonal | 119 | 8 | 6.4 % | 96 | 0 | 0 | 40 (41.67 %) |
| music-eroica-stereo | 119 | 16 | 6.4 % | 192 | 0 | 0 | 80 (41.67 %) |
| impulse-mono | 11 | 8 | 100.0 % | 96 | 0 | 0 | 40 (41.67 %) |
| edge-mono | 14 | 16 | 100.0 % | 192 | 0 | 0 | 80 (41.67 %) |

Short-block counts are identical for every arm and every VBR mode (block
switching is upstream of the psy model), so the table is representative. The
`n=4` share is 41.67 % at VBR-2/4/6 (5 of 12 active short bands) and 45.45 % at
VBR-2 for the narrower bandwidths.

### 4.2 Bitrate deltas, every fixture and mode (%, against `tonal1_ath_off`)

Negative = fewer bytes than the shipped model arm, positive = more.

| Fixture | VBR | `neutral_le_2` | `neutral_le_3` | `neutral_le_4` | `zero_le_4` | `damp_short_50` | `cap_short_50` | `tonal1_ath96` |
|---|---|---|---|---|---|---|---|---|
| castanets | 2 | 0.00 | 0.00 | +0.19 | −0.11 | 0.00 | 0.00 | −6.91 |
| castanets | 4 | 0.00 | 0.00 | +0.13 | −0.15 | 0.00 | 0.00 | −13.02 |
| castanets | 6 | 0.00 | 0.00 | +0.62 | −0.13 | −0.26 | 0.00 | −16.76 |
| impulse-train | 2 | 0.00 | 0.00 | 0.00 | 0.00 | 0.00 | 0.00 | 0.00 |
| impulse-train | 4 | 0.00 | 0.00 | 0.00 | 0.00 | 0.00 | 0.00 | 0.00 |
| impulse-train | 6 | 0.00 | 0.00 | +1.60 | −0.20 | −0.59 | 0.00 | −0.83 |
| percussive | 2 | 0.00 | 0.00 | +0.70 | −0.28 | 0.00 | 0.00 | −16.13 |
| percussive | 4 | 0.00 | 0.00 | +0.49 | +0.08 | 0.00 | 0.00 | −32.95 |
| percussive | 6 | 0.00 | 0.00 | +0.35 | −0.19 | −0.17 | 0.00 | −28.47 |
| tonal | 2 | 0.00 | 0.00 | +0.01 | 0.00 | 0.00 | 0.00 | −3.90 |
| tonal | 4 | 0.00 | 0.00 | +0.03 | +0.01 | 0.00 | 0.00 | −2.68 |
| tonal | 6 | 0.00 | 0.00 | −0.04 | +0.04 | 0.00 | 0.00 | −4.26 |
| speech | 2 | 0.00 | 0.00 | +0.31 | −0.18 | 0.00 | 0.00 | −19.06 |
| speech | 4 | 0.00 | 0.00 | +0.40 | −0.20 | 0.00 | 0.00 | −20.43 |
| speech | 6 | 0.00 | 0.00 | +0.39 | −0.25 | −0.01 | 0.00 | −21.34 |
| click-mono | 2 | 0.00 | 0.00 | +0.30 | −0.72 | 0.00 | 0.00 | −7.90 |
| click-mono | 4 | 0.00 | 0.00 | +0.35 | −1.06 | 0.00 | 0.00 | −14.10 |
| click-mono | 6 | 0.00 | 0.00 | +0.30 | −1.08 | 0.00 | 0.00 | −20.66 |
| impulse-mono | 2/4 | 0.00 | 0.00 | 0.00 | 0.00 | 0.00 | 0.00 | 0.00 |
| impulse-mono | 6 | 0.00 | 0.00 | +0.99 | 0.00 | 0.00 | 0.00 | −0.66 |
| edge-mono | 2/4 | 0.00 | 0.00 | 0.00 | 0.00 | 0.00 | 0.00 | 0.00 |
| edge-mono | 6 | 0.00 | 0.00 | +0.96 | 0.00 | 0.00 | 0.00 | −0.24 |
| onset-stereo | 2 | 0.00 | 0.00 | +0.72 | +0.28 | 0.00 | 0.00 | −3.60 |
| onset-stereo | 4 | 0.00 | 0.00 | +0.10 | 0.00 | 0.00 | 0.00 | −4.45 |
| onset-stereo | 6 | 0.00 | 0.00 | +0.34 | −0.29 | +0.04 | 0.00 | −11.71 |
| music-stereo | 2 | 0.00 | 0.00 | +0.59 | −0.15 | +0.02 | 0.00 | −6.45 |
| music-stereo | 4 | 0.00 | 0.00 | +0.52 | −0.04 | 0.00 | 0.00 | −6.11 |
| music-stereo | 6 | 0.00 | 0.00 | +0.44 | −0.16 | −0.11 | 0.00 | −10.25 |
| speech-clean-stereo | 2 | 0.00 | 0.00 | +0.44 | −0.22 | 0.00 | 0.00 | −16.15 |
| speech-clean-stereo | 4 | 0.00 | 0.00 | +0.22 | −0.21 | 0.00 | 0.00 | −21.68 |
| speech-clean-stereo | 6 | 0.00 | 0.00 | +0.45 | −0.25 | −0.07 | 0.00 | −20.86 |
| speech-pauses-stereo | 2 | 0.00 | 0.00 | +0.18 | −0.27 | 0.00 | 0.00 | −11.49 |
| speech-pauses-stereo | 4 | 0.00 | 0.00 | +0.21 | −0.22 | 0.00 | 0.00 | −15.82 |
| speech-pauses-stereo | 6 | 0.00 | 0.00 | +0.33 | −0.20 | −0.02 | 0.00 | −15.84 |
| music-eroica-stereo | 2 | 0.00 | 0.00 | +0.24 | −0.12 | 0.00 | 0.00 | +0.01 |
| music-eroica-stereo | 4 | 0.00 | 0.00 | +0.03 | −0.15 | 0.00 | 0.00 | −0.15 |
| music-eroica-stereo | 6 | 0.00 | 0.00 | +0.27 | −0.13 | −0.01 | 0.00 | −4.91 |

`neutral_le_4_ath96` (neutral rule on top of the shipped default) tracks
`tonal1_ath96` within ±0.5 % cells except `castanets` (−6.79/−12.97/−16.34 %) and
`percussive` (−15.35/−32.45/−27.92 %), where the ATH dominates and the neutral
rule shifts the result by ≤ 0.7 %.

### 4.3 Tonality distribution on the short layout, `n=4` vs `n>=5`
(`tonal1_ath_off`; `tau` is the computed value, the dB column is the shift
`tonality = 1.0` applies to it)

| Fixture | VBR | class `n=4`: n / mean `tau` / max / `>=0.9` | class `n>=5`: n / mean `tau` / max / `>=0.9` |
|---|---|---|---|
| castanets | 4 | 680 / 0.050 / 0.329 / 0.0 % | 952 / 0.187 / 1.000 / 9.3 % |
| impulse-train | 4 | 3640 / 0.009 / 0.195 / 0.0 % | 5096 / 0.040 / 1.000 / 3.1 % |
| percussive | 4 | 400 / 0.042 / 0.392 / 0.0 % | 560 / 0.111 / 1.000 / 7.9 % |
| music-stereo | 4 | 800 / 0.104 / 0.419 / 0.0 % | 1120 / 0.233 / 1.000 / 14.3 % |
| speech-clean-stereo | 4 | 560 / 0.080 / 0.278 / 0.0 % | 784 / 0.227 / 1.000 / 14.3 % |
| music-eroica-stereo | 4 | 80 / 0.093 / 0.293 / 0.0 % | 112 / 0.251 / 1.000 / 14.3 % |
| tonal (control) | 4 | 40 / 0.074 / 0.259 / 0.0 % | 56 / 0.173 / 1.000 / 14.3 % |
| speech (control) | 4 | 80 / 0.110 / 0.368 / 0.0 % | 112 / 0.200 / 1.000 / 14.3 % |

At VBR-6 the `>=0.9` share drops to 0.0 % in every cell (fewer, narrower bands
survive the bandwidth limit differently); the full per-mode rows are the
`SFMTAU` output. The same comparison on the **long** layout shows the head `n=4`
bands reading `tau = 0.056…0.153` (mean), i.e. the narrow-band behaviour is a
property of band width, not of block kind.

## 5. Recommendation

**Keep as-is. No narrow-band rule is warranted, and the `n = 2` rule the request
asked about is a no-op by construction.**

Grounds, in order of weight:

1. **The failure mode does not exist (F1).** There is no `n = 2` or `n = 3` band
   in any shipped configuration, at any supported rate and either block kind. A
   `band_width <= 2` or `<= 3` rule can only add a branch and a maintenance
   claim; it cannot change a bitstream. Measured as 39/39 bit-identical cells and
   proven structurally by the table sweep — no trade-off to weigh.
2. **Where the rule *could* fire (`n = 4`) the model is already behaving in the
   direction the design intends (F2).** The `n = 4` head bands of transient
   windows are spectrally flat, read `tau <= 0.42`, and are relaxed by
   +1.5…+2.5 dB — noise-like content coded coarser. Rendering them neutral
   (`neutral_le_4`) *raises* the bitrate by +0.30 % median (+1.60 % worst) with
   no measured benefit: decoded audio identical in 6/39 cells, 13 LSB RMS
   median where it differs, worst case 215 LSB RMS (music-eroica-stereo/VBR-2). Removing an intended behaviour at a bit cost is the wrong direction
   for a rule whose stated purpose was to *prevent* over-tonality.
3. **The alternative spelling is worse (F4).** `tau = 0` is the +2.5 dB noise end,
   so `zero_le_4` spends fewer bits by loosening those bands *further* — the
   masking-risk direction — and audits as −1.08 % on click-mono/VBR-6. Any future
   proposal must state which of the two it means, and the neutral constant
   `2.5/9` is the only defensible reading of "skip".
4. **The damped variants are inert on this material (F5).** `cap_short_50` is
   bit-identical in 39/39 cells; `damp_short_50` is identical in 30/39 with the
   largest movement −0.59 % (impulse-train/VBR-6). Neither buys anything
   measurable.
5. **Scale (F5).** The whole P3.1 model is worth −5.7…+1.4 % and the P3.2 ATH
   −34.6 % on the same cells; a narrow-band rule worth ≤1.6 % would be tuning
   noise inside a term already ratified on VBR-5/6 fixture evidence, and would
   invalidate every pinned stream for that gain.

**Recommended follow-ups (each its own request; none is authorized here):**

- **D-1 (documentation, low risk).** The `n < 2` guard is documented as "unity
  gain: the flat ratio is left exactly as-is" but applies `+2.5 dB`. Correct the
  doc claim, or decide deliberately whether a band that "carries no tonality
  information" should be neutral (`tau = 2.5/9`) instead of maximally relaxed.
  This is the only defect this characterization actually found, and it is a
  decision about *intent*, not a measurement gap.
- **D-2 (measurement, if quality work resumes).** Resolve the `n = 4` loosening
  question with a decoder-backed pre-echo metric on real percussive material at
  VBR-2/4, where `neutral_le_4` moves the decoded signal most
  (music-eroica-stereo 216 LSB RMS, `zero_le_4` 146 LSB RMS in the other
  direction). It requires the D-6 alignment work, not a tuning change.

## 6. What is not measured

- **Decoder-backed SNR / log-spectral distance against the source** (D-6, still
  unmeasurable here). F7 records the degenerate aligned-SNR arms rather than
  presenting them as quality evidence.
- **Perceptual (listening) evidence.** Nothing here is a quality claim; OD-11
  remains the standing limitation.
- **44.1 kHz.** Only 48 kHz was measured (short layout with the widest band set,
  `SHORT_48000`). 44.1 kHz shares the same 14-band short table shape and the same
  4-line floor; the structural F1 claim covers it by the table sweep, but no
  bitrate cells were encoded at 44.1 kHz.
- **Rates below 44.1 kHz.** No encode path exists (P3.2 ATH matrix, F1).

## 7. Shipped behaviour and gates

Nothing in the shipped library or CLI changed. The two library edits are
`#[cfg(test)]`-only:

- `fpe/tonality.rs`: the `sfm_probe` module (thread-local policy + accounting,
  `:227`), the `SHORT_WINDOW_LINES` layout label, and the probe calls inside
  `sfm_tonality_into`. `sfm_tonality_into` was restructured from early
  `continue`s to one labelled block that yields the same value per band, so the
  probe can account for every band; the arithmetic is unchanged.
- `fpe/tests/sfm_narrow.rs` + one `mod` line in `fpe/tests/mod.rs`.

Verification at this branch tip:

| Check | Result |
|---|---|
| `cargo test --locked -p ferrite-aac --lib aac_enc::fpe::` | **451 passed, 0 failed, 12 ignored** |
| `cargo test --locked -p aac-convert` | **all suites passed** (16 / 1 / 23+1 ignored / 6) |
| `production_f32_corpus_baseline_is_unchanged` (19 fixture pins) | **passed** |
| `production_default_profile_vbr6_music_baseline_is_unchanged` (`aac_bench_wav` VBR-6 pins) | **passed** |
| `rust/tools/check-licensing.sh` | **OK** (113 `rust/src` files carry the notice) |
| `git diff --check` | **clean** |
| `cargo fmt --all -- --check` | **unchanged baseline** — the repository already reports drift on 17 pre-existing files under the local `rustfmt 1.11.0-stable` (newer than CI's 1.99.1; the CI step is warning-only). The two files touched here are `rustfmt`-clean on their own. |

## 8. New ordinary gates (run in default CI)

All four are structural and cheap (1.3 s total):

- `shipped_layouts_have_no_band_narrower_than_four_lines` — the 12 rates × 7
  bitrates × 5 bandwidths × 2 block kinds sweep, asserting the width floor that
  makes F1 a fact rather than an observation.
- `neutral_tonality_is_not_the_zero_end_of_the_scale` — pins `tau = 2.5/9` as
  exactly unity gain and `tau = 0` as +2.5 dB (F4).
- `narrow_skip_rules_leave_the_stream_bit_identical` — encodes the castanets
  fixture at VBR-4 and asserts `neutral_le_2`, `neutral_le_3`, `zero_le_2`,
  `zero_le_3` are byte-identical to the shipped arm and never fire.
- `harness_drives_the_public_encoder_at_48k` — the P3.2 ATH-matrix control: the
  internal `PcmFeeder` + `StreamEncoder` drive is byte-identical to the public
  `Encoder` API for the percussive fixture at VBR-6, so the matrix measures the
  shipped path.

## 9. Provenance of this record

Measurements produced by the harness in this branch on 2026-12-11, two complete
matrix runs (390 cells each, 96.2 s and 95.3 s, debug) whose rows are byte-identical, plus the four gates. Raw output is the
`--nocapture` log of the command in §1; every number in §3/§4 is a direct field of
the `SFM` / `SFMSHORT` / `SFMLONG` / `SFMTAU` / `SFMTAULONG` rows. No artifact is taken from a
prior session, worktree, or model transcript. This record is DRAFT FOR REVIEW: it
is evidence, not an owner decision, not acceptance, and not implementation
authorization.
