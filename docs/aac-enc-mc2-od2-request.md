# OD-MC-2 — Authorization Request: Stream Driver & Psychoacoustic Element-Aware Refactor

**Status: GRANTED 2026-12-25 — IMPLEMENTATION AUTHORIZED (bounded by this request)**

**Date:** 2026-12-25
**Request ID:** OD-MC-2
**Milestone:** MC.2 of [Multichannel AAC Spec](aac-enc-multichannel-spec.md) (Rev 2)
**Baseline:** `main @ 00cc827` (MC.1 committed)
**Prior authorization:** OD-MC-1 granted and complete (MC.1)

---

## 1. Purpose

Request bounded owner authorization to implement **MC.2**: refactor the stream driver and psychoacoustic pipeline from single-element mono/stereo to element-aware processing for all 10 `ChannelMode` layouts, including LFE wiring and per-channel/per-element state partitioning, on both the Q31 and FPE engines.

## 2. Scope

### 2.1 In scope

**A. State foundation (`stream_driver.rs`)**
- Store `ChannelMode` and element descriptors from `cfg.channel_mode()` (MC.1 tables) in `StreamEncoder`
- Size per-channel arrays to `MAX_TOTAL_CHANNELS = 8`; partition per-element (max 2 channels) vs per-channel state, removing the `MAX_CHANNELS = 2` conflation
- Per-element state structures: per-element `AtsElement`, per-element `DistributeState` (plumbing only), per-element `PsyChannel`/`FpeChannel` indexing
- Map WAV input channels to coder-order channel slots using MC.1 `map_cfg()`
- Internal construction: allow all 10 layouts in internal `StreamEncoder` construction for testing (the internal `single-element mono/stereo only` assert may be lifted). **The public `Encoder::new` restriction is NOT removed** (MC.4)

**B. Per-element frontend (Q31 + FPE)**
- Loop over `ChannelMode::elements()` for block switching, window synchronization (`synchronize_pair` for CPE, `synchronize_mono` for SCE/LFE), and transform
- Wire `is_lfe`: pass `true` to `BlockSwitch::process` and `ChannelInput.is_lfe` for LFE elements
- Use `map_cfg()` so element channel slots read the right WAV-ordered input channels

**C. Per-element psychoacoustic processing (Q31 + FPE)**
- Call existing `process_pair_reuse` / `fpe::process_pair_f64_reuse` once per element with that element's channels (SCE/LFE: 1 channel; CPE: 2 channels)
- Per-element M/S and intensity stereo within each CPE; SCE/LFE skip
- Wire LFE structural early-outs end-to-end (TNS skip, pre-echo skip, LFE active bands/lowpass, forced-long block switch)
- Per-element output collection and per-element MS/digest bookkeeping

**D. Element-aware S8 write path**
- Build one `ElementFrameInput` per element from the element descriptors and pass all elements to the MC.1 `write_raw_block`
- Sum static bits across elements; per-element wipeout/crash handling

**E. Tests (additive)**
- LFE end-to-end through Q31 and FPE psy with `is_lfe=true`, verifying structural early-outs
- Per-element block-switch synchronization (CPE pair-sync vs SCE/LFE mono-sync)
- Q31/FPE differential tests per element type (SCE, CPE, LFE)
- Element-aware layout/state tests for all 10 layouts
- Byte-identical mono/stereo regression gates

### 2.2 Rate-control boundary (MC.3)

MC.2 must **not** implement the MC.3 rate-control algorithms:
- FDK `InitElementBits` per-element budget derivation
- Multi-element `bit_res_redistribution` / `distribute_element_dyn_bits`
- Frame-level QC loop/exit matrix, fill/finalize/reservoir hoisting
- Effective-vs-total channel math fixes, `bit_distribution_mode`

The QC stage may be invoked per element with the existing single-element primitives so that an internal end-to-end path exists; any such per-element invocation is explicitly temporary/approximate and MC.3 replaces it with the correct multi-element orchestration. **Changes to `rate.rs` are out of scope** unless strictly required for plumbing — if so, stop and report.

### 2.3 Out of scope

- Public API change: removing the `Encoder::new` channel restriction, error message updates, `audio_specific_config` work (MC.4)
- Rate-control algorithms and `rate.rs` (MC.3)
- `config.rs`, `adts.rs`, `pcm.rs`, `bitenc.rs` (no changes expected)
- `channel_map.rs` element tables (MC.1 complete; report a genuine defect instead of editing)
- `aac-convert`, GUI
- Oracle/reference provisioning

## 3. Allowed Files

Production code changes allowed only in:
- `rust/src/aac_enc/stream_driver.rs`
- `rust/src/aac_enc/psy.rs`
- `rust/src/aac_enc/block_switch.rs`
- `rust/src/aac_enc/fpe/*.rs` (FPE modules as needed)

Test-only changes allowed in the same files' `#[cfg(test)]` modules.

**No other files may be modified.** If a required change outside this allowlist is discovered, stop and report.

## 4. Suggested Work Packages

May be adjusted with report; each WP must keep the mono/stereo regression gate green:

1. **WP1** — layout state foundation + array sizing (byte-identical)
2. **WP2** — element-aware frontend + block-switch sync + LFE flag wiring
3. **WP3** — element-aware psy (Q31 + FPE) + per-element state
4. **WP4** — element-aware S8 + per-element static bits
5. **WP5** — tests + validation gates

## 5. Regression Gates

1. **Mono/stereo byte-identical:** existing pin tests pass (`production_baseline`, `r21b_p0b` under CI skip rules, full self-contained lib suite)
2. **Q31 unchanged** for mono/stereo
3. **Licensing:** `rust/tools/check-licensing.sh` passes
4. **Diff hygiene:** `git diff --check` clean

## 6. Acceptance Criteria

1. Element descriptor loop drives block switching, transform, psy, and S8 for all 10 layouts
2. LFE wiring verified: `is_lfe` reaches `BlockSwitch::process` and `ChannelInput`; LFE forced Long, no TNS, no pre-echo, LFE bands/lowpass
3. CPE elements maintain M/S coupling and paired window synchronization; SCE/LFE use mono sync
4. Per-element Q31/FPE processing works for each element type with differential tests
5. Internal construction of all 10 layouts succeeds; mono/stereo output byte-identical
6. No changes outside allowlist

## 7. Stop Conditions

Stop and report if:
- Any change outside the allowed files becomes necessary (especially `rate.rs`, `config.rs`, `encoder.rs`)
- Mono/stereo output changes by even one byte
- Element ordering/mapping conflicts with MC.1 tables
- Bugs found in MC.1 element descriptors or frame writer
- Unresolved design ambiguity in per-element state ownership

## 8. Subagent Execution

If authorized, implementation will be delegated to an agreed subagent model (`opencode-go/deepseek-v4.1-flash` or `opencode-go/muse-ember-1.1`) with the scope, allowlist, stop conditions, and no-commit-without-request rule in the prompt.

## 9. Decision

**GRANTED 2026-12-25** — owner selected "Grant OD-MC-2" via digest decision on 2026-12-25. Bounded by the scope, allowlist, regression gates, and stop conditions in this request.
