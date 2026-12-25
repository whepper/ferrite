# Post-Release-Prep CI Remediation Evidence — MC.8 (PR #195)

**Status:** POST-RELEASE-PREP CI REMEDIATION EVIDENCE (implementation, test and release-doc corrections; no tag/publish)
**Date:** 2026-12-25
**Branch / PR:** `release/2.1.0`, PR #195
**Baseline:** `release/2.1.0 @ 16305548e619d5be55e3b01093d886a036d1053c` (`chore(release): format changed files and fix Clippy ratchet drift`)
**Scope:** MC.2-scope production fixes in `rust/src/aac_enc/{stream_driver,rate}.rs`; test expectation correction in `rust/tests/multichannel_reference_decode.rs`; this evidence record and release-doc/index pointers; plus an owner-approved CI policy follow-up in `.github/workflows/ci.yml` (§7). No manifests, lockfiles, version, GUI, or historical-evidence files were changed.

---

## 1. Summary

PR #195 surfaced two post-release-preparation defects on `release/2.1.0`:

1. **P0 product regression — `alloc_budget` failure:** MC.2's element-aware stream
   driver reintroduced per-frame heap allocations on `Encoder::push_into`, which
   must be allocation-free in steady state on both Q31 and FPE. Before the fix,
   `push_into` allocated **23.000/frame** versus `push` **26.000/frame**, against
   a `<= 0.05` ceiling. Fixed by replacing per-frame element/QC/write-stage `Vec`
   containers with fixed-size stack arrays and encoder-owned reusable pools. After
   the fix, `push_into` is **0.000/frame** on both engines and `push` is
   **3.000/frame** (only the legacy output `Vec`/per-frame byte vectors remain);
   FPE-vs-Q31 delta is **+0.000**. Outputs remain byte-identical.
2. **Reference decoder expectation — `aac-dec` 7.1:** the pinned FDK-lineage
   reference decoder decodes 7.1 (ADTS config 7) successfully but applies its
   default 6-channel PCM downmix before writing the WAV. The test expected 8
   decoded channels and failed on correct encoded output. Corrected the test to
   assert the pinned decoder's documented default-downmix behavior for config 7
   while retaining all existing identity/LFE assertions for configs 1–6; full
   8-channel 7.1 layout/LFE remains covered by FFmpeg 9.1 + CoreAudio tests.

No stop condition occurred; no production file outside the allowed MC.2 scope was
edited, and all historical evidence files remain verbatim.

---

## 2. Failure 1 — MC.2 per-frame allocation regression (`alloc_budget`)

### 2.1 Observed failure at baseline `1630554`

Command (from `rust/`):

```sh
cargo test --locked --test alloc_budget -- --nocapture
```

```text
per-frame allocations: Q31 26.000, FPE 26.000, delta +0.000 (Phase 2 ceiling +0.001/frame)
test fpe_float_s1_s2_seam_holds_the_per_frame_allocation_budget ... ok
reuse API per-frame allocations (Q31): push 26.000, push_into 23.000, saved 3.000/frame

thread 'reuse_into_path_allocates_less_per_frame_than_push' panicked at tests/alloc_budget.rs:225:9:
push_into steady state regressed above ~0 allocations/frame (Q31): push 26.000 vs push_into 23.000
```

The existing `push_into` zero-allocation gate requires `<= 0.05`
allocations/frame on both engines (`push` naturally adds three output-vector
allocations per frame). Pre-MC.2 behavior was 0.000 for `push_into`; MC.2's
element-aware driver had regressed it to 23.000.

### 2.2 Root cause

`rust/src/aac_enc/stream_driver.rs` (MC.2 element orchestration) and
`rust/src/aac_enc/rate.rs` (MC.2 `qc_main_frame_multi`/multi-element driver)
constructed fresh heap containers on every frame even in steady state:

- **Frontend / frame orchestration (`stream_driver.rs`):** per-frame
  `Vec<ElementFrontend>` containers (frontend and step-frame), a
  `Vec<ElementFrontend>` `FrontendOut::rest`, `Vec<ElementMsState>` and three
  per-element scalar `Vec`s (`static_bits_each`, `pe_each`, `max_commons`), plus
  an MS-mask `Vec` taken from a single slot and not returned for reuse.
- **QC staging (`stream_driver.rs`):** `Vec<Vec<QcChannelInput>>` and
  `Vec<QcElementInput>` built per frame for the element-aware QC call.
- **Frame write (`stream_driver.rs`):** `Vec<[TnsChannel; 2]>` `tns_cleared`,
  nested `Vec<Vec<ChannelFrameInput>>`, and `Vec<ElementFrameInput>` built per
  frame.
- **Multi-element QC driver (`rate.rs`):** per-call `relative_bits`,
  `bit_res_level_els`, `max_bit_res_bits_els`, `el_granted_init`,
  `granted_pe_els`, `granted_pe_corr_els`, `states`, `seeds` and
  `element_outputs` vectors; additionally, per-element inner buffers for
  multiple elements reused only the first/previous element's single pool slots,
  so elements 1+ reallocated gains/quants/maxes/sections/passes/state buffers on
  every frame.

### 2.3 Fix (behavior-preserving, MC.2 scope only)

Production edits were limited to `rust/src/aac_enc/stream_driver.rs` and
`rust/src/aac_enc/rate.rs`:

- Replaced the per-frame element/front-end/scalar containers with fixed-size
  arrays bounded by `MAX_ELEMENTS_PER_FRAME` (5) / `MAX_QC_ELEMENTS` (8):
  `FrontendOut::rest` and `element_fronts` (`[Option<ElementFrontend>; 5]`),
  `ms_states` (`[ElementMsState; 5]`), per-element `i32`/`usize` arrays,
  `per_el_channels`/`element_inputs` in the QC staging, and
  `tns_cleared`/`per_el_ch_inputs`/`elements_input` in the frame-write stage.
  Unused array rows duplicate row 0 and are never passed to writers or QC.
- Added per-element MS-mask buffers (`FrameScratch::ms_mask_pool[5]`) recycled
  after each frame (including the QC-error path).
- Added encoder-owned `QcMultiScratch` (stored in `FrameScratch`) with reusable
  outer `states_pool`/`element_outputs_pool` and per-element pools for
  gains/quants/maxes/max-SFB/sections/outer section rows/inner section rows/
  dynamic bit counts/ch-ok/recalc/passes. Element 0 continues using the existing
  `QcState` pools; elements `1..` use the per-element slots in `QcMultiScratch`.
- `recycle_qc_outputs` now recycles each element by index and returns the outer
  element-output `Vec` to its pool; the QC call signature carries only a
  `&mut QcMultiScratch` (internal `pub(crate)` module; no public API change).
- Added no dependencies, no public API/signature changes, and no behavior
  changes. Formatting and Clippy ratchet checks remain at baseline (112 fmt
  hunks, 80 ferrite-aac / 4 aac-convert lib warnings; `check-ratchet.sh` exit 0).

### 2.4 Allocation results after fix

```sh
cargo test --locked --test alloc_budget -- --nocapture
```

```text
running 2 tests
per-frame allocations: Q31 3.000, FPE 3.000, delta +0.000 (Phase 2 ceiling +0.001/frame)
test fpe_float_s1_s2_seam_holds_the_per_frame_allocation_budget ... ok
reuse API per-frame allocations (Q31): push 3.000, push_into 0.000, saved 3.000/frame
reuse API per-frame allocations (Fpe): push 3.000, push_into 0.000, saved 3.000/frame
test reuse_into_path_allocates_less_per_frame_than_push ... ok

test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.25s
```

### 2.5 Byte-identity evidence

- Golden/baseline gates all pass unchanged: `production_baseline` **3/0**,
  `production_api` **7/0**, `cbr` **8/0/1**, `aac-convert --test resample`
  **12/12** including `zero_touch_goldens_match_origin_main` (GOLDENS unchanged).
- Explicit baseline-vs-current converter output comparison: built the baseline
  `aac-convert` from `1630554` in an isolated temp directory
  (`git archive 1630554 rust` + `cargo build --locked -p aac-convert` with a
  separate `CARGO_TARGET_DIR`), then converted identical deterministic 48 kHz
  16-bit WAV fixtures (24,000 frames, distinct per-channel tones) for all
  8 layouts × both engines × M4A plus ADTS configs 1–7 (7.1 config 7 included;
  6.1/7-channel is M4A-only), comparing SHA-256 of the baseline and current
  outputs. **30/30 output pairs matched byte-for-byte.**
  Full matrix is recorded in §6.
- `cargo fmt --all -- --check` changed-file drift unchanged; `check-ratchet.sh`
  PASS.

---

## 3. Failure 2 — FDK reference decoder 7.1 default downmix expectation

### 3.1 Observed CI failure

CI `decode-validation` / `Run multichannel reference decoder validation`:

```text
reference-adts-7.1-fpe: decoded channels: left: 6 right: 8
reference-adts-lfe-7.1-fpe: decoded channels: left: 6 right: 8
```

All other layouts/engines passed (mono, stereo, 3.0, 4.0, 5.0, 5.1 identity and
5.1 LFE isolation).

### 3.2 Root cause (verified against pinned source)

- The reference decoder is upstream FDK-AAC `aac-dec` built from pinned
  revision `da00af1ca9624a213fb53c9ac52f6fec55e9b2af`; it is trusted/pinned and
  was not modified.
- FDK PCM downmix `pcmDmx_Reset` defaults `numOutChannelsMax = 6`
  (`cpp/libAACdec/src/pcmdmx_lib.cpp`), and `aac-dec.c` never sets
  `AAC_PCM_MAX_OUTPUT_CHANNELS`.
- For a valid 7.1 (config 7) ADTS stream the decoder therefore decodes all AAC
  channel elements successfully, but its default PCM configuration writes a
  **6-channel** WAV (default 7.1→5.1 downmix), not 8 channels. FFmpeg 9.1
  (`-strict strict`) and macOS CoreAudio validate the full 8-channel 7.1 layout,
  channel order and LFE locally and in CI.

### 3.3 Test correction and coverage split

`rust/tests/multichannel_reference_decode.rs` changes (only this test file; no
`mc5_common` helper change was required):

- **ADTS configs 1–6 (mono, stereo, 3.0, 4.0, 5.0, 5.1) × both engines:** all
  existing assertions retained unchanged — sample rate 48,000, decoded channel
  count, decoded length within the existing ±4-frame tolerance, WAV-order
  identity channel order, and 5.1 LFE isolation/leak checks.
- **ADTS config 7 (7.1) × both engines:** new helper
  `assert_reference_7_1_fdk_default_downmix`:
  - requires successful `aac-dec` exit and empty stderr (already enforced by
    `decode_adts_aac_dec`),
  - asserts sample rate 48,000,
  - asserts decoded channels == **6** (pinned FDK `aac-dec` default PCM
    downmix; constant `FDK_AAC_DEC_DEFAULT_MAX_OUTPUT_CHANNELS = 6`),
  - checks decoded length with 6 channels under the existing ±4-frame
    tolerance,
  - checks non-silence sanity: interior-window RMS > 50 on each of the 6
    decoded output channels,
  - intentionally does **not** assert 8-channel identity or LFE isolation.
  - prints `MC5_DECODE ... decoded_channels=6 (fdk default downmix)` in the
    channel-order test and `MC5_LFE ... decoded_channels=6 (fdk default
    downmix)` in the LFE-fixture test.
- Comments cite `pcmDmx_Reset` / `numOutChannelsMax = 6`,
  `AAC_PCM_MAX_OUTPUT_CHANNELS`, and the full 8-channel coverage split:
  FFmpeg 9.1 + CoreAudio in `rust/tests/multichannel_validation.rs` and converter
  `rust/convert/tests/independent_decode.rs`.
- Keeps `#[ignore]` + `AAC_DEC_BIN` fail-loudly convention. No workflow or CI
  configuration change.

Local verification limitation: the reference `aac-dec` binary (`AAC_DEC_BIN`)
is unavailable locally, so the corrected test was compiled locally
(`cargo test --locked --test multichannel_reference_decode` → 0 passed, 0
failed, 2 ignored); its assertions were reviewed against the verified pinned
source behavior. Full 8-channel 7.1 channel-order and LFE coverage was re-run
locally through the available independent decoders (see §4).

---

## 4. Verification gates

All run from `rust/` unless noted; final results at this worktree:

| Command | Result |
|---|---|
| `cargo test --locked --test alloc_budget -- --nocapture` | **2 passed / 0 failed**; Q31/FPE `push_into 0.000`, `push 3.000`; FPE-Q31 delta `+0.000` |
| `cargo test --locked --test stress_api` | **1 passed / 0 failed** |
| `cargo test --locked --test adts_crc` | **4 passed / 0 failed** |
| `cargo test --locked --doc` | **16 passed / 0 failed** |
| `cargo test --locked --test production_api` | **7 passed / 0 failed** |
| `cargo test --locked --test cbr` | **8 passed / 0 failed / 1 ignored** |
| `cargo test --locked -p ferrite-aac --lib production_baseline` | **3 passed / 0 failed** |
| `cargo test --locked -p ferrite-aac --lib` | **809 passed / 0 failed / 39 ignored** |
| `bash ../.github/scripts/run-self-contained-lib-tests.sh -p ferrite-aac` | **803 passed / 0 failed / 39 ignored** (6 filtered) |
| `cargo test --locked -p aac-convert` | **496 passed / 0 failed / 12 ignored** |
| `cargo test --locked -p aac-convert --test resample` | **12 passed / 0 failed**; `zero_touch_goldens_match_origin_main ... ok` |
| `cargo test --locked --test multichannel_validation -- --ignored --nocapture` | **9 passed / 0 failed** (FFmpeg 9.1 + CoreAudio, all layouts/engines) |
| `cargo test --locked -p aac-convert --test independent_decode -- --ignored --nocapture` | **9 passed / 0 failed** (FFmpeg 9.1 + CoreAudio, all 8 layouts incl. 7.1 ADTS/M4A) |
| `cargo test --locked --test multichannel_reference_decode` | **0 passed / 0 failed / 2 ignored** (compiles; requires `AAC_DEC_BIN`) |
| `cargo build --locked` | exit 0 |
| `cargo build --locked --no-default-features` | exit 0 |
| `cargo check --locked --target wasm32-unknown-unknown --lib` | exit 0 |
| `bash .github/scripts/check-ratchet.sh` (repo root) | **PASS**; fmt 112 hunks (baseline 112), Clippy 80 ferrite-aac / 4 aac-convert (baselines 80 / 4) |
| `cargo metadata --locked --manifest-path gui/src-tauri/Cargo.toml --format-version 1` (repo root) | exit 0 |
| `cargo test --locked --manifest-path gui/src-tauri/Cargo.toml --lib` (repo root) | **19 passed / 0 failed** |
| `bash rust/tools/check-licensing.sh` (repo root) | encoder licensing OK; converter licensing OK |
| `git diff --check` | clean (exit 0) |
| `git diff --exit-code -- docs/evidence/mc5-validation-2026-12-25.md docs/evidence/aac-convert-multichannel-implementation-2026-12-25.md docs/evidence/mc7-element-instance-tag-remediation-2026-12-25.md` | exit 0 (historical evidence verbatim) |

Environment: macOS arm64, Rust 1.99.1 (`rust-toolchain.toml`), local FFmpeg
9.1, macOS CoreAudio 27.0.1. Reference `aac-dec` (`AAC_DEC_BIN`, pinned
`da00af1ca9624a213fb53c9ac52f6fec55e9b2af`) remains CI-only/unavailable locally.

---

## 5. Files changed and preservation

- **Production:** `rust/src/aac_enc/stream_driver.rs`,
  `rust/src/aac_enc/rate.rs` (MC.2 scope only).
- **Tests:** `rust/tests/multichannel_reference_decode.rs`.
- **Documentation/governance:** this file, `docs/README.md`, `CHANGELOG.md`,
  `rust/docs/releases/v2.1.0.md`, `docs/aac-enc-multichannel-spec.md` status
  pointer.
- **Preserved verbatim:** `docs/evidence/mc5-validation-2026-12-25.md`,
  `docs/evidence/aac-convert-multichannel-implementation-2026-12-25.md`,
  `docs/evidence/mc7-element-instance-tag-remediation-2026-12-25.md`, existing
  M4A/ADTS GOLDENS and MC.7 tag tests. No manifests, lockfiles, versions,
  GUI, release/tag, or public API changes in the remediation fix
  (`1630554..56e1d35`); the separate owner-approved CI policy follow-up is
  recorded in §7.

---

## 6. Appendix — baseline `1630554` vs current converter SHA-256 matrix

Fixtures: 48 kHz, 16-bit interleaved WAV, 24,000 frames; channel `c` at layout
channel count `ch` has tones at `350 + 170*c + 23*ch` Hz plus a 2× harmonic.
Command shape per case (baseline binary built from `1630554` archive in temp):

```sh
<base-or-current>/aac-convert --format {m4a|adts} --engine {fpe|q31} in<ch>.wav out.<fmt>
shasum -a 256 <base-out> <curr-out>
```

All 30 output pairs matched; the combined SHA-256 is identical on both sides:

```text
1ch  fpe  m4a   065ff42267a8e63d4532646c411c83e3b7e1d20d54164f82069ff78fdff05f73
1ch  fpe  adts  427f1478f40431e5e803e2ae35e7221d6b60a762babe64c8d7d1710de8791058
1ch  q31  m4a   ad4973508a21c43553f8aeafb6bcfc128a6f5d6195e8cd0bc6f41073c81164c4
1ch  q31  adts  6e1a61597d56e569e9d0cf0770c3754010b9cc696c680b6dd67ca098d937368c
2ch  fpe  m4a   08c33048559eb0a981adb2763198837a33097bf2d6cfab36a1ad654032b7c32f
2ch  fpe  adts  c15a7533e5ea28eb29b9672ad837c366f9556fccf84220e9946760f4355ba862
2ch  q31  m4a   d445941709aca8444608c5e9c7e13fad07bf6e78fecc2eb913d2e2b16ee2beb7
2ch  q31  adts  a06e1c27432e704ac9544b36c7bdd37a8ff59bf98a3b934a34920a7c73f5a43e
3ch  fpe  m4a   7eceffa4c0d6721338d97511b6ea153255df8cf5516d7c192b0d8d634780aaa8
3ch  fpe  adts  3bbfea5e3f0a348807e01d964213681f6b3c0a0236758e08140b2bfbd980cb4c
3ch  q31  m4a   f0401ee5da771424bfe9a0c388dc9c5443561615d04a5149debcc8f39aa1651e
3ch  q31  adts  fccccb74da958f51be44110d9927847e4dfdc5d3962134538beb7fb4f7b79bd2
4ch  fpe  m4a   2bceec576f62f701470127faacbecf24ead3c48f0f07469dc0dc3616147afc23
4ch  fpe  adts  997832569046fb9e7090a7be46a6e26dd75866aada5bb6250d15f3c11a264164
4ch  q31  m4a   84b8a8826b7a37d5387e4c591f8d924ec1491ea135db9549298c39452f6b3320
4ch  q31  adts  37c3118f1c94e0d888b5bdc5bb7eb039a40bcd72145cfa4804c5a3829d36ca36
5ch  fpe  m4a   c20dd4fce5d66b4f57f23c97d19289fd0f3f2d7ef6dbe6a05937301d7dd56893
5ch  fpe  adts  64e9f50063f9ab3a41a6a5f1d53fea0b77c46861b45b079fbf37b3b5837d2d94
5ch  q31  m4a   5ece89665b9ad0da6408e90a356c4be8661d9dc481518e6204d001c8368d1938
5ch  q31  adts  2f3b30381da7e6809637e595086e91f815724aeda4949dcde40d4830189f2b89
6ch  fpe  m4a   00ade0de776af7890c637e7f65c17d354f5f20e23a51e1d391c2b2ba60f7eb9f
6ch  fpe  adts  251852a53d993d75c2bc0bbbcdd279430569bfae63c75755657b4c4b7d8f79a7
6ch  q31  m4a   8d693e7907e4857688f262ab26540663fbda639ed968eacd46880f9c64c4630a
6ch  q31  adts  44e8d5e90453594330747ca37dd37fc3a7f1b4a652ed9846aba5c8f52caf1a74
7ch  fpe  m4a   b0b95362bad16015c387f51793c8d844995127a5a7be482289cbb018980fa796
7ch  q31  m4a   824c74be2ff95584d2c3afd896e97699f18a88bd53a090469f80eee989b1a85d
8ch  fpe  m4a   04e5b739e44dead1dc8a23e31b677f2b591934e7c4fb58058bb6070dcee86808
8ch  fpe  adts  a50fc965502911b710946f98cdfade5413fca06ad98d2fcd32ae7931b678a9d6
8ch  q31  m4a   a7e8bc2587338562d01ee6d9475adad6f7ef9c71dff9b871318b2c72dad0aaa1
8ch  q31  adts  2a402dcef97a758fb90aeda3cf4921dc8e4911873bb04fe88b7ef99a6f6cceb1
```

Note: 7-channel input is 6.1 (ADTS channel configuration 11), which is M4A-only
by encoder decision D2; its ADTS rejection behavior is unchanged and tested by the
converter suite. Baseline/current binaries were built with Cargo locked from the
respective source trees; no repository source or workflow was modified in the
baseline build temp directory.

---

## 7. Follow-up CI policy change — macOS reference-platform job and tag-push publication

**Owner decision (2026-12-26, decision card `ci-macos-reference-platform`, option 1):** keep the macOS `Reference-platform hashes and NEON suite (macOS arm64)` job in PR/main CI, but do not let a queued macOS runner block crates.io publication.

On PR #195's run for `56e1d35`, every Linux job passed (including `alloc_budget` and the corrected reference `aac-dec` test), while the `macos-15` job stayed queued with no runner assigned; the earlier attempt on `1630554` never started either. The same job passed for 2.0.3 after a ~10-minute queue on this public repository.

**Change:** `.github/workflows/ci.yml` job `reference-platform-baselines` now has:

```yaml
if: ${{ github.event_name != 'push' || !startsWith(github.ref, 'refs/tags/') }}
```

`publish.yml` runs this reusable workflow on a tag push (`refs/tags/v2.1.0`), so the macOS job is skipped there; pull-request and `main`-push runs still execute it unchanged. No other workflow/job logic, check names required by the `main` ruleset, or product code changed. All Linux publication validation jobs still run for tag pushes.
