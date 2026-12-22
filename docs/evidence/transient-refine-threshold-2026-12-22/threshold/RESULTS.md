# Threshold-lowering scratch experiments (2026-12-22)

Scratch-only bounded experiments. **No files in `/Users/jeroen/Documents/Code/ferrite`
were modified, created, committed, or pushed.** Main repo verified before and after:
`main = origin/main = c69d8a608d017f243557289556d450c00e256e3d` (Ferrite 2.0.2 + docs),
clean tree. All work is under
`/private/var/folders/6h/83xm7ljx4sz5njxdhkjsq53h0000gn/T/opencode/transient-threshold-exp/`.

Scope respected: no ATH or tonality model was resurrected (FPE has neither model in
the `c69d8a6` baseline per the 2026-12-18 perceptual-model removal amendment); all
levers are threshold/spreading/minSNR knobs implemented only in the scratch trace
copy, FPE default path only, Q31 untouched. No Franken code or files were copied.

## Provenance, tooling, and methods

- Tree: `git archive HEAD` (`c69d8a6`) into scratch `repo/` (uninstrumented baseline)
  and `repo-trace/` (observation-only trace instrumentation plus dormant knob
  constants). Modified scratch files retain their original FDK-AAC/Ferrite license
  headers; new `frame_trace.rs` carries the SPDX/Third-Party-Modified-Version header.
- Baseline binary: `work/bin-baseline`, sha256
  `908b8af9f4bf2b4ad3538b6fb725f786e728113bb60f33200c46ffdb92afdf51` (matches the
  archived `transient-refine-exp` baseline binary and reproduces its ADTS/PCM hashes
  on all four signals).
- Decode: `ffmpeg-src/ffmpeg` 9.0.2 scratch binary, sha256
  `23145c58221c5331f57ac2e938030c230326ed9f7e7995062994aacca515a41f`; decode
  output byte-identical to the archived baseline decoded WAVs (`burst`/`castanet`/
  `quiet50`/`stereo` hashes match `transient-refine-exp/work/baseline/dec`).
- Signals (copied read-only from `transient-refine-exp/signals`, hashes match the
  archived evidence): `burst.wav` `b4528f88…f9ae`, `castanet.wav` `cfaf6a69…5b00`,
  `quiet50.wav` `16229bb5…0017`, `burst_stereo.wav` `9d9b3227…15c2`.
- Builds (sequential, shared Cargo lock respected):
  `cd repo/rust && cargo build --release --locked -p aac-convert`, copied to
  `work/bin-baseline`; trace base built in `repo-trace/` and copied to
  `work/bin-trace-baseline` `62ad8c5bf011fbe514fbc7e8e3842798301d9cf591aa3d6b45c98b6dea82bd2a`.
  Trace value-neutrality verified: trace-on and trace-off ADTS byte-identical and
  identical to the uninstrumented baseline on all four signals.
- Each variant built by `scripts/build_variant.py`: resets the trace-instrumented
  base, changes exactly **one constant line**, saves the exact diff, builds, copies
  `work/bin-<tag>`, and runs the same measurement/trace commands.
- Measurement: `scripts/measure.py` (oracle Methods; mono ADTS FPE VBR-6 defaults;
  pooled argmax-lag per encode from `burst`, search 0..5000, applied to burst and
  castanet; burst/castanet pre3 `[-3..0 ms]`, last128, in-burst SNR; quiet50
  `[-25..-5]/[-5..-3]/[-3..0 ms]`, SNR, kbps; stereo per-channel; delivered ADTS
  kbps from bytes/frames). Trace: `scripts/run_trace.py` (verifies ADTS matches the
  measurement run) + `scripts/analyze_trace.py`; results in `results/trace/`.

## Step 0 — MAP (main repo `c69d8a6` file:line)

### (a) Threshold spreading computation

- FPE kernel: `rust/src/aac_enc/fpe/thresholds.rs:259-271` `spreading_max_f` —
  two-pass max-envelope: forward `d = x[i].max(mask_hi[i]*d)`, backward
  `d = x[i].max(mask_lo[i]*d)`. Q31 mirror:
  `rust/src/aac_enc/thresholds.rs:149-161` (`spreading_max`, same law with
  `fmult`).
- Threshold-spreading call site and coefficients:
  `rust/src/aac_enc/fpe/thresholds.rs:604-605` reads
  `conf.mask_factors()` (threshold lane) and `conf.mask_factors_spr()`
  (spread-energy lane); threshold lane call at `:625`
  `spreading_max_f(active, mask_lo, mask_hi, &mut buf[..active])`.
  Factors come from `rust/src/aac_enc/sfb.rs:456-458`
  (`SfbConfig::mask_factors`, tables `SPREAD_LONG`/`SPREAD_SHORT` in
  `rust/src/aac_enc/sfb_tables.rs:702`/`:977`). Each factor is a dimensionless
  fraction in `[0,1)` (max `≈1.0` for adjacent bands); no divisor/ratio form.
  Threshold init ratio: `rust/src/aac_enc/fpe/constants.rs:41` `C_RATIO_F =
  0x02940a10/2^31`; init kernel `fpe/thresholds.rs:172-174`; Q31
  `thresholds.rs:119`/`:130-132`.
- **T1 mechanism:** scaling both mask factors in the threshold-lane call by
  `s<1` (scratch `const SPREAD_SCALE_T1` in
  `repo-trace/rust/src/aac_enc/fpe/thresholds.rs`, dormant `1.0` in the trace base;
  `0.75`, `0.5`, `0.25` variants) reduces the spectral max-envelope contribution
  from louder bands, lowering effective thresholds of quieter bands. Native
  direction: lower `s` = less masking spread = lower thresholds = finer coding
  (predicted pre-attack effect only where a pre-window band's threshold is driven
  by a louder neighbouring band through spreading, rather than its own energy/PCM
  floor/PE floor; spread-energy lane left at 1.0).

### (b) FPE threshold application / threshold_vbr + offset and floor constants

- S1 per-window chain (`rust/src/aac_enc/fpe/thresholds.rs:588-690`
  `advance_thresholds_f`; orchestration calls at `fpe/orchestrate.rs:595`/`:626`):
  clip cap (`clip_cap_f` `fpe/thresholds.rs:226-250`) → threshold spreading
  (`:625`) → PCM floor (`apply_pcm_floor_f` `:313-333`, accumulating `energyShift`)
  → pre-echo control (`:647`) → single boundary write (`:660-664`). Related
  constants: `fpe/constants.rs:41` `C_RATIO_F`, `:62` `MIN_REMAINING_F`
  (`328/32768≈0.01001`), `:67` `MAX_INCREASE_F` (2), `:81` `THR_LD_FLOOR
  = -33/64 = -0.515625`; Q31 literals `thresholds.rs:119-124` (`C_RATIO_Q31`,
  `MIN_REMAINING_Q15`, `MAX_INCREASE`).
- S2 VBR threshold adaptation (FPE float lane):
  `rust/src/aac_enc/threshold_vbr_f64.rs:720-872` `adapt_thresholds_vbr_f64_into`
  called at `stream_driver.rs:3387`; input threshold Ld comes from PE
  (`stream_driver.rs:3363-3381`, `threshold_ld: &pf.threshold_ld[ch]`); avoids-hole
  flag init `threshold_vbr_f64.rs:239-...`; VBR reduction
  `reduce_thresholds_vbr_f64_into` `:540-677` with floor clamp
  `:666-670` (`reduced = reduced.max(lane(MIN_LDTHRESH))`, `MIN_LDTHRESH =
  -0.515625`); enFac re-add `:862-871`; `threshold_pre_enfac` snapshot `:856-861`.
  Input threshold floor also enforced on the stored S1 lane at
  `stream_driver.rs:2488-2492` (`calc_ld_data(v).max(THRESHOLD_LD_FLOOR_Q31)`,
  constant `:261`). S4 consumes final `s2f.threshold_ld`
  (`stream_driver.rs:3576-3585`). Q31 mirror operated unchanged:
  `threshold_vbr.rs:285-332` `adapt_min_snr`, `:992-1152`
  `reduce_thresholds_vbr_impl` (`:1149` floor).
- Ld definition: `rust/src/aac_enc/ld_float.rs:65-71`
  `ld_f(x) = log2(x)/64` on linear fraction `x` (threshold/energy); hence energy dB
  = `192.66·Ld` (`10·log10(2^64)`), and a threshold energy change of `ΔdB` is
  `ΔLd = log2(10^(−ΔdB/10))/64 = −0.005190512…·ΔdB`.
- **T2 mechanism:** add a fixed Ld delta to final FPE S2 thresholds after enFac,
  clamped at the existing floor `MIN_LDTHRESH` (`-0.515625`), in
  `threshold_vbr_f64.rs` (`const THR_OFFSET_LD_DELTA_T2`, dormant `0.0`).
  Values: `-0.0077857689723922555` (≈−1.5 dB energy),
  `-0.015571537944784513` (≈−3 dB), `-0.031143075889569022` (≈−6 dB). Direction:
  negative delta lowers thresholds handed to S4/SCF, forcing finer quantization
  (more bits to detail) without changing enFac or Q31. Predicted pre-attack effect:
  direct lower effective threshold in pre-attack windows; if it merely refines
  existing quantized lines and does not cross the zero-quantization threshold in
  pre-window groups, coded-band counts and pre-echo stay unchanged.

### (c) minSNR requirement path and semantics

- Snapshots: `MINSNR` arrays in committed `cfg_*.txt` (e.g.
  `rust/src/aac_enc/testdata/cfg_48000_112000.txt:8`/`:17`), parsed at
  `rust/src/aac_enc/psy_config.rs:180-191` and loaded `:209-227`; stored at
  `stream_driver.rs:1876-1877` (`min_snr_long`/`min_snr_short`). Per-frame inputs:
  `stream_driver.rs:3282-3291` expands short snapshots per group; FPE lane copy
  `:3296-3310`; passed to S2 `:3363-3374` (`min_snr_ld: &self.scratch.pe_lane.minsnr[ch]`).
- Adaptation in the float lane: `threshold_vbr_f64.rs:181-220` `adapt_min_snr_f64`
  (for bands far below frame-average energy, `db_ratio > msa_start_ratio`, rewrites
  `min_snr[s] = 64·min_snr[s]·red`, bounded by `MSA_LIMIT`; Q31
  `threshold_vbr.rs:285-332`); avoid-hole peak/valley and MS tightening
  `threshold_vbr_f64.rs:239-...` / `330-...` (Q31 `:374-578`).
- **What minSNR does in VBR reduction:** `threshold_vbr_f64.rs:658-665` (Q31
  `:1136-1145`): after VBR lifts the threshold to `reduced`, if
  `reduced - en_ld > m[s] && a[s] != NO_AH`, the threshold is clamped to
  `max(m[s] + en_ld, thr_ld)` and the band is marked `AH_ACTIVE`. Thresholds and
  `m` are negative Ld values; `m[s]` is a bound on how far threshold lift may go
  relative to band energy (minimum-SNR / hole-avoidance requirement). Making
  `m[s]` **more negative** lowers the allowed threshold bound = **raises required
  SNR** = finer; making it less negative/positive relaxes it (caps threshold lift
  upward). The knob therefore caps threshold lift while preserving minimum SNR;
  our chosen direction is negative delta.
- **T3 mechanism:** add a negative Ld delta to `out.min_snr_ld` after avoid-hole
  adaptation (after the stereo MS section, before `reduce_thresholds_vbr_f64_into`)
  in `threshold_vbr_f64.rs` (`const MIN_SNR_LD_DELTA_T3`, dormant `0.0`). Values:
  `-0.015571537944784511` (+3 dB required SNR = threshold bound factor ×0.708) and
  `-0.031143075889569022` (+6 dB required SNR = ×0.501). All bands shifted
  uniformly after avoid-hole; Q31 untouched. Predicted effect: only bands where
  VBR lift hits the minSNR bound (`min_snr_bound_hits` / `AH_ACTIVE`) get tighter;
  pre-attack attack frames with zero bound hits are predicted unchanged.

### (d) PE control interaction (pre-echo clamp and START reset)

- FPE pre-echo state/kernel: `rust/src/aac_enc/fpe/thresholds.rs:364-552`
  (`FpePreEchoState`), `control` `:480-524`; Q31 mirror
  `thresholds.rs:184-246` (`PreEchoState::control`). Law per window:
  `cap_f = MAX_INCREASE_F(2)·prev_f·2^(-scaling)` (or `(MAX_INCREASE/2)·prev_f`
  in the other branch), `floor_f = MIN_REMAINING_F(328/32768≈0.01001)·t_f`,
  `out = min(t_f, cap_f).max(floor_f)` (Q31 comment `thresholds.rs:215-217`:
  `out = min(c, max(2p, 0.01c))`). This only lowers thresholds and clamps the
  reduction at ~99.9× = **20 dB max**; memorization is pre-clamp.
- Reset discipline: `advance_thresholds_f` STOP-before reset `:637-639` and
  START-after reset `:649-651`; `reset_for_transition` `:449-455` sets
  `prev_f=MAXVAL, prev_scale=0, enabled=false`. Hence a window directly after a
  START reset (window 0 of the first Short frame after Start) runs
  `enabled_at_control=false` and only memorizes (no clamp); trace baseline
  confirms burst f12 window 0 `enabled_at_control=false`, `bands_clamped=0`.
- Baseline trace confirms burst f12 clamp `[0,13,13,13,13,13,9,0]` bands (windows
  1–5 max 20.00 dB, window 6 max 11.99 dB) and castanet f24 clamp
  `[0,5,13,13,9,1,1,1]` (windows 2–3 max 20.00 dB). Since PE control acts on S1
  thresholds before S2, T2's post-S2 offset is not subject to PE clamp; T1's S1
  changes are tiny and PE still clamps identically in the pre-attack windows.

## Baseline trace numbers (pre-attack frames)

Trace instrumentation (`results/trace/baseline-*-trace.json`, raw JSONL in
`work/trace-baseline/`) records per-window S1 threshold mean Ld before/after PE,
clamp counts/dB, per-frame S2 VBR stats (lift/lower counts, minSNR bound hits,
AH_ACTIVE, input/pre-enfac/final threshold mean Ld, minSNR mean), and S4 coded
bands/nonzero lines/max quant/global gain, plus QC crash state. Ld mean is geometric
mean of positive thresholds in the window (`log2(threshold)/64`); 1 Ld unit = 192.66
dB energy.

- **Burst f12 (Short attack, grouping `[4,3,3,1,1]` = 4 groups, windows 3/3/1/1):**
  S1 pre-PE mean Ld per window `[-0.5265, -0.5734, -0.5734, -0.5734, -0.5734,
  -0.3122, -0.2829, -0.2829]`; post-PE `[-0.5265, -0.6772, -0.6772, -0.6772,
  -0.6772, -0.4160, -0.3004, -0.2829]`; clamp bands `[0,13,13,13,13,13,9,0]`
  (window 0 disabled). S2: 0 lifted/39 lowered/0 minSNR bound hits; pre-mean Ld
  `-0.38856`, final mean Ld `-0.38872`; S4: coded bands **39**, nonzero lines
  **326**, max_abs_quant 446, global gain −42, per-group coded bands
  **[0,13,13,13]** (group 0 = windows 0–2 has zero coded bands). Preceding f10/f11
  (Long/Start) have mean Ld `-0.32467` and 0 coded bands.
- **Castanet f24 (Short attack, grouping `[4,3,1,3,1]` = 4 groups, windows
  3/1/3/1):** S1 pre-PE `[-0.4952, -0.5734, -0.5734, -0.2770, -0.2534, -0.2555,
  -0.2535, -0.2532]`; post-PE `[-0.4952, -0.6133, -0.6772, -0.3807, -0.2661,
  -0.2561, -0.2558, -0.2538]`; clamp bands `[0,5,13,13,9,1,1,1]` (window 0
  disabled). S2: 0 lifted/39 lowered/0 bound hits; pre-mean Ld `-0.35349`, final
  mean Ld `-0.35366`; S4: coded bands **39**, nonzero lines **532**, max_abs_quant
  320, global gain −35, group coded bands **[0,13,13,13]**. f22/f23 Long/Start:
  mean Ld `-0.32467`, 0 coded bands. Castanet f25 (Stop after attack, Long):
  46 lifted/0 lowered/15 minSNR bound hits, final Ld `-0.16293`, 46 coded bands
  (793 lines); f118 crash frame (crash=12, 39 coded bands/743 lines).
- **Baseline crash/QuantError counts:** burst 0 crash, castanet 2 crash frames
  `[118,329]` (existing crash-recovery `maxSfb` reduction), quiet50 0, stereo 0;
  no QuantError/invalid frames (all encodes rc 0, all decodes valid). This is the
  B0/C2/Q0/S0 baseline.

## Variants and measurements (VBR-6 mono ADTS, pooled argmax lag; all lag=1600)

All variant binaries differ from baseline and each other (sha256 below); every
variant's decoded PCM differs from baseline on all four signals (liveness sample
diffs in brackets: burst / castanet / quiet50 / stereo): T1-075
`4427/161274/2049/8976`, T1-050 `4671/164706/2890/9486`, T1-025
`5430/165421/2924/11010`, T2-15 `7833/208509/3791/15796`, T2-30
`7904/208329/3839/15916`, T2-60 `7900/205413/3835/15943`, T3-3
`3349/159190/1552/7152`, T3-6 `3989/162837/1645/8380` (baseline 0/0/0/0).
All trace/measurement ADTS matches (`adts_matches_measurement=true`).

### Oracle table (baseline and variants)

Columns: burst `pre3/last128/inSNR/kbps`; castanet `pre3/last128/inSNR/kbps`;
quiet50 `pre3; w-25..-5/w-5..-3/w-3..0; inSNR/kbps`; stereo `ch0 pre3/inSNR,
ch1 pre3/inSNR / total kbps`; crash frames B/C/Q/S; QuantError/invalid frames.

| variant (binary sha256 prefix) | burst | castanet | quiet50 | stereo | crash B/C/Q/S | invalid | verdict |
|---|---|---|---|---|---|---|---|
| baseline `908b8af9` | −28.1/−27.6/7.8/12.1 | −24.7/−24.2/6.8/94.6 | −28.0; −999/−54.1/−28.0; 7.7/10.6 | −28.1/7.8, −28.1/7.8 / 13.2 | 0/2/0/0 | 0 | — |
| T1-075 `2c255077` | −28.1/−27.6/7.8/12.2 (+0.8%) | −24.7/−24.2/6.8/95.0 (+0.4%) | −28.0; −999/−54.2/−28.0; 7.7/10.7 | −28.1/7.8, −28.1/7.8 / 13.3 | 0/2/0/0 | 0 | REJECT |
| T1-050 `b7c4eede` | −28.1/−27.6/7.8/12.2 (+0.8%) | −24.7/−24.2/6.8/95.2 (+0.6%) | −28.0; −999/−54.5/−28.0; 7.7/10.7 | −28.1/7.8, −28.1/7.8 / 13.3 | 0/2/0/0 | 0 | REJECT |
| T1-025 `93145138` | −28.1/−27.6/7.8/12.2 (+0.8%) | −24.7/−24.2/6.8/95.2 (+0.6%) | −28.0; −999/−54.5/−28.0; 7.7/10.7 | −28.1/7.8, −28.1/7.8 / 13.3 | 0/2/0/0 | 0 | REJECT |
| T2-15 `e85d7faf` | −28.1/−27.6/7.8/12.5 (+3.3%) | −24.9/−24.3/6.6/101.0 (+6.8%) | −27.9; −999/−54.3/−27.9; 7.7/10.9 | −28.1/7.8, −28.1/7.8 / 13.6 | 0/2/0/0 | 0 | REJECT |
| T2-30 `035c2521` | −28.1/−27.6/7.8/12.9 (+6.6%) | −25.0/−24.5/6.0/107.2 (+13.3%) | −28.1; −999/−54.9/−28.1; 7.8/11.3 | −28.1/7.8, −28.1/7.8 / 14.0 | **0/6/0/0** | 0 | REJECT / INVALID |
| T2-60 `0d4d4c68` | −28.1/−27.6/7.9/13.7 (+13.2%) | −25.4/−24.9/5.6/122.8 (+29.8%) | −28.0; −999/−55.5/−28.0; 7.8/11.9 | −28.1/7.9, −28.1/7.9 / 14.8 | **0/7/0/0** | 0 | REJECT / INVALID |
| T3-3 `8eab43cf` | −28.1/−27.6/7.8/12.2 (+0.8%) | −24.7/−24.2/6.8/95.8 (+1.3%) | −28.0; −999/−54.2/−28.0; 7.7/10.6 | −28.1/7.8, −28.1/7.8 / 13.3 | 0/2/0/0 | 0 | REJECT |
| T3-6 `d14929e1` | −28.1/−27.6/7.8/12.2 (+0.8%) | −24.7/−24.2/6.8/96.9 (+2.4%) | −28.0; −999/−54.5/−28.0; 7.7/10.7 | −28.1/7.8, −28.1/7.8 / 13.3 | 0/2/0/0 | 0 | REJECT |

Delta summary vs baseline:
- T1-075/050/025: burst pre3 0.0 dB, last128 0.0, inSNR 0.0; castanet pre3 0.0,
  last128 0.0, inSNR 0.0; kbps +0.8/+0.8/+0.8% burst, +0.4/+0.6/+0.6% castanet.
- T2-15: burst pre3 0.0, inSNR 0.0, +3.3% kbps; castanet pre3 **−0.2 dB (worse)**,
  last128 −0.1, inSNR **−0.2 dB**, +6.8% kbps.
- T2-30: burst pre3 0.0, inSNR 0.0, +6.6% kbps; castanet pre3 **−0.3 dB (worse)**,
  inSNR **−0.8 dB**, +13.3% kbps; castanet crashes 2→6.
- T2-60: burst pre3 0.0, inSNR +0.1, +13.2% kbps; castanet pre3 −0.7 dB
  (improved but not the advance criterion), inSNR **−1.2 dB**, kbps **+29.8%
  (>25%)**, crashes 2→7.
- T3-3: burst pre3 0.0, inSNR 0.0, +0.8% burst kbps; castanet pre3 0.0, inSNR
  0.0, +1.3% castanet kbps.
- T3-6: burst pre3 0.0, inSNR 0.0, +0.8% burst kbps; castanet pre3 0.0, inSNR
  0.0, +2.4% castanet kbps.

Quiet50 shipped-gate behaviour is preserved in every variant: `w-25..-5` remains
silent (−999), `w-5..-3` −54.2…−55.5, `w-3..0` −27.9…−28.1; SNR 7.7–7.8; no
crash/QuantError. Stereo duplicated burst remains channel-symmetric with unchanged
pre3/inSNR in every variant. All crash frames: T2-30 `[71,118,165,282,329,446]`,
T2-60 `[71,118,165,282,329,376,446]`, all other variants `[118,329]` exactly as
baseline; no QuantError/invalid frames anywhere.

### Trace explanation of the nulls (pre-attack thresholds vs coded bands)

Trace comparison files: `results/trace-comparison.txt`, `results/attack-summary.txt`.

- **PE clamp does not re-raise thresholds; it already clamped S1 thresholds and is
  unchanged.** On burst f12 window 1–5 clamp 13 bands at 20.0 dB and window 0 is
  disabled in every variant; on castanet f24 clamp `[0,5,13,13,9,1,1,1]` unchanged.
  S1 pre/post threshold arrays at f12/f24 are identical across all variants except
  tiny T1 window-level changes (below). T2's post-S2 offset bypasses PE entirely;
  thresholds really do drop at S4 input.
- **T1 (spreading scale):** S1 changes are tiny because attack-frame pre-window
  thresholds are dominated by own energy/PCM floor/clamp, not spectral spread.
  Burst f12: only window 5 moves, pre-PE mean Ld `-0.31221 → -0.31271` (0.75×),
  `-0.31332` (0.5×/0.25×); post-PE `-0.41600 → -0.41650/-0.41711`; windows 0–4,
  6–7 unchanged. Final S2 mean Ld `-0.38872 → -0.38884/-0.38898/-0.38898`; S4
  still **39 coded bands, 326 nonzero lines, groups [0,13,13,13], gain −42**
  (max_abs_quant 446→317, i.e. refinement without occupancy change). Castanet f24:
  final Ld `-0.35366 → -0.35368`; S4 still **39 coded bands, 532 lines, groups
  [0,13,13,13], gain −35, maxq 320**. Across all frames, T1 changed some line
  counts (burst 3 frames, castanet 142–161 frames) but shown coded-band counts
  stayed unchanged and attack pre3/inSNR did not move.
- **T2 (post-S2 threshold offset):** thresholds drop broadly and linearly (floor
  clamping at `-0.515625` limits the mean drop on low-threshold bands):
  per-frame mean final-Ld delta ranges (burst) `-0.00085…-0.00779` (T2-15),
  `-0.00169…-0.01557` (T2-30), `-0.00338…-0.03114` (T2-60); castanet
  `-0.00085…-0.00779`, `-0.00169…-0.01557`, `-0.00338…-0.03114` (all 494 frames
  changed). At burst f12 final mean Ld `-0.38872 → -0.39415/-0.39957/-0.41041`
  (mean threshold drop ≈1.05/2.09/4.18 dB energy); castanet f24 `-0.35366 →
  -0.36019/-0.36673/-0.37980` (≈1.26/2.52/5.04 dB). Yet on both attack frames S4
  keeps **39 coded bands, 326 lines (burst) / 532 lines (castanet), groups
  [0,13,13,13]**; only gain/maxq move (burst gain −42→−44/−44/−47, maxq
  446→508/411/691; castanet gain −35→−38/−38/−41, maxq 320→281/281/371). Other
  non-attack frames add quantized lines/bits (kbps increases), but pre-attack
  group 0 remains zero-coded and pre-echo does not move. T2-30/T2-60 also turn
  castanet crash count 2→6/7 (new crash-recovery frames) and T2-60 exceeds the
  25% kbps cap on castanet.
- **T3 (minSNR stricter):** minSNR bound hits on attack frames f12/f24 are **0**
  in baseline and all variants; changing min_snr_mean (e.g. burst f12
  `-0.03554 → -0.05111/-0.06668`) has zero effect on f12/f24 because no band
  hits the minSNR clamp there. Threshold changes occur only on frames with bound
  hits: burst frames `[13,83,130,177]` baseline; T3-3/T3-6 change 4/5 frames
  (mean final-Ld Δ -0.00310/-0.00438, min -0.00612/-0.01039; e.g. burst f177
  coded bands 30→31, nonzero lines 310→335/334; attack f130 stays 26 coded bands
  and 206 lines). Castanet baseline has 282 frames with bound hits (mostly Stop/Long
  decay frames; attack f24 still 0); T3 changes 280/287 frames (mean Δ final Ld
  -0.00422/-0.00690, min -0.00571/-0.01012) with only small line-count shifts and
  unchanged 46 coded bands on attack/decay examples; attack f24 unchanged. Net
  burst pre3/inSNR and castanet inSNR/pre3 unchanged; T3 is live but cannot reach
  the pre-attack windows because no minSNR clamp triggers there.

## Verdicts (pre-registered ADVANCE criteria)

ADVANCE required: burst pre3 improves ≥3.0 dB OR castanet inSNR improves ≥1.0 dB,
with kbps increase ≤25% on that signal, and zero new crash/invalid frames.

- **T1-075: REJECT.** Null on both advance metrics (burst pre3 Δ0.0; castanet inSNR
  Δ0.0); no crash increase; liveness confirmed.
- **T1-050: REJECT.** Same nulls (Δ0.0/Δ0.0).
- **T1-025: REJECT.** Same nulls (Δ0.0/Δ0.0); produced the same attack-frame trace
  and oracle numbers as 0.5×, still live on decoded PCM.
- **T2-15: REJECT.** Burst pre3 Δ0.0; castanet inSNR −0.2 dB (worse); no crash
  increase; fails advance criteria despite thresholds genuinely dropping.
- **T2-30: REJECT / INVALID.** Burst pre3 Δ0.0; castanet inSNR −0.8 dB; castanet
  crash frames 2→6 (increase); fails validity and advance.
- **T2-60: REJECT / INVALID.** Burst pre3 Δ0.0; castanet inSNR −1.2 dB; castanet
  kbps +29.8% (>25% cap); castanet crash frames 2→7 (increase); fails validity,
  rate cap, and advance.
- **T3-3: REJECT.** Burst pre3 Δ0.0; castanet inSNR Δ0.0; no attack-frame minSNR
  bound hits; fails advance criteria.
- **T3-6: REJECT.** Burst pre3 Δ0.0; castanet inSNR Δ0.0; no attack-frame minSNR
  bound hits; fails advance criteria.

**No variant advanced.** Conditional follow-on gates were therefore not triggered:
no VBR-5/VBR-7 spot-check, no matched-rate SQAM/ViSQOL check (SQAM manifest was
checked as present at `docs/evidence/sqam-matrix-2026-12-18/excerpt-manifest.csv`;
no corpus download performed and no docker/ViSQOL invocation because no variant
advanced), and no listening consideration.

## Artifacts, hashes, and commands

Scratch root: `/private/var/folders/6h/83xm7ljx4sz5njxdhkjsq53h0000gn/T/opencode/transient-threshold-exp/`

- Results JSONs: `results/results-{baseline,T1-075,T1-050,T1-025,T2-15,T2-30,T2-60,T3-3,T3-6}.json`,
  combined `results/combined-results.json` (`8ec5edd6…`), trace summaries/analyses
  `results/trace-<tag>-summary.json`, `results/trace-<tag>-analysis.json`.
- Trace JSONs: `results/trace/<tag>-<signal>-trace.json` (36 files; per-frame
  pre-attack windows, threshold Ld, clamp stats, VBR/minSNR stats, S4 coded bands,
  crash info; raw JSONL retained at `work/trace-<tag>/<signal>.jsonl`).
- Comparison text: `results/trace-comparison.txt` (`ae14f909…`),
  `results/attack-summary.txt` (`1780c2f6…`), `results/tables.txt` (`c1fd5bf7…`).
- Exact diffs (`results/diffs/`): instrumentation
  `instrumented-fpe_thresholds.diff` (`299c2b03…`),
  `instrumented-threshold_vbr_f64.diff` (`8875f0c1…`),
  `instrumented-stream_driver.diff` (`8866ed5f…`),
  `instrumented-aac_enc.diff` (`f48a9028…`); new `frame_trace.rs` sha256
  `07c5de48952f9a3cc1379ad4cc7d05392f748d58bf1cda25071233848635fefd`
  (`base-trace/frame_trace.rs`); variant one-line diffs:
  `variantT1-075-fpe_thresholds.diff` (`65f87f8e…`),
  `variantT1-050-fpe_thresholds.diff` (`c98883d3…`),
  `variantT1-025-fpe_thresholds.diff` (`a6aa8a6a…`),
  `variantT2-15-threshold_vbr_f64.diff` (`caf4b3bc…`),
  `variantT2-30-threshold_vbr_f64.diff` (`53a41627…`),
  `variantT2-60-threshold_vbr_f64.diff` (`a714f178…`),
  `variantT3-3-threshold_vbr_f64.diff` (`52cee325…`),
  `variantT3-6-threshold_vbr_f64.diff` (`6071a2a9…`).
- Binary sha256 prefixes: baseline `908b8af9`, trace-base `62ad8c5b`, T1-075
  `2c255077`, T1-050 `b7c4eede`, T1-025 `93145138`, T2-15 `e85d7faf`, T2-30
  `035c2521`, T2-60 `0d4d4c68`, T3-3 `8eab43cf`, T3-6 `d14929e1` (full hashes in
  `results/combined-results.json` / `results/tables.txt`).
- Representative commands (scratch root):
  - `git archive HEAD | tar -x -C repo`; `git archive HEAD | tar -x -C repo-trace`
  - `cd repo/rust && cargo build --release --locked -p aac-convert && cp target/release/aac-convert ../work/bin-baseline`
  - `python3 scripts/build_variant.py T1-075 fpe_thresholds "const SPREAD_SCALE_T1: f64 = 1.0;" "const SPREAD_SCALE_T1: f64 = 0.75;"`
  - `python3 scripts/build_variant.py T2-30 threshold_vbr_f64 "const THR_OFFSET_LD_DELTA_T2: f64 = 0.0;" "const THR_OFFSET_LD_DELTA_T2: f64 = -0.015571537944784513;"`
  - `python3 scripts/build_variant.py T3-6 threshold_vbr_f64 "const MIN_SNR_LD_DELTA_T3: f64 = 0.0;" "const MIN_SNR_LD_DELTA_T3: f64 = -0.031143075889569022;"`
  - same pattern for T1-050/T1-025/T2-15/T2-60/T3-3
  - `python3 scripts/measure.py work/bin-<tag> <tag> --work work`;
    `python3 scripts/run_trace.py work/bin-<tag> <tag>`;
    `python3 scripts/analyze_trace.py <tag>`; `python3 scripts/compare_traces.py`;
    `python3 scripts/summarize_results.py`
- Final repo state check (end): `/Users/jeroen/Documents/Code/ferrite`
  `git status --short` empty, `HEAD = origin/main = c69d8a608d017f243557289556d450c00e256e3d`;
  no commits, pushes, PRs, or repo files created/modified; no secrets or credential
  material accessed.
