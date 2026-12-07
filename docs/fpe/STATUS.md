# FPE Project Status

**Status date:** 2026-12-06

**Status authority:** Repository records plus explicitly recorded owner decisions in the current project conversation. Local worktree reports are labelled as such until verified and promoted.

> **Default-engine amendment (2 December 2026, OD-12):** the current authority statement is the bullet list below. **Every earlier passage in this file that says "Q31 remains the production default" describes the pre-OD-12 state and is retained as historical record; those statements are SUPERSEDED by OD-12.** The same applies to `docs/fpe/06-encoder-integration.md` (carrying its own amendment banner) and to any acceptance or authorization record written before 2 December 2026. Nothing else in those records is amended.

## Overall state

- **Phase 2 (float-native boundary) — P2.0 scoping DELIVERED 2026-12-08; implementation NOT STARTED.** The owner ratified the Phase 2 scope in issue [#77](https://github.com/whepper/ferrite/issues/77) (quantizer keeps its Q31 spectrum + `mdctScale` contract; psy→frontend boundary becomes `f64`; `--engine q31` stays byte-identical; bit-exact differential tests are gated or replaced, never silently rebaselined). [The P2.0 decision record](assessment/Phase2-float-boundary-decision-2026-12-08.md) records that scope verbatim and replaces the #77 estimates with a measured inventory on `main @ edee2de` — the `LiveChannel`/`ChannelOutput`/`MsOutput`/`GroupedOutput` boundary, the IS/PE/SCF/S2/quantizer consumers down to file:line, and the **119 integer-exact arithmetic sites** that decision 2 would move to `f64`, against a test census of ~450 tests in ~47 000 lines of `fpe/tests`, 19 × 2 pinned stream hashes and 6 OD-31 records. It fixes five numeric conventions (`E_f` fraction-domain energies, Ld as `log2(E_f)/64`, `mdctScale` as the single surviving representation scalar, a float peak rule to replace the headroom lane, `f64` thresholds/spread/MS) and names the **blocking architecture question**: decision 2 (`f64` downstream) and decision 3 (Q31 byte-identical) cannot both hold unless the owner chooses one shared `f64` downstream path with a Q31 seam conversion (recommended) or a permanent dual numeric path. ADR-0005's Stage-2 deferral is marked **SUPERSEDED** (append-only; history preserved). **No numeric code changed** — bitstream and suite unchanged (827 passed / 12 environment-gated / 12 ignored). **P2.1–P2.5 are not authorized by this record**; implementation begins when the owner records the decision-record §5 choice, following the OD-4/OD-11/OD-12 precedent. **UPDATE 2026-12-08: the §5 choice was recorded (option B) and P2.1 increments 1+2 are implemented — see the P2.1 entry immediately below. This bullet's "implementation NOT STARTED" and "not authorized" statements are SUPERSEDED by that owner decision; the P2.0 record itself is retained unmodified.**
- **Phase 2 P2.1 (float-native psy boundary) — INCREMENT 1+2 IMPLEMENTED 2026-12-08; DRAFT FOR REVIEW.** The owner recorded the decision-record §5 choice (**option B**: one shared path with a Q31 seam conversion) together with two scope rulings — **stop at the quantizer** (`quant.rs`/`quant_neon.rs`/`quant_avx2.rs` keep the Q31 spectrum + `mdctScale` contract, with a single clean conversion at that boundary) and **P2.4 (float TNS detection) DEFERRED to its own sub-decision**. Branch `vibe/phase2-p2-1-float-boundary-3dbd01` from `main @ 0fe8804`. **Increment 1** introduces `FpeChannelOutput`/`FpeMsOutput`/`FpeGroupedOutput` (`fpe/output.rs`) carrying the continuous psy values in the **fraction-domain `E_f`** with Ld as `log2(E_f)/64` (decision-record §4.1/§4.2), plus the readout lanes `tf_*`/`spreadf_*` in `FpeScratch` and `advance_thresholds_f` so the threshold chain and the rescale energies stop rounding inside their per-band loops; **increment 2** makes `StreamEncoder::frontend` read those lanes directly through the `PsyOut` view, so no intermediate `ChannelOutput` is materialized on the FPE arm and one frontend loop serves both arms (no duplicated driver, per the owner's instruction). The single conversion back is `stored_from_fraction`, **exactly `fraction_to_stored`** per scalar (new `seam_matches_fraction_to_stored` test, including the P2.1 regression guard that the seam scales into the stored domain rather than rounding in place). `FpeChannelOutput::to_stored`, `fpe::process_pair_reuse` and the stored-only assembly/threshold wrappers are now `#[cfg(test)]`. **Both arms remain byte-identical**: all five `aac_bench_wav` FPE stream hashes equal the pre-P2.1 baseline (`35c8167c9b8262d3`, `3d747d4c6d0c17a0`, `46900cd59ef17570`, `53cc26955da0f0bc`, `8d760a384343253c`) and the Q31 arm passes with its committed pin assertions enabled. Suite: **828 passed / 12 environment-gated / 12 ignored** — failure set identical to the pre-P2.1 baseline, plus one new seam test. Clippy is net **negative** (lib 113→112, lib test 397→393 distinct warnings, after the field-set regroupings that follow from the FPE guard now reading the float lanes instead of a `ChannelOutput` clone); `cargo fmt --check` reports the same 15 pre-existing files as before. **Recorded cost, not a claim of improvement:** allocations are **+17.3 per frame vs the pre-P2.1 FPE baseline** (`m7-music-stereo-48k` 110 446 → 118 600 over 471 frames; median frame time 101.7 ms → 103.5 ms, +1.7 %), because the MS lane is built as `FpeMsOutput` and converted back for the still-integer IS/MS consumer; that round trip disappears when `MsOutput`/IS/MS become float-native. D-022 preconditions and finite-value guards are intact. **This is an intermediate state, not acceptance and not a completed P2.1**: the IS/MS/PE/SCF/S2 conversion, the representation-lane deletion (P2.2), the float short-block grouping (P2.3) and P2.4 are outstanding.
- **Phase 2 P2.1b (IS/MS consume the float lane) — IMPLEMENTED 2026-12-08; DRAFT FOR REVIEW.** Branch `vibe/p2-1b-float-isms-3dbd01` from `main @ aa2b799` (#79 merged). The MS decision no longer materializes a second `MsOutput` from the FPE arm: `FrontendOut.ms` carries an `MsLane` (Q31 stored ints verbatim, or the FPE float lane) and `ms_stereo_mirror` takes **per-band accessor closures** instead of gathered `&[i32]` slices, so the single stored seam is applied exactly where the decision reads a band. `MsOperands` picks the grouped short-block sums or the lane without boxing. The temporary bridge recorded in #79 is repaid: no `FpeMsOutput::to_stored()` at the dispatch seam, no `q31_of_ld_vec` temporaries for the long-block Ld operands, and no stored MS lane on long frames (only the short-block regroup, still `i32` until P2.3, reads one); `FpeMsOutput::to_stored` and the shape helpers are now `#[cfg(test)]`. The two new float scratch lanes also stop shrinking their outer vector on window-sequence changes, so their per-window capacity survives long/short transitions. **Allocations (VBR-6, `AAC_WAV_REPS=7`, deterministic)**: `m7-music-stereo-48k` 118 600→110 622, `m7-speech-clean` 115 010→107 472, `m7-speech-pauses` 114 215→106 793, `m8-music-eroica` 110 125→103 511, `x4` 471 211→439 437 — i.e. **−14 to −17 per frame**, four of five fixtures now *below* the pre-P2.1 baseline and the rest within 0.4–1.1/frame; the **+17.3/frame regression is repaid** and median encode time is at parity or slightly better (within cross-run noise). **Both arms remain byte-identical** (5/5 FPE hashes and the enabled Q31 pin assertions unchanged); suite **828/12/12** with the baseline failure set, including the IS/MS differential replay and R2.1 gate pairs; clippy net negative (lib 112 vs 113); `cargo fmt --check` unchanged at the same 15 pre-existing files. D-022 preconditions untouched. **Not acceptance.** Still outstanding: `intensity_stereo` itself stays on the stored lanes (it does not consume the MS lane, so it is not part of this regression), the PE/SCF/`threshold_vbr` float conversion (next stage, option B with the Q31 seam), P2.2/P2.3, and P2.4 (deferred).
- **Phase 3 P3.1 (tonality) — IMPLEMENTED 2026-12-09, DRAFT FOR REVIEW; NOT ACCEPTED.** Increment 1 of [ADR-0006](adr/0006-fpe-perceptual-upgrades.md) (§9) after the owner ratified D-1…D-6: `fpe/tonality.rs` (spectral flatness) modulates `C_RATIO_F` through a bounded Johnston masking-index gain, opt-in via `EncoderConfig::with_tonality_strength` (**default `0.0`**). **Default-off is bit-identical and allocation-identical** on all five FPE pins and the Q31 arm; enabling costs +5.10 % (VBR-6) / +6.18 % (VBR-5). ADR §2.2's crest proxy is **SUPERSEDED** by true SFM on measured grounds. No pin recorded, no gate changed, decoder-backed validation still blocked (D-6). Owner ratification is recorded; the implementation is not.
- **Phase 3 (perceptual quality) — ADR-0006 DRAFT FOR REVIEW 2026-12-09; IMPLEMENTATION NOT AUTHORIZED.** [ADR-0006](adr/0006-fpe-perceptual-upgrades.md) proposes two **opt-in, default-off, FPE-only** threshold upgrades: per-band tonality modulating `C_RATIO_F`, and a frequency-dependent (ISO 226) ATH augmenting the PCM floor at VBR-4–VBR-6. It is a **design proposal only** — no model change, code, pin, test, gate, or disposition has been altered, and `--engine q31` is untouched by scope. It records the governance collision with ADR-0005 (value-lane parity) and ADR-0004 (`q31_tol`), and requests supersession of FPE-4.3's tonality-absence assertion **for the opt-in path only**. Six decisions are open (D-1…D-6), including the `0 dBFS ≡ L_ref dB SPL` convention. **Decoder-backed validation is currently blocked**: Ferrite is encoder-only, no `ffmpeg`/`faad` is present in the environment, and `tools/aac-enc-metrics` requires the recorded FDK decoder binary (`f361ba89d372cb…`) that `tools/aac-enc-metrics/README.md` records as needing re-provisioning.
- **Production/default engine:** **FPE is the production default** — the floating-point psychoacoustic engine, promoted by the owner's **OD-12** decision of **2 December 2026** ([OD-12 decision record](assessment/FPE-default-promotion-decision-2026-12-02.md); implementation and validation in the [promotion implementation report](assessment/FPE-default-promotion-implementation-report-2026-12-02.md)). **Q31 remains in the tree, fully functional, byte-identical, and is the selectable numerical reference.**
- **Engine selection:** both engines are explicitly selectable end to end — `EncoderConfig::with_psy_engine(PsyEngineKind::{Fpe,Q31})` in the library (honoured by `Encoder::new`), and `--engine fpe|q31` in `aac-convert`. `EncoderConfig`'s default constructors resolve to FPE; the crate-internal `StreamEncoder::new`/`with_mode` constructors keep the Q31 lane as the reference arm of the in-binary differential corpus.
- **Encoder identification:** every M4A output records `©too` = `Ferrite <crate version> (<engine>)` (e.g. `Ferrite 0.4.0 (FPE)`), version from `env!("CARGO_PKG_VERSION")`, engine = the lane actually used. **ADTS has no metadata container**, so ADTS output carries the identity only in the tool's summary output.
- **Deferred listening confirmation:** the promotion is **not listening-confirmed**. The post-M6 listening phase remains **open** under the **pre-registered OD-11 protocol** ([protocol](evidence/post-m6/FPE-OD11-listening-test-protocol-2026-12-02.md)); the code→lane key stays sealed at SHA-256 `de538e0825b538cd97f3d7336842f6b9c04136930ca0044819cac99401392ae9`; no trials have been run and no results exist.
- **Post-M6 bundle acceptance state:** M4.5, M5 and M6 are **ACCEPTED ON THE BUNDLE EVIDENCE** (post-M6 independent review of 2 December 2026: M4.5 ACCEPT, M5 ACCEPT, M6 ACCEPT WITH OBSERVATIONS; OD-8/OD-9 dispositions recorded) **with the documented listening limitation carried under OD-11** — acceptance on objective/gate evidence is not a perceptual claim.
- **Last accepted milestone:** M4.4 — ACCEPT WITH DOCUMENTED LIMITATIONS (owner decision of 1 December 2026; [owner acceptance record](assessment/M4.4-owner-acceptance-2026-12-01.md)); with the bundle acceptance above, M4.5/M5/M6 are likewise accepted. M4.3 — ACCEPT WITH DOCUMENTED LIMITATIONS — is the preceding pre-bundle milestone.
- **Last known M4.3 integration commit:** `8e8ca4941011c06d793f013ac8fd95a74f6cb2a4` (historical M4.3 merge commit).
- **PR #16 registration:** merged into `main` at `7c705d1796b7530433cde74b94fa513d18b1d9fc`, registering Rev 3.6.
- **M4.4 candidate/evidence registration:** PR #11, merge commit `8c3aaab346ce8dd98963e42e5a858a64dfc1cbd1`.
- **Next task (2026-12-07):** **OD-28 GRANTED** (D1–D3, 7 December 2026, explicit owner statement — "I follow your recommendations"; recorded per the OD-4 precedent, bounded by the merged [Stage 2 WP-A D1–D3 authorization request](assessment/Stage2-WPA-D1-D3-authorization-request-2026-12-07.md) §6 and its defaults: D2 = path (a) late attack detection / audible pre-echo; D3 = (b) non-FDK decoder requirement recorded-unmet). The **two-maintainer-week discovery time-box clock starts at this grant**. The bounded WP-A measurement work may now begin under the request's allowlist; the PC-1/PC-2 harness-readiness gate must pass before any real comparison is evaluated. **Increment 1 implemented 7 December 2026** (branch `feat/stage2-wpa-harness`): the test-only WP-A harness (`rust/src/aac_enc/wp_a.rs`) with **PC-1 and PC-2 readiness controls PASS** (6/6 new tests; full-lib failure set byte-identical to clean `main @ 5c49ce3`, 18 pre-existing), comparator/accounting/attack-log in place; see the [increment-1 report](evidence/Stage2-WPA-increment-1-harness-readiness-report-2026-12-07.md). Remaining for the D1 deliverable: pre-onset decoded error, Q31 contextual run, corpus/hash registration. **Increment 2 implemented 7 December 2026** (branch `feat/stage2-wpa-increment2`): Q31↔FPE contextual census recorded (see the [increment-2 report](evidence/Stage2-WPA-increment-2-census-preecho-report-2026-12-07.md); 42 equal-length payload changes on `music-stereo` alone validate PC-1's purpose on real data), the opt-in pre-onset decoded-error trace implemented (loud `WP_A_SKIP` — decoder not provisioned in the recording environment, so no decoded-error numbers exist yet), and the development/screening/confirmatory corpus registration recorded with a recommended screening split awaiting owner confirmation. 8/8 wp_a tests pass. D1 deliverable remaining: provision `AAC_DEC_BIN` for the decoded-error numbers; owner disposition on the `r21b_p0b_*` pins; owner confirmation of the screening split. **Increment 3 implemented 7 December 2026** (branch `feat/stage2-wpa-increment3`): the pre-onset decoded-error trace executed with the pinned-reference `aac-dec` provisioned (identity check passed; FDK-lineage decode clean; D3 (b) still unmet) — `click-mono`'s attack sits at the stream head (no pre-onset region), and `music-stereo` shows pre-onset mean RMS **33.1 vs. other 46.4**: **no elevated pre-onset error found on the two fixtures traced; the baseline problem is not reproduced; no candidate proposed** (see the [increment-3 report](evidence/Stage2-WPA-increment-3-preecho-trace-report-2026-12-07.md); plan §5.5 discipline — discovery continues within the time-box on the remaining screening material, owner confirmation of the split still pending). **Increment 4 implemented 7 December 2026** (branch `feat/stage2-wpa-increment4`): full-corpus pre-onset trace across all five fixtures (all decodes clean) — **no elevated pre-onset error anywhere**; on every fixture with a pre-onset region the pre-onset mean is lower than the other-frame mean; two fixtures have their single attack at the stream head (no pre-onset region). Under the recommended screening split the baseline problem is **not reproduced on the screening items**: the plan §5.5 kill condition for the path-(a) artifact-fix track is met — **no candidate is or will be proposed for path (a)**; recommendation to the owner: defer the track, retain all WP-A tooling, and decide whether the remaining discovery budget probes hypotheses (b)/(c) or closes discovery (see the [increment-4 report](evidence/Stage2-WPA-increment-4-full-corpus-preecho-report-2026-12-07.md)). A harness defect from the increment-3 edit (stacked duplicate `#[test]` registering the decode trace twice, whose concurrent copies raced on shared temp files) was found under the stop-and-investigate rule and fixed; the increment-3 recorded values are unaffected. **OD-29 DECIDED 7 December 2026** (explicit owner statement — "I follow your recommendation here"; recorded per the OD-4 precedent, [decision record](assessment/Stage2-OD29-path-a-deferral-decision-2026-12-07.md)): the **path-(a) artifact-fix track is DEFERRED** per the plan §5.5 kill rule, **all WP-A tooling is RETAINED** for robustness/interoperability/measured-performance work, and hypotheses (b)/(c) are not probed — the OD-28 discovery time-box closes with this disposition. OD-29 is not acceptance, closes no gate, makes no perceptual claim, does not modify OD-11, and does not authorize WP-B or any encoder-decision change. **Stage 2 quality-track state: deferred; the retained WP-A tooling and the plan's §6 D4–D7 sequence remain available for any future owner-directed quality work.** **Next task (2026-12-07):** a bounded **OD-30 authorization request is registered** ([Stage2-OD30-post-deferral-work-package-request-2026-12-07.md](assessment/Stage2-OD30-post-deferral-work-package-request-2026-12-07.md)) for the three OD-29 §4 follow-on candidates **as one run**: C1 non-FDK decoder coverage (source-built FFmpeg native AAC decoder at a pinned commit, no libfdk, per-stream comparison; no universal interoperability claim), C2 end-to-end performance baseline (OD-25-style interleaved paired benchmark, FPE vs Q31, hotspot attribution, no optimization), D robustness survey (docs-only findings register, no production fix — each fix stays its own request). All sub-item first steps are non-production; measurement-and-survey-only allowlist; stop conditions included. **Not authorized until the owner grants OD-30.** **OD-30 GRANTED 7 December 2026** (explicit owner statement — "Let's start on the sub-items."; recorded per the OD-4 precedent, request §6): all three sub-items as one run under the measurement-and-survey-only allowlist (C1 non-FDK decode coverage; C2 end-to-end performance baseline; D robustness survey, no production fix authorized). Not acceptance; no gate closed; no perceptual/interoperability/optimization claim; OD-11 untouched; the quality track stays deferred per OD-29. **OD-30 package EXECUTED 7 December 2026** (branch `feat/stage2-od30-package`; see the [combined report](evidence/Stage2-OD30-package-report-2026-12-07.md)): C1 non-FDK decode coverage — all eight fixture streams decode cleanly in both the source-built FFmpeg native AAC decoder (pinned `fb33681`, no FDK component) and the pinned-reference `aac-dec` (cross-decoder RMS 0.17–0.37 on 48 kHz material; the 44.1 kHz sine figure is unreliable due to pure-tone lag ambiguity, recorded honestly); the D3 (b) marking is superseded by evidence on these streams — a per-stream statement, **not a universal interoperability claim**. C2 end-to-end baseline — FPE vs Q31 is a statistical tie with a small FPE-favourable median (−0.85 % VBR-6 / −0.95 % VBR-5, 150 pairs each, this platform); per-stage profiling is the open follow-up (no profiler in the environment). D robustness survey — findings register D-1…D-6 registered; the medium items are `aac-convert` robustness-debt classes (validated-invariant `expect`s; parse-path slice `expect`s); **no production fix made or authorized** — each fix class is its own owner-directed request. The `r21b_p0b_*` pre-existing pin-vs-movement mismatch is reported there for owner disposition (not re-recorded). **OD-31 DECIDED & EXECUTED 7 December 2026** (owner grant of the ranked recommendation — "I grant."; [decision record](assessment/Stage2-OD31-pin-rerecord-decision-2026-12-07.md)): the six `r21b_p0b_*` stale-pin failures are re-recorded to the post-float FPE baseline with old values retained verbatim in dated comments (branch `feat/od31-pin-rerecord-clippy`; investigation finding recorded: five were semantic gates on the R2.1-B ledger classification whose pre-float premise no longer exists; the movement values were OD-27-ratified; F-01/F-02 retained and asserted by identity), plus the two Clippy `manual_range_contains` remediations. Full suite: **819 passed / 12 environment-gated failures** (down from 18; no env-gated test touched). Test-only; not acceptance; a re-classification of the 3137-finding population remains available as separate owner-directed work. **Next ranked item: the D-5 robustness classification pass (docs-only).** **D-5 EXECUTED 7 December 2026** ([classification register](evidence/Stage2-D5-convert-panic-classification-2026-12-07.md), branch `feat/d5-convert-classification`): the complete `aac-convert` panic-site population is classified — 139/154 sites are test code, all 15 production sites are infallible-by-construction or caller-invariant, **zero input-derived panic sites found by inspection** (one OD-30 survey correction recorded: `m4a.rs:272` is a fixed stack-array slice). D-3/D-5 close with no fix; the single remaining candidate is the **D-4′ malformed-container verification corpus** (test-gated, owner-directed, no production change unless a test finds a real panic). **Next task (2026-12-07):** a bounded **OD-32 authorization request is registered** for the D-4′ malformed-container verification corpus ([request](assessment/Stage2-OD32-malformed-container-corpus-request-2026-12-07.md)): test-only, deterministic FLAC/ADTS/MP4 mutation corpus asserting typed `ConvertError` outcomes (catch_unwind harness; panics are recorded findings, fixed only via a separate request; silent-success items are findings too). **Not authorized until the owner grants OD-32.** **OD-32 GRANTED 7 December 2026** (explicit owner statement — "merged. please continue."; recorded per the OD-4 precedent, request §6): the test-only malformed-container corpus may now be built and run under the request's allowlist (panics/silent-successes are recorded findings, fixed only via separate requests; no production change). **OD-32 EXECUTED 7 December 2026** ([corpus report](evidence/Stage2-OD32-corpus-report-2026-12-07.md), branch `feat/od32-corpus`): 24/24 malformed-container items produce typed `ConvertError` outcomes — **zero panics, zero silent successes, zero hang** (one first-run "finding" was a corpus-design error: the mutation hit PADDING bytes, semantically meaningless; corrected and re-run). The D-5 by-inspection classification is now a tested contract on this corpus (not a universal proof). Convert suite 321/321; no production change needed. **The OD-30 D robustness thread closes here: D-3/D-5 classified (no fix), D-4′ tested (zero findings). Remaining ranked open item: per-stage performance profiling (deferred; needs a profiling-capable machine).** **OD-28 is not acceptance, closes no gate, does not modify OD-11, and does not authorize WP-B or any encoder-decision change.**
- **Prior next task (2026-12-07, superseded as the pending decision by the OD-28 grant):** the Stage 2 **WP-A D1–D3 bounded authorization request is registered** ([Stage2-WPA-D1-D3-authorization-request-2026-12-07.md](assessment/Stage2-WPA-D1-D3-authorization-request-2026-12-07.md); thin first deliverable per the [Stage 2 rev 2 plan](../aac-enc-stage2-measurement-and-artifact-plan.md) §3/§6: frozen baseline, complete payload accounting, non-FDK decoder disposition (D3), one end-to-end traced failure path (D2, default (a) late attack detection / pre-echo), time-box clock start (D1); measurement-only, PC-1/PC-2 harness-readiness gate, WP-B explicitly excluded until a separate owner decision). **WP-A remains NOT AUTHORIZED until the owner grants D1–D3.**
- **Prior next task (2026-12-03, superseded as the pending decision by the 2026-12-07 entry):** the Tier-B provisioning decision (see the [proposal](assessment/Tier-B-provisioning-proposal-2026-12-03.md)) — the decision brief was presented and a bounded **OD-26 authorization request is registered** ([TierB-OD26-authorization-request-2026-12-03.md](assessment/TierB-OD26-authorization-request-2026-12-03.md); test-only S2–S8 comparison harness + tag→stage mapping + `tol_C_FPE` envelope; Option B containerization deferred; IS-probe skip disposition requested with default (b)); the OD-11 listening trials remain outstanding (deferred). The M7/M8/M9 bundle is owner-accepted with documented limitations. *Historical context (the paragraph below describes the 1–2 December M4.5–M6/OD-10 trajectory and is retained for provenance):* OD-5 was granted 1 December 2026 (bounded by the merged [M4.5 OD-5 authorization request](assessment/M4.5-OD5-authorization-request-2026-12-01.md)) and the bounded M4.5 spread-energy call-site swap has been implemented (see the [M4.5 implementation report](assessment/M4.5-spread-energy-implementation-report.md) and the M4.5 section below); M4.5 acceptance and independent review are deferred to the post-M6 bundle per the owner's direction. **OD-6 was granted 1 December 2026** (explicit owner statement in the project conversation, bounded by the merged [M5 OD-6 authorization request](assessment/M5-OD6-authorization-request-2026-12-01.md), PR #27) and the bounded M5 PCM-floor call-site swap has been implemented (see the [M5 implementation report](assessment/M5-pcm-floor-implementation-report.md) and the M5 section below); M5 acceptance and independent review are likewise deferred to the post-M6 bundle. **A bounded M6 OD-7 authorization request (pre-echo state type / call site) is registered — [assessment/M6-OD7-authorization-request-2026-12-02.md](assessment/M6-OD7-authorization-request-2026-12-02.md), merged by PR #31 at `f9ca4589` — and **OD-7 was GRANTED 2 December 2026 by explicit owner statement in the project conversation (owner: Jeroen Steenvoorde; single-word grant; same authority mechanism as OD-4, OD-5, OD-6 and S1–S5)**, bounded by that merged request; the bounded M6 pre-echo implementation has been executed on `feat/fpe-m6-preecho-state` (see the [M6 implementation report](assessment/M6-preecho-state-implementation-report-2026-12-02.md) and the M6 section below), and **the owner's OD-8 disposition of the M6 §5 stop-condition findings was granted 2 December 2026 by explicit owner statement in the project conversation (wiring interpretation accepted; movement accepted as the documented M6 law; recorded per the OD-4 precedent)** — the test/monitor/docs-only remediation has been executed (M6 section below; report §10; [wiring-interpretation addendum](assessment/M6-OD7-request-wiring-interpretation-addendum-2026-12-02.md)). OD-7 is an implementation authorization only — not acceptance, closing no gate; M6 acceptance and independent review are deferred to the post-M6 bundle. M7+ remain unauthorized until the owner says so. **OD-10 was granted 2 December 2026** by explicit owner statement in the project conversation (post-M6 bundle phase 2 — objective quality metrics; recorded per the OD-4 precedent) and the **objective half of the metrics phase is delivered** — [OD-10 objective-metrics report](evidence/post-m6/FPE-OD10-objective-metrics-report-2026-12-02.md), 162 matched FPE/Q31 operating points, two complete runs with 0 hash and 0 non-timing-metric differences: FPE is statistically distinguishable and **practically indistinguishable** from Q31 on objective quality (SNR median Δ 0.000 dB, bitrate median −0.07 %, encode time +1.60 %). The **listening phase remains outstanding** (2 December 2026: its **preparation** is now registered under OD-11 — see the phase-3 section below; no trials have been run); **OD-10 is not acceptance and closes no gate**.
- **M4.4 implementation:** IMPLEMENTATION COMPLETE and **OWNER ACCEPTED 1 December 2026 — ACCEPT WITH DOCUMENTED LIMITATIONS** (see the [owner acceptance record](assessment/M4.4-owner-acceptance-2026-12-01.md)). OD-4 was granted 1 Dec 2026 (bounded by PR #18 + Rev 3.6); validation executed after the test-only Gate 10 remediation: focused **347/7/10** (the same 7 pre-existing pins; re-executed by the recording agent at the F-C1-cleanup baseline), Tier-A **725/0/12 GREEN** (12 ignored, 22 CI skips), M4.4 suite **34 tests**, m4_3 16/16, production_baseline 2/2. Gate 10 remediation evidence was accepted by the owner (implementation report [Addendum 2](assessment/M4.4-threshold-spreading-implementation-report.md)); WP4b reruns executed green 1 Dec 2026 under the [S1–S5 corpus-identity owner decision](assessment/M4.4-WP4b-corpus-identity-owner-decision-2026-12-01.md) ([completion report](assessment/M4.4-WP4b-completion-report-2026-12-01.md)); the [Gate 10 closing review](assessment/M4.4-Gate10-closing-review-independent-model-2026-12-01.md) (independent AI model review by a different model family) re-verified the bundle. **Gate 4 CLOSED, Gate 5 CLOSED, Gate 10 SATISFIED on the recorded evidence** (both Gate 10 reviews are AI model reviews — not human or organizational approval; the owner consciously accepted that standard). The F-C1 cleanup (correction-record extension per closing-review finding F-C1; corrected census 14 of 19 / five) immediately precedes the acceptance record. Documented limitations are carried in the acceptance record and remain open.
- **M4.5:** implementation authorized by OD-5 only (granted 1 December 2026 by explicit owner statement in the project conversation, bounded by the merged request; the same authority mechanism as OD-4 and S1–S5) and IMPLEMENTATION COMPLETE — see the [M4.5 implementation report](assessment/M4.5-spread-energy-implementation-report.md). **M4.5 acceptance and independent review are deferred to the post-M6 bundle**; no M4.5 gate is closed and no acceptance is claimed. **M5:** authorized by OD-6 only (granted 1 December 2026 by explicit owner statement in the project conversation, bounded by the merged [M5 OD-6 request](assessment/M5-OD6-authorization-request-2026-12-01.md) registered by PR #27) and IMPLEMENTATION COMPLETE — see the M5 section below and the [M5 implementation report](assessment/M5-pcm-floor-implementation-report.md); M5 acceptance and independent review are deferred to the post-M6 bundle. **M6 and later:** not authorized by the M4.3 acceptance, the M4.4 OD-1/OD-2 decisions, OD-4, the M4.4 owner acceptance, OD-5, or OD-6 — each remains outside the authorized scope pending an explicit owner decision.

## M4.4 evidence work plan

A proposed planning-only work plan is registered at [assessment/M4.4-evidence-work-plan.md](assessment/M4.4-evidence-work-plan.md). It decomposes the outstanding obligations into WP0–WP9, with dependencies, exact deliverables, and stop conditions. WP1/WP2 have been reconciled against the accepted full-domain WP2 evidence; no third exhaustive run is required absent a demonstrated evidence defect. **WP0 is complete with verdict PASS WITH FINDINGS.** The owner-approved M4.4 implementation baseline is `8e8ca4941011c06d793f013ac8fd95a74f6cb2a4`, anchored to accepted M4.3 implementation commit `ab3b64471d35322a8340581f8f843b502241bc8a`; both have identical full-tree hash `7da58ed300a79cc4010345ba80a86bae6d5f14a6`. See [the WP0 owner decision](assessment/M4.4-WP0-implementation-baseline-owner-decision-2026-12-01.md). The bounded OD-4 authorization request is at [assessment/M4.4-OD4-authorization-request.md](assessment/M4.4-OD4-authorization-request.md). **OD-4 was granted 1 December 2026 by explicit owner statement in the project conversation (bounded by PR #18 + Rev 3.6); implementation executed from `main @ 95c79de` (docs-only descendant, `rust/` identical to the approved baseline).** WP4a (OD-1 comparison) and WP3 (no-masking/boundary probes) executed; WP4b corpus reruns executed green on 1 Dec 2026 under the [S1–S5 corpus-identity owner decision](assessment/M4.4-WP4b-corpus-identity-owner-decision-2026-12-01.md) ([completion report](assessment/M4.4-WP4b-completion-report-2026-12-01.md); proposal at [assessment/M4.4-WP4b-corpus-identity-proposal.md](assessment/M4.4-WP4b-corpus-identity-proposal.md)); kernel implemented per Rev 3.6 §§4.1–4.2/10.1 with OD-2 quarantine; focused 347/7/10 and Tier-A 725/0/12 GREEN executed (`N_new` = 34 after the test-only Gate 10 remediation). Implementation report: [assessment/M4.4-threshold-spreading-implementation-report.md](assessment/M4.4-threshold-spreading-implementation-report.md). The independent [Gate 10 review](assessment/M4.4-Gate10-independent-review-mistral-vibe-2026-12-01.md) is complete (production kernel PASS WITH FINDINGS; evidence bundle NOT READY FOR ACCEPTANCE as then submitted); its findings were remediated test-only in Addendum 2 and **the owner accepted that remediation evidence**. WP0 findings retained. **Resolution (owner decision, 1 December 2026 — [owner acceptance record](assessment/M4.4-owner-acceptance-2026-12-01.md)): Gate 4 CLOSED, Gate 5 CLOSED, Gate 10 SATISFIED on the recorded evidence; M4.4 ACCEPT WITH DOCUMENTED LIMITATIONS.** The closing-review finding F-C1 (fourth defective printed hash string; corrected census 14 of 19 / five) was remediated documentation-only in the owner-directed F-C1 cleanup immediately preceding the acceptance record. **Q31 remains the production default; M4.4 is now the last accepted milestone; the acceptance closes and authorizes nothing beyond M4.4, and M4.5 and later remain unauthorized.**

## M4.5 — OD-5 bounded authorization and implementation (spread-energy call site)

- **Authorization:** OD-5 **GRANTED 1 December 2026** by explicit owner statement in the project conversation (same authority mechanism as OD-4 and S1–S5), bounded by the merged [M4.5 OD-5 authorization request](assessment/M4.5-OD5-authorization-request-2026-12-01.md) (registered by PR #25, `main @ 59dc95e`): only the spread-energy call-site swap in `fpe::thresholds::advance_thresholds` to the float lane (tabulated `SfbConfig::mask_factors_spr()`, the existing `spreading_max_f` kernel, stored-energy fraction image in, one `fraction_to_stored` boundary out) plus an additive `m4_5_spread_energy.rs` suite. **Not M5+; not acceptance** — acceptance and independent review are deferred to the post-M6 bundle per the owner's direction.
- **Scope extension (test-only, owner disposition, same conversation):** the request's predicted counts ("m4_3 16/16 green and unchanged", Tier-A green) were not simultaneously satisfiable with its §2.4 allowlist — the authorized swap necessarily supersedes two pre-existing active test contracts outside the allowlist. Reported with evidence; the owner delegated both dispositions to the implementing agent: (1) the `m4_3_clip_cap` characterization matrix's spread-lane "bit-exact" contract re-characterized in place to the recorded M4.5 law (FPE ≥ Q31, realized max +3 stored LSB over the 5,760-case matrix; the test stays active, 16/16); (2) the `probe_envelope g1_maximum_rows` corpus maximum-utilisation evidence row documented re-record (pre-swap `probe-quiet-48k` f12 b15 delta 15 util 0.118164 → post-swap `probe-narrow-48k` f11 Spread-kind b44 delta 6 util 0.162162, audit-clean; old values retained verbatim in the test; no tolerance, monitor, pin-count or CI-skip change; PR #23 classification pattern). Full record: [M4.5 implementation report](assessment/M4.5-spread-energy-implementation-report.md) §4.
- **Implementation:** IMPLEMENTATION COMPLETE from `main @ 59dc95e`. Production diff limited to `rust/src/aac_enc/fpe/thresholds.rs` (call-site swap, factor binding, Q31 `spreading_max` import removed from the FPE path, `cfg(test)` hook lane split — recording at the two call sites, preserving the M4.4 threshold-lane counter semantics — module docs per the M4.4 pattern). Validation (reference platform): focused **357/7/10** (347 + `N_new`=10, the same 7 pre-existing pins), Tier-A **735/0/12 GREEN** (725 + 10), M4.4 suite **34/34**, m4_3 **16/16**, production_baseline **2/2**, CI skips unchanged at 22, `#[ignore]` unchanged at 10, baseline monitor all 7 tests classified as expected. New suite: 10 tests (within the predicted 8–12).
- **Boundary:** Q31 remains the production default and numerical reference; M4.4 remains the last accepted milestone; no M4.5 gate is closed; this authorization covers nothing beyond the request scope plus the recorded test dispositions.

## M5 — OD-6 bounded authorization and implementation (PCM-floor call site)

- **Authorization:** OD-6 **GRANTED 1 December 2026** by explicit owner statement in the project conversation (owner: Jeroen Steenvoorde; single-word grant; same authority mechanism as OD-4, OD-5 and S1–S5), bounded by the merged [M5 OD-6 authorization request](assessment/M5-OD6-authorization-request-2026-12-01.md) (registered by PR #27, `main @ dbf516c`): only the PCM-floor call-site swap in `fpe::thresholds::advance_thresholds` to the float lane (fraction restart of the stored post-spreading thresholds, the exact integer `energyShift` semantics inside the new `apply_pcm_floor_f` kernel, the tabulated `SfbConfig::pcm_quant()` floor fractions with exact `2f64.powi` scaling, `T_f = max(T_f/16, pcm_f·2^(∓es))`, one `fraction_to_stored` boundary per band, full-window zip) plus an additive `m5_pcm_floor.rs` suite. **Not M6+; not acceptance** — acceptance and independent review are deferred to the post-M6 bundle per the owner's direction.
- **Implementation:** IMPLEMENTATION COMPLETE from `main @ dbf516c` (branch `feat/fpe-m5-pcm-floor`). Production diff limited to `rust/src/aac_enc/fpe/thresholds.rs` (kernel, call-site swap, `pcm_quant()` binding, `apply_pcm_floor` import removed from the FPE path only, `cfg(test)` floor-lane counter recorded at the call site, module docs). New suite: **10 tests** (`N_new` = 10, within the predicted 10–14). Validation (reference platform aarch64-apple-darwin, Rust/Cargo 1.99.1): new suite 10/10; focused **354/20/10**, Tier-A **732/13/12** (22 CI skips), M4.4 suite 31/3/0, m4_3 12/4/0, m4_2 2/2/5, m4_5 10/10, production_baseline 2/2, `#[ignore]` unchanged at 10, monitor 6 unclassified rows (the moved `r21b_p0b_*` signatures). **The request §4.1 count predictions and the §4.2 "stays green" predictions are not met**: 13 pre-existing active tests moved and the six is_ms R2.2 monitor signatures moved — all recorded as stop-condition findings with old and new values in the [M5 implementation report](assessment/M5-pcm-floor-implementation-report.md) §5, with **no test, pin, monitor, signature, or tolerance edits**; disposition is the owner's. Notably the request's `m42_pcm_floor_energy_shift_accumulates_per_window` "stays green" prediction is falsified (w0 b0 m=0 es=16: 337 → 338, round-vs-shift at the §7 boundary), and the m4_4 mask-direction band moved exactly as predicted (52010 → 3250 vs 3251; realized matrix max 1 → 2 LSB).
- **Remediation (owner movement disposition, 1 December 2026):** the owner **granted the movement disposition by explicit owner statement in the project conversation on 1 December 2026** (same authority mechanism as OD-4, OD-5, OD-6 and S1–S5; recorded per the OD-4 precedent), covering exactly the recorded §5 movement surfaces with the M4.4-Addendum-2/M4.5/PR-#23 routes. Executed on `feat/fpe-m5-pcm-floor` (report §9): the 13 moved tests re-recorded with old values/assertions retained verbatim and the M5 law (Q31 truncation vs FPE round at the §7 boundary) stated at each site — m4_1 all-zero per-band law (FPE≡Q31 equality replaced), m4_2 floor + preecho, the m4_3 matrix below-cap contract re-characterized in place (recorded max +2) and the two integration cap laws, m4_4 Case C / mask-direction array / non-LFE realized maxima 1→2 LSB, s4_step3 region counts; the six `r21b_p0b_*` monitor signatures re-recorded (old signatures retained in an adjacent comment block and the table's git history, PR #23 pattern; pinned right values untouched); the 12 corpus-audit rows (6 value + 6 Ld, 3 frames × 2 ch) added as an exact-match known-divergence classification in the audit's test-only surface (`q31_tol` untouched, gate active for all other rows). The OD-6 request §4.2 falsification is recorded in the dated [addendum](assessment/M5-OD6-request-falsification-addendum-2026-12-01.md) (request preserved byte-for-byte). Mutation checks: 14/14 pins caught under ±1 perturbation. Post-remediation validation: focused **367/7/10** (same 7 pins), Tier-A **745/0/12** (22 skips), m4_4 34/34, m4_5 10/10 (`N_new` = 10), m4_3 16/16, m4_2 4/5, production_baseline 2/2, `#[ignore]` 10, monitor all 7 classified. Test/monitor/docs-only: no production, quarantine, pin-right, tolerance, or CI change.
- **Boundary:** Q31 remains the production default and numerical reference; M4.4 remains the last accepted milestone; no M5 gate is closed; this authorization covers nothing beyond the request scope. M5 acceptance and independent review are deferred to the post-M6 bundle; M6 and later remain unauthorized.

## M6 — OD-7 bounded authorization and implementation (pre-echo float state / call site)

- **Authorization:** OD-7 **GRANTED 2 December 2026** by explicit owner statement in the project conversation (owner: Jeroen Steenvoorde; single-word grant; same authority mechanism as OD-4, OD-5, OD-6 and S1–S5, recorded per the OD-4 precedent), bounded by the merged [M6 OD-7 authorization request](assessment/M6-OD7-authorization-request-2026-12-02.md) (registered by PR #31, `main @ f9ca4589`): only the pre-echo call-site swap in `fpe::thresholds::advance_thresholds` — the last Q31 value delegation in the composite mirror — to the float lane per `05` §6.5, including the float `FpePreEchoState` in `fpe/thresholds.rs`, with the STOP-before/START-after discipline, `set_enabled(true)`, LFE handling, and window iteration order unchanged; production allowlist `rust/src/aac_enc/fpe/thresholds.rs` only, test-only a new `m6_preecho_state.rs` suite plus `tests/mod.rs` registration. **Not M4.6/M7+; not acceptance** — acceptance and independent review are deferred to the post-M6 bundle per the owner's direction.
- **Implementation:** IMPLEMENTATION COMPLETE from `main @ f9ca4589` (branch `feat/fpe-m6-preecho-state`). Production diff limited to `rust/src/aac_enc/fpe/thresholds.rs` (the `FpePreEchoState` type + float `control` kernel per `05` §6.5 with the single §7 `fraction_to_stored` boundary per band at the stored write, `preecho_control_f` call-site swap, additive `cfg(test)` pre-echo-lane counter, module docs; the Q31 `PreEchoState` parameter remains the persistent nm1-readout holder advanced in lockstep — the request's parameter re-type is outside the one-file allowlist, evidence in report §2.1). New suite: **14 tests** (`N_new` = 14, within the predicted 12–16). Validation (reference platform aarch64-apple-darwin, Rust/Cargo 1.99.1): new suite 14/14; focused **366/22/10**, Tier-A **744/15/12** (22 skips), m4_4 34/34, m4_5 10/10, m5 10/10, m4_3 15/1/0, m4_2 3/1/5, production_baseline 2/2, `#[ignore]` unchanged at 10. **The request §4.1 count predictions and §4.2 "stays green" predictions are not met**: 15 pre-existing active tests moved (11 differential corpus audits, m2_stages, m4_1, m4_2 multi-frame, m4_3 multi-frame) and the six `r21b_p0b_*` monitor signatures moved again — all recorded as stop-condition findings with old and new values in the [M6 implementation report](assessment/M6-preecho-state-implementation-report-2026-12-02.md) §5, with **no test, pin, monitor, signature, or tolerance edits**; disposition is the owner's. m4_4/m4_5/m5 suites, the m4_2 discipline test and preecho matrix, s4_step3, and production_baseline stayed green as predicted.
- **Remediation (owner OD-8 disposition, 2 December 2026):** the owner **granted the OD-8 disposition by explicit owner statement in the project conversation on 2 December 2026** (owner: Jeroen Steenvoorde; **wiring interpretation accepted; movement accepted as the documented M6 law**; same authority mechanism as OD-4–OD-7 and S1–S5, recorded per the OD-4 precedent). Executed on `feat/fpe-m6-preecho-state` ([M6 implementation report](assessment/M6-preecho-state-implementation-report-2026-12-02.md) §10): the OD-7 request §2.1 parameter-re-type wording recorded as unimplementable within the one-file allowlist (cargo-check evidence, report §2.1) in the dated [wiring-interpretation addendum](assessment/M6-OD7-request-wiring-interpretation-addendum-2026-12-02.md) (request preserved byte-for-byte; the accepted variant is the M4 plan §4 row 10 wiring — holder keeps the Q31 type, float value lane via `preecho_control_f` with lockstep holder sync); the **138 M6 divergent corpus-audit rows** (19 value + 119 threshold-Ld, report §5.1) classified in the audit's test-only known-divergence surface (exact-match only, `q31_tol`/`tol_ld` untouched, gate active for all other rows and frames; every row carries got/want and its per-row mechanism — all **shift-branch flips** at scaling 6 (19 value + 19 paired Ld rows) or scaling 18 (100 Ld-only rows on zero-energy frames), verified per row by direct kernel instrumentation of `preecho_control_f`; per-test classified counts pinned; at the M6 baseline **8 of the 12 M5 rows moved back within `q31_tol`**, the corpus census re-recorded to M5 4 + M6 138 = 142 with the old `== 12` assertion retained verbatim); the six `r21b_p0b_*` monitor signatures re-recorded (156→**152**, 3128→**3138** ×3, 3128→**3162** with the byte-length row carrying `f_len=3162 f_hash=0x0b7a13e695cf6832`, 1328→**1330**; PR #23/#28 precedent, pinned right values untouched, old values retained in the history block, skip list unchanged); the moved `m2_stages`/`m4_1`/`m4_2`/`m4_3` multi-frame tests go **green through the shared classification alone** (no edit to those test files); **144/144 mutation checks caught** (all 138 classified rows ±1 with per-row attribution, all 6 monitor signatures ±1 producing UNEXPECTED EXECUTION ERROR). Post-remediation validation: focused **381/7/10** (same 7 pins), Tier-A **759/0/12** (22 skips), m4_4 34/34, m4_5 10/10, m5 10/10, m4_3 16/16, m4_2 4/5, m2_stages green, production_baseline 2/2, monitor all 7 classified (exit 0), `#[ignore]` 10, `N_new` stays 14. Test/monitor/docs-only: no production, quarantine-body, pin-right, tolerance, or CI change.
- **Boundary:** Q31 remains the production default and numerical reference; M4.4 remains the last accepted milestone; no M6 gate is closed; OD-7 covers nothing beyond the request scope. **The OD-8 disposition (granted 2 December 2026 by explicit owner statement in the project conversation — wiring interpretation accepted; movement accepted as the documented M6 law; recorded per the OD-4 precedent) authorized the test/monitor/docs-only remediation recorded above and in the [M6 implementation report](assessment/M6-preecho-state-implementation-report-2026-12-02.md) §10; it is not acceptance and closes no gate.** M6 acceptance and independent review are deferred to the post-M6 bundle; M4.6 (doc/test only) and M7+ are neither touched nor authorized. **The post-M6 independent review is now complete and registered ([Muse 1.3, 2 December 2026](assessment/post-M6-independent-review-2026-12-02.md)): verdicts M4.5 ACCEPT, M5 ACCEPT, M6 ACCEPT WITH OBSERVATIONS. Its MAJOR-1, OBSERVATION-1 and OBSERVATION-2 findings are dispositioned under OD-9 (see the disposition ledger below); OBSERVATION-3 needs no change and NIT-1 is closed in that document's header. Acceptance of M4.5, M5 and M6 now rests on this review plus the metrics and listening phases of the post-M6 bundle; neither the review nor OD-9 is acceptance, and neither closes a gate.**

## Post-M6 bundle — phase 2 objective metrics (OD-10, 2 December 2026)

- **Authorization:** OD-10 **GRANTED 2 December 2026** by explicit owner statement in the
  project conversation (recorded per the OD-4 precedent — an explicit owner statement in
  the project conversation, bounded by the recorded scope, registered in this
  repository). Scope: **post-M6 bundle phase 2 — objective quality metrics**, bounded by
  the public repository being read-only except a documentation registration (branch +
  PR, not merged by the implementing agent), the measurements archived in the private
  workbench, **Q31 remaining the production default**, no production/test/pin/monitor/
  tolerance/CI file touched, the four untracked WP1/WP2 working reports untouched, no
  reset/clean/force-checkout/stash, and any conflict presented to the owner. **Not
  acceptance, not a gate closure, not implementation authorization** — the metrics
  phase's **objective** half only; the **listening** phase remains outstanding.
- **Execution:** 162 matched FPE/Q31 operating points — 27 differential-corpus items
  (25 of them the `fpe31r1_full_corpus_energy_audit` set; the four committed
  real-material fixtures are the whole real-material set, as the private workbench holds
  documents only) × 6 VBR points (VBR-1…VBR-6, the encoder's full validated range) —
  through the production `Encoder` path, mono/stereo × 44.1/48 kHz, decoded by the
  **independent `aac-dec` of the decode-validation CI job**
  (`da00af1ca9624a213fb53c9ac52f6fec55e9b2af`). Baseline `737373c` (OD-9 remediation
  commit; `rust/` identical to the post-M6 merged state in production code); reference
  platform Apple M5 / `aarch64-apple-darwin` / Rust 1.99.1 `--release`. **No Ferrite
  production, test, pin, monitor, tolerance or CI file was modified.** The hand-built
  measurement harness ran against a scratch copy of `rust/` whose only delta is one
  added line (`harness/ferrite-patch.diff`) making the existing `psy_engine` field
  observable through the public API; Q31 parity of that copy was verified against the
  repository's committed `aac_bench_wav` pins before any measurement.
- **Findings:** two complete runs with **0 hash and 0 non-timing-metric differences**
  (324 cells each). FPE and Q31 are **statistically distinguishable and practically
  indistinguishable** on objective quality at matched settings: SNR FPE−Q31 median
  **0.000 dB**, mean −0.0043 dB (sd 0.240, n=150, Wilcoxon p=1.0e−2); segmental-SNR
  mean −0.021 dB; actual bitrate median **−0.032 kbps (−0.07 %)** with 90/162 pairs
  smaller; encode wall-clock **+1.60 %** median (p=4e−15). 18/162 bitstreams are
  byte-identical between lanes and 45/162 decode to identical PCM — including 27 pairs
  where the bitstream differs but the decoded waveform does not, FPE never larger
  (`quiet-sine-stereo` −6.7 % at every VBR point, identical decoded PCM). Worst cases
  are item-localised and ≤ 1.25 dB in **either** direction, and they fall on exactly the
  items that carry the audit harness's recorded threshold/Ld divergence (median |ΔSNR|
  25× higher there), in both documented directions: the §7 round-vs-truncate law drives
  the net bitrate reduction, the M6 shift-branch-flip law drives the largest |ΔSNR|
  items. Audit harness (unmodified tests, same baseline): 2 662 frames, energy fail=0 in
  every class, Ld threshold n=237 641 with 121 failures all inside the classified
  surface, **142 classified divergence rows = M5 4 + M6 138** (21 value + 121 Ld),
  threshold max |Δ| = 512 LSB, widenings 48 propagated-bound / 130 outside `q31_tol`
  alone / 150 pre-echo, max utilisation 3.506268.
- **Deliverables:** the registered report [evidence/post-m6/FPE-OD10-objective-metrics-report-2026-12-02.md](evidence/post-m6/FPE-OD10-objective-metrics-report-2026-12-02.md)
  (SHA-256 `fb89555cd30477bb23724d1b252cba0e516e00992b2037090d35669d3e2534a8`) and the
  private workbench batch 4 (`archive/od10-post-m6-metrics-2026-12-02`) with the raw
  CSV/JSON of both runs, the harness source, the audit logs and `MANIFEST-sha256.txt`.
- **Observed baseline condition (out of scope, reported not touched):**
  `aac_enc::fpe::tests::probe_envelope::g1_probe_corpus_aggregate` fails at this baseline
  (`probe_envelope.rs:982`, `Class grouped-B count: left 47, right 3`). It is the
  *probe-material* aggregate (6 probes × 14 frames), not the corpus audit set; the corpus
  audit and every other audit-printing test pass, and no number in the metrics report
  depends on it. OD-10 forbids touching test files, so it is neither fixed nor
  quarantined here; it is presented for owner disposition.
- **Boundary:** Q31 remains the production default and numerical reference; M4.4 is the
  last accepted milestone; M4.5, M5 and M6 acceptance continue to rest on the post-M6
  independent review plus the metrics and listening phases of the post-M6 bundle, of
  which this is the objective half only. OD-10 closes no gate, accepts nothing, and
  authorizes nothing beyond the measurement and its archive.

## Post-M6 bundle — phase 3 controlled listening test preparation (OD-11, 2 December 2026)

- **Authorization:** OD-11 **GRANTED 2 December 2026** by explicit owner statement in
  the project conversation (the owner's OD-11 tasking message: *"Post-M6 bundle phase 3,
  controlled listening test, preparation under OD-11 (granted in the project
  conversation; record it per the OD-4 precedent citing that explicit owner statement)"*;
  recorded per the OD-4 precedent — an explicit owner statement in the project
  conversation, bounded by the recorded scope, registered in this repository). Scope:
  **post-M6 bundle phase 3 — controlled listening test, preparation only**, bounded by:
  the public repository read-only except a docs-only registration (branch + pull
  request, not merged by the implementing agent), the preparation artifacts archived in
  the private workbench, **no listener trials run by the preparing agent and no listener
  results analyzed in the preparing session**, **Q31 remaining the production default**,
  no production/test/pin/monitor/tolerance/CI file touched, the four untracked WP1/WP2
  working reports untouched, no reset/clean/force-checkout/stash, and any conflict
  presented to the owner. **Not acceptance, not a gate closure, not implementation
  authorization, and not a perceptual claim.**
- **Preparation delivered:** the pre-registered protocol
  [evidence/post-m6/FPE-OD11-listening-test-protocol-2026-12-02.md](evidence/post-m6/FPE-OD11-listening-test-protocol-2026-12-02.md)
  (SHA-256 `b046468d2412d9ce19359598b5f5dc35e9bb797864cca3665cf91176b9297662`) —
  ABX, double-blind, FPE vs Q31 at identical settings; six conditions chosen from the
  OD-10 matrix (C1 `sine-stereo-44100` 44.1 kHz stereo VBR-6 and C2 `onset-mono-44100`
  44.1 kHz mono VBR-6 — the two largest |ΔSNR| at their operating point, +1.2503 dB and
  −1.0600 dB; C3 `music-stereo` and C4 `speech-clean-stereo` 48 kHz stereo VBR-3 — the
  most typical music/speech items at the mid VBR point; C5 `music-stereo` 48 kHz stereo
  VBR-6 — the 192 kbps stereo class, matrix-max actual bitrate; C6 `music-stereo` 48 kHz
  stereo VBR-1 — the 40 kbps stereo low point); 16 trials per condition per listener with
  randomized order and randomized X; files identified only by opaque 10-char codes; the
  sealed code→lane key (`sealed/abx-key-2026-12-02.json`, SHA-256
  `de538e0825b538cd97f3d7336842f6b9c04136930ca0044819cac99401392ae9`) published before
  any trial and revealed only after all trials of all listeners are submitted;
  pre-registered success criterion: per-listener two-sided binomial p < 0.05 at ≥ 13/16
  correct marks that listener as distinguishing that condition; pooled across listeners
  by Fisher's combined method; the equivalence claim requires pooled p > 0.05 AND no
  listener distinguishing any condition; both outcomes are stated as findings either way.
- **Materials:** both lanes of all six conditions encoded at identical settings through
  the production `Encoder` path on a scratch copy of `rust/` at `origin/main @ 4c784a3`
  (`rust/` tree `0e80659066f0d02789b10b63b2a98fa034ac2939`, identical to the OD-10
  measurement baseline; the only delta is the one-line `ferrite-patch.diff`; the
  repository itself was not modified) and decoded with the independent `aac-dec` of the
  decode-validation CI job (`whepper/ferrite @ da00af1ca9624a213fb53c9ac52f6fec55e9b2af`);
  two complete runs, byte-identical; **all 12 cells hash-match the OD-10 runs exactly**
  (ADTS, decoded WAV and source PCM SHA-256; 24/24 comparisons — see the batch's
  `encode-runs/od10-cell-match-verification.txt`). ABX file sets (12 opaque-coded WAVs +
  12 ADTS) with SHA-256 manifests.
- **Harness:** a self-contained offline ABX player
  (`materials/abx/player/index.html` + `app.js` + `manifest.js`) presenting A/B/X per
  trial, recording responses with ISO-8601 timestamps, writing one results JSON per
  listener, and unable to reveal the mapping (no lane data present). Verified end to end
  by the preparing agent with **dummy trials only, then reset**: full 96-trial dummy
  session through the real player code (structure, randomization, timestamps, no-lane-token
  checks) PASS, plus an in-browser load check of `?selftest=1`; log
  `selftest/selftest-log-2026-12-02.txt`. **No listener trials were run; no results exist;
  nothing was analyzed.**
- **Deliverables:** registered protocol (above, byte-identical copy in the private
  workbench) and private workbench **batch 5**
  (`archive/od11-post-m6-listening-prep-2026-12-02`; dated directory
  `artifacts/evidence/2026-12-02-od11-post-m6-listening-prep` with protocol, encode
  harness + both runs, OD-10 match verification, materials + manifests, sealed key,
  player + selftest log, blank results template, env, `MANIFEST.md`/`SHA256SUMS` updated).
- **Trial-instructions summary for listeners:** open the player page
  (`materials/abx/player/index.html`) locally or via any static server; enter a listener
  ID; run 6 conditions × 16 trials (play A, B, X — replay freely — then answer "X is A" or
  "X is B"); at the end download the results JSON **unedited** and submit it to the test
  administrator (default: `results/submitted/` of workbench batch 5, one file per
  listener). Files are opaque codes by design; the sealed key is revealed only after all
  trials of all listeners are submitted; scoring and analysis (protocol §6) are a separate
  later step.
- **Boundary:** Q31 remains the production default and numerical reference; M4.4 remains
  the last accepted milestone; M4.5/M5/M6 acceptance continues to rest on the post-M6
  independent review plus the metrics and listening phases of the post-M6 bundle, of
  which this is the preparation of the listening phase only. **The listening phase's
  trials and analysis remain outstanding; OD-11 closes no gate and accepts nothing.**

## Disposition ledger — retrospective numbering (recorded 2 December 2026)

The owner dispositions listed below were granted by **explicit owner statement in the project
conversation without a number being assigned at the time**. They are numbered retroactively here so
that the historical record (which cites them descriptively) and the numbered decisions resolve to
the same authority mechanism — the OD-4 precedent: an explicit owner statement in the project
conversation, bounded by a merged request or by the recorded scope, recorded in this repository.

| ID | Disposition | Granted | Authority / provenance | Where it landed |
|---|---|---|---|---|
| **OD-5a** | **M4.5 scope extension** (test-only): the `m4_3_clip_cap` spread-lane contract re-characterized in place to the recorded M4.5 law, and the `g1_maximum_rows` corpus maximum-utilisation evidence row re-recorded. Unnumbered when granted. | **1 December 2026** | Explicit owner statement in the project conversation, **same conversation and session as OD-5**; the owner delegated both dispositions to the implementing agent after the §4 stop condition was reported with evidence. Recorded descriptively as "Scope extension (test-only, owner disposition, same conversation)". | [M4.5 implementation report](assessment/M4.5-spread-energy-implementation-report.md) §4; PR #26, merge commit `90127400f6f67ffdc5953e84b6e2428965b794e8` (1 December 2026). |
| **OD-6a** | **M5 movement disposition**: the recorded M5 §5 movement surfaces (13 moved tests + the six `r21b_p0b_*` monitor signatures + the 12 corpus-audit rows) re-recorded with old values retained verbatim. Unnumbered when granted. | **1 December 2026** | Explicit owner statement in the project conversation, **same authority mechanism as OD-4/OD-5/OD-6**; recorded descriptively as the "owner movement disposition" (see the M5 section above and the M5 report §9). | [M5 implementation report](assessment/M5-pcm-floor-implementation-report.md) §9; [falsification addendum](assessment/M5-OD6-request-falsification-addendum-2026-12-01.md) (1 December 2026); PR #30, merge commit `1367b0b` (1 December 2026). PR #29 was closed unmerged (stranded commit) and #30 is the replay that landed. |
| **OD-9** | **Post-M6 independent-review remediation** (test and documentation only): the 18 compound-row mechanism strings in `tests/audit.rs` corrected to the audited T values with the pre-correction strings retained verbatim, the frame-sweep `max_round_delta` pinned at `<= 2`, the report §10 per-row verification claim corrected by dated addendum, and this ledger plus the review registration. | **2 December 2026** | Explicit owner statement in the project conversation (granted in the project conversation; recorded per the OD-4 precedent), scoped to the **accepted findings** of the post-M6 independent review (Muse 1.3 via OpenCode, read-only, 2026-12-02). | Branch `docs/fpe-m6-review-remediation` from `origin/main @ 14f1121` (the squash of PR #32); [M6 report addendum](assessment/M6-preecho-state-implementation-report-addendum-2026-12-02.md); [post-M6 independent review](assessment/post-M6-independent-review-2026-12-02.md). |
| **OD-10** | **Post-M6 bundle phase 2 — objective quality metrics** (measurement and archive only): measure FPE vs Q31 at matched operating points on the existing differential corpus, archive the raw evidence in the private workbench, and register a metrics report; public Ferrite read-only except that registration. | **2 December 2026** | Explicit owner statement in the project conversation, **same authority mechanism as OD-4–OD-9 and S1–S5** (recorded per the OD-4 precedent). Bounded by the recorded scope: Q31 stays the production default; no production/test/pin/monitor/tolerance/CI change; the four untracked WP1/WP2 reports untouched; no reset/clean/force-checkout/stash; conflicts presented to the owner. | Branch `docs/fpe-od10-metrics-registration` from `origin/main @ 14f1121` (OD-9 remediation tip `737373c`); [metrics report](evidence/post-m6/FPE-OD10-objective-metrics-report-2026-12-02.md); private workbench batch 4 (`archive/od10-post-m6-metrics-2026-12-02`). |
| **OD-11** | **Post-M6 bundle phase 3 — controlled listening test PREPARATION** (pre-registered ABX protocol, ABX file sets, harness, sealed key; **no listener trials run, no results analyzed**): public Ferrite read-only except the docs-only registration (branch + PR, not merged by the implementing agent); preparation artifacts in the private workbench; Q31 stays the production default; no production/test/pin/monitor/tolerance/CI change; the four untracked WP1/WP2 reports untouched; no reset/clean/force-checkout/stash; conflicts presented to the owner. | **2 December 2026** | Explicit owner statement in the project conversation (the owner's OD-11 tasking message: "Post-M6 bundle phase 3, controlled listening test, preparation under OD-11 (granted in the project conversation; record it per the OD-4 precedent citing that explicit owner statement)"), **same authority mechanism as OD-4–OD-10 and S1–S5** (recorded per the OD-4 precedent). | Branch `docs/fpe-od11-listening-registration` from `origin/main @ 4c784a3`; [listening-test protocol](evidence/post-m6/FPE-OD11-listening-test-protocol-2026-12-02.md); private workbench batch 5 (`archive/od11-post-m6-listening-prep-2026-12-02`). |
| **OD-32** | **D-4′ malformed-container verification corpus** (`aac-convert` input paths): deterministic FLAC/ADTS/MP4 mutation corpus (test-only), asserting typed `ConvertError` outcomes under a `catch_unwind` harness; panics/silent-successes are recorded findings, fixed only via separate requests. | **7 December 2026** | Explicit owner statement in the project conversation — "merged. please continue.", in response to the registered OD-32 request — same authority mechanism as OD-4–OD-31 (recorded per the OD-4 precedent). Test-only scope; not acceptance; no production change. | [OD-32 request (§6 grant)](assessment/Stage2-OD32-malformed-container-corpus-request-2026-12-07.md); branch `feat/od32-corpus`. |
| **OD-31** | **`r21b_p0b_*` pin re-record to the post-float FPE baseline + Clippy lint remediation**: the six stale-pin test failures re-recorded with old values retained verbatim in dated comments (full old→new table in the decision record); two `manual_range_contains` lint errors remediated. | **7 December 2026** | Explicit owner statement in the project conversation — "I grant.", in response to the ranked recommendation — same authority mechanism as OD-4–OD-30 (recorded per the OD-4 precedent). Test-only scope; not acceptance; no production change; a re-classification of the 3137-finding population remains separate owner-directed work. | [OD-31 decision record](assessment/Stage2-OD31-pin-rerecord-decision-2026-12-07.md); branch `feat/od31-pin-rerecord-clippy`. |
| **OD-30** | **Stage 2 post-deferral measurement/survey package** (one run): C1 non-FDK decoder coverage (source-built FFmpeg, pinned commit, native AAC decoder, no libfdk; per-stream delay-compensated comparison vs the FDK-lineage decode; no universal interoperability claim); C2 end-to-end performance baseline (OD-25-style interleaved paired benchmark, FPE vs Q31, distribution + hotspot attribution; no optimization); D robustness survey (docs-only findings register; no production fix authorized — each fix is its own request). | **7 December 2026** | Explicit owner statement in the project conversation — "Let's start on the sub-items.", in response to the registered OD-30 request — same authority mechanism as OD-4–OD-29 (recorded per the OD-4 precedent). Bounded by the request's §2 allowlist, §3 stop conditions, §4 reporting. Not acceptance; closes no gate; OD-11 untouched; quality track stays deferred per OD-29. | [OD-30 request (§6 grant)](assessment/Stage2-OD30-post-deferral-work-package-request-2026-12-07.md); branch `feat/stage2-od30-package`; [PR #69](https://github.com/whepper/ferrite/pull/69) merged as `66363f2`. |
| **OD-29** | **Stage 2 path-(a) deferral disposition**: the path-(a) artifact-fix track (late attack detection / audible pre-echo) is DEFERRED per the plan §5.5 kill rule (not reproduced on the registered corpus at VBR-5); all WP-A tooling is RETAINED for robustness/interoperability/measured-performance work; hypotheses (b)/(c) not probed — the OD-28 discovery time-box closes. | **7 December 2026** | Explicit owner statement in the project conversation — "Merged. I follow your recommendation here.", in response to the increment-4 report §3 recommendation — same authority mechanism as OD-4–OD-28 (recorded per the OD-4 precedent). Not acceptance; no gate closed; no perceptual claim; OD-11 untouched; no interoperability/conformance claim (D3 (b) unmet); WP-B not authorized. | [OD-29 decision record](assessment/Stage2-OD29-path-a-deferral-decision-2026-12-07.md); branch `vibe/stage2-od29-deferral-record-a61fc3`; evidence: [increment-4 report](evidence/Stage2-WPA-increment-4-full-corpus-preecho-report-2026-12-07.md). |
| **OD-28** | **Stage 2 WP-A D1–D3 bounded authorization** (thin first deliverable): frozen post-OD-27 FPE comparison baseline, complete payload accounting, one end-to-end traced failure path, non-FDK decoder disposition; starts the two-maintainer-week discovery time-box clock. | **7 December 2026** | Explicit owner statement in the project conversation — "I follow your recommendations", in response to the registered D1–D3 request — same authority mechanism as OD-4–OD-27 (recorded per the OD-4 precedent). Bounded by the merged request's allowlist (measurement-only) with defaults D2=(a) late attack detection / pre-echo and D3=(b) decoder requirement recorded-unmet; PC-1/PC-2 harness-readiness gate and stop conditions; WP-B and every encoder-decision change excluded. | [WP-A D1–D3 authorization request (§6 grant)](assessment/Stage2-WPA-D1-D3-authorization-request-2026-12-07.md); branch `vibe/stage2-wpa-d1d3-request-a61fc3`, [PR #62](https://github.com/whepper/ferrite/pull/62), merged by the owner as `a192aaf`. |
| **OD-27** | **FPE seam cleanup C1/C2 disposition** (movement disposition + numeric ratification): re-record the residual R2.2 baseline-monitor **observed** values and the single `m4_4` Case C band-level assertion produced by single-boundary quantization (old values retained verbatim), and ratify the C1 single-boundary chain / C2 persistent `FpePreEchoState` **together with** the representable stored-`05` §7 pre-echo history (`stored_image_f`) in place of the brief's raw continuous `prev_f`. Unnumbered when granted. | **6 December 2026** | Explicit owner statement in the project conversation — "I follow your recommendations here", in response to the implementing agent's recommendation after the stop-condition report — **same authority mechanism as OD-4–OD-11** (recorded per the OD-4 precedent). Bounded by the recorded scope: no pinned (right) value, tolerance, gate, CI skip rule, or known-divergence table rebaselined. | [Seam-cleanup decision record](assessment/FPE-seam-cleanup-C1-C2-decision-2026-12-06.md); branch `feat/fpe-seam-cleanup`, squashed `b2e3579ce8b8691482dfb4d3ac9c36ddd0983743`, [PR #58](https://github.com/whepper/ferrite/pull/58), merged by the owner as `04b12003a072e796ff21c38db77d0ac70c4bd586` (6 December 2026). |

**OD-27 is a movement disposition, not a scope extension:** it covers only the monitor/observed-value and `m4_4` re-recording named in [its decision record](assessment/FPE-seam-cleanup-C1-C2-decision-2026-12-06.md) §4, plus the ratification of the stored-`05` §7 pre-echo history; the C1/C2 seam removal itself had already landed under the owner's tasking. It rebaselines no pinned (right) value.

**OD-5a and OD-6a are subordinate records, not new authorizations:** they do not extend OD-5 or
OD-6, they cover only the test/monitor re-recording each one names, and they authorize nothing in
production. **OD-9 is likewise not acceptance** and closes no gate. **OD-10 is not acceptance either**: it authorizes measurement and its archive only, and the metrics phase's listening half remains outstanding. **OD-11 is not acceptance either**: it authorizes listening-test preparation and its archive only; no trials were run and no results exist or were analyzed, and the listening phase's trials and analysis remain outstanding. **OD-27 is not acceptance either**: it disposes of one movement surface and ratifies one numeric decision inside the FPE threshold chain; it closes no gate, authorizes no release, and makes no perceptual claim.

**Numbering rule (from 2 December 2026):** every owner disposition is assigned a number **at the
time it is recorded**, in this repository, together with its grant date, authority mechanism and
governing record. A disposition granted in the project conversation but not yet numbered is
recorded as *UNNUMBERED — PENDING NUMBER* rather than left descriptive, and is numbered
retroactively only through an entry in this ledger. No disposition may be cited by the words
"owner disposition", "same conversation" or "movement disposition" alone.

## Private FPE Workbench

The private companion repository [`whepper/ferrite-fpe-workbench`](https://github.com/whepper/ferrite-fpe-workbench) was initialized with archival commit `c6a90d86a1f589b294e2296dbc83417d3d5ba7f6`.

Its purpose is to preserve historical FPE drafts, original candidate artifacts, independent reviews, remediation reports, decision-support records, and experimental evidence with verifiable provenance. The initial archive contains 12 artifacts plus `README.md`, `MANIFEST.md`, and `SHA256SUMS`; all 14 manifest entries passed SHA-256 verification at archive creation.

The repositories have separate authority:

- **Public Ferrite** is authoritative for accepted project state, tracked specifications and decisions, implementation, milestone status, and explicit implementation authorization.
- **Private FPE Workbench** is authoritative as an archive of the retained historical/working copies and their provenance. It does not supersede public Ferrite records, establish owner acceptance, close validation gates, or authorize implementation.
- Where copies differ, preserve both and use the workbench manifest to establish provenance. Do not silently replace a public registered artifact with an archived original or vice versa.

For future worktree synchronization, inspect full Git status and target-commit path collisions first. Preserve and hash-verify colliding untracked artifacts in the private workbench before checkout; never force, reset, clean, delete, rename, or overwrite them. Retain temporary backups until post-sync verification is complete.

This repository separation does not alter milestone status or authorization. **Q31 remains the production default. OD-4 implementation authorization was granted 1 December 2026 (bounded by PR #18 + Rev 3.6) and the M4.4 implementation has been executed; M4.4 was subsequently OWNER ACCEPTED 1 December 2026 — ACCEPT WITH DOCUMENTED LIMITATIONS ([owner acceptance record](assessment/M4.4-owner-acceptance-2026-12-01.md); Gate 4 CLOSED, Gate 5 CLOSED, Gate 10 SATISFIED on the recorded evidence). M4.4 is the last accepted milestone; the acceptance closes and authorizes nothing beyond M4.4.**

## Latest worktree synchronization

The local `shiny-moon` worktree was synchronized to public Ferrite commit `f8bd2a9ecbcfa5d5c58b35da5f39028bf27bbec4` on 29 November 2026.

- Before: detached at `de2632881533c5f631095d33c1d78fa930c1aaef`, with 14 untracked files and no tracked modifications or staged changes.
- After: detached at the exact target commit, with a clean worktree and no tracked modifications or staged changes.
- Preservation: all 14 original untracked files were retained in local `stash@{0}`, stash commit `061dd7e1209a805ff257d4b3bc04fe715f894e19`; it was not applied or dropped.
- Integrity: all 12 FPE documents in the stash matched the private workbench archive's committed SHA256SUMS; all 14 stashed files matched their pre-stash hashes.
- No source, test, CI, manifest, pin, dependency, or production changes were made. No commit or push was made as part of the local synchronization.

This records the local handover report; the stash exists in the user's local clone and is not part of this public repository.

## Accepted milestones

| Milestone | Owner disposition | Authoritative record | Boundary |
|---|---|---|---|
| M4.1 | ACCEPT WITH DOCUMENTED LIMITATIONS | [m4-1-owner-decision.md](assessment/m4-1-owner-decision.md) | Does not authorize M4.2 or later stages by itself. |
| M4.2 | ACCEPT WITH DOCUMENTED LIMITATIONS | [m4-2-owner-acceptance.md](assessment/m4-2-owner-acceptance.md) | Does not authorize later stages by itself. |
| M4.3 | ACCEPT WITH DOCUMENTED LIMITATIONS | [m4-3-owner-acceptance.md](assessment/m4-3-owner-acceptance.md) | Explicitly does not authorize M4.4 or later stages. |
| M4.4 | ACCEPT WITH DOCUMENTED LIMITATIONS | [M4.4-owner-acceptance-2026-12-01.md](assessment/M4.4-owner-acceptance-2026-12-01.md) | Explicitly does not authorize M4.5 or later stages; Q31 remains the production default; closes and authorizes nothing beyond M4.4. |

## M4.4 — current state (Rev 3.6 registered by PR #16, 1 December 2026)

**Registration:** Rev 3.6 is the registered M4.4 specification following the merge of PR #16 at `7c705d1796b7530433cde74b94fa513d18b1d9fc`. Rev 3.4 remains preserved byte-for-byte as its predecessor. The outstanding numerical, test, and configuration evidence gates remain open. *(Registration-time wording, preserved: those gates were subsequently resolved by the owner acceptance of 1 December 2026 — see the [owner acceptance record](assessment/M4.4-owner-acceptance-2026-12-01.md) and the resolution note under "Remaining gates and authorization".)*

**Implementation authorization:** **GRANTED 1 December 2026** — OD-4 was granted by explicit owner statement in the project conversation, bounded by PR #18 + Rev 3.6, and the authorized implementation was executed from `main @ 95c79de` (see [the implementation report](assessment/M4.4-threshold-spreading-implementation-report.md)). Registration itself does not authorize implementation; the separate OD-4 owner decision did. **Owner acceptance was subsequently GRANTED 1 December 2026 — ACCEPT WITH DOCUMENTED LIMITATIONS** ([owner acceptance record](assessment/M4.4-owner-acceptance-2026-12-01.md)).

### Owner decisions already made

The owner approved the proposed Rev 2 OD dispositions:

- **OD-1: Option (a), conditionally approved.** Integer-exact Ld comparison in the test/audit path only; numerical rationale and the ≤2 ULP claim must be demonstrated; both affected corpus audits must be rerun; demonstrate that genuine ≥1 stored-LSB divergences cannot be masked; record under D4. No production arithmetic changes, tolerance widening, or unrelated gate changes. If the conditions cannot be demonstrated, retain the blocker and escalate.
- **OD-2: Option (a), approved with preservation conditions.** Apply the documented quarantine approach to the seven identified tests; preserve original assertions and historical expectations verbatim; do not delete tests, rewrite expected values, or silently rebaseline pins; document rationale/provenance and resulting test-count/CI-skip changes; keep `m43_mirror_vs_q31_composite_the_clip_contribution_is_bounded` active.
- These decisions approve only the stated dispositions and conditions. They do **not** accept Rev 3, close the remaining gates, or authorize implementation.

### Owner decisions of 30 November 2026 (D1/D2/D3/provenance gap)

- **D1 — numerical reference: ACCEPTED.** End-to-end absolute error `|ld_to_e(ld(st)) − st|`; exact stored integer `st` reference; stored-LSB unit.
- **D2 — error cap: ACCEPTED.** `st ≥ 1`: `≤ 2^−16` stored LSB; `st = 0`: exactly `0.25`; recovery invariant separate; analytical bound conditional on A1–A6; measurement valid for the recorded reference platform only.
- **D3 — WP2 exhaustive evidence: EVIDENCE ACCEPTED; PRIOR AUTHORIZATION NOT ESTABLISHED.** Completed evidence accepted for continued use with documented limitations; no prior execution authorization established; subsequent acceptance is not retroactive authorization; historical D3 authorization claim corrected by addendum.
- **Missing proposal (SHA-256 `167029f3f135d2333d93c30f072dc35be3e5c74ce027fd6d2306d650942366f3`): PROVENANCE GAP ACCEPTED.** Unavailable; do not reconstruct. *(1 December 2026: the proposal was located untracked in the public working tree and its SHA-256 verified byte-for-byte against this recorded value; it is archived in private workbench batch 3 (branch `archive/wp1-wp2-located-2026-12-01`, commit `9c5ef52`) together with three WP1 working reports. The gap-acceptance element is **SUPERSEDED on this single point** by the [located-artifact addendum](assessment/M4.4-WP2-proposal-located-addendum-2026-12-01.md); no other element of the 30 November 2026 decision is reopened; the original decision file is unchanged.)*
- Acceptance of evidence is not implementation authorization. See the standalone owner-decision record and the completion-report addendum of the same date.

### Registered candidate and review status

- **Registered specification:** Rev 3.6, registered by PR #16 merge commit `7c705d1796b7530433cde74b94fa513d18b1d9fc`, SHA-256
  `f61d3de38b9af692258bfffe70f3a923a7e815405feeaebbaddcd1a4287bc7fc` — an
  owner-decision archival based on Rev 3.5 registering the 30 November 2026 dispositions
  (D1 ACCEPTED, D2 ACCEPTED; D3 EVIDENCE ACCEPTED without prior authorization; missing-proposal gap ACCEPTED).
  Rev 3.5 (SHA-256
  `94eb82d04e6c30e31eba2b98bcba03da9f168e760d3308c911e0cf3b5d3eaab5`)
  is preserved byte-for-byte as the amendment base; Rev 3.4 (SHA-256
  `98e5b85cad071bbb88dfb96703b0eaad03e28da11daef7aa783e91d37da3b897`)
  is preserved byte-for-byte. See the Rev 3.6
  provenance block and change log (Appendix E). The WP2 mathematical review
  of the clarification proposal is complete (**PASS WITH FINDINGS** — F1
  LOW, F2 LOW, F3 LOW editorial, F4 INFO; no material defect); F3 is
  incorporated in Rev 3.6 §7.5.3(b). D1/D2 numerical definitions preserved; A1–A6 and platform
  limitations retained; scope restrictions and stop rules retained. PR #16 registered Rev 3.6. Registration does not grant implementation authorization.
- **Lifecycle:** REGISTERED — Rev 3.6 was registered by the merge of PR #16; the independent
  Mistral Large 4 review of Rev 3.4 is complete (**PASS WITH FINDINGS** — six
  findings, all LOW; no BLOCKER, HIGH, or MEDIUM findings), and the focused
  Rev 3.4 consistency check is complete (**PASS** — a consistency check, not
  an independent review); the findings of both are dispositioned under the
  owner-accepted documentation cleanup. The WP2 mathematical review (proposal
  Rev 2) is complete as recorded above. No
  owner acceptance or
  implementation authorization is claimed for Rev 3.5. WP2 exhaustive
  validation is recorded in the WP2 completion report (retained in the [private workbench archive](https://github.com/whepper/ferrite-fpe-workbench/blob/f1d43a892daee0448ea116f6b487ad9ba3a36aa1/artifacts/docs/fpe/assessment/M4.4-WP2-completion-report.md); not part of the public tree)
  (two complete runs, deterministic; 0 failures, 0 violations); it is
  evidence only and does not close OD-1, grant OD-4, or authorize M4.4.
- **Predecessor:** Rev 3.3, SHA-256
  `537715aa92a41a8abc60fdb9fb3bf79f487477c40ac95946435195b177ac105a`
  (public tracked file; archived local original: `1094c34813445537d8f1144660537f14a1e1369c97207d6f1c4bd69498f2d3bf`).
  Its focused consistency check is complete (**PASS**, one minor editorial
  note); that verdict concerns Rev 3.3 only and does not transfer to
  Rev 3.4. Rev 3.3 is preserved byte-for-byte.
- **Independent review:** Mistral's Rev 3.2 review returned **PASS WITH
  FINDINGS** (no BLOCKER/HIGH/MEDIUM findings). The independent Mistral
  Large 4 review of Rev 3.4 returned **PASS WITH FINDINGS** (six findings,
  all LOW; no BLOCKER/HIGH/MEDIUM findings). Each verdict applies to its own
  revision only; no verdict transfers to another revision. The focused
  Rev 3.4 consistency check (**PASS**) is a separate, distinct consistency
  check — not another independent review; it must not be described as one.
- **Rev 3.3 remediation report:** SHA-256
  `c7eba4367232199c526e2410441029ce19b8c9f2ba7008cf3ad073359c7b4873` (public tracked file; archived local original: `82a74be241c963b3a2a1c85990f919cb138197a1bbcd572df3a8a3ad7e0ba6c5`).
- **Owner decisions:** OD-1 and OD-2 are recorded in the preserved owner-decision
  artifact. Their conditions remain binding. OD-4 was subsequently granted
  1 December 2026 (bounded by PR #18 + Rev 3.6); the authorized implementation
  was executed. The owner accepted M4.4 with documented limitations on
  1 December 2026 ([owner acceptance record](assessment/M4.4-owner-acceptance-2026-12-01.md)).
- **Registration baseline:** the Rev 3.2/3.3 candidate/evidence registration
  was based on
  `main @ 8c3aaab346ce8dd98963e42e5a858a64dfc1cbd1` (PR #11 merge). Rev 3.4
  was registered from `main @ 3e0c0d06eb19b020c19e0f708c5c7084154b6182`
  (PR #15 merge); PR #16 was based on that commit and merged as
  `7c705d1796b7530433cde74b94fa513d18b1d9fc`, registering Rev 3.6. Historical M4.4
  analysis and review records correctly retain their earlier `8e8ca49` baseline.

### M4.4 registration and supporting evidence

- **Registered specification:** Rev 3.6 is the public registered baseline following PR #16. Rev 3.4 is retained byte-for-byte as its predecessor.
- **Records submitted by PR #16:** Rev 3.6, the 30 November owner-decision record, and the WP2 completion-report addendum. The addendum corrects the historical D3 authorization claim while preserving the original WP2 completion report byte-for-byte.
- **WP2 mathematical review:** retained in the [private workbench archive](https://github.com/whepper/ferrite-fpe-workbench/blob/f1d43a892daee0448ea116f6b487ad9ba3a36aa1/artifacts/docs/fpe/reviews/M4.4-WP2-independent-mathematical-review.md), not included in the public Ferrite tree. Its PASS WITH FINDINGS verdict applies to the Rev 2 D1/D2 clarification proposal only.
- **WP2 exhaustive completion report:** retained in the [private workbench archive](https://github.com/whepper/ferrite-fpe-workbench/blob/f1d43a892daee0448ea116f6b487ad9ba3a36aa1/artifacts/docs/fpe/assessment/M4.4-WP2-completion-report.md), not included in the public Ferrite tree. Its evidence is accepted for continued use with the limitations recorded in the owner-decision record and public addendum.
- **WP1 evidence reconciliation:** [assessment/M4.4-WP1-evidence-reconciliation.md](assessment/M4.4-WP1-evidence-reconciliation.md) reconciles the accepted WP2 full-domain exhaustive evidence against Rev 3.6 §7.5.2/§7.5.3 and the evidence work plan (documentation-only; no gate closed, no authorization granted).
- **OD-4 authorization request:** [assessment/M4.4-OD4-authorization-request.md](assessment/M4.4-OD4-authorization-request.md) is a draft owner-decision package proposing a bounded WP3–WP7 scope, exclusions, and stop rules. WP0 is complete with PASS WITH FINDINGS, and the owner has approved implementation baseline `8e8ca4941011c06d793f013ac8fd95a74f6cb2a4` (see the WP0 owner-decision record). The request remains a request only and did not itself authorize implementation; OD-4 was subsequently granted 1 December 2026 by explicit owner statement in the project conversation (bounded by PR #18 + Rev 3.6) and the bounded implementation was executed (see the implementation report).
- Existing Rev 3.4 remediation and earlier review records remain historical records. Review verdicts and evidence acceptance do not close numerical or implementation-validation gates.

### Remaining gates and authorization

**RESOLVED 1 December 2026 by the [owner acceptance decision](assessment/M4.4-owner-acceptance-2026-12-01.md): Gate 4 CLOSED on the recorded evidence (OD-1 conditions 4–7 demonstrated), Gate 5 CLOSED (D4 value-discriminating post-remediation, verified independently in both Gate 10 reviews), Gate 10 SATISFIED by two independent AI model reviews dated 1 December 2026 (first review Mistral-family, closing review a different model family; both are AI model reviews — not human or organizational approval; the owner consciously accepted that standard). M4.4: ACCEPT WITH DOCUMENTED LIMITATIONS, with the limitations listed in the acceptance record carried verbatim from the evidence records. The bullets below are preserved as the historical record of each gate's state at acceptance time.**

- **Gate 4 / OD-1:** the full-domain recovery invariant and Rev 3.6 D1/D2 numerical-accuracy criterion are supported by the accepted WP2 exhaustive evidence, with the limitations recorded in the WP1 reconciliation report (reference-platform-only validity; re-implementation rather than production instrumentation; A1–A6 analytical assumptions). These computations are not outstanding for lack of execution. **Gate 4 remains unpassed** pending the owner's disposition: OD-1 condition 4 — both affected corpus-audit reruns (WP4b) — is **satisfied on executed evidence**. The corpus-identity prerequisite was specified in [assessment/M4.4-WP4b-corpus-identity-proposal.md](assessment/M4.4-WP4b-corpus-identity-proposal.md) (SHA-256 `8efb68f0f2de0ee2338f7558251d3fcc1ada22368c6b15880de3aa170c61624e`) and signed off (S1–S5, 1 December 2026; [owner decision](assessment/M4.4-WP4b-corpus-identity-owner-decision-2026-12-01.md)); both reruns then executed green on 1 December 2026 — zero threshold-Ld failures, widening counters pre-echo 17 / propagated-bound 48 / outside `q31_tol` 17, max delta 512 LSB, max utilisation 1.000000 — as recorded in the [completion report](assessment/M4.4-WP4b-completion-report-2026-12-01.md). Manifest findings F-WP4b-1 (three defective hash strings in the proposal; the files are byte-identical by git blob, so a documentation defect rather than corpus drift) and F-WP4b-2 (`audit.rs` hash superseded by the test-only `9dd9e034` change) are disclosed there; neither alters the audited inputs. **OD-1 conditions 5 (no-masking/boundary probes against the authorized OD-1 diff) and 6 (D4 record) are now demonstrated post-remediation.** The independent [Gate 10 review](assessment/M4.4-Gate10-independent-review-mistral-vibe-2026-12-01.md) showed the originally executed condition-5 probes did not constrain `EnergyAudit::compare_ld` (finding H-4: green with the OD-1 diff reverted or the boundary operator flipped) and that the condition-6/D4 dispatch assertion was vacuous (finding B-1); after the test-only remediation recorded in **Addendum 2** of the [implementation report](assessment/M4.4-threshold-spreading-implementation-report.md) (§§A2.1–A2.2), re-running the review's four mutations M1–M4 shows the condition-5 probes failing under both the operator flip (`>` → `>=`) and the revert to the pre-OD f64 form (3 tests each, previously 0), and the condition-6/D4 dispatch assertions failing **on values, not call counters**, under the Q31-delegation mutation (M1: `Case B … left: 2, right: 3`, `Case C … left: 62, right: 63`). The fourth probe is mutation-immune by arithmetic for a non-integer tolerance, asserted in-test and recorded as a residual limitation (A2.5). OD-1 condition 7 (no-widening proof) remains demonstrated in the executed bundle. Demonstrating conditions 5 and 6 does not close Gate 4, and neither does the completed condition-4 rerun evidence: closure is the owner's disposition on that evidence. If any condition cannot be demonstrated, retain the blocker and escalate.

- **Gate 8 / OD-2:** apply the seven-test quarantine with original assertions
  and historical expectations preserved verbatim; report exact test-count and
  CI-skip changes; re-verify the failure set at implementation time. OD-2 condition 6 remains open.
- **OD-3:** complete the all-production-sample-rate and all-production-
  bandwidth K12 sweep and all other implementation-time re-verification. OD-3 remains open.
- **Gate 5:** after the test-only remediation in Addendum 2 the dispatch
  evidence executes in the M4.4 suite — D1 window multipliers (mono/stereo,
  long/short), D2 (Q31 path never enters the float kernel), D4 (case B/C
  post-floor values), D5 (spread lane bit-exact with threshold-window counters
  only) and the executable part of D6 (Q31 kernels carry no FPE
  instrumentation). A2.1 records exactly what each test asserts. Gate 5
  closure remained an owner disposition; **Gate 5 was CLOSED by the owner
  acceptance of 1 December 2026** on this evidence.
- **Gate 10:** the independent numerical review of the implementation/evidence
  bundle has been executed — [Gate 10 review, 1 Dec 2026](assessment/M4.4-Gate10-independent-review-mistral-vibe-2026-12-01.md),
  verdict production kernel PASS WITH FINDINGS, evidence bundle NOT READY FOR
  ACCEPTANCE as then submitted (B-1 BLOCKER, H-1–H-7 HIGH). The findings were
  remediated test-only and recorded in Addendum 2 of the implementation report
  (7 tests added, 5 rewritten; suite 27 → 34 tests; focused 340/7/10 →
  347/7/10; Tier-A 718/0/12 → 725/0/12; M1–M4 mutation re-test). **The owner
  has accepted the Gate 10 remediation evidence.** A closing independent review by a different model family
  than the implementer and first reviewer — [Gate 10 closing review, 1 Dec
  2026](assessment/M4.4-Gate10-closing-review-independent-model-2026-12-01.md)
  (independent AI model review; not human or organizational approval; not
  owner acceptance) — re-verified the bundle adversarially at `f3d3e18`:
  production kernel PASS; all four first-review mutations re-run and caught
  (M1 29/5 with value-level failures, M2 29/5, M3 31/3, M4 31/3); all count
  identities and both WP4b audits reproduced (347/7/10, 725/0/12, 16/16, 2/2;
  17/48/17, max |Δ|=512, utilisation 1.000000); Gate 4 and Gate 5 conditions
  demonstrably satisfied on the recorded evidence (Gate 4 subject to owner
  disposition of the accepted-WP2-evidence limitations). Its findings: no
  BLOCKER/HIGH; one new MEDIUM documentation finding (a fourth defective
  printed hash string in the corpus-identity proposal, not consumed by either
  audit) plus carried LOW/INFO residuals. It closes no gate and changes no
  status. **Gate 10 was SATISFIED by these two independent AI model reviews
  under the owner acceptance of 1 December 2026; both reviews are AI model
  reviews, and the owner consciously accepted that standard.**
- **OD-4:** GRANTED 1 December 2026 by explicit owner statement in the project
  conversation, bounded by PR #18 + Rev 3.6; the authorized M4.4
  implementation was executed from `main @ 95c79de`. OD-4 was an
  implementation authorization only — not owner acceptance, and it closes no gate.

**The PR #16 registration did not itself authorize implementation work; registration does not grant implementation authorization. The separate OD-4 owner decision of 1 December 2026 did, and that bounded implementation has been executed.** Q31 remains
the production default and numerical reference. **M4.4 is the last accepted milestone: the owner acceptance (WP9) was GRANTED 1 December 2026 — ACCEPT WITH DOCUMENTED LIMITATIONS** ([owner acceptance record](assessment/M4.4-owner-acceptance-2026-12-01.md)): Gate 4 CLOSED, Gate 5 CLOSED, Gate 10 SATISFIED on the recorded evidence, with the documented limitations carried in that record. **The acceptance does not close or authorize anything beyond M4.4: M4.5 and later remain NOT authorized; it does not promote the FPE engine and changes no default.** WP2 evidence acceptance does not close gates and is not implementation authorization.

## FPE default promotion — OD-12 (registered 2 December 2026)

**OD-12 was granted 2 December 2026 by explicit owner statement in the project
conversation (owner: Jeroen Steenvoorde; recorded per the OD-4 precedent).**
Promotion scope: FPE becomes the production default, **both engines remain
explicitly selectable**, and the encoder tool identifies **the engine and the
version it used**.

| Artifact | Path | Status | SHA-256 |
|---|---|---|---|
| OD-12 decision record | [assessment/FPE-default-promotion-decision-2026-12-02.md](assessment/FPE-default-promotion-decision-2026-12-02.md) | **OWNER DECIDED (OD-12)** | `b3c60185ba81a34722e4ad32d86b654367774d847eed5d749207ef9c5296e740` |
| OD-12 implementation report | [assessment/FPE-default-promotion-implementation-report-2026-12-02.md](assessment/FPE-default-promotion-implementation-report-2026-12-02.md) | **IMPLEMENTATION EVIDENCE — NOT ACCEPTANCE; monitor disposition CLOSED by OD-13** | `d821b5cb59e94152a1337d6b87eb013312e68a798ae2436540cf8a165598b400` |
| Default-engine user documentation | [../../rust/docs/default-engine.md](../../rust/docs/default-engine.md) | **IMPLEMENTATION DOCUMENTATION** | `071590825e253cc5f2e665b8e96d9b8b5ced0555b3b135a48e37d8038660d4ae` |

Implementation executed on `feat/fpe-default-promotion` from
`origin/main @ 0f5dce34e300412702c284d8335e37fb220d5b30`. Validation: focused
**381/7/10** (unchanged), Tier-A **761/0/12**, `production_baseline` **2/2 with
byte-identical pins**, all milestone suites green, `aac-convert` green, decode
validation green on the pinned independent decoder. The promotion carries a
**deferred listening limitation** under the pre-registered OD-11 protocol (key
sealed; no trials run). The one item it left open — the R2.2 baseline monitor
exiting 1 solely because six pinned panic **line numbers** in
`fpe/tests/is_ms.rs` shifted by +4, assertion values unchanged, monitor file not
edited (outside the authorized scope, implementation report §6.1) — was
**CLOSED by OD-13 on 2 December 2026** (`6634e58`; see the OD-13 section below).

## R2.2 baseline monitor pin re-record — OD-13 (registered 2 December 2026)

**OD-13 was granted 2 December 2026 by explicit owner statement in the project
conversation (owner: Jeroen Steenvoorde; recorded per the OD-4 precedent).** It
authorizes the re-record of the six pinned panic **locations** in
`.github/scripts/ci-baseline-monitor.sh` that the OD-12 lane-naming edits moved
by +4 source lines, and it ratifies the OD-12 split default design and the six
test-only lane-naming edits in `rust/src/aac_enc/fpe/tests/is_ms.rs`. It is the
disposition of the single item OD-12 left open.

| Artifact | Path | Status | SHA-256 |
|---|---|---|---|
| OD-13 decision record | [assessment/FPE-monitor-pin-re-record-decision-2026-12-02.md](assessment/FPE-monitor-pin-re-record-decision-2026-12-02.md) | **OWNER DECIDED (OD-13)** | `42de5543663e8a753c926c9b1e2b7271df6a9d67779a339ab52423ea6107ca90` |

Executed on `feat/fpe-default-promotion` in `6634e58` (parent `5f9f63a`): the six
locations 3463/3500/3688/3966/4037/4079 became 3467/3504/3692/3970/4041/4083.
**Every assertion value is unchanged** — `agreeing frames` 152/365,
`evidence population` 3138/30 ×3, `sine-stereo: FPE ADTS byte length` 3162/3147
(`f_len`=3162, `f_hash`=0x0b7a13e695cf6832), `exactly one unsupported finding
(F-01)` 1330/1 — and `probe_envelope.rs:982:5` (47/3) is untouched. The old
locations are retained verbatim in the script's history block (PR #23
precedent). No pin, tolerance, gate, CI skip rule, quarantine, test, or workflow
changed; the 22-rule `ci.yml` skip block is byte-for-byte unchanged.

Validation: the monitor reproduced the defect before the change (6
`UNEXPECTED EXECUTION ERROR` verdicts, exit 1, actual panics at exactly the +4
locations) and classifies **7/7 with exit 0** after it; focused **381/7/10**
unchanged; Tier-A **761/0/12** with the unchanged 22-skip invocation; `git diff
--check`, `check-licensing.sh`, and `shellcheck` clean. PR #37 at head `6634e58`
is green on every check including both baseline-monitor steps
(`Build and self-contained tests (Rust 1.99.1)` and `Native AVX2 correctness`);
the only red check is the known informational `Clippy (informational,
non-gating)`. **OD-13 closes no gate, authorizes no release, and authorizes no
merge** (the owner merges); the OD-12 implementation report remains a historical
record and is not edited.

Companion, outside OD-13's pin scope: `80f27fb` re-aligns the oracle of
`.github/scripts/tests/ci-baseline-monitor-classifier-test.sh`, which was last
aligned before M4.4 (pre-M4.4 observed values) and had 6 of 35 checks failing
independently of this re-record. Test-only; result 35/35 green.

## Rules for the next agent

1. Read [INDEX.md](INDEX.md) and this file before searching.
2. Do not search broadly across unrelated worktrees or session history. Start with the exact `shiny-moon` worktree locator from the local handover; if that locator is unavailable, ask for it.
3. Do not modify source, tests, CI, pins, manifests, dependencies, or production behavior during specification/evidence reconciliation.
4. Do not claim the spec is ready, the gates are passed, or M4.4 is authorized until the corresponding evidence and owner decisions exist.
5. The production default is **FPE** (OD-12, 2 December 2026). Keep **Q31** in the tree, fully functional, byte-identical, and as the selectable **numerical reference**; do not rebaseline its recorded pins or comparisons without an explicit owner disposition.
6. Do not claim the listening phase is complete or that perceptual equivalence is established: it remains open under the pre-registered OD-11 protocol with the key sealed.

## Phase A/B hardening (3 December 2026)

- **OD-14 (Phase A) GRANTED and IMPLEMENTED.** Debug-only assertions in `rust/src/aac_enc/fpe/thresholds.rs`: round-trip check in `FpePreEchoState::from_stored`, size check in `FpePreEchoState::new`. The `apply_pcm_floor_f` and `control` length asserts were removed after validation (false positives — zip truncation matches Q31). Phase A.3 (M6 holder re-type) deferred to M7. Validation on the merged FPE-default baseline: focused 381/7/10, Tier-A 761/0/12, production_baseline 2/2, licensing + diff-check clean. No behavior change.
- **OD-15 (Phase B SIMD) GRANTED — OUTCOME: NOT LANDED.** NEON/AVX2 chunked-reduction `sumsq` wired into both energy kernels; reverted to scalar after `precision::a4_precision_corpus` failed (1 stored-LSB difference from summation order). Option 1 (SIMD-multiply + scalar-sum) measured 1.10–1.18× slower at typical band widths, so it was not landed either. Landed instead: bit-identical `pow2` exponent-bit construction in `energy.rs`. No pin/harness/tolerance change.

## M7 — OD-16 authorization request (3 December 2026)

- **REQUEST REGISTERED; OD-16 GRANTED FOR M7.1 ONLY.** [M7 OD-16 request](assessment/M7-OD16-authorization-request-2026-12-03.md) proposes the full-orchestration M7 scope (FPE-7.1 MS energies; FPE-7.2 grouping + grouped MS-Ld; FPE-7.3 TNS integration; FPE-7.4 output assembly), decomposed into four bounded sub-milestones per the one-call-site precedent. OD-16 was granted for **M7.1 float MS energies** only; M7.2–M7.4 remain unauthorized. Production allowlist for M7.1: `fpe/energy.rs`, `fpe/orchestrate.rs`; test-only `fpe/tests/`. Q31 remains the selectable numerical reference.

## M7.1 — OD-16 float MS energies (3 December 2026)

- **OD-16 GRANTED for M7.1 only** by explicit owner statement in the project conversation (recorded per the OD-4 precedent; bounded by the [M7 OD-16 request](assessment/M7-OD16-authorization-request-2026-12-03.md), PR #39). Scope: float MS energies (`fpe::energy::calc_ms_energies_f`, `05` §6.6/§6.8) + call-site swap in `fpe/orchestrate.rs`; test-only `m7_1_ms_energies.rs`.
- **IMPLEMENTATION COMPLETE — movement report, NOT acceptance.** New suite 6/6; pre-disposition focused **357/37/10** (30 movement failures on the exact MS assertions + 7 pre-existing); `production_baseline` **2/2 byte-identical** (internal reference path remains Q31). Sampled deltas max |Δmid| 14 stored LSB / 3.3e-7 relative; float lane ≥ Q31 (round-vs-truncate).
- **OD-17 movement disposition GRANTED 3 December 2026 (test/docs only)** and applied: MS-lane boundary envelope (`32 + |ref|/500`), MS-Ld energy-domain comparison with sentinel-flip allowance at the boundary floor, grouped MS-Ld energy-domain comparison, and the R2.2 observed-value re-record (evidence population 3138→3159 ×3, sine-stereo byte length 3162→3217, unsupported finding 1330→1342; pinned right values unchanged). Post-disposition: focused **387/7/10** (only the 7 pre-existing red tests), Tier-A **767/0/12**, R2.2 monitor **7/7 exit 0**. M7.2–M7.4 remain unauthorized; Q31 remains the selectable numerical reference.

## M7.2 — OD-18 FPE-owned grouping/output assembly (3 December 2026)

- **OD-18 GRANTED for M7.2 only** by explicit owner statement in the project conversation ("Let's move to M7.2"), recorded per the OD-4 precedent; bounded by the [M7.2 OD-18 request](assessment/M7.2-OD18-authorization-request-2026-12-03.md). Scope: `fpe/output.rs` owns the assembly flow, reusing the exact integer regroup (`psy::group_short_channel`) and `calc_ld_data`; **bit-identical by construction**.
- **IMPLEMENTATION COMPLETE — no movement.** New suite 3/3 (short/long assembly bit-identical to `psy::finish_channel`, grouped offsets/MS-Ld exact); focused **390/7/10** (the same 7 pre-existing red tests), Tier-A **770/0/12**, R2.2 monitor **7/7 exit 0**, `production_baseline` 2/2 byte-identical.
- **Deferred:** grouped-Ld float formula `log2(E_f)/64` (needs a parallel float energy through TNS; separate OD). M7.3 (TNS integration) and M7.4 remain unauthorized; Q31 remains the selectable numerical reference.

## M7.3 — OD-19 TNS integration (3 December 2026)

- **OD-19 GRANTED for M7.3 only** by explicit owner statement in the project conversation ("Let's move to M7.3!"), recorded per the OD-4 precedent; bounded by the [M7.3 OD-19 request](assessment/M7.3-OD19-authorization-request-2026-12-03.md).
- **Finding:** the TNS value lane was already integrated at M7.2 (detect on Q31 representation, sync, active-OR, f64 encode/filter, float energy recompute from M3, integer overflow rescale, LFE/D-022 early-outs). No value-arithmetic change was needed.
- **IMPLEMENTATION COMPLETE — no movement.** Bit-identical allocation removal in `tns::encode`/`parcor_to_lpc` (stack `[f64; 12]` instead of per-filter `Vec<f64>`). New suite 3/3; focused **393/7/10**, Tier-A **773/0/12**, R2.2 monitor **7/7 exit 0**, `production_baseline` 2/2 byte-identical.
- **Deferred:** the redundant short-path Q31 energy recompute (FPE-specific variant; separate OD); the long-path Q31 recompute stays for `shiftBits` (ADR-0005). M7.4 remains unauthorized; Q31 remains the selectable numerical reference.

## M7.4 — OD-20 output Ld formulas / assembly verification (3 December 2026)

- **OD-20 GRANTED for M7.4 only** by explicit owner statement in the project conversation ("Let's move to M7.4"), recorded per the OD-4 precedent; bounded by the [M7.4 OD-20 request](assessment/M7.4-OD20-authorization-request-2026-12-03.md).
- **Finding:** the `05` §6.8 Ld conventions (grouped energy `log2(E_f)/64` with `≤0 → −1`; threshold Ld with the `−33/64` floor) and the §6.7 integer regroup are already implemented by `psy::grouped_ld`/`grouped_ld_clamped` + M7.2 assembly. M7.4 is **verification only**; no production change. Pre-quantization float Ld (parallel float lane through TNS/thresholds) is explicitly out of scope and not recommended.
- **IMPLEMENTATION COMPLETE — verification.** New suite 4/4; focused **397/7/10**, Tier-A **777/0/12**, R2.2 monitor **7/7 exit 0**, `production_baseline` 2/2 byte-identical.
- **M7 orchestration value lane complete** (M7.1 MS energies, M7.2 grouping/assembly, M7.3 TNS integration, M7.4 output Ld verification). The representation lane remains Q31 by design (ADR-0005). Next: M8 (full differential validation, public API) and the OD-11 listening phase; M8 remains unauthorized.

## M8 — OD-21 bounded full differential validation (3 December 2026)

- **OD-21 GRANTED (bounded)** by explicit owner statement in the project conversation ("Let's do M8. Maybe not do listening tests but let an independent model do a review on the M7/M8 work."), recorded per the OD-4 precedent; bounded by the [M8 OD-21 request](assessment/M8-OD21-authorization-request-2026-12-03.md).
- **Gate status (recorded evidence):** G3 **PASS (Tier-A/production-baseline subset; Tier-B clause BLOCKED, package not recorded)**; G4 **PASS (kernel-level property subset)**; G5 PASS (CI decode job); G7 PASS (licensing + diff-check); G1/G2 C↔FPE Tier-B **BLOCKED** (requires the pinned C reference/oracle/decoder; no pass claimed); G6 not run (M9); G8 partial; G9 **superseded by OD-12** (FPE is the production default; Q31 is the selectable numerical reference).
- **Independent review (2026-12-03):** [independent AI model review](assessment/M8-independent-review-2026-12-03.md) — **PASS WITH FINDINGS**, no BLOCKER, 2 HIGH (M7.1 call-site unguarded; M8 G3 overclaim), 6 MEDIUM, 7 LOW, 2 INFO. **Not human/organizational approval, not acceptance.**
- **OD-22 remediation (test/docs only, granted 3 December 2026)** applied: H-1 test-only MS-lane dispatch counter asserted by the differential harness (a Q31 call-site revert now fails); M8 gate labels qualified; M8 property-test non-vacuity added; review artifact registered; M7.1 report header corrected; stale FPE module docs refreshed; M7.3 LFE/D-022 coverage recorded; M7.4 exact-floor case added.
- **Boundary:** no production arithmetic/Q31/tolerance/pin/CI/monitor change. M9 and the OD-11 listening trials remain outstanding.

## M9 — OD-23 performance evaluation and final audit (3 December 2026)

- **OD-23 GRANTED (bounded)** by explicit owner statement in the project conversation ("Merged. Let's do M9"), recorded per the OD-4 precedent; bounded by the [M9 OD-23 request](assessment/M9-OD23-authorization-request-2026-12-03.md).
- **A/B performance:** OD-24 arm-order probe (VBR-6 stable −0.73 %; VBR-5 range −1.45 %…+1.22 %, sign flips) plus the **OD-25 formal pre-registered G6 run**: n=30 interleaved pairs, VBR-6, **median −0.0486 %, exact distribution-free 95 % CI [−0.5707 %, +0.1365 %]** → **G6 PASS** (upper bound ≤ +2 %). Attribution profiling remains not executed (residual). Coarse allocation audit: FPE ~+2.6 % alloc calls / ~+1.4–1.5 % bytes vs Q31.
- **C↔FPE Tier-B attempt:** **BLOCKED** — `FDK_REF_DIR` unset, no reference checkout, no `cpp/` tree, `AAC_DEC_BIN` unset; no G1/G2 pass claimed.
- **Final audit (FPE-9.2):** full M7–M9 range over `energy.rs`/`thresholds.rs`/`tns.rs`/`psy.rs`: zero commits in `energy.rs`/`thresholds.rs`; `psy.rs` visibility only (3/3); `tns.rs` bit-identical stack arrays (12/4) + doc/const (4/4). No Q31 arithmetic/representation change. FPE remains the production default (OD-12); Q31 is the selectable numerical reference. No downstream **source** change; the M7.1 converter output pin movement is recorded.
- **Risk register (`10`) reconciled:** R-19 CLOSED; R-01 retained with corrected Q31-reference wording; R-11 no longer claims G1–G5 pass (Tier-B BLOCKED); R-13 **G6 PASS** on the formal run; R-14 retained with coarse allocator evidence.
- **Boundary:** no production change; G6 PASS on the formal pre-registered run; G1/G2 Tier-B BLOCKED; G8 remains partial (independent AI review, not acceptance). The OD-11 listening trials and owner acceptance remain outstanding.

## Owner acceptance and Tier-B proposal (3 December 2026)

- **M7/M8/M9 owner acceptance — ACCEPT WITH DOCUMENTED LIMITATIONS.** The owner stated "I accept" in the project conversation on 3 December 2026, following the M9 merge. Recorded in [M7-M9-owner-acceptance-2026-12-03.md](assessment/M7-M9-owner-acceptance-2026-12-03.md). The acceptance covers the M7 orchestration migration, bounded M8 validation (G3/G4/G5/G7), the M9 audit, and the formal G6 PASS (VBR-6). It explicitly carries: **G1/G2 Tier-B BLOCKED**, **no perceptual evidence** (OD-11 trials not run), G6 VBR-6 only, G8 AI reviews only, G9 superseded by OD-12. It does not close G1/G2, does not claim perceptual equivalence, and authorizes no new production change.
- **Tier-B provisioning proposal — OWNER DECISION REQUESTED.** [Tier-B-provisioning-proposal-2026-12-03.md](assessment/Tier-B-provisioning-proposal-2026-12-03.md) proposes Option A (pinned external FDK-AAC checkout at `f14ad40a…` + `check-reference.sh` + `enc_oracle` + Rust-side oracle-dump harness), Option B (containerized/CI re-run), and Option C (private-archive fallback), with licensing guardrails, harness changes, effort, and stop conditions. It authorizes nothing and closes no gate.
- **OD-11 listening trials remain outstanding** (deferred by the owner; the AI reviews are not perceptual evidence).

## Tier-B provisioning — Option A (3 December 2026)

- **Reference provisioned:** `whepper/fdk-aac-reference` at pinned `f14ad40a574a4132df947d15e9fb14bee91cc8a5`, checked out outside the repo; `check-reference.sh` OK; reference library + `enc_oracle` built; 15 fixture dumps generated.
- **Q31 Tier-B:** **13 pass / 2 skip / 0 fail** — the two IS-probe tests skip for missing `IS_PROBE_WAV`/`IS_C_ORACLE`; the driver correctly reports **INCOMPLETE (exit 2, SKIP ≠ PASS)**.
- **C↔FPE first stage:** new `m9_tierb_fpe.rs` S1/frontend comparison against the oracle dump **passes** on the `sine-stereo` fixture. This is **one stage/one fixture**, not G1/G2.
- **G1/G2 remains BLOCKED/PARTIAL** — the full §4-stage/§6-corpus comparison, the `tol_C_FPE` per-band envelope, and the IS-probe inputs remain outstanding. Result record: [Tier-B-provisioning-result-2026-12-03.md](assessment/Tier-B-provisioning-result-2026-12-03.md).
- **OD-26 GRANTED (3 December 2026)** by explicit owner statement in the project conversation ("I follow your recommendations"), recorded per the OD-4 precedent, bounded by the merged [OD-26 request](assessment/TierB-OD26-authorization-request-2026-12-03.md). IS-probe disposition **(b)** (skip disposition); Option B deferred; the S2 tag→stage mapping is a reviewable deliverable. The first execution unit is delivered — see the [S2 harness report](evidence/post-m6/Tier-B-OD26-S2-harness-report-2026-12-03.md): the oracle tag→stage mapping (correcting the provisioning result's `THR0`-family vs `PSY THR` wording), the C↔FPE S2 comparison on `m2-sine-stereo-48k` f5 under the documented `tol_C_FPE` envelope with per-row classification, the C↔Q31 control arm (Q31 `thr_exp` bit-exact; band-8 THREXP divergence attributed to the documented M5 PCM-floor law; the ch1 band-16 avoid-hole flip is engine-independent), and the Tier-B driver inventory extended with the three `m9_tierb_fpe` tests. Driver verdict on x86_64-unknown-linux-gnu: **15 pass / 2 skip / 1 fail of 18** — the failure is the pre-existing `phase1i_multitone_f5_tier_b` platform finding (MS mask mismatch vs the oracle; oracle `MSD` run-to-run deterministic; S1 `SPEC` dump carries documented uninitialized-scratch garbage), recorded for owner triage, not caused by OD-26. Tier-A matrix untouched and green (792 passed / 0 failed / 12 ignored, 22 filtered). **G1/G2 remains BLOCKED/PARTIAL** (S3 delivered in the second unit — kernel parity bit-exact, FPE-input census 14/4096 flips within |Δq|≤2; S4 delivered in the third unit — kernel parity bit-exact at inv=0/1/2, FPE-input census zero scf flips; S5 delivered in the fourth unit — sectioning + noiseless bit-count kernel parity bit-exact (4+1 sections, dyn 303/14); S6/S8 delivered in the fifth unit — distribute_bits + finalize-path kernel parity bit-exact (gpe/gpecorr, grant-state evolution, totFill/align/total), S8FINAL ownership mapping verified, FPE stream census Δtotal=+64 recorded; the full §6 corpus sweep delivered in the sixth unit — 120 frame-sets across all 15 fixtures: S3Q/S4SCF/S4GAIN/S5/S6-finalize bit-exact everywhere, plus a NEW ±1-LSB S3 dist/energy divergence class (470 rows, S3Q bit-exact, scalar==SIMD, 2 downstream S4Q flips; candidate mechanism the inverse-quantization chain, pending root-cause) recorded for owner triage; driver 19 pass / 2 skip / 2 fail of 23); the root-cause unit is delivered in the seventh unit — the ±1 class is fully explained as an oracle-build `fMult` arithmetic-semantics artifact, not a port defect: the x86_64 reference build selects the generic `fixmul_DD` fallback (`((INT64)a*b)>>32)<<1`) while both the ARMv8 reference and Ferrite's `q31.rs::fmult` use `smull`+`asr #31` (`floor(a*b/2^31)`); the sole differing sub-step on the compared path is the raw `fMult` inside `CalcLdData`'s Taylor loop (`fixpoint_math.h:840`), step-isolated by a scratch C differential fuzz (replica with ARMv8 `fMult` matches Ferrite 0/100,000 mismatches; the same replica with x86_64 `fMult` matches the oracle 0/100,000; direct oracle-vs-Ferrite fuzz: 3,769/100,000 inputs differ, every one exactly 1 LSB) — see report §12 for the full evidence, the C7 cross-platform implication (the C reference's own LD-domain outputs differ by ±1 between x86_64 and ARMv8 builds), and the owner disposition options (recommended: pin as KNOWN-DIVERGENCE(oracle-platform)); no pin or classification applied pending the owner's choice; driver unchanged 19 pass / 2 skip / 2 fail of 23). **Owner disposition (a) GRANTED 3 December 2026** by explicit owner statement in the project conversation ("I follow your recommendations" toward a very high quality and bug free encoder engine), recorded per the OD-4 precedent: the ±1 S3 class is pinned as KNOWN-DIVERGENCE(oracle-platform fMult semantics), the S2 classified findings and the S6 census (Δtotal=+64) are accepted as recorded, and the consolidated close-out with a G1/G2 recommendation is authorized. The eighth (final) unit applies the classification: `tierb_s345s6_kernel_parity_corpus` now verifies every finding row against the pinned signature (S3DIST |Δ|=1, S3EN components ≤1, S4Q |Δ|=1) and records in-signature rows as KNOWN-DIVERGENCE(oracle-platform fMult) — printed loudly, never unqualified parity — while any row outside the signature still fails; corpus verdict 120 frame-sets, 472 classified rows (470 S3 ±1 + 2 downstream S4Q flips), 0 outside the signature; **driver 20 pass / 2 skip / 1 fail of 23** (the sole failure the pre-existing multitone x86_64 platform finding, §5 of the report, pending aarch64-side evidence). The consolidated Tier-B close-out with the stage-by-stage table and the **G1/G2 recommendation** (G1: satisfied-with-recorded-divergences on the pinned x86_64 oracle surface, with the multitone platform arm and the IS-probe disposition (b) as standing conditions; G2 and acceptance: owner's call; OD-11 listening trials remain the outstanding perceptual evidence) is report §13; the corpus test still self-skips in standard CI.; no gate claim.
- **OD-26 authorization request REGISTERED (3 December 2026) — OWNER DECISION REQUESTED, NOT AUTHORIZED.** [TierB-OD26-authorization-request-2026-12-03.md](assessment/TierB-OD26-authorization-request-2026-12-03.md) requests a bounded, test-only authorization to complete the C↔FPE Tier-B comparison harness under Option A: the S2 oracle-tag→stage mapping as its own deliverable, the S2–S8 comparisons on the full `07` §6 corpus under the documented `tol_C_FPE = q31_tol + Q_b + T_b + 1.5` envelope, loud-skip (SKIP ≠ PASS, exit 2) discipline, triage with pins only on further owner approval, and a Tier-B report under `docs/fpe/evidence/`. It also records that the pinned reference `f14ad40a…` is now available in the published remote `whepper/fdk-aac-reference` (ancestor of its `main`; the proposal's Option C network question is moot), defers Option B, and requests an IS-probe sub-decision (default: skip disposition (b)). No production, pin, tolerance, CI, or monitor change; no gate claim. Estimated effort ~3–5 days to a full G1/G2 evidence run.

## FPE seam cleanup — C1 single boundary quantization + C2 persistent `FpePreEchoState` (OD-27, registered 6 December 2026)

**OD-27 was granted 6 December 2026 by explicit owner statement in the project
conversation (owner: Jeroen Steenvoorde; "I follow your recommendations here",
recorded per the OD-4 precedent, numbered retroactively at registration per the
2 December 2026 numbering rule).** It disposes of the movement produced by
single-boundary quantization and ratifies the numeric resolution of the C2
pre-echo history. The seam removal itself had already landed under the owner's
tasking; this decision covers the two items that task's stop-condition
discipline withheld.

| Artifact | Path | Status | SHA-256 |
|---|---|---|---|
| OD-27 seam-cleanup decision record | [assessment/FPE-seam-cleanup-C1-C2-decision-2026-12-06.md](assessment/FPE-seam-cleanup-C1-C2-decision-2026-12-06.md) | **OWNER DECIDED (OD-27)** | `abeba467d068ace3ab06590f6fbc244d586c39508530d336ff5cddb96b489bb9` |

**What changed (merged `04b1200`, squash of `b2e3579`, PR #58; 15 files,
+657/−325).** *C2:* `FpeChannel.preecho` is now the persistent
[`FpePreEchoState`](../../rust/src/aac_enc/fpe/thresholds.rs) — the Q31
`PreEchoState` shadow, the lockstep `PreEchoState::control` call on a discarded
snapshot, the `thr.to_vec()` clone and the per-call `FpePreEchoState::from_stored`
`Vec` rebuild are gone, and `#[allow(dead_code)]` is removed.
*C1:* `advance_thresholds` reads the stored lane once and runs
clip → spreading → floor → pre-echo continuously in the f64 Q31-fraction domain,
writing **one** `fraction_to_stored` per band per window instead of one per
stage; `spread_energy` keeps its own single boundary write. The STOP-before /
START-after `reset_for_transition`, `set_enabled(true)`, the LFE skip, the window
iteration order, and both release-active guards are unchanged. **No Q31
production file was touched**; ADR-0005 remains in force.

**The numeric decision.** Memorizing the raw continuous pre-clamp `f64` in
`prev_f`, as the brief literally specified, breached the derived `q31_tol`
envelope — corpus audit `value=38 Ld=38`, 38 bands, worst excursion 518 stored
LSB — because the pre-echo cap term is amplified by `2^(scaling+1)` on the
`m_nm1` shift branch and the Q31 history it is compared against is a truncated
stored value. `prev_f` therefore memorizes the stored `05` §7 image
(`stored_image_f`), which is exactly representable in the stored lane: the
M6-accepted law with the seam removed, audit back to `value=0 Ld=0`. The C1
change alone was isolated as clean (audit 0/0 with `control` forced to the
stored image), so the breach was attributable to C2-as-specified.

**Recorded movements (old → new; no pinned value, tolerance, known-divergence
table, or CI skip rule rebaselined — the 22-rule `ci.yml` block is byte-for-byte
unchanged):** R2.2 baseline monitor **observed** values — `agreeing frames`
152 → 154, `evidence population` 3159 → 3137 (× 3), `exactly one unsupported
finding (F-01)` 1342 → 1336; the `sine-stereo: FPE ADTS byte length` signature is
**3217 unchanged** (observed `f_hash` unchanged), with two of the 15 pinned
streams changing content at identical length (`sine-stereo-44100`
`0x55c7654f5f9f4446` → `0xbd60f32ca0fc7e46`, `probe-narrow-48k`
`0xa4fa76bf34bdb2e0` → `0xe16050cb221b0682`), all 15 Q31 values unchanged;
`m4_4` Case C band 10 **6 → 5** (delta vs Q31 **1 → 0**) while band 11 keeps the
63-vs-62 discrimination the case exists to prove. Old values are retained
verbatim in the monitor history block and the test doc comment; all other pinned
values, the 12-row corpus audit, `production_api`, the doctests and the
converter are unchanged.

**Validation (merged `main @ 04b1200`).** Builds clean with and without default
features; Tier-A **800 / 0 / 12** with 22 filtered; corpus audit
`energy=0 value=0 Ld=0 identity=0 unsupported=0`; R2.2 gate tests 19 pass /
6 expected divergences at the values above; `production_api` **6/6**; doctests
**19/19**; `aac-convert` green; baseline monitor **7/7, exit 0**; licensing and
`git diff --check` clean. PR #58 was green on every gating check (Tier-A, monitor,
`aac-convert`, CodeQL, AVX2); `Clippy (informational, non-gating)` is red from two
**pre-existing** `absurd_extreme_comparisons` denials (`m4_4_threshold_spreading.rs:637`,
`m4_5_spread_energy.rs:392`) untouched by this change.

**Measurement.** Allocation counts (deterministic, `aac_bench_wav` paired mode,
5 fixtures summed): FPE **898 871 → 878 506** while Q31 stays **876 035**, so
FPE's allocation overhead over Q31 falls from **+22 836 (+2.6 %) to +2 471
(+0.28 %)**, an **89.2 %** reduction of the gap. Timing is noise-dominated on
the measurement host (±1.5 pp): the largest fixture moves from **+1.71 %** to
**+1.27 %** FPE-vs-Q31, consistent with the removed allocation, but **no recovery
of the OD-10 +1.60 % figure is claimed**.

**Boundary.** OD-27 closes no gate, authorizes no release or version bump,
changes no default, does not touch M4.6/M7+/Tier-B, and makes no perceptual
claim: the OD-11 listening phase remains open with its key sealed
(`de538e0825b538cd97f3d7336842f6b9c04136930ca0044819cac99401392ae9`). Q31
remains in the tree, fully functional, byte-identical, and the numerical
reference.
