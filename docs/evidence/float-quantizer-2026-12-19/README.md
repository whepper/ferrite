# Evidence: exact-float scalefactor/quantizer study and P1 disposition (2026-12-19)

Archived study for the critical review's P1 item **"Float engine keeps
fixed-point limits"** ([critical review](../../ferrite-critical-review-2026-12-17.md),
P1 table row and §P1 paragraph). The owner approved two docs-only actions
in the 2026-12-19 digest decision: (1) archive these float-quantizer
studies and close the P1 item, and (2) adopt this repository's
[evidence-growth policy](../README.md).

**Status: report-only objective evidence — not a listening result, not
owner acceptance, and not an implementation authorization.** No encoder,
converter, test, pin, default, or CI file was changed by the study or by
this archive. All code experiments were scratch-only copies of `rust/`.
The reports are preserved verbatim; qualifications of the independent
review are recorded in this README and the historical review text is
unchanged.

## Provenance

- **Dates:** 2026-12-19. Initial study started 12:01:13 UTC
  (`logs/env.log`); follow-up started 12:49:54 UTC, env recorded 13:08:02
  UTC, final logs 14:15 UTC (`logs/fu-env.log`, `logs/fu-cleanup.log`).
- **Baseline:** `main @ d307e71e5beb4c0c06d7d46eaed524b88180e09f`
  (Ferrite 2.0.1), clean working tree; repository untouched before and
  after the study.
- **Scratch origin:** read-only source
  `/private/var/folders/6h/83xm7ljx4sz5njxdhkjsq53h0000gn/T/opencode/float-quant-study/`
  (all retained artifacts remain there; files copied here are byte-identical
  copies with matching SHA-256).
- **Workers / reviewer:** initial study and follow-up were scratch-only
  investigation reports (`REPORT.md`, `REPORT-B-FOLLOWUP.md`; worker
  session/model identifiers are not recorded in the retained reports).
  The independent review (`KIMI-REVIEW.md`) was performed by **Kimi K3.1
  Pro** (`opencode-go/kimi-k3.1-pro`, variant `high`, session
  `ses_d718cc8d8ffetPuO5ATj6FNKVx`), review-only/read-only, no re-run, no
  repository or scratch edits.
- **Host / tools (single host):** macOS arm64, Rust 1.99.1, ffmpeg/ffprobe
  9.0.2, Python 3.15.0, numpy 2.5.5, pyohrli 0.2.1, ViSQOL v3 pinned
  Docker image `jonashaag/visqol@sha256:693652aa4c919538ecfdd2759a813493e34f01216d20c4b6dcae2104f40658d1`
  (audio mode, conformance 300, SVR model; identical-pair ceiling
  4.73210125).

## P1 disposition (owner-approved, 2026-12-19)

The review's P1 item **"Float engine keeps fixed-point limits"**
(`docs/ferrite-critical-review-2026-12-17.md`) is **investigated and
closed as not adopted on current evidence**. The study's variants A, B,
and C and the follow-up optimized B were rejected; the current **OD-40
hybrid SCF and shared Q31 quantizer are retained**. This disposition is a
report-only evidence closeout: it authorizes no implementation, changes no
default or pin, and closes no FPE gate. The historical critical-review
text is not edited; the disposition lives in this archive README and the
[documentation index pointer](../../README.md#encoder-investigations-evidence).

## Outcomes summary

Objective measurements only (`ViSQOL` MOS-LQO, Zimtohrli MOS, delivered
bitrate, process CPU); **no listening test** was performed, and no
cross-platform f64/libm/SIMD determinism was tested. Corpus: 16 held-out
44.1 kHz stereo SQAM excerpts (`sqam16`) plus the four repository 48 kHz
fixtures (`fixtures4`), FPE VBR-2/5/6/7 and (follow-up) CBR
96/128/160/192/256 kbps; Q31 lane untouched.

- **Variant A (exact-float SCF laws) — rejected.** Removing the three
  OD-40 hybrid levers lowered SQAM16 delivered bitrate by medians
  −4.40 / −2.67 / −2.65 / −2.30 % (VBR-2/5/6/7) and the current OD-40
  decision corpus by −2.08 % (31,072 vs 31,733 B; only 2/15 materials
  within ±1 %, 10/15 within ±3 %). It did **not** reproduce the historical
  OD-40 −13.36 % collapse on current `main`. Both objective metrics fell
  (Zimtohrli down on 63/64 SQAM cells; ViSQOL medians negative at all four
  profiles, 11/16 tracks down each; fixtures4 negative at all profiles and
  4/4 down at VBR-6/7).
- **Variant B (naive exact-float quantizer laws on the existing Q31
  spectrum boundary) — rejected.** Raised SQAM16 delivered bitrate by
  medians +17.67 / +8.64 / +8.52 / +7.98 % and encode CPU by +92.6 /
  +136.2 / +140.3 / +157.5 %. Zimtohrli rose on all 64 SQAM cells (medians
  +0.0393 / +0.0050 / +0.0048 / +0.0019), but ViSQOL improved clearly only
  at VBR-2 (+0.00443, 13/16 up; fixtures +0.00795) and was mixed at
  VBR-5/6/7 (medians +0.00027 / +0.00024 / −0.00020, 6–9/16 down). Q31
  lane remained byte-identical (48/48 fixture×profile Q31 comparisons;
  Q31 CBR-192; all OD-40 Q31 control lengths).
- **Variant C (A+B) — rejected.** Bitrate +13.60 / +5.52 / +5.46 / +5.32 %
  and CPU +87.1 / +134.4 / +134.9 / +154.8 %; ViSQOL positive at VBR-2
  (+0.00206) and VBR-5 (+0.00041) but negative/mixed at VBR-6 (−0.00007)
  and VBR-7 (−0.00063), 9/16 down each.
- **Optimized B (follow-up) — rejected at matched bitrate.** Optimization
  (band-hoisted `exp2`, two-sqrt `x^(3/4)` fast path with `powf` fallback
  near integers, 8192-entry inverse table, sign-free distortion/energy,
  zero fast paths) was technically sound: 80/80 VBR streams byte-identical
  to naive B, 100/100 CBR streams byte-identical, 72/72 Q31 comparisons
  byte-identical, 540 encodes × 3 reps deterministic, all 200 CBR streams
  decoded/validated AAC-LC stereo. CPU fell to +19.0 / +31.8 / +32.7 /
  +39.5 % SQAM16 VBR medians (naive B +90.7 / +139.7 / +140.2 / +160.1 %;
  extra CPU cut 37.5–46.8 %; libm `pow` leaf 43 % → 0) but remains above
  baseline. At **matched FPE CBR rates** (delivered SQAM rates matched to
  ≤ 0.363 kbps; fixtures ≤ 1.200 kbps on one track), optimized B was
  slightly worse on both metrics: pooled SQAM16 (80 pairs) ViSQOL Δ median
  **−0.00219** (20 up / 60 down), Zimtohrli **−0.0042** (12/68); all five
  target medians negative on both metrics. Fixtures4 (20 pairs): ViSQOL
  **−0.00115** (3/17), Zimtohrli **−0.0027** (0/18, 2 ties). Secondary VBR
  curve interpolation also gave negative ViSQOL (−0.00296 median) and
  collapsed the Zimtohrli VBR-2 gain: the prior VBR gains were
  bitrate-confounded. **Conclusion: reject optimized B; no NEON/SIMD or
  productionization on quality grounds; keep OD-40 hybrid SCF + Q31.**
- **Q31 parity and baseline checks:** baseline FPE release binary output
  is byte-identical to the repository prebuilt `aac-convert` 2.0.0 on
  4/4 fixtures; all Q31 fixture/profile comparisons stayed byte-identical
  (naive and optimized B); all 320 core encodes and 540 follow-up encodes
  repeated three times with identical bytes.
- **No audio retained.** Cleanup records: initial study 891 audio files →
  0; follow-up 794 → 0. Zero audio files existed under the scratch study
  root at archive time; derived and copied fixture audio is not committed
  here.

## Independent review verdict and disposition of findings

`KIMI-REVIEW.md` verdict: **PASS WITH FINDINGS** — the reject-and-stop
recommendation is unchanged; no decision-changing flaw was found in the
fast path, CPU measurements, or matched-bitrate experiment. The
reviewer's read-only reanalysis of the **43 SQAM pairs with exactly equal
delivered byte rates** gave ViSQOL median **−0.00222** (11/43 up) and
Zimtohrli median **−0.00412** (6/43 up).

| Finding | Severity | Disposition / qualification |
|---|---|---|
| **Q31-boundary probe does not prove the boundary is not the cap.** The 0.291 % / 0.072 % figures come from floor changes on synthetic inputs, not distortion, rate control, or objective-quality sensitivity; comparing that with the 6.666 % table-vs-exact mismatch is not apples-to-apples. | Medium | **Accepted as a qualification.** Read `REPORT-B-FOLLOWUP.md` §5 with this limit: the supported statement is that the boundary introduces a much smaller numerical perturbation and is **not an evidenced explanation for B's loss**, not the categorical "removing it would not rescue the result." Do not use it as a definitive argument against a separately motivated native-f64 experiment. No impact on rejecting B as tested. The historical report is preserved verbatim, not edited. |
| **Extreme-gain `q == 0` NaN edge in optimized inverse prototype.** Optimized code evaluates `table[0] * inverse_scale` instead of returning early on `q == 0`; at approximately `gain >= 3977`, `inverse_scale` overflows to infinity and a nonzero input quantizing to zero yields `0 * inf = NaN`, unlike naive B. | Low | **Accepted prototype caveat.** Outside realistic/tested gain ranges and does not undermine observed stream equality (80/80 VBR, 100/100 CBR byte matches). A production helper should retain the explicit `q == 0` return. No production code was changed or authorized. |
| **Production SIMD effort estimate is optimistic; profiling is coarse.** A 1–2-day NEON prototype and 3–5-day production scalar + NEON/AVX2 estimate is optimistic versus the original study's 5–10 days; 1 s / ~800-leaf profiles are coarse attribution and CPU timing uses three short fixed-order runs on one host. | Low | **Accepted.** The directional CPU evidence stands (optimized B much faster than naive B, still slower than the integer NEON baseline). Productionization is not recommended regardless; any future estimate should be treated as a lower bound. |

Checks confirmed by the reviewer: fast-path reasoning (`sqrt(x*sqrt(x))`
identity and the 1e-8 guard, sign removal, zero handling, table
construction, `MAX_QUANT` early-outs), VBR/CBR byte-equality evidence,
CPU direction, and the matched-CBR conclusion. Cross-platform libm risk
(including `log2` alongside `powf`/`exp2`) remains as stated in the
report.

## Included files and SHA-256

All files below are byte-identical copies of the scratch sources; the
manifest was verified against the originals at archive time. Paths in the
table are relative to this directory.

| File | Scratch source | Bytes | SHA-256 |
|---|---|---:|---|
| [`README.md`](README.md) | (new archive documentation) | — | — |
| [`REPORT.md`](REPORT.md) | `REPORT.md` | 43389 | `f45c76ffa565f8c79dcaba782d8b69bd70cd9b5778c10da813bcec16fbc89c78` |
| [`REPORT-B-FOLLOWUP.md`](REPORT-B-FOLLOWUP.md) | `REPORT-B-FOLLOWUP.md` | 42357 | `72333ea75700743569f18f39b5588a8e66d5eb317d58abbac1856cf20f60a8c2` |
| [`KIMI-REVIEW.md`](KIMI-REVIEW.md) | `KIMI-REVIEW.md` | 5101 | `1193d2c0b9580fe6dae9320245a33ae2803dab1e44d9e0139c6100df1b96a00e` |
| [`patches/variant-a-scf.patch`](patches/variant-a-scf.patch) | `patches/variant-a-scf.patch` | 1358 | `29f8db56bd2169471c312beb6ff9b1df4f8ff463f6b0ecb6875eed9001f24725` |
| [`patches/variant-b-gates.patch`](patches/variant-b-gates.patch) | `patches/variant-b-gates.patch` | 4059 | `20f07c0132276e821a2c0776cb9b9fb47952e4d628816b7abc306cb7f9c56829` |
| [`patches/variant-b-opt-quant-f64.patch`](patches/variant-b-opt-quant-f64.patch) | `patches/variant-b-opt-quant-f64.patch` | 8871 | `15c3d5163aab5614e766351de2720c5f02d475fea674211eff611df67d0a41f6` |
| [`patches/variant-b-quant-f64.patch`](patches/variant-b-quant-f64.patch) | `patches/variant-b-quant-f64.patch` | 4529 | `1b83b46ed19a0e2d16df7c33779a43d187d22f38022a8b7f7b664efea369eef6` |
| [`patches/variant-c-gates.patch`](patches/variant-c-gates.patch) | `patches/variant-c-gates.patch` | 5232 | `3d8fa018e9d668587ad5ee5f5dc038bf37d2026f6fe151d3077dc9d1891e9666` |
| [`results/paired-deltas.csv`](results/paired-deltas.csv) | `logs/paired-deltas.csv` | 80901 | `2e06bdc9d865cd13728603ffa623ac38f99b6a2c3de52c278bb59577fc401b55` |
| [`results/aggregate.json`](results/aggregate.json) | `logs/aggregate.json` | 76491 | `7ca8a7ba620d8a7d509b7287f60a40d01e2f2fe77fad59787657a3363b67295e` |
| [`results/od40-corpus.csv`](results/od40-corpus.csv) | `logs/od40-corpus.csv` | 1169 | `227ef9ce77d7c7055cbbbf50c02e291f261357bed461ab8612dfe05b5541d9a6` |
| [`results/od40-corpus.json`](results/od40-corpus.json) | `logs/od40-corpus.json` | 11440 | `1a638744e0b4a40fe7f11646e24d59092b4682c8a94780940f6b0d0eecbc41de` |
| [`results/visqol-ceiling.json`](results/visqol-ceiling.json) | `logs/visqol-ceiling.json` | 1360 | `944dd530aa14b089a9b246eaf1f84afcc5b2fd118252235474971ce28ca5cd96` |
| [`results/visqol-main-results-combined.csv`](results/visqol-main-results-combined.csv) | `logs/visqol-main-results-combined.csv` | 12285 | `f9e16d3ccc9c204f9b93178a9cd0b3091132f63da57add1f0d01bc58aba247a8` |
| [`results/fu-cbr-paired-deltas.csv`](results/fu-cbr-paired-deltas.csv) | `logs/fu-cbr-paired-deltas.csv` | 24549 | `d1c8a2eae329cb0a5a59c6c8689f4ed44b88cc14ab1b583e4b98853bd29aa137` |
| [`results/fu-summary.json`](results/fu-summary.json) | `logs/fu-summary.json` | 108835 | `356a2c04cb6330305159bad14e8127be7f80c0dcc90c34b1b4df0c94d893fb51` |
| [`results/fu-visqol-ceiling.json`](results/fu-visqol-ceiling.json) | `logs/fu-visqol-ceiling.json` | 1360 | `944dd530aa14b089a9b246eaf1f84afcc5b2fd118252235474971ce28ca5cd96` |
| [`results/fu-visqol-main-results-combined.csv`](results/fu-visqol-main-results-combined.csv) | `logs/fu-visqol-main-results-combined.csv` | 8505 | `dbee3e775e1e6c0ac7dbca6f88d643208419643a42332d0ed835aaef7e349d56` |
| [`results/fu-parity.json`](results/fu-parity.json) | `logs/fu-parity.json` | 227 | `babbfc28212f28a0231d7027bfb9fa89b798f1539346e44993c2e34b9e5d4450` |
| [`results/fu-parity.log`](results/fu-parity.log) | `logs/fu-parity.log` | 6155 | `b57cf3ba317cc1dba3965178c9348ff2f6ca1ce76729b610872bfb1eb0fa1a70` |
| [`results/fu-profile-summary.txt`](results/fu-profile-summary.txt) | `logs/fu-profile-summary.txt` | 1745 | `481a569091d17aecd9d7a2e1b53d861d1772c36a23ed94455da2feb5ad956f42` |
| [`results/fu-boundary-probe.log`](results/fu-boundary-probe.log) | `logs/fu-boundary-probe.log` | 502 | `9906441b7006a067d8372858614b2b37ba12c7ec4aeff892bb4f5a7e12e3440e` |
| [`results/fu-pow-accuracy.log`](results/fu-pow-accuracy.log) | `logs/fu-pow-accuracy.log` | 356 | `aa77bd4c9ec644020f4f90836fc277bb611781234e528a0d1a39926caa264a51` |
| [`results/fu-microbench.log`](results/fu-microbench.log) | `logs/fu-microbench.log` | 270 | `a2185070b91f6dc52e12d4ba86cc2afc363078e77e6e2e8d28745c5d29e628cd` |
| [`results/source-manifest.json`](results/source-manifest.json) | `work/manifest.json` | 10755 | `e810d0981791931b7eb64929742713230c879fab1706fe0826c4cb66acbddea0` |
| [`results/scratch-snapshot-sha256.txt`](results/scratch-snapshot-sha256.txt) | generated manifest of scratch `logs/`, `scripts/`, `patches/`, `work/` and top-level reports | 11655 | `64a4d31b6adccbe74a719aa60e7ed4b89636ea486439e044ff1da9d0f045c1c1` |

## What remains in scratch (not committed)

The full scratch study tree remains external at the path above; it is not
required to read the reports, and `results/scratch-snapshot-sha256.txt`
records SHA-256 and byte size for every retained non-source scratch file
(116 entries: 3 top-level reports, 5 patches, 24 scripts, 82
`logs/` files, and 2 `work/` files). Deliberately omitted as bulky or
raw/derivable:

- **Raw per-run JSON and per-batch logs/results** in `logs/`: the large
  per-encode/alignment/score files (`encodes-core.json` 327,726 B,
  `alignment.json` 350,256 B, `zimtohrli.json` 87,747 B, `visqol.json`
  43,895 B, `fu-encodes.json` 560,256 B, `fu-alignment.json` 223,090 B,
  `fu-zimtohrli.json` 55,569 B, `fu-visqol.json` 28,239 B), all
  `visqol-batch{0..7}-*`/`fu-visqol-batch{0..7}-*` logs and per-batch
  result CSVs, build/encode/analyze/cleanup logs, sample profiles
  (`fu-sample-*.txt`), OD-40 variant logs, and the rendered table file
  `fu-results-tables.md` (9,412 B; its content is in
  `REPORT-B-FOLLOWUP.md`).
- **`scripts/`** (160 KB, 24 scripts, including the follow-up
  `fu_*.py`/`fu_checks.sh`/`fu_microbench.rs`/`probe_*.rs` probes). Their
  SHA-256 values are recorded in the reports' artifact tables and the
  snapshot manifest; the reports' reproduction sketches reference them by
  relative path.
- **`src/`** (55 MB): scratch-only copies of `rust/` for base and
  variants A/B/C/optimized B, derived from `d307e71` plus the archived
  patches (with only the scratch OD-40 test appended to `is_ms.rs`);
  tracked fixture audio copies were removed during cleanup.
- **`work/probe_pow_acc`** (509,536 B, rebuilt from
  `scripts/probe_pow_acc.rs`); its hash and the source manifest are in the
  snapshot manifest.
- **Audio:** none retained anywhere in the scratch tree or repository
  (0 audio files verified at archive time). The 16 held-out SQAM source
  excerpts remain outside the study directory and are not distributed.

Key evidence hashes for the omitted raw JSON/scripts are also recorded
verbatim in `REPORT.md` §9.2–§9.3 and `REPORT-B-FOLLOWUP.md`
§10.2–§10.3.
