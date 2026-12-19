# Evidence: M4.4 WP1 full-domain re-validation with deterministic libm (2026-12-19)

**Status: EVIDENCE DELIVERED — PENDING OWNER ACCEPTANCE BY ADDENDUM; NOT AN ACCEPTANCE; NO GATE CLOSURE; NO AUTHORIZATION.**

This package records a bounded, scratch-only full-domain re-validation of the
FPE M4.4 WP1 recovery invariant and the Rev 3.6 §7.5.3 D1/D2 numerical cap
after the deterministic pure-Rust libm rollout (libm 0.2.16) on `main @ 6e01b07`.
It is report-only evidence. It changes no production code, test, tolerance,
pin, default, CI rule, gate, milestone acceptance, limitation, or
authorization. The proposed owner disposition in
[PROPOSED-OWNER-ADDENDUM-DRAFT.md](PROPOSED-OWNER-ADDENDUM-DRAFT.md) is a
**draft** and is not accepted.

## Provenance

- **Date:** 2026-12-19.
- **Public baseline:** Ferrite `main @ 6e01b078b6265dc68254da143a15efe995732ace`
  (Ferrite 2.0.2 release preparation; `origin/main` == `main`). Work performed
  on branch `docs-m44-wp1-revalidation` in the isolated scratch worktree; the
  main checkout was untouched. `git status --short` was empty at session start.
- **Owner authorization basis:** owner approval of **"Scope + run
  re-validation (recommended)"** for M4.4 WP1 with current libm in the
  2026-12-19 digest decision. The bounded scope was scratch execution of the
  full-domain re-validation plus docs/evidence/manifest updates only.
- **Worker / model:** OpenCode agent (`opencode-go`, model
  `deepseek-v4.1-flash`, session model name "DeepSeek V4.1 Flash 1214"),
  branch `docs-m44-wp1-revalidation`. No independent reviewer has reviewed
  this package; owner acceptance/review is pending.
- **Archived WP2 harness provenance (stage 1 retrieval):**
  `whepper/ferrite-fpe-workbench`, branch `archive/wp2-m44-2026-11-30`,
  commit `f1d43a892daee0448ea116f6b487ad9ba3a36aa1` (shallow clone; worktree
  clean). Every listed SHA-256 matched the archived
  `MANIFEST-sha256.txt` before use:
  - `harness/src/main.rs`:
    `e7f136edd936241291ec07ed79bcc9db7f111c4e0d7e80fa4648a37a96ec556e`
  - `harness/target/release/m4_4_wp2_exhaustive`:
    `af500e725c38c8e88ce9e8cd335589eb1eb4233c9c7e92c89c4d0f9f1e65cba2`
  - `run1/chunks.txt` = `run2/chunks.txt`:
    `7b55f72026d4b18474773b31375197ef05c79ab00e769b84380cd9b3e3c055ba`
  - `run1/summary.json` = `run2/summary.json`:
    `e02b9323aab7c2cb477389ee3328784d2124ebc0befc568193cea2afb7ac4d26`
  - `MANIFEST-sha256.txt`:
    `abf6ccc6cd1e449c2731aa5f7eafdaf29e4340fe02b739c7ba7114edc2cb8365`
  The archived raw artifacts remain in the private workbench and were not
  copied into the public tree.
- **Archived WP2 results quoted for comparison (30 November 2026):** full
  domain `0..=2^31−1`, 0 failures, 0 violations, max
  `2.62260437011718750e-6` stored LSB at `st = 2023184933` (attainers
  3116318), `st = 0` exact `0.25`, 94 boundary probes all ok,
  `chunks.txt`/`summary.json` byte-identical across two runs, archived
  runtime ≈14.96 s per run.

## Host, toolchain, and build

| Item | Value |
|---|---|
| Host / target | macOS 27.0.1 (build 26A434), Darwin 27.0.0, Apple M5, `aarch64-apple-darwin` |
| rustc | 1.99.1 (`58cf8f9c3 2026-10-13`), LLVM 23.1.1 |
| cargo | 1.99.1 (`5f94df478 2026-08-27`) |
| Dependency | `libm = "=0.2.16"` (MIT), exact pin matching production `rust/Cargo.toml:63`; lockfile checksum `b6d2cec3eae94f9f509c767b45932f1ada8350c4bdb85af2fcab4a3c14807981` |
| Build command | `env -u RUSTFLAGS cargo build --release --offline` in `$SCRATCH/reval-harness` (exit 0, 1.41 s) |
| Build flags | default release profile, no fast-math, `RUSTFLAGS` unset (it was present-but-empty in the invoking shell), single-threaded |
| Harness source (`src/main.rs`) | `bdc526377cf91de5215faa3af94b27e03438e7c47c0e3e45d1a7a6876b24d082` |
| `Cargo.toml` | `f7a98b0f0d9e01ef835c4931f4398798206385082205ed014045f995beb02e84` |
| `Cargo.lock` | `c0ffec2f13db360f8c4f07c5789c505bddd3cc477f38b0e95138ca90d55fdc0e` |
| Built binary `target/release/m4_4_wp1_reval` | `69d619f33ebca31573eef42b4e63cf99f00941fd7792ec740afef4dee6410863` |

Full environment details are in [environment.txt](environment.txt).

## Semantics decision (current production libm at `6e01b07`)

The archived WP2 harness evaluated the Rev 3.6 §7.5.2/§7.5.3 criterion with
platform `f64::log2` and `2f64.powf(ld * 64.0 + 31.0)`. On `main @ 6e01b07`
the production arithmetic has changed:

- **Forward `ld(st)` (production libm):** `psy.rs:1848-1859`
  (`grouped_ld`) / `:1863-1868` (`grouped_ld_clamped`) and the production
  `_into` forms `psy.rs:1871-1881` / `:1885-1896` compute
  `libm::log2(v as f64 / 2_147_483_648.0) / 64.0` for positive `v`; `v <= 0`
  maps to `sfb::ld_data(0.0)` = `LD_ZERO = -1.0` (`sfb.rs:183,187-192`), then
  `.max(THRESHOLD_LD_FLOOR)`. `THRESHOLD_LD_FLOOR = -0.515625 = -33/64`
  (`sfb.rs:181`, asserted equal at `sfb.rs:776`). On `D`, only `st = 0`
  takes the floor path, giving `ld = -33/64`; every `st >= 1` is above the
  floor.
- **Inverse law (production libm):** `ld_float.rs:92-101` `inv_ld_f(ld)`
  returns `libm::exp2(64.0 * ld)`. It additionally has a `NEG_LIM` clamp
  (`ld <= -31/64 -> 0.0`; `ld_float.rs:36,96-97`) which is a Q31
  representability artifact, not part of the Rev 3.6 §7.5.2/§7.5.3
  comparison device: the criterion's calibration anchors require
  `ld_to_e(-33/64) = 0.25` (`st = 0`) and `ld_to_e(-31/64) = 1.0`
  (`st = 1`), which the clamp would zero.
- **Unchanged test-helper comparison formula:** `audit.rs:37-42`,
  `psy.rs:1935-1941` and `fpe/energy.rs:939-945` still define `ld_to_e` as
  `2f64.powf(ld * 64.0 + 31.0)` (platform powf; test-only, untouched by the
  rollout). `fpe/tests/m4_4_threshold_spreading.rs:69-75` likewise still
  computes its `ld_of` with platform `.log2()`.
- **Rounding:** Rust `f64::round` (round-half-away-from-zero), matching
  `fpe/output.rs:657-671` `fraction_to_stored` and the fraction-to-stored
  boundary `v_st = round(v_f * 2^31)` (`docs/fpe/05` §1.4).

**Decision — primary formulation (`libm-exp2-stored`).** Re-evaluate the
criterion with the exact production libm pair:

```text
ld(st)     = if st == 0 { -33/64 } else { libm::log2((st as f64) / 2^31) / 64.0 }
ld_to_e(ld) = libm::exp2(64.0 * ld) * 2^31
```

The `* 2^31` is the exact power-of-two fraction-to-stored scaling of `05`
§1.4, applied after `libm::exp2` (no `+31` inside the exp2 argument, matching
`ld_float.rs:99` where production adds no 31, and keeping the stored-LSB
comparison in the D1 unit). The `NEG_LIM` clamp is omitted as required by the
criterion anchors above.

Because the unchanged test-helper formula still differs from production's
libm inverse, three clearly labeled comparison variants were also run:

| Variant | Forward | Inverse | Role |
|---|---|---|---|
| `libm-exp2-stored` | `libm::log2(st/2^31)/64` (floored) | `libm::exp2(64.0 * ld) * 2^31` | **Primary** — current production libm semantics |
| `libm-exp2-arg31` | `libm::log2(st/2^31)/64` (floored) | `libm::exp2(ld * 64.0 + 31.0)` | Direct libm substitution into the archived comparison expression (retains the `64·ld+31` argument rounding) |
| `powf-arg31` | `libm::log2(st/2^31)/64` (floored) | `2f64.powf(ld * 64.0 + 31.0)` | Current production libm forward with the unchanged historical test-helper platform-powf expression |
| `hist-stdlib-powf` | `(st as f64/2^31).log2()/64` (floored, platform) | `2f64.powf(ld * 64.0 + 31.0)` | Historical sanity check — exact archived WP2 arithmetic |

Harness↔production equivalence anchors (line-level source review, **not
production instrumentation**): `harness/main.rs:47-50` constants (`TWO31`,
`LD_FLOOR = -0.515625`, `CAP_GE1 = 2^-16`, `DOMAIN_LAST = 2^31−1`),
`:53-90` variant definitions, `:95-107` `ld`, `:109-117` `ld_to_e`; production
anchors are the file:line references above (`psy.rs:1848-1896`,
`sfb.rs:181,183,187-192,776`, `ld_float.rs:36,92-101`,
`fpe/output.rs:657-671`). Harness↔production equivalence remains a
re-implementation established by line-level source review, not
instrumentation.

## Method

- **Domain:** `D = 0..=2^31−1`, exactly 2,147,483,648 stored-LSB inputs.
- **Chunking / coverage:** 2048 fixed disjoint chunks of 2^20 values; per-chunk
  records in `chunks.txt`; coverage re-validated by re-parsing the written
  file from disk inside the harness; deterministic aggregation.
- **Stop-on-first-failure armed:** recovery failure exits 3, cap violation
  exits 5, `st = 0` mismatch exits 6, invalid coverage exits 4; success exits 0.
- **Criteria (Rev 3.6 §7.5.2 item 4 / §7.5.3 D1/D2):**
  - recovery invariant `round(ld_to_e(ld(st))) == st` for every `st` in `D`;
  - `|ld_to_e(ld(st)) − st| <= 2^−16 = 1.52587890625e-5` stored LSB for
    `st >= 1`;
  - at `st = 0`: `ld = −33/64`, `e = 0.25` exactly, absolute error exactly
    `0.25`, recovered `0`.
- **Boundary probes:** 94 deterministic points: `{0, 1, 1535, 1536, 1537,
  2^31−1}` plus `2^k−1, 2^k, 2^k+1` for `k = 1..=31` clipped to `D`; every
  probe checked for recovery and cap (or exact zero case). Each summary
  records `boundary_probes_all_ok`; each run's 94 probe entries were also
  independently checked for `ok: true` (see
  [results/verification.txt](results/verification.txt)).
- **Calibration anchors:** `st = 1536` (`2^−39` error) and `st = 2^31−1`.
- **Runs:** each variant run twice (`run1`, `run2`) with the built binary;
  stdout/stderr/time captured and exit codes recorded.
- **Pre-run self-test (not evidence):** all four variants were smoke-run over
  `0..=2^22−1` (16 chunks, 4,194,304 values), all exit 0.

## Results

All variants: exit 0 in both runs; coverage `VALID (records=2048
sum=2147483648)`; `total_evaluated = 2147483648`; `total_failures = 0`;
`total_violations = 0`; `aborted = false`; 94/94 boundary probes `ok`;
`st = 0`: `ld = -5.15625000000000000e-1`, `e =
2.50000000000000000e-1`, recovered `0`, absolute error
`2.50000000000000000e-1`; `st = 1536`: `e = 1.53600000000000182e3`, error
`1.81898940354585648e-12`.

| Variant | Max error `st >= 1` (stored LSB) | Argmax `st` | Attainers | Cap margin | Calibration `st=2^31−1` error | `chunks.txt` SHA-256 (`run1`=`run2`) | `summary.json` SHA-256 (`run1`=`run2`) |
|---|---|---|---|---|---|---|---|
| `libm-exp2-stored` (primary) | `1.19209289550781250e-7` | 721653899 | 46479404 | **128.0×** | `0.0` | `c22f425ef2fe09cb325b3212fee389ca4fde0f48e4e10f903d07df10f3ab9231` | `7c053c8b6318a3d609eec53c09c1d1d946f6876429aefe71e6e1272458c62368` |
| `libm-exp2-arg31` | `2.62260437011718750e-6` | 2025384061 | 3111417 | 5.818182× | `4.76837158203125000e-7` | `d09c6b0e6b8da9bfa82d96c84a8ade808fa81fe5d09b88ffc50480d98c139740` | `c0563ec332e50c524fb57d773ccb88128308a27521cfe659c495275f3bc6ad03` |
| `powf-arg31` | `2.62260437011718750e-6` | 2023184933 | 3116324 | 5.818182× | `4.76837158203125000e-7` | `8326320d96ab6a698cdae171dffc1c9ff01837c3b8ab6b64d0f0be9613cca693` | `64aecc1f2e0cf620dfa82079b41bb5e4ed1717648064dad81faa28a90ce58e7f` |
| `hist-stdlib-powf` | `2.62260437011718750e-6` | 2023184933 | 3116318 | 5.818182× | `4.76837158203125000e-7` | `7b55f72026d4b18474773b31375197ef05c79ab00e769b84380cd9b3e3c055ba` | `2576dc76e398ca468ce77bcbf2a3c7b29433c650e215f3f06ce37c1ef6cb4ace` |

Independent verification is recorded in
[results/verification.txt](results/verification.txt); the normalized
summaries are in [results/](results/).

### Comparison with the archived WP2 evidence (differences)

- **Historical reproduction check:** `hist-stdlib-powf` reproduces the
  archived `chunks.txt` byte-for-byte (SHA-256
  `7b55f72026d4b18474773b31375197ef05c79ab00e769b84380cd9b3e3c055ba`), and
  its numeric summary fields equal the archived run's (max
  `2.62260437011718750e-6` at `st = 2023184933`, attainers `3116318`, 94
  probes ok). Its `summary.json` differs from the archived file only in
  metadata fields (`tool` and `criterion` wording; added `variant`,
  `forward_semantics`, `inverse_semantics`) and therefore has a different
  hash (`2576dc76…` vs archived `e02b9323…`). This confirms the adapted
  harness does not alter the archived arithmetic.
- **Primary current-libm result vs historical:** maximum error drops from
  `2.62260437011718750e-6` to `1.19209289550781250e-7` stored LSB (22×
  smaller), the argmax moves `2023184933 → 721653899`, attainers change
  `3116318 → 46479404`, and the cap margin rises `5.818182× → 128.0×`.
  Recovery failures and cap violations remain 0, the zero case remains exact
  `0.25`, all 94 probes remain ok, and both runs remain byte-identical.
- **Test-helper comparison formulations:** both `libm-exp2-arg31` and
  `powf-arg31` keep the historical max magnitude
  `2.62260437011718750e-6` and 5.818182× margin; `libm-exp2-arg31` moves the
  argmax to `2025384061` (attainers 3111417), while `powf-arg31` keeps
  `2023184933` (attainers 3116324 vs historical 3116318). All still pass
  with zero failures/violations.
- **Runtime:** primary runs took 29.35 s / 29.41 s (≈2× the historical
  ≈15 s; includes the phase-2 full-domain attainers recount with software
  `libm::exp2`); `libm-exp2-arg31` 28.36/28.32 s; `powf-arg31`
  24.95/25.04 s; `hist-stdlib-powf` 15.65/15.79 s. The full domain remains
  cheap (~29 s per run for the primary).

## Exact commands

Scratch root:
`SCRATCH=/private/var/folders/6h/83xm7ljx4sz5njxdhkjsq53h0000gn/T/opencode/m44-wp1-reval`.

```sh
# Stage 1: retrieve and verify archived WP2 harness/binary/evidence
git ls-remote https://github.com/whepper/ferrite-fpe-workbench refs/heads/archive/wp2-m44-2026-11-30
git clone --depth 1 --branch archive/wp2-m44-2026-11-30 https://github.com/whepper/ferrite-fpe-workbench "$SCRATCH/workbench"
git -C "$SCRATCH/workbench" rev-parse HEAD
shasum -a 256 "$SCRATCH/workbench/artifacts/evidence/2026-11-30-wp2-m44-exhaustive/harness/src/main.rs" \
  "$SCRATCH/workbench/artifacts/evidence/2026-11-30-wp2-m44-exhaustive/harness/target/release/m4_4_wp2_exhaustive" \
  "$SCRATCH/workbench/artifacts/evidence/2026-11-30-wp2-m44-exhaustive/run1/chunks.txt" \
  "$SCRATCH/workbench/artifacts/evidence/2026-11-30-wp2-m44-exhaustive/run1/summary.json" \
  "$SCRATCH/workbench/artifacts/evidence/2026-11-30-wp2-m44-exhaustive/MANIFEST-sha256.txt"

# Stage 2: build adapted harness (source committed under harness/)
cd "$SCRATCH/reval-harness"
env -u RUSTFLAGS cargo build --release --offline

# Smoke self-tests (not evidence)
for v in libm-exp2-stored libm-exp2-arg31 powf-arg31 hist-stdlib-powf; do
  ./target/release/m4_4_wp1_reval --out="$SCRATCH/smoke-$v" --variant="$v" --smoke
done

# Stage 3: full-domain runs, twice per variant
for v in libm-exp2-stored libm-exp2-arg31 powf-arg31 hist-stdlib-powf; do
  for r in run1 run2; do
    d="$SCRATCH/runs/$v/$r"
    mkdir -p "$d"
    date -u +%Y-%m-%dT%H:%M:%SZ > "$d/time.log"
    ./target/release/m4_4_wp1_reval --out="$d" --variant="$v" > "$d/stdout.log" 2> "$d/stderr.log"
    rc=$?
    date -u +%Y-%m-%dT%H:%M:%SZ >> "$d/time.log"
    echo "$rc" > "$d/exit_code.txt"
  done
done

# Verification
sha256sum "$SCRATCH"/runs/*/run*/*
cmp "$SCRATCH/runs/$v/run1/chunks.txt" "$SCRATCH/runs/$v/run2/chunks.txt"
cmp "$SCRATCH/runs/$v/run1/summary.json" "$SCRATCH/runs/$v/run2/summary.json"
python3 docs/evidence/m44-wp1-revalidation-2026-12-19/verify_results.py "$SCRATCH/runs"
```

## Limitations (carried forward and applied)

- **Reference-platform-only:** results are established for the recorded
  environment only (macOS 27.0.1 arm64, Rust/Cargo 1.99.1, `libm 0.2.16`,
  single host). Any toolchain, platform, or libm change invalidates this
  record and requires a new re-validation. No cross-platform execution or
  universal libm guarantee is claimed.
- **Re-implementation, not instrumentation:** equivalence to production
  arithmetic is established by line-level source review against the cited
  anchors, not by instrumenting production code.
- **Analytical assumptions A1–A6:** the analytical cap remains conditional
  on assumptions A1–A6 (notably A5/A6 ≤1-ULP `log2`/`pow` assumptions stated
  as assumptions, not certified bounds); no correct-rounding/1-ULP claim is
  added. This run supplies exhaustive measurement evidence only.
- **Determinism scope:** two runs establish determinism of this executable
  on this machine only. `libm` is the pinned pure-Rust crate from production,
  but cross-platform byte-reproducibility of this re-validation was not
  independently re-executed here.
- **Comparison-device scope:** the primary formulation uses production's
  `libm::log2` and `inv_ld_f`'s `libm::exp2(64*ld)` law scaled exactly to
  stored LSB, without the `NEG_LIM` clamp, per the Rev 3.6 anchors. The
  unchanged test/audit helper still uses platform `powf`; the comparison
  variants quantify that difference and all pass.
- **No governance effect:** this package is not an acceptance, not a gate
  closure, not an independent review, and not an authorization. It does not
  alter M4.4 acceptance or limitations, any pin, default, tolerance, code,
  test, or CI rule. Owner disposition is pending.
- **External raw artifacts:** full `chunks.txt`, `stdout.log`, `time.log`,
  `stderr.log`, and `exit_code.txt` remain external to git in the scratch
  root at recording time with SHA-256 hashes recorded in
  [MANIFEST-sha256.txt](MANIFEST-sha256.txt); commit durability of scratch
  storage is not claimed. Included summaries and essential source are enough
  to verify the recorded aggregate results.

## Included files and external manifest

[Hashes and sizes for all included files and external raw artifacts are in MANIFEST-sha256.txt](MANIFEST-sha256.txt).

Included:
- [README.md](README.md) (this file), [environment.txt](environment.txt),
  [verify_results.py](verify_results.py),
  [PROPOSED-OWNER-ADDENDUM-DRAFT.md](PROPOSED-OWNER-ADDENDUM-DRAFT.md)
- [harness/main.rs](harness/main.rs), [harness/Cargo.toml](harness/Cargo.toml),
  [harness/Cargo.lock](harness/Cargo.lock)
- [results/verification.txt](results/verification.txt) and one `summary.json`
  per variant under `results/<variant>/summary.json` (`run1` byte-identical to
  `run2`; both external hashes listed in the manifest)

External (not committed): per-variant, per-run `chunks.txt`, `summary.json`,
`stdout.log`, `stderr.log`, `time.log`, `exit_code.txt` under the scratch
`runs/` tree, with SHA-256 and sizes in the manifest. Archived WP2 workbench
files remain private and unmodified.
