# Stage 2 WP-A — D1–D3 Bounded Authorization Request (thin first deliverable: frozen baseline, payload accounting, non-FDK decoder, one traced failure path)

**Date:** 2026-12-07
**Lifecycle:** **DRAFT — OWNER DECISION REQUESTED; NOT AUTHORIZED** — **SUPERSEDED (7 December 2026): OD-28 GRANTED — see §6**
**Public documentation baseline:** `main @ bd40d64` (PR #61 merge; the Stage 2 rev 2 plan is registered at this revision)
**Production/default engine:** FPE (OD-12, 2 December 2026; unchanged by this request — **no production change**)
**Precedent:** the bounded OD-4…OD-27 line (conversation-granted, recorded per the OD-4 precedent); structurally closest: the [Tier-B OD-26 request](TierB-OD26-authorization-request-2026-12-03.md) (bounded, test-only harness work with loud skip discipline and stop conditions). Like OD-26, this request is an authorization request, not an authorization record.
**Bounding document:** the [Stage 2 rev 2 plan](../../aac-enc-stage2-measurement-and-artifact-plan.md) — §3 (WP-A first deliverable), §3.2 (decoder roles), §4 (discovery/screening/confirmation), §5.5 (time-box), §6 D1–D3. This request does not modify the plan; it is the bounded authorization the plan's §6 anticipates.

---

## 1. Decision requested

The owner is asked to decide **D1–D3 of the Stage 2 plan §6: a bounded, measurement-only authorization for the thin WP-A first deliverable**, consisting of:

1. **(D1) the WP-A first deliverable and time-box start:** implement and run, under the plan's §3 scope:
   - the **frozen comparison baseline** — exact commit SHAs, `PsyEngineKind`, build profile/flags, toolchain, fixture hashes, encoder settings, input chunking, and initial FPE state recorded on both sides of every comparison; the frozen FPE reference for causal comparisons is post-OD-27 `main @ 7f642e7`;
   - **complete payload accounting** — actual payload bits per frame/item (raw data; ADTS transport reported separately), per-item deltas and worst items, per the M5.b split;
   - the **decision/trace harness for exactly one failure path** (selected under D2) covering the §2 observable-outcome rules: complete access units through flush compared byte-for-byte or by content hash (spectral data and equal-length changes included; transport split from payload), state tracing with the first local difference recorded separately from the first changed access unit, signed margins at the §1.2/§1.3 decision comparisons, and the three outcome classes;
   - **granting D1 starts the two-maintainer-week discovery time-box clock** (plan §5.5).

2. **(D2) the failure-path selection** — one of the plan's registered hypotheses for the first trace:
   - **(a) late attack detection / audible pre-echo** — *recommended default*: strongest mechanism-level rationale (short-block impulse response), directly instrumented by pre-onset decoded error against the upstream §1.1 block-switch decisions (choose vs. sum within grouping);
   - (b) stereo-image collapse — IS/MS decision margins at the §1.3 seams;
   - (c) bad rate-control recovery — PE → rate-control trace with actual frame payload bits.
   The default if the owner grants D1–D3 without specifying D2: **(a)**. The selection fixes only what the first trace instruments; it is not a candidate commitment and does not authorize any fix.

3. **(D3) the non-FDK decoder provision** — one of:
   - (a) the owner names (or procures) a separately implemented non-FDK AAC-LC decoder for the generated-stream interoperability check, with version, build, and invocation recorded by the harness report;
   - (b) the requirement is recorded as **unmet**: the WP-A report proceeds with the FDK-lineage check (`aac-dec`, per the M5.a/M5.b discipline) **only**, marks the interoperability requirement unmet in every report, and makes **no interoperability claim**; the FDK decoder is not substituted for the non-FDK witness.
   The default if the owner grants D1–D3 without specifying D3: **(b)**, recorded as a dated owner disposition per the OD-26 IS-probe precedent, with the option to switch to (a) later without a new authorization (provisioning is additive evidence, not a scope change).

Until a separate explicit owner decision is recorded, **WP-A remains NOT AUTHORIZED**. Nothing in this request claims a Stage-2 candidate, an audible effect, a bitrate saving, or a quality result; none exists.

## 2. Scope — the exact allowlist

**Measurement-only files (new or extended):**

- a WP-A trace module under `rust/src/aac_enc/` in the `m5b_measure.rs`/`m5g_census.rs` family (test-gated harness code; no production-path change), emitting the §2-plan comparison quantities for the D2-selected path;
- `rust/tools/` additions or extensions for payload accounting and the comparison runs (read-only with respect to existing exit semantics);
- `docs/fpe/evidence/` (the WP-A report with exact commands, baselines, hashes, corpus identity, results, and limitations) and the matching `docs/fpe/INDEX.md`/`STATUS.md` registration entries.

**Explicitly out of scope (unchanged):** production encoder behavior (any `rust/src/aac_enc/**` semantics outside `cfg(test)`/harness additions), FPE arithmetic, Q31 kernels, block switching, thresholds, test pins, tolerances, CI workflows and skip lists, monitors, license headers, the pinned reference revision, the upstream C tree (never edited, never vendored), the OD-11 protocol and its artifacts, and **WP-B in its entirety** — no candidate, no fix, no encoder-decision change of any kind is authorized by D1–D3.

## 3. WP-B boundary

This request authorizes only the WP-A first deliverable. **WP-B requires a separate owner decision (plan §6 D4–D7) after WP-A evidence is reviewed**, naming the track (§5.1 artifact fix or §5.2 efficiency fix) and the frozen preregistration record (D5). D1–D3 do not authorize: any encoder-decision change, any listening trial, any quality claim, or any change to the OD-11 registration. Screening/confirmatory-set registration (plan §4) may be *prepared* under D1 only as recorded hash lists, without inspecting confirmatory-set results.

## 4. Harness-readiness gate and stop conditions

- **Positive controls first (plan §2.1):** before the harness evaluates any real comparison, it must demonstrate **PC-1** (an equal-length access unit with a changed spectral payload is detected as class-(b)-or-worse) and **PC-2** (a delayed divergence reaches the payload only in a later access unit; first local difference and first changed access unit reported as separate ordered events). If either control fails, the harness is **not ready**; no candidate evaluation proceeds and the failure is reported.
- **Unexpected representation-decision change** in a value-only comparison → **stop-and-investigate** (suspected harness or input mismatch); never reported as a candidate effect without investigation (plan §1, §6 D7).
- Decoder (D3) not provisioned or failing → record unmet/failed with the invocation and output; never substitute the FDK decoder for the non-FDK witness and never claim interoperability.
- Corpus or fixture identity drift → hash fixtures and inputs; stop on mismatch rather than re-generate silently.
- Any movement in existing active tests, pins, monitors, or signatures → record old and new values verbatim and present the disposition to the owner before proceeding (the M5 §5/M6 §5 precedent).
- Time-box expiry (two maintainer weeks from the grant) → stop discovery work; report state and evidence; the kill/defer rules of plan §5.5 apply.

## 5. Evidence and reporting

- A WP-A report registered under `docs/fpe/evidence/` with: exact commands, both commit SHAs and build/toolchain identity, fixture/input hashes, the D2-selected path, the PC-1/PC-2 control results, the comparison results as the three outcome classes per stream ("on this stream, under this protocol" — finite-corpus statements only), payload accounting tables, decoder disposition (D3), and limitations.
- `docs/fpe/INDEX.md` and `STATUS.md` updated per the required update discipline; raw dumps/logs with a SHA-256 manifest archived in the private workbench (batch to be recorded).
- The report makes no perceptual claim; a trace anomaly justifies diagnosis only (plan §4).

## 6. Owner decision — OD-28 GRANTED (7 December 2026)

**OD-28 was granted 7 December 2026 by explicit owner statement in the project
conversation** (owner: Jeroen Steenvoorde; "I follow your recommendations", in
response to the registered request — the same authority mechanism as
OD-4…OD-27, recorded per the OD-4 precedent). **D1–D3 are granted with the
request's recommended defaults:**

- **D1 GRANTED** — the thin WP-A first deliverable per §1.1, and the
two-maintainer-week discovery time-box clock starts at this grant.
- **D2 GRANTED, default (a)** — the first trace instruments **late attack
detection / audible pre-echo** (selection fixes only what the first trace
  instruments; not a candidate commitment).
- **D3 GRANTED, default (b)** — the non-FDK decoder requirement is
**recorded-unmet** for the first deliverable: the FDK-lineage `aac-dec` check
runs, every WP-A report marks the interoperability requirement unmet, and no
interoperability claim is made; option (a) can be switched to later without a
new authorization.

Bounded by this request's §2 allowlist (measurement-only), §3 WP-B exclusion,
§4 harness-readiness gate (PC-1/PC-2 before any real comparison) and stop
conditions, and §5 evidence discipline. OD-28 is an implementation
authorization only: it is **not acceptance**, closes no gate, makes no
perceptual claim, does not modify OD-11, and does not authorize WP-B or any
encoder-decision change. The request's §1–§5 text is retained verbatim above
as the granted scope.
