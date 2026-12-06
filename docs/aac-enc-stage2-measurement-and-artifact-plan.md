# Stage 2 — measurement baseline and bounded artifact investigation (draft plan)

**Status: DRAFT FOR REVIEW — NOT OWNER-ACCEPTED, NO IMPLEMENTATION AUTHORIZED.**

This document is a planning draft prepared for owner review. It registers no
decision, closes no gate, authorizes no milestone, and makes no perceptual
claim. It responds to the owner-requested review of the FPE programme's next
phase and converts its recommendations into two concrete work packages
(WP-A measurement baseline, WP-B bounded artifact investigation) plus a
call-graph verification performed against the current tree.

- Drafted against `main @ ec842a2` (branch `main`, clean tree).
- Companion evidence: [FPE INDEX](fpe/INDEX.md), [FPE STATUS](fpe/STATUS.md),
  [M5.b objective quality baseline](aac-enc-m5b-objective-quality-baseline.md),
  [OD-10 objective-metrics report](fpe/evidence/post-m6/FPE-OD10-objective-metrics-report-2026-12-02.md).

## 0. Scope and non-goals

Stage 2 keeps the hybrid FPE/Q31 architecture and the Q31 selectable
reference. It does **not** propose a second float migration, a masking-model
replacement, HE-AAC, or PNS. Every quality-facing change is deferred until a
reproducible failure is localized by the WP-A instrumentation; WP-B is
entered only after that entry condition is met (§4). The review's central
correction is adopted as a design rule: *a decision can change only if a
changed quantity actually feeds it* (§1).

Non-goals: re-tuning FDK constants, changing VBR policy jointly with any
other surface, and any claim of universal encoder ranking. FDK-AAC 3.0.0
remains a comparison baseline, not a quality ceiling. The FDK software
licence grants no patent licence; any distribution-facing scope expansion
needs its own review and is out of scope here.

## 1. Verified call graph — which decisions can FPE arithmetic move?

The review's scope correction was verified against the current tree. The
encoder's per-frame order in `stream_driver.rs::frontend`
(`rust/src/aac_enc/stream_driver.rs:1194-1424`) is:

1. block switching on raw PCM (`sw.process(fr, false)`,
   `stream_driver.rs:1201`; pair synchronization `:1205`; window sequences
   and groupings taken from the switches `:1208-1209`),
2. MDCT transform (`:1215-1229`),
3. psychoacoustic pair processing — the single Q31/FPE dispatch point
   (`:1240-1300`; both arms return the identical output tuple per
   ADR-0001),
4. downstream decisions that consume the psy outputs
   (`step_frame`, `:1432` onward).

### 1.1 Upstream of FPE — cannot be moved by FPE arithmetic

| Decision | Evidence | Conclusion |
|---|---|---|
| Window sequence / short grouping (block switching) | `BlockSwitch::process` runs on PCM before the transform and before the Q31/FPE dispatch (`stream_driver.rs:1201-1209`); `rust/src/aac_enc/block_switch.rs` contains no FPE or psy reference | FPE arithmetic cannot move window switching or grouping. Any attack-detection work under WP-B is a block-switch change, not an FPE change, and vice versa. |
| MDCT representation (`mdctScale`, `finalShift`, `maxScale`, `tnsSpecShift`) | Produced by the reused integer-exact Q31 helpers; "the value lane never feeds back into representation decisions (one-way dependency, ADR-0005)" (`fpe/orchestrate.rs` module docs; integer raw energy sums feed only the joint `maxNrg`/`finalShift` decision, `orchestrate.rs:366`) | A float value change alone cannot move these. Representation-decision deltas in a trace are a harness defect, not a candidate effect. |

### 1.2 Downstream of FPE — can move when FPE arithmetic changes

| Decision | Consumer | FPE-fed inputs | Evidence |
|---|---|---|---|
| TNS filter decisions | FPE orchestration (integrated since M7.3) | TNS detect/encode/recompute runs inside `fpe::process_pair_reuse` on the float energies | `fpe/orchestrate.rs` stage table; STATUS §M7.3 |
| Intensity stereo (IS mask/digest) | `intensity_stereo` (`intensity.rs:443`), called at `stream_driver.rs:1481` | `e_stored`, `t_stored`, `spread`, `e_ld`, `t_ld` — all psy/FPE products | `stream_driver.rs:1478-1502` |
| MS (mid/side) mask/digest | MS decision block, `stream_driver.rs:1490-1560` | `MsOutput` mid/side energies — float since M7.1; short blocks use the FPE-owned `GroupedOutput` vectors (M7.2) | `stream_driver.rs:1416-1430, 1490-1560` |
| S2 VBR threshold adaptation | `adapt_thresholds_vbr` (`threshold_vbr.rs`), called at `stream_driver.rs:1791` | psy thresholds | `stream_driver.rs:1782-1795` |
| Perceptual entropy (PE) → rate control | `pe_calculation` (`pe.rs:584`), called at `stream_driver.rs:1657` | `threshold_ld: &c.t_ld` (`:1629`), energies, MS mask | `stream_driver.rs:1620-1660` |
| S4 scalefactor / codebook search | `estimate_scale_factors_channel_reuse` (`scf.rs`), called at `stream_driver.rs:1900` | `energy_ld`, `threshold_ld: &s2.threshold_ld[ch]` (`:1883`), form factor | `scf.rs:660` (`energy_ld[s] > threshold_ld[s]`), `scf.rs:1518` (`threshold_reject`), `scf.rs:1230-1238` (fmult THIRD near-threshold arithmetic) |

This table is the authoritative map for attributing any future numerical
difference to a decision class. A Stage-2 candidate may claim an effect only
on rows in §1.2. Expected-benign flip classes (§3.3) and the near-boundary
`fmult(THIRD, …)` arithmetic at `scf.rs:1230-1238` are exactly where a
one-LSB threshold change is most likely to cross a decision boundary, and
where the tracer must report first divergence.

## 2. WP-A — build the measurement baseline (no model change)

**Goal:** freeze the comparison baseline and add the instrumentation needed
to localize a real failure. No encoder-decision change is made in WP-A.

### 2.1 Frozen comparison matrix

Freeze and record (revision, build flags, hashes):

| Arm | Source | Role |
|---|---|---|
| Q31 | current `main`, `PsyEngineKind::Q31` | selectable numerical reference / control |
| FPE | current `main` (`PsyEngineKind::Fpe`), including the OD-27 C1/C2 seam cleanup | production candidate under test |
| C oracle | `whepper/fdk-aac-reference` build used by the existing differential harness | numerical comparator for unaffected kernels; not the judge of quality |

The OD-11 controlled-listening-test preparation remains registered and its
artifacts are reused as recorded; the listening trials themselves stay
deferred (STATUS §phase 3). If the OD-11 candidate artifacts predate the
seam cleanup, they are not silently replaced: the discrepancy is reported and
the owner decides which candidate the trials use.

### 2.2 Independent decode and payload accounting

- Decode every generated stream with the independent C decoder
  (`aac-dec`, per the M5.a/M5.b discipline: exit 0 and empty stderr), not
  only with Ferrite's own decode path.
- Account **actual payload bits per frame** (raw data bytes, ADTS header
  reported separately), following the M5.b payload/header split. Report
  per-item deltas, not only corpus means, including worst items.
- Structural checks per stream: frame count, tail/priming length, and
  decoder interoperability (C decoder + one independent third-party
  decoder if available in-repo).

### 2.3 Held-out corpus

- Development set: existing in-repo fixtures (`testdata.rs` resynthesis
  family, click/onset/sine) plus any SQAM-lawful MPEG excerpts already in
  the project's evidence.
- Held-out set: disjoint material spanning transients, tonal/dense music,
  stereo ambience, and speech, registered with hashes before any candidate
  work begins, and not chosen by the candidate's author after seeing
  results.

### 2.4 Trace fields (new instrumentation)

Extend the existing snapshot discipline (`FrameSnapshot`, the scf `Move`
recorder at `scf.rs:440-525`, `MsDecisionCapture`) with a per-frame trace
recording:

1. window sequence and grouping (per channel), and attack detector state —
   upstream context, never affected by FPE;
2. TNS: active flag, order, coefficient quantization digest;
3. IS mask/digest and MS mask/digest;
4. per-band `threshold_ld` and `energy_ld` at each of the §1.2 seams
   (post-S2, post-PE), with the decision boundary margin where a
   comparison exists (e.g. `energy_ld[s] - threshold_ld[s]`);
5. per-band noise (quantization error) after the search, pre-onset window
   error for short-block frames;
6. actual frame payload bits.

The trace is emitted by both Q31 and FPE arms under identical settings, so a
candidate can be diffed against the control without re-running the harness.

## 3. Decision-flip tracer design

### 3.1 What counts as a flip

A **flip** is a difference between the Q31 arm and a candidate arm (or
between a candidate and its own baseline for non-FPE changes) in any §1.2
decision, recorded with: frame, channel, band/group, the decision values, and
the numeric margin at the consuming comparison.

### 3.2 Payload survival rule

A flip **survives** only if it reaches the bitstream: a differing IS/MS/TNS
syntax element, scalefactor, section/codebook assignment, or actual payload
bit count. Flips that wash out (identical payload) are recorded as benign
and do not qualify as effects. This follows the review's rule: if the
higher-precision result rounds to the same values at every consumed boundary
and all state and decisions are identical, there is no quality gain to find.

### 3.3 Expected-benign flip classes

Pre-classify before judging any candidate:

- near-tie flips: |margin| ≤ 1 stored LSB at the consuming comparison
  (bands with negligible energy are recorded, not argued away);
- benign ties that survive into syntax but not into decoded samples
  (a shorter legal coding of identical decoded data, same timing and
  state) — safe without listening per the review's exception.

Anything outside these classes is a genuine decision movement requiring the
§4/WP-B protocol before it can be promoted.

## 4. WP-B — one bounded artifact fix, pre-registered

### 4.1 Entry condition

WP-B starts only after WP-A's trace localizes a reproducible failure on at
least **two held-out items**: an audibly characterized artifact class
(e.g. late attack detection / pre-echo, stereo-image collapse, bad
rate-control recovery) or a consistently offending band/frame class visible
in the trace. No entry, no candidate work.

### 4.2 Time-box and kill rules

- Discovery is time-boxed to **two maintainer-weeks**. If the entry
  condition is not met in that window, kill the quality track and keep the
  WP-A instrumentation for robustness/interoperability/performance work.
- Keep the hybrid representation boundary. A block-switch fix (attack
  detection) is implemented in `block_switch.rs`; a search fix is a bounded
  extra step in `scf.rs`; neither touches FPE arithmetic.
- **One change, one attributable outcome.** No joint change to masking,
  switching and rate control in one candidate.

### 4.3 Success criteria — artifact fix

1. Blind, favorable result on the target class at matched **achieved**
   payload bitrate (report achieved bits; never matched preset labels).
2. Non-inferiority on ordinary held-out controls (no repeatable audible
   regression on critical items; an average win cannot cancel one).
3. Zero conformance regressions: existing differential suite green, C
   decoder clean decode of all outputs, structural checks pass.

### 4.4 Success criteria — efficiency fix

1. At least **2% fewer actual payload bits** on the held-out corpus at the
   target operating point before any confirmatory listening is funded.
2. Perceptual non-inferiority per §5.
3. Pre-agreed CPU budget (measured end-to-end, not kernel-only; the OD-10
   encode-time metric methodology applies).

If the improvement disappears on held-out material, flips sign across
content, or needs a listening panel the project cannot afford, the patch is
not promoted.

## 5. Validation methodology (constraints carried forward)

- Listening claims, if ever made, are non-inferiority claims with a
  pre-registered δ, one rate region, one primary contrast, frozen baseline
  vs. candidate at the prescribed bit saving, double-blind, with listener
  and item effects modelled. The OD-11 preparation governs logistics.
- Objective screens (SNR, per-band NMR, pre-onset error) localize candidates
  and regressions; they do not adjudicate quality. A candidate looking
  better against its own internal thresholds is not evidence.
- Bit-exact refactors remain safe within the proven domain and need no
  listening; any change to valid decoded output through §1.2 decisions
  needs the WP-B protocol.
- The oracle remains the control for Q31 and unaffected kernels; at a
  changed seam the oracle's role is replaced by the §3 flip contract
  (which decisions may move, where divergence first appears, which
  invariants hold).

## 6. Open questions for the owner

1. Approve or amend the two-work-package scope (WP-A instrumentation first;
   WP-B conditional on the entry condition).
2. Approve the 2% efficiency screen and the two-maintainer-week time-box,
   or set different thresholds.
3. Decide whether the OD-11 listening preparation artifacts (pre-dating the
   seam cleanup) remain the registered trial candidate or are re-derived.
4. Confirm that no Stage-2 work may alter representation decisions or the
   ADR-0005 one-way dependency.
