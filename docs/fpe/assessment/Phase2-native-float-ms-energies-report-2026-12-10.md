# Phase 2 — native float M/S energies: implementation report and pin-disposition request

**Date:** 2026-12-10
**Lifecycle:** **DRAFT FOR REVIEW — IMPLEMENTED ON BRANCH; NOT MERGED, NOT ACCEPTED. PINS NOT RE-RECORDED — OWNER DECISION REQUESTED (§7).**
**Baseline:** `main @ 251be60` (PR #94 merge; P2.1 `#79`, P2.1b `#93`, P3.2 `#94` all in).
**Branch:** `vibe/p2-ms-float-energies-cc8e26`.
**Scope:** production allowlist `rust/src/aac_enc/fpe/{energy,mod,orchestrate,output}.rs`; test-only
`rust/src/aac_enc/fpe/tests/{m7_1_ms_energies,m7_2_grouping,m8_numerical_safety,phase1_decoupling}.rs`;
one comment in `rust/src/aac_enc/stream_driver.rs`. **No Q31 production file, no `psy.rs`, no `quant.rs`,
no threshold/spread/tonality/ATH kernel, no tolerance widened without a measured value and a comment.**

---

## 1. Scope reconciliation (read this first)

The request named "P2.2–P2.4: native float M/S energies". Those labels do **not** mean M/S energies in the
ratified plan ([P2.0 decision record](Phase2-float-boundary-decision-2026-12-08.md) §9):

| Label | Ratified content | Output effect per §9 |
|---|---|---|
| P2.2 | Delete the representation lane (`maxScale`/`maxNrg`/`finalShift`/`shiftBits`) + float `mdct_scale` rule | changes |
| P2.3 | Float-native short-block grouping + Ld in `fpe/output.rs` | "none (pure refactor of P2.1 shapes)" |
| P2.4 | Optional float TNS autocorrelation | TNS decisions may flip; **explicitly deferred to its own sub-decision** by the owner's P2.1 ruling |

The M/S-energy placeholder the request describes is the **P2.3** item; the code said so itself
(`fpe/output.rs`: "P2.3 replaces them with the continuous float sums and float `log2`"). Issue #77 used a
different, one-shifted numbering (its P2.2 = "IS/MS/SCF/PE consume float", delivered as P2.1/P2.1b).

**Implemented: the P2.3 M/S-energy portion only.** The representation-lane deletion and the float TNS
autocorrelation are **not** implemented: the former is bitstream-normalizing by decision and the latter is
owner-deferred. A scope question was raised before coding and not answered; this report therefore records what
was done and what remains (§7).

## 2. What the placeholder was

Three integer round trips remained on the stereo M/S path although the kernel already computed `f64`:

1. `energy::calc_ms_energies_f_into` computed `mid_f`/`side_f` natively, then destroyed them with
   `fraction_to_stored` per band (`energy.rs:642-643` pre-change).
2. `orchestrate.rs` rebuilt the float lane from those ints as `f64::from(i32) / 2^31`.
3. `output::assemble_channel_f` took the grouped MS energies from `psy::group_short_channel`'s integer
   `nrgAddSaturate` regroup and its Ld from the integer `calc_ld_data` (fLog2 Taylor).

Note (3) was also an internal **inconsistency**: the *long*-block MS Ld has been native float
(`log2(E_f)/64`) since M7.1, so short blocks were the only frames still on the integer log law.

## 3. What changed

- **`energy.rs`** — `calc_ms_energies_f_into` now writes `mid_f`/`side_f` as `&mut Vec<f64>` (uncapped-then-
  `MAXVAL_F`-capped fraction energies). No `fraction_to_stored` inside the kernel; the Ld lanes are unchanged
  and are still `log2(E_f)/64` with the `≤ 0 → −1.0` sentinel.
- **`mod.rs`** — `FpeScratch::ms_mid`/`ms_side` become `ms_mid_f`/`ms_side_f: Vec<f64>`; the integer
  `ms_mid_lane`/`ms_side_lane` are **deleted**. The `ms_out_pool` / `recycle_ms()` pattern (PR #93) is
  preserved verbatim: the lane is still returned by value and refilled in place via `clear` + `extend_from_slice`.
- **`orchestrate.rs`** — the per-window loop copies the kernel's fraction energies verbatim
  (`extend_from_slice`, no `i32` image, no `/2^31` map); the short-frame integer-lane construction block is
  removed; `assemble_channel_f` receives the float lane.
- **`output.rs`** — new `regroup_ms_f`: the native-`f64` short-block regroup (same stride layout, same window
  sums, padding left at zero) with `log2(E)/64` and the `MAXVAL_F` per-slot cap. The shared integer regroup is
  still called for the energy/threshold/spread lanes (bit-identical), and its MS result is discarded, so the
  `ms` argument is now the zero placeholder documented on the field. Guards unchanged.
- **Tests** — kernel wrappers apply the §7 seam at the *test* boundary (`m7_1`, `m8`); `phase1_decoupling`'s
  dirty-buffer test uses ±∞ sentinels so full overwrite is still proven; `m7_2` moves the two MS assertions
  from "bit-identical to the integer regroup" to the **new float law plus a measured envelope**
  (`MS_LD_TOL_STORED = 4096`, measured max 3778 stored LSB). New guard:
  `m71_lane_is_native_float_not_a_stored_round_trip` fails if the per-band `fraction_to_stored` is ever
  reintroduced.

## 4. Q31 reference lane — untouched and verified

The Q31 arm is unchanged by construction (`psy.rs`, `q31.rs`, `energy.rs` Q31 kernels, `quant*.rs` untouched),
and verified with its assertions enabled:

- `r21b_p0b_byte_baseline_is_pinned` Q31 half: **15/15 fixtures identical in length *and* hash**.
- `production_baseline`: **2/2 pass** (`production_default_profile_vbr6_music_baseline_is_unchanged`,
  `production_f32_corpus_baseline_is_unchanged`) — the production default pins are Q31 outputs.

## 5. Measured FPE-arm movement (the reason §7 exists)

### 5.1 Encoder streams, `r21b_p0b_byte_baseline_is_pinned` (FPE half)

8 of 15 materials change; Q31 half unchanged on all 15.

| Material | FPE bytes (old → new) | FPE hash (old → new) |
|---|---|---|
| sine-stereo | 3217 → **3224** | `da6dff10b22d3949` → `bd983c7ff0443e74` |
| stepdown-stereo | 2250 → **2257** | `4b8d6aa4d77c4b4d` → `3c1457ac525e0582` |
| sine-stereo-44100 | 2071 → 2071 | `bd60f32ca0fc7e46` → `9a0fcbfbaa9cc3c4` |
| probe-panned-48k | 676 → **692** | `89eab96b15f67fa8` → `07d67a5259520100` |
| probe-outphase-48k | 689 → **702** | `35f06f433832478e` → `b18296290cd26878` |
| probe-centred-48k | 670 → **668** | `5446792d26631588` → `e6bba7035cd3e4ad` |
| probe-narrow-48k | 1340 → 1340 | `e16050cb221b0682` → `26cfb133dd24264a` |
| probe-panned-44100 | 757 → **779** | `013c31b9a8683c4b` → `89a493435320117f` |

Unchanged: onset-stereo, multitone-stereo, tonal-noise-stereo, quiet-sine-stereo, onset-stereo-44100,
silence-stereo, probe-quiet-48k.

### 5.2 R2.1-B gate aggregates

| Pin | Old (OD-31) | New |
|---|---|---|
| findings | 3137 | **3135** |
| review-gated (P/G/F) | 2866 | **2864** |
| evidence population | 3137 | **3135** |
| unsupported findings | 1336 | **1335** |
| agreeing frames | 154 | 154 |
| digest-difference frames | 148 | 148 |
| coding-difference frames | 223 | 223 |
| unsupported-domain frames | 197 | 197 |

The movement is a **−2 finding** population shift, entirely on the FPE side. The remaining pins in those six
tests (unique ids, colliding labels, canonical evidence digest, quiet-f16 rows, band<0 tail, no-trace rows)
must be re-derived in the re-record pass; the canonical evidence digest is additionally
**macOS-aarch64-gated** and cannot be re-produced in this Linux sandbox.

### 5.3 `aac-convert` CLI batch pins (3 tests)

| Test | Old | New |
|---|---|---|
| `cli_batch_reports_ok_lines_and_summary_with_exit_zero` | `(14 frames, 1839 bytes)` | `(14 frames, 1837 bytes)` |
| `cli_batch_verbose_reports_ignores_and_details` | 1839 | 1837 |
| `cli_batch_no_perceptual_reproduces_the_baseline` | 1884 | **1886** |

The third is the documented "historical `--no-perceptual` baseline" (still the FPE arm, perceptual models off),
so a re-record here touches a documented guarantee and belongs in the same owner decision as §5.1/§5.2.

### 5.4 What does *not* move

- **Allocations** (`AAC_WAV_REPS=7`, VBR-6, FPE, same environment, deterministic across reps): m7-music-stereo
  78 489 → **78 415**, speech-clean 75 443 → **75 383**, speech-pauses 74 852 → **74 798**, eroica 71 986 →
  **71 966**, x4 311 230 → **310 982** — i.e. **−0.04 … −0.16 per frame, no regression** vs PR #93 (its own
  −14…−17/frame repayment stands).
- **The P3.2 ATH+MS interaction** (the F4 anomaly of PR #94, stereo tonal 48 kHz VBR 2/4/6): mask population
  and byte counts are **byte-identical** to the recorded matrix — 2552→2943, 2702→3334, 2726→3691 and
  +11.92 / +9.29 / +5.50 %. The anomaly is therefore **not** a precision artifact of the M/S lane.

## 6. Verification run on this branch

| Check | Result |
|---|---|
| `cargo test -p ferrite-aac --lib aac_enc::fpe::` | 441 passed / **6 failed** (the six `r21b_p0b_*` gates — §7) / 11 ignored |
| `cargo test -p ferrite-aac --lib` | 844 passed / 17 failed / 13 ignored = baseline **850/11/13** + the same 6 gates |
| `cargo test -p aac-convert` | all green except `batch` 61/3 (§5.3) |
| `cargo fmt --check` | 0 diffs |
| `bash rust/tools/check-licensing.sh` | exit 0 (112 files carry the notice) |
| `git diff --check` | clean |
| `cargo clippy` | **not installed in this environment**; the CI Clippy job is the verification of record (same caveat as the OD-31 record) |

Baseline was measured in this same environment by stashing the branch, so the failure-set delta is exact.

## 7. Decision requested — pin re-record authorization

Re-recording is **withheld on purpose**. The six `r21b_p0b_*` gates are the OD-31 owner-decided "post-float
FPE baseline", and AGENTS.md requires a decision to re-record a governed pin; the `--no-perceptual` 1884-byte
figure is a documented guarantee. Both would be re-recorded in one step, with old values retained verbatim in
dated comments (OD-31/OD-33 precedent).

That decision is **materially different from the request's framing** ("if any FPE pin legitimately shifts…
prove `fail=0` within tolerance"): this increment is **bitstream-affecting on the FPE arm** for 8/15 materials
plus 3 CLI pins, not a tolerance-class drift. Per issue #77 §3.1 and P2.0 §9, an FPE bitstream divergence needs
an explicit owner decision with a declared acceptance envelope — and per acceptance criterion 3 of the same
record, an objective quality/bitrate envelope at matched operating points, which has **not** been measured here.

The options, as implemented vs. available:

- **A. Grant the re-record (recommended if the float law is wanted now).** One follow-up commit re-records
  §5.1–§5.3 (old values verbatim), registers the OD entry, and the §5.4 quality envelope is measured before the
  PR leaves draft. The canonical-evidence-digest pin must be re-derived on macOS by the release gate or CI.
- **B. Keep the grouped Ld on the integer `calc_ld_data` law** (energies still float). Measured: this restores
  4 of the 8 changed materials but **still moves 5 fixtures**, so it does not buy output neutrality — it only
  makes short blocks inconsistent with the long-block float Ld again. Not recommended.
- **C. Defer the whole increment** until the P2.2 divergence decision is taken as a package, keeping this
  branch as evidence.

## 8. Not done / explicitly out of scope

Representation-lane deletion (P2.2), float TNS autocorrelation (P2.4, owner-deferred), float PE/SCF/S2
conversion, `intensity_stereo`, any tolerance widening beyond the measured `MS_LD_TOL_STORED`, and any
production pin, CI, or `aac-convert` test change.
