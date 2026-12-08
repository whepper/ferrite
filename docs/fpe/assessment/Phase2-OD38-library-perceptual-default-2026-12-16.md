# OD-38 — promote `tonality = 1.0` and ATH (`L_ref = 96 dB SPL`) to the FPE library default

**Status:** **OWNER ACCEPTED (16 December 2026)** — implemented on branch `feat/od-38-library-perceptual-default`, PR #103 (draft, not merged). Acceptance is the owner's explicit approval recorded in §1.1; it closes no gate and accepts no ADR-0006 increment.

**Artifact type:** owner decision + implementation/pin-re-record record.

**Documentary date:** 2026-12-16. **Baseline:** `origin/main @ 403a46268eee17df4b84de22d44e6c11ebb96179`
(the branch is cut from that commit; the working tree's only untracked entries are pre-existing
`M4.4-WP1/WP2` artifacts and `.DS_Store` files that OD-38 did not touch).

**Authority:** explicit owner instruction in the project conversation of the same date, quoted in §1.
A specification, a review verdict, a prior milestone acceptance, or this record itself does not authorize
anything further: OD-38 is a **default-configuration promotion** and closes no gate.

**Reference platform for the recorded hashes:** `macos aarch64` (Apple Silicon), `rustc/cargo 1.99.1` —
the repository's designated reference platform for FPE pins. Every value in §5–§7 was produced by a local
run on this tree; none was estimated, copied from a neighbouring record, or reused from another population.

---

## 1. Owner decision

> "Implement **OD-38: promote `tonality = 1.0` and ATH (`L_ref = 96 dB SPL`) to the `ferrite-aac` library
> default for the FPE engine.** This is a **default-configuration promotion**, not a new perceptual-model
> implementation. Do not alter the tonality law, ATH table, threshold arithmetic, rate control, Q31 engine,
> or any encoder algorithm."

Scope, as bounded by that instruction: the **default construction path only**. The owner separately
required that `--no-perceptual` stay byte-identical to the pre-OD-38 FPE default, that the Q31 reference
lane stay unchanged and keep rejecting explicit model requests, and that no hash, count, bitrate or test
value be invented — every moved pin had to come from an actual local run.

**What this decision is not:**

- It is **not** an acceptance of ADR-0006 §9/§10 (P3.1/P3.2), which stay **DRAFT FOR REVIEW — NOT ACCEPTED**.
- It is **not** a claim of perceptual improvement. The Phase 3 evidence supports "no perceptually resolvable
  difference" plus bitrate savings on the measured corpus; it does not establish a quality gain, and this
  record makes no such claim.
- It does **not** close ADR-0006 **D-6** (decoder-backed quality validation). What §7 adds is *decode
  validity* (independent FDK `aac-dec` accepts every changed stream), which is a different and weaker claim.
- It changes no model, constant, table, threshold, rate-control rule, or Q31 kernel. `tonality::sfm_tonality_into`,
  the ATH interpolation, `apply_pcm_floor_f`, the threshold arithmetic and every algorithmic constant are
  untouched by the diff.

### 1.1 Owner approval and dispositions (16 December 2026)

> "OD-38 approved (keep the promoted default on `r21b_p0b`, keep
> `FpeScratch::without_perceptual_models()` for the internal parity harnesses, and note that Linux CI already
> passed the 8,832-row canonical digest)."

Dispositions taken from that statement:

| Item raised in §9 of the first version | Owner disposition |
|---|---|
| 2 — which configuration the `r21b_p0b` FPE arm should run | **Keep the promoted default.** The re-recorded aggregates and stream pins stand. |
| 3 — `FpeScratch::default()` following the library default, with the parity harnesses on `without_perceptual_models()` | **Keep.** The named neutral constructor stays. |
| 1 — no Linux cross-check for the 8 832-row canonical digest | **Closed:** Linux CI already passed it. See §9 item 1 for exactly what the CI artifact shows, including the `cfg!` gating of the literal comparison. |

Recorded observation on item 1, so the closure is not overstated: the digest comparison is inside
`if cfg!(all(target_os = "macos", target_arch = "aarch64"))`, so on Linux the test takes the `else` branch and
reports its observed value instead of comparing the literal. The Linux job's
"Baseline monitor — re-recorded R2.2 baselines" step runs `r21b_p0b_canonical_evidence_is_emitted` individually
and reports `EXPECTED RE-RECORDED BASELINE PASS` for it, so the population, the row emission and every identity
predicate hold on Linux; no Linux digest literal is compared or recorded.

## 2. Exact old → new default configuration

| Configuration field | Pre-OD-38 default | Post-OD-38 default |
|---|---|---|
| `EncoderConfig::tonality_strength` | `0.0` (model off) | **`1.0`** (full strength) |
| `EncoderConfig::ath_enabled` | `false` (model off) | **`true`** |
| `EncoderConfig::ath_l_ref_db` | `96.0` | `96.0` (unchanged) |
| `EncoderConfig::ath_max_db_re_fs` | `-40.0` | `-40.0` (unchanged; measured inert at 48 kHz) |
| `EncoderConfig::psy_engine` | `PsyEngineKind::Fpe` | unchanged |
| `TonalityParams::default().strength` | `0.0` | **`1.0`** |
| `AthParams::default().enabled` | `false` | **`true`** |
| `PerceptualOptions::default()` (`aac-convert` library) | `(0.0, false, 96.0)` | **`(1.0, true, 96.0)`** |

Construction sites that now resolve to the promoted pair: `EncoderConfig::new_with_mode` (hence
`EncoderConfig::new`), `EncoderConfig::stereo_48k_adts`, `TonalityParams::default`, `AthParams::default`,
`FpeScratch`'s derived `Default` (which the production path seeds from `EncoderConfig` anyway), and
`aac_convert::PerceptualOptions::default`. `PsyEngineKind::default()` remains **FPE** (OD-12) and the
default VBR profile remains **VBR-6**.

**One structural addition, not a behaviour change:** `FpeScratch::without_perceptual_models()` is the named
neutral constructor for harnesses that pin the pre-Phase-3 / Q31-mirror law. Sixteen `FpeScratch::default()`
call sites across seven in-crate test modules were switched to it so that their premise ("models off") is
stated rather than inherited from a default that has now moved. **Every expected number in those tests is
unchanged** — this is test-side plumbing, not a re-record. Without it, 36 stage/mirror tests moved for a reason
unrelated to the library default (see §6.3).

## 3. Q31 is unchanged and still refuses explicit perceptual requests

- `--engine q31` resolves `(tonality 0.0, ATH off)` exactly as before and produces byte-identical output.
- An explicit `--tonality`/`--ath`/`--ath-lref` with `--engine q31` is still refused (exit 2, no output file).
- The library-level HIGH-4 guard (`ConvertError::PerceptualModelsRequireFpe`) is unchanged, and because
  `PerceptualOptions::default()` is now active, the **default** instance is itself a rejected Q31 request —
  asserted by the extended `q31_rejects_active_perceptual_options_without_writing_output`.
- `StreamEncoder::new`/`with_mode` force `PsyEngineKind::Q31` (documented as the in-binary reference arm since
  OD-12), so the production corpus baseline keeps pinning the reference engine. **All 19 VBR-5 corpus pins and
  the VBR-6 default-profile pin are unchanged and still pass** (§6.2). This is also why the OD-38 promotion does
  not move the upstream-parity anchor.
- The 15 `r21b_p0b` Q31 `q_len`/`q_hash` literals are unchanged and re-verified by the gate's own assertions.

## 4. `--no-perceptual` remains byte-identical to the pre-OD-38 FPE default

Three independent measurements, all on this tree:

1. **New gate test `r21b_p0b_od38_opt_out_reproduces_the_pre_od38_stream`** (15 materials, 381 frames):
   `with_tonality_strength(0.0).with_ath(false)` reproduces the pre-OD-38 `f_len` **and** `f_hash` on
   15/15 materials (the pre-OD-38 OD-37-recorded values are pinned in the test's `PRE_OD38` table), and the
   only material whose stream equals the new default arm is `silence-stereo` (the all-zero shortcut).
2. **`aac_bench_wav` allocation/bitrate harness, VBR-6, 5 fixtures** (§7): bytes, ADTS hashes **and**
   allocation counts are identical to the pre-change run in every cell.
3. **Public `Encoder` API probe, 4 committed WAV fixtures** (§7.3): bytes/hash identical to the pre-change
   bench values.

The CLI-level `--no-perceptual` pins in `rust/convert/tests` are unchanged and still green (§8).

## 5. Complete before → after movement table

### 5.1 Governed `r21b_p0b` aggregate gates (`is_ms.rs`)

| Assert | Pre-OD-38 | Post-OD-38 | Δ |
|---|---|---|---|
| agreeing frames (Q31↔FPE) | 99 | **14** | −85 |
| findings | 4 449 | **8 832** | +4 383 (+98.52 %) |
| digest-difference frames | 154 | **152** | −2 |
| coding-difference frames | 278 | **350** | +72 |
| review-gated (P/G/F) | 2 798 | **6 441** | +3 643 (+130.20 %) |
| unsupported-domain frames | 257 | **348** | +91 |
| corpus frames (accounting, not a pin) | 381 | 381 | 0 |

The Q31↔FPE agreement collapse (99 → 14 of 381 frames) is the **expected** consequence of the promotion: the
default FPE lane now carries two sanctioned deviations from the Q31 numerical reference, so the differential
census no longer measures two near-identical lanes. It is **not** a Q31 regression — the Q31 arm is
byte-identical (§3). This is the single most consequential interpretive change in this record and is listed for
owner disposition in §9.

### 5.2 Evidence population, identifiers and classes

| Assert (test) | Pre-OD-38 | Post-OD-38 |
|---|---|---|
| evidence population (`per_finding`, `canonical`, `stable_identifiers`) | 4 449 | **8 832** |
| canonical rows (`byte_baseline`, `canonical`) | 4 449 | **8 832** |
| unique ids / distinct set (`stable_identifiers`) | 4 449 / 4 449 | **8 832 / 8 832** |
| colliding stable labels (`stable_identifiers`) | 1 999 | **4 110** |
| unsupported findings (`unsupported_frame`) | 1 893 | **3 736** |
| unsupported rows without trace chains (`per_finding`) | 11 | **29** |
| unsupported frames counted once (`unsupported_frame`) | 257 | **348** |
| digest-level `band = −1` findings (`per_finding`) | 154 | **152** |
| quiet `quiet-sine-stereo` f16 evidence rows | 28 | 28 (unchanged) |

Every identity and completeness predicate is unchanged and still asserted (one id per row, ids distinct,
labels preserved as prefixes, the F-01/F-02 collision retained with two distinct ids, the F-01 row retained by
identity). Only the population counts move. Same single characterized collision class, larger population.

### 5.3 Canonical evidence digest

| Assert | Pre-OD-38 | Post-OD-38 |
|---|---|---|
| `R21B-CANONICAL-DIGEST` / `R21B-EVIDENCE-DIGEST` (macOS aarch64) | `0x4a75_9b85_b5ff_74a6` (4 449 rows) | **`0xd9c3_a757_e614_71a9`** (8 832 rows) |

Recorded on the reference platform in this tree; both digest asserts print and carry the same value.
**No Linux x86-64 cross-check exists** for the 8 832-row population — see §9.

### 5.4 FPE streams (`r21b_p0b_byte_baseline_is_pinned`) — 14 of 15 materials move

| Material | `f_len` before → after | Δ | `f_hash` before → after |
|---|---|---|---|
| sine-stereo | 3 209 → **2 729** | −479 | `0x2ad1_d9f8_abf8_f956` → `0x95b4_50da_eadc_a478` |
| onset-stereo | 2 471 → **2 060** | −411 | `0x5702_bfff_fd17_9e6c` → `0x97f4_d9c4_949d_08b6` |
| stepdown-stereo | 2 323 → **1 963** | −360 | `0x853a_e46a_48cd_c10b` → `0xdf82_b75c_b1c9_5339` |
| multitone-stereo | 2 475 → **2 265** | −210 | `0x1b57_41b3_6e58_b7a0` → `0x1b95_d46e_acbc_b725` |
| tonal-noise-stereo | 10 750 → **10 151** | −599 | `0x357d_7b36_dbaf_d5ca` → `0x3393_b895_a682_98dc` |
| quiet-sine-stereo | 2 543 → **2 514** | −29 | `0xe9d6_a158_f3a5_1c8d` → `0xc722_f722_4207_aa19` |
| sine-stereo-44100 | 1 698 → **1 496** | −202 | `0x5a3e_ee02_d2cb_cd56` → `0x7086_4817_c2d1_08de` |
| onset-stereo-44100 | 1 116 → **978** | −138 | `0xc302_064b_5bde_84b1` → `0x6aaa_2390_bfca_7057` |
| silence-stereo | 120 → 120 | 0 | `0x9602_83cc_693d_c38d` → unchanged (all-zero shortcut) |
| probe-panned-48k | 730 → **661** | −69 | `0xc16a_9204_c8a0_3998` → `0xb78b_49f4_a643_4a46` |
| probe-outphase-48k | 719 → **659** | −60 | `0x0f1d_75f4_c3b1_fe50` → `0xd841_bd9a_4f66_4f2c` |
| probe-centred-48k | 678 → **619** | −59 | `0x7918_2141_12e0_5180` → `0x3b2e_c06d_3af0_c719` |
| probe-narrow-48k | 1 346 → **1 167** | −179 | `0x1aea_f116_0bd5_9fe8` → `0xe079_1807_c795_6bc3` |
| probe-quiet-48k | 1 048 → **1 036** | −12 | `0x9c48_f3f2_62aa_fa47` → `0x2cad_a3d1_b34a_67fc` |
| probe-panned-44100 | 716 → **665** | −51 | `0x905d_90ea_8555_8c60` → `0xd518_7657_778a_3ba0` |
| **corpus total** | **31 942 → 29 083** | **−2 859 (−8.9506 %)** | 14 of 15 hashes move |

Per-material bitrate deltas (ADTS byte totals, VBR-5 decision corpus):

| Material | Δ % | Material | Δ % |
|---|---|---|---|
| sine-stereo | −14.958 | probe-panned-48k | −9.452 |
| onset-stereo | −16.633 | probe-outphase-48k | −8.345 |
| stepdown-stereo | −15.497 | probe-centred-48k | −8.702 |
| multitone-stereo | −8.485 | probe-narrow-48k | −13.299 |
| tonal-noise-stereo | −5.572 | probe-quiet-48k | −1.145 |
| quiet-sine-stereo | −1.140 | probe-panned-44100 | −7.123 |
| sine-stereo-44100 | −11.896 | silence-stereo | 0.000 |
| onset-stereo-44100 | −12.366 | **corpus** | **−8.951** |

No bitrate acceptance band was pre-registered for OD-38, so **this record makes no envelope claim** — unlike
OD-35/OD-36, where a ±3.0 % per-material band was declared before measurement. The direction and rough
magnitude agree with the Phase 3 evidence recorded in ADR-0006 §9/§10 for the same two models.

### 5.5 Production baseline pins — **no movement** (unexpected at first sight; explained)

| Test | Pre-OD-38 | Post-OD-38 |
|---|---|---|
| `production_f32_corpus_baseline_is_unchanged` (19 fixtures, VBR-5) | pass | **pass, all 19 `bytes`/`hash` pins unchanged** |
| `production_default_profile_vbr6_music_baseline_is_unchanged` (VBR-6) | pass | **pass, unchanged (256 763 B / `0xd6fc_9d2c_59cf_5c36`)** |

Both tests encode through `StreamEncoder::new` / `StreamEncoder::with_mode`, which **force
`PsyEngineKind::Q31`** — documented in `stream_driver.rs` as the in-binary reference arm since OD-12. They
therefore pin the Q31 engine, not the FPE default, and the promotion cannot move them. Verification: read the
source comment at `stream_driver.rs::with_mode`, then confirm both tests green (§8). The task brief listed
"production baseline pins" as an *expected* mover; the measurement says otherwise, and §9 records that
expectation as not realized together with the reason, rather than inventing a movement.

### 5.6 `aac-convert` pins — **no movement**

The CLI resolves all three perceptual fields explicitly (engine-aware defaults, `main.rs` argument
resolution) and `PerceptualOptions::apply` always writes every field, so the tool's effective configuration
is unchanged by a change to `PerceptualOptions::default`. **No `aac-convert` byte pin moved:** the
`--no-perceptual` baseline pins (`cli_batch_no_perceptual_reproduces_the_baseline`) and the CLI default-output
pins are untouched and green.

**Six `metadata.rs` integration tests did move** (they were missed in the first pass — see §11). Every one of
them asserts a *label* or uses a *library* reference, not a pinned byte count:

| Test | What moved |
|---|---|
| `untagged_input_writes_gapless_and_encoder_only` | `©too` compared against the shared helper: `(FPE)` → `(FPE+tonality=1+ath@96)` |
| `source_encoder_tag_cannot_overwrite_encoder_identification` | same helper |
| `no_tags_flag_omits_atoms_but_counts_unmapped` | same helper |
| `core_tags_round_trip_stereo` | same helper |
| `cli_no_tags_m4a_omits_atoms_and_warnings` | CLI `--no-perceptual` arm; helper split so the opt-out label `(FPE)` stays pinned as its own expectation |
| `encoder_identification_names_the_lane_actually_used` | FPE default case now `(FPE+tonality=1+ath@96)`; `(FPE)` and `(Q31)` became their own cases |
| `cli_no_tags_adts_is_a_noop` | the library reference for the `--no-perceptual` CLI arm is now the explicit opt-out; a second arm asserts the CLI default equals the library default, plus an `assert_ne!` that the arms differ |

No assertion was removed, loosened, or made self-referential: the expected strings stay hardcoded literals and
the superseded literal is retained in a dated comment beside the helper.

One `metadata.rs` integration test did need a **directly-required** re-record, because it asserted the
*label* of the library default rather than a byte count:

| Assert | Pre-OD-38 | Post-OD-38 |
|---|---|---|
| `encoder_identification_records_the_active_perceptual_models`, default case | `(FPE)` | **`(FPE+tonality=1+ath@96)`** |
| …same test, opt-out case | (no case existed) | `(FPE)` — new, spelt out explicitly |

`aac_bench_wav`'s committed pins were **not** touched: they are guarded by `engine == PsyEngineKind::Q31`
(the example documents that they predate the OD-12 FPE default).

### 5.7 Documentation claims moved

| File | Pre-OD-38 claim | Post-OD-38 claim |
|---|---|---|
| `README.md` | "the encoder **library's** `EncoderConfig::default()` stays default-off" | library default carries both models since OD-38 (its superseded sentence is retained verbatim in `default-engine.md`) |
| `rust/docs/default-engine.md` | "the models are a property of the **tool's** FPE default, not of `EncoderConfig::default()`, which stays default-off" | library default since OD-38; superseded sentence retained verbatim |
| `rust/convert/README.md` | "**The encoder library's own default stays off.**" / "the historical value is what `--no-perceptual` **and the library default** still produce" | library default matches the tool; historical value is `--no-perceptual` only |
| `docs/fpe/adr/0006-…md` §11 | "**The library is unchanged.**" | **SUPERSEDED** by new §11.4 (append-only); original text retained verbatim |
| `docs/fpe/INDEX.md` (Phase-3 tool-default row) | "**the encoder library is unchanged** (`EncoderConfig::new` / `stereo_48k_adts` … stay default-off)" | row annotated SUPERSEDED-IN-PART by OD-38, pointer to this record |
| `docs/fpe/STATUS.md` (P3.1+P3.2 tool-default bullet) | same "stay default-off" claim | annotated SUPERSEDED-IN-PART by OD-38 |
| `rust/src/aac_enc/{config.rs,fpe/mod.rs,fpe/tonality.rs,fpe/ath.rs}`, `stream_driver.rs`, `convert/src/{lib.rs,batch.rs,main.rs}` | "default-off", "`0.0` — the default", "opt-in" | library default = promoted pair; opt-out documented; every superseded value retained in a dated OD-38 comment |
| `rust/docs/releases/0.5.0.md` | "default-off" | **unchanged** — historical release record; the statement was true for 0.5.0 |
| `rust/docs/user-manual.md` | CLI defaults (1.0 / on / 96) | **unchanged** — the CLI behaviour did not move |

## 6. Unexpected movement — explicit treatment

Five items deserve an explicit disposition. **None of them was suppressed, weakened, or silently
re-baselined**, and none is unexplained.

### 6.1 The Q31↔FPE agreement collapse (99 → 14 of 381 frames) — expected, still consequential

This is the largest interpretive movement in the record and it follows directly from the promotion: the
governed `r21b_p0b` corpus measures **agreement between the two lanes**, and the FPE lane now deliberately
carries two deviations from the Q31 numerical reference that ADR-0006 authorized as FPE-only models. The gate
assertions themselves are unchanged (frame accounting 381, one evidence record per finding, ids distinct,
labels preserved, F-01/F-02 collision retained); only the populations move. The Q31 lane is byte-identical, so
this is *not* a reference-engine regression. It is nevertheless a real change in what the gate means, and it is
listed in §9 for owner disposition.

### 6.2 `production_baseline` did **not** move, though the brief expected it to

The brief listed "production baseline pins" among the expected movers. Measurement says otherwise: both tests
are green with every pin unchanged. Cause, verified in source and by the green run: those tests encode through
`StreamEncoder::new` / `StreamEncoder::with_mode`, which force `PsyEngineKind::Q31` (the in-binary reference arm
since OD-12), so they never consumed the FPE default. **No pin was edited to make this true**, and the
expectation is recorded here as not realized rather than resolved by re-recording.

### 6.3 The internal neutral constructor — a disclosed, value-preserving test-side change

The OD-38 instruction named `TonalityParams::default()` / `AthParams::default()` as part of the default
construction path, so both now follow the library default. `FpeScratch` derives `Default`, so sixteen
`FpeScratch::default()` call sites in seven in-crate test modules (stage mirrors, threshold-init mirrors,
clip-cap integration, MS-stage dispatch, the differential harness) silently acquired the perceptual models and
**36 tests moved** in the first measurement pass — for a reason that had nothing to do with the *library*
default. Those harnesses are not library entry points; they pin the pre-Phase-3 / Q31-mirror law.

Two options existed: (a) leave the internal default off and let `FpeScratch::default()` diverge from
`EncoderConfig::default()`; (b) let it follow the library default and make the parity premise explicit. **(b)
was chosen**, with a named `FpeScratch::without_perceptual_models()` constructor, so that a scratch built for a
mirror test says so. After that change the FPE suite returned to **exactly six** failing tests — the governed
`r21b_p0b` pins this record re-records. No expected value, tolerance, or assertion was changed anywhere in those
sixteen call sites.

### 6.4 `aac-convert` effective default unchanged, and inherited rather than duplicated

The CLI already resolved `(1.0, ATH on @96)` for `--engine fpe` and `(0.0, off)` for `--engine q31`, and it
writes all three fields explicitly. `PerceptualOptions::default()` now agrees with that resolution, so the tool
could drop its duplicate table; it does not, because the CLI's table is engine-aware and the type is not. Output,
exit codes, refusals, `©too` and summary labels are unchanged — verified by running the whole suite with no pin
edited (§8).

### 6.5 No other movement

The full library suite after the change reports the **identical 11-failure set** as the pre-change baseline on
this platform (the standing environment-gated set recorded in `ci.yml`), plus three new passing tests. Completed
count 843 → 846 is exactly those three new tests. Nothing else moved.

## 7. Allocation and bitrate comparison

**Harness:** the repository's own `rust/examples/aac_bench_wav.rs` — the `#[global_allocator]` counter used by
OD-24/OD-35/OD-36 — with the **same five fixtures and the same settings as OD-36**:
`AAC_WAV_ENGINE=fpe`, `AAC_WAV_VBR=6`, `AAC_WAV_REPS=1`, `AAC_WAV_WARMUP=1`, `--release`.
The harness passes the two model knobs explicitly (`AAC_WAV_TONALITY`, `AAC_WAV_ATH`); the "after" arm uses
`1`/`1`, i.e. exactly the values the new library default resolves to, and the "pre-OD-38" arm leaves both unset
(0/off), which is the pre-change default. A third run with both unset on the post-change tree reproduces the
pre-change run **byte-for-byte and allocation-for-allocation** (§4.2).

### 7.1 FPE allocations, VBR-6, 3 761 frames (5 fixtures)

| Fixture | frames | pre-OD-38 default | opt-out arm (post-change) | perceptual default (post) | Δ (default) |
|---|---|---|---|---|---|
| `m7-music-stereo-48k` | 471 | 75 698 | 75 698 | 75 864 | +166 |
| `m7-speech-clean-stereo-48k` | 471 | 72 898 | 72 898 | 72 957 | +59 |
| `m7-speech-pauses-stereo-48k` | 471 | 72 398 | 72 398 | 72 469 | +71 |
| `m8-music-eroica-stereo-48k` | 471 | 70 045 | 70 045 | 69 949 | −96 |
| `m7-music-stereo-48k-x4` | 1 877 | 300 227 | 300 227 | 300 835 | +608 |
| **total** | **3 761** | **591 266** | **591 266** | **592 074** | **+808 (+0.1367 %)** |

**Reading:** +808 calls over 3 761 frames is **+0.215 calls per frame**, consistent in size with the secondary
code-path effects OD-36 recorded (+3 calls) but here driven by the two models being live: the per-window
`tau_l` and per-element `ath_f` lanes are now filled instead of skipped, and a moved threshold changes the
`Vec` growth pattern of already-existing lanes. **Nothing allocates per window or per band**; the PR #93
`FpeScratch`/`ms_out_pool`/`recycle_ms()` discipline is intact and `eroica` even allocates fewer calls.
This is not a profiled attribution — it is the measured delta plus the observation that no new allocation site
exists in the diff.

### 7.2 Bitrate, VBR-6 (same 5 fixtures)

| Fixture | pre-OD-38 bytes | perceptual default bytes | Δ % | hash before = after? |
|---|---|---|---|---|
| `m7-music-stereo-48k` | 255 278 | 236 939 | **−7.184** | no |
| `m7-speech-clean-stereo-48k` | 128 694 | 98 072 | **−23.794** | no |
| `m7-speech-pauses-stereo-48k` | 125 067 | 100 250 | **−19.843** | no |
| `m8-music-eroica-stereo-48k` | 240 021 | 211 920 | **−11.708** | no |
| `m7-music-stereo-48k-x4` | 1 015 949 | 941 425 | **−7.335** | no |
| **corpus** | **1 765 009** | **1 588 606** | **−9.994** | — |

The opt-out arm reproduces every one of these five streams **and** all five FPE allocation counts exactly
(measured, §4.2).

### 7.3 Public-API probe (4 committed WAV fixtures, `Encoder` path, VBR-6, ADTS)

| Fixture | frames | pre-OD-38 (bytes / hash) | opt-out arm (post) | perceptual default (post) |
|---|---|---|---|---|
| `m7-music-stereo-48k` | 471 | 255 278 / `65349a59fa7ad03e` | identical | 236 939 / `fef658e861930861` |
| `m7-speech-clean-stereo-48k` | 471 | 128 694 / `a64cecb2a26f0b17` | identical | 98 072 / `841f81632bc65231` |
| `m7-speech-pauses-stereo-48k` | 471 | 125 067 / `e6e751124d09a246` | identical | 100 250 / `7c2662d9f21d4023` |
| `m8-music-eroica-stereo-48k` | 471 | 240 021 / `60344edaeaf17475` | identical | 211 920 / `e4ad08e1b4668089` |

This probe goes through the **public `Encoder` API with no perceptual setters at all**, so it exercises the
promoted default rather than an explicit request; the `m7-music` hash matches the bench harness's
`AAC_WAV_TONALITY=1 AAC_WAV_ATH=1` run (`fef658e861930861`), which cross-checks the two harnesses.

### 7.4 Bitrate and allocations, VBR-5 (same 5 fixtures)

| Fixture | pre-OD-38 bytes | perceptual default bytes | Δ % | allocations pre → post |
|---|---|---|---|---|
| `m7-music-stereo-48k` | 249 396 | 235 055 | −5.750 | 75 670 → 75 834 |
| `m7-speech-clean-stereo-48k` | 126 975 | 98 012 | −22.810 | 72 897 → 72 951 |
| `m7-speech-pauses-stereo-48k` | 123 430 | 100 031 | −18.957 | 72 393 → 72 469 |
| `m8-music-eroica-stereo-48k` | 233 121 | 211 506 | −9.272 | 70 002 → 69 940 |
| `m7-music-stereo-48k-x4` | 992 665 | 933 771 | −5.933 | 300 127 → 300 724 |
| **corpus** | **1 725 587** | **1 578 375** | **−8.531** | **591 089 → 591 918 (+829, +0.1402 %)** |

### 7.5 What this is not

Bitrate falls on every measured material and on both VBR profiles, and no material's allocation count moves by
more than 608 calls. That is a **cost/size observation on synthetic fixtures and a 15-material microcorpus**,
not evidence of equal or better quality: no listening test, no ViSQOL run and no SNR surrogate was performed for
OD-38, and the Phase 3 "no perceptually resolvable difference" evidence was measured on a different configuration
baseline. §9 carries the open validation item.

### 7.6 Independent FDK decode validity

Neither arm is decoded by anything in this repository. Every check below used the independently built FDK
reference decoder `aac-dec` (`whepper/fdk-aac-reference` at its committed baseline `f14ad40`, out-of-tree
Release build — see §10).

| Set | Streams | Result |
|---|---|---|
| `r21b_p0b` decision-corpus FPE streams, **promoted default arm** (381 frames) | 15 | **15/15 decode cleanly**, exit 0, non-empty WAV |
| same corpus, **explicit opt-out arm** (the pre-OD-38 streams) | 15 | **15/15 decode cleanly**, exit 0, non-empty WAV |
| `aac-convert` fixtures with `--format adts` and the tool's FPE default | 26 of 30 | **26/26 decode cleanly**, exit 0. The other four are *rejected by the converter* for the documented reasons (2 corrupt inputs, 1 unsupported 32 kHz rate, 1 three-channel input), i.e. the intended behaviour already covered by the `aac-convert` suite |
| committed WAV fixtures through the public `Encoder` API: promoted default **and** opt-out arms | 4 + 4 | **8/8 decode cleanly**, exit 0, non-empty WAV |

The in-test ADTS walk (`assert_adts_valid`, called per frame on both arms) is green for all 381 frames on the
default arm and is also applied by the new opt-out test.

## 8. Verification results

All commands run on this tree (branch `feat/od-38-library-perceptual-default`, `macos aarch64`,
`rustc/cargo 1.99.1`). "Before" is the same commands on `origin/main @ 403a462` before the change.

| Check | Command | Before | After |
|---|---|---|---|
| Full library suite | `cargo test --locked --lib` | 843 passed, 11 failed, 16 ignored | **846 passed, 11 failed, 16 ignored** — the failure list is **byte-identical** (verified by diffing the sorted failing-test names), i.e. exactly the standing environment-gated set from the `ci.yml` skip list; +3 = the three tests OD-38 adds |
| FPE suite | `cargo test -p ferrite-aac --lib aac_enc::fpe::` | 448 passed, 0 failed, 14 ignored | **451 passed, 0 failed, 14 ignored** (+3 new tests) |
| Governed gates | `cargo test --locked --lib aac_enc::fpe::tests::is_ms::gate_tests::r21b_p0b_` | 7 passed (8 selected names, 1 filtered by prefix rules) | **8 passed, 0 failed** (the seventh gate plus the new opt-out identity test) |
| Public API integration | `cargo test -p ferrite-aac --test production_api` | 6 passed, 0 failed | **6 passed, 0 failed** |
| Production baseline | `cargo test -p ferrite-aac --lib production_baseline` | 2 passed, 0 failed | **2 passed, 0 failed** (pins unchanged, §5.5) |
| Conversion app | `cargo test -p aac-convert` | all targets green, 0 failed | **all 14 test binaries green, 0 failed** — six `metadata.rs` label/reference assertions updated (§5.6, §11) |
| Lint | `cargo clippy --locked --all-targets` | 439 `warning:` lines, 0 errors | **439 `warning:` lines, 0 errors — warning-class histogram identical to `main`** (a first pass introduced `without_perceptual_models is never used`; fixed by gating the helper to `#[cfg(test)]`, after which no new class remains) |
| Formatting | `cargo fmt --all -- --check` | 144 pre-existing diff hunks | **144 diff hunks across the same 28 files as `main`** — no new offending file and no new hunk in any file OD-38 edits |
| Licensing hygiene | `rust/tools/check-licensing.sh` | PASS (114 `rust/src` files carry the notice) | **PASS** — `licensing hygiene OK` + `converter licensing OK`, 114 `rust/src` files carry the modified-version notice |
| Whitespace | `git diff --check` | clean | **clean** (empty output) |

**Correction (16 December 2026, after the first CI run).** The first version of this table reported the
`aac-convert` suite as green. That was wrong: the verification read a `cargo test -p aac-convert` log that was
still being written, so the six failing `metadata` tests were not yet in the file. CI caught it on
`Build and test conversion app (Rust 1.99.1)`. §11 records the failure, the fix and the re-verification. No other
row of this table was affected — the other suites were read only after their processes had exited.

**Note on two commands in the task brief.** `cargo test -p ferrite-aac --test production_baseline` **does not
exist**: `production_baseline` is an in-crate `#[test]` module, not an integration-test target, so that command
fails with `error: no test target named 'production_baseline'` on `main` as well. The equivalent, used above, is
`cargo test -p ferrite-aac --lib production_baseline`. `cargo fmt --all -- --check` already fails on `main` for
144 pre-existing hunks across ~20 files (including `is_ms.rs`, which OD-38 edits); OD-38 adds no new hunk and
introduces no new offending file.

## 9. Open items and items for owner disposition

1. **No Linux x86-64 cross-check for the 8 832-row canonical evidence digest — CLOSED by owner disposition.**
   The new `0xd9c3_a757_e614_71a9` is recorded on the reference platform (macOS aarch64) only; the owner records
   that Linux CI already passed the 8 832-row canonical digest. Honest scope of that closure: the literal
   comparison is `cfg!(all(target_os = "macos", target_arch = "aarch64"))`-gated, so the Linux job runs the test,
   reports the observed value in the `else` branch and does not compare the literal; the Linux
   "Baseline monitor — re-recorded R2.2 baselines" step reports `EXPECTED RE-RECORDED BASELINE PASS` for it. No
   Linux digest literal is claimed.
2. **The Q31↔FPE agreement collapse (99 → 14 of 381 frames) changes what the `r21b_p0b` differential corpus
   measures. — OWNER DISPOSITION: keep the promoted default on the FPE arm.** The re-recorded aggregates and
   stream pins stand. The identity predicates were never touched; the corpus now compares the Q31 reference lane
   with the promoted production lane by design.
3. **`FpeScratch::default()` now follows the library default. — OWNER DISPOSITION: keep.** The six
   parity/mirror test modules state their premise explicitly through `FpeScratch::without_perceptual_models()`;
   this is a disclosed test-side change with no expected-value churn (§6.3).
4. **ADR-0006 D-6 (decoder-backed quality validation) remains open on the default path.** OD-38 adds *decode
   validity* only (independent FDK `aac-dec`, §7.6/§8); it adds no listening test and no ViSQOL measurement, and
   it explicitly does **not** claim perceptual improvement.
5. **The bitrate reductions are large** (−8.95 % on the `r21b_p0b` corpus, −9.99 % on the five bench fixtures at
   VBR-6). No acceptance envelope was pre-registered for OD-38, so none is claimed; the magnitude is consistent
   with the Phase 3 measurements in ADR-0006 §9/§10 but was not predicted here in advance. The owner may wish to
   treat a reduction this size as requiring its own quality evidence before the promotion is accepted.
6. **`rust/docs/releases/0.5.0.md` still says "default-off".** Deliberate: it is a historical release record and
   the statement was true for 0.5.0. Whether a future release note should announce the promoted default is a
   release-management decision, not part of this change.
7. **The ADR-0006 amendment is append-only (§11.4)** and quotes no new numerical evidence beyond the pointers in
   this record; no ADR text was rewritten.
8. **OD-38 is owner-accepted** (§1.1). Acceptance covers the default promotion, the re-recorded pins, the
   retained `r21b_p0b` configuration and the retained `FpeScratch::without_perceptual_models()`. It does not
   accept ADR-0006 §9/§10, does not resolve D-6, and closes no gate.

## 10. Working notes (reproduction)

- Independent decoder: out-of-tree CMake build of `whepper/fdk-aac-reference` at its committed baseline
  (`f14ad40`), `-DBUILD_PROGRAMS=ON -DBUILD_SHARED_LIBS=OFF -DCMAKE_BUILD_TYPE=Release`, target `aac-dec`. The
  reference repository was **not** modified (no file written inside it).
- Governed-pin regeneration:
  `cd rust && cargo test --locked --lib r21b_p0b_byte_baseline_is_pinned -- --nocapture` (read the
  `R21B-BASELINE … f_len=… f_hash=…` rows) and the same for `r21b_p0b_canonical_evidence_is_emitted`
  (`R21B-CANONICAL-DIGEST rows=8832 …`) and `r21b_p0b_aggregates_are_pinned` (`R21B p0b-aggregates …`).
  Those three commands reproduce every number in §5.
- Allocation/bitrate: `cd rust && AAC_WAV_ENGINE=fpe AAC_WAV_VBR=6 AAC_WAV_REPS=1 AAC_WAV_WARMUP=1 \
  cargo run --release --example aac_bench_wav`, and the same with `AAC_WAV_VBR=5`, adding
  `AAC_WAV_TONALITY=1 AAC_WAV_ATH=1` for the promoted arm. The example prints one `WAVBENCH_MEDIAN` row per
  fixture carrying frames, ADTS bytes, allocation calls/bytes and the ADTS hash.
- Temporary probe: a throwaway `rust/examples/od38_probe.rs` (public `Encoder` API, deleted before the first
  commit, never part of the diff) produced §7.3's streams; the governed corpus streams in §7.6 came from a
  temporary `#[test]` that wrote both arms and was likewise removed. `git status --short` at commit time shows
  no probe file.
- Every measurement in this record is a single deterministic run of a deterministic harness on one platform.
  The perf columns of `aac_bench_wav` are timing-dependent and are **not** quoted here.

## 11. Correction — the first CI run (2026-12-16)

**What failed.** PR #103, check `Build and test conversion app (Rust 1.99.1)`, step `Test conversion app`
(`cargo test --locked -p aac-convert`): `test result: FAILED. 17 passed; 6 failed; 1 ignored` in
`--test metadata`. The six failures and the observed values:

| Test | Asserted (pre-OD-38 literal) | Observed (promoted default) |
|---|---|---|
| `untagged_input_writes_gapless_and_encoder_only` (metadata.rs:469) | `["Ferrite 0.5.0 (FPE)"]` | `["Ferrite 0.5.0 (FPE+tonality=1+ath@96)"]` |
| `source_encoder_tag_cannot_overwrite_encoder_identification` (:496) | same | same |
| `no_tags_flag_omits_atoms_but_counts_unmapped` (:541) | same | same |
| `core_tags_round_trip_stereo` (:123) | same | same |
| `encoder_identification_names_the_lane_actually_used` (:1017) | `[(FPE, "FPE"), (Q31, "Q31")]` | FPE default names the models; Q31 on active options is also rejected |
| `cli_no_tags_adts_is_a_noop` (:712) | byte equality against a *library* `convert_file` reference | the CLI arm passes `--no-perceptual` while the library reference now runs the models, so the two disagree |

**Root cause.** Exactly the intended consequence of OD-38 (the library default now identifies itself as
`FPE+tonality=1+ath@96`), not a defect in the promotion: these seven assertions were part of the same
"documentation/label claim" family as the `metadata` case already re-recorded in §5.6, and the first pass missed
that the shared `encoder_identification()` helper fed six more call sites. Two of them
(`cli_no_tags_m4a_…`, `cli_no_tags_adts_…`) additionally relied on the two defaults being *different*.

**Why it was not caught locally.** It was reproducible locally and is not CI-specific: the first verification
*tail-read a `cargo test -p aac-convert` log file while the run was still writing it*, so the `metadata` binary's
`FAILED` line did not yet exist and the summary was reported as green. This is a verification-process error in
the first pass, recorded here rather than quietly fixed. Everything else in §8 was read from completed
processes.

**The fix (no assertion weakened).**

- `metadata.rs` now carries **two** hardcoded-literal helpers instead of one: `encoder_identification()` for the
  library default (`FPE+tonality=1+ath@96`, superseded literal retained verbatim in a doc comment) and
  `encoder_identification_opt_out()` for the pre-OD-38 label (`FPE`). The four library-default tests keep
  asserting an exact literal against the promoted default; the two CLI `--no-perceptual` tests assert the
  opt-out literal, so the historical label stays pinned instead of being absorbed into the new one.
- `encoder_identification_names_the_lane_actually_used` grew from two cases to **three** — FPE default, FPE
  opt-out, Q31 — each with its own exact expected label. Q31 passes the explicit opt-out because the library
  rejects an active perceptual set on the reference lane (that rejection is asserted separately in
  `convert/src/lib.rs`).
- `cli_no_tags_adts_is_a_noop` now has **two** arms: (1) CLI `--no-perceptual` against a library reference with
  the same explicit opt-out, and (2) CLI default against the library default, which must agree byte for byte
  now that both resolve to the promoted configuration. An added `assert_ne!` proves the two arms are genuinely
  different encodings, so neither equality is vacuous. The test is strictly stronger than before.
- The now-unused `convert_file_with_format_tags_and_cover_art_vbr_and_engine` import was dropped.

**Re-verification on this tree (macOS aarch64).**

| Check | Result |
|---|---|
| `cargo test --locked -p aac-convert --test metadata` | **23 passed, 0 failed, 1 ignored** |
| `cargo test --locked -p aac-convert` | **all 14 test binaries green, 0 failed** (111 + 1 + 15 + 64 + 29 + 30 + 34 + 7 + 0 + 16 + 1 + 23 + 6 + 0) |
| `cargo fmt --all -- --check` | unchanged from `main` (144 hunks, same 28 files) |
| `cargo clippy --locked --all-targets` | unchanged warning classes from `main` |

**Lesson recorded for the next increment:** a verification claim must be read from a *terminated* command, not
from a growing log file, and the summary must come from the process exit status (`rc`), not only from grepping
its output.
