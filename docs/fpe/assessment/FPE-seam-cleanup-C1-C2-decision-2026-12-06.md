# OD-27 — FPE seam cleanup C1/C2 (owner disposition record)

**Artifact type:** owner disposition record + implementation record
**Status:** **OWNER DECIDED** (OD-27 granted 6 December 2026) — executed on `feat/fpe-seam-cleanup`, squashed to `b2e3579`, **merged by the owner** as `04b1200` (PR #58, 6 December 2026T19:24:27Z)
**Owner:** Jeroen Steenvoorde
**Decision date:** 6 December 2026
**Revision:** Rev 1
**Applicable baseline:** `main @ 5c94d3c` (the task's declared baseline); merged result `04b1200`
**Precedent:** recorded per the OD-4 precedent (explicit owner statement in the project conversation, written into a bounded repository record)

---

## 1. The decision

The owner **granted OD-27 on 6 December 2026 by explicit statement in the
project conversation**, in response to the implementing agent's own
recommendation after the stop-condition report of §4:

> "I follow your recommendations here"

The recommendation put to the owner was the **envelope-preserving** option: keep
the seam removal (C1/C2) and revert only the **pre-echo memory semantics** to
the stored `05` §7 image of the lane value, so that the derived `q31_tol`
envelope that M6 was accepted against stays valid. The alternative — keeping the
raw continuous pre-clamp value in the pre-echo history as the task brief
literally specified — was measured to **break** that envelope (§3).

OD-27 therefore disposes of two things at once:

1. **Authorizes** the residual movement of §4 (the R2.2 baseline-monitor
   observed values and the single `m4_4` Case C band-level assertion) to be
   re-recorded with old values retained verbatim.
2. **Ratifies** the C1 single-boundary quantization and the C2 persistent
   `FpePreEchoState`, including the representable-history resolution of §3.

It is a movement/disposition decision. It is not a listening result, closes no
gate, authorizes no release, and authorizes no further production change.

**Numbering.** The disposition was cited descriptively in the merged tree (the
monitor script's history block reads "owner disposition 6 December 2026 ... recorded
per the OD-4 precedent"), because the implementation PR was not a registration
vehicle. It is **numbered OD-27 here, at the point of repository registration**,
per the numbering rule recorded in [STATUS.md](../STATUS.md) on 2 December 2026
and via the retrospective-numbering ledger in that file. No OD number was
consumed between OD-26 and OD-27.

## 2. Exact scope

Production, `rust/src/aac_enc/fpe/{mod.rs, thresholds.rs, output.rs}` only.
`orchestrate.rs` was in the allowed scope and was not changed. **No Q31
production file was touched** (`psy.rs`, `thresholds.rs` above the `fpe/`
module, `sfb.rs`, `rate.rs`, `quant*.rs` all unchanged); ADR-0005 (Q31
representation lane) remains in force. Merged diff: **15 files, +657 / −325**.

| File | Lines touched | Change |
|---|---|---|
| `rust/src/aac_enc/fpe/thresholds.rs` | 389 | C1 single boundary in `advance_thresholds`; `apply_pcm_floor_f`/`FpePreEchoState::control` take `&mut [f64]`; `stored_image_f`; `preecho_control_f` deleted; `#[allow(dead_code)]` removed; `from_stored` test-gated; `new_from_stored_pcm` added |
| `rust/src/aac_enc/fpe/mod.rs` | 63 | `FpeChannel.preecho: FpePreEchoState`; lockstep Q31 `PreEchoState` shadow removed; `preecho_prev()` test readout |
| `rust/src/aac_enc/fpe/output.rs` | 15 | `assemble_channel(&FpePreEchoState, …)`; `nm1`/`m_nm1`/`calc_pre_echo` read from the holder |
| `rust/src/aac_enc/fpe/tests/*` (11 files) | 472 | call-site adaptation to the `&mut [f64]` signatures at **unchanged** pinned values, and three additive tests |
| `.github/scripts/ci-baseline-monitor.sh` | 43 | dated history block + four observed (left) values re-recorded (§4) |

### 2.1 What C2 removed

`FpeChannel.preecho` previously held the **Q31** `thresholds::PreEchoState`, and
`preecho_control_f` rebuilt a `FpePreEchoState` from it with
`FpePreEchoState::from_stored` (a per-call heap `Vec`), cloned the threshold lane
(`thr.to_vec()`), and advanced the Q31 holder **in lockstep on a discarded
snapshot**. All three are gone: the float holder is now the **only** pre-echo
state, advanced in place. `#[allow(dead_code)]` was removed from
`FpePreEchoState` because production now uses its full surface.

Because `FpeChannel::new(&[i32])` is called from `stream_driver.rs:1023`
(outside the allowed file scope), the constructor was kept as
`FpePreEchoState::new_from_stored_pcm(&[i32])` rather than changing the
`FpeChannel` signature tree-wide; it converts once at construction, not per call.

Preserved byte-for-byte in behaviour: **STOP-before / START-after**
`reset_for_transition(active)`, `set_enabled(true)`, the **LFE skip**, and the
window iteration order.

### 2.2 What C1 removed

Previously each of `init_threshold_f` → `clip_cap_f` → `spreading_max_f` →
`apply_pcm_floor_f` → `preecho_control_f` restarted from `i32` via
`*t as f64 / 2^31` and rounded back with `fraction_to_stored` — **four boundary
quantizations per window**. `advance_thresholds` now reads the stored lane once
into an `[f64; 64]` scratch, runs clip → spreading → floor → pre-echo
continuously in the f64 Q31-fraction domain, and writes **one**
`fraction_to_stored` per band at the end. `spread_energy` keeps its own single
`fraction_to_stored` boundary write, unchanged. The release-active guards are
intact: the `clip_cap_f` `mdct_scale` range assert and the `fraction_to_stored`
finite assert. The floor keeps exact integer `energy_shift` semantics and
`max(t_f / 16.0, p * floor_scale)`.

## 3. The numeric decision (the representable pre-echo history)

This is the substance of OD-27 and the reason the disposition was needed.

The brief asked `FpePreEchoState::control` to memorize the **pre-clamp `f64`
values** into `prev_f`. Implemented literally, the differential corpus audit
breached its derived envelope:

| Quantity | Raw continuous history (rejected) | Stored §7 image (adopted) |
|---|---|---|
| Corpus audit gate | `value=38 Ld=38` (38 bands over `q31_tol`) | `value=0 Ld=0` |
| Worst observed excursion | up to **518 stored LSB** | within the derived envelope |
| Moved tests | 16 | the 10 of §4 |

**Mechanism.** The pre-echo cap term is `cap_f = 2·prev_f·2^(−scaling)` and is
compared against `T_f·2^(−(scaling+1))`; on the `m_nm1` shift branch the
result is multiplied by `2^(scaling+1)`. The Q31 cap is built from a **truncated**
stored `prev`, so a `prev_f` that carries sub-LSB information the Q31 history
cannot represent is amplified by `2^(scaling+1)` across that branch — an
amplification, not a rounding difference.

**Resolution.** `prev_f` memorizes the stored `05` §7 image
`stored_image_f(v_f) = round(v_f·2^31)/2^31` (`thresholds.rs`). Every memorized
value is then exactly representable in the stored lane, so the cap comparison is
made at the precision M6 was accepted against and the M6 law is unchanged in
form. This is the **M6-accepted law with the seam removed**, not a new law.

**Isolation evidence.** The C1 change alone is clean: with only `control`
forced to memorize `fraction_to_stored(t)` — C1 fully in place — the audit gate
returned to `value=0 Ld=0` and the movement fell to the residual set of §4.
The breach was therefore attributable to C2-as-literally-specified, exactly as
recorded in the stop-condition report, and not to single-boundary quantization.

## 4. Stop-condition movements and their disposition

Every movement below was reported with old and new values **before** any pin,
tolerance, or table was edited, per the task's stop-condition discipline. No
test **pinned** value, tolerance, known-divergence table, CI skip rule, or gate
was rebaselined: the R2.2 assertions in `is_ms.rs` still pin their original
right-hand values and still fail, which is what the monitor classifies.

### 4.1 R2.2 baseline monitor — observed (left) values only

| Signature | Old observed | New observed | Pinned (right) |
|---|---|---|---|
| `agreeing frames` | 152 | **154** | 365 (unchanged) |
| `evidence population` (canonical) | 3159 | **3137** | 30 (unchanged) |
| `evidence population` (per-finding) | 3159 | **3137** | 30 (unchanged) |
| `evidence population` (stable identifiers) | 3159 | **3137** | 30 (unchanged) |
| `exactly one unsupported finding (F-01)` | 1342 | **1336** | 1 (unchanged) |
| `sine-stereo: FPE ADTS byte length` | 3217 | **3217** (unchanged) | 3147 (unchanged) |
| `g1_probe_corpus_aggregate` grouped-B count | 47 | 47 (unchanged) | 3 (unchanged) |

**Root cause.** One `fraction_to_stored` per band instead of one per stage moves
the stored threshold lane by one LSB on exactly the bands whose intermediate
rounding used to push them across the §7 boundary. That perturbation propagates
into downstream IS/MS near-boundary decisions and hence the R2.2 evidence
population — the same class of downstream movement recorded at M4.4, M5, M6 and
M7.1.

**Two pinned streams change content at identical length** (all 15 Q31
`q_len`/`q_hash` values are unchanged):

| Stream | Old FPE hash | New FPE hash |
|---|---|---|
| `sine-stereo-44100` | `0x55c7654f5f9f4446` | `0xbd60f32ca0fc7e46` |
| `probe-narrow-48k` | `0xa4fa76bf34bdb2e0` | `0xe16050cb221b0682` |

The other 13 streams are byte-identical and the observed `f_hash`
(`0xda6dff10b22d3949`) is unchanged, which is why the byte-length signature
needed no re-record. Old values are retained verbatim in the script's dated
history block ("Signature review, 6 December 2026 - C1 seam-cleanup downstream
movement"), per the PR #23 precedent.

### 4.2 `m4_4` §5.7 Case C (short, `active = 13`) — test-only re-record

| Band | Old FPE | New FPE | Q31 | Delta |
|---|---|---|---|---|
| 10 | 6 | **5** | 5 | **1 → 0** |
| 11 | 63 | 63 | 62 | 1 (unchanged) |

**Root cause.** Band 10's `+1` was itself an artefact of the intermediate
re-quantization: the post-spreading store rounded the lane to `st` with
`st mod 16 ≥ 8`, and the floor then rounded `st/16` **up**. With one boundary
per band the floor sees the continuous value, whose `/16` rounds to 5 — the same
stored value as the Q31 `>> 4`. Band 11 keeps the FPE-vs-Q31 discrimination
(63 vs 62) that Case C exists to prove, so the test still demonstrates the
documented round-to-nearest-vs-truncation law. Both old assertions are retained
verbatim in the doc comment.

### 4.3 Unmoved

All other pinned values in the 11 adapted test files, the 12-row corpus audit
(`energy=0 value=0 Ld=0 identity=0 unsupported=0`), `production_api` 6/6,
doctests 19/19, and `aac-convert` are unchanged. Nothing else moved.

## 5. Validation

Executed from `rust/` on the merged `main @ 04b1200` (Linux x86_64, Rust/Cargo
1.100.0 locally; CI pins 1.99.1).

| Check | Command | Result |
|---|---|---|
| Build | `cargo build --locked` | clean (one pre-existing manifest warning) |
| Build, no default features | `cargo build --locked --no-default-features` | clean |
| Tier-A | the unchanged 22-skip `ci.yml` self-contained block | **800 passed / 0 failed / 12 ignored / 22 filtered out** |
| Corpus audit gate | `fpe31r1_full_corpus_energy_audit` | `failures: energy=0 value=0 Ld=0 identity=0 unsupported=0` |
| R2.2 pins | `aac_enc::fpe::tests::is_ms::gate_tests` | 19 passed / 6 failed — the six expected R2.2 divergences at the §4.1 observed values (365/30/3147/1 pins unchanged) |
| Public API | `cargo test --locked --test production_api` | **6 / 6** |
| Doc tests | `cargo test --locked --doc` | **19 / 19** |
| Converter | `cargo test --locked -p aac-convert` | all green (34/7/16/22/6 + ignored arms) |
| Monitor | `bash .github/scripts/ci-baseline-monitor.sh` | **7/7 allowed classifications**, 0 unexpectedly passing, **exit 0** |
| Licensing | `bash rust/tools/check-licensing.sh` | OK (107 `rust/src` files) |
| Whitespace | `git diff --check` | clean |

CI on PR #58 (reviewed head `b2e3579`) was green on every gating check:
Tier-A **800/0/12/22**, baseline monitor 7/7, `aac-convert`, CodeQL, and the
separate `avx2-native-validation` workflow (AVX2 execute, debug-assert envelope,
release self-contained suite, monitor). `Clippy (informational, non-gating)` is
red from **two pre-existing** `clippy::absurd_extreme_comparisons` denials
(`m4_4_threshold_spreading.rs:637`, `m4_5_spread_energy.rs:392`); both are
present on the pre-change baseline and were not introduced or modified here.
Post-merge `main` CI (`04b1200`) reproduced the same results.

Two CodeQL `rust/hard-coded-cryptographic-value` critical alerts raised by the
first version of the additive tests were fixed by replacing pseudo-random-shaped
literals with deterministic linear/spike band patterns; CodeQL is green.

## 6. Allocation and timing measurement

`rust/examples/aac_bench_wav.rs`, interleaved paired mode
(`AAC_WAV_INTERLEAVE=1`, 3 paired repetitions, 2 warm-ups, `AAC_WAV_SKIP_PINS=1`),
baseline `5c94d3c` and merged `04b1200` measured back to back on the same host.
Allocation counts are deterministic across repetitions.

| Fixture | Allocs FPE before | Allocs FPE after | Allocs Q31 (unchanged) | FPE−Q31 gap before → after |
|---|---|---|---|---|
| `m7-music-stereo-48k` | 114 533 | 111 808 | 111 402 | +3 131 → +406 |
| `m7-speech-clean-stereo-48k` | 111 331 | 108 831 | 108 581 | +2 750 → +250 |
| `m7-speech-pauses-stereo-48k` | 110 635 | 108 221 | 107 994 | +2 641 → +227 |
| `m8-music-eroica-stereo-48k` | 107 246 | 105 335 | 105 330 | +1 916 → +5 |
| `m7-music-stereo-48k-x4` | 455 126 | 444 311 | 442 728 | +12 398 → +1 583 |
| **sum** | **898 871** | **878 506** | **876 035** | **+22 836 → +2 471 (−89.2 %)** |

This is the deterministic win: the per-call `Vec` rebuild, the `thr.to_vec()`
clone and the Q31 lockstep advance are gone, and FPE's allocation overhead over
Q31 falls from +2.6 % to +0.28 %.

**Timing is noise-dominated on this host** (5 vCPU, ±1.5 pp between runs). FPE
vs Q31 per-fixture medians of the 3 paired repetitions: before
−0.05 / −4.43 / −1.91 / −0.23 / **+1.71** %; after
−1.25 / −1.86 / −0.51 / −1.04 / **+1.27** %. The direction on the largest,
least noise-sensitive fixture (`m7-music-stereo-48k-x4`) moves by ≈0.4 pp, which
is the expected order for the removed allocation. **No recovery of the OD-10
+1.60 % encode-time overhead is claimed** — that figure was a median over 162
matched operating points on a different host, and the measurement here cannot
resolve it.

## 7. Authority boundary

- OD-27 authorizes the §4 re-records and ratifies the §3 numeric decision. It
  does not rebaseline any pinned (right) value, tolerance, gate, CI skip rule,
  quarantine, or classification. The 22-rule `ci.yml` skip block is
  byte-for-byte unchanged.
- It does **not** authorize a release, a version bump, a default change, or any
  change to M4.6/M7+ or the Tier-B work.
- It is **not** a listening result and makes **no perceptual claim**. The OD-11
  listening phase remains open with its key sealed; the deferred listening
  limitation carries unchanged.
- It closes **no gate**. G1/G2 remain BLOCKED/PARTIAL; the pre-existing
  `phase1i_multitone_f5_tier_b` x86_64 platform finding stands for owner triage.
- Q31 remains in the tree, fully functional, byte-identical, and the numerical
  reference; ADR-0005 remains in force.

## 8. Provenance

| Item | Value |
|---|---|
| Implementation branch / PR | `feat/fpe-seam-cleanup` / [PR #58](https://github.com/whepper/ferrite/pull/58) |
| Reviewed head (squashed) | `b2e3579ce8b8691482dfb4d3ac9c36ddd0983743` |
| Merge commit (squash on `main`) | `04b12003a072e796ff21c38db77d0ac70c4bd586` |
| Merge time | 6 December 2026T19:24:27Z |
| Task baseline | `main @ 5c94d3c` |
| Diff | 15 files, +657 / −325 |
| Files changed in production | `rust/src/aac_enc/fpe/{mod.rs, thresholds.rs, output.rs}` |
| Q31 production files changed | none |
