# FPE vs Q31 Objective Metrics Report — post-M6 bundle, phase 2 (OD-10)

**Lifecycle: EVIDENCE — OBJECTIVE MEASUREMENTS COMPLETE. Not acceptance, not a gate
closure, not implementation authorization, and not an engine promotion.**

| Field | Value |
|---|---|
| Artifact type | Objective-metrics evidence report (post-M6 bundle, phase 2) |
| Identifier | `FPE-OD10-objective-metrics-report-2026-12-02` |
| Date | 2026-12-02 |
| Authorization | **OD-10** — explicit owner statement in the project conversation, 2 December 2026 (recorded per the OD-4 precedent; see §1) |
| Ferrite baseline | `whepper/ferrite`, branch `docs/fpe-m6-review-remediation`, HEAD `737373cec872ef5bcdfd18faae0f9ebfc539da51` (tree `19dd43c4008a9d583691f8edf19036af5a4d2529`; `rust/` tree `0e80659066f0d02789b10b63b2a98fa034ac2939`) |
| Reference platform | Apple M5, `aarch64-apple-darwin`, Rust/Cargo 1.99.1, `--release` |
| Independent decoder | `aac-dec` from `whepper/ferrite` @ `da00af1ca9624a213fb53c9ac52f6fec55e9b2af` (the decode-validation CI decoder) |
| Evidence archive | private workbench `whepper/ferrite-fpe-workbench`, branch `archive/od10-post-m6-metrics-2026-12-02`, batch `artifacts/evidence/2026-12-02-od10-post-m6-metrics/` |
| Runs | 2 complete executions of the full matrix; 0 hash differences, 0 metric differences |
| Engine defaults | **Q31 remains the production default and numerical reference.** Nothing in this report changes a default. |
| Revision | **Rev 2, 2026-12-02** — two measurement-description corrections, no measurement change: the §6.5 mechanism-census row now states the audited split (120 identical-input + 18 compound shift-branch rows) and the §5.3 segmental-SNR clamp note now gives the measured clamp census (it previously carried a placeholder figure). Rev 1 SHA-256 `b30230e02e3ad2ffa8c7e52f8b73cf8a497eadaddf992b0d792c7b584ef88b40`; every number in the results tables is unchanged. |

---

## 1. Scope and authorization (OD-10)

**OD-10 was granted by an explicit owner statement in the project conversation on
2 December 2026**, in the same terms as the OD-4/OD-5/OD-6/OD-7/S1–S5 grants and
recorded here per the OD-4 precedent: an explicit owner statement in the project
conversation, bounded by the recorded scope, registered in this repository.

The owner's statement assigned *post-M6 bundle phase 2 — objective quality
metrics*. Its recorded bounds, taken from the same statement, are:

- the public Ferrite repository is **read-only** except for one final documentation
  registration (this report plus its `INDEX.md`/`STATUS.md` entries), submitted as a
  branch and pull request and **not merged** by the implementing agent;
- the measurements themselves are produced and archived in the **private
  `whepper/ferrite-fpe-workbench`**;
- **Q31 stays the production default**;
- no Ferrite production, test, pin, monitor, tolerance or CI file is touched;
- the four untracked WP1/WP2 reports in `docs/fpe/assessment/` stay untracked and
  untouched;
- no reset, clean, force-checkout or stash operation is performed;
- any conflict stops the work and is presented to the owner.

**What OD-10 authorizes is measurement and its archive, not acceptance.** This
report is evidence: it closes no gate, accepts no milestone, authorizes no
implementation, and does not promote the FPE engine. M4.5, M5 and M6 acceptance
continue to rest, per [STATUS.md](../../STATUS.md), on the post-M6 independent review
plus the metrics and listening phases of the post-M6 bundle. **This document is the
metrics phase's objective-measurement half only**; it is not a listening test and
makes no claim about perceptual quality.

---

## 2. Baseline, environment, and the one harness-side delta

### 2.1 Baseline

Measurements were taken at Ferrite HEAD `737373cec872ef5bcdfd18faae0f9ebfc539da51`
(branch `docs/fpe-m6-review-remediation`, the OD-9 review-remediation commit based on
`origin/main @ 14f1121`, the squash of PR #32). That commit changes **only**
`docs/fpe/*` and two test-only files (`rust/src/aac_enc/fpe/tests/audit.rs`,
`rust/src/aac_enc/fpe/tests/m6_preecho_state.rs`). **No production source differs
between this baseline and the post-M6 merged state.**

The working tree was verified clean at the start and at the end of the work apart
from the four pre-existing untracked WP1/WP2 reports and the pre-existing
`.DS_Store` files, which are untouched.

Relevant blob ids at the baseline (all read, none modified):

```text
rust/src/aac_enc/encoder.rs            6511ceffe6f08825639d103df1406ae180847770
rust/src/aac_enc/config.rs             405f3d4e02644081b5edd865350dd2557a98242a
rust/src/aac_enc/testdata.rs           ad2575b2dfb007859a700747313c670fb4578b54
rust/src/aac_enc/fpe/thresholds.rs     19ae430de092c8efa0d2178616179573383730ac
rust/src/aac_enc/fpe/tests/audit.rs    f57e5b7daf6114e92eb188b68cde628d8436800f
rust/Cargo.lock                        b3ad2d6801d35e05b135dc2bb3a5e61d07487ccf
```

### 2.2 Environment

| Item | Value |
|---|---|
| Machine | Apple M5, `aarch64-apple-darwin`, 10 CPUs |
| Toolchain | `cargo 1.99.1 (5f94df478 2026-08-27)`, `rustc 1.99.1 (58cf8f9c3 2026-10-13)` |
| Profile | `--release` (optimised, no debug assertions) |
| Independent decoder | `aac-dec`, FDK 3.0.0 reference @ `da00af1ca9624a213fb53c9ac52f6fec55e9b2af`; binary SHA-256 `598356bea67c18737eff8693f11160edd87198c1681c6d3b8dff6e63a299c33c` |

The single binary is the same decoder and build recipe as the `decode-validation` CI
job (`.github/workflows/ci.yml`), so the decode path used here is the independent one,
not the encoder's own reconstruction.

### 2.3 The one harness-side delta (and why it is not a production change)

The FPE lane is deliberately **not reachable from the public `Encoder` API**:
`Encoder::new` re-validates the configuration through
`EncoderConfig::new_with_mode`, which resets the `psy_engine` field to its `Q31`
default, so `EncoderConfig::with_psy_engine(PsyEngineKind::Fpe)` has no effect on the
production API. Only in-crate test code (`stream_driver` tests, the `fpe/tests`
harness) can select the float lane. That is the correct expression of "Q31 remains the
production default".

Because the OD-10 bounds forbid touching any Ferrite file, the measurement harness was
built against a **working copy of `rust/` in scratch space** carrying exactly one added
line, recorded byte-for-byte in the archive as `harness/ferrite-patch.diff`:

```diff
         let cfg =
             EncoderConfig::new_with_mode(sr, ch, config.frame_length(), tp, config.vbr_mode())
-                .map_err(EncodeError::Config)?;
+                .map_err(EncodeError::Config)?
+                .with_psy_engine(config.psy_engine());
```

The delta makes the configuration field that already exists observable through the
production `Encoder`. It cannot change Q31 output: with the default configuration
`config.psy_engine()` is `PsyEngineKind::Q31`, so the rewritten value is the value
already produced. This was verified behaviourally, not asserted: the copied tree
reproduces the repository's **committed** Q31 pins for all four real-material fixtures
in both committed profiles via the unmodified `examples/aac_bench_wav.rs`
(`AAC_WAV_REPS=3 cargo run --release --locked --example aac_bench_wav` → all
`expected_bytes`/`expected_hash` assertions pass, e.g. `m7-music-stereo-48k`
256 763 bytes / `d6fc9d2c59cf5c36`, `m8-music-eroica-stereo-48k` 241 021 bytes /
`dcf07392921a18b7`).

**No file in the Ferrite repository was modified to produce these measurements.**

---

## 3. Corpus

The item set is the repository's existing differential corpus —
`testdata::fixture_samples` in `rust/src/aac_enc/testdata.rs` — taken **verbatim**. The
harness's corpus module is an exact line-range extraction of that source
(lines 183–632), recorded with matching hashes:

```text
sed -n '183,632p' rust/src/aac_enc/testdata.rs | shasum -a 256
7fc6252e25af9c3ff397ef98413bbbfc1166e444e3566fd557d68624776888a3
harness/src/corpus.rs
7fc6252e25af9c3ff397ef98413bbbfc1166e444e3566fd557d68624776888a3
```

So the item set, the synthetic sample values, the four embedded 48 kHz WAVs and their
provenance are the audited ones; nothing was resynthesised or substituted.

- **25 of the 27 items are exactly the `fpe31r1_full_corpus_energy_audit` set** (2 662
  frames), the differential audit corpus named in the tasking.
- The two remaining fixtures (`onset-mono-44100`, `fpe-tns-active-short-stereo`) are in
  `fixture_samples` but outside that audit's list; both are measured and reported, and
  flagged `audit set: no`.
- **The private workbench holds no real-material audio set.** Its contents are
  documents only (`artifacts/docs/fpe/**`: specifications, reviews, decision records,
  remediation reports). The repository's four committed real-material fixtures
  (`m7-music-stereo-48k`, `m7-speech-clean-stereo-48k`, `m7-speech-pauses-stereo-48k`,
  `m8-music-eroica-stereo-48k`) are therefore the whole real-material set, and they are
  included.

### T1 — Final item set (27 items, 57.7 s of source audio per lane)

| # | item | class | rate | layout | duration (s) | audit set | source PCM SHA-256 (first 16) |
|---|---|---|---|---|---|---|---|
| 1 | `onset-stereo` | synthetic | 48000 | stereo | 1.000 | yes | `997a5562d3f432ea…` |
| 2 | `stepdown-stereo` | synthetic | 48000 | stereo | 1.000 | yes | `a6d40e43bf86d9af…` |
| 3 | `click-mono` | synthetic | 48000 | mono | 0.500 | yes | `7fa9991547db8ff6…` |
| 4 | `edge-mono` | synthetic | 48000 | mono | 0.250 | yes | `c7995462a192da7c…` |
| 5 | `sine-stereo` | synthetic | 48000 | stereo | 1.000 | yes | `76974abb4a96b94f…` |
| 6 | `impulse-mono` | synthetic | 48000 | mono | 0.200 | yes | `bd6010bf77100d4b…` |
| 7 | `silence-stereo` | synthetic | 48000 | stereo | 1.000 | yes | `ea0787f65f73b001…` |
| 8 | `multitone-stereo` | synthetic | 48000 | stereo | 1.000 | yes | `5dc0d3683e37425d…` |
| 9 | `sweep-stereo` | synthetic | 48000 | stereo | 1.000 | yes | `cfbcd8f66865022f…` |
| 10 | `noise-mono` | synthetic | 48000 | mono | 0.500 | yes | — (see `run1.csv`) |
| 11 | `tonal-noise-stereo` | synthetic | 48000 | stereo | 0.500 | yes | — |
| 12 | `quiet-sine-stereo` | synthetic | 48000 | stereo | 1.000 | yes | — |
| 13 | `sine-stereo-44100` | synthetic | **44100** | stereo | 1.000 | yes | — |
| 14 | `onset-stereo-44100` | synthetic | **44100** | stereo | 1.000 | yes | — |
| 15 | `onset-mono-44100` | synthetic | **44100** | mono | 1.000 | **no** | — |
| 16 | `stress-stereo` | synthetic | 48000 | stereo | 0.500 | yes | — |
| 17 | `music-stereo` | real-material | 48000 | stereo | 10.000 | yes | — |
| 18 | `speech-pauses-stereo` | real-material | 48000 | stereo | 10.000 | yes | — |
| 19 | `speech-clean-stereo` | real-material | 48000 | stereo | 10.000 | yes | — |
| 20 | `music-eroica-stereo` | real-material | 48000 | stereo | 10.000 | yes | — |
| 21 | `fpe-near-silence-ramp-stereo` | fpe-edge | 48000 | stereo | 1.000 | yes | — |
| 22 | `fpe-fullscale-square-stereo` | fpe-edge | 48000 | stereo | 0.500 | yes | — |
| 23 | `fpe-pow2-boundary-stereo` | fpe-edge | 48000 | stereo | 1.000 | yes | — |
| 24 | `fpe-max-headroom-stereo` | fpe-edge | 48000 | stereo | 0.500 | yes | — |
| 25 | `fpe-allzero-stereo` | fpe-edge | 48000 | stereo | 0.250 | yes | — |
| 26 | `fpe-mixed-pair-stereo` | fpe-edge | 48000 | stereo | 1.000 | yes | — |
| 27 | `fpe-tns-active-short-stereo` | fpe-edge | 48000 | stereo | 1.000 | **no** | — |

Per-item source PCM SHA-256 values are in `run1/run1.csv` (`source_pcm_sha256`); the
whole column is identical between the two runs. Rate coverage: 3 items / 18 pairs at
44.1 kHz, 24 items / 144 pairs at 48 kHz. Layout coverage: 5 mono items / 30 pairs,
22 stereo items / 132 pairs.

---

## 4. Operating points

Both lanes run through the same production configuration path; **the only variable is
the engine lane**. Point definition: `EncoderConfig::new(sample_rate, channels,
FRAME_LENGTH=1024, TransportType::Adts).with_vbr_mode(p).with_psy_engine(lane)`.

The encoder's validated matrix is mono/stereo × 44.1/48 kHz × the six VBR profiles, so
the VBR profile is the bitrate dimension and the whole operating range is spanned:

| Point | Profile | Nominal mono | Nominal stereo (total) | Encoder channel-config snapshots |
|---|---|---|---|---|
| VBR-1 | `VbrMode::Vbr1` | 32 kbps | 40 kbps | `cfg_*_20000` / `cfg_*_32000` |
| VBR-2 | `VbrMode::Vbr2` | 40 kbps | 64 kbps | `cfg_*_40000` |
| VBR-3 | `VbrMode::Vbr3` | 56 kbps | 96 kbps | `cfg_*_56000` |
| VBR-4 | `VbrMode::Vbr4` | 72 kbps | 128 kbps | `cfg_*_72000` |
| VBR-5 | `VbrMode::Vbr5` | 112 kbps | 192 kbps | `cfg_*_96000` |
| VBR-6 | `VbrMode::Vbr6` (default) | 112 kbps | 192 kbps | `cfg_*_96000` |

Nominal values are the upstream FDK VBR table (`VbrProfile`), the profile the
committed `cfg_<rate>_<bitrate>.txt` snapshots are generated from. **Actual** bitrates
are measured and reported, not assumed — they run well below nominal on tonal/material
the rate loop finds easy (e.g. `sine-stereo` at VBR-6 measures ≈25 kbps stereo).

Matrix size: 27 items × 6 VBR points × 2 lanes = **324 cells per run**, 162 matched
Q31/FPE pairs.

---

## 5. Method

### 5.1 Per-cell measurement

For every cell, in this order:

1. one warm-up encode (discarded);
2. five timed encodes — the reported encode time is the **median of the five**, with
   min/max retained; total encode = `Encoder::new` + all `push` + `flush`, chunked at
   8 000 sample frames per channel (the `aac_bench_wav` chunking);
3. **determinism gate inside the run**: all five timed outputs must hash identically,
   else the cell panics;
4. SHA-256 of the concatened ADTS bitstream (every encoded output is hashed);
5. decode with the independent `aac-dec` (success status **and** empty stderr required,
   the M5.a rule), SHA-256 of the decoded WAV;
6. SNR and segmental SNR of the decoded output against the source.

### 5.2 Alignment (sample-exact, structural)

`aac-dec` does **not** trim the encoder's priming delay: the decoded signal is
`decoded[i] = source[i − 1600]`, with the documented 1600-sample encoder delay (the
`ENCODER_DELAY` of `examples/aac_bench_wav.rs` and the frame law
`ceil((S + 1600)/1024)`). This was established independently before the matrix run on
`music-stereo` (best offset −1600 at 37.54 dB; every other candidate offset in ±4300
samples scores < 0 dB), and then confirmed across the matrix:

- the alignment offset is **−1600 in all 324 cells** (both lanes, both runs);
- the decoder's *end* trim (`adts_frames*1024 − decoded_samples`) is 1744 samples and
  is constant per item;
- a ±4300-sample squared-error search is still run and its minimum recorded
  (`align_argmin`, `align_min_sse`) — on non-periodic items it returns −1600 exactly,
  and on strictly periodic items it wanders among period-equivalent minima, which is
  why the structural offset, not the search, is used. This is a property of the test
  signals, and is reported rather than hidden.

### 5.3 Metric definitions

- **Actual bitrate** = `8 · ADTS bytes / source duration`.
- **SNR** = `10·log10(Σs² / Σ(d−s)²)` over all compared samples and channels, after
  alignment. Undefined (`NA`) when `Σs² = 0` (the two all-zero items).
- **Segmental SNR** = 10·log10 per 1024-sample segment per channel, reported as the
  **mean, median and minimum over finite segments**; the conventional `[−10, +35] dB`
  clamp is also recorded (`segsnr_mean_clamped_db`, clamp counts) but the unclamped
  statistics are the informative ones here: 208 of the 324 cells clamp at least one
  segment at the 35 dB bound, `sine-stereo` clamps all 90 of its segments at VBR-5, and
  the largest count is 692 of 934 segments (`speech-clean-stereo` VBR-6, FPE lane).
- **Encode wall-clock**: median of 5 warmed runs on the same machine, single process,
  the two runs executed sequentially so the matrix never competes with itself.

### 5.4 Threshold/Ld deltas

The threshold/Ld delta distributions are the ones the **existing audit harness computes**
(`rust/src/aac_enc/fpe/tests/audit.rs` + `differential.rs`), run **unmodified** in the
real checkout with `--nocapture`:

```text
cargo test --release --locked --lib -- --exact \
  aac_enc::fpe::tests::differential::fpe31r1_full_corpus_energy_audit --nocapture
```

That audit is a psy-stage comparison, so it is **independently of VBR point**: the VBR
profile drives only the outer rate loop, downstream of the thresholds compared here.
Its granularity is therefore *per item, per frame, per band*, not per bitrate point; the
per-row records it prints (item, frame, channel, band, got, want, tolerance, |ΔLd|, and
the audited mechanism) were parsed into
`analysis/audit-known-divergences.csv` (142 rows, census in §6.5).

---

## 6. Results

### 6.1 Reproducibility — the full matrix twice

| Check | Result |
|---|---|
| Cells per run | 324 |
| ADTS SHA-256 differences (run 1 vs run 2) | **0 / 324** |
| Decoded-WAV SHA-256 differences | **0 / 324** |
| Source PCM SHA-256 differences | **0 / 324** |
| Non-timing metric differences (bitrate, SNR, segSNR, frames, trim, alignment, clamps, SSE) | **0 / 324 × 16 fields** |
| Encode-time median differences | 319 / 324 (expected: wall-clock is not deterministic) |
| Whole-matrix wall time | run 1 = 20.50 s, run 2 = 20.56 s |

Every encoded output is bit-identical across the two runs. Timing is reported per run
and is explicitly excluded from the reproducibility claim; both runs' medians are in
`run1/run1.csv` and `run2/run2.csv`.

### 6.2 FPE − Q31 delta distributions (162 matched pairs)

**T2 — distribution summary**

| metric (FPE − Q31) | n | median | 95% CI of median | mean | sd | pos/neg/zero | Wilcoxon p |
|---|---|---|---|---|---|---|---|
| actual bitrate (kbps) | 162 | −0.032 | [−0.088, +0.000] | −0.258 | 0.497 | 29/90/43 | 1.98e−10 |
| SNR (dB) | 150 | 0.000000 | [−7e−06, +0.000000] | −0.00427 | 0.240 | 35/67/48 | 1.04e−02 |
| segmental SNR, mean (dB) | 150 | 0.000000 | [−0.000446, 0.000000] | −0.0214 | 0.108 | 38/65/47 | 5.89e−03 |
| segmental SNR, min (dB) | 150 | 0.000000 | [0.000000, 0.000000] | −0.0710 | 0.489 | 24/34/92 | 2.99e−02 |
| encode time (ms) | 162 | +0.026 | [+0.0215, +0.0340] | +0.0803 | 0.198 | 125/35/2 | 4.00e−15 |

Relative form: bitrate **−0.074 %** median (−0.57 % mean); encode time
**+1.60 %** median (+1.80 % mean). Sample sizes differ (150 vs 162) only because SNR is
undefined for the two all-zero items.

Two further distributional facts:

- **18 of 162 pairs produce byte-identical bitstreams** in both lanes
  (`edge-mono`, `impulse-mono`, `noise-mono` — 6/6 each; both lanes' psychoacoustics make
  the same decisions on those items), so the lanes are *not* trivially identical but also
  not uniformly different.
- **45 of 162 pairs decode to identical PCM**, including 27 where the bitstream differs
  but the decoded waveform does not. In that subset FPE is never larger, and for
  `quiet-sine-stereo` it is 1.62–2.12 kbps smaller at *every* VBR point with an
  identical decoded waveform — pure coding efficiency, no waveform change.

Per-axis medians (from `analysis/groups.csv`):

| axis | value | pairs | median Δkbps | median ΔSNR dB | median Δ encode % |
|---|---|---|---|---|---|
| rate | 44 100 Hz | 18 | −0.080 | −0.000021 | +2.51 % |
| rate | 48 000 Hz | 144 | −0.020 | 0.000000 | +1.52 % |
| layout | mono | 30 | 0.000 | 0.000000 | +1.56 % |
| layout | stereo | 132 | −0.057 | 0.000000 | +1.60 % |
| VBR | VBR-1 … VBR-6 | 27 each | −0.014 … +0.000 | ≈0 | +1.07 … +1.85 % |

No operating point reverses the picture: the bitrate effect is a fraction of a kbps
everywhere, the SNR effect is at or below the 1e−4 dB level in every axis median, and
the encode-time cost is positive in every axis.

### 6.3 Per item

**T3 — per-item medians and extremes over the six points**

| item | rate | ch | dur (s) | Δkbps (med) | Δ% (med) | ΔSNR dB (med) | ΔSNR dB (min) | ΔSNR dB (max) | identical bitstreams (of 6) |
|---|---|---|---|---|---|---|---|---|---|
| `click-mono` | 48000 | 1 | 0.50 | −0.1280 | −0.470 | −0.0003 | −0.0087 | +0.0110 | 0 |
| `edge-mono` | 48000 | 1 | 0.25 | 0.0000 | 0.000 | 0.0000 | 0.0000 | 0.0000 | **6** |
| `fpe-allzero-stereo` | 48000 | 2 | 0.25 | 0.0000 | 0.000 | NA | NA | NA | 0 |
| `fpe-fullscale-square-stereo` | 48000 | 2 | 0.50 | −0.2160 | −0.172 | −0.0031 | −0.0471 | +0.0010 | 0 |
| `fpe-max-headroom-stereo` | 48000 | 2 | 0.50 | −0.6080 | −0.375 | 0.0000 | −0.0680 | +0.0578 | 0 |
| `fpe-mixed-pair-stereo` | 48000 | 2 | 1.00 | +0.0160 | +0.117 | 0.0000 | −0.0512 | +0.0113 | 0 |
| `fpe-near-silence-ramp-stereo` | 48000 | 2 | 1.00 | −1.2560 | −3.585 | 0.0000 | 0.0000 | 0.0000 | 0 |
| `fpe-pow2-boundary-stereo` | 48000 | 2 | 1.00 | −0.7680 | −1.885 | −0.1528 | −0.2672 | +0.0000 | 0 |
| `fpe-tns-active-short-stereo` | 48000 | 2 | 1.00 | +0.0600 | +0.193 | −0.0003 | −0.1753 | +0.1003 | 0 |
| `impulse-mono` | 48000 | 1 | 0.20 | 0.0000 | 0.000 | 0.0000 | 0.0000 | 0.0000 | **6** |
| `multitone-stereo` | 48000 | 2 | 1.00 | −0.2480 | −0.772 | +0.0002 | −0.0005 | +0.0004 | 0 |
| `music-eroica-stereo` | 48000 | 2 | 10.00 | −0.0790 | −0.067 | −0.0023 | −0.0072 | +0.0016 | 0 |
| `music-stereo` | 48000 | 2 | 10.00 | −0.3450 | −0.297 | −0.0000 | −0.0086 | +0.0020 | 0 |
| `noise-mono` | 48000 | 1 | 0.50 | 0.0000 | 0.000 | 0.0000 | 0.0000 | 0.0000 | **6** |
| `onset-mono-44100` | 44100 | 1 | 1.00 | −0.0880 | −0.707 | −0.0000 | **−1.0600** | +0.0000 | 0 |
| `onset-stereo` | 48000 | 2 | 1.00 | +0.1560 | +1.110 | 0.0000 | −0.0039 | +0.6238 | 0 |
| `onset-stereo-44100` | 44100 | 2 | 1.00 | −0.0840 | −0.543 | −0.0000 | −0.9825 | +0.0000 | 0 |
| `quiet-sine-stereo` | 48000 | 2 | 1.00 | −1.8360 | −6.675 | 0.0000 | 0.0000 | 0.0000 | 0 |
| `silence-stereo` | 48000 | 2 | 1.00 | 0.0000 | 0.000 | NA | NA | NA | 0 |
| `sine-stereo` | 48000 | 2 | 1.00 | +0.1520 | +0.755 | −0.0000 | −0.0310 | +0.0000 | 0 |
| `sine-stereo-44100` | 44100 | 2 | 1.00 | −0.0360 | −0.184 | 0.0000 | −0.0001 | **+1.2503** | 0 |
| `speech-clean-stereo` | 48000 | 2 | 10.00 | −0.7860 | −0.764 | +0.0005 | −0.0050 | +0.1021 | 0 |
| `speech-pauses-stereo` | 48000 | 2 | 10.00 | −0.4150 | −0.448 | −0.0044 | −0.0138 | +0.0137 | 0 |
| `stepdown-stereo` | 48000 | 2 | 1.00 | −0.0320 | −0.220 | 0.0000 | −0.0001 | +0.4008 | 0 |
| `stress-stereo` | 48000 | 2 | 0.50 | 0.0000 | 0.000 | 0.0000 | 0.0000 | 0.0000 | 0 |
| `sweep-stereo` | 48000 | 2 | 1.00 | −0.0520 | −0.190 | +0.0003 | −0.0009 | +0.1662 | 0 |
| `tonal-noise-stereo` | 48000 | 2 | 0.50 | −0.0080 | −0.006 | −0.0001 | −0.0011 | +0.0001 | 0 |

Only 9 items ever exceed 0.1 dB in either direction; 18 of 27 items never exceed
0.01 dB. There is no item where FPE is systematically worse across all six points, and
no item where it is systematically better.

### 6.4 Worst cases, with mechanism notes

**T4 — extremes**

| kind | item | VBR | Δ | Q31 | FPE |
|---|---|---|---|---|---|
| SNR worst (FPE lower) | `onset-mono-44100` | VBR-6 | −1.0600 dB | 16.264 kbps / 57.8717 dB | 16.344 kbps / 56.8117 dB |
| SNR worst (FPE lower) | `onset-mono-44100` | VBR-5 | −1.0561 dB | 16.096 kbps / 57.8575 dB | 16.112 kbps / 56.8014 dB |
| SNR worst (FPE lower) | `onset-stereo-44100` | VBR-6 | −0.9825 dB | 18.200 kbps / 58.4377 dB | 18.200 kbps / 57.4552 dB |
| SNR worst (FPE lower) | `onset-stereo-44100` | VBR-5 | −0.9786 dB | 18.000 kbps / 58.4217 dB | 17.920 kbps / 57.4431 dB |
| SNR worst (FPE lower), non-onset | `fpe-pow2-boundary-stereo` | VBR-3 | −0.2672 dB | 39.432 kbps / 38.2274 dB | 39.016 kbps / 37.9602 dB |
| SNR worst (FPE higher) | `sine-stereo-44100` | VBR-6 | **+1.2503 dB** | 24.240 kbps / 55.0766 dB | 24.360 kbps / 56.3269 dB |
| SNR worst (FPE higher) | `sine-stereo-44100` | VBR-5 | +1.2495 dB | 23.984 kbps / 55.0741 dB | 24.096 kbps / 56.3236 dB |
| SNR worst (FPE higher) | `onset-stereo` | VBR-6 | +0.6238 dB | 18.832 kbps / 57.8490 dB | 19.064 kbps / 58.4729 dB |
| SNR worst (FPE higher) | `stepdown-stereo` | VBR-6 | +0.4008 dB | 17.960 kbps / 53.6525 dB | 17.888 kbps / 54.0533 dB |
| bitrate worst (FPE smaller) | `quiet-sine-stereo` | VBR-6 | −2.1200 kbps (−6.2 %) | 34.088 kbps / 50.8535 dB | 31.968 kbps / **50.8535 dB** |
| bitrate worst (FPE smaller) | `fpe-near-silence-ramp-stereo` | VBR-6 | −1.4880 kbps (−3.6 %) | 41.408 kbps / 47.0846 dB | 39.920 kbps / **47.0846 dB** |

Mechanism notes for the worst cases (each traced to a documented law or to the audit
harness's own record):

1. **`quiet-sine-stereo`, `fpe-near-silence-ramp-stereo` (`fpe-*` and quiet items).**
   The largest bitrate deltas in the matrix are also the *benign* ones: the decoded
   waveform is **bit-identical** between lanes, so FPE simply reached the same
   reconstruction with 1.5–2.1 kbps fewer bits. These items sit near or below the PCM
   floor, where the §7 round-to-nearest stored image is one LSB above Q31's truncation
   and the floor clamp acts on nearly every band — the documented direction (FPE
   thresholds equal-or-higher ⇒ fewer bits for the same waveform).
2. **`onset-*` and `stepdown-stereo` at 44.1 kHz, and `sine-stereo` at 48 kHz.**
   These are exactly the items that carry the **M6 shift-branch-flip** rows in the audit
   harness. On a zero or sub-ULP scaled band the FPE kernel takes the branch
   (`m/2^s > 0` in f64) that Q31's truncated integer compare (`m >> s == 0`) does not,
   stores 0, and is then raised by the PCM-floor clamp, whereas Q31 keeps its larger
   `T`. The end-to-end consequence is a *lower* FPE threshold on those bands, hence
   **more** bits and a *different* quantiser — and the SNR moves in whichever direction
   the requantisation happens to land: +1.25 dB (`sine-stereo-44100`), +0.62 dB
   (`onset-stereo`), +0.40 dB (`stepdown-stereo`), −1.06 dB
   (`onset-mono-44100`), −0.98 dB (`onset-stereo-44100`). All five are within one
   quantiser step of each other in bitrate, so the sign is not a systematic quality
   effect; it is a threshold-boundary effect on a handful of bands in a handful of
   frames.
3. **`fpe-pow2-boundary-stereo`.** The largest *window-energy* Ld delta in the audit
   harness lives here (`f2 ch0 w0 b0`, |ΔLd| 0.1511), and it is the largest non-onset
   negative SNR case (−0.267 dB) — a power-of-two boundary fixture doing exactly what it
   was built to expose.
4. **`click-mono`, `impulse-mono`, `edge-mono`, `noise-mono`, `edge-mono`.** Transient
   and noise fixtures whose masking decisions are insensitive to ±1 LSB threshold
   movement: `impulse-mono`, `edge-mono` and `noise-mono` are **byte-identical** between
   lanes at every VBR point; `click-mono` moves only at the 1e−3 dB level.

Aggregate statement of the same mechanism: splitting the 150 SNR-definable pairs by
whether the item appears in the audit harness's divergence table with ≥ 4 rows gives

| item group | pairs | median \|ΔSNR\| | mean \|ΔSNR\| | max \|ΔSNR\| | fraction > 0.01 dB |
|---|---|---|---|---|---|
| ≥ 4 audit rows (`onset-stereo-44100`, `sine-stereo-44100`, `stepdown-stereo`, `speech-clean-stereo`, `click-mono`, …) | 60 | 0.00087 dB | 0.128 dB | 1.250 dB | 35 % |
| < 4 audit rows (everything else) | 90 | 0.000034 dB | 0.033 dB | 1.060 dB | 16 % |

i.e. the end-to-end SNR movement is **concentrated precisely on the items where the
audit harness records threshold-Ld divergence**, with a 25× difference in the median.
That is the strongest mechanistic link the data supports.

### 6.5 Threshold/Ld delta distributions from the audit harness

Run at the same baseline, unmodified, `--nocapture`. Corpus: 25 items,
**2 662 frames compared** (exact frame accounting asserted by the test).

| audit line | n | fail | max \|Δ\| | location |
|---|---|---|---|---|
| Ld window-energy | 229 482 | 0 | 0.151111297 | `fpe-pow2-boundary-stereo` f2 ch0 w0 b0 (got −0.682361297, want −0.531250000) |
| Ld grouped-energy | 8 996 | 0 | 0.540390039 | `music-stereo` f8 ch1 g1 b11 (got −0.459609961, want −1.000000000) |
| Ld threshold | 237 641 | **121** | 0.113834410 | `speech-clean-stereo` f163 ch0 threshold-ld b34 |

Energy comparisons: long rescale n=211 490 / short rescale n=17 992 / long spread
n=211 490 / short spread n=17 992 / grouped n=8 996, **fail = 0** and
**unsupported = 0** in every class. Sentinel classes: A (long 58, short 0),
B (long 5 986, short 256), grouped-A 0, grouped-B 147, spread-A (0, 0),
spread-B (4 885, 266).

Threshold-surface widenings, reported as the harness reports them (never hidden):

| counter | value |
|---|---|
| threshold propagated-bound widenings | 48 (max excess over `q31_tol` 47.217455) |
| thresholds outside `q31_tol` alone | 130 |
| threshold pre-echo amplification widenings | 150 (max excess 506.990, max term 539.000) |
| threshold max \|Δ\| | **512 LSB** |
| threshold max utilisation | 3.506268 |

The 121 threshold-Ld failures are the audit's **classified known-divergence surface**
(the OD-8 M6 classification and the M5 movement disposition), not unexplained failures.
Parsing the harness's own printed rows gives exactly the documented census:

**T5 — classified-divergence census (142 rows)**

| axis | value | rows |
|---|---|---|
| audit class | M5 | 4 |
| audit class | M6 | 138 |
| row kind | threshold-Ld | 121 |
| row kind | threshold value | 21 |
| stage | `threshold` / `threshold-ld` | 21 / 121 |
| mechanism | M5 movement disposition | 4 |
| mechanism | M6 shift-branch flip — 120 identical-input rows + 18 compound rows (M5-floor input + M6-flip output) | 138 |

`M5 4 + M6 138 = 142` matches the recorded census in
[M6 report §10](../../assessment/M6-preecho-state-implementation-report-2026-12-02.md)
and the OD-9 addendum exactly. Of the 21 value rows, **19 have FPE < Q31** (the
branch-flip direction) and 2 have FPE > Q31 (the two M5 `speech-pauses-stereo` rows,
+128 stored LSB). The 121 Ld rows have median |ΔLd| 0.1038, max 0.1138, min 0.00010.

**T6 — divergence rows per item**

| item | rows |
|---|---|
| `onset-stereo-44100` | 30 |
| `sine-stereo-44100` | 30 |
| `stepdown-stereo` | 26 |
| `speech-clean-stereo` | 20 |
| `click-mono` | 14 |
| `fpe-near-silence-ramp-stereo`, `fpe-pow2-boundary-stereo`, `onset-stereo`, `sine-stereo`, `speech-pauses-stereo` | 4 each |
| `fpe-mixed-pair-stereo` | 2 |

Bands carrying rows: 5 (18), 9 (4), 31 (1), 32 (7), 33 (11), 34 (11), 35 (15), 36 (11),
37–44 (7 each), 45 (4), 46 (4). Rows are concentrated on the lowest long-window bands
(5 and 31–46) — the same bands where the PCM floor and the pre-echo shift branch act.

Frame-level detail, per row, is in `analysis/audit-known-divergences.csv` (item, frame,
channel, band, got, want, tolerance, |ΔLd|, mechanism text).

---

## 7. Is FPE statistically distinguishable from Q31?

**Yes on every objective measure, and the size of the difference is the whole story.**

- Bitrate: median −0.032 kbps, Wilcoxon signed-rank **p = 2.0e−10**, 90 of 162 pairs
  smaller, 29 larger. Distinguishable, and the direction is systematic.
- Encode time: median +1.60 %, **p = 4.0e−15**, 125 of 162 pairs slower. Distinguishable
  and small but real (≈ +0.03 ms on a ≈1.7 ms median, up to +1.0 ms on a 10 s item).
- SNR: median **0.000000 dB** (95 % CI [−7e−06, +0.000000]), mean −0.0043 dB, sd
  0.240 dB, **p = 1.0e−02**.
- Segmental SNR (mean): median 0.000000 dB, mean −0.021 dB, **p = 5.9e−03**.
- Segmental SNR (min): median 0.000000 dB, mean −0.071 dB, **p = 3.0e−02**.

On the three quality measures the differences are non-zero in the statistical sense
because the comparison is **exact and paired** — the bitstreams differ in 144 of 162
pairs, so any real threshold difference must show up as a non-zero signed rank — but
they are **far below any perceptual or research-relevant threshold**: median 0.000 dB,
mean |ΔSNR| 0.071 dB across the whole matrix, worst case 1.25 dB in either direction on
one item/point. A 0.004 dB mean SNR difference at identical operating points is not a
quality difference in any meaningful sense; it is the arithmetic signature of a
different-but-equivalent quantiser choice.

**Conclusion.** FPE and Q31 are statistically distinguishable and practically
indistinguishable on objective quality at matched operating points: no systematic
quality loss, a marginal (≤0.07 % median) *reduction* in bitrate at fixed settings, and
a consistent ~1.6 % encode-time cost. Perceptual equivalence is **not** claimed here —
that is the listening phase's question, and no objective metric substitutes for it.

---

## 8. Direction relative to the documented laws

Where FPE differs, does the difference point the way §7 rounding and the branch-flip
law say it should?

1. **§7 rounding (round-to-nearest at the single stored-image boundary vs Q31
   truncation).** The law makes FPE's stored image equal to, or one LSB above, Q31's on
   the floor and spread stages, hence FPE thresholds equal-or-higher, hence fewer bits
   for the same waveform. **Observed: consistent.** Net FPE bitrate is lower
   (median −0.032 kbps; 90 up/29 down out of 162), the largest negative deltas come with
   **bit-identical decoded output** (`quiet-sine-stereo` −6.7 % median at identical SNR,
   `fpe-near-silence-ramp-stereo` −3.6 %), and no item shows a systematic bitrate
   increase. The law's expected sign is reproduced.
2. **Branch flips (M6 pre-echo shift branch).** The law makes FPE *lower* on the bands
   where Q31 truncates the scaled value to zero, and the audit harness records exactly
   that direction: 19 of 21 classified value rows have FPE < Q31. **Observed:
   consistent, and localised.** Those rows land on `onset-stereo-44100` (30 rows),
   `sine-stereo-44100` (30), `stepdown-stereo` (26), `speech-clean-stereo` (20),
   `click-mono` (14) — and those are the items whose end-to-end SNR moves most (§6.4),
   in both directions, because a lower threshold on a few bands changes which
   quantiser step the rate loop picks rather than adding or removing a fixed amount of
   error.
3. **M4.5 spread-energy law (FPE ≥ Q31, realized max +3 LSB)** and **M5 PCM-floor law
   (round vs truncate at the §7 boundary).** Both act in the same
   "FPE-threshold-not-lower" direction as item 1; the two classified M5 rows
   (`speech-pauses-stereo` f252 b9, +128 LSB) are the single audible-size floor
   difference in the corpus and they are inside the audit's classified surface.
4. **Where the data does *not* support a claim.** This analysis does not attribute any
   specific end-to-end SNR delta to a specific threshold row. Doing that would require
   instrumenting the rate loop per band, which is a production-adjacent change and
   outside OD-10's read-only bounds. The evidence supports "the end-to-end movement is
   concentrated on the items that carry recorded threshold-Ld divergence" (25× median
   difference, §6.4), not a per-row causal chain.

---

## 9. One observed pre-existing baseline condition (out of scope, reported)

While running the audit suite for §6.5, `aac_enc::fpe::tests::probe_envelope::g1_probe_corpus_aggregate`
**fails at this baseline**:

```text
panicked at src/aac_enc/fpe/tests/probe_envelope.rs:982:
assertion `left == right` failed: Class grouped-B count
  left: 47   right: 3
```

It is the *probe-material* aggregate (6 probes × 14 frames), not the corpus audit set;
the corpus audit and every other audit-printing test pass. It does not touch any number
in this report. It is recorded here because the tasking forbids touching Ferrite test
files, so it is neither fixed nor quarantined by this work; it is a baseline condition
for the owner to disposition. The comparison against `origin/main` is recorded in the
batch (`audit-logs/`, `env/environment.txt`).

---

## 10. Limitations

1. **Reference platform only.** Apple M5, `aarch64-apple-darwin`, Rust 1.99.1,
   `--release`. Timing in particular is platform-specific; the quality metrics are
   expected to be platform-invariant because both lanes are deterministic integer/f64
   paths, but only this platform was measured.
2. **Word-clock timing, not instruction counts.** Median of 5 warmed runs in one
   process; the ~1.6 % FPE cost is reported as measured on this machine.
3. **SNR/segSNR are waveform metrics, not perceptual ones.** They are insensitive to
   exactly the kind of change masking thresholds make, and no perceptual claim is made.
   The listening phase is a separate deliverable.
4. **Threshold/Ld deltas are per item/frame/band, not per VBR point**, because the audit
   harness compares the psychoacoustic stage, which is upstream of and independent of
   the rate loop.
5. **The classified-divergence surface is a permitted-divergence list.** 142 rows
   inside 237 641 threshold-Ld comparisons are classified; the widening counters
   (48 propagated-bound, 130 outside `q31_tol` alone, 150 pre-echo amplification,
   max utilisation 3.506) are reported as the harness reports them and are not
   re-dispositioned here.
6. **Alignment is structural, not searched.** The 1600-sample encoder delay is
   established by construction and independently verified; periodic test items make a
   pure correlation search ambiguous, which is documented rather than hidden.
7. **Two all-zero items have no SNR.** 12 of 162 pairs are excluded from the SNR family
   (n = 150) for that reason; they remain in the bitrate and timing families (n = 162).
8. **The FPE lane is reached through one recorded harness line** (§2.3) in a scratch
   copy. Q31 parity was verified against the repository's committed pins; the FPE lane
   has no committed pin to verify against, by design.
9. **This is an AI-executed measurement**, not an independent review and not owner
   acceptance.

---

## 11. Deliverables and artifact map

Private workbench, batch `artifacts/evidence/2026-12-02-od10-post-m6-metrics/`
(branch `archive/od10-post-m6-metrics-2026-12-02`; `MANIFEST-sha256.txt` covers every
file below):

```text
report/FPE-OD10-objective-metrics-report-2026-12-02.md   this document
harness/Cargo.toml, Cargo.lock, ferrite-patch.diff
harness/src/{main.rs,corpus.rs,sha256.rs}                the measurement harness
analysis/analysis.py                                     the analysis (pure stdlib)
analysis/{pairs,per-item,deltas,groups,worst}.csv
analysis/audit-known-divergences.csv                     142 parsed audit rows
analysis/{summary,audit-summary}.json
run1/{run1.csv,run1.json,run1-alignment.csv,stdout.log,time.log}
run2/{run2.csv,run2.json,run2-alignment.csv,stdout.log,time.log}
audit-logs/*.log                                         unmodified-test audit output
env/environment.txt                                      host, toolchain, commands, patch
```

`runN/stdout.log` is empty by construction: the harness writes its per-item progress to
stderr, which is captured in `runN/time.log` together with the `/usr/bin/time -p`
wall-clock of the whole matrix. `runN.csv` / `runN.json` are the raw per-cell records (324 rows each, 37 fields):
bitrate, frames, encode-time median/min/max over 5 reps, in-run determinism flag,
ADTS SHA-256, decoded-WAV SHA-256, decoded length, decoder trim, alignment offset and
its verification SSEs, SNR, segSNR mean/median/min, clamp counts, and the source PCM
SHA-256.

**Deliberate archive deviation (recorded):** the 324 ADTS bitstreams per run
(~19 MB) are **not** archived; every one of them is identified by SHA-256 in the CSVs
and is byte-reproducible from the archived harness plus the stated baseline. This
follows the WP2 batch precedent of archiving the numeric evidence rather than raw
inputs. The compiled harness binary is likewise not archived (9 MB); its build command
and toolchain are recorded in `env/environment.txt`.

---

## 12. Status

**EVIDENCE — OBJECTIVE MEASUREMENTS COMPLETE.** Two complete deterministic runs,
0 hash differences, 0 metric differences. **Not** acceptance; **not** a gate closure;
**not** implementation authorization; **not** an engine promotion. Q31 remains the
production default and the numerical reference. M4.5, M5 and M6 acceptance continue to
rest on the post-M6 independent review plus the metrics and listening phases of the
post-M6 bundle, and this document supplies only the objective half of the metrics
phase.
