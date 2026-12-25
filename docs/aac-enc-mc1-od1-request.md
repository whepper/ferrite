# OD-MC-1 — Authorization Request: Element Infrastructure & Multi-Element Bitstream Writer

**Status: GRANTED 2026-12-25 — IMPLEMENTATION AUTHORIZED (bounded by this request)**

**Date:** 2026-12-25
**Request ID:** OD-MC-1
**Milestone:** MC.1 of [Multichannel AAC Spec](aac-enc-multichannel-spec.md) (Rev 2)
**Baseline:** `main @ da6b2276115ddd41bf8c916009be1d61bae5d949` (Ferrite 2.0.3)
**Spec authority:** OWNER ACCEPTED 2026-12-25, Rev 2 with Decisions D1–D4

---

## 1. Purpose

Request bounded owner authorization to implement **MC.1** of the multichannel AAC milestone: the element descriptor infrastructure and the multi-element bitstream writer. This is the first production-code sub-milestone of the multichannel feature.

## 2. Scope

### 2.1 In scope

1. **Element descriptor table** in `rust/src/aac_enc/channel_map.rs`:
   - `ElementDesc` struct: element type (`ID_SCE`, `ID_CPE`, `ID_LFE`), channel indices within the element, `is_lfe` flag, `relative_bits` (Q31 or float as appropriate — store the table value for MC.3 use)
   - Per-`ChannelMode` ordered element slice accessor (`ChannelMode::elements()` or similar) returning elements in upstream FDK `FDKaacEnc_InitChannelMapping` order
   - FDK `mapCfg` WAV→coder channel mapping table (`syslib_channelMapDescr.cpp:119-156`) and accessor

2. **Channel constants split** in `rust/src/aac_enc/stream_driver.rs`:
   - Introduce `MAX_ELEMENT_CHANNELS: usize = 2` alongside `MAX_CHANNELS: usize = 8` (or rename existing `MAX_CHANNELS` to `MAX_ELEMENT_CHANNELS` and add `MAX_TOTAL_CHANNELS: usize = 8`, keeping existing `MAX_CHANNELS` = 2 for per-element arrays to minimize churn)
   - **Do not** resize per-channel arrays in this sub-milestone — only make the constant names explicit for use by MC.2

3. **Multi-element raw block writer** in `rust/src/aac_enc/frame.rs`:
   - Generalize `write_raw_block` to iterate `input.elements` in order, calling existing `channel_element_write` for each element
   - Sum element bits for `el_bits` tally; write one global fill element and `ID_END` after all elements
   - Support 1–5 elements per frame (max for 7.1 layouts)
   - Remove the `MultiElementUnsupported` refusal for valid multi-element slices (keep error variant for truly invalid element counts if needed)
   - Update module docs to reflect multi-element support

4. **Tests** (additive, in `channel_map.rs` and `frame.rs` test modules):
   - Unit tests verifying element ordering for all 10 `ChannelMode` variants against upstream FDK table
   - Unit tests verifying `mapCfg` WAV→coder maps against upstream `syslib_channelMapDescr.cpp`
   - Unit tests verifying `write_raw_block` with synthetic multi-element inputs (2, 3, 4, 5 elements; LFE at end and middle; `common_window` 0 and 1)
   - Bit-level verification of element boundaries in synthetic outputs

### 2.2 Out of scope

- Wiring multi-element writing into `stream_driver.rs` S8 path (MC.2)
- Changing `Encoder::new` channel validation (MC.4)
- Changing `StreamEncoder::with_config` assert (MC.4)
- Any change to `rate.rs` (MC.3)
- Any change to `psy.rs` or `fpe/` (MC.2)
- Any change to `adts.rs` (configs 11/12/14 remain rejected by ADTS per D2)
- Any change to `aac-convert` or GUI
- Oracle capture or reference checkout provisioning

## 3. Allowed Files

Production code changes allowed only in:
- `rust/src/aac_enc/channel_map.rs`
- `rust/src/aac_enc/frame.rs`
- `rust/src/aac_enc/stream_driver.rs` — **constants only** (`MAX_CHANNELS` / `MAX_ELEMENT_CHANNELS` naming; no functional logic changes)

Test-only changes allowed in the same files' `#[cfg(test)]` modules.

**No other files may be modified.** If a required change outside this allowlist is discovered, stop and report to the owner.

## 4. Regression Gates

1. **Mono/stereo byte-identical:** All existing `ferrite-aac` library tests pass, including exact-output hash pins (`production_baseline`, `r21b_p0b` under CI skip rules, `encoder` tests, `frame` tests). Mono/stereo streams must be byte-identical to `main @ da6b227`.
2. **Q31 byte-identical:** Q31 engine output unchanged (verified via existing Q31 pin tests).
3. **Licensing:** `rust/tools/check-licensing.sh` passes; no license headers altered.
4. **Diff hygiene:** `git diff --check` clean.

## 5. Acceptance Criteria

1. `ChannelMode` exposes ordered `ElementDesc` list matching §4.1 of the spec for all 10 layouts.
2. `mapCfg` mapping tables present and unit-tested for all 10 layouts.
3. `write_raw_block` accepts 1–5 elements and writes each via `channel_element_write` in slice order, followed by global fill + `ID_END` + byte alignment.
4. Synthetic multi-element tests pass for element counts 2–5, including LFE in non-final position and `common_window` variants.
5. All regression gates (§4) pass.

## 6. Stop Conditions

Stop and report to the owner if:
- Any change outside the allowed files (§3) becomes necessary
- Mono/stereo output changes by even one byte
- Upstream `mapCfg` or element ordering tables are ambiguous or conflict with the spec
- Bit-level tests reveal an error in `channel_element_write` itself (report; do not fix silently)

## 7. Subagent Execution

If authorized, implementation will be delegated to a subagent using an agreed model (`opencode-go/deepseek-v4.1-flash` or `opencode-go/muse-ember-1.1`) with the scope, allowlist, and stop conditions from this document enforced in the prompt.

## 8. Decision

**GRANTED 2026-12-25** — owner selected "Grant OD-MC-1" via digest decision on 2026-12-25. Bounded by the scope, allowlist, regression gates, and stop conditions in this request.
