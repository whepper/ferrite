# M9 OD-23 authorization request — performance evaluation and final audit (DRAFT)

**Status:** DRAFT — OWNER DECISION REQUESTED; NOT AUTHORIZED.

**Baseline:** `main @ 8d4e6b4` (M8 merged). Reference platform `aarch64-apple-darwin`, Rust/Cargo 1.99.1.

## 1. Scope

M9 is a measurement/audit/docs milestone (`09` §M9): no production change unless a budget finding is approved.

- **FPE-9.1 A/B performance** — FPE vs Q31 on the committed WAV fixtures at VBR-5/VBR-6, using the benchmark example with an engine selector; report paired encode-time deltas and the allocation notes.
- **FPE-9.2 Final audit** — Q31 kernel history (only visibility/bit-identical edits), default engine (FPE per OD-12; Q31 selectable reference), no downstream/manifest/dependency change.
- **FPE-9.3 Risk register** — update `10` with measured outcomes; close resolved risks.
- **FPE-9.4 Independent review** — an independent AI model review of the M9 measurement/audit (the owner requested an AI review; the OD-11 listening trials are a separate track and remain outstanding; recorded as non-perceptual, non-acceptance).

**Test/benchmark-only change:** add `AAC_WAV_ENGINE=fpe|q31` and `AAC_WAV_SKIP_PINS=1` to `rust/examples/aac_bench_wav.rs` (benchmark example, not production).

## 2. Explicitly out of scope

- Any production arithmetic, Q31 kernel, representation, tolerance, pin, CI, or monitor change.
- A formal G6 pass/fail if the fixed-sample CI protocol (`08` §3.2) cannot be executed at the predeclared N; report the preliminary measurement as such.
- The OD-11 listening trials; owner acceptance (a separate owner act).

## 3. Expected movement

**None** in production output; benchmark-example output only.

## 4. Validation

- Focused `(400)/7/10` unchanged, Tier-A `(780)/0/12`, `production_baseline` 2/2, monitor 7/7 exit 0.
- Benchmark runs recorded (FPE/Q31, VBR-5/VBR-6).
- Licensing + `git diff --check` clean.

## 5. Recommendation

Authorize the bounded M9. Record the performance result honestly (preliminary if the formal CI is not run), keep the Q31 audit evidence, and treat the independent AI review as G8-partial — not acceptance.