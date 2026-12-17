# Evidence manifest — Ferrite critical review (2026-12-17)

Evidence manifest for the merged report
[`docs/ferrite-critical-review-2026-12-17.md`](../../ferrite-critical-review-2026-12-17.md).

- Baseline: `main @ 03988db` · Date: 2026-12-17
- Status: raw independent AI reviews — not owner acceptance. The merged
  report is authoritative; where a raw strand statement was corrected or
  qualified by the lead's re-checks, the merged report already reflects the
  corrected/qualified form.
- Raw material location: private workbench repository
  `whepper/ferrite-fpe-workbench`, folder
  `artifacts/ferrite-critical-review-2026-12-17/`, archive commit
  `46dc96bb3a8e656be2d58a633c30e0bd354b734f`. That folder holds the six
  verbatim strand reports (`<strand>-report.md`, each with a short
  provenance header), `lead-verification-notes.md`, per-strand
  scripts/results subfolders, and hash coverage in the workbench's
  `MANIFEST.md`/`SHA256SUMS`. Session ids below identify the source
  sessions of the archived reports.

## Strands

| Strand | Measured / reviewed | Archived scripts and results |
|---|---|---|
| psy | Psychoacoustic model and perceptual engine: synthetic-signal experiments on transients, quiet-passage/ATH behaviour, stereo handling and VBR/CBR ladders against Apple and ffmpeg references. Session `ses_d7a81a347ffei0Moqo6yC2UFNU`. | `psy-report.md`; `psy/` — 22 files (signal generators, run scripts, analysis scripts, logs). |
| rate | Rate control, quantization, noiseless coding and the ADTS bitstream: code review of the rate loop plus CBR/VBR accuracy, stress and tiny-input encodes. Session `ses_d7a81a345ffeyKBe9f35wHgA0S`. | `rate-report.md`; `rate/` — 331 files (analysis scripts, stress-run and tiny-input result logs). |
| tools | `aac-convert` and the desktop GUI: converter audio path, gapless signalling, loudness/Hi-Res handling, tag preservation, CLI defaults and malformed-input experiments. Session `ses_d7a81a345ffdJPP1iIdYaXFFXt`. | `tools-report.md`; `tools/` — 9 files (experiment scripts, experiment notes and logs). |
| evidence | Quality evidence and process hygiene: published ViSQOL/size tables, test/CI/release setup, repository weight and documentation process. Session `ses_d7a7f8584ffewdCw6dYMGaqV67`. | `evidence-report.md`; no script/results subfolder (report-only strand). |
| arch | Library architecture and Rust engineering hygiene: public API surface, platform-dependent output, the frame-driver monolith, Q31/FPE engine duplication, stack use, and Clippy/fmt drift. Session `ses_d7a72fb87ffeQqFCR71NyEK2Bv`. | `arch-report.md`; `arch/` — 40 files (analysis scripts and their text/JSON outputs). |
| blackbox | Decoded-output measurements of 1.2.0 from synthetic signals: tone level, stereo image, quiet-tone survival, level linearity, delay/alignment, CBR accuracy, masking and pre-echo. Session `ses_d7a71e741ffeMTxhfL71XbxCAv`. | `blackbox-report.md`; `blackbox/` — 38 files (measurement scripts, `results_*.txt`, encode log). |

All report paths and strand subfolders above are under
`artifacts/ferrite-critical-review-2026-12-17/` in
`whepper/ferrite-fpe-workbench` at the commit given above. Lead re-check
scripts are archived separately under `lead/` in the same folder
(6 files: `confirm_psy.py`, `ath_quiet.py`, `tonal_side.py`,
`confirm_rate.py`, `confirm_bb.py`, `bitrate_probe.py`).

## Lead verification notes (summary)

Full text: `lead-verification-notes.md` in the archived folder. In brief:

1. The psy strand's quiet-side-drop observation did not reproduce in lead
   tests (noise side within 1.3 dB, tonal side within 0.3 dB) and was
   excluded from the merged report.
2. The psy F1 pre-echo-cap mechanism and F2 ATH peak-normalisation
   mechanism are inferred from code reading; the measured behaviour behind
   them was confirmed.
3. Evidence strand: post-fix Q31 ViSQOL scores were not measured (ViSQOL
   unavailable); file sizes were verified instead.
4. Arch correction: `FDK-AAC` is a valid SPDX identifier.
5. Rate R-6: the ADTS CRC code/test value `0xAEE7` is correct; the doc
   comment `0xFEE8` is wrong.
6. Tools: crate internals (symphonia/ebur128/rubato sources) were not
   inspected; findings rest on repository code and measured behaviour.
7. Blackbox: audibility of the measured pre-echo was not settled; no
   listening test was run.

## Reproduction and environment

- Host: macOS arm64.
- Encoder under test: `aac-convert` 1.2.0 release binary built from
  `03988db`.
- Reference tools: ffmpeg 9.0.2; Apple `aac_at`/`afconvert` cross-checks.
- Not run / not measured: ViSQOL (unavailable on the review machine);
  AVX2 and Linux output.
- No listening test was run in any strand; quality statements in the raw
  reports are objective measurements on synthetic or fixture signals.

Binary and audio artifacts (WAV/ADTS/PCM/M4A outputs, build trees) were
excluded from the archive as regenerable from the archived scripts and
seeds; three oversized arch-strand dumps (>5 MB) were likewise excluded
and are named in the workbench manifest. Only text artifacts
(scripts and text/JSON/log results) are archived.
