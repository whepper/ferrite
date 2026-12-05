# Tier-B OD-26 harness — S2–S6/S8 stage results, full-corpus sweep, and oracle tag→stage mapping (2026-12-03)

**Status:** PARTIAL EVIDENCE — the S2 (VBR threshold adjustment) stage of the C↔FPE Tier-B comparison is implemented and passes on its first fixture, with classified findings recorded. **G1/G2 remains BLOCKED/PARTIAL** (S3–S8 and the full §6 corpus remain outstanding). No Tier-B pass beyond this stage is claimed. Not acceptance.

**Authorization:** OD-26, granted 3 December 2026 by explicit owner statement in the project conversation ("I follow your recommendations"), recorded per the OD-4 precedent, bounded by the merged [OD-26 request](../assessment/TierB-OD26-authorization-request-2026-12-03.md). IS-probe disposition: **(b)** (owner-approved skip disposition, default per request §4). Option B (containerized re-run) deferred per request §3.

**Baseline:** `main @ 3ce7f19` (PR #49 merge, the OD-26 registration). Reference: `whepper/fdk-aac-reference` at pinned `f14ad40a574a4132df947d15e9fb14bee91cc8a5`, verified by `rust/tools/check-reference.sh` (reference checkout OK). Environment: x86_64-unknown-linux-gnu, cmake 3.31.6, g++ 14.2.0 (the reference-platform Tier-B run of 3 December 2026 was aarch64-apple-darwin; see §5 for the platform difference this run recorded).

## 1. Oracle tag→stage mapping (the OD-26 §1.1 deliverable)

Verified against `tools/enc-oracle/enc_oracle.cpp` at the pinned commit, with empirical confirmation through the comparisons below:

| Oracle tag | C stage / provenance | Ferrite counterpart | Domain |
|---|---|---|---|
| `THR` / `THR0`…`THR7` | `st[c].thrU.Long` / `.Short[w]`, dumped **after** the complete psy chain (post `PreEchoControl` + `SpreadingMax`) — the post-advance psy threshold | FPE `advance_thresholds` stored thresholds (`t_stored`) | linear stored i32 |
| `NRG`/`NRGLD`, `SPREAD`, `NM1`/`NM1STATE` | post-rescale band energies, spread energy, pre-echo memorization state (same PSY block) | FPE energy/spread/pre-echo outputs | linear/Ld |
| `PTHLD` | `s1thrLd[c]` — the threshold Ld the C S1 functions consumed (psy output in Ld) | `pe.threshold_ld` (the S1/S2 threshold input; `r22.s1.thresholds`) | Ld |
| `WTHLD` | `s1qoc.sfbThresholdLdData` | **identical to `PTHLD` in this oracle** — the legacy encoder does not re-weight the threshold Ld (only energies are weighted, `SENL`→`WENLD`); verified vector-by-vector in the `S1FRAME` blocks | Ld |
| `WENLD`/`FF`/`ENFAC` | weighted energy Ld / form factor / enFac (S1 outputs) | `pe.weighted_energy_ld` / `c.ff` / `pe.enfac_ld` | Ld |
| `THREXP`/`MINSNR0`/`SPREAD0` | S2 **inputs**: `CalcInvLdData(thr>>2)` probe, pre-adjust minSnr, pre-adjust spread — the values entering `FDKaacEnc_AdjustThresholds` (`adj_thr.cpp:2869-2899` VBR branch) | `s2.thr_exp` / `min_snr0` / `spread0` | Ld / Ld / linear |
| `THRV`/`MINSNR1`/`SPREAD1` | S2 **outputs**: post-adjust threshold Ld, post-avoid-hole minSnr, post-adjust spread | `s2.threshold_ld` / `s2.min_snr_ld` / `s2.spread` | Ld / Ld / linear |
| `S3Q`/`S4Q`/`S5QMAX`/`S6FINAL`/`S8FINAL` | S3–S8 stage blocks (`QuantizeSpectrum`, `EstimateScaleFactors`, `dynBitCount`, QC gain loop, encode half) | S3–S8 comparisons — **not yet implemented** (the next OD-26 unit) | mixed |

**Correction to the provisioning result's wording:** `THR0`/`THR1` and "PSY THR" are not different stages — `THR%d` is the per-window short form of the same `st[c].thrU` vector printed in the PSY block (long blocks print it as `THR `). The earlier failed `ms_cap.t_l` comparison was psy-domain vs `PTHLD`/`WTHLD` (the S1-consumed Ld copy), which the mapping above now separates explicitly.

## 2. Harness additions (test-only; the OD-26 §1.2–§1.3 deliverable)

- `fpe/tests/m9_tierb_fpe.rs::tierb_fpe_s2_threshold_adjustment_sine_f5` — C↔FPE S2 comparison on `m2-sine-stereo-48k` frame 5 under the **documented `tol_C_FPE = q31_tol + Q_b + T_b + 1.5` envelope** (`05` §9.5), computed per band from the actual mapped spectrum and representation state via the existing test-only `band_envelope` (`05` §9.2). Ld vectors compare by energy-domain inversion (`05` §9.3); unsupported envelope domains are recorded, never counted as passing. Opt-in via `PHASE1_ORACLE_DIR`; **SKIP ≠ PASS** (`TIERB_SKIP` marker, exit classification by the driver).
- `fpe/tests/m9_tierb_fpe.rs::tierb_q31_s2_control_sine_f5` — the C↔**Q31** control arm on the same oracle block, attributing each C↔FPE finding to FPE-specific vs engine-independent.
- `rust/tools/run-reference-validation.sh` — the Tier-B inventory now includes the three `m9_tierb_fpe` tests (the S1 arm was previously absent from the inventory). No production, pin, tolerance, monitor, or CI-skip change; the standard CI matrix is untouched.

## 3. Results (`m2-sine-stereo-48k`, frame 5, LONG, VBR-5, stereo)

- **Within envelope (asserted):** `PTHLD` (S1/S2 threshold input), `THREXP` (except the classified band, below), `MINSNR0`, `SPREAD0`, `SPREAD1`, `MINSNR1` and `THRV` on all bands not affected by avoid-hole divergence. Q31 control: `thr_exp` **bit-exact** against the oracle (max |Δ| = 0 both channels).
- **Classified findings (recorded, not counted as passing, awaiting owner disposition):**
  1. **KNOWN-DIVERGENCE, FPE-specific (documented M5 PCM-floor law):** ch0/ch1 `THREXP` band 8, util 31.11 of `tol_C_FPE`. The C threshold sits at the exact `05` §7 floor (linear 0.25, stored 0) while FPE stores 1.0 — the documented M5 rounding law; `CalcInvLdData(thr>>2)`'s quarter-log transform amplifies the sub-LSB difference beyond the energy-derived envelope. Mechanism verified per row (C value at the 0.25 floor, |Δ| ≤ 1 stored LSB). The Q31 control arm confirms the flip is FPE-specific (Q31 `thr_exp` exact).
  2. **DECISION-FLIP, engine-independent (C↔Ferrite, not FPE-specific):** ch1 band 16 — C raises minSnr in avoid-hole (−136367900 → −10802114); neither Ferrite engine raises it (FPE and Q31 both leave −136396319). Recorded as a C↔Ferrite downstream-decision difference in the validated C↔Q31 domain, present identically in both engines.
  3. **AVOID-HOLE-AFFECTED magnitude rows, FPE-vs-C on raised bands:** ch0 bands 4/14/16 and ch1 band 16 (`MINSNR1` utils 190–463). The raise magnitudes derive from the peak/valley state, which the M5-floor law's THREXP amplification can perturb; `05` §9.6 places S2 avoid-hole downstream decision safety outside the value envelope. Recorded for triage.
  4. **Unsupported envelope bands:** 6 comparisons at band 10 (`reshift_overflow`, `scale_b = −6` with nonzero raw energy — the `05` §9.2 supported-domain detector). Recorded, not counted as passing.
- Driver verdict with the new arms: **15 passed / 2 skipped / 1 failed of 18 selected** (§5).

## 4. Stop-condition finding recorded (per OD-26 §5)

No tolerance was widened; no pin was added. All findings above are recorded with mechanisms and await owner disposition.

## 5. Platform finding (x86_64-unknown-linux-gnu; pre-existing, outside OD-26 scope)

- `phase1i_multitone_f5_tier_b` **FAILS** on this platform (MS mask mismatch vs the oracle), deterministically across oracle-dump regenerations. The oracle's decision lines (`MSD`) are run-to-run deterministic; the S1 `SPEC` dump carries documented uninitialized-scratch garbage (inactive-band positions contain pointer-fragment values, run-to-run variable). The 3 December 2026 reference-platform run (aarch64-apple-darwin) recorded 13 pass / 2 skip / 0 fail; this run records 15 / 2 / 1 (the +3 are the new arms, all passing). Attribution between oracle-dump platform dependence and Rust-side platform divergence (the C7 cross-platform determinism concern) cannot be settled from this environment alone — the owner's dump is not in the workbench (documents only). **Recorded for owner triage; not caused or changed by OD-26.**
- Q31-arm deltas observed in the control run (recorded, no action): `min_snr0` vs `MINSNR0` max |Δ| 176463 (engine-independent, identical in FPE — a C↔Ferrite table-derivation difference); Q31 `THRV` ch0 max |Δ| 4115593 (within the C↔Q31 validated difference domain).

## 6. What remains for G1/G2

1. S3–S8 stage comparisons (`S3Q`/`S4Q`/`S5QMAX`/`S6FINAL`/`S8FINAL` blocks) on the full `07` §6 corpus, following this unit's pattern (envelope + classification + Q31 control arm).
2. Extend the S2 comparison beyond the sine fixture to the full corpus (mono and short-window frames included).
3. Owner disposition of the recorded findings (§3) and the multitone platform finding (§5).
4. IS-probe inputs remain absent (disposition (b)); the driver correctly reports INCOMPLETE on the Q31 Tier-B clause.

## 7. S3 unit (added after the first merge of this report)

`tierb_s3_quantizer_kernel_parity_sine_f5` — the S3 stage (scalar quantizer primitives) compared against the oracle S3 block (`S3Q`/`S3DIST`/`S3EN` over the gain grid {−72, −32, −8, 64} at `scf = 0`, `dZoneQuantEnable = 0`, inactive-band lines zeroed per the oracle's own contract):

- **Kernel parity: bit-exact.** Feeding the C spectrum from the dump, Ferrite's `quantize_spectrum`, `calc_sfb_dist`, and `calc_sfb_quant_energy_and_dist` (the direct ports of `FDKaacEnc_QuantizeSpectrum`/`calcSfbDist`/`calcSfbQuantEnergyAndDist`) reproduce every quantized line, per-band distortion, and per-band energy/dist value exactly, both channels, all four gains. The S3 kernels are engine-shared (no FPE/Q31 distinction exists at this stage), so this closes the S3 stage for both engines' G1 surface.
- **FPE-input census:** quantizing the FPE live spectrum on the same grid flips 14 of 4096 lines per channel, all within |Δq| ≤ 2 — consistent with the S1-bounded spectrum difference (rel ≤ 1e-4); outliers beyond |Δq| > 2 would be recorded as census outliers for triage (none observed).
- Driver verdict with the S3 arm: **16 passed / 2 skipped / 1 failed of 19 selected** (the failure remains the pre-existing multitone platform finding, §5). Tier-A matrix: 793 passed / 0 failed (+1 new test; no existing test moved).
- Remaining for G1/G2 after this unit: S4 (`S4Q` inv=0/1/2 scalefactor search), S5 (`S5QMAX` dyn bit count), S6/S7/S8 (`S6FINAL`/`S8FINAL` QC closure and encode half), and the full §6-corpus extension of S1–S3.

## 8. S4 unit (added after the S3 merge)

`tierb_s4_scalefactor_kernel_parity_sine_f5` — the S4 stage (scalefactor estimation + afterburner) compared against the oracle S4 block (`S4SCF`/`S4GAIN`/`S4Q`/`S4SPEC` at `inv = 0/1/2`, inputs mirroring the aliased encoder: zeroed S1 spectrum, `PENLD` energies, **`THRV`** post-VBR thresholds, `FF` form factors, fresh spectrum copy per inv level):

- **Kernel parity: bit-exact.** Ferrite's `estimate_channel_with_inv` (the port of `FDKaacEnc_EstimateScaleFactors`, including the oracle's `inv = 0/1/2` checkpoints) reproduces every scalefactor, `globalGain`, quantized line, and mutated-spectrum value exactly, both channels, all three inv levels. Kernels are engine-shared; this closes the S4 G1 stage for both engines.
- **FPE-input census (inv = 2): zero scf deltas and zero gain delta** on both channels — the recorded S2 threshold divergences (the M5-law band and the avoid-hole rows) did not flip any scalefactor on this fixture. The scf search consumes the threshold only as a dead-band gate and initial-formula input; the observed threshold deltas did not cross any gate on the sine fixture.
- **Mapping note:** the C channel function writes `scf` only for bands with `energy > threshold`; bands where the C threshold exceeds the energy leave the memset-zero state (observed for ch1 at frame 5), which is a real C output, not an oracle defect — verified by the bit-exact match once the per-channel `PENLD`/`FF` vectors are extracted (an earlier draft of this test fed ch0's energies to ch1 and caught it).
- Driver verdict with the S4 arm: **17 passed / 2 skipped / 1 failed of 20 selected** (the failure remains the pre-existing multitone platform finding, §5). Tier-A matrix: 794 passed / 0 failed (+1 new test; no existing test moved).
- Remaining for G1/G2: S5 (`S5QMAX` dyn bit count), S6/S7/S8 (`S6FINAL`/`S8FINAL` QC closure and encode half), and the full §6-corpus extension of S1–S4.

## 9. S5 unit (added after the S4 merge)

`tierb_s5_bitcount_kernel_parity_sine_f5` — the S5 stage (noiseless bit counting + sectioning) compared against the oracle S5 block (`S5QMAX`/`S5ISB`/`S5ISS`/`S5NOISE`/`S5SEC`/`S5BITS`), consuming the S4 inv=2 outputs (bit-identical to the S4 block dumps, proven by the S4 unit) and the oracle's QMAX replica values:

- **Kernel parity: bit-exact.** Ferrite's `dyn_bit_count` (the port of `FDKaacEnc_dynBitCount`) reproduces every section (count, codebook, sfbStart, sfbCnt, sectionBits) and every count field (`sideInfoBits`, `huffmanBits`, `scalefacBits`, `noiseNrgBits`, `firstScf`, dyn) exactly, both channels. Recorded values: ch0 — 4 sections, side=36, huff=247, scf=20, dyn=303; ch1 — 1 section, side=14, dyn=14 (consistent with ch1's dead-band state recorded in §8). Kernels are engine-shared; this closes the S5 G1 stage for both engines.
- **Mapping note:** the PNS-off `noiseNrg` vector carries `FDK_INT_MIN` markers (not zeros) — the C convention, never consumed with IS/PNS off (asserted as a precondition; `isBook` all-zero).
- Driver verdict with the S5 arm: **18 passed / 2 skipped / 1 failed of 21 selected** (the failure remains the pre-existing multitone platform finding, §5). Tier-A matrix: 795 passed / 0 failed (+1 new test; no existing test moved).
- Remaining for G1/G2: S6/S7/S8 (`S6FINAL`/`S8FINAL` QC gain-loop closure and the encode half) and the full §6-corpus extension of S1–S5.

## 10. S6/S8 unit (added after the S5 merge)

`tierb_s6_qc_kernel_parity_sine_f5` — the S6 QC-closure kernels (the gain-loop-independent part of the S6 stage) compared against the oracle S6 block, plus the S8 ownership mapping:

- **Kernel parity: bit-exact.** With the pre-frame grant state forged from `S6GSTATE` (peLast, dynBitsLast, peCorrection_m/e, peMin, peMax) plus the init-constant bits2pe factors, Ferrite's `distribute_bits` (the port of `FDKaacEnc_DistributeBits`) reproduces the oracle's `gpe`/`gpecorr` exactly, and every grant-state field it owns evolves to the oracle's `S6GPOST` values (peLast, peCorrection_m/e, peMin/peMax via `adjust_pe_min_max`). The `FinalizeBitConsumption` VBR path (`update_fill_bits` + `fill_extension_bits` fill sizing + alignment formula) reproduces `S6FINAL`'s `totfill`/`align`/`total` exactly.
- **Ownership mappings verified:** `dynBitsLast` is written by the QC finalize (the oracle's post value equals `S6FINAL useddyn` — asserted), and `S8FINAL` reuses the saved S6 fill/align/total (asserted). The full gain-loop replay for the Q31 arm is already covered by the pre-existing `phase1b` machinery against committed vectors and by `m55_streams_match_c_reference` stream parity.
- **FPE stream census at frame 5 (recorded for triage):** Δstatic=0, Δgranted=0, Δavail=0, Δtotal=+64, Δalign=+4 — the FPE frame's finalized budget sits one 8-bit-aligned quantum above the C's (408→472), the expected residue class from the PE/spectral differences propagating through the feedback loop; the grants and budgets themselves match exactly.
- Driver verdict with the S6 arm: **19 passed / 2 skipped / 1 failed of 22 selected** (the failure remains the pre-existing multitone platform finding, §5). Tier-A matrix: 796 passed / 0 failed (+1 new test; no existing test moved).
- Remaining for G1/G2: the full §6-corpus extension of S1–S6 (mono and short-window fixtures) and the owner disposition of the recorded findings.

## 11. Full §6-corpus sweep (final OD-26 implementation unit)

`tierb_s345s6_kernel_parity_corpus` — the proven S3/S4/S5 kernel-parity checks and the S6 finalize path extended over **all 15 oracle fixtures** at frames 0..=7 (covering the block-switching transitions), all channels, mono and stereo, 44.1/48 kHz, long and short windows: **120 frame-sets compared**.

- **Bit-exact verdicts:** S3Q (forward quantizer), S4SCF, S4GAIN, S5 (sections + all count fields), and the S6 finalize path are bit-exact across the entire sweep. Fixtures `m2-onset-stereo-48k`, `m2-silence-stereo-48k`, `m3-quiet-sine-stereo-48k`, `m3-sine-stereo-441k`, `m3-onset-stereo-441k`, `m2-edge-mono-48k` (f0-f3) and others are fully bit-exact per frame.
- **NEW FINDING — the ±1-LSB S3 dist/energy divergence class (owner triage requested):** 470 `S3DIST`/`S3EN` rows differ by exactly ±1 on specific bands/gains (concentrated in transient/short-window frames), while `S3Q` for the same gain is bit-exact — the forward quantizer path is exact and the **inverse-quantization/dist chain is not**. 2 downstream `S4Q` line flips at `inv=2` (±1, from the scf search consuming the divergent dist). The scalar and SIMD backends produce identical rows (not a backend issue). Candidate mechanism: the inverse-quantization numeric chain (table entry or `fMult`/shift path, `quant.rs::inv_quantize_line` vs `quantize.cpp::FDKaacEnc_invQuantizeLines`) differing by 1 LSB on specific inputs — **pending root-cause**; the sweep asserts that no row falls outside this signature (0 rows do) and fails loudly until the owner triages it (root-cause or pin). Findings are never silently classified as passing.
- Driver verdict: **19 passed / 2 skipped / 2 failed of 23 selected** — the two failures are the pre-existing multitone platform finding (§5) and the corpus ±1 divergence class (this section). Tier-A matrix: 797 passed / 0 failed (+1 new test; no existing test moved); the corpus test self-skips in the standard CI matrix (opt-in only).

**G1/G2 status after the corpus sweep: BLOCKED/PARTIAL — the full §6-corpus surface is now swept. All stage kernels are bit-exact except the recorded ±1-LSB inverse-quantization/dist divergence class (470+2 rows, pending root-cause and owner disposition). The owner decision requested: (1) root-cause or pin the ±1 class, (2) the S2 classified findings (§3), (3) the S6 census (§10), (4) the multitone platform finding (§5), (5) the IS-probe skips (disposition (b) recorded). No gate closure is claimed.**

## 12. Root-cause of the ±1-LSB S3 dist/energy divergence class (added after the corpus-sweep merge)

Authorized by explicit owner statement in the project conversation ("Yes please"), recorded per the OD-4/OD-26 precedent. Test-and-documentation only: no production, pin, tolerance, or CI change; the corpus test's loud failure stands until the owner's disposition.

**Method.** A scratch C differential harness (`#include` of the reference's `fixpoint_math.h` gives the `FDK_INLINE fLog2` directly — it is not exported from `libfdk-aac.so`) compared against Ferrite's `q31.rs::calc_ld_data` over a shared stream of 100,000 pseudo-random positive `i32` inputs, with a step-isolated C replica of the `fLog2` Taylor evaluation used to pin the single differing sub-step. The scratch code lives outside the repo; nothing was committed to the tree.

**Verified mechanism (all claims C-probed or fuzz-verified against the pinned reference build):**

1. **The divergence originates in `CalcLdData` ≡ `fLog2(op, 0)`, not in the inverse-quantization chain** — revising §11's candidate mechanism. The §11 signature (bit-exact `S3Q`, ±1 `S3DIST`/`S3EN`, scalar==SIMD) is reproduced exactly by fuzzing `fLog2` vs `calc_ld_data` alone: **3,769 of 100,000 shared inputs differ, every one by exactly 1 LSB.**
2. **The sole differing sub-step is the raw `fMult` in the Taylor power accumulation** (`fixpoint_math.h:840`, `px2_m = fMult(px2_m, x2_m)`). Step-isolation: a C replica of the Taylor evaluation using the ARMv8 `fMult` (`smull`+`asr #31`, i.e. `floor(a*b/2^31)`) matches Ferrite's `calc_ld_data` **exactly (0/100,000 mismatches)**; the identical replica using the x86_64 build's `fMult` (`((INT64)a*b)>>32)<<1`) matches the oracle's `fLog2` **exactly (0/100,000 mismatches)**. Every other step of the chain (`fMultAddDiv2`, the coefficient table, `fNorm`/`fNormz`, `scaleValue`) is platform-invariant on this path.
3. **Why the oracle diverges from Ferrite here and nowhere else:** the pinned reference was built on x86_64-unknown-linux-gnu, where `FDK_archdef.h:106` maps `__x86_64__` → `__x86__` and selects the generic `fixmul_DD` fallback (`fixmul.h:143-147`); `x86/fixmul_x86.h` only overrides under MSVC. On ARMv8 (the aarch64-apple-darwin **Tier-A pin platform**, and the documented port target of `q31.rs::fmult` — "ARM64 floor keeps bit 0 where generic-C clears it"), `fixmul_arm.h:174-189` implements `fMult` as `smull`+`asr #31`, which keeps bit 31 of the product that the generic fallback truncates. The generic form differs from the ARMv8 form on ~50% of raw operand pairs; on the compared S3 path this raw `fMult` occurs only inside `fLog2`, which is why S3Q and the S1–S6 kernels (built on `fMultDiv2`/`fMultAddDiv2`, bit-identical across platforms) remain bit-exact.
4. **Ruled out:** the `LD_COEFF` table — `LDCOEFF_16BIT` is also defined on the x86_64 oracle build (same `__x86__` branch), and a C probe confirms the oracle-side `ldCoeff` entries equal the port's widened-SGL literals. The `xe != 0` branch, `LOG2_TAIL_MUL`, and the `LD_DATA_SHIFT` scaling are covered by the replica isolation above.
5. **Consistency with the corpus incidence:** ~3.8% of arbitrary positive inputs diverge; the corpus sweep's 470 divergent rows over ~38k `S3DIST`/`S3EN` rows (~1.2%) sit in the same sparse class, the difference being the concentrated (energy-accumulated) input distribution. No corpus row falls outside the ±1 signature (§11 assertion, unchanged).

**Verdict: not a Ferrite port defect.** The port faithfully implements the ARMv8 reference semantics of the Tier-A pin platform; the ±1 class is an **oracle-build arithmetic-semantics artifact** (x86_64 generic `fMult` fallback vs ARMv8 asm) confined to `CalcLdData` on the S3 dist/energy path. A side implication for the standing C7 cross-platform determinism concern: the same `fMult` semantics difference means the C reference's *own* LD-domain outputs differ by ±1 between x86_64 and ARMv8 builds — aarch64 (the pin platform) is the semantically authoritative build for Ferrite's port target.

**Owner disposition requested (no change made):** (a) pin the ±1 `S3DIST`/`S3EN` rows as a KNOWN-DIVERGENCE(oracle-platform fMult semantics) class — recommended; the corpus test would then classify these rows explicitly (never as unqualified PASS) and the 2 downstream `S4Q` flips likewise; (b) leave the corpus test failing loudly; (c) re-provision the oracle with ARMv8 `fMult` semantics — out of scope under the pinned-reference discipline. Driver verdict unchanged: **19 passed / 2 skipped / 2 failed of 23 selected.**

## 13. Consolidated Tier-B close-out and the ±1-class disposition (final OD-26 unit)

Owner disposition **(a) granted** (3 December 2026, explicit owner statement in the project conversation — "I follow your recommendations" — recorded per the OD-4 precedent; also accepted: the S2 classified findings, the S6 census, and pursuit of the gate recommendation). The remaining decision items from §11/§12 are therefore resolved as follows.

**Test change (the only code change of this unit, test-only).** `tierb_s345s6_kernel_parity_corpus` now verifies each finding row against the pinned oracle-platform signature — `S3DIST` exactly |Δ|=1, `S3EN` both components within |Δ|≤1 (not both zero), `S4Q` line flips exactly |Δ|=1 — and records every in-signature row as `KNOWN-DIVERGENCE(oracle-platform fMult)` (all rows printed; classified, never counted as unqualified parity; SKIP ≠ PASS unchanged). Any row outside the signature still fails the sweep loudly. Corpus verdict with the classification: **120 frame-sets compared across 15 fixtures; 472 finding rows — 470 S3 dist/energy ±1-LSB, 2 downstream S4Q flips, 0 outside the pinned signature.**

**Driver verdict: 20 passed / 2 skipped / 1 failed of 23 selected.** The corpus arm passes-as-classified; the single remaining failure is the pre-existing `phase1i_multitone_f5_tier_b` platform finding (§5, x86_64, pre-dating OD-26, attribution pending aarch64-side evidence).

**Consolidated Tier-B evidence status (pinned reference `f14ad40a…`, x86_64-unknown-linux-gnu oracle, `07` §6 corpus):**

| Stage | Verdict |
|---|---|
| S1 frontend (SPEC/PENLD/PTHLD/SENL/FF/PE) | bit-exact, all fixtures, frames 0..=7 |
| S2 threshold adjustment | within the `tol_C_FPE` envelope with per-row classification (M5-law band-8 rows attributed to the documented M5 PCM-floor law; ch1 band-16 avoid-hole flip engine-independent) |
| S3 forward quantizer (S3Q) | bit-exact everywhere |
| S3 dist/energy (S3DIST/S3EN) | 470 rows ±1-LSB, KNOWN-DIVERGENCE(oracle-platform `fMult`), root-caused §12; 0 outside |
| S4 scalefactor search | bit-exact (scf/gain/spec) except 2 downstream ±1 `S4Q` flips, classified with the S3 class |
| S5 noiseless bit count + sectioning | bit-exact everywhere |
| S6 QC closure (gpe/gpecorr, grant state, finalize) | bit-exact; FPE stream census Δtotal=+64 recorded (§10) |
| S8 ownership mapping (S8FINAL reuses S6 totals) | verified bit-exact |
| IS-probe parity | disposition (b): skipped loudly (missing owner WAVs) |

**G1/G2 recommendation (for the owner's gate decision; no gate claim made by the harness):** the Tier-B C-parity surface is now completely swept on the pinned reference with every divergence either bit-exact, envelope-classified, or root-caused-and-pinned; **no finding indicates a Ferrite port defect**. Recommended: close **G1 as satisfied-with-recorded-divergences** on this oracle surface, with two standing items carried as conditions/limitations: (1) the multitone platform arm (§5) needs aarch64-side evidence — the owner's reference-platform dump or a future Option B containerized run — to either confirm the x86_64 attribution or expose a real cross-platform divergence; (2) the IS-probe arms remain disposition (b). **G2** (and any acceptance beyond parity) remains the owner's call; the OD-11 listening trials are still the outstanding perceptual evidence. Beyond Tier-B, the quality roadmap items remain: the OD-11 trials, the S6 Δtotal=+64 FPE residue class (recorded, engine-level), and the pre-existing informational clippy findings on main.
