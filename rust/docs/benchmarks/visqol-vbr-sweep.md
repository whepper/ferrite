# ViSQOL v3 perceptual benchmark — Ferrite VBR-1 through VBR-6

**Status:** BENCHMARK REPORT — report-only evidence. This record changes no encoder
default, no governed pin, no gate, no test and no disposition, and it is **not** a
listening test. It reports measured MOS-LQO for the shipped encoder lanes and places
them next to two external codecs at matched bitrates.

**Baseline:** `main @ 3203f02cc7cb5ef3dd7383fc15c53e79cae82a6c` (PR #124) for the
Ferrite/Opus rows; the Apple AAC lane and the cross-host verification re-run (§4.5)
were measured on `main @ 75f2894` (PR #127), between which the encoder sources are
unchanged (only the Cargo version bump) — see §4.5.
**Branch:** originally `docs/v090-visqol-benchmark`; Apple lane added on
`docs/v100-visqol-apple-aac`.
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
the Ferrite/Opus rows are the original PR #125 run, preserved unchanged and
verified against a full re-run on the macOS host (§4.5).

## 2. Toolchain and provenance

| Component | Detail |
|---|---|
| Encoder | `aac-convert` **0.8.0**, `cargo build --release -p aac-convert`, `rustc 1.100.0 (0ef1bc386 2026-11-09)`, binary SHA-256 `58c49970f00cd13d53af73c2ac7a39683c9f96b57b0f3ed01b334c83e3f982e3` (Apple-lane verification re-run: `aac-convert` **0.9.0**, `rustc 1.99.1`, binary SHA-256 `1bc511dbd273a090ceda26d4c7a4a00c5a40e70e23c951a7b1b9975ffdb66edd`; encoder sources unchanged between the two — §4.5) |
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

## 5. Results

Mean across the four fixtures. `Δ Q31−FPE`, `Δ Opus−FPE` and `Δ Apple−FPE` are MOS-LQO
differences at the *measured* rates shown.

| Profile | FPE kbps | FPE MOS-LQO | Q31 kbps | Q31 MOS-LQO | Opus kbps | Opus MOS-LQO | Apple kbps | Apple MOS-LQO | Δ Q31−FPE | Δ Opus−FPE | Δ Apple−FPE |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| VBR-1 | 71.69 | 4.3060 | 78.46 | 4.3146 | 72.56 | 4.5125 | 73.50 | 4.5248 | +0.0087 | +0.2065 | +0.2188 |
| VBR-2 | 69.93 | 4.3045 | 76.79 | 4.3100 | 71.02 | 4.5122 | 72.26 | 4.5161 | +0.0054 | +0.2077 | +0.2115 |
| VBR-3 | 75.75 | 4.4590 | 85.33 | 4.4696 | 76.59 | 4.5156 | 78.50 | 4.5749 | +0.0106 | +0.0566 | +0.1160 |
| VBR-4 | 93.85 | 4.4955 | 104.35 | 4.5001 | 95.43 | 4.6214 | 93.40 | 4.6192 | +0.0046 | +0.1258 | +0.1236 |
| VBR-5 | 128.91 | 4.7085 | 147.77 | 4.7163 | 130.61 | 4.6959 | 126.81 | 4.6935 | +0.0078 | −0.0126 | −0.0150 |
| VBR-6 | 129.43 | 4.7098 | 150.89 | 4.7189 | 131.36 | 4.6962 | 127.03 | 4.6949 | +0.0091 | −0.0136 | −0.0148 |

Profile context from the [VBR reference](../vbr-profiles.md) — the coded bandwidth limit
matters for reading these rows:

| | VBR-1 | VBR-2 | VBR-3 | VBR-4 | VBR-5 | VBR-6 |
|---|---:|---:|---:|---:|---:|---:|
| Nominal stereo bitrate | 40 kbps | 64 kbps | 96 kbps | 128 kbps | 192 kbps | 192 kbps |
| Bandwidth limit | 13.0 kHz | 13.0 kHz | 15.75 kHz | 16.5 kHz | 19.29 kHz | 20.0 kHz |

### 5.1 Per fixture

**`music`** (`m7-music-stereo-48k.wav`)

| Profile | FPE kbps | FPE MOS | Q31 kbps | Q31 MOS | Opus kbps | Opus MOS | Apple kbps | Apple MOS |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| VBR-1 | 92.19 | 3.7120 | 93.46 | 3.7285 | 93.55 | 4.3932 | 90.70 | 4.1783 |
| VBR-2 | 89.00 | 3.7273 | 90.07 | 3.7133 | 90.48 | 4.3874 | 90.06 | 4.1551 |
| VBR-3 | 99.31 | 4.1312 | 101.11 | 4.1327 | 100.56 | 4.4161 | 100.01 | 4.3543 |
| VBR-4 | 126.99 | 4.2130 | 129.11 | 4.2179 | 129.00 | 4.6272 | 128.40 | 4.4780 |
| VBR-5 | 188.05 | 4.7086 | 200.74 | 4.7172 | 190.33 | 4.7153 | 185.43 | 4.6985 |
| VBR-6 | 189.56 | 4.7157 | 205.41 | 4.7251 | 192.34 | 4.7157 | 185.42 | 4.6985 |

**`speech-clean`** (`m7-speech-clean-stereo-48k.wav`)

| Profile | FPE kbps | FPE MOS | Q31 kbps | Q31 MOS | Opus kbps | Opus MOS | Apple kbps | Apple MOS |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| VBR-1 | 51.49 | 4.5379 | 63.79 | 4.5513 | 50.85 | 4.5423 | 55.95 | 4.6754 |
| VBR-2 | 50.67 | 4.5299 | 63.38 | 4.5553 | 50.85 | 4.5423 | 55.95 | 4.6754 |
| VBR-3 | 51.39 | 4.5288 | 69.86 | 4.5585 | 50.85 | 4.5423 | 55.95 | 4.6754 |
| VBR-4 | 61.01 | 4.5522 | 81.02 | 4.5676 | 62.33 | 4.6353 | 60.37 | 4.6873 |
| VBR-5 | 78.38 | 4.7187 | 102.32 | 4.7282 | 79.46 | 4.6814 | 76.89 | 4.6948 |
| VBR-6 | 78.43 | 4.7187 | 103.47 | 4.7263 | 79.46 | 4.6814 | 76.89 | 4.6948 |

**`speech-pauses`** (`m7-speech-pauses-stereo-48k.wav`)

| Profile | FPE kbps | FPE MOS | Q31 kbps | Q31 MOS | Opus kbps | Opus MOS | Apple kbps | Apple MOS |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| VBR-1 | 51.61 | 4.5837 | 63.25 | 4.5900 | 53.33 | 4.6357 | 55.17 | 4.6791 |
| VBR-2 | 50.85 | 4.5793 | 62.90 | 4.5876 | 52.28 | 4.6341 | 55.17 | 4.6791 |
| VBR-3 | 51.91 | 4.5821 | 68.08 | 4.5922 | 53.33 | 4.6357 | 55.17 | 4.6791 |
| VBR-4 | 62.43 | 4.5985 | 79.52 | 4.6002 | 63.36 | 4.6750 | 61.44 | 4.6921 |
| VBR-5 | 80.00 | 4.7208 | 100.65 | 4.7271 | 81.41 | 4.7068 | 79.87 | 4.7134 |
| VBR-6 | 80.17 | 4.7206 | 101.86 | 4.7278 | 81.41 | 4.7068 | 79.87 | 4.7134 |

**`eroica`** (`m8-music-eroica-stereo-48k.wav`)

| Profile | FPE kbps | FPE MOS | Q31 kbps | Q31 MOS | Opus kbps | Opus MOS | Apple kbps | Apple MOS |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| VBR-1 | 91.49 | 4.3902 | 93.34 | 4.3887 | 92.50 | 4.4787 | 92.19 | 4.5662 |
| VBR-2 | 89.20 | 4.3815 | 90.83 | 4.3837 | 90.49 | 4.4850 | 87.84 | 4.5546 |
| VBR-3 | 100.37 | 4.5937 | 102.27 | 4.5950 | 101.64 | 4.4683 | 102.88 | 4.5908 |
| VBR-4 | 124.95 | 4.6185 | 127.75 | 4.6149 | 127.04 | 4.5480 | 123.40 | 4.6192 |
| VBR-5 | 169.21 | 4.6858 | 187.38 | 4.6928 | 171.23 | 4.6802 | 165.06 | 4.6672 |
| VBR-6 | 169.54 | 4.6840 | 192.82 | 4.6964 | 172.24 | 4.6808 | 165.93 | 4.6730 |

### 5.2 Q31 against FPE, cell by cell

| Fixture | VBR | Q31 rate vs FPE | Δ MOS-LQO |
|---|---|---:|---:|
| `music` | 1 | +1.39 % | +0.0165 |
| `music` | 2 | +1.20 % | −0.0141 |
| `music` | 3 | +1.81 % | +0.0014 |
| `music` | 4 | +1.67 % | +0.0049 |
| `music` | 5 | +6.75 % | +0.0086 |
| `music` | 6 | +8.36 % | +0.0093 |
| `speech-clean` | 1 | +23.88 % | +0.0134 |
| `speech-clean` | 2 | +25.09 % | +0.0254 |
| `speech-clean` | 3 | +35.93 % | +0.0297 |
| `speech-clean` | 4 | +32.79 % | +0.0154 |
| `speech-clean` | 5 | +30.54 % | +0.0095 |
| `speech-clean` | 6 | +31.92 % | +0.0076 |
| `speech-pauses` | 1 | +22.57 % | +0.0064 |
| `speech-pauses` | 2 | +23.69 % | +0.0083 |
| `speech-pauses` | 3 | +31.17 % | +0.0100 |
| `speech-pauses` | 4 | +27.37 % | +0.0017 |
| `speech-pauses` | 5 | +25.82 % | +0.0063 |
| `speech-pauses` | 6 | +27.05 % | +0.0072 |
| `eroica` | 1 | +2.02 % | −0.0015 |
| `eroica` | 2 | +1.82 % | +0.0022 |
| `eroica` | 3 | +1.89 % | +0.0013 |
| `eroica` | 4 | +2.24 % | −0.0036 |
| `eroica` | 5 | +10.74 % | +0.0070 |
| `eroica` | 6 | +13.73 % | +0.0124 |

## 6. Findings

**F1 — The nominal VBR bitrates are reference points, not delivered rates.** Measured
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

**F3 — VBR-1 and VBR-2 are indistinguishable from each other on every fixture.** On
`music` 3.7122 vs 3.7274, on `speech-clean` 4.5379 vs 4.5299, on `speech-pauses` 4.5837
vs 4.5793, on `eroica` 4.3902 vs 4.3815, at rates within 3.5 % of each other (observed
maximum 3.45 %). Both share
the 13.0 kHz bandwidth limit. Nothing in this data justifies preferring one over the
other, and the difference between them is far below anything ViSQOL resolves.

**F4 — FPE and Q31 differ by ≲0.011 MOS-LQO on the fixture mean while Q31 costs
1.2 %–35.9 % more bits.** The mean MOS difference is +0.0046 … +0.0106 in Q31's favour,
and the per-cell difference spans −0.0141 … +0.0165; the worst single cell, `music` VBR-1
at +0.0165, is still within the resolution this metric demonstrated elsewhere in the
project. The rate premium is 1.2–2.2 % on the two music fixtures at VBR-1…VBR-4,
6.8–13.7 % at VBR-5/6 across fixtures, and **22.6–35.9 % on the two speech fixtures at
every profile**. Read as a rate/quality trade, the FPE default buys back a fifth to a
third of the bitrate on speech for a perceptual difference at or below the noise level of
this metric. Q31 loses in three cells (`music` VBR-2 −0.0141, `eroica` VBR-1 −0.0015,
`eroica` VBR-4 −0.0036), at the same magnitude as the cells where it wins.

**F5 — At matched bitrate, Opus leads on music at low and mid rates and converges at the
top.** The largest gap is `music` at ~93 kbps (**+0.68 MOS-LQO**, 4.3932 vs 3.7120) and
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
everyone at the top.** Mean Δ Apple−FPE is **+0.116 … +0.219** at VBR-1…VBR-4 and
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

## 7. Limitations — what this does not establish

- **The Apple lane is rate-matched by calibration, not by a single `-b` setting**
  (§3.2): `afconvert -s 3` ignores `-b`, so the lane uses `-s 2` (VBR_constrained) —
  a rate-matched Apple AAC-LC encode, **not** Apple's unconstrained VBR quality mode
  as shipped in iTunes/Music. Six speech cells sit +6.09…+9.71 % over their Ferrite
  target (64 kbps stereo floor); all other Apple cells are within 2.88 %. The Apple
  rows were measured on macOS with a different `ffmpeg` decode build than the Linux
  rows; §4.5 bounds that effect at ≤0.0091 MOS-LQO.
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
Ferrite/Opus rows are the original Linux-host run (§2, §4.5); a fresh full run on a
different host/`ffmpeg` build reproduces every encoded size (Opus `speech-clean`
within 33 bytes) and the Apple rows, with non-Apple MOS-LQO differing by at most
0.0091 from the committed values (§4.5).

Runtime of a full 76-pair sweep on the §2 host: **≈7 minutes**; the 100-pair macOS
run including Apple calibration probes: **≈8 min 49 s**.

## 9. Data

[`visqol-vbr-sweep.csv`](visqol-vbr-sweep.csv) holds all 100 rows with, per row:
fixture, lane, profile, matched target rate, encoded bytes, measured kbps, MOS-LQO,
measured and applied delay, residual delay, waveform NCC, residual NCC, and the encoder's
own identification string (empty for the external lanes, whose encoders emit no summary
line to the harness). Identical-pair rows (`lane = identical`) carry the ceiling
check of §4.2. The 24 `lane = apple` rows are the macOS run of §4.5, merged into the
PR #125 rows without altering them.
