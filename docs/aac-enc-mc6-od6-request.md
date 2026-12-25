# OD-MC-6 — Authorization Request: Documentation and Release

**Status: GRANTED 2026-12-25 — IMPLEMENTATION AUTHORIZED (bounded by this request)**

**Date:** 2026-12-25
**Request ID:** OD-MC-6
**Milestone:** MC.6 of [Multichannel AAC Spec](aac-enc-multichannel-spec.md) (Rev 2)
**Baseline:** `main @ a312971` (MC.5 committed)
**Prior authorization:** OD-MC-1 through OD-MC-5 granted and complete (MC.1–MC.5)

---

## 1. Purpose

Request bounded owner authorization to implement **MC.6**: document the multichannel encoder library, record the release changelog entry, and prepare the minor release version bump (2.0.3 → 2.1.0, backward compatible). This is documentation/release preparation only — no encoder behavior, bitstream output, or converter feature changes.

## 2. Scope

### 2.1 In scope

**A. Integration documentation (`rust/docs/encoder-integration.md`)**
- Replace the mono/stereo-only supported matrix with the multichannel matrix:
  - Channels: 1–8 interleaved (Mono, Stereo, 3.0, 4.0, 5.0, 5.1, 6.1, 7.1) via the public `Encoder` API; layout selected by channel count (`ChannelMode::from_channel_count`).
  - Sample rates: 44.1/48 kHz unchanged.
  - Transport: ADTS (optional CRC) for channel configurations 1–7; Raw (+`audio_specific_config()`) for all reachable layouts including 6.1 (configuration 11). 6.1 + ADTS is rejected by `Encoder::new` per D2.
  - Input channel order: WAV channel order (D3), FDK `mapCfg` applied internally; encoder does not resample/downmix/remap.
  - Note the two additional 8-channel variants (7.1-rear config 12, 7.1-top-front config 14) remain crate-internal and are not selectable via the channel-count public API.
  - Update related scope/error sections (`UnsupportedConfiguration` no longer "one of the four production cells"; update wording, keep error table accurate; `audio_specific_config()` supports all reachable layouts).
  - Keep VBR/CBR, streaming, finalization, memory, and error guidance valid; note CBR semantics are unchanged for existing mono/stereo and apply per effective channel for multichannel.
- Update the dependency snippet and "current release line" to 2.1.0 / 2.1.x.

**B. Root documentation (`README.md`, and encoder-scope docs as needed)**
- Update the root `README.md` supported format table and AAC-LC encoder bullets to reflect multichannel library support (1–8 channels, up to 7.1; ADTS configs 1–7, Raw all incl. 6.1), while **clearly stating `aac-convert` CLI/GUI remains mono/stereo** (multichannel is `ferrite-aac` library only; converter is out of scope).
- Update the "no downmix/channel layout change" paragraph to distinguish library multichannel support from the converter's mono/stereo-only conversion scope.
- Update current-release references (`released with Ferrite 2.0.3`, example `Ferrite 2.0.3 (FPE)`, dependency snippet `ferrite-aac = "2.0.3"`) to 2.1.0 where they describe the current release; preserve historical references (e.g. SQAM evidence measured at 2.0.3, old release notes) unchanged.
- Update other encoder-scope docs that incorrectly claim mono/stereo-only: `rust/docs/encoder-pipeline.md` (diagram/scope lines), `rust/docs/vbr-profiles.md` (nominal bitrate/effective-channel note if it states mono/stereo only), `rust/src/lib.rs` crate-level docs (doc comment only). Converter-only docs (`rust/docs/user-manual.md`, `rust/convert/README.md`) stay accurate as-is for the mono/stereo converter; no converter feature change.
- API documentation: `rust/src/aac_enc/encoder.rs` and `config.rs` rustdoc were updated in MC.4 — review for consistency, fix only doc text if needed (no behavior changes).

**C. Changelog and release notes**
- Add `## [2.1.0] - 2026-12-25` entry at the top of `CHANGELOG.md` summarizing the multichannel encoder library (MC.0–MC.5): supported layouts 1–8 ch across 44.1/48 kHz on both Q31/FPE engines; ADTS configs 1–7 and Raw all layouts incl. 6.1 (D2); WAV order with FDK `mapCfg`; public API 1–8 channels; mono/stereo output byte-identical; validation evidence/report link; explicit note that `aac-convert`/GUI remain mono/stereo and no production binary distribution is advertised.
- Add `rust/docs/releases/v2.1.0.md` following the established release-notes pattern (source-only release preparation, no tag/publish performed by this change, FDK-AAC licensing/patent caveats, summary bullets, Output compatibility section: minor backward-compatible release; mono/stereo bitstream unchanged; public API adds multichannel acceptance; no CLI flag changes).

**D. Version bump (minor, backward compatible)**
- `rust/Cargo.toml`: `ferrite-aac` version `2.0.3` → `2.1.0`.
- `rust/convert/Cargo.toml`: `aac-convert` version `2.0.3` → `2.1.0` (versioned together on the release train per `CHANGELOG.md`), keeping its dependency path on the workspace encoder.
- `rust/Cargo.lock`: update workspace package versions (`ferrite-aac`, `aac-convert`) consistently; no unrelated dependency changes.
- Verify `cargo package --locked -p ferrite-aac --list` (crate contents/license files intact) and workspace builds/tests with the bumped versions.
- Do **not** create a tag, push, publish to crates.io, or create a GitHub release.

### 2.2 Out of scope / stop conditions

- No production code/behavior changes (including `rust/src/aac_enc/**` code; only doc comments allowed in `rust/src/lib.rs` and other doc-only edits listed above)
- Adding multichannel support to `aac-convert`, GUI, or CLI flags (remains mono/stereo; future separate decision)
- Changing encoder output bytes, public API shape, error variants, or defaults
- Release tagging, crates.io publish, GitHub release, or binary distribution
- Changing FDK-AAC license files/NOTICE/attribution text (must remain intact per AGENTS.md)
- Files outside the allowlist (stop and report)

## 3. Allowed Files

- `CHANGELOG.md`
- `README.md`
- `rust/docs/encoder-integration.md`
- `rust/docs/encoder-pipeline.md`
- `rust/docs/vbr-profiles.md`
- `rust/docs/releases/v2.1.0.md` (new)
- `rust/src/lib.rs` (doc comment only)
- `rust/src/aac_enc/encoder.rs` and `rust/src/aac_enc/config.rs` (rustdoc comments only, if consistency fixes needed)
- `rust/README.md` (only if scope wording needs updating)
- `rust/Cargo.toml`, `rust/convert/Cargo.toml`, `rust/Cargo.lock` (version bump only)

**Allowlist amendment 2026-12-25 (owner-approved):** add the following for release-consistency of the 2.1.0 bump:
- `rust/convert/tests/resample.rs` — version-string-only re-record of the 4 M4A golden hashes (retain 2.0.3 hashes verbatim per precedent; ADTS goldens unchanged; test-only)
- `gui/src-tauri/Cargo.lock` — sync `aac-convert`/`ferrite-aac` version entries to 2.1.0 (lockfile only)
- `rust/docs/user-manual.md`, `rust/convert/README.md`, `rust/docs/default-engine.md` — update remaining current-version 2.0.3 references to 2.1.0
- `rust/docs/releases/v2.1.0.md` — update verification paragraph after golden re-record

Lead will update `docs/aac-enc-multichannel-spec.md` and `docs/README.md` milestone/status entries after verification. No other files may be modified.

## 4. Suggested Work Packages

1. **WP1** — supported matrices and user/API docs (`encoder-integration.md`, `README.md`, `encoder-pipeline.md`, `vbr-profiles.md`, `lib.rs`/rustdoc checks)
2. **WP2** — changelog entry + `rust/docs/releases/v2.1.0.md`
3. **WP3** — version bump in manifests + lockfile
4. **WP4** — validation gates and version-consistency grep

## 5. Regression Gates

Run from `rust/` unless noted:

1. `bash ../.github/scripts/run-self-contained-lib-tests.sh -p ferrite-aac` (expect 802 passed / 0 failed / 39 ignored; unchanged)
2. `cargo test --locked -p ferrite-aac --lib production_baseline` (3/3)
3. `cargo test --locked --test production_api` (7/0)
4. `cargo test --locked --test cbr` (8 passed / 0 failed / 1 ignored)
5. `cargo test --locked --doc -p ferrite-aac` (doc tests pass)
6. `cargo package --locked -p ferrite-aac --list` (verify package contents/license files; use `--allow-dirty` only if required by dirty tree, and report)
7. From repo root: `bash rust/tools/check-licensing.sh` and `git diff --check`
8. Version-consistency check: `Cargo.toml`/`convert/Cargo.toml`/`Cargo.lock`/README/encoder-integration/release notes all show 2.1.0 for current versions; no unintended `2.0.3` current-version references remain

## 6. Acceptance Criteria

1. `encoder-integration.md` accurately documents multichannel matrix (channels, transports, D2 6.1 Raw-only, WAV order/mapCfg, 8-channel aliases internal) and current 2.1.x release line
2. Root README distinguishes multichannel `ferrite-aac` library support from mono/stereo-only `aac-convert`; current-version references updated where appropriate; history preserved
3. API/crate docs updated consistently; no production behavior changes
4. `CHANGELOG.md` has `[2.1.0] - 2026-12-25` entry and `rust/docs/releases/v2.1.0.md` follows release-notes pattern (source-only prep, no tag/publish, licensing caveats, compatibility notes)
5. Both crate versions and `Cargo.lock` bumped to 2.1.0; package listing verifies license/NOTICE inclusion
6. All gates pass; mono/stereo output byte-identical; licensing/diff checks clean
7. No files outside allowlist modified

## 7. Subagent Execution

If authorized, implementation will be delegated to an agreed subagent model (`opencode-go/deepseek-v4.1-flash` or `opencode-go/muse-ember-1.1`) with the scope, allowlist, stop conditions, and no-commit-without-request rule in the prompt.

## 8. Decision

**GRANTED 2026-12-25 as written** — owner selected "Grant OD-MC-6 as written" via digest decision on 2026-12-25, including the minor version bump 2.0.3 → 2.1.0 and the no-tag/no-publish constraint. Bounded by the scope, allowlist, regression gates, and stop conditions in this request.
