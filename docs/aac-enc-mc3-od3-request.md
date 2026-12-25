# OD-MC-3 — Authorization Request: Multichannel Rate Control

**Status: GRANTED 2026-12-25 — IMPLEMENTATION AUTHORIZED (bounded by this request)**

**Date:** 2026-12-25
**Request ID:** OD-MC-3
**Milestone:** MC.3 of [Multichannel AAC Spec](aac-enc-multichannel-spec.md) (Rev 2)
**Baseline:** `main @ dafc8ee` (MC.2 committed)
**Prior authorization:** OD-MC-1/OD-MC-2 granted and complete (MC.1, MC.2)

---

## 1. Purpose

Request bounded owner authorization to implement **MC.3**: replace the temporary MC.2 per-element QC invocation with correct multichannel rate control — FDK `InitElementBits` per-element budget derivation, multi-element bit-reservoir redistribution and grant distribution, frame-level QC orchestration, and effective-vs-total channel math fixes — on both the Q31 and FPE engines.

## 2. Scope

### 2.1 In scope

**A. Per-element budget derivation (`rate.rs`)**
- Implement FDK `InitElementBits` per-element `ch_bitrate_el` / `max_bits_el` derivation for all 10 channel modes (using `ElementDesc.relative_bits_q31` from MC.1), including LFE-specific `maxLfeBits` derivation from `channel_map.cpp:369-585`
- Generalize `derive_qc_init` and `derive_qc_init_cbr` beyond the current mono/stereo arms
- Set `bit_distribution_mode = 0` for multichannel modes per `aacenc.cpp:667-670` (keep 1 for mono/stereo)

**B. Multi-element bit allocation (`rate.rs`)**
- Implement multi-element `bit_res_redistribution` matching C iteration order (`qc_main.cpp:738-786`: per-element `bit_res_level_el = fMultI(relativeBitsEl, total)`, correction loop over elements in order)
- Implement multi-element `distribute_element_dyn_bits` matching C reverse loop (`qc_main.cpp:504-550`)
- Split frame-level vs element-level QC orchestration: per-element quantization/gain loop vs frame-level redistribution, grant distribution, exit matrix, fill/finalize, and reservoir update
- Hoist `update_fill_bits` / `finalize_bit_consumption` / reservoir update to frame level after all elements
- Fix effective-vs-total channel math: LFE excluded from `n_eff` (`ChannelModeInfo::effective_channels()`), total channels only where C uses `nChannels` (`BITRES_MIN` check, PE)
- `cbr_max_raw_bits` cap uses effective channels (or element-level bound) per `QCInit` (`MIN_BUFSIZE_PER_EFF_CHAN * nChannelsEff`)
- Replace the temporary MC.2 shared-budget per-element QC loop and temporary multi-element S8 fill/alignment/bounds logic in `stream_driver.rs` with the proper frame-level orchestration

**C. CBR policy interpretation**
- **VBR path:** per-element budget derivation, redistribution, and grant distribution match the FDK formulas/iteration order.
- **CBR path:** Ferrite's CBR remains a Ferrite-specific policy (documented in `config.rs`) — retain the documented CBR semantics (FPE 6144-bit/effective-channel reservoir, Q31 1024-bit/effective-channel baseline, gain-bump/fill policy), only corrected for effective-channel math and per-element allocation. **No FDK CBR bit-exactness is claimed or required.**

**D. Validation**
- `config.rs`: confirm/complete CBR target validation for all channel counts (already uses effective channels; minimal/no change expected — only if needed)
- Tests: per-element budget derivations for all 10 layouts; redistribution/grant iteration order (small synthetic multi-element cases matching C algorithm); LFE excluded from effective-channel budgets; multichannel CBR/VBR bitrate sanity; mono/stereo byte-identical gates

### 2.2 Out of scope

- Public API change (`encoder.rs`: `Encoder::new` restriction, error messages, `audio_specific_config`) — MC.4
- Element descriptors/frame writer (`channel_map.rs`, `frame.rs`) — MC.1 complete; report defects instead of editing
- `adts.rs`, `pcm.rs`, `bitenc.rs`
- `aac-convert`, GUI, oracle/reference provisioning
- Changing mono/stereo output behavior

## 3. Allowed Files

Production code changes allowed only in:
- `rust/src/aac_enc/rate.rs`
- `rust/src/aac_enc/stream_driver.rs` (QC orchestration, S8 fill/finalize/bounds only)
- `rust/src/aac_enc/config.rs` (validation minor only if needed)

Test-only changes allowed in the same files' `#[cfg(test)]` modules.

**No other files may be modified.** If a required change outside this allowlist is discovered, stop and report.

## 4. Suggested Work Packages

1. **WP1** — `InitElementBits` per-element budget derivation table + effective-channel math (byte-identical for mono/stereo)
2. **WP2** — multi-element `bit_res_redistribution` + `distribute_element_dyn_bits` + `bit_distribution_mode`
3. **WP3** — frame-level QC orchestration split, fill/finalize/reservoir hoisting, S8 bounds
4. **WP4** — validation/tests (all layouts, CBR range, mono/stereo byte-identical)

## 5. Regression Gates

1. **Mono/stereo byte-identical:** existing pin tests pass (`production_baseline`, `r21b_p0b` under CI skip rules, full self-contained lib suite)
2. **Q31 unchanged** for mono/stereo
3. **Licensing:** `rust/tools/check-licensing.sh` passes
4. **Diff hygiene:** `git diff --check` clean

## 6. Acceptance Criteria

1. Per-element budget derivation matches FDK `InitElementBits` for all 10 modes
2. Multi-element redistribution and grant distribution match C iteration order (verified by unit tests)
3. Effective-vs-total channel math fixed (LFE excluded from `n_eff` in reservoir/budget math)
4. Frame-level QC orchestration (one redistribution/grant/fill/finalize/reservoir per frame across elements)
5. Internal multichannel encoding of all 10 layouts works end-to-end on Q31 and FPE
6. CBR targets validated correctly for 1–8 channels
7. Mono/stereo output byte-identical; Q31 mono/stereo unchanged
8. No changes outside allowlist

## 7. Stop Conditions

Stop and report if:
- Any change outside the allowed files becomes necessary (especially `encoder.rs`, `channel_map.rs`, `frame.rs`)
- Mono/stereo output changes by even one byte
- FDK `InitElementBits`/redistribution formulas are ambiguous or conflict with upstream source
- Unresolved design ambiguity in frame-level QC ownership

## 8. Subagent Execution

If authorized, implementation will be delegated to an agreed subagent model (`opencode-go/deepseek-v4.1-flash` or `opencode-go/muse-ember-1.1`) with the scope, allowlist, stop conditions, and no-commit-without-request rule in the prompt.

## 9. Decision

**GRANTED 2026-12-25** — owner selected "Grant OD-MC-3" via digest decision on 2026-12-25. Bounded by the scope, allowlist, regression gates, and stop conditions in this request.
