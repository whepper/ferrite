# Stage 2 — measurement baseline and bounded artifact investigation (draft plan, rev 2)

**Status: DRAFT FOR REVIEW — NOT OWNER-ACCEPTED, NO IMPLEMENTATION AUTHORIZED.**

This document is a planning draft prepared for owner review. It registers no
decision, closes no gate, authorizes no milestone, and makes no perceptual
claim. This revision (rev 2) incorporates the owner-directed review of the
rev 1 draft (PR #60, commit `7f642e7`); it is documentation-only and does
not authorize WP-A or WP-B. The architecture commitments are unchanged: the
hybrid FPE/Q31 architecture is preserved, the ADR-0005 representation
boundary is preserved, and quality work must earn its way past a measurement
phase.

- Rev 2 drafted against `main @ 7f642e7` (rev 1, unchanged since that commit;
  branch `vibe/stage2-plan-revision-a61fc3`).
- Companion evidence: [FPE INDEX](fpe/INDEX.md), [FPE STATUS](fpe/STATUS.md),
  [M5.b objective quality baseline](aac-enc-m5b-objective-quality-baseline.md),
  [OD-10 objective-metrics report](fpe/evidence/post-m6/FPE-OD10-objective-metrics-report-2026-12-02.md),
  [OD-25 G6 pre-registration](fpe/assessment/M9-OD25-formal-G6-preregistration-2026-12-03.md).

## 0. Scope and non-goals

Stage 2 keeps the hybrid FPE/Q31 architecture and the Q31 selectable
reference. It does **not** propose a second float migration, a masking-model
replacement, HE-AAC, or PNS. Every quality-facing change is deferred until a
reproducible failure is localized by the WP-A instrumentation; WP-B is
entered only after WP-A evidence is reviewed and the owner separately
authorizes it (§5.6). The governing design rule, tightened by review: *a
decision can change only if a changed quantity actually feeds it* (§1).

Non-goals: re-tuning FDK constants, changing VBR policy jointly with any
other surface, and any claim of universal encoder ranking. FDK-AAC 3.0.0
remains a comparison baseline, not a quality ceiling. The FDK software
licence grants no patent licence; any distribution-facing scope expansion
needs its own review and is out of scope here.

## 1. Audited call graph — causal attribution for a value-only candidate

This section records the **audited paths** verified against `main @
7f642e7`. It is not an exhaustive list of every decision that can move under
every conceivable change; unverified or residual claims are labelled
explicitly.

**Scope of the ADR-0005 invariance expectation.** The expectation that
representation decisions (`mdctScale`/`finalShift`/`maxScale`/
`tnsSpecShift`) cannot move applies to a **value-only candidate** — a change
to FPE float arithmetic with identical inputs and identical initial state.
An upstream block-switch change, by contrast, legitimately alters the
transform input and can alter downstream representation decisions. In a
value-only comparison, an unexpected representation-decision change is a
**stop-and-investigate event** (suspected harness or input mismatch), not
automatically a harness defect and never a candidate effect to be reported
without investigation.

**Primary causal comparison.** The primary comparison for attributing any
effect to a Stage-2 candidate is **frozen post-OD-27 FPE vs. candidate FPE**
under a pinned protocol: exact commit SHAs on both sides, build profile and
flags, toolchain (`rustc`/host), input fixtures and their hashes, encoder
settings (VBR mode, rate, channel configuration), input chunking, and the
initial FPE channel state. Q31 is retained as a **contextual control** for
unaffected kernels, and the C oracle as a **numerical comparator** for
unaffected kernels. Existing Q31↔FPE differences (OD-10: bitrate median
−0.07 %, encode time +1.60 %, and the known divergence classes) are
pre-existing and are **not attributed** to any new patch.

### 1.1 Upstream stages — before FPE dispatch (`stream_driver.rs::frontend`)

| Stage | Pinned locations | Finding |
|---|---|---|
| Block switching | `BlockSwitch::process` on raw PCM, `rust/src/aac_enc/stream_driver.rs:1201`; `synchronize_pair`/`mono` `:1205-1207`; window sequences and groupings taken from the switches `:1208-1209`; `block_switch.rs` contains no FPE or psy reference | Block switching runs before the transform and before the Q31/FPE dispatch; FPE arithmetic cannot move it. Distinguish two different things: **choosing** the window grouping (block switch, `:1208-1209`) versus **summing/assembling** values within that already-chosen grouping (the FPE-owned M7.2 grouping/output assembly, §1.2). The block switch chooses; the FPE stage fills. |
| MDCT transform | `stream_driver.rs:1215-1229` | Runs before the dispatch; its outputs are the same for both engines. |
| Q31/FPE dispatch | `stream_driver.rs:1240-1300` (ADR-0001: both arms return the identical output tuple) | The single seam; everything after it consumes the psy products identically. |

### 1.2 Stages inside FPE orchestration (`fpe/orchestrate.rs`)

| Stage | Pinned locations | Inputs (verified) | Causal note |
|---|---|---|---|
| TNS **detection** | `tns::detect` (`rust/src/aac_enc/tns.rs:721`), called per window at `orchestrate.rs:449-476` on `ws.q_l`/`ws.q_r` | The **Q31 stored-domain spectrum** (`merged_autocorr_fixed` exact integer autocorrelation; the float Schur stage consumes exact i32→f64/2³¹ fraction ratios) plus the `TnsConfig` selected by window sequence (`orchestrate.rs:160-174`) | Detection does **not** consume the float energy lane or the thresholds. A float threshold/energy change after detection cannot move TNS activation in the same frame. Cross-frame dependency: `detect`'s read set at entry is the current spectrum and config; the `TnsChannel` entries it writes are re-initialized per window at entry (`tns.rs:732-742`). No cross-frame read was located in the audited code; this claim is **unverified beyond the audited read set** and the tracer must confirm it empirically on long streams. |
| TNS **encode / filter application** | `psy::tns_encode_channel` (`rust/src/aac_enc/psy.rs:1135`), called at `orchestrate.rs:513+` (unchanged Q31 call; mirror-then-replace discipline, `orchestrate.rs:498-508`) | Consumes and **mutates** the thresholds (`thr: &mut [Vec<i32>]` — threshold quartering, in-loop `thr[0][..active]` mutation), filters the spectrum, updates Q remap/maxScale state | This stage **consumes** thresholds, so FPE threshold arithmetic feeds the quartered thresholds and the filtered spectrum that downstream stages see. It is downstream of detection within the same frame. |
| TNS **energy recomputation** | `fpe_energy::tns_recompute_energy_into` (`orchestrate.rs:528-540`; right-channel mirror likewise) | The TNS-filtered spectrum, band offsets, `maxScale`, `nrgScaling` | Float since FPE-3.2; replaces the recomputed energies/Ld only. |
| Threshold advance (clip, spreading, spread-energy, PCM floor, pre-echo) | `fpe/thresholds.rs::advance_thresholds`; stage table `orchestrate.rs:57-73` | Energies and the persistent `FpePreEchoState` (OD-27 C2, stored-`05` §7 history) | The core float threshold chain, including the OD-27 seam cleanup. All FPE value changes land here first. |
| MS energies | M7.1 float MS energies; short blocks use the FPE-owned `GroupedOutput` vectors (M7.2 grouping/output assembly) | Rescale-stage band energies | Float; feeds the downstream MS decision. |
| Grouping / output assembly | M7.2, `orchestrate.rs` grouping stage | The block-switch-chosen grouping (§1.1) | FPE sums/assembles **within** the chosen grouping; it cannot change the grouping itself. |

### 1.3 Downstream consumers — decisions that consume FPE products

| Decision | Consumer | FPE-fed inputs | Pinned locations |
|---|---|---|---|
| Intensity stereo (IS mask/digest) | `intensity_stereo` (`rust/src/aac_enc/intensity.rs:443`) | `e_stored`, `t_stored`, `spread`, `e_ld`, `t_ld` | called at `stream_driver.rs:1481`; operand capture `:1478-1502` |
| MS (mid/side) mask/digest | MS decision block | `MsOutput` mid/side energies (M7.1); short-block `GroupedOutput` vectors (M7.2) | `stream_driver.rs:1416-1430, 1490-1560` |
| S2 VBR threshold adaptation | `adapt_thresholds_vbr` (`rust/src/aac_enc/threshold_vbr.rs`) | psy thresholds | `stream_driver.rs:1791` |
| Perceptual entropy (PE) → rate control | `pe_calculation` (`rust/src/aac_enc/pe.rs:584`) | `threshold_ld: &c.t_ld`, energies, MS mask | `stream_driver.rs:1657`, input `:1629` |
| S4 scalefactor / codebook search | `estimate_scale_factors_channel_reuse` (`rust/src/aac_enc/scf.rs`) | `energy_ld`, `threshold_ld: &s2.threshold_ld[ch]`, form factor | call `stream_driver.rs:1900`, input `:1883`; boundary comparisons `scf.rs:660`, `:1518`; near-threshold `fmult(THIRD, …)` arithmetic `scf.rs:1230-1238` |

This table is the audited attribution map for Stage-2 candidates. A
value-only FPE candidate may claim an effect only on §1.2/§1.3 rows. The
near-boundary `fmult(THIRD, …)` arithmetic at `scf.rs:1230-1238` is where a
small threshold change is most likely to cross a decision comparison; the
tracer must report signed margins there (§3.3).

## 2. Observable-outcome comparison rules (replacing the "benign flip" rule)

Rev 1's "benign flip" classification is withdrawn. A one-LSB flip is **not**
automatically benign; "near tie" is a diagnostic label, not a severity
judgment. The revised rules compare **observable outcomes**:

1. **Complete access units.** Every comparison covers complete AAC access
   units through flush (including priming and tail frames), compared
   **byte-for-byte or by content hash** over the full access unit —
   spectral data included, and equal-length changes included. Matching bit
   counts or side information alone does not establish equality. Transport
   bytes (ADTS headers) are accounted **separately** from payload bytes
   (raw data); a transport-only difference is recorded as such and does not
   count as a payload change.
2. **State tracing across frames.** The comparison traces state along the
   selected path across frames. The **first local value or decision
   difference** is recorded separately from the **first changed access
   unit**; an unchanged frame can precede later divergence, so a
   frame-local diff that shows no access-unit change at frame *n* is not
   evidence that divergence ended.
3. **Signed margins.** At a decision boundary, the trace reports the
   **signed margin in the units of the actual comparison** (e.g. stored
   LSB for `energy_ld[s] − threshold_ld[s]` at `scf.rs:660`; the `fmult`
   domain at `scf.rs:1230-1238`), not a normalized or absorbed value.
4. **Three outcome classes**, stated per stream:
   - (a) *no access-unit change observed on this stream* (under the pinned
     protocol, through flush);
   - (b) *access unit changed, but aligned decoded PCM and presentation
     timing matched on this stream* (delay-compensated comparison against
     the frozen decoder build; includes the equal-length
     spectral-payload-representation case);
   - (c) *decoded output or timing changed*.
   Class (a) or (b) on a finite corpus is **not** a universal proof of
   safety; every statement of (a)/(b) carries "on this stream, under this
   protocol". Class (c) is a candidate effect requiring the §5 track gates
   before any promotion.

### 2.1 Required positive controls for the WP-A harness

The harness is not ready to evaluate candidates until it demonstrates both
controls (described here; **not** implemented by this document):

- **PC-1 (equal-length payload change):** an equal-length access unit whose
  spectral payload differs (e.g. a single altered spectral line) must be
  detected as a class-(b)-or-worse difference. A harness that compares only
  bit counts or side information fails this control.
- **PC-2 (delayed divergence):** a case where an earlier local divergence
  (e.g. a band-level threshold difference at frame *n*) reaches the
  payload only in a later access unit. The harness must report the first
  local difference and the first changed access unit as separate, ordered
  events. A harness reporting only access-unit equality fails this control.

## 3. WP-A — small first deliverable (no model change)

**Goal of the first deliverable:** a frozen baseline, complete payload
accounting, one pinned non-FDK decoder, and an end-to-end trace for **one**
hypothesized failure path chosen at WP-A authorization. The remaining rev 1
trace fields (attack-timing context, per-band noise, pre-onset error for the
full corpus) become an **optional backlog**, not prerequisites.

### 3.1 Frozen baseline and payload accounting

- Freeze and record on both sides of every comparison: exact commit SHA,
  `PsyEngineKind`, build profile/flags, toolchain, fixture hashes, encoder
  settings, input chunking, and initial FPE state. The frozen FPE reference
  for causal comparisons is post-OD-27 `main @ 7f642e7` (OD-27 merged as
  `04b1200`, PR #58; docs PR #59/#60).
- Account **actual payload bits per frame** (raw data bytes; ADTS transport
  reported separately), per item and per frame, following the M5.b
  payload/header split. Report per-item deltas and worst items, not only
  corpus means.

### 3.2 Decoder roles — interoperability ≠ conformance

- `aac-dec` (the repo's C reference build) is an **FDK-lineage decoder
  check**, retained from the M5.a/M5.b discipline (exit 0 and empty
  stderr). It is *not* an independent interoperability witness.
- The first WP-A deliverable requires **one separately implemented (non-FDK)
  AAC-LC decoder** for the generated-stream interoperability check, with
  its version, build, and invocation recorded. If such a decoder cannot be
  provisioned (licensing, availability, reproducibility), the requirement
  is **reported as unmet and escalated to the owner**; the FDK decoder is
  not quietly substituted, and no interoperability claim is made.
- Structural checks (frame count, priming/tail length, ADTS header
  conformance), decoder acceptance, and any formal standards-conformance
  work are **reported separately**. A clean decode and a green differential
  suite do not establish full AAC-LC conformance; conformance work is out
  of scope for the first deliverable and would need its own registration.
- For the selected failure path, the deliverable specifies how priming,
  tail, decoded-sample alignment (delay-compensated, against the frozen
  decoder), and actual payload bits are checked — per §2's outcome classes.

### 3.3 Trace for the selected path

For the one selected failure path, the trace records the §2 quantities at
the §1.2/§1.3 seams: signed margins at decision comparisons, the first
local difference, the first changed access unit, per-band threshold/energy
values at the seam, and actual frame payload bits — for both the frozen FPE
reference and the candidate arm under identical settings.

## 4. Discovery, screening, confirmation — separated

- **Development items** are used for diagnosis. The hypothesized failure is
  characterized on them freely.
- A **separate screening set** replicates the finding: the target artifact
  must reproduce on **at least two screening items** before any
  audible-artifact fix is proposed. Once screening items have informed
  candidate selection, they are **not** confirmatory holdouts and are never
  reported as such.
- A **confirmatory set** is locked (hashes registered) **before candidate
  work begins**, and its results are not inspected until the candidate and
  the analysis plan are frozen. It contains both target-class material and
  ordinary controls.
- A trace anomaly or a proxy-score improvement justifies **diagnosis**,
  never an audible-quality claim. No listening claim exists until the §5
  gates run.

### 4.1 Relationship to OD-11

OD-11 (controlled-listening-test preparation) is **preserved exactly as
registered** — neither its protocol nor its artifacts are modified. The
build its artifacts represent must be verified and stated (expected: a
pre-OD-27-seam-cleanup FPE build; if so, that relationship to OD-27 is
recorded, and those artifacts are not silently re-derived). If a listening
test is needed for the current build, a **separately registered protocol**
is proposed; OD-11 is not the Stage 2 quality test.

## 5. Decision rules — two tracks, executable

### 5.0 Authorization sequencing

WP-A (the §3 deliverable) requires one owner decision (§6 D1). WP-B is
**not** authorized by WP-A approval: after WP-A evidence is reviewed, WP-B
requires a **separate owner decision** (§6 D4) naming the track and the
preregistered parameters.

### 5.1 Artifact-fix track

1. **Audibility gate before fix authorization:** the baseline problem must
   be demonstrated **reproducibly audible** (blind, on target-class
   screening items) before any fix is authorized. No fix is written against
   a trace anomaly alone.
2. **Success criteria:** blind superiority on the target class at matched
   **achieved** payload bitrate (matching tolerance/interpolation method
   preregistered); non-inferiority on ordinary controls with the quality
   margin δ preregistered; and a **separate rule for serious regressions on
   critical items** (an average win cannot cancel a repeatable audible
   failure).
3. **Gates for both tracks:** integrity/interoperability gates per §3.2
   (structural checks, FDK-lineage decode, non-FDK decoder acceptance),
   reported separately from quality results.

### 5.2 Efficiency-fix track

1. **Screen:** ≥2% fewer **actual payload bits** on the screening corpus at
   the operating point — a screen for *funding* confirmatory listening,
   **not evidence of equal quality**.
2. **Confirmation:** perceptual non-inferiority for the reduced-rate
   candidate (preregistered δ, primary contrast, listener/item analysis),
   and an agreed **end-to-end CPU budget**.

### 5.3 Preregistration list (both tracks)

Before candidate evaluation, preregister: the operating point and the
actual-rate matching tolerance or interpolation method; corpus weighting
and per-item outlier handling; the primary contrast; the quality margin δ
(where applicable); the listener/item analysis model; and the
integrity/interoperability gates. Values not yet agreed are **owner
decisions** (§6), not invented thresholds; the preregistration record is
incomplete until each is fixed.

### 5.4 CPU comparison protocol

End-to-end CPU comparisons use the **OD-25-style interleaved paired
benchmark design** (`rust/examples/aac_bench_wav.rs` interleaved mode,
`AAC_WAV_INTERLEAVE=1`, paired repetitions, warm-ups; per the
[M9-OD25 pre-registration](fpe/assessment/M9-OD25-formal-G6-preregistration-2026-12-03.md)),
**not** the OD-10 timing result as a performance target. The candidate is
compared directly with frozen post-OD-27 FPE, with uncertainty reported.

### 5.5 Time-box and kill rules

The **two-maintainer-week discovery time-box** is retained. Its clock
starts at the owner's WP-A authorization (§6 D1) and covers discovery work
only. Kill or defer the quality track if: the artifact cannot be
reproduced on two screening items; the efficiency candidate misses the
rate screen; the pilot cannot support a credible confirmatory test; or the
required panel exceeds the project's budget. On kill, the measurement
tooling is retained for robustness, interoperability, and measured
performance work.

### 5.6 WP-B entry

WP-B begins only after (i) WP-A evidence is reviewed by the owner, (ii) the
§4 entry condition is met on screening items, and (iii) the owner grants a
separate WP-B authorization naming the track (§5.1 or §5.2) and the frozen
preregistration record. One change, one attributable outcome: no joint
change to masking, switching and rate control in one candidate. An
attack-detection candidate is a block-switch change (§1.1); a search
candidate is a bounded `scf.rs` step; neither touches FPE arithmetic.

## 6. Owner-decision list

**Authorizing a thin WP-A (D1–D3):**

1. **D1:** authorize the §3 first deliverable — frozen baseline, complete
   payload accounting, one pinned non-FDK decoder, end-to-end trace for one
   selected failure path — and start the §5.5 time-box clock.
2. **D2:** select the one failure path for the first trace (from the
   hypotheses: late attack detection / pre-echo; stereo-image collapse;
   rate-control recovery), or direct how it is selected.
3. **D3:** decide the non-FDK decoder provision (name/build, or accept the
   "requirement unmet, escalated" outcome if it cannot be provisioned).

**Later, and separately, authorizing WP-B (D4–D7):**

4. **D4:** after WP-A evidence review, authorize (or decline) WP-B naming
   the track: artifact fix (§5.1) or efficiency fix (§5.2).
5. **D5:** fix the preregistration values for the chosen track (§5.3):
   rate-matching tolerance, corpus weighting, δ, primary contrast,
   listener/item analysis, CPU budget.
6. **D6:** decide the OD-11 relationship: confirm which build its artifacts
   represent; if a new listening test is needed, approve a separately
   registered protocol.
7. **D7:** confirm that no Stage-2 work may alter representation decisions
   or the ADR-0005 one-way dependency, and that unexpected
   representation-decision changes are stop-and-investigate events.
