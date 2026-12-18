# Evidence: SQAM validation matrix — Ferrite VBR ladder + tonality/ATH at VBR-5 (2026-12-18)

Archived evidence for the owner direction of 2026-12-18 removing the
Phase 3 perceptual models (ATH and tonality). This directory promotes the
working measurement bundle to the public repository; the measurements are
**evidence only** — they are not owner acceptance and not a listening
result. No default-change recommendation is made by the measurement beyond
the paired deltas in [`SUMMARY.md`](SUMMARY.md).

## Provenance

- **Run date:** 2026-12-18.
- **Baseline:** `main @ d1c99c3` (`d1c99c3f4d2c4cf0138274b2fea343a31fcc287f`),
  `aac-convert` 1.3.0 (`cargo build --locked -p aac-convert --release`).
- **Status:** measurement only, report-only. Evidence is not owner
  acceptance, not a listening result, and not an implementation
  authorization. OD-11 listening phase remains open.
- **Source audio:** EBU SQAM Tech 3253 (44.1 kHz stereo), held privately and
  not distributed in this repository. Public hash register:
  [`docs/sqam-heldout.md`](../../sqam-heldout.md). Private workbench locator:
  `whepper/ferrite-fpe-workbench`, `artifacts/sqam-tech3253/` at commit
  `aaa26533e50d8a284dc90e1adb53fdf8abab3a82`.
- **Archive note:** files below are byte-identical copies of the working
  bundle (verified by SHA-256 against the originals). Raw logs are
  preserved verbatim and therefore still contain the original scratch
  working paths.

## What was measured

- 16 SQAM excerpts (track numbers 8, 10, 27, 28, 31, 35, 39, 40, 41, 44,
  48, 61, 63, 65, 67, 69; groups vocal, percussion, HF, ensemble; 44.1 kHz
  stereo excerpts; boundaries and method in
  [`excerpt-manifest.csv`](excerpt-manifest.csv) and
  [`SUMMARY.md`](SUMMARY.md)).
- At VBR-5: four perceptual settings — OFF/OFF (defaults), ATH-only,
  tonality-only, both.
- VBR ladder 1–7 at defaults (OFF/OFF) on the same 16 tracks; the VBR-5
  OFF/OFF row is shared with the four-setting group above.
- Total: 176 data rows in [`results.csv`](results.csv) = **160 ok + 16
  failed** (per track: 10 ok rows from the shared VBR-5 group plus the
  other six ladder rungs, and one VBR-0 failure). All 16 failures are the
  VBR-0 probe (`--vbr 0` is CLI-invalid:
  `error: invalid --vbr value: 0 (expected 1..7)`, rc=2, no output); no
  metric failures occurred among the 160 valid encodes.
- Excerpt boundaries for tracks > 60 s use the 30 s highest-RMS window;
  the EBU Tech 3253 handbook index timings were extracted and logged but
  not used to redo the RMS excerpts. See `SUMMARY.md` §Limitations and
  method for boundaries, castanets −2.0 dB pre-encode gain, 48 kHz
  scoring resample, alignment lag, metric details, and the SQAM-only
  overfit caveat. Read that section before citing any number.

## Tools

- **ViSQOL v3** (audio mode, conformance 300), pinned Docker image
  `jonashaag/visqol:v3@sha256:693652aa4c919538ecfdd2759a813493e34f01216d20c4b6dcae2104f40658d1`
  (in-container binary SHA-256 `568b4d8f26a74ad2d971e2d4d83bf752955b3958c6fe3c3e4bbf2537a89b3198`,
  model SHA-256 `1e8246ed33bf36dc5c859351f7110f2cd31f98661989715c0fcf974ec48d3e2e`);
  Docker server 29.8.2. ViSQOL mixes stereo to mono.
- **Zimtohrli** (`google/zimtohrli` commit
  `bca3c9cdaa505b2c1c2c4ef083c514db9f5f1d94`, highway
  `7fff3c667fb62475cdfb2b6c441452c8223c1a67`), scored via pyohrli in a
  scratch venv (numpy 2.5.5); per-channel distance averaged, MOS from
  `mos_from_zimtohrli`.
- **ffmpeg / ffprobe 9.0.2**; `aac-convert` 1.3.0; rustc 1.99.1; Python
  3.15.0 (details in [`logs/tools-versions.txt`](logs/tools-versions.txt)).
- Bitrates are ADTS file bytes × 8 / excerpt duration (headers included,
  per repo convention). The two metrics' absolute scales are not
  comparable; only paired deltas within a metric are interpreted.

## Included files and SHA-256

| File | SHA-256 |
|---|---|
| `SUMMARY.md` | `15da4c0dffe3421801945dd6b9da2f13da1a45c4314298039d4d986257cab8dd` |
| `results.csv` | `b8c0151935470b858a8eb7ce3b579feaa574743fae9f399d31f75c4fd8d95bcd` |
| `excerpt-manifest.csv` | `79509369bcef095834fe192ea7c267eaf05ce76586dc54958fc750db3432db35` |
| `logs/flag-probes.txt` | `b808b82a8c90152656d84716eee721f1779a5ef35920d5743dd7ef0b0d5d98d9` |
| `logs/tools-versions.txt` | `5186ba904eddb3749e19bd935c9bc303817cda158a082b83d192d4f8bf1b4c07` |
| `logs/hash-verify.txt` | `7be48df4cc5b9f871054ca931ad4302feca64e42e17a75584ead923f714a934f` |
| `logs/encode-failures.log` | `38d25021b690dfc123965470b3684af8c67d03d8068141fd51f185512691854f` |
| `logs/vbr0-probe.stderr` | `d9e336ebbf2c4c0b4803b6e5fba77c032928359f1d16ae502ab294125138ff68` |
| `logs/tech3253-index-timings.txt` | `8ecaeae3de9bc56203b77ca301b658d31d9806b8a7bb1fcb7106ad17d29d038b` |
| `logs/tech3253-extracted.txt` | `76a5b300b0c4287e365986996ad5f3af845adf1b1f1ade2f25042e08092b709f` |

`logs/hash-verify.txt` records the 16/16 SQAM source-track SHA-256 checks
against the public register. `logs/encode-failures.log` records the
VBR-0 encode failures; `logs/vbr0-probe.stderr` is the CLI stderr of the
VBR-0 probe; `logs/flag-probes.txt` and `logs/tools-versions.txt` record
the encode flags and tool versions; `logs/tech3253-index-timings.txt` and
`logs/tech3253-extracted.txt` are the EBU Tech 3253 handbook boundary
extraction logs referenced in the limitations.

## Exclusions

Not copied here because they are large and/or regenerable from the
commands and configuration recorded in `SUMMARY.md` and the logs:

- `excerpts/` — extracted audio (EBU SQAM copyrighted source excerpts;
  never committed or redistributed).
- `encodes/` — encoded ADTS outputs for the matrix cells.
- `work/` — scratch working tree (pinned ViSQOL and Zimtohrli checkouts,
  venv, intermediate resampled/scoring files).

Only the seven logs listed above were promoted; the remaining scratch
logs of the working run were not part of this archive.
