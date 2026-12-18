# Evidence: FPE CBR rate-control prototype evaluation (2026-12-18)

Archived measurement bundle for the owner-authorized FPE CBR rate-control
policy change. This directory promotes the working evaluation report and
results to the public repository. The measurements are **evidence only** —
they are not owner acceptance, not a listening result, and not an
authorization for any further change.

## Provenance

- **Run date:** 2026-12-18.
- **Baseline:** `main @ 8abdcd5c01c996e5747ddf76906773eb4d148c15` (the FPE
  CBR profile-mapping fix), clean tree during the whole evaluation.
- **Scope:** scratch-only prototype evaluation of 27 rate-control candidates
  (2,592 candidate streams plus natural VBR-6/VBR-7 references) on three
  sets — 16 SQAM excerpts, the four repository fixtures, and 12 local-only
  Personal Test FLACs anonymized as `L01`–`L12`. No personal source audio or
  filename is included; derived personal audio was deleted after scoring.
- **Metrics:** pinned ViSQOL v3 (`jonashaag/visqol:v3` image ID
  `sha256:693652aa4c919538ecfdd2759a813493e34f01216d20c4b6dcae2104f40658d1`,
  conformance version 300) and pinned Zimtohrli (`pyohrli 0.2.1`, `mos_from_zimtohrli`).
- **Status:** evaluation supporting the in-tree FPE CBR rate-control policy
  implementation; the scratch prototype's env-gated knobs and trace code are
  not part of the production change.
- **Archive note:** [`REPORT.md`](REPORT.md), [`results-summary.csv`](results-summary.csv)
  and [`results.csv`](results.csv) are byte-identical copies of the working
  bundle. The raw report is preserved verbatim and therefore still contains
  the original scratch working path, scratch artifact names, and prototype
  `FERRITE_RC_*` candidate configuration strings. Audio and private
  workbench-only material are not included.

## Headline results

Recommended candidate `r6144_spend16` (conservative alternative `spend8`):
FPE-CBR-only filler-to-quantization spend loop, bounded no-crash-drop gain
bumps (48 iterations / 100 outer passes, 16 spend steps), reservoir
6,144 bits per effective channel with the per-frame raw envelope capped at
`MIN_BUFSIZE_PER_EFF_CHAN * channels`. Q31 CBR and every VBR path stay
byte-identical to the baseline in the gated checks.

- **CBR-192 ViSQOL mean:** baseline 4.6638 → 4.6911 (SQAM16), 4.7163 →
  4.7204 (fixtures), 4.5398 → 4.6715 (Personal Test).
- **CBR-256 ViSQOL mean:** 4.6949 → 4.6968 (SQAM16; beats natural VBR-6
  4.6958), 4.7191 → 4.7232 (fixtures), 4.6752 → 4.6859 (Personal Test).
- **CBR-320 ViSQOL mean:** 4.7003 → 4.7006 (SQAM16; natural VBR-7 4.7007),
  4.7200 → 4.7236 (fixtures), 4.6868 → 4.6918 (Personal Test).
- **Crash-recovery band drops:** 0% in all finalist streams (baseline up to
  20.31% on Personal CBR-192 and 7.39% on SQAM16 CBR-192).
- **Delivered rate:** within 0.83% of target across tested finalist cells.
- **Filler:** sharply reduced (e.g. SQAM16 CBR-256 raw fill 32.58% → 11.56%).
- **Costs:** peak ADTS frame 1,185 → 1,526 bytes on the evaluated corpus
  (still within the 6,144-bit/channel element-buffer cap); encode CPU sum
  +22% on the 96-stream matrix; short clips can show a larger reservoir
  residue than the 1,024-bit/effective-channel baseline.

See [`REPORT.md`](REPORT.md) for the full method, candidate matrix, lever
analysis and risks, and [`results-summary.csv`](results-summary.csv) /
[`results.csv`](results.csv) for the aggregate and per-stream data.
