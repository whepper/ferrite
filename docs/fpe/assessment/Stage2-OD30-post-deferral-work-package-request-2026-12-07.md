# Stage 2 — OD-30 Bounded Authorization Request: post-deferral measurement and survey package (C1 non-FDK decoder coverage, C2 end-to-end performance baseline, D robustness survey)

**Date:** 2026-12-07
**Lifecycle:** **DRAFT — OWNER DECISION REQUESTED; NOT AUTHORIZED** — **SUPERSEDED (7 December 2026): OD-30 GRANTED — see §6**
**Public documentation baseline:** `main @ 7f7187e` (PR #68 merge; OD-29 recorded — the Stage 2 quality track is deferred and the WP-A tooling retained)
**Production/default engine:** FPE (OD-12; unchanged by this request — **no production change in any sub-item's first step**)
**Precedent:** the bounded OD-4…OD-29 line (conversation-granted, recorded per the OD-4 precedent); structurally closest: the [WP-A D1–D3 request](Stage2-WPA-D1-D3-authorization-request-2026-12-07.md) (measurement-only allowlist, loud skip discipline, stop conditions). OD-29 §4 recommended exactly these three follow-on candidates.
**Naming note:** these are **not** the Stage 2 plan's WP-B (the quality-candidate work package, which remains deferred and unauthorized). They are post-deferral work items C1, C2 and D.

---

## 0. Why one run instead of smaller PRs

The owner asked whether these can be combined. Analysis:

- **C1 and C2 are both measurement-only** under the same OD-28-style allowlist shape (test-gated code, tools, docs), they **share the retained WP-A harness, the same fixture corpus, the same pinned-reference decoder provisioning, and the same report discipline**. Combining them into one branch, one authorization, one validation cycle and one report (two sections) removes duplicated scaffolding without weakening any boundary.
- **D's first step is a survey** — docs-only, no production change. It rides in the same cycle without expanding the production boundary: the request **explicitly excludes any production fix**; each fix class arising from the survey becomes its own request (production-touching work needs its own differential validation, per the repo's precedent).
- **What cannot be combined:** D's follow-on production fixes. They change reachable behavior, require the differential suite and, for anything touching valid output, the Stage 2 plan's listening rule. Those remain separate per-finding requests regardless of this grant.

**Recommendation: one run (one branch, one authorization, one report) covering C1 + C2 + D-survey, with D's production fixes explicitly excluded.** If the owner prefers smaller PRs, C1+C2 is the inseparable core (shared provisioning) and D-survey splits cleanly.

## 1. Decision requested

**OD-30: a bounded, measurement-and-survey-only authorization** for three sub-items:

### C1 — Non-FDK decoder coverage (resolves the D3 (b) "recorded-unmet" into a first measured coverage result)

- Provision **one separately implemented, non-FDK-lineage AAC-LC decoder**: FFmpeg built from source at a **pinned commit** (`git.ffmpeg.org/ffmpeg.git`, commit recorded in the report), **minimal configure without `--enable-libfdk-aac`** (the native AAC decoder — an independent implementation; enabling libfdk would silently restore the FDK lineage and is prohibited by this request). Version, configure flags, toolchain, and invocation recorded.
- Run the retained WP-A tooling's generated streams — the four licensed R2.2 fixtures plus the resynthesis set — through it: structural acceptance (exit status, stderr policy, output length/priming/tail), decode cleanliness, and a **delay-compensated waveform comparison** against the FDK-lineage `aac-dec` decode of the same stream.
- Reporting: every earlier "requirement unmet" marking is updated by evidence — **no universal interoperability claim is made**; the result is stated per stream, under the pinned protocol, with the decoder provenance.

### C2 — End-to-end performance baseline (profile first; no optimization authorized)

- The OD-25-style **interleaved paired benchmark discipline** (`rust/examples/aac_bench_wav.rs` interleaved mode, `AAC_WAV_INTERLEAVE=1`, paired repetitions, warm-ups) run **end-to-end** (whole-encoder encode time, not kernel microbenchmarks) over the committed fixtures, at the current `main` — **FPE vs Q31** as the contextual pairing (there is no quality candidate; this is the baseline and hotspot map that any future measured-performance work must start from).
- Deliverables: distribution (not just means), paired statistics with uncertainty, worst items, and **hotspot attribution** (where profiled: which stages dominate) — the evidence the original performance review said must come before any SIMD or allocation work.
- **Explicitly out of scope:** any optimization, any allocation change, any production edit. The OD-10 timing figure is context, not a target.

### D — Robustness survey (docs-only first step; no production fix)

- Survey the public API surfaces (`ferrite-aac` encoder API, `aac-convert`) for: panic paths reachable from invalid but non-malicious input; error paths that abort loudly vs return typed errors; frame/tail/priming edge cases in error handling; coverage gaps in the existing error-path tests.
- Deliverable: a **findings register** (docs) with severity classes and, per finding, the recommended follow-up request shape. **No production change is made or authorized by this sub-item.**

## 2. Scope — the exact allowlist

**Measurement/survey-only files (new or extended):**

- test-gated additions to `rust/src/aac_enc/wp_a.rs` (or a sibling test module) for the C1 non-FDK decode comparison;
- `rust/tools/` additions or extensions for the C1 provisioning and C2 benchmark runs (read-only with respect to existing exit semantics);
- `docs/fpe/evidence/` (the combined report, two measurement sections + the survey findings register) and the matching `docs/fpe/INDEX.md`/`STATUS.md` registration entries;
- survey notes under `docs/` for D.

**Explicitly out of scope (unchanged):** production code of any kind (including `rust/convert/`), FPE arithmetic, Q31 kernels, block switching, thresholds, test pins, tolerances, CI workflows and skip lists, monitors, license headers, the pinned reference revision, the upstream C tree, the OD-11 protocol and artifacts, and **any production fix arising from the D survey** (each requires its own request).

## 3. Stop conditions

- FFmpeg source build fails, produces an FDK-linked binary, or its decode results are irreproducible across two runs → record versions and stop for an owner decision; never substitute the FDK decoder silently.
- Any pin, tolerance, monitor, or existing test signature movement → record old and new values verbatim and present the disposition to the owner before proceeding.
- Unexpected representation-decision or payload changes in any measurement-only comparison → stop-and-investigate (harness/input mismatch suspected first).
- The survey discovers a defect that risks data loss or security impact → report immediately to the owner rather than waiting for the survey report; do not fix it under this authorization.

## 4. Evidence and reporting

One combined report under `docs/fpe/evidence/` with: exact commands, all commit SHAs (Ferrite, pinned reference, FFmpeg), build flags and toolchains, fixture hashes, the C1 per-stream decode-comparison results, the C2 distribution and hotspot attribution with uncertainty, the D findings register, and limitations. `INDEX.md`/`STATUS.md` updated per the required update discipline; raw outputs with SHA-256 manifest archived in the private workbench. No perceptual claim is made anywhere in the package; C1 makes no universal interoperability claim; C2 makes no optimization claim.

## 5. Sequencing after this grant

Nothing in this request authorizes production changes. Each D finding that the owner wants fixed becomes its own request with its own validation plan; any future measured-optimization work starts from the C2 baseline under a separate request. The Stage 2 plan's §6 D4–D7 sequence remains untouched (the quality track stays deferred per OD-29).

## 6. Owner decision — OD-30 GRANTED (7 December 2026)

**OD-30 was granted 7 December 2026 by explicit owner statement in the
project conversation** (owner: Jeroen Steenvoorde; "Let's start on the
sub-items.", in response to the registered request — the same authority
mechanism as OD-4…OD-29, recorded per the OD-4 precedent). **All three
sub-items are granted as one run** under the request's §2 allowlist:

- **C1 GRANTED** — non-FDK decoder coverage per §1.C1 (source-built
  FFmpeg at a pinned commit, native AAC decoder,
  `--enable-libfdk-aac` prohibited; per-stream structural acceptance
  and delay-compensated comparison against the FDK-lineage decode;
  no universal interoperability claim).
- **C2 GRANTED** — end-to-end performance baseline per §1.C2 (OD-25-style
  interleaved paired benchmark, whole-encoder, FPE vs Q31; distribution
  + hotspot attribution; no optimization authorized).
- **D GRANTED (survey only)** — the robustness survey per §1.D as a
  docs-only findings register. **No production fix is authorized by
  OD-30**; each fix class becomes its own request.

Bounded by the request's §2 allowlist, §3 stop conditions, and §4
reporting discipline. OD-30 is a measurement-and-survey authorization
only: not acceptance, closes no gate, makes no perceptual,
interoperability, or optimization claim, does not modify OD-11, and
does not reopen the Stage 2 quality track (deferred per OD-29). The
request's §1–§5 text is retained verbatim above as the granted scope.
