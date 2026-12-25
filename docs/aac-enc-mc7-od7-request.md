# OD-MC-7 — Authorization Request: `element_instance_tag` Remediation

**Status: GRANTED 2026-12-25 — IMPLEMENTATION COMPLETE (bounded by this request; see [remediation evidence](evidence/mc7-element-instance-tag-remediation-2026-12-25.md))**

**Date:** 2026-12-25
**Request ID:** OD-MC-7
**Milestone:** MC.7 remediation of [Multichannel AAC Spec](aac-enc-multichannel-spec.md) (Rev 2), prompted by local FFmpeg 9.1 validation of the converter
**Baseline:** `main @ cb265ed` (`feat(aac-convert): multichannel library and CLI support (OD-AAC-CONVERT-MC-1)`)
**Prior authorization:** OD-MC-1 through OD-MC-6 granted and complete (MC.1–MC.6); OD-AAC-CONVERT-MC-1 granted and implemented.

---

## 1. Purpose

Request bounded owner authorization to implement the minimal encoder fix for a production multichannel bitstream defect found when running the existing ignored encoder/converter FFmpeg validation tests locally with FFmpeg 9.1.

## 2. Root Cause (established read-only)

- `rust/src/aac_enc/stream_driver.rs:4384` and `:4417` build both `ElementFrameInput` instances (probe and final write) with **`instance_tag: 0` for every element**.
- Upstream FDK (`git show 99356b5:cpp/libAACenc/src/channel_map.cpp:186-211`) assigns `elInfo->instanceTag = it_cnt[elType]++`: a separate 0-based counter per element type (SCE type 0, CPE type 1, LFE type 3), reset per frame.
- Correct per-layout tags:
  - Mono `[0]`; Stereo `[0]`; 3.0 `[0,0]`; 4.0 `[0,0,1]`; 5.0 `[0,0,1]`;
    5.1 `[0,0,1,0]`; 6.1 `[0,0,1,1,0]`; 7.1 and config-12 back alias `[0,0,1,2,0]`;
    config-14 top-front alias `[0,0,1,0,2]`.
- With all tags zero, FFmpeg 9.1's `decode_frame_ga` (`aacdec.c:2379-2387`) permits a second occurrence of `(type, tag)` only at debug level but fatally rejects the **third** (`che_presence[type][tag] > 1`, `AV_LOG_ERROR`, `AVERROR_INVALIDDATA`). 7.1 has three CPEs all tagged 0 → `channel element 1.0 duplicate`; 4.0/5.0/5.1/6.1 currently emit debug-only duplicate diagnostics but decode.
- Element ordering, ASC vectors, ADTS headers, and M4A wrapping are correct. Encoder-only FFmpeg tests reproduce the same failure without converter code.

## 3. Scope

### 3.1 In scope

1. **Production fix (`rust/src/aac_enc/stream_driver.rs` only):**
   - Compute per-element-type instance tags in element order (per-type counter starting at 0, reset for each frame's element list) and pass them to both the probe and final `ElementFrameInput` construction sites.
   - Keep changes minimal; no public API/signature or struct changes. Do not modify `frame.rs`, `channel_map.rs` public structs, `config.rs`, `encoder.rs`, `adts.rs`, rate control, psychoacoustics, FPE, or any other production file.
2. **Tests:**
   - Add an encoder unit test in `stream_driver.rs`'s `#[cfg(test)]` module pinning the tag sequence for all 10 `ChannelMode` entries and asserting every tag is in `0..16`.
   - Ensure the probe and final `ElementFrameInput` sites use the same computed tag values.
   - Allow a **test-only** correction in `rust/tests/multichannel_validation.rs` if an existing assertion prevents the local FFmpeg lane from running (specifically the `FIXTURE_FRAMES` unit mismatch in the raw-M4A frame-count assertion discovered while executing the lane). No production behavior changes there.
3. **Documentation/governance:**
   - Add this `docs/aac-enc-mc7-od7-request.md` grant record.
   - Add `docs/evidence/mc7-element-instance-tag-remediation-2026-12-25.md` with root cause, before/after evidence, tag matrix, byte-identity/diff evidence, all gate commands/results, and environment notes.
   - Update `docs/README.md` with OD-MC-7 and remediation evidence entries.
   - Update maintained converter documentation (`rust/convert/README.md`, and `rust/docs/*.md` only if containing the stale local-FFmpeg-broken/CI-only caveat) with an addendum pointer stating FFmpeg 9.1 validation passed locally after the fix.
   - Preserve historical evidence files verbatim; do not rewrite `docs/evidence/mc5-validation-2026-12-25.md` or `docs/evidence/aac-convert-multichannel-implementation-2026-12-25.md`.

### 3.2 Out of scope / explicit prohibitions

- No changes to `rust/convert/src/**`, converter CLI behavior, ADTS/M4A wrapping, or converter tests beyond the test-only assertion fix if required.
- No changes to manifests, lockfiles, `gui/**`, `tools/**`, `.github/workflows/**`, `CHANGELOG.md`, release notes, or version numbers.
- No historical evidence rewrites, history edits, commits, tags, pushes, publishes, or releases.
- No 7.1-only workaround: per-type tagging is required for all layouts and will change tag values (not lengths) in 4.0/5.0/5.1/6.1/7.1 and aliases 12/14.
- Do not alter environment/tooling installations; the owner has repaired local FFmpeg 9.1 separately.

## 4. Decisions

- **D1:** Implement per-type `element_instance_tag` counters in `stream_driver.rs`, mirroring upstream FDK `it_cnt[elType]++`; compute once in `frame_write_stage` and reuse for probe and final element inputs.
- **D2:** Keep `frame.rs` writer and public `ElementDesc` unchanged; no public API or struct-field additions.
- **D3:** Start counters at zero per frame; tags are unique within each element type per raw data block and fit 4 bits.
- **D4:** Mono/stereo/3.0 remain byte-identical; multichannel layouts with repeated element types get correct tag values only (frame/container lengths and rate-control decisions unchanged).
- **D5:** Decoder validation remains with FFmpeg 9.1 (`-strict strict` for spec-strict config 7 WAV-order behavior) and local CoreAudio; no reference-decoder claim.
- **D6:** Documentation/evidence follows the archive policy: new remediation report plus index pointer; historical reports remain untouched.

## 5. Allowed Files

- `rust/src/aac_enc/stream_driver.rs` (production fix + in-file unit test)
- `rust/tests/multichannel_validation.rs` (test-only frame-count assertion correction if required by the local FFmpeg lane)
- `docs/aac-enc-mc7-od7-request.md` (new)
- `docs/evidence/mc7-element-instance-tag-remediation-2026-12-25.md` (new)
- `docs/README.md` (index/status entries)
- `rust/convert/README.md` (and `rust/docs/*.md` only if containing the stale local-FFmpeg caveat)

No other files may be modified. If any production change outside `rust/src/aac_enc/stream_driver.rs` is required, stop and report.

## 6. Regression Gates

Run from `rust/` unless noted:

1. `cargo test --locked -p ferrite-aac --lib production_baseline` — expect 3 passed, 0 failed.
2. `cargo test --locked --test production_api` — expect 7 passed, 0 failed.
3. `cargo test --locked --test cbr` — expect 8 passed, 0 failed, 1 ignored.
4. `cargo test --locked --test multichannel_validation -- --ignored --nocapture` — expect 9 passed, 0 failed (4 CoreAudio + 5 FFmpeg; local FFmpeg 9.1 functional).
5. `cargo test --locked -p aac-convert --test independent_decode -- --ignored --nocapture` — expect 9 passed, 0 failed (all 8 layouts incl. 7.1 ADTS/M4A, channel order/LFE/metadata).
6. `cargo test --locked -p aac-convert --test resample` — expect 12 passed; hashes unchanged.
7. `cargo test --locked -p aac-convert` — expect 496 passed, 0 failed, 12 ignored (unchanged counts).
8. `bash ../.github/scripts/run-self-contained-lib-tests.sh -p ferrite-aac` — expect 803 passed (802 + new MC.7 unit test), 0 failed, 39 ignored.
9. `cargo test --locked -p ferrite-aac --lib` — all pass (expect 809 passed, 0 failed, 39 ignored).
10. From repo root: `cargo metadata --locked --manifest-path gui/src-tauri/Cargo.toml --format-version 1 >/dev/null` and `cargo test --locked --manifest-path gui/src-tauri/Cargo.toml --lib` — metadata OK, expect 19 passed.
11. From repo root: `bash rust/tools/check-licensing.sh` and `git diff --check` — clean/OK.
12. Confirm allowlist-only modified/untracked files and empty diff for the two historical evidence reports.

## 7. Acceptance Criteria

1. Per-element-type instance tags match upstream FDK expectations for all 10 modes; probe and final inputs share the same tag sequence.
2. All 10 modes pass a unit test pinning tag values and 0..16 range.
3. Local encoder/converter FFmpeg 9.1 validation passes for every layout/transport, including 7.1 ADTS/M4A channel order and LFE isolation.
4. Mono, stereo, and 3.0 outputs remain byte-identical (including converter M4A/ADTS hashes and resample GOLDENS).
5. Multichannel 4.0/5.0/5.1/6.1/7.1 and aliases change only the expected 4-bit tag fields; frame/container sizes remain unchanged.
6. All regression gates in §6 pass; no changes outside the allowlist; historical evidence untouched.
7. New OD request, remediation evidence report, `docs/README.md` entries, and converter doc addendum pointer are present.
8. No commit, tag, push, publish, changelog/release-note, or version change.

## 8. Stop Conditions

Stop and report if:
- Any production file outside `rust/src/aac_enc/stream_driver.rs` must be changed.
- Mono, stereo, or 3.0 output changes by any byte (including resample GOLDENS or baseline pins), or any existing mono/stereo/3.0 test expectation moves.
- Fixing 7.1 requires a change to converter source, public API shape, manifest/lockfile, GUI, tools, or workflow.
- A historical evidence file would need editing or a broader documentation rewrite is required.
- Owner authorization/scope is ambiguous or a gate cannot be run locally for environmental reasons.

## 9. Decision

**GRANTED 2026-12-25 as scoped** by the owner via decision card `od-mc-7-71-tags` (user reply: "I follow your recommendation"). Bounded by the scope, allowlist, regression gates, stop conditions, and no-commit/no-tag/no-publish constraint in this request.
