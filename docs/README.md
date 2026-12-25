# Documentation map

This index separates maintained guidance from historical records.
Follow the maintained documents; treat the archive as evidence of how
decisions were reached, not as current normative guidance.

## Maintained guidance

### Converter

- [Desktop GUI](../gui/README.md) — separate Tauri app under
  `gui/`, shared CLI defaults/planning in `rust/convert`, build/test steps, and
  current limits (macOS-first, unsigned bundle, unverified Windows/Linux packages).
- [L0 loudness decisions](aac-convert-l0-loudness-decisions.md) — frozen
  owner-approved loudness decisions D1–D7.
- [L2 loudness integration design](aac-convert-l2-loudness-integration-design.md) —
  finalized design; normative decisions are in §10.
- [G0 metadata decisions](aac-convert-g0-decisions.md) — core-9 metadata
  mapping and edge-case decisions (M1 slice).
- [S1.3 cover-art final specification](aac-convert-s1.3-cover-art-final-spec.md) —
  authoritative cover-art behavior contract (selection, warnings, order).
- [S2.1 24-bit FLAC plan](aac-convert-s2.1-24bit-plan.md) — 24-bit truncation
  acceptance policy (§§2 and 5 as implemented).
- [M8.1 batch design](aac-convert-m8.1-batch-design.md) — batch conversion
  architecture, CLI, and output-safety invariants.
- [M9.2 parallel batch design](aac-convert-m9.2-parallel-batch-design.md) —
  `rayon` batch worker-pool execution model, `--jobs` semantics, ordering and
  publication guarantees, and measured throughput.

### Validation

- [Validation lanes](validation-lanes.md) — canonical description of the
  self-contained contributor lane (Tier-A, no external artifacts) and the
  oracle-backed release lane (pinned FDK AAC reference via
  `rust/tools/run-reference-validation.sh`), including the fresh
  verification record at its stated base SHA and a reusable release
  evidence checklist. Historical release records below keep their
  as-recorded counts.

### Encoder

- [Migration specification](aac-enc-migration-spec.md) — float-native
  thesis (§5).
- [M6 API contract](aac-enc-m6-api-contract.md) — production encoder API
  contract.
- [Multichannel AAC specification](aac-enc-multichannel-spec.md) —
  OWNER ACCEPTED (2026-12-25), Rev 2 with decisions D1–D4: extends the
  encoder library to support multichannel AAC-LC up to 7.1 (8 channels),
  decomposed into sub-milestones MC.0–MC.6; all complete (MC.6:
  docs + 2.1.0 release preparation; no tag/publish performed).
- [MC.0 discovery report](evidence/mc0-discovery-2026-12-25.md) —
  read-only discovery for the multichannel milestone: single-element
  assumptions mapped, element ordering and `mapCfg` tables derived from
  upstream FDK source, bit-reservoir and LFE assessments, risks.
- [MC.5 validation evidence report](evidence/mc5-validation-2026-12-25.md) —
  test-only multichannel validation: local CoreAudio decode, channel-order
  and LFE verification for all reachable layouts/engines/transports, CI
  FFmpeg/reference decoder tests, ASC/transport/determinism coverage, and
  report-only release benchmark (no production code changed); historical
  local FFmpeg breakage caveat superseded by [MC.7 remediation
  evidence](evidence/mc7-element-instance-tag-remediation-2026-12-25.md)
  (record preserved verbatim). Post-release-prep CI remediation (zero-alloc
  `push_into` restoration and FDK reference 7.1 default-downmix test
  adaptation) is recorded in [MC.8 remediation
  evidence](evidence/mc8-release-validation-remediation-2026-12-25.md).
- [MC.7 `element_instance_tag` remediation evidence](evidence/mc7-element-instance-tag-remediation-2026-12-25.md) —
  IMPLEMENTATION EVIDENCE (2026-12-25, baseline `cb265ed`; committed after
  lead verification; no tag/publish): fixes encoder per-type instance tags that
  made FFmpeg 9.1 reject 7.1 with `channel element 1.0 duplicate`;
  before/after tag matrix and byte-hash evidence (mono/stereo/3.0
  byte-identical, 4.0+ tag-only changes), local encoder and converter
  FFmpeg 9.1 validation (9/0 each), CoreAudio validation, and full
  regression-gate results.
- [MC.8 post-release-prep CI remediation evidence](evidence/mc8-release-validation-remediation-2026-12-25.md) —
  POST-RELEASE-PREP CI REMEDIATION EVIDENCE (2026-12-25, PR #195 baseline
  `1630554`; no tag/publish): restores steady-state zero-allocation
  `push_into` after MC.2 (0.000/frame on Q31 and FPE; byte-identical outputs
  across all 30 layout/engine/transport pairs) and adapts the pinned FDK
  reference `aac-dec` 7.1 test to its documented default 6-channel PCM
  downmix while configs 1–6 keep identity/LFE coverage and full 8-channel 7.1
  layout/LFE remains covered by FFmpeg 9.1 + CoreAudio. Also records the
  owner-approved follow-up CI policy change: the macOS reference-platform
  job is skipped only for tag-push publish CI (still runs on PR/main).
- [Ferrite 2.1.0 release notes](../rust/docs/releases/v2.1.0.md) —
  source-only release preparation for the multichannel `ferrite-aac`
  library and `aac-convert` converter library/CLI (1–8 channels up to 7.1;
  converter >2-channel output is audio-only and 6.1 is M4A-only), plus the
  MC.7 instance-tag remediation; the desktop GUI remains mono/stereo; no
  tag or publish performed.
- [`aac-convert` multichannel tooling specification](aac-convert-multichannel-spec.md) —
  OWNER ACCEPTED Rev 2 (2026-12-25), IMPLEMENTATION COMPLETE via
  OD-AAC-CONVERT-MC-1 (see implementation evidence below): extends the
  converter library + CLI (not GUI/tools) to 1–8 channel inputs targeting
  HandBrake/video pipelines, with multichannel audio-only behavior (>2 ch
  skips loudness/ReplayGain, user tags, cover art, gapless signalling), M4A
  all layouts incl. 6.1, ADTS configs 1–7, WAV-order contract, and a
  documentation work package.
- [`aac-convert` multichannel implementation evidence](evidence/aac-convert-multichannel-implementation-2026-12-25.md) —
  IMPLEMENTATION EVIDENCE (2026-12-25, baseline `main @ 35486a6`; committed;
  no tag/publish): WP1–WP6 implementation, decisions D1–D7, documentation
  verification, exact regression gate commands/results, local CoreAudio
  validation of actual converter M4A/ADTS outputs (all 8 layouts incl. 6.1,
  channel order and LFE), and recorded environment limits (local FFmpeg
  broken, CI FFmpeg lane); the local FFmpeg 9.1 pass after the encoder tag
  fix is recorded in [MC.7 remediation
  evidence](evidence/mc7-element-instance-tag-remediation-2026-12-25.md)
  (historical report preserved verbatim). Post-release-prep CI remediation
  (zero-alloc `push_into`, baseline byte-identity matrix, and FDK reference
  7.1 default-downmix expectation) is recorded in [MC.8 remediation
  evidence](evidence/mc8-release-validation-remediation-2026-12-25.md).
- [`aac-convert` multichannel discovery report](evidence/aac-convert-multichannel-discovery-2026-12-25.md) —
  read-only discovery of converter mono/stereo assumptions, input decoders,
  loudness/resampling, M4A/ADTS signalling, tests/fixtures/CI and risks;
  includes dated owner clarification/disposition (2026-12-25).
- [OD-AAC-CONVERT-MC-1 authorization request](aac-convert-multichannel-od1-request.md) —
  GRANTED 2026-12-25 as written (bounded converter library + CLI
  multichannel implementation scope, decision set D1–D7, allowlist,
  regression gates, stop conditions); implemented per the
  [implementation evidence](evidence/aac-convert-multichannel-implementation-2026-12-25.md).
- [OD-MC-1 authorization request](aac-enc-mc1-od1-request.md) —
  GRANTED 2026-12-25 (bounded MC.1 scope, allowlist, regression gates,
  stop conditions).
- [OD-MC-2 authorization request](aac-enc-mc2-od2-request.md) —
  GRANTED 2026-12-25 (bounded MC.2 stream driver and psychoacoustic
  element-aware refactor scope, allowlist, work packages, regression
  gates, stop conditions).
- [OD-MC-3 authorization request](aac-enc-mc3-od3-request.md) —
  GRANTED 2026-12-25 (bounded MC.3 multichannel rate control scope:
  per-element budgets, redistribution, frame-level QC; VBR FDK-parity vs
  Ferrite CBR policy clarification, allowlist, gates, stop conditions).
- [OD-MC-4 authorization request](aac-enc-mc4-od4-request.md) —
  GRANTED 2026-12-25 as written (bounded MC.4 public encoder API
  extension scope: channel gate removal, D2 ADTS Raw-only enforcement,
  error/docs update, public multichannel tests, 8-channel alias
  resolution; allowlist, gates, stop conditions).
- [OD-MC-5 authorization request](aac-enc-mc5-od5-request.md) —
  GRANTED 2026-12-25 as written (bounded MC.5 validation scope:
  independent decode, channel-order and LFE verification, regression,
  transport/ASC matrix, performance benchmark, evidence report; local
  CoreAudio + CI FFmpeg decoder approach; test-only allowlist, gates,
  stop conditions).
- [OD-MC-6 authorization request](aac-enc-mc6-od6-request.md) —
  GRANTED 2026-12-25 as written (bounded MC.6 documentation and
  release-preparation scope: multichannel docs matrix, API docs,
  changelog + v2.1.0 release notes, minor version bump 2.0.3→2.1.0,
  no tag/publish; allowlist, gates, stop conditions).
- [OD-MC-7 authorization request](aac-enc-mc7-od7-request.md) —
  GRANTED 2026-12-25 as scoped via decision card `od-mc-7-71-tags`
  (bounded MC.7 encoder `element_instance_tag` remediation in
  `stream_driver.rs`, all-mode tag test, test-only frame-count
  assertion fix if required, remediation evidence, index and converter
  doc addendum; no converter source/manifests/GUI/tools/workflows,
  no commit/tag/publish; gates and stop conditions).
- [VBR-5 profile](aac-enc-vbr5-profile.md) — VBR-5 reference audit
  (upstream-compatible baseline).
- [VBR profiles (rust/docs)](../rust/docs/vbr-profiles.md) — authoritative
  VBR-1 through VBR-7 profile reference (VBR-6 is the Ferrite default).
- [Codec provenance inventory](aac-enc-provenance-inventory.md) —
  source-provenance inventory for the Rust codec port: upstream
  comparisons, evidence, and unresolved gaps (evidence record, not
  normative guidance).
- [Stage 2 — measurement baseline and bounded artifact
  investigation](aac-enc-stage2-measurement-and-artifact-plan.md) —
  DRAFT PLAN FOR REVIEW, rev 2 (not owner-accepted, no implementation
  authorized): audited call graph of the paths a value-only FPE candidate
  can and cannot move (TNS detection consumes the Q31 stored-domain
  spectrum, not the float thresholds; block switching and grouping
  choice are upstream), observable-outcome comparison rules with two
  required positive controls, a thin WP-A first deliverable
  (frozen baseline, payload accounting, one non-FDK decoder, one traced
  failure path), and a separately authorized WP-B with pre-registered
  discovery/screening/confirmatory sets and kill rules.

### Encoder investigations (evidence)

> **Publication note (2026-10-29).** The quality-investigation records in
> this subsection were written against `c4d1262` and published after
> `331f4e8`; the performance baseline was measured at `331f4e8`. Historical
> test counts and worktree statements are preserved as recorded; they are
> not rewritten to match later revisions.

- [MDCT f32 vs f64 precision experiment](aac-enc-mdct-f64-precision-experiment.md) —
  isolated forward-MDCT experiment; recommendation is to retain f32
  (evidence, not normative guidance).
- [MDCT f32/f64 experiment closeout](aac-enc-mdct-f64-closeout.md) —
  retained artifacts, removed experimental code, regression coverage, and
  the next highest-value correctness finding.
- [Block-switch oracle investigation](aac-enc-block-switch-oracle-investigation.md) —
  `speech-clean` f107–f109 START/SHORT/STOP vs LONG divergence: traced to
  fixed-point energy truncation, not a porting defect.
- [TNS D-012 oracle investigation](aac-enc-tns-oracle-investigation.md) —
  TNS order/coefficient divergences: TNS analysis is faithful on C-exact RXX;
  the boundary decisions come from upstream f32-MDCT/Q31 spectrum differences.
- [TNS D-013 activation-margin census](aac-enc-tns-d013-activation-margin-census.md) —
  committed-vector census: the same-input prediction-gain residual cannot
  flip TNS activation; closest HI margin 54 vs maximum decision-relevant
  residual 1. D-013 closed for the committed corpus.
- [MINSNR1 oracle investigation](aac-enc-minsnr1-oracle-investigation.md) —
  MINSNR1 value divergences: S2 adaptation is exact on C inputs; the
  differences come from upstream `SENL`/`PENLD` residue and the known MS
  band-16 decision.
- [Cross-frame state drift investigation](aac-enc-cross-frame-state-drift-investigation.md) —
  persistent-state audit: block-switch f106/f107 is the only demonstrated
  output-changing drift; onset/sweep ATS/chaos differences are upstream
  propagation and locally output-neutral.
- [Rate-control and bit-reservoir audit](aac-enc-rate-control-divergence-audit.md) —
  VBR-5 uses a pinned FULL reservoir and cap-derived grants, not a
  conventional carry reservoir; the persistent QC grant state is inert in
  the VBR threshold path. 2,442 corpus frames are single-pass with no gain
  adjustments; no rate-control porting defect, and no new C QC capture is
  justified for this path.
- [Performance baseline and profiling audit](aac-enc-performance-baseline.md) —
  release-throughput baseline on the committed corpus (≈229× realtime for
  the 19 fixtures, ≈194× including a 40 s derived music workload) and
  `sample`-based hotspot attribution: the S4 scalefactor/quantization search
  is ~50% of encoder self time and `quant::calc_sfb_dist` alone ~24%; the
  bit path is ~10%, the psychoacoustic/transform front-end ~26%, and rate
  control ~2%. The follow-up `calc_sfb_dist` bounds-check experiment was
  retained: paired medians **2.82%** (test build) and **3.01%** (non-test
  production example), with all fixture hashes unchanged. The 2026-10-27
  front-end pass measured 26.70% aggregate / 51.25% onset self time and
  recommended a direct-slice write loop in `tns::scale_up_spectrum`
  (2.48% corpus / 5.50% onset; isolated 7.8× loop shape). That experiment was
  retained: paired medians **1.93%** (test build) and **1.95%** (non-test
  production example), 7/8 positive pairs, all hashes unchanged; the TNS
  self share fell from 6.66% to 4.56% on the corpus. The 2026-10-28 bit-path
  re-profile found `code_values`/`dyn_bit_count_reuse`/`bit_count` at
  3.76%/2.98%/2.77% corpus self; a safe `bit_count` chunks cleanup was tested
  but failed the 1% gate (median +0.03%) and was reverted. The subsequent
  `code_values` investigation found the measured cost in the inlined
  `BitWriter::write_bits` byte loop. An 8-byte-window writer change was
  retained: paired medians **2.10%** (test build, 8/8 pairs ≥1%) and
  **2.07%** (non-test production example), all hashes unchanged;
  `code_values` self fell from 4.18% to 2.19% on the corpus and 4.97% to
  3.13% on music. The 2026-10-28 scalefactor-search investigation localized
  the hot cost to a 60-element per-candidate trial copy in
  `assimilate_multiple_scf2`. Hoisting it was exactly equivalent but measured
  only **+0.60%** median (3/4 pairs positive, 0/4 ≥1%), so it was reverted;
  a branchless min/max follow-up had no measurable headroom. No
  scalefactor-search change is retained. The subsequent `quantize_spectrum`
  investigation unified the duplicated positive/negative magnitude paths in
  the shared `quantize_line_body` helper. That change was retained: paired
  medians **7.38%** (test build, 8/8 pairs ≥1%) and **7.59%** (production
  example), all hashes unchanged; `quantize_spectrum` self fell from 4.62% to
  2.06% and `calc_sfb_dist` from 24.62% to 22.18% on the corpus. A subsequent
  `calc_sfb_quant_energy_and_dist` two-line unroll was exactly equivalent but
  regressed **−0.41%** median (1/4 pairs positive), so it was reverted. No
  change from that investigation is retained. A `pe::form_factor`
  investigation then found the cost concentrated in the inlined fixed-point
  square root per spectral line; the only plausible micro-transforms were
  each far below the 1% gate, so no change was made. A
  `tns::autocorr_quarter_lags` lag-outer transpose was exactly equivalent
  and reduced code/branches, but added a second spectral load per term and
  regressed **−1.56%** median (0/4 pairs positive), so it was reverted. No
  change from that investigation is retained. A follow-up optimized-DWARF
  source-line profile established a working dSYM workflow (no production
  change) and identified the next target: the always-left `shift_int` in
  `quant::accumulate_dist` (4.80% corpus attribution), ahead of
  `bitcount::find_max_merge` (3.07%). `BlockSwitch`’s IIR is serial across
  the full frame and is not recommended. That `shift_int` candidate was then
  proven exact and implemented: it produced instruction-identical code
  (LLVM had already emitted the specialized `lsl`) and measured **−0.28%**
  median over four pairs, so it was reverted. The 4.80% line was the
  **second** (genuinely sign-dependent) shift, correcting §21’s call-site
  attribution. `bitcount::find_max_merge` remains the next target. That
  candidate was then implemented as a compacted ordered candidate list
  (24 candidates and ~17 merges per call, ~19 scan steps per merge). It was
  proven equivalent by a 20k-case differential test and removed the
  loop-carried `sections[i].sfb_cnt` walk, but measured **+0.85%** median
  (4/4 pairs positive) — below the 1% gate — so it was reverted. The
  residual cost is merge bookkeeping (`calc_merge_gain` plus an ordered
  `memmove`), not the scan. Next step: resolve the unattributed
  `calc_sfb_dist` `quant.rs:0` region (7.86%) before another optimization.
  That region is now resolved: it is a DWARF line-table gap over 26
  instructions — hoisted quantizer setup, the `q == 0` return and zero
  store, and the `|q|` negation in inlined `inv_quantize_line`. A temporary
  counter build measured 52.5% zero-quantized lines for music, so both
  per-line paths are live; §21's per-PC split was invalid because `sample`
  merges PCs, though the line total reproduces (7.45–8.20%). No removable
  work was found; optimization on this region stops. A follow-up call-path
  audit showed the estimator runs ~10 times per channel-frame (222
  `calc_sfb_dist` calls per pass) and that **13–18% of calls and lines are
  exact intra-pass repeats** of the same `(band, gain)`. A per-band LRU-8
  captures 99% of them; `std::HashMap` lookup (~12–14 ns) would cancel the
  ~69 ns per-call saving, while a per-band scan (~1–2 ns) leaves a
  plausible 2–3% corpus gain. One isolated per-band-cache experiment is
  the supported next step; no code was changed in the audit. That candidate
  was implemented and proven bit-exact (including `MAX_QUANT` prefix
  writes), with measured hit rates of 15–21% and a 15 KB workspace. It
  still regressed **−0.66%** median over four pairs: the per-call lookup
  and storage plus the extra call layer outweighed the 18% hit savings, so
  it was reverted. A follow-up reassessment of every rejected candidate then
  remeasured `find_max_merge` over eight additional pairs: **6/8 positive,
  median +0.594%**, with every heavy workload positive — 10/12 positive
  pairs across both sessions. It was **retained** under a new prospective
  "small but consistent" tier (median ≥0.4%, ≥70% of ≥8 pairs positive, no
  heavy regression), while the neutral or negative candidates (bit-count
  loops, shift specialization, LRU cache, unroll, TNS transpose) remain
  rejected. The second Tier 2 candidate, scalefactor-search trial-array
  reuse, was then re-tested on that tree: 6/8 pairs improved and
  `estimate_channel` shrank 184 B, but the median (**+0.246%**) missed the
  +0.4% Tier 2 bar, so it was reverted. An aggregate checkpoint then measured
  the complete retained set against a rebuilt pre-optimization baseline:
  **+13.932%** median over eight alternating pairs, 8/8 positive, all 20
  workloads improved (heavy workloads +14.265% median), and all 60 output
  hashes unchanged.
- [Numerical divergence triage](aac-enc-numerical-divergence-triage.md) —
  consolidated evidence-based triage of MDCT, block-switch, TNS, MINSNR1,
  cross-frame, and rate-control divergences; no verified porting defect.
  D-013 and the rate-control/bit-reservoir question are closed for the
  tested VBR-5 corpus.
- [Float quantizer/SCF study and P1 disposition (2026-12-19)](evidence/float-quantizer-2026-12-19/README.md) —
  report-only objective study of exact-float scalefactor/quantizer variants
  A/B/C and optimized B at baseline `d307e71` (Ferrite 2.0.1): variants A/B/C
  and matched-bitrate optimized B rejected, keeping the OD-40 hybrid SCF and
  shared Q31 quantizer. Closes the critical review's P1 item “Float engine
  keeps fixed-point limits” as not adopted on current evidence; records the
  independent Kimi K3.1 Pro review (PASS WITH FINDINGS) and its
  qualifications. Not listening, not owner acceptance, not implementation
  authorization; no code, pin, default or gate change.
- [M4.4 WP1 full-domain re-validation with deterministic libm (2026-12-19)](evidence/m44-wp1-revalidation-2026-12-19/README.md) —
  scratch-only full-domain re-validation (`0..=2^31−1`) of the FPE M4.4 WP1
  recovery invariant and D1/D2 cap at baseline `6e01b07` (Ferrite 2.0.2)
  after the libm 0.2.16 rollout: primary `libm-exp2-stored` semantics, two
  byte-identical runs, 0 failures/violations, max error
  `1.19209289550781250e-7` stored LSB at `st = 721653899` (128× below the
  `2^-16` cap), exact `0.25` at `st = 0`, 94/94 boundary probes; comparison
  variants all pass and the historical-platform variant reproduces the
  archived WP2 `chunks.txt` byte-for-byte. Evidence delivered — pending owner
  acceptance by addendum; not an acceptance, gate closure, or authorization;
  no code/test/pin/default/CI change; reference-platform-only and other
  limitations in the README.
- [M4.4 WP1 re-validation libm owner acceptance addendum (2026-12-19)](fpe/assessment/M4.4-WP1-revalidation-libm-owner-addendum-2026-12-19.md) —
  owner acceptance by addendum of the
  [M4.4 WP1 full-domain re-validation evidence](evidence/m44-wp1-revalidation-2026-12-19/README.md)
  (manifest SHA-256 `3bc8f62f…`) via the 2026-12-19 digest decision ("Accept
  the M4.4 WP1 re-validation evidence by addendum?" → "Accept by addendum
  (recommended)"; no OD number recorded). Accepts the package as post-libm
  re-validation evidence for continued project use within its recorded
  limitations (reference-platform-only, re-implementation not production
  instrumentation, A1–A6 conditional, two-run determinism on this machine
  only, no independent review performed, raw artifacts external with manifest
  hashes). Does not reopen or alter the 1 December 2026 M4.4 owner
  acceptance, its limitations, or any gate, milestone, or authorization; no
  production code, test, tolerance, pin, default, CI skip, gate, or
  authorization change; the proposed draft remains preserved verbatim (still
  DRAFT); this addendum supersedes the pending disposition for current state
  only.
- [Transient pre-echo falsification archive (2026-12-17/18; archived 2026-12-19)](evidence/transient-pre-echo-falsification-2026-12-19/README.md) —
  report-only objective evidence (`RESULTS.md`, `REPORT.md`, compact scripts,
  result JSONs, manifest with included/external SHA-256): `MIN_REMAINING_F`
  floor ÷10/÷100 falsified as a lever (null everywhere), `MIN_ATTACK_NRG`
  ÷100 a quiet-attack-only fix (already shipped as `MIN_ATTACK_NRG_FPE`;
  bit-identical above gate), grant caps ×2/×4 non-binding and destabilizing
  on castanet, finest `[2,2,2,2]` grouping null; cross-references the
  FDK-family-shared Phase 3 oracle (fdkaac parity, Apple outlier). Owner
  disposition 2026-12-19: pre-echo parked, reopen on listening ABX of exposed
  percussion in musical context at defaults (OD-11 deferred); do not run
  Perplexity WP-2/WP-3 sweeps. Not listening, not acceptance, not a gate
  closure, not implementation authorization; no code/default/pin/CI change;
  no audio, binaries, or repo copies included.
- [Transient refine/threshold evidence archive (2026-12-22)](evidence/transient-refine-threshold-2026-12-22/README.md) —
  report-only objective evidence (`refine/RESULTS.md`, `threshold/RESULTS.md`
  verbatim, compact scripts, per-variant/combined result JSONs, trace summaries,
  variant/instrumented diffs, manifest with included/external SHA-256):
  attack-frame refinement spend rejected (burst pre3 unchanged −28.1 dB,
  castanet inSNR +0.2 dB, A16 burst kbps +30.6 %); Short seed-gain floors
  −48/−54/−60 rejected/invalid (castanet inSNR 6.8→4.1/3.6/3.4 dB, crashes
  10/12/12 vs baseline 2; burst crashes 0/2/5); forced block-switch stopped
  (FPE already emits Start/Short/Stop on all attacks); spreading ×0.75/0.5/0.25
  null, post-S2 threshold offset −1.5/−3/−6 dB rejected/invalid (thresholds drop
  ≈1.05/2.09/4.18 dB yet attack coded bands/lines unchanged, castanet inSNR
  −0.2/−0.8/−1.2 dB, crashes 2→6/7, T2-60 castanet kbps +29.8 %), minSNR
  +3/+6 dB rejected (zero attack-frame bound hits). Seven falsified lever
  families total; pre-echo stays parked, reopen trigger listening ABX on exposed
  percussion in musical context at defaults (OD-11 deferred); Apple-class
  pre-window/PE redesign gated by that listening; do not re-propose archived
  levers. Not listening, not acceptance, not a gate closure, not implementation
  authorization; no code/default/pin/CI change; no audio, binaries, repo copies,
  or ffmpeg source included.

### C versus Rust benchmark (evidence)

- [C versus Rust encoder benchmark (2026-11-10)](evidence/aac-enc-performance/c-versus-rust-2026-11-10/README.md) —
  production-API comparison against the pinned FDK-AAC C encoder on the
  20-workload corpus: C 374.6 ms vs Rust 396.3 ms aggregate, Rust 5.8%
  slower from arm medians / 6.25% paired median (8/8 pairs), with
  music/long workloads within ~3.4% and speech ~12.7%. Evidence record, not
  normative guidance.

### Perceptual quality benchmark (evidence)

- [SQAM validation matrix (2026-12-18)](evidence/sqam-matrix-2026-12-18/SUMMARY.md) —
  current shipped-default FPE VBR-1..7 medians over 16 local 44.1 kHz
  stereo SQAM excerpts: actual kbps, ViSQOL v3 (conformance 300) and
  Zimtohrli MOS (`aac-convert` 1.3.0 at `d1c99c3`; default VBR arithmetic
  identical to 2.0.0, 2.0.1, 2.0.2 and 2.0.3 after the ATH/tonality removal; FPE CBR bytes
  intentionally changed in 2.0.1). Report-only objective
  measurement, not a listening test; the held-out copyrighted excerpts are
  local and not distributed in the repository.
- [Historical: VBR-1 through VBR-6 ViSQOL v3 sweep (2026-12-10, `aac-convert` 0.9.0)](../rust/docs/benchmarks/visqol-vbr-sweep.md) —
  measured MOS-LQO for the FPE and Q31 lanes over four 48 kHz stereo
  fixtures at every profile, with Opus encoded at the same measured
  bitrate; ViSQOL v3 audio mode, image digest and binary SHA-256 pinned,
  alignment and determinism checked. Marked historical: measured with the
  former `FPE+tonality=1+ath@96` default before VBR-7 tuning, the
  2026-12-18 ATH/tonality removal and the CBR rework; **not current encoder
  output**. The nominal VBR bitrates are not delivered rates. Reproducible
  via [`rust/tools/visqol-sweep.py`](../rust/tools/visqol-sweep.py).
  Evidence record on one host — not a listening test and not normative guidance.
- [Historical: VBR 1–4 FPE perceptual tuning (2026-12-10)](../rust/docs/benchmarks/vbr14-tuning.md) —
  diagnosis of the VBR-1/VBR-2 inversion and attack-frame failures at the
  upstream bandwidths, the controlled bandwidth/quality-factor sweep, and
  held-out validation behind the FPE-only VBR-1..4 tuning (bandwidth
  18.25–19.0 kHz, qual 0.250→0.170; Q31 and VBR-5/6 byte-identical). Its
  reported comparisons were measured on the historical four-fixture sweep
  with the former tonality+ATH default; not current encoder output.
- [Critical review (2026-12-17)](ferrite-critical-review-2026-12-17.md) —
  critical review of encoder quality, converter and engineering at
  main @ 03988db.
- [Critical review evidence manifest (2026-12-17)](evidence/ferrite-critical-review-2026-12-17/README.md) —
  raw strand reports, scripts and lead verification notes archived in the
  private workbench, behind the critical review at main @ 03988db.

### Evidence archive policy

- [Evidence archive and growth policy](evidence/README.md) — owner-adopted
  guidance (2026-12-19) for new `docs/evidence/` packages: commit summaries,
  manifests, and small essential artifacts; keep bulk raw dumps, logs, and
  audio external (private workbench/archive) with recorded SHA-256 hashes
  and provenance. Existing history is preserved; no history rewrite is
  authorized.

## Archive

[archive/](archive/) holds dated plans, implementation reports, and
superseded audits: the L3 loudness evidence trail, the M9 parity/design/plan
series, S1.1/S1.2 cover-art predecessors, the M1 checklist, the M8.5
readiness audit, and the Ferrite phase-1 and modernization reports.
Historical record, not current guidance.

Other top-level `aac-enc-*` milestone, divergence, and benchmark reports —
excluding the three maintained encoder documents listed above — are
historical evidence, not normative guidance. `research/d021/` is a
read-only divergence evidence archive (see `research/d021/README.md`).

For repository layout and validation workflow, see the root
[`README.md`](../README.md).
