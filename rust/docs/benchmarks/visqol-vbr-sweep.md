# ViSQOL v3 perceptual benchmark — Ferrite VBR-1 through VBR-6

> **HISTORICAL BENCHMARK — NOT CURRENT ENCODER OUTPUT.** Every measurement in this
> report is from `aac-convert` **0.9.0** on **2026-12-10** with the former
> `FPE+tonality=1+ath@96` default (tonality and ATH models enabled), before VBR-7
> tuning to quality factor 0.035, before the 2026-12-18 removal of ATH/tonality
> (2.0.0) and before the CBR rework. These values are **not** current encoder
> output. Current shipped-default evidence is the
> [SQAM validation matrix summary](../../../docs/evidence/sqam-matrix-2026-12-18/SUMMARY.md)
> (16 local 44.1 kHz stereo excerpts, VBR-1..7 medians; report-only objective
> measurement, not a listening test). This file is retained as a historical record;
> the old numbers, tables and provenance below are preserved verbatim.

**Status:** BENCHMARK REPORT — report-only evidence. This record changes no encoder
default, no governed pin, no gate, no test and no disposition, and it is **not** a
listening test. It reports measured MOS-LQO for the shipped encoder lanes and places
them next to two external codecs at matched bitrates.

**Baseline:** `main @ 3203f02cc7cb5ef3dd7383fc15c53e79cae82a6c` (PR #124) for the
Ferrite/Opus rows; the Apple AAC lane and the cross-host verification re-run (§4.5)
were measured on `main @ 75f2894` (PR #127), between which the encoder sources are
unchanged (only the Cargo version bump) — see §4.5.

**Update 2026-12-10 (VBR 1–4 FPE tuning, `feat/vbr14-perceptual-tuning` from
`origin/main @ f7721ec`):** the full sweep was re-run (§4.6) after the FPE-only
VBR-1..4 bandwidth/quality-factor tuning landed. The CSV and the §5 tables below
now hold the tuned measurements. Q31 rows at every profile and FPE rows at
VBR-5/6 reproduced their encoded sizes exactly and their MOS-LQO within
0.00034 (decode-build noise); only FPE VBR-1..4 rows (and the Opus/Apple
rate-matched targets derived from them) moved. Findings F3/F5/F7 below are
marked superseded at VBR-1..4 accordingly; see
[`vbr14-tuning.md`](vbr14-tuning.md) for diagnosis, sweep and held-out evidence.
**Branch:** originally `docs/v090-visqol-benchmark`; Apple lane added on
`docs/v100-visqol-apple-aac`; tuning re-run on `feat/vbr14-perceptual-tuning`.
**Artifact type:** reproducible measurement evidence, with the harness at
[`rust/tools/visqol-sweep.py`](../../tools/visqol-sweep.py) and the raw rows at
[`visqol-vbr-sweep.csv`](visqol-vbr-sweep.csv).

## 1. Scope

| Axis | Values |
|---|---|
| Fixtures | 4 in-repo 48 kHz stereo items, 10.0 s each |
| Profiles | VBR-1 … VBR-6 |
| Lanes | Ferrite FPE (default engine), Ferrite Q31 (`--engine q31`), Opus (`libopus`), Apple AAC (`afconvert`, macOS) |
| Scored pairs | 96 lane rows + 4 identical-pair ceiling rows = **100** |
| Metric | ViSQOL **v3**, audio mode, 48 kHz, SVR `libsvm_nu_svr_model.txt` |

The question this answers: what does each Ferrite VBR profile actually deliver, in
bitrate and in perceptual score, and how does that compare with Opus and Apple AAC
**at the same measured bitrate**. The Apple AAC lane was measured on macOS (§2);
the Ferrite/Opus rows were originally the PR #125 run, preserved unchanged and
verified against a full re-run on the macOS host (§4.5), and were superseded at
VBR-1..4 (both engines' matched external targets included) by the tuning re-run
(§4.6).

## 2. Toolchain and provenance

| Component | Detail |
|---|---|
| Encoder | `aac-convert` **0.8.0**, `cargo build --release -p aac-convert`, `rustc 1.100.0 (0ef1bc386 2026-11-09)`, binary SHA-256 `58c49970f00cd13d53af73c2ac7a39683c9f96b57b0f3ed01b334c83e3f982e3` (Apple-lane verification re-run: `aac-convert` **0.9.0**, `rustc 1.99.1`, binary SHA-256 `1bc511dbd273a090ceda26d4c7a4a00c5a40e70e23c951a7b1b9975ffdb66edd`; encoder sources unchanged between the two — §4.5. Tuning re-run: `aac-convert` **0.9.0** with the VBR 1–4 FPE tuning, `rustc 1.99.1 (58cf8f9c3 2026-10-13)`, binary SHA-256 `d4e0618827aee49ba88d017b3b34e20be87489b59606578e1caa3c57f78c3637` — §4.6) |
| ViSQOL image | `jonashaag/visqol:v3`, manifest digest `sha256:693652aa4c919538ecfdd2759a813493e34f01216d20c4b6dcae2104f40658d1` |
| ViSQOL binary | `/visqol/visqol`, SHA-256 `568b4d8f26a74ad2d971e2d4d83bf752955b3958c6fe3c3e4bbf2537a89b3198` |
| ViSQOL conformance | **300** (printed by the binary at run time — see §4.1) |
| SVR model | `/visqol/model/libsvm_nu_svr_model.txt`, SHA-256 `1e8246ed33bf36dc5c859351f7110f2cd31f98661989715c0fcf974ec48d3e2e` |
| Decode / Opus encode | `ffmpeg n9.0.2-17-g2a571b6068` (static build, `libopus` encoder present) |
| Apple encoder | `afconvert` Version 2.0 (`/usr/bin/afconvert`, AudioToolbox AAC-LC) |
| Apple-lane decode | Homebrew `ffmpeg 9.0.2` (`--enable-libopus --enable-audiotoolbox`), macOS |
| Host | Intel Xeon 6985P-C @ 2.30 GHz, 5 vCPU, Debian 13 (trixie), Linux 6.18.62 x86_64 |
| Apple-lane host | Apple M5, macOS 27.0.1 (Build 26A434), arm64; Docker Engine 29.8.2 via OrbStack (`linux/amd64` ViSQOL image) |
| Python | 3.12.14, numpy 2.5.5 (harness dependency only; no Cargo dependency added). Apple lane: Python 3.15.0, numpy 2.5.5 |

**Image identity is pinned to the same image the v0.7.0 OD-40 §7 annex used**, and the
extracted binary and SVR model match that annex's recorded SHA-256 values exactly.

**Container note.** The measurement environment had no reachable Docker daemon, so the
harness ran with `--visqol-mode bin`: the `visqol` binary and SVR model were extracted
from the pinned image digest through the registry API (`--fetch-image-binary`, which
verifies the manifest digest and both SHA-256 values above) and invoked with the **same
flags** the container invocation uses. No substitute metric, re-implementation or
re-build is involved — the bytes that produced every number below are the image's own
`/visqol/visqol`, and the run printed `ViSQOL conformance version: 300`, matching the
annex's recorded conformance version. `--visqol-mode docker` executes the annex command
verbatim on any host where a Docker daemon is available. The Apple-lane run used
`--visqol-mode docker` on macOS (OrbStack, `--platform linux/amd64`): Docker reports
the same manifest digest `sha256:693652aa…` for the pulled image, and the run printed
`ViSQOL conformance version: 300` again (§4.5).

## 3. Methodology

The protocol is the v0.7.0 OD-40 §7 annex protocol, applied unchanged and only extended
in the number of profiles, fixtures and codecs.

### 3.1 Corpus

| Label | File in `rust/src/aac_enc/testdata/` |
|---|---|
| `music` | `m7-music-stereo-48k.wav` |
| `speech-clean` | `m7-speech-clean-stereo-48k.wav` |
| `speech-pauses` | `m7-speech-pauses-stereo-48k.wav` |
| `eroica` | `m8-music-eroica-stereo-48k.wav` |

All four are 48 000 Hz stereo, 480 000 frames (10.000 s), 16-bit PCM. Each is converted
to 16-bit FLAC and **verified bit-exact back to the fixture PCM (4/4)** before encoding,
so the reference scored against is exactly the repository fixture.

### 3.2 Encoding

| Lane | Invocation |
|---|---|
| Ferrite FPE | `aac-convert --format adts --vbr <1..6> --engine fpe <fixture.flac> <out.adts>` |
| Ferrite Q31 | `aac-convert --format adts --vbr <1..6> --engine q31 <fixture.flac> <out.adts>` |
| Opus | `ffmpeg -i <fixture.flac> -c:a libopus -b:a <kbps>k -vbr constrained -ar 48000 <out.opus>` |
| Apple AAC | `afconvert -f m4af -d aac -s 2 -b <calibrated bps> <fixture.flac> <out.m4a>` (macOS only; calibration below) |

Lane identity is taken from `aac-convert`'s own summary line, not assumed; the CSV
records it per row, and every FPE row reports `FPE+tonality=1+ath@96` while every Q31
row reports `Q31`.

**Bitrate matching.** The external lanes are encoded at the **measured** bitrate of the
matching Ferrite FPE row for that fixture and profile (`-b:a <round(kbps)>k`,
constrained VBR so the target is respected), so every comparison is rate-matched by
construction rather than by nominal profile number. Where two profiles land on the same
integer rate (for example `speech-clean` VBR-1/2/3 at ~51 kbps) the Opus rows are the same
encode and reproduce the same score — that is a consequence of matching, not a
duplication bug.

**Apple AAC rate matching (calibration).** The originally specified invocation,
`-s 3` (VBR), **ignores `-b` entirely** on this macOS/`afconvert`: the output size is
identical (143.01 kbps on `music`, 61.6 kbps on `speech-clean`) for every `-b`
from 32 to 190 kbps, and `-q` selects only three coarse rates (~141/143/150 kbps on
`music`). Strategy `-s 2` (VBR_constrained, the analogue of the Opus lane's constrained
VBR) honours `-b` only approximately — for example `-b 92000` on `music` delivers
110.6 kbps — and rejects stereo `-b` below 64 000 bps (`Couldn't set audio converter
property ('!dat')`). The harness therefore calibrates `-b` per cell: probe-encode,
scale `-b` by `target/measured`, keep the file closest to the target, at most 6 probes,
goal within 1.5 % of the matched integer target. Observed outcome over the 24 Apple
rows: every in-range cell (target ≥ 61 kbps) lands within **2.88 %** of target; the six
cells targeting 51–52 kbps (`speech-clean`/`speech-pauses` VBR-1…3) hit the 64 kbps
floor and land at **+6.09 % … +9.71 %** over target (55.17/55.95 kbps measured). The
measured rate in the CSV is the record in every case; those six cells are not as
tightly matched as the Opus cells and are flagged wherever they are quoted (§5–§7).

### 3.3 Decoding and alignment — measured, not assumed

Each stream is decoded to 48 kHz stereo raw PCM with `ffmpeg`, then aligned:

1. the integer codec delay is the argmax of the **normalized** cross-correlation over
   ±8192 samples (the reference/delayed overlap energy is accumulated per lag, so silent
   passages cannot pull the peak off the true delay);
2. the decoded stream is shifted by that delay and truncated to the reference length;
3. an independent residual search over ±4096 samples on the first 2 s must return **0**.

Measured result over the 96 scored rows:

| Lane | Rows | Measured delay | Residual argmax | Waveform NCC range |
|---|---:|---|---|---|
| Ferrite FPE | 24 | **1600** samples (24/24) | **0** (24/24) | 0.9421 – 0.99993 |
| Ferrite Q31 | 24 | **1600** samples (24/24) | **0** (24/24) | 0.9422 – 0.99996 |
| Opus | 24 | **0** (18/24) and **−3** (6/24, `speech-clean`) | **0** (24/24) | 0.9922 – 0.9994 |
| Apple AAC | 24 | **0** (24/24) | **0** (24/24) | 0.9927 – 0.9999 |

The 1 600-sample AAC delay is the constant already documented in the Phase-3 matrix and
the OD-40 annex; `ffmpeg` performs no priming trim, so the decoded stream is
`471 × 1024 = 482 304` frames against 480 000 reference frames and the excess is removed
explicitly. The −3-sample Opus value on `speech-clean` is a real decoder offset, applied
by prepending three zero samples; it is reported rather than silently absorbed.

Apple AAC priming needs **no harness correction**: `afconvert` writes an M4A edit list
(encoder-delay entry of 2112 samples = 44 ms) and `ffmpeg` honours it on decode, so the
decoded stream is already exactly 480 000 frames aligned to the reference. The measured
lag is therefore 0 on all 24 Apple rows and the independent residual search returns 0 on
all 24 — verified, not assumed (the alignment search would have found and reported any
other value, as it does for the Ferrite and Opus lanes).

### 3.4 Scoring

```bash
docker run --rm --platform linux/amd64 \
  -v "$WORK:/work" --user "$(id -u):$(id -g)" -w /visqol \
  jonashaag/visqol:v3 \
  --batch_input_csv /work/batch.csv \
  --results_csv /work/results.csv \
  --similarity_to_quality_model /visqol/model/libsvm_nu_svr_model.txt
```

Audio mode is ViSQOL's default at 48 kHz: `--use_speech_mode` is **not** passed, and no
`--use_unscaled_speech_mos_mapping` is used. Every pair is scored in one batch;
`batch.csv` is `reference,degraded` and `results.csv` returns `moslqo`.

### 3.5 Bitrate definition

Bitrate = **encoded file size × 8 / 10.000 s**, the definition used by the Phase-3 matrix
and the OD-40 annex. It therefore includes container framing: ADTS adds a 7-byte header
per 1 024-sample frame (3 297 B per 10 s ≈ **2.64 kbps** at 48 kHz), M4A and Ogg add less.
This basis is *conservative for Ferrite* against Opus and Apple AAC in the tables below; at 51 kbps the
ADTS share is ~5 %, at 190 kbps ~1.4 %.

## 4. Validation

### 4.1 The harness reproduces the v0.7.0 OD-40 §7 annex cell

The annex reports `m7-music` at VBR-6, `--engine fpe`, as **189.560 kbps / MOS-LQO
4.715776**. This run measures **189.560 kbps / 4.71575** for the same cell at the same
encoded size (236 950 B, 471 ADTS frames) and the same 1 600-sample delay. The agreement
is within **3 × 10⁻⁵ MOS-LQO**; the residual difference is consistent with a different
`ffmpeg` **build** (the annex used a macOS `ffmpeg 9.0.2`, this run the Linux `9.0.2`
static build) rather than with a different metric or method. The run also printed
`ViSQOL conformance version: 300`, the annex's recorded conformance version.

### 4.2 Scale ceiling

Scoring each fixture against itself returns **4.73210 on 4/4** — the documented audio-mode
SVR ceiling of 4.7321, reproduced here. Every number in §5 is on a 0–4.7321 scale, and
cells near the top are compressed by construction.

### 4.3 Determinism

Repeated full sweeps — separate work directories, separate encodes and decodes, and one
of them against a second, independently extracted copy of the same image binary —
produced a **byte-identical** `visqol-vbr-sweep.csv` across all 76 rows and all columns,
including every MOS-LQO value to five decimals.

### 4.4 FLAC round trip

WAV → FLAC → WAV is bit-exact on 4/4 fixtures, so the scored reference is the repository
fixture PCM itself.

### 4.5 Cross-host verification of the PR #125 rows (Apple-lane run, 2026-12-10)

The Apple lane required a macOS host, so the full sweep was re-run there
(`main @ 75f2894`, Docker-mode ViSQOL — same pinned image digest `sha256:693652aa…`,
binary and model SHA-256 as §2, printed conformance **300**) as a control: all four
lanes, all 100 pairs. Cell-by-cell against the PR #125 rows above:

- **Ferrite encoded sizes are identical on 48/48 FPE+Q31 rows** (encoder sources are
  unchanged between `3203f02` and `75f2894`; only the Cargo version differs).
- MOS-LQO deltas are decode-build noise: max |Δ| **0.00037** (FPE) and **0.00034**
  (Q31); Opus max |Δ| **0.00909** (mean 0.00291), consistent with the macOS Homebrew
  `ffmpeg`/`libopus` build differing from the Linux static build (six `speech-clean`
  Opus files differ by 2–33 bytes; all other Opus files are byte-identical and decode
  through a different build).
- The identical-pair ceiling reproduced at **4.73210 on 4/4**, and every alignment
  result (measured delay, residual 0) reproduced exactly.

On that evidence the PR #125 FPE/Q31/Opus/identical rows are preserved **byte-for-byte**
in the CSV and the 24 Apple rows from the macOS run are merged in; the two groups are
one table because the metric binary, methodology and (verified) encoder outputs are
identical, with host/decode-build differences bounded above at 0.0091 MOS-LQO. A fresh
full run on macOS would replace the non-Apple MOS values by amounts within those bounds
(§8).

### 4.6 Tuning re-run verification (2026-12-10, `feat/vbr14-perceptual-tuning`)

The full 100-pair sweep was re-run on macOS (arm64, Docker-mode ViSQOL — same
pinned image digest, conformance **300**) after the FPE-only VBR-1..4 tuning
([`vbr14-tuning.md`](vbr14-tuning.md)):

- **Q31 encoded sizes identical on 24/24 rows** and **FPE VBR-5/6 sizes
  identical on 8/8 rows** against the rows above; MOS-LQO deltas on those
  32 rows are at most **0.00034** (decode-build noise, §4.5 bounds). This
  reproduces the tuning invariant independently of the in-tree regression
  test (`vbr14_tuning_preserves_q31_and_vbr56_bytes`).
- Only the 16 FPE VBR-1..4 rows moved (plus the Opus/Apple targets matched
  to them). The identical-pair ceiling reproduced at **4.73210 on 4/4**.
- One alignment anomaly: `speech-pauses` Opus VBR-1 (46 kbps target) reports
  `residual_lag = 2` in this run (all other 99 rows report 0). That cell's
  harness alignment is silence-dominated in its first 2 s; the measured MOS
  is reported as produced and flagged wherever that row is quoted.

### 4.7 Apple VBR-1..4 realignment verification (2026-12-10, `main @ e0beb01`)

On branch `docs/v100-apple-aac-realign` (from `origin/main @ e0beb01`, after PR
#132 merged, hence including the PR #130 tuning and PR #131 CBR mode), the
macOS Apple lane was re-run alone for VBR-1..4, matched to the tuned FPE rates
(mean 71.39 / 76.54 / 82.07 / 90.33 kbps in §5):

```bash
python3.14 rust/tools/visqol-sweep.py --lanes apple --vbr 1,2,3,4 \
  --visqol-mode docker --work /tmp/visqol-realign-work \
  --out-csv /tmp/visqol-realign-apple14.csv --keep-work
```

Host/provenance: Apple M5, macOS 27.0.1 (26A434); `aac-convert` 0.9.0 built
from `e0beb01` (`rustc 1.99.1`, binary SHA-256
`13087d232bb67dd555f6a22fcfe4729d6127c61a551378ad9307ab7899ba7eba`);
Homebrew `ffmpeg 9.0.2`; Python 3.14.8 / numpy 2.5.2 (harness alignment only —
scoring is the pinned Docker binary); `jonashaag/visqol:v3` digest
`sha256:693652aa…`, printed conformance **300**, identical ceiling 4.73210 on
4/4.

- The FPE encodes (used by the harness only to derive the matched targets)
  reproduced the committed §5 encoded sizes **16/16** at VBR-1..4, so every
  integer Apple target is unchanged (e.g. `music` 99/106/115/127 kbps;
  `speech-clean`/`speech-pauses` 46/50/53 kbps at VBR-1..3, at the 64 kbps
  stereo floor as in §3.2).
- The 16 Apple rows reproduced the committed CSV **byte-for-byte in every
  column** (bytes, kbps, MOS-LQO, NCCs), with `lag_measured = 0`,
  `lag_applied = 0` and **`residual_lag = 0` on 16/16**.
- Consequently no numeric row changes in this verification: the CSV (all
  lanes, VBR-5/6 included), the §5 tables and the root `README.md` summary
  already hold the PR #130-matched Apple values. This section is the
  post-#132 provenance record for that alignment.

## 5. Results

Mean across the four fixtures. `Δ Q31−FPE`, `Δ Opus−FPE` and `Δ Apple−FPE` are MOS-LQO
differences at the *measured* rates shown.

| Profile | FPE kbps | FPE MOS-LQO | Q31 kbps | Q31 MOS-LQO | Opus kbps | Opus MOS-LQO | Apple kbps | Apple MOS-LQO | Δ Q31−FPE | Δ Opus−FPE | Δ Apple−FPE |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| VBR-1 | 71.39 | 4.6536 | 78.46 | 4.3146 | 72.16 | 4.4818 | 76.80 | 4.5697 | −0.3390 | −0.1718 | −0.0839 |
| VBR-2 | 76.54 | 4.6620 | 76.79 | 4.3099 | 77.67 | 4.5106 | 80.01 | 4.5798 | −0.3520 | −0.1514 | −0.0822 |
| VBR-3 | 82.07 | 4.6772 | 85.33 | 4.4695 | 83.23 | 4.5726 | 83.64 | 4.5919 | −0.2077 | −0.1045 | −0.0853 |
| VBR-4 | 90.33 | 4.6873 | 104.35 | 4.5002 | 91.92 | 4.6226 | 91.57 | 4.6129 | −0.1871 | −0.0647 | −0.0744 |
| VBR-5 | 128.91 | 4.7085 | 147.77 | 4.7163 | 130.61 | 4.6959 | 126.83 | 4.6935 | +0.0078 | −0.0126 | −0.0150 |
| VBR-6 | 129.43 | 4.7098 | 150.89 | 4.7188 | 131.36 | 4.6962 | 127.05 | 4.6950 | +0.0091 | −0.0136 | −0.0148 |

The tuned FPE ladder is strictly monotonic in both mean bitrate
(71.39 < 76.54 < 82.07 < 90.33 < 128.91 < 129.43 kbps) and mean MOS-LQO
(4.6536 < 4.6620 < 4.6772 < 4.6873 < 4.7085 < 4.7098), resolving the VBR-1/VBR-2
inversion in the pre-tuning rows (71.69 kbps/4.3060 vs 69.93 kbps/4.3045).

Profile context from the [VBR reference](../vbr-profiles.md) — the coded bandwidth limit
matters for reading these rows. Since the tuning, the FPE engine at VBR-1..4
uses its own bandwidth ladder (last row); Q31 and FPE VBR-5/6 use the upstream
row:

| | VBR-1 | VBR-2 | VBR-3 | VBR-4 | VBR-5 | VBR-6 |
|---|---:|---:|---:|---:|---:|---:|
| Nominal stereo bitrate | 40 kbps | 64 kbps | 96 kbps | 128 kbps | 192 kbps | 192 kbps |
| Bandwidth limit (upstream/Q31) | 13.0 kHz | 13.0 kHz | 15.75 kHz | 16.5 kHz | 19.29 kHz | 20.0 kHz |
| Bandwidth limit (FPE tuned) | 18.25 kHz | 18.5 kHz | 18.75 kHz | 19.0 kHz | 19.29 kHz | 20.0 kHz |

### 5.1 Per fixture

**`music`** (`m7-music-stereo-48k.wav`)

| Profile | FPE kbps | FPE MOS | Q31 kbps | Q31 MOS | Opus kbps | Opus MOS | Apple kbps | Apple MOS |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| VBR-1 | 98.75 | 4.6476 | 93.46 | 3.7286 | 100.56 | 4.4156 | 100.29 | 4.3543 |
| VBR-2 | 106.14 | 4.6534 | 90.07 | 3.7133 | 107.87 | 4.4273 | 106.04 | 4.3738 |
| VBR-3 | 114.77 | 4.6796 | 101.11 | 4.1324 | 116.94 | 4.5760 | 116.42 | 4.4162 |
| VBR-4 | 127.42 | 4.6899 | 129.11 | 4.2178 | 129.00 | 4.6269 | 128.40 | 4.4780 |
| VBR-5 | 188.05 | 4.7086 | 200.74 | 4.7172 | 190.33 | 4.7149 | 185.43 | 4.6985 |
| VBR-6 | 189.56 | 4.7158 | 205.41 | 4.7250 | 192.34 | 4.7155 | 185.42 | 4.6985 |

**`speech-clean`** (`m7-speech-clean-stereo-48k.wav`)

| Profile | FPE kbps | FPE MOS | Q31 kbps | Q31 MOS | Opus kbps | Opus MOS | Apple kbps | Apple MOS |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| VBR-1 | 46.15 | 4.6613 | 63.79 | 4.5514 | 45.92 | 4.5212 | 55.95 | 4.6754 |
| VBR-2 | 49.69 | 4.6754 | 63.38 | 4.5552 | 49.84 | 4.5296 | 55.95 | 4.6754 |
| VBR-3 | 53.10 | 4.6811 | 69.86 | 4.5584 | 52.73 | 4.5425 | 55.95 | 4.6754 |
| VBR-4 | 57.80 | 4.6957 | 81.02 | 4.5676 | 59.35 | 4.6467 | 57.65 | 4.6735 |
| VBR-5 | 78.38 | 4.7187 | 102.32 | 4.7280 | 79.46 | 4.6799 | 76.96 | 4.6950 |
| VBR-6 | 78.43 | 4.7186 | 103.47 | 4.7263 | 79.46 | 4.6799 | 76.96 | 4.6950 |

**`speech-pauses`** (`m7-speech-pauses-stereo-48k.wav`)

| Profile | FPE kbps | FPE MOS | Q31 kbps | Q31 MOS | Opus kbps | Opus MOS | Apple kbps | Apple MOS |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| VBR-1 | 46.23 | 4.6750 | 63.25 | 4.5897 | 46.63 | 4.5244 | 55.17 | 4.6791 |
| VBR-2 | 50.12 | 4.6797 | 62.90 | 4.5876 | 51.33 | 4.6173 | 55.17 | 4.6791 |
| VBR-3 | 53.43 | 4.6948 | 68.08 | 4.5921 | 54.29 | 4.6435 | 55.17 | 4.6791 |
| VBR-4 | 58.91 | 4.6962 | 79.52 | 4.6003 | 60.31 | 4.6773 | 58.95 | 4.6856 |
| VBR-5 | 80.00 | 4.7209 | 100.65 | 4.7272 | 81.41 | 4.7074 | 79.88 | 4.7134 |
| VBR-6 | 80.17 | 4.7207 | 101.86 | 4.7277 | 81.41 | 4.7074 | 79.88 | 4.7134 |

**`eroica`** (`m8-music-eroica-stereo-48k.wav`)

| Profile | FPE kbps | FPE MOS | Q31 kbps | Q31 MOS | Opus kbps | Opus MOS | Apple kbps | Apple MOS |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| VBR-1 | 94.43 | 4.6303 | 93.34 | 4.3887 | 95.53 | 4.4659 | 95.78 | 4.5700 |
| VBR-2 | 100.21 | 4.6396 | 90.83 | 4.3837 | 101.64 | 4.4683 | 102.88 | 4.5908 |
| VBR-3 | 106.97 | 4.6532 | 102.27 | 4.5950 | 108.95 | 4.5286 | 107.04 | 4.5969 |
| VBR-4 | 117.20 | 4.6675 | 127.75 | 4.6149 | 119.01 | 4.5395 | 121.26 | 4.6144 |
| VBR-5 | 169.21 | 4.6858 | 187.38 | 4.6928 | 171.23 | 4.6812 | 165.06 | 4.6672 |
| VBR-6 | 169.54 | 4.6840 | 192.82 | 4.6964 | 172.24 | 4.6820 | 165.93 | 4.6730 |

### 5.2 Q31 against FPE, cell by cell

At VBR-5/6 the two lanes remain within ~0.01 MOS-LQO as before. At VBR-1..4
they now diverge by design: tuned FPE leads Q31 by 0.05–0.94 MOS-LQO per cell
(the tuning is FPE-only; Q31 bytes are unchanged — §4.6).

| Fixture | VBR | Q31 rate vs FPE | Δ MOS-LQO |
|---|---|---:|---:|
| `music` | 1 | -5.36 % | −0.9190 |
| `music` | 2 | -15.14 % | −0.9401 |
| `music` | 3 | -11.90 % | −0.5472 |
| `music` | 4 | +1.32 % | −0.4720 |
| `music` | 5 | +6.75 % | +0.0086 |
| `music` | 6 | +8.36 % | +0.0092 |
| `speech-clean` | 1 | +38.21 % | −0.1099 |
| `speech-clean` | 2 | +27.57 % | −0.1202 |
| `speech-clean` | 3 | +31.55 % | −0.1227 |
| `speech-clean` | 4 | +40.17 % | −0.1281 |
| `speech-clean` | 5 | +30.54 % | +0.0093 |
| `speech-clean` | 6 | +31.92 % | +0.0077 |
| `speech-pauses` | 1 | +36.83 % | −0.0853 |
| `speech-pauses` | 2 | +25.51 % | −0.0921 |
| `speech-pauses` | 3 | +27.43 % | −0.1027 |
| `speech-pauses` | 4 | +34.98 % | −0.0959 |
| `speech-pauses` | 5 | +25.82 % | +0.0064 |
| `speech-pauses` | 6 | +27.05 % | +0.0070 |
| `eroica` | 1 | -1.15 % | −0.2416 |
| `eroica` | 2 | -9.37 % | −0.2558 |
| `eroica` | 3 | -4.40 % | −0.0582 |
| `eroica` | 4 | +9.01 % | −0.0527 |
| `eroica` | 5 | +10.74 % | +0.0070 |
| `eroica` | 6 | +13.73 % | +0.0124 |

## 6. Findings

**F1 — The nominal VBR bitrates are reference points, not delivered rates.**
(pre-tuning numbers quoted here; tuned FPE rates are in §5/F8.) Measured
FPE rates at VBR-1 are 92.2 kbps on `music` and 91.5 kbps on `eroica` against a 40 kbps
nominal, but 51.5/51.6 kbps on the speech fixtures; at VBR-5/6 the two speech fixtures
reach only 78–80 kbps against 192 kbps nominal. The spread between the most and least
expensive fixture is **1.8× at VBR-1**. Any statement about "what VBR-n costs" has to be
content-qualified, and rate-matched comparison (as in §5) is the only fair basis.

**F2 — The mid-ladder bandwidth steps, not the bitrate, dominate the music scores.**
On `music`, VBR-2 delivers 89.0 kbps at MOS 3.727 and VBR-3 delivers 99.3 kbps at 4.132 —
**+0.41 MOS-LQO for +11.6 % bits**, and the corresponding change is the coded bandwidth
limit moving from 13.0 kHz to 15.75 kHz. The same shape appears at VBR-3 → VBR-4
(+0.08 MOS for +27.9 % bits, bandwidth 15.75 → 16.5 kHz) and at VBR-4 → VBR-5 (+0.50 MOS
for +48 % bits, 16.5 → 19.29 kHz). This is consistent with the bandwidth limit being the
dominant perceptual lever on music, but the rate also rises in every one of those steps,
so the two effects are **confounded here and not separated**. Separating them needs a
bandwidth-only experiment at fixed rate, which this run did not perform.

**F3 — VBR-1 and VBR-2 are indistinguishable from each other on every fixture.**
(SUPERSEDED at VBR-1/2 by the tuning — F8: the tuned ladder separates them in
both mean rate and mean MOS on every fixture.) On
`music` 3.7122 vs 3.7274, on `speech-clean` 4.5379 vs 4.5299, on `speech-pauses` 4.5837
vs 4.5793, on `eroica` 4.3902 vs 4.3815, at rates within 3.5 % of each other (observed
maximum 3.45 %). Both share
the 13.0 kHz bandwidth limit. Nothing in this data justifies preferring one over the
other, and the difference between them is far below anything ViSQOL resolves.

**F4 — FPE and Q31 differ by ≲0.011 MOS-LQO on the fixture mean while Q31 costs
1.2 %–35.9 % more bits.** (SUPERSEDED at VBR-1..4 by the tuning — F8/§5.2: tuned
FPE now leads Q31 by 0.19–0.35 mean MOS-LQO at VBR-1..4; the statement below
remains exact at VBR-5/6.) The mean MOS difference is +0.0046 … +0.0106 in Q31's favour,
and the per-cell difference spans −0.0141 … +0.0165; the worst single cell, `music` VBR-1
at +0.0165, is still within the resolution this metric demonstrated elsewhere in the
project. The rate premium is 1.2–2.2 % on the two music fixtures at VBR-1…VBR-4,
6.8–13.7 % at VBR-5/6 across fixtures, and **22.6–35.9 % on the two speech fixtures at
every profile**. Read as a rate/quality trade, the FPE default buys back a fifth to a
third of the bitrate on speech for a perceptual difference at or below the noise level of
this metric. Q31 loses in three cells (`music` VBR-2 −0.0141, `eroica` VBR-1 −0.0015,
`eroica` VBR-4 −0.0036), at the same magnitude as the cells where it wins.

**F5 — At matched bitrate, Opus leads on music at low and mid rates and converges at the
top.** (SUPERSEDED at VBR-1..4 by the tuning — F8: tuned FPE now leads Opus by
0.065–0.172 mean MOS-LQO at VBR-1..4 and in all 16 fixture cells at those
profiles.) The largest gap is `music` at ~93 kbps (**+0.68 MOS-LQO**, 4.3932 vs 3.7120) and
~127–129 kbps (**+0.41**, 4.6272 vs 4.2130). On `eroica` the direction reverses in the
middle of the ladder (−0.13 at ~101 kbps, −0.07 at ~127 kbps) and on the two speech
fixtures the lanes sit within ±0.09 of each other (largest: +0.083 on `speech-clean`
VBR-4). At the top of the ladder (128–131 kbps mean) all three lanes are within 0.05 of
the metric ceiling and Opus is marginally behind (−0.013 mean). No single ordering holds across content, rates and codecs — which is the
expected result for two codecs that both saturate an audio-mode SVR mapping.

**F6 — VBR-6 is essentially free against VBR-5.** Mean +0.52 kbps (+0.4 %) for +0.0013
MOS-LQO; per fixture the two are within 0.002 MOS everywhere except `music` (+0.0072).
That is consistent with VBR-6 differing from VBR-5 only in the configured bandwidth
(20.0 kHz vs 19.293 kHz), and it supports no claim of perceptual improvement from that
change. The Apple lane shows the same shape (VBR-5→6 mean +0.21 kbps, +0.0014 MOS).

**F7 — Apple AAC at matched rate is well ahead of Ferrite at low/mid rates, behind
Opus on `music`, ahead of both on `eroica`/`speech` in the middle, and converges with
everyone at the top.** (SUPERSEDED at VBR-1..4 by the tuning — F8: tuned FPE now
leads Apple by 0.074–0.085 mean MOS-LQO at VBR-1..4, noting the Apple speech
cells at VBR-1..3 sit at the 64 kbps floor, +19…+21 % over the new ~46–53 kbps
targets.) Mean Δ Apple−FPE is **+0.116 … +0.219** at VBR-1…VBR-4 and
−0.015 at VBR-5/6. The largest single cells are `music` VBR-1 (**+0.466** at
90.70 vs 92.19 kbps) and VBR-2 (+0.428). Apple is below Opus on every `music` cell
(−0.017 … −0.232) yet ahead of Ferrite and Opus on `eroica` VBR-1/2/4 (e.g. VBR-1
4.5662 vs Opus 4.4787, FPE 4.3902) and effectively tied with Ferrite at VBR-3
(4.5908 vs 4.5937) while well ahead of Opus there (4.4683). On the speech
fixtures Apple leads at VBR-1…4, but the VBR-1…3 cells carry the +6.09…+9.71 % rate
premium of §3.2; at the rate-matched VBR-4 cells the lead over FPE remains
(+0.135 `speech-clean`, +0.094 `speech-pauses`, at −1.0 %/−1.6 % of the FPE rate).
Apple is below FPE in only six cells, all VBR-5/6 ceiling cells, by at most 0.024.
As with F5, no single ordering holds: the same encoder is second, first, and joint
at the ceiling depending on content and rate.

**F8 — The VBR 1–4 FPE tuning makes the ladder monotonic and moves FPE ahead of
Opus and Apple AAC at matched rate on this corpus** ([`vbr14-tuning.md`](vbr14-tuning.md)).
Mean Δ Opus−FPE is now **−0.172 / −0.151 / −0.105 / −0.065** at VBR-1..4
(pre-tuning: +0.207 / +0.208 / +0.057 / +0.126), and mean Δ Apple−FPE is
**−0.084 / −0.082 / −0.085 / −0.074**. The mean FPE bitrate across VBR-1..4 rose
by only **+2.9 %** (77.8 → 80.1 kbps; VBR-1 and VBR-4 actually fell), so the
closure is a quality-per-bit gain at matched rate, not rate inflation. The
diagnosis behind it (§F8 in the tuning report): at the upstream bandwidths,
attack frames intermittently decode near-silent/garbled in *both* engines
(Q31 included, byte-identical frames), while the tuned FPE bandwidth ladder
(18.25/18.5/18.75/19.0 kHz) clears those frames; the fixtures carry negligible
energy above 13 kHz, so the gain is not attributable to coding HF content.
Held-out transient/tonal/dense signals confirm the effect generalizes
(tuning report §5), including fixing a MOS-LQO 1.60 → 4.46 dense-noise
collapse at VBR-1 that the standard fixtures do not expose.

## 7. Limitations — what this does not establish

- **The Apple lane is rate-matched by calibration, not by a single `-b` setting**
  (§3.2): `afconvert -s 3` ignores `-b`, so the lane uses `-s 2` (VBR_constrained) —
  a rate-matched Apple AAC-LC encode, **not** Apple's unconstrained VBR quality mode
  as shipped in iTunes/Music. Six speech cells sit +6.09…+9.71 % over their Ferrite
  target (64 kbps stereo floor); all other Apple cells are within 2.88 %. The Apple
  rows were measured on macOS with a different `ffmpeg` decode build than the Linux
  rows; §4.5 bounds that effect at ≤0.0091 MOS-LQO. In the tuning re-run the
  speech VBR-1 targets fell to ~46 kbps, so those floor cells are now
  +19…+21 % over target (55.17/55.95 kbps measured) — the Apple VBR-1..3
  speech comparisons are correspondingly looser.
- **One Opus cell carries a residual alignment offset.** `speech-pauses`
  Opus VBR-1 reports `residual_lag = 2` in the tuning re-run (§4.6); treat
  that single cell with care.
- **Not a listening test.** ViSQOL is a signal-based objective metric. No subjective
  score, preference test or confidence interval is reported, and none is implied.
- **Absolute values are tied to conformance 300.** This is the `jonashaag/visqol:v3`
  binary, exactly as in the OD-40 annex and, like that annex, its cells are **not
  cross-comparable** with the Phase-3 matrix's conformance-333 build. Comparisons inside
  this record are valid because one binary scored every row.
- **The metric compresses near the ceiling.** Identical pairs score 4.7321, so cells in
  the 4.68–4.73 band cannot be ordered reliably; the top of every ladder in §5 sits in
  that band.
- **Four fixtures, 10 s each, two environments.** No claim of corpus-level or
  platform-level generality is made. The encoder is deterministic across runs (verified
  byte-identically), but the Ferrite/Opus rows are x86-64/Linux-hosted (one `ffmpeg`
  build for decode) and the Apple rows are macOS/ARM64-hosted (Homebrew `ffmpeg`);
  §4.5 quantifies the cross-host difference.
- **Rate basis includes container framing** (§3.5), and Opus targets are rounded to whole
  kbps with constrained VBR, so matched rates differ from the Ferrite row by up to 3.3 %
  (observed maximum: `speech-pauses` VBR-1, 53.33 vs 51.61 kbps; on music and `eroica`
  the maximum is 1.5 %). Apple targets are calibrated to the same integer rate (§3.2)
  with observed deviations up to 2.88 % in range and +9.71 % at the 64 kbps floor.
- **Opus at ~50 kbps on the speech fixtures** is one encode reused across VBR-1/2/3
  because the matching Ferrite rows round to the same integer rate. Those three Opus
  cells are one measurement, not three independent ones. The same applies to Apple AAC
  at the 64 kbps floor (`speech-clean`/`speech-pauses` VBR-1…3 are one encode each),
  and to the speech VBR-5/6 pairs in both external lanes (same integer target).
- **ViSQOL reduces stereo to mono** by the arithmetic mean of channels before scoring, so
  these numbers say nothing about stereo image or channel-level artifacts.

## 8. Reproduction

```bash
cd rust && cargo build --release -p aac-convert && cd ..

python3 rust/tools/visqol-sweep.py \
  --work /tmp/visqol-sweep \
  --out-csv rust/docs/benchmarks/visqol-vbr-sweep.csv \
  --out-md /tmp/visqol-sweep.md
```

With a Docker daemon present the harness uses the image by default. Without one:

```bash
python3 rust/tools/visqol-sweep.py --fetch-image-binary /tmp/visqol-image
python3 rust/tools/visqol-sweep.py \
  --visqol-mode bin --visqol-bin /tmp/visqol-image/visqol \
  --visqol-model-dir /tmp/visqol-image ...
```

`--fetch-image-binary` pulls the layers of the pinned manifest digest and refuses to
continue if the manifest digest, the `visqol` binary SHA-256 or the SVR model SHA-256
differ from the values in §2. Options `--fixtures`, `--vbr`, `--lanes`, `--conv`,
`--ffmpeg`, `--keep-work` narrow or relocate a run; `--visqol-mode docker` forces the
container path.

The Apple lane runs only where `afconvert` exists (macOS); elsewhere it is skipped.
On macOS, `--lanes apple,fpe` reproduces the Apple rows alone (FPE is encoded anyway
to derive the matched targets). Note on reproducing the committed CSV exactly: the
Ferrite/Opus rows were originally the Linux-host run (§2, §4.5) and are now the
2026-12-10 tuning re-run on macOS (§4.6); a fresh full run on a different
host/`ffmpeg` build reproduces every encoded size (Opus `speech-clean`
within 33 bytes) and the Apple rows, with non-Apple MOS-LQO differing by at most
0.0091 from the committed values (§4.5). Q31 and FPE VBR-5/6 encoded sizes are
build-independent pins (§4.6).

Runtime of a full 76-pair sweep on the §2 host: **≈7 minutes**; the 100-pair macOS
run including Apple calibration probes: **≈8 min 49 s**.

## 9. Data

[`visqol-vbr-sweep.csv`](visqol-vbr-sweep.csv) holds all 100 rows with, per row:
fixture, lane, profile, matched target rate, encoded bytes, measured kbps, MOS-LQO,
measured and applied delay, residual delay, waveform NCC, residual NCC, and the encoder's
own identification string (empty for the external lanes, whose encoders emit no summary
line to the harness). Identical-pair rows (`lane = identical`) carry the ceiling
check of §4.2. The 24 `lane = apple` rows are the macOS run of §4.5, merged into the
PR #125 rows without altering them; all 100 rows were then superseded by the
tuning re-run (§4.6), in which Q31/VBR-5/6 sizes and (within 0.00034) MOS values
reproduced exactly.
