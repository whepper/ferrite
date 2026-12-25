# MC.0 — Multichannel AAC Discovery & Oracle Baseline

**Status:** DISCOVERY REPORT (read-only investigation; no production code changed)
**Date:** 2026-12-25
**Task:** MC.0 of the multichannel AAC encoder milestone
**Spec:** [`docs/aac-enc-multichannel-spec.md`](../aac-enc-multichannel-spec.md) (OWNER ACCEPTED 2026-12-25)
**Baseline:** `main @ da6b2276115ddd41bf8c916009be1d61bae5d949` (Ferrite 2.0.3)
**Scope:** `ferrite-aac` encoder library only; no `aac-convert`/GUI work.

## Provenance and limits

- Source inspection was performed against the checked-out tree at `da6b227`. The working tree already contained `M docs/README.md` and untracked `docs/aac-enc-multichannel-spec.md`; neither was modified by MC.0. Only this report was added.
- Upstream FDK AAC C/C++ cross-references are from the historical upstream import in Git history, commit `99356b5` (`FDK-AAC v3.0.0 (untouched)`, parent of the removal commit `4c69425`). This tree is **not** the pinned private reference checkout (`f14ad40a…`) and is used only for source-level cross-reference.
- **No canonical oracle captures were produced.** The pinned reference checkout is not available in this environment (details in §2), and the committed oracle driver itself accepts only mono/stereo (§2.4). All ordering findings below are source-derived and must be confirmed by oracle capture after provisioning.
- No credential/secret files were read or inspected.

---

## 1. Complete list of single-element / channel-count assumptions

The current architecture conflates **total stream channels**, **channels per element (1 or 2)**, and **effective channels (LFE excluded)**. The two main structural bottlenecks are:

1. `MAX_CHANNELS = 2` in `stream_driver.rs`, reused for total-channel arrays as well as per-element arrays.
2. The frame pipeline (`stream_driver.rs` → `rate.rs` → `frame.rs`) is built around one element containing 1 or 2 channels rather than a list of elements.

### 1.1 Explicit blockers called out in the spec (verified)

| Location | Assumption | Required change | Sub-milestone |
|---|---|---|---|
| `rust/src/aac_enc/encoder.rs:629-631` | `Encoder::new` accepts only `ch == 1 \|\| ch == 2` (plus 44.1/48 kHz and ADTS/Raw); rejects everything else with `UnsupportedConfiguration` | Validate all `ChannelMode` channel counts 1–8 (or 1–10 including 7.1 aliases) and drop the mono/stereo-only condition; update error text at `encoder.rs:442-446` | MC.4 |
| `rust/src/aac_enc/stream_driver.rs:1741-1744` | `StreamEncoder::with_config` asserts `channels == 1 \|\| channels == 2` with message `"single-element mono/stereo only"` | Remove assert; initialize element map, per-channel state and per-element state | MC.4 (possibly earlier internal prerequisite) |
| `rust/src/aac_enc/stream_driver.rs:1870-1874` | `mode` is hardcoded to `ChannelMode::Mono` / `ChannelMode::Stereo` instead of `cfg.channel_mode()` | Use `cfg.channel_mode()` for all 10 layouts (also feeds ADTS/ASC) | MC.4 / MC.1 |
| `rust/src/aac_enc/frame.rs:276-277` | `FrameError::MultiElementUnsupported(usize)` exists as the explicit refusal | Keep error variant for unsupported cases if desired, but multi-element writer must no longer reject valid element lists | MC.1 |
| `rust/src/aac_enc/frame.rs:504-505` | `RawBlockInput::elements` documented as “Exactly one element (multi-element is refused explicitly)” | Document and accept ordered element slice | MC.1 |
| `rust/src/aac_enc/frame.rs:1080-1088` | `write_raw_block` returns `MultiElementUnsupported` when `input.elements.len() != 1` | Loop over elements in order, write each via `channel_element_write`, then one global fill + `ID_END` + alignment; update tally checks (`el_bits` sum, `tot_fill_bits`) | MC.1 |
| `rust/src/aac_enc/psy.rs:116-118` | Module doc: “Multichannel elements beyond mono/stereo pairs are deferred to M4/M6” | Update doc and wire per-element calls; `process_pair_reuse` itself is already element-scoped (1 or 2 channels) | MC.2 |
| `rust/src/aac_enc/stream_driver.rs:4031` | `let el_type = if self.channels == 2 { ID_CPE } else { ID_SCE };` | Derive element type and channel membership from the element map for the active layout (SCE/CPE/LFE per element) | MC.1 / MC.2 |
| `rust/src/aac_enc/stream_driver.rs:4033-4037`, `4118` | Single element built and passed as `std::slice::from_ref(&el_owned)` | Build `Vec<ElementFrameInput>` (one per element, channels in element order) and pass as `RawBlockInput.elements` | MC.1 |

### 1.2 `stream_driver.rs` structural assumptions

| Location | Assumption | Required change | Sub-milestone |
|---|---|---|---|
| `rust/src/aac_enc/stream_driver.rs:1192` | `pub(crate) const MAX_CHANNELS: usize = 2;` used both as max **total** channels and max channels **per element** | Split constants: e.g. `MAX_CHANNELS = 8` (total, per `CHANNEL_MODE_TABLE` max 8) and `MAX_ELEMENT_CHANNELS = 2`; audit every `MAX_CHANNELS` use | MC.1/MC.2 prerequisite |
| `rust/src/aac_enc/stream_driver.rs:1209,1216,1221` | `FloatLanes.meta: [LaneMeta; MAX_CHANNELS]`; `FloatLanes::new` clamps `channels.min(MAX_CHANNELS)` | Size meta for 8 channels; remove silent clamp (or assert against new total-channel bound) | MC.2 |
| `rust/src/aac_enc/stream_driver.rs:1359-1371` | `FrameScratch` / `PeLaneScratch` arrays `spec`, `e_ld`, `t_ld`, `e_lin`, `spread`, `minsnr`, `ff`: `[_; MAX_CHANNELS]` | Size to total-channel bound (8) | MC.2 |
| `rust/src/aac_enc/stream_driver.rs:1498-1553` | `FrameScratch` comment: “`StreamEncoder` admits mono and stereo only … hence the `[_; 2]` slots”; fields `books`, `scales`, `group_lens`, `minsnrs`, `shapes`, `gmasks`, `final_max`, `s4_spec` are `[_; 2]`; `s4_scf/gain/quant/mutated`, `live_pool`, `ms_grouped_*` use `[_; MAX_CHANNELS]` but are semantically per channel | Decide which arrays are per-channel (size 8) vs per-element (keep 2 per element) and partition. `shapes`/`gmasks`/`final_max` likely per-channel; `s4_*` per-channel; MS decision fields need element scoping | MC.2 |
| `rust/src/aac_enc/stream_driver.rs:1746-1747` | `is_mono = channels == 1`; `profile.channel_bitrate(is_mono)` — okay for profile lookup (FDK maps only `MODE_1` to mono), but does not distinguish effective vs total channels | Use `cfg.channel_mode().is_mono()`; derive `n_eff = info.effective_channels()` for rate/reservoir math | MC.3 |
| `rust/src/aac_enc/stream_driver.rs:1803-1811` | CBR reservoir = `PER_EFF_CHAN * channels` using **total** channels; FPE CBR same | Multiply by **effective** channels (LFE excluded), and/or per-element capacity per C reference; `n_channels` for `BITRES_MIN` check is total (`nChannels`) per C | MC.3 |
| `rust/src/aac_enc/stream_driver.rs:1822-1823`, `1833-1834` | `derive_qc_init` / `derive_qc_init_cbr` called with `channels` passed as both `n_channels` and `n_eff` | Pass total channels as `n_channels` and `ChannelModeInfo::effective_channels()` as `n_eff` | MC.3 |
| `rust/src/aac_enc/stream_driver.rs:1840` | `init_bits2pe_factor(..., channels)` uses total channels; uses single `init.ch_bitrate_el` computed from mono/stereo arm | Per-element `ch_bitrate_el`/`max_bits_el` from `InitElementBits` relative-bits table; verify `nChannels` argument against C | MC.3 |
| `rust/src/aac_enc/stream_driver.rs:1854` | One `AtsElement` for whole stream (`ats`); C has one `ADJ_THR_STATE`/`ATS_ELEMENT` per element | Add per-element `AtsElement` vector (or array up to max elements = 5) and drive S1/S2 per element; revisit `DistributeState` per element vs shared (`dist` is currently single) | MC.2/MC.3 |
| `rust/src/aac_enc/stream_driver.rs:1991-1992` | `FrontendOut.seqs/groupings` fixed arrays `[_; MAX_CHANNELS]`; one frontend result per frame | Either flatten per-channel arrays sized 8 (keeping element boundary metadata elsewhere) or return per-element frontend outputs | MC.2 |
| `rust/src/aac_enc/stream_driver.rs:2303-2308` | Block-switch sync: only `if channels == 2 { synchronize_pair(sw0, sw1) } else { synchronize_mono }` | Synchronize per element: CPE pairs pair-sync; SCE/LFE mono-sync; LFE forced Long by `BlockSwitch::process(..., is_lfe)` | MC.2 |
| `rust/src/aac_enc/stream_driver.rs:2309-2322` | `seqs`/`groupings` arrays and `specs` array of `[f64;1024]` sized `MAX_CHANNELS`; only 2 elements? No, only first 2 channels used | Size by total channels (8) and process per element; note transforms currently run for all `self.channels` via zip (works for ≤2 only because `transforms` length; for 8 it will work once `fresh1024` and arrays are sized, but `process_pair` only receives 2 slices) | MC.2 |
| `rust/src/aac_enc/stream_driver.rs:2336-2349` | Splits `specs` into `(head, tail)` and constructs only `lin` for ch0 / optional `rin` for ch1; `is_lfe: false` hardcoded at `2341` and `2348` | Build one `ChannelInput` per element channel from element map with correct `is_lfe` flag | MC.2 |
| `rust/src/aac_enc/stream_driver.rs:2343-2409` | Calls `process_pair_reuse` / `fpe::process_pair_f64_reuse` exactly once per frame for ch0+ch1; `psy_ch`/`fpe_ch` split_at_mut(1) | Loop per element; for CPE pass pair; for SCE/LFE pass `None` right; use per-element state offsets | MC.2 |
| `rust/src/aac_enc/stream_driver.rs:2410-2411` | `outs_slots = [&out_l, out_r.unwrap_or(&out_l)]`; `outs = &outs_slots[..self.channels]` | Element-aware output collection; ensure per-element ms lanes not collapsed into one `ms` | MC.2 |
| `rust/src/aac_enc/stream_driver.rs:2508-2514` | `max_common` computed only across ch0/ch1 (`if channels == 2`) | Per-element `max_common_el` for each CPE (common-window max across its 2 channels); SCE/LFE use their own max | MC.2 |
| `rust/src/aac_enc/stream_driver.rs:2633-2638` | `fresh1024: [[i16; 1024]; 2]` and `fresh1024 = &fresh1024[..self.channels]` | Size to total channels (8) | MC.2/early MC.1 test harness |
| `rust/src/aac_enc/stream_driver.rs:2762` | `self.scratch.final_max[..self.channels]` copies per-channel final max Sfb | Per-channel array size 8, element-aware | MC.2 |
| `rust/src/aac_enc/stream_driver.rs:2819-2949` | Intensity stereo and MS mirror only `if self.channels == 2`, split live[0]/live[1]; `snap.ms_ran = channels == 2` | Run IS/MS per CPE element using that element’s two channels; SCE/LFE skip; per-element digests/masks; update snapshots/tests | MC.2 |
| `rust/src/aac_enc/stream_driver.rs:3031-3042` | `ms_mask` only stereo; `pe_second = if channels == 2 { 1 } else { 0 }`; builds `pe_inputs` of 2 | Per-element PE inputs and per-element `AtsElement` state | MC.2/MC.3 |
| `rust/src/aac_enc/stream_driver.rs:3220-3238` | Static bit count: `if channels == 2 { static_bits_cpe(...) } else { static_bits_sce(...) }` | Sum static bits over elements: `static_bits_sce` for SCE/LFE, `static_bits_cpe` for CPE with each element’s TNS/MS geometry | MC.1/MC.2 |
| `rust/src/aac_enc/stream_driver.rs:3261-3277`, `3313-3338` | Stage functions accept flat `seqs`/`groupings` slices; `pe_second`; `make_s2_input` indexes `live[ch]` and `pe_lane.*[ch]` | Pass element descriptors + per-element channel indices; ensure per-element ATS/PE lane indexing; total-channel arrays sized 8 | MC.2/MC.3 |
| `rust/src/aac_enc/stream_driver.rs:3688-3723` | S5/S6 inputs built from flat `live[ch]` with `qc_second`; single `qc_inputs` array | Build per-element `QcFrameInput`/channel slice; keep per-element groups | MC.2/MC.3 |
| `rust/src/aac_enc/stream_driver.rs:3767-3813` | Per-frame QC budget computed once and applied to one element; `qc_max_bits_el`, `relative_bits_el = MAXVAL_DBL` at `3837` | Frame-level budget shared across elements; per-element `max_bits_el`/`ch_bitrate_el`/`relative_bits_el` from element table; split frame-level fill/finalize from element gain loop | MC.3 |
| `rust/src/aac_enc/stream_driver.rs:3826-3846` | One `qc_main_frame_slice` call for whole frame with all channels (max 2) | Outer multi-element QC orchestration (C iterates elements inside the quantization loop; see §4) | MC.3 |
| `rust/src/aac_enc/stream_driver.rs:4000-4031` | S8 takes flat sequences/groupings and generates one element; `el_type` CPE/SCE only; shapes/gmasks for channels | Per-element S8 loop: build `ElementFrameInput` for each element; per-element `common_window`, MS digest/mask, channel order; global fill/END | MC.1 |
| `rust/src/aac_enc/stream_driver.rs:4053-4056` | `wipeout` checked across all `final_max_sfb` with one crash pass list (single element assumption); `tns_cleared` array of 2 | Wipeout/crash handling per element (each element’s last pass `crash == 0` and its own final max), or verify C per-element semantics | MC.1/MC.3 |
| `rust/src/aac_enc/stream_driver.rs:4077-4116` | `channels_arr = [make_channel_input(0), make_channel_input(ch_second)]`; `channels: &channels_arr[..self.channels]` | Build per-element channel inputs from element channel indices; channel order within CPE must match FDK mapping (§3) | MC.1 |
| `rust/src/aac_enc/stream_driver.rs:4220-4236` | Recycles S6 sections/gains/max_sfb/passes by flat channel index under one `qc_out` | Recycle per element/channel; likely redesign of `QcFrameOutput` to hold per-element outputs (see §4) | MC.3 |
| `rust/src/aac_enc/stream_driver.rs:9405` | Test-only assert `channels == 1 \|\| channels == 2` | Generalize/remove with MC.4 tests | MC.4 tests |

### 1.3 `rate.rs` structural assumptions

| Location | Assumption | Required change | Sub-milestone |
|---|---|---|---|
| `rust/src/aac_enc/rate.rs:229` | `MIN_BUFSIZE_PER_EFF_CHAN = 6144` (correct constant; comment/doc) | Keep; fix callers to pass effective channel count and add per-element table | MC.3 |
| `rust/src/aac_enc/rate.rs:435-485` (`derive_qc_init`) | `ch_bitrate_el`/`max_bits_el` only has MODE_1/MODE_2 shape (`n_eff == 1` vs `else { total>>1, 2*(max/n_eff) }`); `bit_distribution_mode: 1` hardcoded | Implement FDK `InitElementBits` per-element table for all channel modes (relative bits, per-element max bits, LFE max bits); set `bit_distribution_mode = 0` for multichannel modes per `aacenc.cpp:667-670`; see §4.3 | MC.3 |
| `rust/src/aac_enc/rate.rs:539-579` (`derive_qc_init_cbr`) | Same mono/stereo-only `ch_bitrate_el`/`max_bits_el` arm; `bit_distribution_mode: 1` | Same per-element derivation as above; ensure CBR semantics documented (Ferrite CBR is not a bit-exact FDK CBR port) | MC.3 |
| `rust/src/aac_enc/rate.rs:634-642` (`cbr_max_raw_bits`) | Caps at `MIN_BUFSIZE_PER_EFF_CHAN * channels` (total) | Pass/derive effective channel count (or element-level bound) per spec/C `QCInit`: `MIN_BUFSIZE_PER_EFF_CHAN * nChannelsEff` | MC.3 |
| `rust/src/aac_enc/rate.rs:1065-1089` (`bit_res_redistribution`) | Comment: single-element general loop; scales one element by `relative_bits_el`; second loop says “first (only) audio element absorbs delta” | Implement C multi-element loop over all audio elements: per-element `bit_res_level_el = fMultI(relativeBitsEl, total)`, then correction loop over elements in order (C iterates `0..nElements` with running `totalBits`); returns vector/array of per-element levels. Must match C bit-for-bit if oracle parity is required | MC.3 |
| `rust/src/aac_enc/rate.rs:1091-1101` (`distribute_element_dyn_bits`) | Single-element grant; “Single element is both min and max” | Implement C `FDKaacEnc_distributeElementDynBits`: reverse element loop (`nElements-1..=0`) with `relativeBitsEl`, accumulate `totalBits`, find max/min granted element and apply delta | MC.3 |
| `rust/src/aac_enc/rate.rs:2014-2030` (`QcFrameInput`) | Single element doc; one element per frame | Frame input should contain per-element descriptors or be applied per element from an outer driver; decide ownership of per-element state | MC.3 |
| `rust/src/aac_enc/rate.rs:2130-2161` (`qc_main_frame`) | Single-element orchestration (`&input.channels`, single `el_granted` etc.) | Add multi-element frame orchestration matching C `QCMain` loop | MC.3 |
| `rust/src/aac_enc/rate.rs:2176-2201` (`qc_main_frame_slice`) | Assert `n_channels == 1 \|\| n_channels == 2` (message `"qc_main_frame: single element mono/stereo"`); this is actually **per-element** channel count in C (`nChannelsInEl` 1/2), so the per-element gain loop can stay 1–2 channels, but the function also performs frame-level redistribution/grants/finalize/reservoir | Split responsibilities: (a) per-element quantization/gain loop receives per-element grant/level/max; (b) frame-level driver performs one redistribution, one grant distribution across elements, one fill/finalize, one reservoir update; mimic C outer quantization loop over elements | MC.3 |
| `rust/src/aac_enc/rate.rs:2220-2244` | Grants derived from single `static_bits`/`el_granted`; `DistributeBits` once with `n_channels` = element channels (but C calls per element) | Compute total frame static bits across elements; per-element grants; per-element `DistributeBits`/`AdjThrStateElem` | MC.3 |
| `rust/src/aac_enc/rate.rs:2332` | `seeds: [Option<&[i16]>; 2]` | Per-element max channels 2 — okay if per-element loop; document/size by `MAX_ELEMENT_CHANNELS` | MC.3 |
| `rust/src/aac_enc/rate.rs:2342-2370` (`recount`) | Static recount closure uses `channels[0]`/`channels[1]` for one element and `static_bits_cpe`/`static_bits_sce`; `wipeout`/`ms_digest` one element | Generalize per element (retain per-element geometry, TNS, digest); frame total sums across elements | MC.3 |
| `rust/src/aac_enc/rate.rs:2402-2567` | “Element-cap loop (single element)” and flat channels; element cap check `el_dyn > n_channels * MIN_BUFSIZE_PER_EFF_CHAN - el_static` (matches C per-element `nChannelsInEl`) | Keep per-element cap semantics, but move loop inside multi-element frame loop; ensure total frame constraints use summed `el_dyn` over elements | MC.3 |
| `rust/src/aac_enc/rate.rs:2569-2645` | Frame accounting `sum_bits` / exit matrix operate on single element’s `el_dyn`/`el_static`; `PassTrace` arrays `[i32;2]`, `maxq [u32;2]`, `dyn_pair/gain_pair` per channel (per element, okay) | Sum across elements for frame exit matrix; record per-element pass traces or redesign; C’s outer loop adjusts elements jointly (not independent per-element loops) | MC.3 |
| `rust/src/aac_enc/rate.rs:2714-2803` | Per-element call performs global fill (`update_fill_bits`), `finalize_bit_consumption`, and reservoir update (`update_bitres_vbr` / CBR settle) | Hoist fill/finalize/reservoir to frame level after all elements; C `updateFillBits`/`finalizeBitConsumption` account total frame `staticBits`/`dynBits` and extensions | MC.3 |
| `rust/src/aac_enc/rate.rs:2087-2109` (`QcState`) | Single `bit_res_tot`/`bit_res_tot_max` (global is fine) but pools are indexed by flat channel (`quants_pool`, `maxes_pool`, etc.) and no per-element `ELEMENT_BITS` state | Add per-element state (granted/level/max, dyn/static, pass state) or keep in outer driver; audit pool indexing for 8 channels | MC.3 |

### 1.4 `frame.rs` notes (mostly already element-ready)

| Location | Finding | Required change |
|---|---|---|
| `rust/src/aac_enc/frame.rs:865-983` (`channel_element_write`) | Already supports one SCE/LFE (1 channel) or CPE (2 channels) with common_window 0/1, MS, TNS, spectral; LFE shares SCE syntax and writes `el_type` (`ID_LFE`) | Reuse per element unchanged; ensure caller supplies correct `el_type`, `common_window`, `ms_digest`, `ms_mask`, channel order |
| `rust/src/aac_enc/frame.rs:901-922` | SCE/LFE dispatch currently checks `el_type == ID_SCE \|\| ID_LFE` | No change; verify LFE-specific syntax (none in FDK `WriteBitstream` beyond ID_LFE and psy early-outs) |
| `rust/src/aac_enc/frame.rs:1084-1128` (`write_raw_block`) | Single-element only; fill/END/alignment already global | MC.1: accept slice of elements, sum element bits, write each in order, then global fill + END |
| `rust/src/aac_enc/frame.rs:128-179` module docs | Explicitly documents single-element refusal | Update docs after MC.1 |

### 1.5 `psy.rs` / `fpe/` notes

| Location | Finding | Required change |
|---|---|---|
| `rust/src/aac_enc/psy.rs:530-565`, `fpe/mod.rs:266-303`, `fpe/orchestrate.rs:124-138` | `process_pair` / `process_pair_reuse` / `process_pair_f64_reuse` process **one element** (mono → left only, CPE → left+right). This matches C `FDKaacEnc_psyMain` per element | Call once per element from stream driver; no internal multi-element support needed |
| `rust/src/aac_enc/psy.rs:488-497` (`PsyScratch`) | `out_pool: [Option<ChannelOutput>; 2]`, `ms_out_pool`, `grouped_spare: [Option<GroupedOutput>; 2]`, `tld_spare: [Vec<f64>; 2]` — per element max 2 channels, but scratch is stream-wide | Safe if element loop returns/recycles after each element, or make per-element scratch; confirm no scratch state assumed across channels of different elements |
| `rust/src/aac_enc/fpe/mod.rs:218-241`, `336-368` | `FpeScratch` fixed `[_;2]` pools and `FpePairOut`/`target_mdct_scale` `[_;2]` | Per-element max 2 channels; confirm per-element recycling and no cross-element leaks; `fpe_lane` in `stream_driver` must be total-channel sized (8) |
| `rust/src/aac_enc/psy.rs:380`, `fpe/orchestrate.rs:127-128` | `ChannelInput.is_lfe` flag exists; LFE early-outs implemented in psy/FPE | Wire correct flag in stream driver; add full-stream LFE tests |
| `rust/src/aac_enc/block_switch.rs:360-369` | `BlockSwitch::process(fresh, is_lfe)` supports LFE flag (forces Long/SINE/1 group, freezes history) | Pass true for LFE channels (`stream_driver.rs:2301` currently hardcodes `false`) |
| `rust/src/aac_enc/block_switch.rs:422-...` | `synchronize_pair` merges pair windows; LFE invariant asserted in psy | Sync per CPE pair; ensure LFE never paired into a CPE; D-022 guards already catch violation |

### 1.6 Files with **no** channel-count assumption found

| File | Finding |
|---|---|
| `rust/src/aac_enc/channel_map.rs` | Complete table for 10 modes: channels, effective_channels, elements, ADTS/ASC channelConfig; already supports 1–8. Note: it exposes counts, **not** element ordering or channel-index mapping (§3) |
| `rust/src/aac_enc/config.rs` | `EncoderConfig::new` / `new_with_bitrate_mode` already validate all `ChannelMode` counts (`ConfigError::UnsupportedChannelCount` only for missing mode); `cbr_bitrate_range` uses effective channels; `nominal_bitrate()` multiplies profile per-channel bitrate by effective_channels; `audio_specific_config()` emits 4-bit channelConfiguration (supports 11/12/14); `VbrProfile::channel_bitrate(is_mono)` matches FDK's mono-vs-non-mono table mapping (per its docs). `psy_profile` uses effective channels. Needs only review/minor doc updates, plus see ADTS limitation in §3.3 |
| `rust/src/aac_enc/pcm.rs` | Generic for any channel count: pending buffers vec per channel, deinterleaves modulo channels, tests include `channels in [1,2,6]` (`pcm.rs:565`). No change needed for 1–8 |
| `rust/src/aac_enc/bitenc.rs` | Scalar bit-writing/section/spectral/data encode helpers; no channel count assumptions |
| `rust/src/aac_enc/static_bits.rs` | `static_bits_sce` and `static_bits_cpe` element-level helpers; LFE shares SCE list (`:119,256,315`). No multi-element assumption; caller must sum |
| `rust/src/aac_enc/adts.rs` | Parameterized by `ChannelMode`; **but** rejects `channel_configuration > 7` (3-bit ADTS field), see risk §3.3 |
| `rust/src/aac_enc/sfb.rs`, `psy_config.rs`, `testdata.rs` | Already contain LFE active-band and lowpass fields (`sfb_active_lfe`, `lowpass_line_lfe`; `LFE_LOWPASS_LINE = 12`); config tables include them |
| `rust/src/aac_enc/quant.rs`, `scf.rs`, `bitcount.rs`, `tns.rs`, `transform.rs`, `intensity.rs` | Per-channel / per-window primitives; no frame channel-count assumptions found |

### 1.7 Tests that encode mono/stereo-only assumptions

Many `#[cfg(test)]` harnesses assert or branch on `channels == 1/2`, especially:
- `rust/src/aac_enc/fpe/tests/*` (e.g. `mod.rs:1110,1183,1253,1300,1394,1407`, `is_ms.rs:1587`, `precision.rs:357,399`, `decision.rs`, `differential.rs`, `xarch_log2.rs`, `m4_2_advance_mirror.rs`, `m4_3_clip_cap.rs`, `f6_tns.rs`, etc.) — mostly per-element 2-channel test fixtures; safe if kept per element, but any tests constructing pulse/flat frames through `StreamEncoder` need multichannel coverage.
- `rust/src/aac_enc/stream_driver.rs:9405` asserts `channels == 1 || channels == 2` in a test/helper.
- `rust/src/aac_enc/psy.rs:3396` test branch `stream.channels == 2`; `psy.rs:2077,2084` construct fake `is_lfe: false`; `block_switch.rs:813` tests `channels == 2`.
- `rust/src/aac_enc/encoder.rs` tests build mono/stereo configs; `m6_migration.rs` tests likely cover API matrix; need add all 10 layouts in MC.4/MC.5.

These are test-only; no production behavior changed. MC.1 should keep mono/stereo byte-identical tests passing.

---

## 2. Reference checkout availability and oracle feasibility

### 2.1 Pinned reference identity

From `docs/reference/fdk-aac-reference-revision.txt`:
- Pinned commit: `f14ad40a574a4132df947d15e9fb14bee91cc8a5`
- Parent: `da00af1ca9624a213fb53c9ac52f6fec55e9b2af`
- Baseline subject: `Reference baseline: legacy FDK AAC implementation and oracle tooling`
- Status: locally validated reference revision; **not a published remote dependency**, no remote repo fetched/pinned. Scope includes `cpp/` legacy tree, `aac-enc.c`/`aac-dec.c`, `tools/enc-oracle/`, CMake etc.
- `docs/reference/using-the-fdk-aac-reference.md`: validates checkout via `rust/tools/check-reference.sh --ref-dir PATH` or `FDK_REF_DIR=PATH`; source must match pin and contain key files (`aacEnc_rom.cpp`, oracle sources, `CMakeLists.txt`, `wavreader.c`, `NOTICE`).

### 2.2 Environment checks performed (read-only)

| Check | Result |
|---|---|
| `FDK_REF_DIR` env var | Unset |
| `/Users/jeroen/Documents/VSCode/fdk-aac/fdk-aac` | Missing |
| `/Users/jeroen/fdk-aac`, `/Users/jeroen/Code/fdk-aac`, `/Users/jeroen/Code/fdk-aac-reference` | Missing |
| `/tmp/fdk-aac`, `/tmp/m5a-build`, session temp `.../T/opencode/fdk-aac-build` | Missing |
| Git object for pinned `f14ad40a…` | `git cat-file -t` fails (object not in this repo) |
| Upstream C/C++ tree in Git history | Present at `99356b5` (`FDK-AAC v3.0.0 (untouched)`), removed at `4c69425`. Has `CMakeLists.txt` and `cpp/`; lacks `tools/enc-oracle/enc_oracle.cpp`. **Not** the pinned private checkout; `check-reference.sh` rejects substitutes |
| Oracle tooling in current repo | `tools/enc-oracle/` exists (README, `enc_oracle.cpp`, probes, extract/validate scripts). Requires a built reference `libfdk-aac` and reference headers |
| Build toolchain | `cmake` (`/opt/homebrew/bin/cmake`), `clang++`/`c++` (`/usr/bin`), `make` present; `ninja` not found |
| Decoders | `ffmpeg` and `ffprobe` present but **broken**: dyld cannot load `/opt/homebrew/opt/x265/lib/libx265.217.dylib` (installed x265 provides `libx265.224.dylib`). No FDK `aac-dec` binary present |
| Reference build artifacts | None found in candidate temp paths |

### 2.3 Feasibility verdict

- **Canonical oracle captures for multichannel are NOT feasible in this environment.** Requirements: owner-provisioned `whepper/fdk-aac-reference` checkout at `f14ad40…` (private credentials; not present), CMake build of `libfdk-aac` + `aac-enc`/`aac-dec`, and then capture runs.
- **Existing `tools/enc-oracle/enc_oracle.cpp` cannot capture multichannel even if the checkout existed**: it explicitly rejects `channels > 2` (`tools/enc-oracle/enc_oracle.cpp:354-360`) and hardcodes a single element (`:452-460`: `encMode = MODE_2/MODE_1`, `nElements = 1`, `elInfo[0].elType = ID_CPE/ID_SCE`, `nChannelsInEl = channels`, `relativeBits = MAXVAL_DBL`). The extract/validate scripts and fixtures likewise assume mono/stereo. **A new/extended oracle probe is required before MC.5 validation**, and must be authorized/kept additive under the reference tooling policy.
- A **non-canonical exploratory build from Git history `99356b5`** could in principle be extracted to `/tmp` (outside repo) and built to probe channel mapping / element ordering, but: (a) it is not the pinned `f14ad40` tree; (b) `check-reference.sh`/CI Tier-B would reject it; (c) `docs/validation-lanes.md:262` says “No substitute tree is accepted”. Any such exploratory output must be labelled non-canonical and cannot serve as acceptance evidence. Not performed in MC.0 (read-only; would create build artifacts).
- `ffmpeg` decode validation is currently blocked by the broken Homebrew x265 dylib; fixing the environment (not done) would be needed for MC.5 independent decode checks, or use the reference `aac-dec`/another decoder once provisioned.

### 2.4 Existing oracle tooling relevant to multichannel

- `tools/enc-oracle/enc_oracle.cpp:364-369` also computes `totalBr`/`nEff` assuming no LFE fixtures and `nEff = channels` (`/* no LFE in fixtures */`).
- `tools/enc-oracle/README.md` documents building `enc_oracle` against the reference build and running deterministic mono/stereo fixtures; there are no multichannel fixture generators (`make_fixtures.py` creates mono/stereo fixtures).
- `rust/tools/check-reference.sh`, `preflight-validation.sh`, `run-reference-validation.sh` are the canonical validation entry points; they all require provisioned `FDK_REF_DIR` and artifacts.

---

## 3. Element ordering research

### 3.1 Source basis

- `rust/src/aac_enc/channel_map.rs:106-135, 174-235` gives counts and `channel_config()` values, matching `channel_map.cpp` table (`cpp/libAACenc/src/channel_map.cpp:139-155` in `99356b5`).
- Upstream `FDKaacEnc_InitChannelMapping` element sequence per mode: `cpp/libAACenc/src/channel_map.cpp:260-350` (in `99356b5`), and `FDK_audio.h:239-248` semantic descriptions.
- Upstream WAV-to-coder channel mapping: `cpp/libSYS/src/syslib_channelMapDescr.cpp:119-156` (`mapCfg*` tables), used by `FDKaacEnc_initElement` assigning `ChannelIndex[ch]` in element order (`channel_map.cpp:186-221`). Note: FDK default `channelOrder` is `CH_ORDER_MPEG` (pass-through; `aacenc.cpp:361`), while the WAV demo uses `CH_ORDER_WAV`; Ferrite's public PCM contract is WAV channel order (`pcm.rs:107-108`, `AACENC_CHANNELORDER=1` equivalent), so the mapping table is relevant.
- Upstream `FDKaacEnc_WriteBitstream` iterates `channelMapping->elInfo[0..nElements-1]` in order (`bitenc.cpp:1202-1244` in `99356b5`), writing each SCE/CPE/LFE then one global fill + `ID_END`.

### 3.2 Element ordering table (all 10 configurations)

`mapCfg*` lists are **coder channel index (element order) → input WAV channel index** from the FDK WAV-order map. “Elements” gives the exact bitstream write order (each arrow ends at global `ID_END`; global fill element, if any, is written after all audio elements and before `ID_END`).

| Layout | Ch | `ChannelMode` | `channel_config()` (ASC/ADTS value) | Elements (write order, before `ID_END`) | WAV-order map `mapCfg[chCfg]` (coder ch → WAV ch) |
|---|---:|---|---:|---|---|
| Mono | 1 | `Mono` | 1 | SCE | `{0}` (mapCfg1 `{0,1}`, n=1) |
| Stereo | 2 | `Stereo` | 2 | CPE | `{0,1}` |
| 3.0 | 3 | `ThreeChannels` | 3 | SCE, CPE | `{2,0,1}` |
| 4.0 | 4 | `FourChannels` | 4 | SCE, CPE, SCE | `{2,0,1,3}` |
| 5.0 | 5 | `FiveChannels` | 5 | SCE, CPE, CPE | `{2,0,1,3,4}` |
| 5.1 | 6 | `SixChannels51` | 6 | SCE, CPE, CPE, LFE | `{2,0,1,4,5,3}` |
| 6.1 | 7 | `SevenChannels61` | 11 | SCE, CPE, CPE, SCE, LFE | `{2,0,1,4,5,6,3}` |
| 7.1 | 8 | `EightChannels71` | 7 | SCE, CPE, CPE, CPE, LFE | `{2,6,7,0,1,4,5,3}` |
| 7.1 rear/back | 8 | `EightChannels71Back` | 12 | SCE, CPE, CPE, CPE, LFE | `{2,0,1,6,7,4,5,3}` |
| 7.1 top-front | 8 | `EightChannels71TopFront` | 14 | SCE, CPE, CPE, LFE, CPE | `{2,0,1,4,5,3,6,7}` |

Semantic element channel descriptions from `FDK_audio.h`:
- `MODE_1_2_2_2_1` (7.1, chCfg 7): `C, LC+RC, L+R, LS+RS, LFE`
- `MODE_6_1` (chCfg 11): `C, L+R, LS+RS, Crear, LFE`
- `MODE_7_1_BACK` (chCfg 12): `C, L+R, LS+RS, Lrear+Rrear, LFE`
- `MODE_7_1_TOP_FRONT` (chCfg 14): `C, L+R, LS+RS, LFE, Ltop+Rtop`

### 3.3 Ordering / configurability findings requiring owner attention

1. **7.1 (`EightChannels71`) semantic order differs from the spec example.** The spec §4.1 example says `SCE(center) → CPE(front L/R) → CPE(side L/R) → CPE(rear L/R) → LFE`. Upstream `MODE_1_2_2_2_1` defines the four-channel-pair sequence as `C, LC+RC, L+R, LS+RS, LFE` and `mapCfg7 = {2,6,7,0,1,4,5,3}` places WAV inputs `{6,7}` in the first CPE, `{0,1}` in the second, `{4,5}` in the third. This must be resolved by owner decision and oracle capture before MC.1 locks the mapping. Do not assume the spec example is oracle-correct.
2. **7.1 top-front LFE is not last.** `MODE_7_1_TOP_FRONT` writes `SCE, CPE, CPE, LFE, CPE`: LFE element precedes the final CPE. The element writer must support LFE in the middle of the sequence, not only at the end.
3. **ADTS cannot carry channel configurations 11, 12, 14.** ADTS `channel_configuration` is a 3-bit field (0–7); FDK's `adtsWrite_EncodeHeader` writes `getChannelConfig(...)` in 3 bits (`tpenc_adts.cpp:218-226` in `99356b5`), and Ferrite `adts.rs:186-190` / `254-258` explicitly rejects `chan_cfg > 7` with `InvalidChannelConfig` (test at `adts.rs:361-372`). `EncoderConfig::audio_specific_config()` uses a 4-bit field and can represent 11/12/14. Therefore:
   - 6.1 (`11`), 7.1 rear (`12`), 7.1 top-front (`14`) cannot be signalled correctly in an ADTS header without a PCE (`channel_configuration = 0` + in-band PCE), which is **out of scope** per spec §5 (“Program Config Element (PCE) for non-standard layouts”).
   - The spec’s “Transports remain ADTS (with optional CRC) and Raw” + success criterion “Both ADTS and Raw transports work for all configurations” conflicts with this for those three layouts. **Owner decision required**: restrict those layouts to Raw (+ASC), extend scope to PCE for ADTS, or redefine layouts.
   - `AdtsError::InvalidChannelConfig` already protects against silently writing a truncated 3-bit value; MC.4/MC.5 must test/document the chosen behavior rather than bypassing this guard.

### 3.4 Input channel-order contract

- Ferrite’s `PcmFeeder` contract is “WAV channel order” (`pcm.rs:107-108`; `docs/aac-enc-m6-api-contract.md:99`). Upstream FDK default is **MPEG order** (`aacenc.cpp:361`), with WAV order requiring `AACENC_CHANNELORDER=1` and the `mapCfg*` tables above.
- Spec §5 lists “Channel remapping or reordering” as out of scope, which is compatible only if input channels are **already in AAC element/coder order** (MPEG ordering). If input remains WAV order (as the existing contract says), multichannel requires the `mapCfg*` mapping into elements—not optional. **Owner decision required**: define multichannel input channel order as either (a) WAV order with FDK `mapCfg` tables, or (b) MPEG/AAC channel order (pass-through) and document the breaking contract for multichannel inputs. Mono/stereo are unaffected either way (map is identity).
- `channel_map.rs` currently has no `mapCfg`/`ChannelIndex` table and no element-sequence table; MC.1 will need to add one (or equivalent) and tests against the upstream table.

---

## 4. Bit reservoir analysis

### 4.1 Current behavior (mono/stereo)

**Constants** (`rust/src/aac_enc/rate.rs`):
- `MIN_BUFSIZE_PER_EFF_CHAN = 6144` bits (`rate.rs:229`, from `aacenc.h:111`) — per effective channel buffer/element capacity.
- `BITRES_MIN = 300` (`:241`, from `aacenc.cpp:117`) — FULL reservoir threshold.
- `GLOBAL_EXT_BITS = 3` (`:235`) — `EL_ID`/`ID_END` bits.
- `CBR_RESERVOIR_BITS_PER_EFF_CHAN = 1024` (`:503`, Q31/baseline CBR).
- `FPE_CBR_RESERVOIR_BITS_PER_EFF_CHAN = 6144` (`stream_driver.rs:142`, FPE CBR).
- `FPE_CBR_MAX_ITERS` etc. (Ferrite FPE CBR policy; see `stream_driver.rs:108-150` comments).

**VBR path**:
1. `derive_qc_init(total_bitrate, avg_bits, n_channels, n_eff, rate, bandwidth, frame_len)` (`rate.rs:435-485`):
   - `average_bits = (avg + 7) & !7`
   - `bit_res = 6144 * n_eff`
   - `max_bits = max(6144 * n_eff, average_bits)`
   - `min_bits = min(0, avg & !7)` = 0
   - `bit_res_mode = FULL` if `max_bits - average_bits >= 300 * n_channels`, else REDUCED/DISABLED
   - `ch_bitrate_el` / `max_bits_el` use only the MODE_1/MODE_2 arm: `n_eff == 1 → (total_bitrate, max_bits)`, else `(total_bitrate >> 1, 2 * (max_bits / n_eff))`.
   - `bit_distribution_mode` always 1.
2. `QcState::new(init.max_bits)` (`rate.rs:2111-2127`; `stream_driver.rs:1850-1852`) sets `bit_res_tot = bit_res_tot_max = max_bits` (for VBR; for CBR starts half full at `cbr_reservoir_bits / 2`).
3. Per frame `stream_driver.rs:3752-3846`: VBR passes `qc_max_bits = init.max_bits`, `qc_avg_bits_arg = init.max_bits`, `qc_max_bits_el = init.max_bits_el`, `relative_bits_el = MAXVAL_DBL`, `BitResMode::Full`; `qc_main_frame_slice` (`rate.rs:2176+`):
   - `bit_res_redistribution(bit_res_tot, bit_res_tot_max, max_bits_per_frame, avg_total_bits_arg, relative_bits_el)` (`rate.rs:1065-1089`): since both args are `max_bits_per_frame`, `total_bitreservoir = min(bit_res_tot, 0) = 0`; single element level = 0.
   - `prepare_grants` (`rate.rs:1107-1123`) subtracts `glob_hdr_bits` (56 or 72 transport header bits), `GLOBAL_EXT_BITS`, `static_bits`, `element_ext_bits`; checks `granted + bit_res_tot >= 0`.
   - `distribute_element_dyn_bits` (`:1091-1101`) gives one element the entire grant.
   - One `distribute_bits` call (`:993-1063`) evolves `DistributeState` (`bits2pe`, PE correction) for the single element.
   - At end-of-frame VBR: `update_fill_bits` (alignment fill only, min 0), `finalize_bit_consumption`, `update_bitres_vbr` re-pins `bit_res_tot = bit_res_tot_max` (`rate.rs:2716-2733`). So VBR reservoir never actually carries between frames in the current port — buffer acts as per-frame ceiling of 6144*n_eff bits.
4. `QcState` keeps only global `bit_res_tot`/`bit_res_tot_max` plus flat channel pools; there is no per-element `bitResLevelEl` / `maxBitResBitsEl` / `grantedDynBits` state.

**CBR path (Ferrite policy, not bit-exact FDK CBR port; documented `config.rs:638-705`)**:
1. `stream_driver.rs:1803-1811` sets `cbr_reservoir_bits = (FPE ? 6144 : 1024) * channels` (currently **total channels**, bug for LFE layouts).
2. `derive_qc_init_cbr(total, avg0, n_channels, n_eff, rate, bw, frame_len, reservoir_bits)` (`rate.rs:539-579`): `average_bits` rounded up 8; `max_bits = average + reservoir`; `min_bits = max(0, average - reservoir)`; `bit_res = reservoir_bits`; `bit_res_mode = FULL` if `reservoir >= 300 * n_channels`; same mono/stereo-only element arm for `ch_bitrate_el`/`max_bits_el`.
3. `QcState::new(cbr_reservoir_bits)` then `bit_res_tot = capacity / 2` (half full) (`stream_driver.rs:1847-1849`).
4. Per frame (`stream_driver.rs:3767-3803`): `reservoir_before = clamp(qc.bit_res_tot, 0, cbr_reservoir_bits)`, `avg_raw_bits = avg_frame_bits - header_bits`, `max_raw_bits = cbr_max_raw_bits(channels, avg_raw_bits, reservoir_before, fpe_cbr)` where FPE clamps to `6144 * channels`; `min_raw_bits = max(0, avg_raw_bits - (cbr_reservoir_bits - reservoir_before))`.
5. `qc_main_frame_slice` CBR branch (`rate.rs:2735-2802`): `update_fill_bits` with `min_raw_bits` floor, `finalize_bit_consumption` with `[min_raw_bits, max_raw_bits]`, retry loop up to 8 times to fit envelope; update `qc.bit_res_tot = clamp(reservoir_before + avg_raw_bits - total, 0, cbr.reservoir_bits)`.
6. FPE CBR adds Ferrite-specific `no_crash_drop`, `spend_to_min`, `spend_max_steps`, `max_outer_passes` policy (`CbrQcParams`, `stream_driver.rs:3783-3800`).

### 4.2 How it fails to scale for multichannel

- **Effective vs total channels**: `stream_driver.rs:1805,1807` multiply by `channels` instead of `effective_channels`; `derive_qc_init`/`derive_qc_init_cbr` calls at `1822-1823`/`1833-1834` pass `channels` as `n_eff`; `cbr_max_raw_bits` cap (`rate.rs:642`) uses `channels`; `b2m/b2e` uses `channels`; `init_bits2pe_factor` uses `channels`. For 5.1, effective = 5 vs total 6; 6.1 = 6 vs 7; 7.1 = 7 vs 8. C reference uses `cm->nChannelsEff` for `bitRes`/`maxBits` and `config->nChannels` only for `BITRES_MIN * nChannels` and PE; see `aacenc.cpp:582-650` in `99356b5`.
- **Per-element grants**: C allocates bit budget across multiple elements using `ELEMENT_INFO.relativeBits` (`channel_map.cpp` init), computes per-element `chBitrateEl`/`maxBitsEl`, then `BitResRedistribution` and `DistributeElementDynBits` across all elements. Ferrite has one element with `relative_bits_el = MAXVAL_DBL` and single-element special cases. Multichannel requires element metadata table, per-element budgets, and per-element reservoir levels.
- **Frame total vs element total**: C checks per-element cap `nChannelsInEl * MIN_BUFSIZE_PER_EFF_CHAN`, while the frame exit matrix compares **summed** `sumDynBitsConsumedTotal`/`sumBitsConsumedTotal` across all elements against total frame available bits. Ferrite's `qc_main_frame_slice` mixes both in one function with one element.
- **Quantization loop coupling**: C's outer `do { for elements { ... } } while (!quantizationDone)` loop adjusts all elements jointly under one `decreaseBitConsumption` direction and one frame-level exit matrix (`qc_main.cpp:901-1120` in `99356b5`). A naive per-element loop calling current `qc_main_frame_slice` independently would diverge in convergence/decisions (and would also repeat frame fill/finalize/reservoir per element). MC.3 must restructure to a frame-level loop over elements, or explicitly decide/document a Ferrite policy deviation (not oracle-exact).
- **CBR policy vs FDK oracle**: Ferrite's CBR is already a custom constrained-bitrate plane built on VBR primitives (docs `config.rs:638-705`), not a port of FDK's CBR branch. “Bit reservoir behavior matches FDK AAC oracle” acceptance (spec §MC.3) needs careful interpretation for CBR vs VBR; owner should clarify which paths are oracle-gated.
- **`bit_distribution_mode`**: C sets 0 for all multichannel modes (over-all-elements bitrate estimation) and 1 for MODE_1/MODE_2; Ferrite hardcodes 1.

### 4.3 FDK per-element relative-bit table to port

From `FDKaacEnc_InitChannelMapping` (`channel_map.cpp:260-350` in `99356b5`), `relativeBits` (Q31 fractions; `MAXVAL_DBL` = 1.0):

| Mode | Element sequence | relativeBits per element |
|---|---|---|
| Mono | SCE | `MAXVAL_DBL` (1.0) |
| Stereo | CPE | `MAXVAL_DBL` (1.0) |
| 3.0 (`MODE_1_2`) | SCE, CPE | 0.40, 0.60 |
| 4.0 (`MODE_1_2_1`) | SCE, CPE, SCE | 0.30, 0.40, 0.30 |
| 5.0 (`MODE_1_2_2`) | SCE, CPE, CPE | 0.26, 0.37, 0.37 |
| 5.1 (`MODE_1_2_2_1`) | SCE, CPE, CPE, LFE | 0.24, 0.35, 0.35, 0.06 |
| 6.1 (`MODE_6_1`) | SCE, CPE, CPE, SCE, LFE | 0.20, 0.275, 0.275, 0.20, 0.05 |
| 7.1 (`MODE_1_2_2_2_1`) | SCE, CPE, CPE, CPE, LFE | 0.18, 0.26, 0.26, 0.26, 0.04 |
| 7.1 rear (`MODE_7_1_BACK`) | SCE, CPE, CPE, CPE, LFE | 0.18, 0.26, 0.26, 0.26, 0.04 |
| 7.1 top-front (`MODE_7_1_TOP_FRONT`) | SCE, CPE, CPE, LFE, CPE | 0.18, 0.26, 0.26, 0.04, 0.26 (LFE at index 3, CPE3 at index 4) |

`FDKaacEnc_InitElementBits` (`channel_map.cpp:369-585` in `99356b5`) computes:
- Per-element `chBitrateEl = fMult(relativeBitsEl, bitrateTot << sc) >> (sc + (element has 2 channels ? 1 : 0))` (SCE/LFE shift `sc_brTot`; CPE shift `sc_brTot + 1`).
- Per-element `maxBitsEl`: for non-LFE elements = `nChannelsInEl * maxChannelBits`; for LFE uses:
  `maxLfeBits = max(2 * fMult(lfeRate, maxChannelBits), 2 * fMult(1.1f/2, fMult(lfeRate, averageBitsTot)))` (approx; see C for exact Q31 ops).
- LFE does **not** add to bit reservoir: `maxBitsTot = maxChannelBits * nChannelsEff`; subtract `maxLfeBits`; divide among effective channels (`/ nChannelsEff`) to get per-channel `maxChannelBits`. For 5.1: `maxBitsTot = 5*maxChannelBits`; 6.1: `6*`; 7.1: `7*`.
- `FDKaacEnc_InitElementBits` switch covers all 10 modes; current Rust `derive_qc_init` only covers 2 arms.

### 4.4 C redistribution details to preserve

- `FDKaacEnc_distributeElementDynBits` (`qc_main.cpp:504-550`): reverse loop `i = nElements-1..0` over audio elements: `granted = max(0, fMultI(relativeBitsEl, codeBits))`, sum `totalBits`; if `codeBits != totalBits`, find max-granted/min-granted audio element and add/subtract the delta to the min element (if positive) or max element (if negative).
- `FDKaacEnc_BitResRedistribution` (`qc_main.cpp:738-786`): two loops over elements: first assigns each `bitResLevelEl = fMultI(relativeBitsEl, totalBitreservoir)` and `maxBitResBitsEl = fMultI(relativeBitsEl, totalBitreservoirMax)` summing `totalBits`/`totalBits_max`; second loop `i = 0..nElements` adds `deltaBits = max(totalBitreservoir - totalBits, -bitResLevelEl)` to element `i`, updating `totalBits`, and similarly for max. Exact iteration order matters if oracle bit-exactness is demanded.

---

## 5. LFE channel handling assessment

### 5.1 Existing structural early-outs and support

| Area | Location | What exists |
|---|---|---|
| LFE flag input | `psy.rs:379-380` (`ChannelInput.is_lfe`), `fpe/orchestrate.rs` uses same `ChannelInput` | Caller can mark a mono channel as LFE |
| LFE window invariant | `psy.rs:574-589`, `fpe/orchestrate.rs:147-158` (D-022 asserts): LFE must enter psy with effective `WindowSequence::Long`; rejects Short LFE (e.g., sync merge) | Guards both Q31 and FPE |
| Block switching | `block_switch.rs:360-369`: `process(fresh, is_lfe)` forces Long, SINE shape, single group `{1,0,0,0}`, freezes analysis history; test `block_switch.rs:597` | Implemented; stream driver does not yet pass `true` (`stream_driver.rs:2301`) |
| Active bands / lowpass | `sfb.rs:177-178` `LFE_LOWPASS_LINE = 12`; `SfbConfig` has `sfb_active_lfe`, `lowpass_line_lfe` (`sfb.rs:205-207,275-294,409-421`); tables `psy_config.rs`/`testdata.rs` load `activeLFE`/`lowpassLFE` | Present in rate config tables |
| Psy band selection | `psy.rs:645-669` and `fpe/orchestrate.rs:211-236`: `active_l = conf.sfb_active_lfe()`, `lowpass_l = conf.lowpass_line_lfe()` when `is_lfe`; same for right channel | Implemented |
| TNS skipped | `psy.rs:865-870`: `if !lin.is_lfe && tns_on`; `fpe/orchestrate.rs:381`; tests `psy.rs:3932`, `fpe/tests/m2_stages.rs:249+`, `m4_3_clip_cap.rs` | Implemented structurally |
| Pre-echo skipped | `psy.rs:1325-1359` (`advance_thresholds(..., is_lfe)`): clip/spreading/PCM floor still run; pre-echo `reset/control/set_enabled` skipped when `is_lfe`; `fpe/thresholds.rs:590-652` same | Implemented structurally; tests `psy.rs:3932`, `fpe/tests/m2_stages.rs`, `m4_2_advance_mirror.rs` |
| PNS (C: no PNS coding for LFE, `noiseNrg = NO_NOISE_PNS`) | `psy_main.cpp:1220-1231` in `99356b5` | Ferrite PNS is off globally (`NO_NOISE_PNS` everywhere), so effectively already matches; no separate LFE branch needed unless PNS enabled later |
| Bitstream | `frame.rs:875,901`: `ID_LFE` accepted with 1 channel, uses SCE element list; `static_bits.rs:119,256,315` LFE shares SCE static-bit logic | Ready |
| `ChannelMode` | `channel_map.rs` includes `SixChannels51`, `SevenChannels61`, `EightChannels71*` with effective channels excluding LFE; `ChannelMode::channel_config()` values | Counts ready |
| Config/rate math | `config.rs` `cbr_bitrate_range` uses `effective_channels`; `nominal_bitrate` multiplies by effective channels; `psy_profile` uses effective channels | Partly ready |

### 5.2 What is missing for full LFE support

1. **No LFE channel identity or element map in `StreamEncoder`**: `stream_driver.rs` stores only flat `channels: usize` and `mode: ChannelMode` (currently only Mono/Stereo set at `1870`). No mapping from channel index to `(element index, element type, is_lfe)` exists.
2. **Hardcoded `is_lfe: false`**: `stream_driver.rs:2341` and `2348` (the only production `ChannelInput` constructions) always pass false; `block_switch.rs` call `sw.process(fr, false)` at `stream_driver.rs:2301` always passes false. Therefore LFE never gets LFE-specific bands/lowpass/TNS/preecho/block-switch behavior.
3. **No LFE element in bitstream**: `stream_driver.rs:4031` selects only `ID_CPE`/`ID_SCE`; `ID_LFE` is never produced by the stream driver. `frame.rs` supports writing `ID_LFE` if passed, but caller never builds it.
4. **Reservoir/bitrate math counts LFE as an effective channel**: `stream_driver.rs:1805,1807,1822-1823,1840` and `rate.rs` use total `channels`; LFE must be excluded from `n_eff` and given its own `relativeBits`/`maxBitsEl` via `InitElementBits` (see §4.3-4.4). Also `psymain` C uses LFE active bands and LFE lowpass for LFE element; current `tables`/`ch_bitrate` selection in `with_config` uses one `ch_br` for all channels/elements (need per-element selection — LFE element has its own bitrate via `chBitrateEl` and `maxBitsEl`).
5. **Per-element psy/PE/QC state**: `ats` and `dist` are single per stream (`stream_driver.rs:1632-1633`); C has per-element `adjThrStateElem[i]`, `psyElement[i]`, `qcElement[i]`; LFE element needs its own ATS/PE/QC element lane (and its own `PsyChannel`/`FpeChannel` indexed by its channel index). `psy.rs`/FPE `process_pair` can handle LFE as a 1-channel call with `is_lfe=true`; stream driver must call it per element.
6. **LFE tests**: `psy.rs:3932` and FPE tests exercise LFE structural paths only at unit level; no end-to-end fixture exists (`enc_oracle.cpp:365` explicitly assumes no LFE). MC.2/MC.5 need new LFE signal fixtures and decode checks (when reference/decoder available). Also existing D-022 tests (`psy.rs:3417-3634`, FPE equivalents) should be extended through StreamEncoder.
7. **Potential `SfbConfig` table coverage**: fields exist and are loaded from committed testdata; verify both 44.1/48 kHz entries are populated and `PsyTables::for_rate` selects the right long/short LFE band counts (unit check recommended in MC.2 before wiring).

---

## 6. Recommended priority order for MC.1+ sub-milestones

The spec lists MC.1..MC.6 but leaves sequencing details open. Recommended implementation order, with prerequisites:

0. **Prerequisites / owner decisions before MC.1 coding (or at MC.1 start):**
   - Confirm element ordering and channel mapping for all 10 layouts, especially 7.1 (`MODE_1_2_2_2_1` semantic order vs `mapCfg7`) and 7.1 top-front LFE-before-last-CPE.
   - Decide multichannel input channel-order contract (WAV order + FDK `mapCfg`, or MPEG order pass-through) and reconcile with spec §5 “Channel remapping or reordering out of scope”.
   - Decide ADTS handling for channelConfig 11/12/14 (Raw-only? PCE out of scope contradiction?).
   - Provision pinned reference checkout and authorize building/extending `enc_oracle` for multichannel (new probe, fixture generator) — otherwise MC.1 ordering acceptance must be source-verified only and marked as not oracle-confirmed.
   - Fix/locate a decoder for validation (`ffmpeg` is currently broken; or FDK `aac-dec` from reference build).

1. **MC.1 — Core structural refactor + multi-element writer** (foundation):
   - Split `MAX_CHANNELS` (8) vs `MAX_ELEMENT_CHANNELS` (2), introduce `ElementDesc`/`ChannelLayout` table (`ChannelMode` → ordered elements with channel indices and `is_lfe`), and add unit tests against upstream `mapCfg`/mode table.
   - Generalize `frame.rs::write_raw_block` to element slice (loop + summed static/dyn accounting + global fill/END); keep mono/stereo bytes identical.
   - Refactor `stream_driver.rs` frontend/S1/S2/S5/S6/S8 to iterate elements, with per-element state (`AtsElement`, `DistributeState`/per-element, QC inputs/outputs), keeping mono/stereo path byte-identical. This is likely larger than the spec’s MC.1 file list suggests (“`frame.rs`, `bitenc.rs` (if needed)”); consider splitting MC.1 into **MC.1a multi-element writer** and **MC.1b element-aware stream driver** (each requiring owner authorization if governance requires per-sub-milestone ODs), or absorb the stream-driver structural work into MC.2/MC.3 as needed. Report this scope observation to owner.
2. **MC.2 — Multichannel psychoacoustic processing**: wire per-element `ChannelInput` (including LFE flag and BlockSwitch LFE), per-element block-switch sync (CPE pair vs SCE/LFE mono), per-element MS/IS and TNS, per-element `PsyChannel`/`FpeChannel`/scratch indexing; verify Q31/FPE parity for each element type; add LFE end-to-end path. (Most `psy.rs`/FPE kernels are already per-element; work is largely plumbing + tests.)
3. **MC.3 — Multichannel rate control**: implement per-element relative-bit table and `InitElementBits` derivations; generalize `derive_qc_init`/`derive_qc_init_cbr`; implement multi-element `bit_res_redistribution`/`distribute_element_dyn_bits`/`DistributeBits`; split frame-level vs element-level QC loop and fill/finalize/reservoir; fix `n_eff` and CBR capacity math; decide CBR oracle policy; add bit-budget tests for 1–8 effective channels.
4. **MC.4 — API extension**: remove `Encoder::new` restriction, `StreamEncoder::with_config` assert, fix `mode` to `cfg.channel_mode()`, update `UnsupportedConfiguration` message, validate all 10 layouts, ASC/ADTS behavior per owner decision; add API construction tests for all 10.
5. **MC.5 — Validation**: independent decode (FFmpeg once fixed, FDK reference `aac-dec` when provisioned), channel-order verification, LFE content verification, mono/stereo byte-identical regression, ADTS/Raw matrix, performance benchmarks, ASC verification.
6. **MC.6 — Docs & release**: update `docs/encoder-integration.md`, `README.md`, API docs, changelog, version bump; update `docs/README.md` and evidence index as needed.

---

## 7. Risks and blockers

| # | Risk / blocker | Severity | Evidence / impact | Mitigation / owner action |
|---|---|---|---|---|
| R1 | **Pinned reference checkout unavailable**: `FDK_REF_DIR` unset, no candidate path, pinned commit object absent; `check-reference.sh` cannot pass | High (blocks oracle-capture acceptance in MC.0/MC.1/MC.3/MC.5) | §2.2; `docs/validation-lanes.md:262` rejects substitutes | Owner provisions `whepper/fdk-aac-reference` at `f14ad40…` (credentials) and builds `libfdk-aac`, `aac-enc`, `aac-dec`; otherwise explicitly waive oracle gating for MC.1 and rely on source-derived tables + decode validation later |
| R2 | **Oracle tooling doesn't support multichannel**: `enc_oracle.cpp` rejects `channels > 2` and hardcodes single element; extract/fixture scripts assume mono/stereo | High | §2.3-2.4 | Authorize additive multichannel probe/fixture support in reference tooling; keep mono/stereo oracle outputs unchanged |
| R3 | **Element ordering 7.1 conflict**: upstream `MODE_1_2_2_2_1` semantic order (`C, LC+RC, L+R, LS+RS, LFE`) and `mapCfg7` differ from spec §4.1 example (`CPE(front), CPE(side), CPE(rear)`); oracle cannot confirm yet | High (wrong ordering → undecodable/mis-mapped audio) | §3.2-3.3; `FDK_audio.h:239-248`, `channel_map.cpp:260-350`, `syslib_channelMapDescr.cpp:127-134` | Owner decision + oracle capture; encode channel-mapping table tests from upstream `mapCfg`; don't lock spec example without verification |
| R4 | **ADTS 3-bit channel_configuration cannot signal 11/12/14** (6.1, 7.1 rear, 7.1 top-front); spec requires ADTS for all configs but PCE is out of scope | High (spec contradiction; `adts.rs` currently rejects >7) | §3.3; `adts.rs:189,257,361-372`; FDK `tpenc_adts.cpp` 3-bit write | Owner decision: Raw-only for those three layouts, or authorize PCE (scope change), or redefine supported matrix; update spec acceptance criteria |
| R5 | **Input channel order contract conflict**: Ferrite PCM contract says WAV order, FDK default is MPEG order; spec says channel remapping/reordering out of scope. Multichannel needs a defined mapping (FDK `mapCfg`) unless input is pre-ordered | High | §3.4; `pcm.rs:107-108`, `m6-api-contract.md:99`, `aacenc.cpp:361`, `syslib_channelMapDescr.cpp` | Owner decides contract; add explicit layout/mapping metadata and tests; document mono/stereo unchanged (identity) |
| R6 | **Scope surprise: structural work extends beyond MC.1 file list**: `MAX_CHANNELS`, per-element state, stream-driver stage loops and rate-control frame/element split affect `stream_driver.rs`, `rate.rs`, `fpe/mod.rs`, `psy.rs` much more than “multi-element writer” | Medium-High (authorization/schedule) | §1.2-1.4; `stream_driver.rs` 11k lines with many flat-channel assumptions | Split MC.1 into sub-steps or explicitly authorize structural refactor scope in OD-MC-1; keep byte-identical regression gate at every step |
| R7 | **Bit-reservoir/rate-control mismatch**: current `derive_qc_init` only mono/stereo arms, total vs effective channel bugs, single-element redistribution/grant and frame fill/reservoir; naive per-element loop diverges from FDK | High (quality/validity, oracle mismatch) | §4.1-4.4 | Implement per-element table + multi-element redistribution exactly; oracle comparison of element grants/levels (needs R1/R2); clarify CBR oracle expectations |
| R8 | **Q31/FPE lockstep**: both engines must support multichannel; Q31 is reference but FPE default; per-element ATS/PE/QC wiring and FPE lane sizing may diverge | Medium | Spec §4.5/§6; `fpe/mod.rs` fixed arrays; `stream_driver.rs` engine dispatch | Update both engines in same step; differential tests across element types (mono SCE, CPE, LFE) and all layouts; keep Q31/FPE lane sizes in sync |
| R9 | **ffmpeg/ffprobe broken** (missing `libx265.217.dylib`; installed x265 is `libx265.224.dylib`); no FDK `aac-dec` present | Medium (MC.5 decode validation) | §2.2 | Fix Homebrew/link environment or provision reference build `aac-dec`; do not rely on current ffmpeg until verified |
| R10 | **LFE not wired**: `is_lfe:false` hardcoded, BlockSwitch LFE flag unused, no `ID_LFE` emitted, LFE excluded from effective channels not applied | High (LFE fixtures wrong) | §5.1-5.2 | Wire LFE in MC.2 and rate math in MC.3; add specific LFE tests (`psy`, BlockSwitch, static bits, bitstream, full stream) |
| R11 | **Ferrite CBR is custom, not FDK CBR**: spec MC.3 acceptance says “Bit reservoir behavior matches FDK AAC oracle” but CBR policy was deliberately invented in Ferrite (`config.rs:638-705`) | Medium (acceptance ambiguity) | §4.2; docs `aac-enc-vbr5-profile.md`/`config.rs` CBR docs | Owner clarifies oracle gate applies to VBR port/redistribution and not custom FPE CBR heuristics, or defines expected CBR behavior separately |
| R12 | **`EncoderConfig` already accepts multichannel but `Encoder` rejects; incidental API asymmetry** | Low-Medium (tests/users may see config accepted then constructor failure; error message says mono/stereo only) | `config.rs:953-987` vs `encoder.rs:629-631` | MC.4 handles cleanly; add tests showing accepted configs until enabled, then all 10 succeed; consider doc note temporarily |
| R13 | **`bit_res` VBR behavior current port pins reservoir full; C VBR semantics differ in general (bitResMode/updateBitres)** | Medium (oracle parity) | `rate.rs` header/docs (`rate.rs:144-165`, `2716-2733`) | Verify against oracle for multichannel VBR-5; document policy/per-mode behavior; don't assume reservoir carry-over matches C without capture |
| R14 | **Existing tests/docs assume mono/stereo and byte-identical gates** | Medium (regression management) | §1.7; `stream_driver.rs:9405` etc. | Keep mono/stereo regression gate; add parameterized multichannel tests; update fixtures carefully without weakening existing gates |

---

## 8. Files and evidence inspected

- Spec/context: `docs/aac-enc-multichannel-spec.md`; reference docs `docs/reference/fdk-aac-reference-revision.txt`, `docs/reference/using-the-fdk-aac-reference.md`; `docs/validation-lanes.md` (relevant sections); `docs/aac-enc-m6-api-contract.md` (channel-order note).
- Rust production code: `rust/src/aac_enc/encoder.rs`, `stream_driver.rs`, `frame.rs`, `rate.rs`, `psy.rs`, `psy_config.rs`, `block_switch.rs`, `config.rs`, `channel_map.rs`, `pcm.rs`, `adts.rs`, `bitenc.rs`, `static_bits.rs`, `sfb.rs`, `pe.rs`, `fpe/mod.rs`, `fpe/orchestrate.rs`, `fpe/thresholds.rs`, `fpe/output.rs`, `fpe/energy.rs`.
- Rust tests (representative search): `rust/src/aac_enc/fpe/tests/*`, `stream_driver.rs` tests, `psy.rs` tests, `frame.rs` tests, `config.rs`/`adts.rs`/`pcm.rs` tests.
- Oracle tooling: `tools/enc-oracle/README.md`, `tools/enc-oracle/enc_oracle.cpp` (channel gate and single-element setup), `rust/tools/check-reference.sh`, `rust/tools/preflight-validation.sh`, `rust/tools/run-reference-validation.sh` (existence/roles; not executed).
- Historical upstream source (read-only via `git show 99356b5:...`): `cpp/libAACenc/src/channel_map.cpp`, `bitenc.cpp`, `psy_main.cpp`, `qc_main.cpp`, `aacenc.cpp`, `cpp/libSYS/src/syslib_channelMapDescr.cpp`, `cpp/libSYS/include/FDK_audio.h`, `cpp/libMpegTPEnc/src/tpenc_adts.cpp`, `tpenc_asc.cpp`.
- Environment: `git status --short`, `git rev-parse HEAD`, `git log -1`, candidate path checks, `which cmake/clang++/...`, `ffmpeg -version` (failed dyld), `git cat-file -t f14ad40…` (absent).

**No production code, config, tests, reference files, or docs other than this new report were modified.**
