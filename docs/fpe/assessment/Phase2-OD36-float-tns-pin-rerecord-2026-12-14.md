# OD-36 — Phase 2 P2.4 (native float TNS autocorrelation and detection) FPE pin re-record

**Date:** 2026-12-14
**Lifecycle:** **OWNER DECIDED (OD-36) — DISPOSITION EXECUTED (the §9 macOS-aarch64 item was recorded under [OD-37](Phase2-OD37-macos-aarch64-canonical-pin-record-2026-12-15.md), 2026-12-15)**
**Authority:** explicit owner statement in the project conversation —

> "Go — **OD-36 approved.**"
> "Both the `probe_envelope` coverage shift and the `trace` F-20/F-22 retain-book shift (`15 → 0`) are approved as expected consequences of removing the Q31 TNS imaging pass; re-record them with old values retained verbatim in dated `OD-36` comments."
> "Re-record all 19 withheld pins … in one commit, retaining every old value verbatim."

Same authority mechanism as OD-4 … OD-35 (recorded per the OD-4 precedent).
**Baseline:** `main @ 50cf462` (PR #100 merge); branch `vibe/p2-4-float-tns-452d10`, PR
[#101](https://github.com/whepper/ferrite/pull/101).
**Scope:** test-only pin re-records in `rust/src/aac_enc/fpe/tests/{is_ms,differential,probe_envelope,trace,mod}.rs`
and `rust/convert/tests/batch.rs`; plus this record and the index/status registration. **No production arithmetic
changes in this commit. No Q31 pin, no tolerance, no threshold, and no `production_baseline` pin is changed.**

---

## 1. Scope of what is being re-recorded

One increment moves the FPE arm; the Q31 arm is untouched.

**P2.4 — the FPE lane's fixed-point TNS estimation chain becomes native `f64`.** Per the ratified
[P2.0 record](Phase2-float-boundary-decision-2026-12-08.md) §9, P2.4 is the row *"Optional: float TNS
autocorrelation (highest risk, separate decision)"* with output effect *"TNS decisions may flip"*. §6 of the same
record states why it was sequenced last:

> `merged_autocorr_fixed` is magnitude-dependent fixed-point arithmetic (per-quarter peak scaling, inverse-sqrt
> normalization, `−2` merge weights). A float autocorrelation changes filter *decisions*, not just rounding, so it
> needs its own validation and its own sub-decision.

The implementation (`tns::merged_autocorr_f64` + `quarter_normalized`) keeps the `FDKaacEnc_MergedAutoCorrelation`
quarter/window structure and the exact `1/E_q` normalization, but drops the Q31 **representability** guards — peak
scaling (`ScaleUpSpectrum`), summation headroom, and the `HLM_MIN_NRG` floor — because they exist only to keep an
`i32` image in range. The estimator is therefore scale-free, and `tns::detect_f64` loses its imaging pass, its
`mdct_scale` operand and its scratch buffer (`FpeScratch::tns_q` is deleted). The reset and the activation/merge law
are factored into `begin_detect`/`detect_decisions` and shared by both lanes, so `tns::detect` (Q31) is numerically
unchanged.

**Measured movement vs `main`, restated from the [P2.4 report](../evidence/p2.4/P2.4-implementation-report-2026-12-14.md):**

| Dimension | Measurement |
|---|---|
| TNS window-cell decision flips | **168 of 930 (18.06 %)** |
| TNS frame/channel-cell flips | **152 of 762 (19.95 %)** |
| Activation flips | **3 windows, all `on → off`** |
| Order flips | 135 |
| Quantized-reflection/coefficient flips | 168 |
| `merged` (quarter-merge) flips | 0 |
| FPE bitrate, corpus aggregate | **+0.1317 %** (31 900 → 31 942 bytes) |
| FPE bitrate, per material | **−1.918 % … +3.063 %** |
| Allocations (`aac_bench_wav`, FPE) | **591 263 → 591 266** (+3 calls, +0.0005 %, 3 761 frames) |
| Q31 non-regression | **15/15 `q_len`/`q_hash` identical**, streams byte-identical, `production_baseline` 2/2 |

Every moved value is a genuine numeric consequence of that change, not a rebaseline for convenience. Following the
OD-31/OD-33/OD-34/OD-35 precedent, **every old value is retained verbatim in a dated `OD-36` comment next to its new
value**, so the movement stays visible and greppable rather than erased. **This record is not an acceptance of the
R2.2 divergence population.**

## 2. The two owner rulings

The P2.4 report §6 put two items to OD-36 that a straight re-record could not absorb on its own. Both are decided:

### 2.1 Probe-envelope coverage shift — **APPROVED as an expected consequence**

Removing the Q31 imaging pass makes the two arms apply different TNS filters on the steady-state probe frames, so
`DiffStream::step_inputs` gates those frames' *value* rows structurally (`tns_diverged`) exactly as it already gates
`floor_straddle` frames. Eight `probe_envelope` assertions therefore lose their subject rather than move to a new
value.

**Ruling:** accepted, **because the alternative is not a pin question.** Re-deriving the envelope on the FPE arm's own
filtered spectrum is new Tier-B style work, and the envelope (`docs/fpe/05` §9.2, `docs/fpe/07` §5) is
**unchanged and still applied** wherever rows exist. The tests are re-expressed as **the rows are absent *because the
frame is value-gated***, never as "a row may be absent":

* the per-cell helper `assert_frame_displaced_by_tns` asserts the specific frame is TNS-divergent, so a cell that
  loses coverage for any other reason still fails;
* the whole-run helper `assert_envelope_displaced_by_tns` derives the frame set from `finding_bands()`, so a probe
  that gains or loses a finding cannot quietly escape attribution;
* `g1_finding_band_table` pins **`displaced == 56` and `audited == 0`** (was `audited == 56`), and the aggregate
  additionally machine-checks the claim that *every SHORT window in the corpus is gated* rather than stating it in
  prose.

**Residual coverage is not lost, and is pinned rather than described:** `probe-quiet-48k` is gated on only f4/f13, so
its rows survive in full and the aggregate now pins **720 long-rescale / 720 long-spread / 720 window-Ld / 2 990
threshold-Ld rows and 1 260 `sum_abs_x` evidence rows** — exact counts, so the shift is a loud number instead of a
silent subtraction. The `sum_abs_x` pin also keeps the Class B mechanism's raw input exercised (it would otherwise
become dead code).

### 2.2 `trace` F-20/F-22 retain-book shift (`15 → 0`) — **APPROVED as an expected consequence**

Under the imaging pass, F-20/F-22 carried enough sub-grid energy for the FPE arm to retain direction (`book =
IS_IN_PHASE_NO = 15`) while Q31 dropped it (`book = 0`). Without the imaging pass those two bands drop direction on
both arms.

**Ruling:** accepted. The assertion becomes **per-finding** rather than global: F-20/F-22 pin `book = 0` (and
therefore `is_scale = 0`, "dropped band carries no scale"), and **F-26 keeps `15`** with its scale. The documented
mechanism is restated honestly — *"Q31 stores `eR = 0` and drops direction; FPE stores a positive energy; whether it
retains is per-band"* — instead of being asserted for all three findings. This is a report-only test with no
production effect.

## 3. Declared quality envelope (stated before measurement, per P2.0 criterion 3)

| Dimension | Declared limit | Status |
|---|---|---|
| FPE bitrate, per material vs the OD-35 pins | **\|Δ\| ≤ 3.0 %** | **measured — exceeded by one material** (`probe-narrow-48k`, **+3.063 %**, by 0.063 points); no acceptance claim is made (§5) |
| FPE bitrate, 15-material corpus aggregate | **≤ +0.5 %** | **measured, PASS — +0.1317 %** (§5) |
| Allocations vs `main` | no regression | **measured, PASS — +3 calls, +0.0005 %** over 3 761 frames (§7) |
| Decode cleanliness / ADTS validity | zero new failures, no sync or length regressions | **measured, PASS** — 15/15 `r21b_p0b` FPE streams and 26/26 convertible `aac-convert` fixtures decode in the independent FDK reference (§6) |
| ViSQOL MOS-LQO vs `main` | report if `visqol` is available | **MEASURED, PASS — worst ΔMOS-LQO = 0.00164** on a 0–4.7321 scale, no fixture regresses beyond −0.00045, and three of four also use fewer bits (§8). Same metric (identical-pair ceiling **4.73210** vs the protocol's 4.7321), but the binary is a third-party prebuilt rather than a Bazel build, so §8.1 discloses the provenance and upstream's conformance suite could **not** be run |

## 4. Re-recorded values — governed `r21b_p0b` gates (`is_ms.rs`)

### 4.1 `r21b_p0b_aggregates_are_pinned`

| Assert | Old (OD-35) | New (OD-36) |
|---|---|---|
| findings | 4 439 | **4 449** |
| agreeing frames | 99 | 99 (unchanged) |
| digest-difference frames | 154 | 154 (unchanged) |
| coding-difference frames | 278 | 278 (unchanged) |
| review-gated (P/G/F) | 2 798 | 2 798 (unchanged) |
| unsupported-domain frames (sentinel domain, never a pass) | 257 | 257 (unchanged) |

The ten new findings are all **below `Consequence::P`**, so `review_gated` does not move; the digest and coding
frames are unchanged because no frame's digest or coding decision moved. The evidence-parity assert
(`evidences.len() == findings.len()`) still holds at 4 449.

### 4.2 Evidence population, identifiers and classes

| Assert (test) | Old (OD-35) | New (OD-36) |
|---|---|---|
| evidence population (`per_finding`, `canonical`, `stable_identifiers`) | 4 439 | **4 449** |
| canonical rows (`byte_baseline`, `canonical`) | 4 439 | **4 449** |
| unique ids / distinct set (`stable_identifiers`) | 4 439 / 4 439 | **4 449 / 4 449** |
| colliding stable labels (`stable_identifiers`) | 1 996 | **1 999** |
| unsupported findings (`unsupported_frame`) | 1 892 | **1 893** |
| quiet `quiet-sine-stereo` f16 evidence rows | 28 | 28 (unchanged) |
| unsupported rows without trace chains | 11 | 11 (unchanged) |
| digest-level `band = −1` findings | 154 | 154 (unchanged) |

The F-01 identity assertions, the F-01/F-02 collision identity, and every completeness/traceability predicate are
**unchanged and still asserted**; only the population counts move.

**The 15 Q31 `q_len`/`q_hash` pairs are unchanged** — verified, not assumed: the diff of `is_ms.rs` contains no
change to any `q_len`/`q_hash` literal (only prose mentions them), and the gate's own assertions re-verify all 15.

### 4.3 `r21b_p0b_byte_baseline_is_pinned` — FPE half only

| Material | `f_len` old → new | `f_hash` old → new |
|---|---|---|
| sine-stereo | 3 208 → **3 209** | `6213_4709_3ba5_e7a4` → *pending (macOS, §9)* |
| onset-stereo | 2 474 → **2 471** | `1632_ff42_feab_f1d7` → *pending* |
| stepdown-stereo | 2 322 → **2 323** | `8880_54c9_9cab_b471` → *pending* |
| multitone-stereo | 2 471 → **2 475** | `46bb_8968_8eec_c77b` → *pending* |
| tonal-noise-stereo | 10 750 → 10 750 (unchanged) | `357d_7b36_dbaf_d5ca` (unchanged) |
| quiet-sine-stereo | 2 543 → 2 543 (unchanged) | `e9d6_a158_f3a5_1c8d` (unchanged) |
| sine-stereo-44100 | 1 687 → **1 698** | `571f_961d_e5a2_af43` → *pending* |
| onset-stereo-44100 | 1 118 → **1 116** | `7125_aae4_60fa_74ab` → *pending* |
| silence-stereo | 120 → 120 (unchanged) | `9602_83cc_693d_c38d` (unchanged) |
| probe-panned-48k | 727 → **730** | `9d50_76d1_6f5b_b296` → *pending* |
| probe-outphase-48k | 719 → 719 (unchanged) | `8566_d213_4132_d92a` (unchanged) |
| probe-centred-48k | 677 → **678** | `9705_b2b2_906a_e09f` → *pending* |
| probe-narrow-48k | 1 306 → **1 346** | `dc8b_e7c7_b088_574b` → *pending* |
| probe-quiet-48k | 1 048 → 1 048 (unchanged) | `9c48_f3f2_62aa_fa47` (unchanged) |
| probe-panned-44100 | 730 → **716** | `414a_3c15_4445_cc7b` → *pending* |

Ten `f_len` literals move; twelve `f_hash` literals move and are **pending on macOS-aarch64** (§9) because the FPE
ADTS content is architecture-sensitive. `silence-stereo` is the all-zero shortcut and is untouched. The Q31 half of
the same table is unchanged on all 15 rows.

**OD-37 (2026-12-15) correction — count.** The macOS-aarch64 baseline measurement identifies **eleven** moved
`f_hash` values, not twelve; the sentence above is retained verbatim as the original OD-36 wording. Four materials
already matched the macOS-aarch64 baseline and were not re-recorded: `tonal-noise-stereo`, `quiet-sine-stereo`,
`silence-stereo`, `probe-quiet-48k`. No twelfth hash was manufactured and no matching pin was altered to agree with
the earlier count. See [OD-37](Phase2-OD37-macos-aarch64-canonical-pin-record-2026-12-15.md) §4.

## 5. Measured bitrate movement (FPE arm; the `r21b_p0b` corpus, 381 frames)

Bitrate is `bytes·8·sr/(frames·1024)`, so for a fixed material the percentage delta equals the byte delta.
`main` values are the OD-35 pins.

| Material | Frames | Bytes `main` → branch | Bitrate `main` → branch (bps) | Δ % |
|---|---|---|---|---|
| sine-stereo | 49 | 3 208 → 3 209 | 24 551.0 → 24 558.7 | **+0.031** |
| onset-stereo | 49 | 2 474 → 2 471 | 18 933.7 → 18 910.7 | **−0.121** |
| stepdown-stereo | 49 | 2 322 → 2 323 | 17 770.4 → 17 778.1 | **+0.043** |
| multitone-stereo | 32 | 2 471 → 2 475 | 28 957.0 → 29 003.9 | **+0.162** |
| tonal-noise-stereo | 26 | 10 750 → 10 750 | 155 048.1 → 155 048.1 | 0.000 |
| quiet-sine-stereo | 32 | 2 543 → 2 543 | 29 800.8 → 29 800.8 | 0.000 |
| sine-stereo-44100 | 32 | 1 687 → 1 698 | 18 163.3 → 18 281.7 | **+0.652** |
| onset-stereo-44100 | 32 | 1 118 → 1 116 | 12 037.1 → 12 015.5 | **−0.179** |
| silence-stereo | 8 | 120 → 120 | 5 625.0 → 5 625.0 | 0.000 |
| probe-panned-48k | 12 | 727 → 730 | 22 718.8 → 22 812.5 | **+0.413** |
| probe-outphase-48k | 12 | 719 → 719 | 22 468.8 → 22 468.8 | 0.000 |
| probe-centred-48k | 12 | 677 → 678 | 21 156.2 → 21 187.5 | **+0.148** |
| probe-narrow-48k | 12 | 1 306 → 1 346 | 40 812.5 → 42 062.5 | **+3.063** |
| probe-quiet-48k | 12 | 1 048 → 1 048 | 32 750.0 → 32 750.0 | 0.000 |
| probe-panned-44100 | 12 | 730 → 716 | 20 959.0 → 20 557.0 | **−1.918** |
| **Corpus aggregate** | 381 | **31 900 → 31 942** | — | **+0.1317** |

The aggregate is inside the declared `≤ +0.5 %` and the spread is far tighter than OD-35's (−18.5 … +5.1 %):
ten materials move by less than 1 %, four are unchanged, and **one exceeds the declared ±3.0 % per-material band —
`probe-narrow-48k` at +3.063 %, by 0.063 points — so this record does not claim the per-material envelope was met.**
The mechanism is the decision flip itself: `probe-narrow-48k` is the material whose SHORT frame (f1) is TNS-divergent,
so a different filter is applied over the shortest material class where one changed decision is amortized over the
fewest frames. The decision movement is net **toward less TNS activation** (all 3 activation flips are `on → off`),
which is the conservative direction, but **that is not a quality claim** (§8).

## 6. Differential census and pin tests

### 6.1 OD-8 divergence census (`differential.rs`)

| Assert | Old (OD-8 / P2.2 / P2.3) | New (OD-36) |
|---|---|---|
| `onset-stereo` known divergences | 4 / 4 | **0 / 0** |
| `fpe-mixed-pair-stereo` known divergences | 2 / 2 | **0 / 0** |
| `speech-clean-stereo` known divergences | 74 / 78 | **8 / 12** |
| `speech-pauses-stereo` known divergences | 24 / 24 | **20 / 20** |
| full-corpus audit M6 | 110 | **34** |
| full-corpus audit total | 114 | **38** |
| `identity.q31.checked` | 280 968 | **225 068** |
| `identity.fpe.checked` | 140 484 | **112 534** |
| M5 known divergences | 4 | 4 (unchanged) |

Every fall is the *value* rows of a frame whose two arms now apply different TNS filters: those frames are gated
structurally by `KNOWN_P22_TNS_DIVERGENCE_MATERIALS` instead of being audited. The identity checks that survive are
unchanged and still pass.

### 6.2 `probe_envelope` ×8 (ruling §2.1)

| Test | Assert | Old | New (OD-36) |
|---|---|---|---|
| `g1_narrow_48k_envelope` | grouped coverage | > 0 | **0** (+ displacement identity) |
| `g1_finding_band_table` | audited cells / displaced cells | 56 / — | **0 / 56** |
| `g1_f24_priority_adjudication` | `F-24` ch* grouped row / window rows / sentinel hits | 1 / > 0 / — | **0 / 0 / 0** |
| `g1_class_b_zero_one_transitions` | window rows / grouped row per finding | > 0 / 1 | **0 / 0** |
| `g1_scale_edge_identity` | `(r19, r21)` and `(r20, r22)` row counts | (1, 1) / (1, 1) | **(0, 0) / (0, 0)** |
| `g1_finding_window_rows` | band 1/9 rows per window per channel | 1 each | **0 each** |
| `g1_maximum_rows` | finding-band maximum | `probe-narrow-48k` f1 Grouped ch1 w3 b10, util 0.031250 (F-26) | **no finding row (0)** |
| `g1_maximum_rows` | overall / prescribed maxima | `probe-quiet-48k` f5 Spread ch1 w0 b39, util 0.140845 | **unchanged** |
| `g1_probe_corpus_aggregate` | long rescale / short rescale / long spread / short spread | > 0 each | **720 / 0 / 720 / 0** |
| `g1_probe_corpus_aggregate` | grouped / window Ld / grouped Ld / threshold Ld | > 0 each | **0 / 720 / 0 / 2 990** |
| `g1_probe_corpus_aggregate` | `sum_abs_x` evidence rows | not pinned | **1 260** |
| `g1_probe_corpus_aggregate` | Class A long / short | 74 / 0 | 74 / 0 (unchanged) |
| `g1_probe_corpus_aggregate` | Class B long / short / grouped | 176 / 3 / 60 | **4 / 0 / 0** |
| `g1_probe_corpus_aggregate` | spread Class B long / short | 54 / 3 | **0 / 0** |
| `g1_probe_corpus_aggregate` | spread Class A long / short, grouped-A | 0 / 0 / 0 | unchanged |

Every per-class comparison that survives still reports `fail=0` within tolerance; only the Class B **population**
moved, and it moved because gating removes comparisons rather than because any comparison changed verdict. The
overall and prescribed maxima are unchanged (they live on `probe-quiet-48k` f5, which is not gated), so the
envelope's worst measured utilisation is **still adjudicated**.

### 6.3 `trace::r22_f20_f22_f26_stored_input_replay` (ruling §2.2)

| Finding | FPE stored `eR` old → new | IS book old → new | `is_scale` |
|---|---|---|---|
| `F-20` | 4 → **10** | 15 → **0** (retain lost) | non-zero → **0** |
| `F-22` | 4 → **10** | 15 → **0** (retain lost) | non-zero → **0** |
| `F-26` | 3 → 3 | 15 → 15 | non-zero (unchanged) |

Both pin sites move together (the replay body and the downstream consumer). The Q31 side of both is unchanged
(`eR = 0`, Ld `MIN`, `real_scale` at the MAX clamp, `book = 0`), and the `R22-PE-REPLAY` evidence rows are printed
unchanged.

### 6.4 `aac-convert` pins (`convert/tests/batch.rs`)

| Test | Old (OD-35) | New (OD-36) |
|---|---|---|
| `cli_batch_reports_ok_lines_and_summary_with_exit_zero` | `(14 frames, 1830 bytes)` | **`(14 frames, 1829 bytes)`** |
| `cli_batch_verbose_reports_ignores_and_details` | 1 830 | **1 829** |
| `cli_batch_no_perceptual_reproduces_the_baseline` | 1 887 | **1 886** |

The third is the documented historical `--no-perceptual` baseline; it moves by one byte and still differs from the
perceptual-default lane (1 829), which is what that assertion exists to prove.

## 7. Allocation discipline (PR #93 `FpeScratch` / `ms_out_pool` / `recycle_ms()`)

Measured with the repository's own allocation counter — the `#[global_allocator]` in
[`rust/examples/aac_bench_wav.rs`](../../../rust/examples/aac_bench_wav.rs) — in the same environment, same `--release`
profile, `AAC_WAV_ENGINE=fpe`, `AAC_WAV_REPS=1`, `AAC_WAV_WARMUP=1`, `AAC_WAV_VBR=6`, over the five committed
stereo fixtures.

| Fixture | `main` calls | branch calls | Δ |
|---|---|---|---|
| `m7-music-stereo-48k` | 75 700 | 75 698 | −2 |
| `m7-speech-clean-stereo-48k` | 72 900 | 72 898 | −2 |
| `m7-speech-pauses-stereo-48k` | 72 392 | 72 398 | +6 |
| `m8-music-eroica-stereo-48k` | 70 046 | 70 045 | −1 |
| `m7-music-stereo-48k-x4` | 300 225 | 300 227 | +2 |
| **total (3 761 frames)** | **591 263** | **591 266** | **+3 (+0.0005 %)** |

**No fixture regresses by more than 6 calls over up to 1 877 frames.** The deleted `tns_q` buffer shows as a
per-fixture saving; the small positive cells are secondary code-path effects (a moved TNS decision changes the
spectrum later stages see, and with it the `Vec` growth pattern of already-existing lanes). Nothing in this
increment allocates per window or per band, so the PR #93 discipline — `FpeScratch`, `ms_out_pool`, `recycle_ms()`
— is intact.

## 8. Perceptual measurement (ViSQOL MOS-LQO)

**History:** this section originally read *"ViSQOL MOS-LQO is not measured: `visqol` is not available in this
environment"*, and per the owner's instruction *"ViSQOL MOS-LQO if `visqol` is available (do not substitute SNR if
ViSQOL is absent)"* no SNR, segmental-SNR, or LSD surrogate was reported in its place. **ViSQOL has since been made
available in this environment and the measurement has now been taken**, so the substitution rule is satisfied rather
than bypassed. The prior statement is retained here because the numbers below are the first perceptual measurement of
this increment and the reader should know what changed.

### 8.1 Toolchain and binary provenance — stated up front

The metric is Google's ViSQOL C++ core, but **not** a build made in this environment. That difference is a
*provenance* difference, and it is disclosed rather than glossed:

| Component | Provenance |
|---|---|
| ViSQOL C++ core | prebuilt `visqol_lib_py_linux_py312.so`, 10 260 304 B, SHA-256 `40cbfb17…a0944fee`, shipped by the `pyvisqol` 0.0.2 wheel as a pybind11 binding and downloaded at first import from the **ModelScope hub** (`pengzhendong/visqol`), a third-party upload — **not** a Bazel build of `google/visqol` |
| SVR quality model | `model/libsvm_nu_svr_model.txt`, 138 117 B, SHA-256 `1e8246ed33bf36dc5c859351f7110f2cd31f98661989715c0fcf974ec48d3e2e`, fetched from **`google/visqol` at the protocol's pinned commit `aeb3559fa982b9c40f4d6251c1086ba7ad34cd11`** |
| Sample-rate / mode | audio mode, 48 kHz, `use_speech_scoring = false` — the same configuration as the Phase-3 matrix |

**What validates it, and what does not.** Upstream's own conformance suite (`bazel test -c opt //:conformance_test`,
the check behind the Phase-3 record's "conformance 333") **could not be run** — there is no Bazel or JDK in this
environment. What *was* verified:

1. **The protocol's ceiling, exactly.** An identical reference/degraded pair scores **4.73210**, against the
   Phase-3 record's stated audio-mode SVR ceiling of **4.7321**. A different build or a wrong model would not
   reproduce that number.
2. **Determinism across processes**: the same pair scored in two separate processes returns bit-identical values.
3. **The mono rule, against upstream source** (§8.2).
4. **The priming-delay figure, against the protocol** (§8.2).

So the *metric* is the same metric. The residual risk is that a third-party build could in principle differ from the
OSS build in ways the ceiling check would not expose; that risk cannot be retired inside this sandbox, and the
Phase-3 record's binary (SHA-256 `f778e9e0…0809cd`) remains the authoritative build. **If a perceptual acceptance
decision is to rest on these numbers, re-score with the Phase-3 binary.** That is *not* an env-var swap: the
committed harness talks to the C++ core through the pybind module, so a CLI build needs `measure()` re-pointed at
`visqol --batch_input_csv`. Only the model (`P24_VISQOL_MODEL`), encoder/decoder binaries and every scratch path are
env-overridable.

### 8.2 Method parity with the Phase-3 matrix

| Aspect | Phase-3 matrix | This measurement |
|---|---|---|
| Mode / rate | audio, 48 kHz | same |
| SVR model | `libsvm_nu_svr_model.txt` from the same tree | same file, pinned commit |
| Stereo → mono | ViSQOL CLI → `MiscAudio::LoadAsMono` → `MiscAudio::ToMono` | librosa `mono=True` |
| Mono rule | **mean of all channels** (`ToMono` sums channels then divides by `NumCols`) | **verified bit-identical** to the same mean (`max abs diff = 0.0`) |
| Priming delay | trimmed explicitly; `471×1024−1744 = 480 560` vs 480 000 frames → **560** | **560 frames on all 8 streams**, same figure |
| Alignment | harness trim, then ViSQOL `GloballyAlign` | same (trim, then `GloballyAlign` inside `Measure`) |
| Corpus | 6 items × 4 lanes × VBR 2/4/6 | **4 in-repo fixtures × 2 arms, VBR-6** |

The mono question mattered: averaging channels and taking channel 0 differ by up to **0.2503** in amplitude on
`m7-music-stereo-48k`, so an unverified choice would have produced incomparable numbers. `MiscAudio::ToMono` in
`google/visqol` at the pinned commit sums every channel and divides by the channel count; `librosa.load(mono=True)`
was checked to be exactly that operation, so the two harnesses reduce stereo the same way.

**This is not a reproduction of the Phase-3 values, and should not be read as one:** the Phase-3 baseline is
`main @ c39839b` (PR #97) and these arms are `main @ 50cf462` (PR #100, i.e. after P2.2/P2.3) versus the P2.4 branch,
so the FPE lane differs by three increments. For orientation only: Phase-3's `fpe-dflt` VBR-6 MOS-LQO was
4.69117 / 4.72442 / 4.71981 / 4.50939 for music / speech-clean / speech-pauses / eroica at 243 866 / 100 142 /
103 071 / 219 374 bytes, against 4.67225 / 4.71934 / 4.71569 / 4.46932 at 236 971 / 98 283 / 100 419 / 211 920 bytes
here — the same band and ordering, with the bitrate reduction P2.2/P2.3 delivered and a small music MOS give-back.

### 8.3 Results — `main` (#100) vs P2.4, VBR-6, FPE default

Reference is the in-repo 48 kHz stereo fixture; degraded is `aac-dec` output with the priming delay removed.

| Fixture | main MOS-LQO | P2.4 MOS-LQO | Δ | ADTS bytes main → P2.4 | Δ bits |
|---|---|---|---|---|---|
| `m7-music-stereo` | 4.67225 | 4.67180 | **−0.00045** | 236 971 → 236 939 | −0.014 % |
| `m7-speech-clean-stereo` | 4.71934 | 4.71992 | **+0.00058** | 98 283 → 98 072 | −0.215 % |
| `m7-speech-pauses-stereo` | 4.71569 | 4.71733 | **+0.00164** | 100 419 → 100 250 | −0.168 % |
| `m8-music-eroica-stereo` | 4.46932 | 4.46932 | **0.00000** | 211 920 → 211 920 | 0.000 % |

### 8.4 Interpretation, and the limits of it

* **Worst case is ΔMOS-LQO = +0.00164** (`speech-pauses`), i.e. three orders of magnitude below the scale
  (0–4.7321) and far below any difference a listening test would resolve. **No fixture regresses** beyond
  −0.00045.
* **The movement has no systematic direction** — one negative, two positive, one exactly zero — which is what a
  decision-flip change with net `on → off` activation would look like if it were perceptually neutral.
* `m8-music-eroica-stereo` scores **identically with identical byte counts**, consistent with P2.4 leaving that
  stream unchanged (its `aac_bench_wav` hash is unchanged between the arms); this is the expected result, not a
  suspicious rounding.
* **Three of four fixtures also use slightly fewer bits**, so the small positive MOS cells are not bought with
  bitrate.

**What this does not license.** Four fixtures at one VBR is not a quality claim about the encoder. It is evidence that
P2.4's 18.06 % window-level TNS decision flip did **not** produce a measurable perceptual penalty on the music and
speech classes at VBR-6 — which is exactly the question the `±3.0 %` per-material bitrate breach of §5 raised. The
per-material bitrate envelope remains breached and unaccepted; this measurement speaks to quality, not to that band.

Reproduced by [`evidence/p2.4/p24_visqol_ab.py`](../evidence/p2.4/p24_visqol_ab.py) (idempotent; `P24_VISQOL_MODEL`,
`P24_CONV_MAIN`, `P24_CONV_BRANCH`, `P24_DEC`, `P24_REPO`, `P24_WORK` override every path).

### 8.5 Independent decode validity

Neither arm's output is decoded by anything in this repository; both checks use the independently built FDK
reference decoder from `whepper/fdk-aac-reference`, `aac-dec`:

| Set | Streams | Result |
|---|---|---|
| 15 `r21b_p0b` decision-corpus FPE streams (381 frames) | 15 | **15/15 decode cleanly**, exit 0, non-empty WAV, decoded frame counts consistent with the 1 024-sample frame grid |
| `aac-convert` fixtures converted with `--format adts --engine fpe` | 26 of 30 | **26/26 decode cleanly**, exit 0. The other 4 are *rejected by the converter* for documented reasons — 2 corrupt inputs (`md5-mismatch-stereo-48k-16`, `truncated-stereo-48k-16`), 1 unsupported rate (`mono-32k-16`), 1 unsupported channel count (`three-channel-48k-16`) — which is the intended behaviour and is covered by the `aac-convert` suite |

The in-test ADTS walk (`assert_adts_valid`, called per frame on both arms) is green for all 381 frames on both arms.

## 9. OUTSTANDING — canonical evidence digest and FPE hashes (macOS-aarch64 only)

The two digest asserts (in `r21b_p0b_byte_baseline_is_pinned` and `r21b_p0b_canonical_evidence_is_emitted`) and
every `f_hash` assert are gated on `cfg!(all(target_os = "macos", target_arch = "aarch64"))`. The digest hashes
integer-only canonical rows, but the underlying findings are LSB-sensitive and the repository documents the FPE
encoder's least-significant decisions as **not** a portable cross-architecture bit pattern — so neither the 4 449-row
digest nor the twelve moved `f_hash` values can be derived on the Linux sandbox used for this re-record.
*(OD-37 (2026-12-15) correction: **eleven** moved `f_hash` values.)*

- The **OD-31 value `0x0e7f_c9b9_6bae_ff78` is retained unchanged** in both digest asserts, with a dated
  `OD-36 (2026-12-14) PENDING RE-RECORD ON macOS-aarch64` comment naming this record. It describes the 3 137-row
  population and therefore **cannot match on macOS either** until it is re-recorded there — the macOS gate fails
  closed on this one pin, deliberately.
- The twelve moved `f_hash` literals are the **OD-35 values**, likewise with a dated pending note, so a macOS run
  *(OD-37 (2026-12-15) correction: **eleven** moved literals; `tonal-noise-stereo`, `quiet-sine-stereo`,
  `silence-stereo` and `probe-quiet-48k` already matched the macOS-aarch64 baseline.)*
  reproduces the exact paste list rather than a silent mismatch.
- Linux x86-64 observed digest, recorded for cross-check only: **`0x4a75_9b85_b5ff_74a6`** (4 449 rows). The OD-35
  Linux cross-check was `0x2a89_4bfe_d24b_fbd6` (4 439 rows).
- Update procedure on the reference platform (macOS aarch64), exactly as written in the source comments:

  ```bash
  cd rust && cargo test --locked --lib r21b_p0b_canonical_evidence_is_emitted -- --nocapture
  cd rust && cargo test --locked --lib r21b_p0b_byte_baseline_is_pinned -- --nocapture
  ```

  Read `R21B-CANONICAL-DIGEST rows=4449 fnv1a64=0x…` and `R21B-EVIDENCE-DIGEST rows=4449 fnv1a64=0x…` (both must
  agree), paste that value into both digest asserts, paste the twelve (OD-37 (2026-12-15) correction: **eleven**)
  `R21B-BASELINE … f_len=… f_hash=…` values
  into the `f_hash` literals, and update this section.

**OD-37 (2026-12-15) — THIS ITEM IS NOW RECORDED.** The macOS-aarch64 canonical evidence digest and the moved
`f_hash` literals were measured on the reference platform and pinned in `rust/src/aac_enc/fpe/tests/is_ms.rs` under
[OD-37](Phase2-OD37-macos-aarch64-canonical-pin-record-2026-12-15.md):

- Canonical evidence digest: OD-31 `0x0e7f_c9b9_6bae_ff78` (3137 rows) → **`0x4a75_9b85_b5ff_74a6`** (4449 rows).
  `R21B-CANONICAL-DIGEST` and `R21B-EVIDENCE-DIGEST` report the same value, so both digest asserts carry it.
- Moved `f_hash` literals: **eleven** (the count is corrected under OD-37; the OD-36 wording above is retained
  verbatim). Every superseded OD-35 value is retained verbatim in a dated `OD-37` comment beside its replacement.
- **Observation, flagged for owner disposition:** the measured macOS-aarch64 digest is byte-identical to the Linux
  x86-64 cross-check recorded above for the same 4449-row population, while the eleven moved FPE ADTS `f_hash`
  values do differ from their Linux-recorded literals. OD-37 records the observation only: it asserts no mechanism
  and makes no portability claim. The Linux cross-check values above are unchanged.
- Every Q31 `q_len`/`q_hash` literal is unchanged and re-verified: 15/15 identical to the pins above.

## 10. Validation (this tree)

| Check | Command | Result |
|---|---|---|
| Governed gates | `cargo test -p ferrite-aac --lib aac_enc::fpe::tests::is_ms::gate_tests::r21b_p0b_` | **6/6 pinned gates pass** (each run individually) |
| FPE suite | `cargo test -p ferrite-aac --lib aac_enc::fpe::` | **448 passed, 0 failed**, 14 ignored — back to `main`'s totals |
| CI gating command (as in `ci.yml`) | `cargo test --locked --lib -- --skip …` | **842 passed, 0 failed**, 16 ignored |
| Full lib | `cargo test -p ferrite-aac --lib` | 852 passed, **11 failed**, 16 ignored — exactly the standing environment-gated set from the `ci.yml` skip list, no new failure |
| Q31 non-regression | 15/15 `r21b_p0b` `q_len`/`q_hash` vs `main` | **all 15 identical** (no `q_len`/`q_hash` literal changed in the diff + the gate's own assertions) |
| Q31 production pins | `cargo test -p ferrite-aac --lib production_baseline` | **2 passed, 0 failed** |
| Public API integration | `cargo test -p ferrite-aac --test production_api` | **6 passed, 0 failed** |
| Conversion app | `cargo test -p aac-convert` | **all targets green** (111 + 1 + 15 + 64 + 23 + 30 + 34 + 7 + 6) |
| Licensing | `bash rust/tools/check-licensing.sh` | exit 0 |
| Whitespace | `git diff --check` | clean |
| Lint | `cargo clippy --locked --all-targets` | **457 warnings, 0 errors** — `main` measures 458, so **net −1**, no new warning class |
| Independent decode | §8.5 | 15/15 + 26/26 |
| ViSQOL MOS-LQO (audio mode, 48 kHz) | §8.3 | **measured** — worst ΔMOS-LQO +0.00164, no regression beyond −0.00045 |
| ViSQOL install validation | §8.1 | identical-pair ceiling **4.73210** (= protocol 4.7321); deterministic across processes; mono rule verified against upstream `MiscAudio::ToMono`; priming trim **560** frames (= protocol) |
| ViSQOL conformance suite | — | **NOT RUN** (no Bazel/JDK); provenance caveat disclosed in §8.1 |

## 11. Changes in this record

- `rust/src/aac_enc/fpe/tests/is_ms.rs` — §4: the ten moved FPE `f_len` literals, the twelve moved `f_hash` literals
  kept at their OD-35 values with the §9 pending note, the evidence-population / identifier / collision /
  unsupported re-records, and the digest pending notes.
- `rust/src/aac_enc/fpe/tests/differential.rs` — §6.1.
- `rust/src/aac_enc/fpe/tests/mod.rs` — `DiffStream` gains `tns_diverged_at` / `floor_straddle_at` so a suite can
  assert *which* frame's value rows were displaced (§2.1). Support code only.
- `rust/src/aac_enc/fpe/tests/probe_envelope.rs` — §6.2.
- `rust/src/aac_enc/fpe/tests/trace.rs` — §6.3.
- `rust/convert/tests/batch.rs` — §6.4.
- `docs/fpe/evidence/p2.4/p24_visqol_ab.py` — the committed, idempotent ViSQOL A/B harness behind §8.3.
- `docs/fpe/INDEX.md`, `docs/fpe/STATUS.md` — registration.
- `docs/fpe/evidence/p2.4/P2.4-implementation-report-2026-12-14.md` — §5/§6/§7 updated from "withheld" to the
  OD-36 disposition.
- This record.

No production arithmetic, no Q31 pin, no tolerance, no threshold, and no `production_baseline` pin is changed by
OD-36.
