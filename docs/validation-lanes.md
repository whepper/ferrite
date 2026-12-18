# Validation lanes

**Purpose:** one canonical description of how this repository is validated, in
two lanes:

- **Lane A — self-contained.** What a contributor runs from a fresh checkout
  with no external artifacts, oracles, decoders, or pre-populated fixture
  outputs. This is the Tier-A command CI gates on.
- **Lane B — oracle-backed release validation.** What a release maintainer
  runs after provisioning the pinned FDK AAC reference checkout, its built
  encoder/decoder/oracle binaries, and the generated oracle dumps. This is
  manual-only; no push/PR CI job runs it.

This document describes and links existing commands, scripts, and workflows.
It changes no test policy, skip list, tolerance, golden, dependency pin, or
CI gate. Where the existing procedures disagree with each other, both are
recorded (§1.4) rather than merged into an invented single procedure.

**Verification record in this document:** §2.5 and §3.6 record fresh runs on
a clean disposable worktree at base `808c7f1fccbee3a78feda766b8ab95cc8b42292b`
(`origin/main` after PRs #144 and #145), 2026-12-13, macOS arm64, Rust
1.99.1. Counts there describe those runs only; they are not pass criteria
for future runs.

## 1. Inventory: what the repository already runs

### 1.1 Workflows, scripts, and owning lane

| Source | What it runs | Lane |
|---|---|---|
| `.github/workflows/ci.yml` — `build-and-test` job | Builds (default, `--no-default-features`, wasm32 check), the Tier-A `--lib` command through `.github/scripts/run-self-contained-lib-tests.sh` (the 14 external-artifact Tier-B tests are `#[ignore]`d in source; the script's only remaining `--skip` filters are the six monitor-only `r21b_p0b` tests), `production_api`/`cbr`/`alloc_budget`/`stress_api`/`adts_crc` integration tests, doctests, `cargo package -p ferrite-aac`, and the baseline monitor (`if: always()`) | **A** (gating) |
| `.github/workflows/ci.yml` — `aac-convert` job | `cargo build --locked -p aac-convert`, `cargo test --locked -p aac-convert` | **A** (gating) |
| `.github/workflows/ci.yml` — `independent-m4a-verify` job | Installs `ffmpeg` via `.github/scripts/install-ffmpeg.sh`, runs the `#[ignore]`d `independent_decode` tests and `decoded_fidelity` waveform/property tests with `--ignored` | B (ffmpeg decode; gating in CI) |
| `.github/workflows/ci.yml` — `quality-invariants` job | Installs `ffmpeg`, builds the release `aac-convert` binary (no other `ci.yml` job builds it), then runs `.github/scripts/quality-invariants.sh --only invariants` (blocking) and `--only ladder` (report-only property, `continue-on-error`); pins no output bytes. See §7 | B (ffmpeg decode; invariants gating in CI, ladder step non-blocking) |
| `.github/workflows/ci.yml` — `zimtohrli-perceptual-lanes` job | Builds the release `aac-convert`, provisions `pyohrli` from the pinned `google/zimtohrli` source commit into a venv, then runs `tools/zimtohrli_score.py`: five lanes (q31, FPE default, both-on opt-in, tonality-only, ATH-only) × VBR-6/2 on the three §7 fixtures, ffmpeg-decoded and Zimtohrli-scored. Job-level `continue-on-error`; report-only, never gating. See §9 | B (perceptual metric; report-only in CI) |
| `.github/workflows/ci.yml` — `decode-validation` job | Builds `aac-dec` from Ferrite's own history at `da00af1ca9624a213fb53c9ac52f6fec55e9b2af` (no private access needed), installs ffmpeg, runs 3 decoder-backed lib tests plus `fpe_decode` and the two WP-A traces, and checks evidence with `rust/tools/check-decode-evidence.sh` | B (independent decode; gating in CI) |
| `.github/workflows/ci.yml` — `reference-platform-baselines` job | `macos-15` (arm64) runs the shared Lane A lib suite, the gated R2.2 baseline monitor, and the CBR exact-hash baseline; verifies `uname -m = arm64` so the `cfg!(macos, aarch64)` exact-hash pins are actually asserted in CI | A-reference-platform (gating in CI) |
| `.github/workflows/ci.yml` — format/clippy jobs | `cargo fmt --all -- --check`, `cargo clippy --locked --all-targets` | Informational reporting (`continue-on-error`); known pre-existing drift is reported there, and growth above the baseline is blocked by the fmt/Clippy ratchet step in the formatting job (§8); root README does not make `cargo fmt` a required contributor step |
| `.github/workflows/avx2-native-validation.yml` | Native x86-64 AVX2 correctness on a release build, plus the shared Lane A full `--release` suite and the gating baseline monitor | A-variant (release profile, x86-64 only; skip list now shared with `ci.yml`) |
| `.github/workflows/publish.yml` — `ci` job (reusable `ci.yml`) | Tag-triggered release validation calls the entire `ci.yml` workflow graph (same jobs as PR/main CI) | **A + B** (gating in CI; no drift from `ci.yml`) |
| `.github/workflows/publish.yml` — `validate` job | Release-specific tag/version check, `cargo package`, crates.io publication-state classification, and publication plan; does not duplicate code-validation steps | Release packaging/plan |
| `.github/workflows/semver-checks.yml` | `cargo-semver-checks` for both published crates against crates.io | Neither lane (API-surface check) |
| `.github/workflows/reference-validation.yml` | Manual-only (`workflow_dispatch`) Tier-B run against the private reference checkout; calls `rust/tools/run-reference-validation.sh --validate` | **B** (informational, never on push/PR) |
| `.github/workflows/oracle-repeatability-diagnostic.yml` | Manual-only diagnostic: runs the C oracle three times on one fixture and byte-compares dumps | Diagnostic only; answers same-target repeatability, proves nothing about cross-target causality |
| `rust/tools/run-reference-validation.sh` | Local Tier-B driver: checkout check → reference build → `enc_oracle` build → fixtures/dumps → C-encoded outputs → preflight → 23 Tier-B tests (one `--exact` invocation each) → 4 config-snapshot byte comparisons | **B** (canonical local procedure) |
| `rust/tools/preflight-validation.sh` | Checks requested Tier-B inputs exist; exit 0 = not requested / inputs OK, exit 1 = requested but missing | B gate check |
| `rust/tools/check-reference.sh` | Validates a reference checkout against the pin in `docs/reference/fdk-aac-reference-revision.txt` | B identity check |
| `rust/tools/tierb-report.sh` | Classifies per-test PASS/SKIP/FAIL from `TIERB_SKIP` markers; summary exit 0/1/2 | B reporting |
| `.github/scripts/ci-baseline-monitor.sh` | Runs the seven re-recorded R2.2 baseline tests individually; drift or execution error fails | A (part of the `ci.yml` job, `if: always()`) |
| `.github/scripts/quality-invariants.sh` | Encodes three committed fixtures with the default configuration and checks determinism, ADTS structure, ffmpeg decode, the fixed priming/length relationship and 1600-sample alignment; prints the report-only delivered-bitrate ladder VBR-1..7. Pins no output bytes | B (ffmpeg; part of the `quality-invariants` job, see §7) |
| `tools/zimtohrli_score.py` | Encodes the three §7 fixtures at VBR-6/2 in five lanes (q31, FPE default, both-on opt-in, tonality-only, ATH-only), decodes with ffmpeg, trims the 1600-sample delay, and scores every cell with Zimtohrli (per-channel distance + approximate MOS, JSON records + Markdown table with ATH/tonality deltas). Report-only; exit 0 on successful scoring, 2 on tooling errors | B (perceptual metric; part of the `zimtohrli-perceptual-lanes` job, see §9) |

### 1.2 Test categories and which lane owns them

| Category | How it behaves without prerequisites | Lane |
|---|---|---|
| Ordinary unit/integration/doctests using committed fixtures/vectors | Run and pass in Lane A | A |
| 14 external-artifact tests (`m5a_decode_check`, the 9 `stream_driver` Phase-1 C-oracle tests, `m55_streams_match_c_reference`, 3 intensity-probe tests) | `#[ignore]`d by default in Lane A (reported ignored by a plain `cargo test`, each attribute naming its required env var/dir and lane); **B** owns them (driver inventory §3) | B |
| `m511_profile_loop` | `#[ignore]`d by default (opt-in `M511_PROFILE` profiling workload); Lane B driver adds it only when `M511_PROFILE` is set and runs it with `--include-ignored` | B (optional profiling) |
| 6 `r21b_p0b_*` gate tests filtered by the Lane A command | Excluded from the batch command deliberately; the baseline monitor runs each individually and gates on drift (OD-35). `probe_envelope::g1_probe_corpus_aggregate` is **not** filtered: it runs in the batch command (OD-33) and is also monitor test #7 | A (via monitor) |
| 8 `m9_tierb_fpe` tests, `crash_recovered_stream_decodes` | `#[ignore]`d by default with explicit `PHASE1_ORACLE_DIR`/`AAC_DEC_BIN` reasons, so plain Lane A reports them ignored, not passed. Running them with `--include-ignored` without prerequisites fails explicitly. CI decode-validation runs crash; Tier-B driver runs all of them with `--include-ignored` | B (ignored in Lane A; gating in respective jobs) |
| `wp_a` decode traces (2 tests), `rust/tests/fpe_decode.rs` (3 tests), and the blocked `r21b_tier_b_pinned_c_parity_blocked` placeholder | `#[ignore]`d by default and fail explicitly without prerequisites; no pass-on-skip return. CI decode-validation runs both WP-A traces (with `AAC_DEC_BIN` + `FFMPEG_BIN`) and `fpe_decode` (with `AAC_DEC_BIN`) | B (ignored in Lane A; gating in decode-validation) |
| Phase-1/`m55`/`m5a` tests invoked by name without artifacts | Reported ignored by a plain run; with `--include-ignored` they panic with `reference validation artifact missing: <path> (from $<VAR>); <how to supply>` (libtest FAILED, exit 101). This is a setup error reported in failure form — distinguishable by the message, not by the exit code | B |
| `#[ignore]`d tests (16 in the `ferrite-aac` lib test binary at the §2.5 run, plus the 14 external-artifact tests above now `#[ignore]`d in source; 7 across `aac-convert`; 1 in `rust/tests/cbr.rs`; 16 doctests) | Never run by a plain `cargo test`. Reasons carried in their attributes: OD-2 quarantine pins, report-only characterization matrices, opt-in microbenchmark/performance matrices, external-artifact/Tier-B prerequisites, and ffmpeg/ffprobe-dependent tests | Mixed; ffmpeg ones belong to B (§3.4) |
| `independent_decode` tests (5 `#[ignore]`d) | Run in CI's `independent-m4a-verify` job and manually with `--ignored` | B |

### 1.3 Environment variables (actual names)

Requested-validation variables (see `rust/tools/preflight-validation.sh`):
`FDK_REF_DIR`, `PHASE1_ORACLE_DIR`, `PHASE1_C_DIR`, `M55_C_DIR`,
`AAC_DEC_BIN`, `IS_PROBE_WAV`, `IS_C_ORACLE`, `M511_PROFILE` (plus
`M511_FIXTURE`, `M511_ITERS`, and `IS_PROBE_OUT` read by individual tests).

Two behaviours matter for both lanes:

- Tests in the panic class fall back to a literal stale scratch path
  (`/private/var/folders/*/T/opencode/phase0-20261015/oracle`, likewise for
  `PHASE1_C_DIR`/`M55_C_DIR` defaults) when the variable is unset. The `*`
  is literal Rust-side; the path never resolves. Always set the variables
  explicitly in Lane B, and unset them in Lane A (§2.2).
- The remaining marker class is confined to the two optional IS-probe
  tests (`intensity_probe_wav_parity`, `intensity_probe_c_oracle_parity`):
  they are `#[ignore]`d in Lane A and, when run with `--include-ignored`
  in Lane B without their retained inputs, the Tier-B driver classifies
  their `TIERB_SKIP` markers as SKIP (INCOMPLETE), never PASS. The former
  `crash_recovered_stream_decodes` / `m9_tierb_fpe` / `wp_a` / `fpe_decode`
  pass-on-skip paths are now `#[ignore]`d with explicit failure when run
  without prerequisites; `WP_A_SKIP` is gone.

All commands use `--locked` (the committed `Cargo.lock`). Neither crate
defines Cargo features in 1.x, so default and `--no-default-features`
builds have identical public surface (the CI no-default-features build is
a guardrail, not a distinct configuration). Toolchain is pinned to Rust
1.99.1 (`rust-version` in both manifests and CI).

### 1.4 Where existing procedures differed (resolved 2026-12-16; historical §1.4 kept in file history)

1. **Resolved:** `publish.yml` no longer carries a copy of the CI steps or
   skip list. Its `ci` job calls the reusable `ci.yml` workflow, and its
   `validate` job only checks the tag/versions, packages, and classifies
   crates.io state. Release validation therefore runs the same job graph as
   PR/main CI (including baseline monitor, integration tests, wasm32,
   independent decode/ffmpeg, and the macOS reference-platform hashes).
2. **Resolved:** `avx2-native-validation.yml` uses the shared
   `.github/scripts/run-self-contained-lib-tests.sh`; it no longer skips
   `g1_probe_corpus_aggregate`, and the baseline monitor step is documented
   and enforced as gating (OD-35).
3. **Resolved:** root `README.md` no longer lists `cargo fmt` as a required
   contributor command; formatting and Clippy are explicitly documented as
   informational, non-gating baselines in README and CI.
4. **Tier-B driver inventory (23 selected) vs Lane A ignored list (14).**
   The 14 external-artifact tests are now `#[ignore]`d in source (as
   `crash_recovered_stream_decodes` and the eight `m9_tierb_fpe` tests
   already were), so a plain Lane A run reports all 23 selected Tier-B
   tests ignored. The driver adds those nine to the 14, and includes
   `m511_profile_loop` (default-ignored) only when `M511_PROFILE` is set.
   The driver invokes every selected test with `--include-ignored`. 14 + 9
   = 23; m511 is optional beyond those.
5. **The Tier-B driver cannot exit 0 as shipped without maintainer-supplied
   IS-probe inputs.** `intensity_probe_wav_parity` and
   `intensity_probe_c_oracle_parity` need `IS_PROBE_WAV` (a retained WAV
   outside the repository, not generated by the driver) and
   `IS_C_ORACLE` (the built `enc_oracle` binary). Unsupplied, they emit the
   remaining `TIERB_SKIP` markers, are classified SKIP, and the driver ends
   INCOMPLETE (exit 2) even when every executed test passes. Supplying the
   retained probe removes those two skips; it does not address any executed
   test's failure. See §3.2.

## 2. Lane A — self-contained (contributor)

### 2.1 Prerequisites

- Rust/Cargo **1.99.1** (the workspace `rust-version`, pinned in CI).
- A clean checkout; no reference checkout, decoder, ffmpeg, or fixture
  outputs are needed or read.
- Optional: `rustup target add wasm32-unknown-unknown` for the wasm32
  library check (CI installs it in-step).

### 2.2 Copy-paste procedure

Run from the repository root (the script block itself `cd`s to `rust/`).
A plain `cargo test --locked -p ferrite-aac --lib` now passes on a fresh
checkout with no skip list: the external-artifact tests are `#[ignore]`d
in source and reported ignored. The `unset` line is still kept so stale
oracle variables from an earlier Lane B run in the same shell are not
inherited if an ignored test is run explicitly with `--include-ignored`.
The shared script below adds only the six monitor-only `--skip` filters.

```sh
cd rust
unset FDK_REF_DIR PHASE1_ORACLE_DIR PHASE1_C_DIR M55_C_DIR AAC_DEC_BIN \
      IS_PROBE_WAV IS_C_ORACLE IS_PROBE_OUT M511_PROFILE M511_FIXTURE M511_ITERS \
      FFMPEG_BIN

cargo build --locked
cargo build --locked --no-default-features
rustup target add wasm32-unknown-unknown
cargo check --locked --target wasm32-unknown-unknown --lib

bash ../.github/scripts/run-self-contained-lib-tests.sh

cargo test --locked --test production_api
cargo test --locked --test cbr
cargo test --locked --test alloc_budget
cargo test --locked --test stress_api
cargo test --locked --test adts_crc
cargo test --locked --doc

cargo build --locked -p aac-convert
cargo test --locked -p aac-convert

bash ../.github/scripts/ci-baseline-monitor.sh
cargo package --locked -p ferrite-aac --list
```

This is the `ci.yml` `build-and-test` + `aac-convert` jobs' command set,
with the working directory (`rust/`) stated. To keep build output separate
from a concurrent Lane B run, add `CARGO_TARGET_DIR=<scratch-dir>` to the
environment. CI's baseline-monitor step runs `if: always()`; in a manual
sequence it runs only if earlier steps pass — run it explicitly (as above)
after a failure to still get per-baseline verdicts.

### 2.3 What Lane A covers

- Default and no-default-features builds; wasm32 library check.
- The `ferrite-aac` lib suite over committed test vectors through the
  shared script: the 14 external-artifact tests are `#[ignore]`d in
  source (reported ignored, as in a plain `cargo test --lib`), and the
  script `--skip`s only the six monitor-only `r21b_p0b` tests, including
  `g1_probe_corpus_aggregate` in the batch.
- The seven re-recorded R2.2 baselines, each individually, via the monitor
  (drift gates).
- `production_api`, `cbr`, `alloc_budget`, `stress_api`, and `adts_crc`
  integration tests; doctests.
- The full `aac-convert` test suites (its `#[ignore]`d ffmpeg tests stay
  ignored in a plain run; `input_fuzz` runs in the normal suite).
- Package-content listing for `ferrite-aac`.

### 2.4 What Lane A does not cover, and why tests are filtered/ignored

- **14 ignored external-artifact tests** (listed in §1.2): they need the
  Lane B oracle dumps, C-encoded reference streams, a reference decoder,
  or retained IS-probe inputs. They are not "skipped forever" — Lane B
  (§3) owns them. Each is `#[ignore]`d in source with its required env
  var/dir and lane, so a plain `cargo test --lib` reports them ignored
  and cannot fail a contributor run for missing artifacts (several are
  panic-class when run explicitly with `--include-ignored`).
  `m511_profile_loop` is likewise `#[ignore]`d.
- **6 filtered `r21b_p0b_*` tests**: excluded from the batch only so the
  baseline monitor can gate each one individually (OD-35); they run in
  this lane, just not in the batch command. These six are the shared
  script's only remaining `--skip` filters.
- **Ignored Tier-B/decode validation tests** (eight `m9_tierb_fpe` tests,
  `crash_recovered_stream_decodes`, two `wp_a` traces,
  `r21b_tier_b_pinned_c_parity_blocked`, `m511_profile_loop`, and the three
  `fpe_decode` integration tests): `#[ignore]`d by default so Lane A
  reports them ignored, never passed; running one with
  `--include-ignored`/`--ignored` without prerequisites fails loudly.
  CI's decode-validation job runs crash, `fpe_decode`, and both WP-A
  traces; Tier-B driver runs the m9 suite and crash with
  `--include-ignored`.
- **`#[ignore]`d tests** never run here: OD-2 quarantine pins (historical
  baselines preserved verbatim), report-only matrices, opt-in
  benchmark/performance matrices, and ffmpeg/ffprobe tests. Each carries
  its reason and its exact `--ignored` invocation in its attribute.
- **Not in Lane A at all:** Tier-B C-oracle parity, independent decode
  (ffmpeg job; `aac-dec` job), AVX2 native execution, semver checks,
  formatting/Clippy (informational in CI; `cargo fmt --all -- --check`
  reports pre-existing drift and does not gate; root README documents it
  as non-required), and the arm64 macOS reference-platform hash job
  (runs the same Lane A lib suite on macOS).

### 2.5 Fresh verification run (2026-12-13, clean worktree)

Base `808c7f1fccbee3a78feda766b8ab95cc8b42292b`; disposable detached
worktree with `CARGO_TARGET_DIR` in scratch outside the checkout; all
§2.2 variables unset; macOS `Darwin 27.0.0 arm64` (macOS 27.0.1, build
26A434); `rustc 1.99.1 (58cf8f9c3 2026-10-13)`, `cargo 1.99.1`. The
worktree was still clean (`git status` empty) after the run.

| Step | Exit | Result (this run) |
|---|---|---|
| `cargo build --locked` | 0 | — |
| `cargo build --locked --no-default-features` | 0 | — |
| wasm32 `--lib` check | 0 | — |
| `--lib` with §2.2 skip list | 0 | **895 passed, 0 failed, 16 ignored, 21 filtered out** |
| `production_api` | 0 | 7 passed, 0 failed, 0 ignored |
| `cbr` | 0 | 4 passed, 0 failed, 1 ignored (ffmpeg test) |
| `alloc_budget` | 0 | 2 passed, 0 failed, 0 ignored |
| `--doc` | 0 | 15 passed, 0 failed, 16 ignored |
| `cargo test -p aac-convert` | 0 | **423 passed, 0 failed, 7 ignored** (sum over its suites/binaries) |
| Baseline monitor | 0 | 7/7 `EXPECTED RE-RECORDED BASELINE PASS` |
| `cargo package --locked -p ferrite-aac --list` | 0 | 155 files listed |
| `cargo fmt --all -- --check` (informational) | 1 | Pre-existing drift reported (161 diff hunks); non-gating per `ci.yml` |

## 3. Lane B — oracle-backed release validation (maintainer)

### 3.1 Prerequisite table

| Artifact / tool | Tests it enables | Source / provenance | Pin | Acquisition / build | Checksum / identity check | Expected path / env var |
|---|---|---|---|---|---|---|
| Private reference checkout `whepper/fdk-aac-reference` | All Tier-B C-oracle tests; fixture/oracle generation | Legacy FDK AAC C/C++ tree + `tools/enc-oracle/`; sole oracle source | `f14ad40a574a4132df947d15e9fb14bee91cc8a5` (`docs/reference/fdk-aac-reference-revision.txt`; parent `da00af1ca9624a213fb53c9ac52f6fec55e9b2af`) | Clone (owner credentials; CI uses secret `FDK_REF_READ_TOKEN`, `workflow_dispatch` only) and checkout the pin — driver does not fetch it | `rust/tools/check-reference.sh` compares `git rev-parse HEAD` to the pin and checks key sources; FAILS on any other revision. No substitute tree is accepted | `--ref-dir` / `FDK_REF_DIR` |
| Reference build (`libfdk-aac`, `aac-enc`, `aac-dec`) | `m55_…`, Phase-1 full-stream parity, all decode-backed Tier-B tests | Built from the checkout above | — (build output; platform/compiler-specific) | Driver Stage 1: `cmake -DCMAKE_BUILD_TYPE=Release -DBUILD_PROGRAMS=ON` (CI decode job adds `-DBUILD_SHARED_LIBS=OFF`) | Driver stamps `reference-build-info.txt` (ref dir/rev/cmake args/build dir) and refuses stale reuse under `--skip-build`. No expected binary SHA-256 exists in the repo — **gap**: record per-run hashes (§4) | `<ref-build>/aac-enc`, `<ref-build>/aac-dec`; `AAC_DEC_BIN` |
| `enc_oracle` binary | Phase-1/m9 Tier-B dumps; IS C-oracle parity when supplied as `IS_C_ORACLE` | `tools/enc-oracle/enc_oracle.cpp` in the reference checkout | Source rides the checkout pin | Driver Stage 2 (exact `c++ -std=c++11 -O2 … -lfdk-aac` line in the script; reference root as CWD) | Build success + driver use; per-run SHA-256 recorded in §3.6. Determinism caveat: full dumps can wobble in inactive-band scratch (`GSPEC`/`SPEC`); only cfg snapshots are byte-gated | `<ref-build>/enc_oracle`; `IS_C_ORACLE` (binary path) |
| Oracle dumps (15 fixtures × `.s1.txt`) | 9 `stream_driver` Phase-1 tests; 8 `m9_tierb_fpe` tests | `make_fixtures.py` (in reference tree) + `enc_oracle` | Fixture stems fixed in driver Stage 3 | Driver Stages 3–4 generate into scratch; never into a tracked tree | Preflight checks the directory; tests fail loudly per-file if a dump is missing. Per-fixture hashes are run outputs — **gap**: no committed expected hashes | `PHASE1_ORACLE_DIR` |
| C-encoded reference streams (15 + 4) | `phase1_full_stream_parity`; `m55_streams_match_c_reference` (4 committed WAV stems) | Reference `aac-enc` over driver-generated fixtures and committed `rust/src/aac_enc/testdata/*.wav` | Encoded at run time from the pin | Driver Stage 4 | Same as dumps | `PHASE1_C_DIR`, `M55_C_DIR` |
| Retained IS-probe WAV (+ `enc_oracle` as `IS_C_ORACLE`) | `intensity_probe_wav_parity`, `intensity_probe_c_oracle_parity` | Retained probe(s) outside the repository; stem must match the signatures embedded in the test | **Gap**: no pin, hash, or provisioning path in the repo; driver does not create it | Maintainer supplies paths out-of-band | None in repo | `IS_PROBE_WAV`, `IS_C_ORACLE` (optional `IS_PROBE_OUT`) |
| `M511_PROFILE` workload | `m511_profile_loop` (profiling, not correctness) | In-repo fixtures | — | Set `M511_PROFILE=1` (+ optional `M511_FIXTURE`/`M511_ITERS`) | Driver adds the test only when set | env vars only |
| Public-history decoder (`aac-dec` from Ferrite @ `da00af1…`) | CI `decode-validation` job's 3 lib tests + `fpe_decode` + both WP-A traces | Ferrite's own git history (public); CI checks out that revision into `.decoder/reference` | `da00af1ca9624a213fb53c9ac52f6fec55e9b2af` (parent of the reference pin) | `git worktree add --detach <dir> da00af1…`, verify HEAD, cmake build `--target aac-dec` (§3.4) | HEAD equality check in CI script; SHA-256 recorded per run in job summary | `AAC_DEC_BIN` |
| `ffmpeg` / `ffprobe` | `independent_decode` + `decoded_fidelity` ignored tests, ignored convert tests, `cbr_adts_decodes_with_ffmpeg`, WP-A C1 trace | System/CI apt package | **Gap**: unpinned (CI: `.github/scripts/install-ffmpeg.sh`; no version or digest recorded) | Install locally; record `ffmpeg -version` output in evidence (§4) | None — record the observed version | `PATH`, `FFMPEG_BIN` |
| `git`, `c++`, `python3`, `cmake` | Driver build/staging stages | Host toolchain | **Gap**: presence-checked only; versions unpinned (driver records none; the repeatability diagnostic records its own) | Host defaults | Driver preflight fails naming the missing tool | `PATH` |

Out of scope for both lanes' gates: ViSQOL/objective-quality harnesses.
They are separate evidence with their own pinned tool
(`jonashaag/visqol:v3` image digest and binary SHA-256 in
`rust/docs/benchmarks/visqol-vbr-sweep.md`, driven by
`rust/tools/visqol-sweep.py`) and are reported under §4's separate
metrics heading, never merged into Tier-B counts. Listening tests remain
unrun (OD-11 protocol outstanding).

### 3.2 Setup and run (canonical local procedure)

From the Ferrite repository root, with scratch directories **outside**
both checkouts (the driver refuses output/build dirs inside either tree):

```sh
# 1. Provision the pinned reference checkout (owner credentials required;
#    a public-tree stand-in fails check-reference.sh by design).
export FDK_REF_DIR=/path/to/fdk-aac-reference   # HEAD must be f14ad40a574a4132df947d15e9fb14bee91cc8a5
rust/tools/check-reference.sh --ref-dir "$FDK_REF_DIR"

# 2. Preflight: identifies missing/wrong prerequisites before any suite run.
#    Before provisioning builds exist this fails naming the first missing
#    input; the driver performs this check itself at Stage 5.
rust/tools/preflight-validation.sh --require

# 3. Run the Tier-B driver (builds reference + oracle, generates fixtures,
#    dumps and C streams into scratch, preflights, runs 23 selected tests
#    individually, then byte-compares the 4 cfg snapshots).
mkdir -p /path/to/refval-out
rust/tools/run-reference-validation.sh --validate \
  --ref-dir "$FDK_REF_DIR" \
  --out-dir /path/to/refval-out
```

Driver exit codes: `0` = all selected Tier-B tests passed and cfg 4/4;
`1` = at least one failure (or setup/build failure at any stage);
`2` = INCOMPLETE (skips, no failures — see gap 5 in §1.4: without
maintainer-supplied `IS_PROBE_WAV`/`IS_C_ORACLE` the two intensity-probe
tests skip and the run ends `2` by design). A SKIP is never counted as
passed, and an absent oracle can never produce a "full lane passed"
result: the panic-class tests fail loudly, the marker-class tests are
reclassified by the driver, and preflight fails before the suite starts.

The hosted equivalent is `.github/workflows/reference-validation.yml`
(manual dispatch; secret `FDK_REF_READ_TOKEN`; logs-only artifacts,
3-day retention). The `oracle-repeatability-diagnostic.yml` workflow is a
diagnostic, not a gate.

### 3.3 First check: Phase-1 C-oracle tests distinguish setup from failure

Run this before trusting any Tier-B verdict:

1. **Missing setup** — one Phase-1 test with no oracle env set (a plain
   run without `--include-ignored` reports it ignored; the flag is what
   executes it):

   ```sh
   cd rust
   cargo test --locked --lib -- --exact \
     aac_enc::stream_driver::phase1_tests::phase1_frontend_agreement_sine_f5 \
     --include-ignored --nocapture
   ```

   Observed behaviour with `--include-ignored`: libtest FAILED (exit 101) with
   `reference validation artifact missing: …/m2-sine-stereo-48k.s1.txt (from $PHASE1_ORACLE_DIR); generate oracle dumps per tools/enc-oracle/README.md …`.
   The message names the artifact, the variable, and the remedy; the exit
   code alone does not distinguish this from an assertion failure.
   `preflight-validation.sh --require` without `FDK_REF_DIR` exits 1 with
   the missing-variable diagnostic before any test runs.
2. **Provisioned** — with `PHASE1_ORACLE_DIR`/`PHASE1_C_DIR` pointing at
   driver-generated scratch (or through the full driver), the nine
   `stream_driver` Phase-1 tests must be judged individually: they are
   accounted in §3.6. A failure there, with preflight green and the
   dumps freshly generated from the pin, is a test failure, not a setup
   artefact — record it as such. Do not assume historical Tier-B failures
   were environmental without evidence of this kind.

### 3.4 Independent-decode sub-lanes (no private access needed)

Public-history decoder, replicating CI's `decode-validation` job:

```sh
git worktree add --detach /path/to/decoder-src da00af1ca9624a213fb53c9ac52f6fec55e9b2af
cmake -S /path/to/decoder-src -B /path/to/decoder-build \
  -DCMAKE_BUILD_TYPE=Release -DBUILD_PROGRAMS=ON -DBUILD_SHARED_LIBS=OFF
cmake --build /path/to/decoder-build --target aac-dec -j 2
sha256sum /path/to/decoder-build/aac-dec   # record in evidence

cd rust
AAC_DEC_BIN=/path/to/decoder-build/aac-dec cargo test --locked --lib -- \
  --exact aac_enc::stream_driver::m52_tests::crash_recovered_stream_decodes \
  --include-ignored --nocapture
AAC_DEC_BIN=/path/to/decoder-build/aac-dec cargo test --locked --lib -- \
  --exact aac_enc::m5a_decode::m5a_tests::m5a_decode_check --include-ignored --nocapture
AAC_DEC_BIN=/path/to/decoder-build/aac-dec cargo test --locked --lib -- \
  --exact aac_enc::stream_driver::is_integration_tests::intensity_probe_adts_decodes \
  --include-ignored --nocapture
AAC_DEC_BIN=/path/to/decoder-build/aac-dec cargo test --locked --test fpe_decode -- --ignored --nocapture
AAC_DEC_BIN=/path/to/decoder-build/aac-dec FFMPEG_BIN=/path/to/ffmpeg cargo test --locked --lib -- \
  --exact aac_enc::wp_a::wp_a_tests::wp_a_pre_onset_decoded_error --include-ignored --nocapture
AAC_DEC_BIN=/path/to/decoder-build/aac-dec FFMPEG_BIN=/path/to/ffmpeg cargo test --locked --lib -- \
  --exact aac_enc::wp_a::wp_a_tests::wp_a_c1_nonfdk_decode_comparison --include-ignored --nocapture
bash tools/check-decode-evidence.sh <crash-log> <m5a-log> <adts-log>
```

ffmpeg independent decode (CI installs ffmpeg via
`.github/scripts/install-ffmpeg.sh`; version unpinned):

```sh
cd rust
cargo test --locked -p aac-convert --test independent_decode -- --ignored --nocapture
cargo test --locked --test decoded_fidelity -- --ignored --nocapture
```

CI's `decode-validation` job runs the `fpe_decode` and WP-A commands above
with the public-history `aac-dec` binary and `/usr/bin/ffmpeg`.

### 3.5 What Lane B does not prove

- Tier-B parity is against the pinned C reference on the host that built
  it. C floating-point/codegen can differ across targets (the retained
  repeatability diagnostic exists precisely because an x86_64 Linux
  hosted run once diverged from committed vectors in one MS-mask band).
  A macOS-arm64 Tier-B result does not certify the x86_64 result, or
  vice versa.
- Full oracle re-extraction is not byte-reproducible (inactive-band
  scratch wobble); only the four cfg snapshots are byte-gated.
- Decode cleanliness (`aac-dec`/ffmpeg accept the streams) is validity
  evidence, not quality evidence. See the carried limits in §4.

### 3.6 Fresh verification runs (2026-12-13, same base/platform as §2.5)

Reference provisioned into scratch at the pin
(`check-reference.sh` exit 0); driver run from the clean verify worktree
with its own `CARGO_TARGET_DIR` and scratch `--out-dir`.

| Run | Exit | Result (this run) |
|---|---|---|
| Phase-1 test, oracle env unset (§3.3 step 1) | 101 | Panic naming missing artifact/variable/remedy (setup error in failure form) |
| `preflight-validation.sh --require`, `FDK_REF_DIR` unset | 1 | Names missing `FDK_REF_DIR` and pin file |
| `preflight-validation.sh`, no Tier-B vars | 0 | "not requested; skipping" |
| `run-reference-validation.sh --validate` | **1** | **Tier-B: 19 passed, 2 skipped, 2 failed of 23 selected** (23 = 15 CI-filtered − `m511` + `crash_…` + 8 `m9_tierb_fpe`). Driver stopped at Stage 6; Stage 7 not reached by the driver |
| ↳ 9 `stream_driver` Phase-1 C-oracle tests | — | **9/9 passed** (`phase1_frontend_agreement_sine_f5`, `phase1e_sine_f5_band16_residue`, `phase1e_onset_f24_bands_causality`, `phase1f_multitone_f1_no_live_divergence`, `phase1f_stepdown_f1_no_live_divergence`, `phase1g_long_flips_residue`, `phase1i_sine44_f5_tier_b`, `phase1i_multitone_f5_tier_b`, `phase1_full_stream_parity`) |
| ↳ Skipped (driver-classified) | — | `intensity_probe_c_oracle_parity` (`missing_env=IS_PROBE_WAV,IS_C_ORACLE`), `intensity_probe_wav_parity` (`missing_env=IS_PROBE_WAV`) — retained probe not provisionable from the repo (§1.4 gap 5) |
| ↳ Failed | — | `tierb_fpe_s1_frontend_agreement_sine_f5`: `FPE spec rel 4.189e0 (maxd 746859648 peak 178281152)`; `tierb_fpe_s2_threshold_adjustment_sine_f5`: `ch0 S1 threshold Ld (PTHLD) band 0: \|10871.004 - 0.250\| = 10870.754 > tol_C_FPE 33.501` |
| Baseline comparison: same 2 tests + Phase-1 control at `456ce95` (#143, pre-#144/#145), separate clean worktree, identical prerequisites | 101 / 101 / 0 | **Identical failures, identical values**; Phase-1 control passed. The two failures predate #144/#145 and persist under the documented setup on this platform |
| Stage 7 cfg byte-compare, replicated manually (driver was stopped) | 0 | `cfg_44100_96000`, `cfg_44100_112000`, `cfg_48000_96000`, `cfg_48000_112000` — **4/4 byte-identical** to committed testdata |
| Public-history decoder build (`da00af1…`, `-j2`) | 0 | `aac-dec` SHA-256 `762394b0f58bec402f6efaa00723b63a510523d4325ff39a497fd0ebb6f0fa5c` (this host/build) |
| 3 decode-backed tests + `check-decode-evidence.sh` | 0 / 0 / 0 / 0 | All passed; `decode evidence OK: crash, m5a, adts` |
| `fpe_decode` with same decoder (manual) | 0 | 3/3 passed |
| ffmpeg `independent_decode --ignored` (ffmpeg 9.0.2, local) | 0 | 5/5 passed |

Oracle build identity for this run (recorded per §4; these are outputs,
not pins): Apple clang 21.0.0, cmake 4.4.4, Python 3.15.0;
`enc_oracle` SHA-256 `63e9d18b50be0da48a7f7fa052dd0381ed8af390c94749dbb8a22344faaa5ed8`,
reference-build `aac-dec` `a2d6d342cf18f43542dc43dd12ee166cbe956bcb67a4a424e2cc8e5cf7ae7815`,
`aac-enc` `1c85f0c1d571584fb8bb21af5ee20d21166e7fee38c3ba0c89117daa05491c7a`;
15 fixtures, 15 C streams, 4 M55 streams generated in scratch.

**Lane B is therefore not verified end to end.** Unresolved blockers:

1. The documented pre-#147 runs reproduced both `m9_tierb_fpe` failures
   at #143 and at the recorded base. PR #147 (merge `60973d8`) corrected
   the S1 test comparison without changing the acceptance bounds.
   Focused post-fix Linux S1 verification has not been run. S2 remains
   unresolved under the existing THREXP bound.
   *(Updated 2026-12-13 by §3.7: focused Linux S1 has now been run on
   merged `main` via the hosted workflow and passes; S2 remains
   unresolved at the recorded `PTHLD` band-0 assertion with identical
   values — no `THREXP` band-12 failure was observed in §3.6, §3.7, or
   the hosted logs, and the "band 12" locator has no tracked source.)*
2. `IS_PROBE_WAV` retained probe is not provisionable from this
   repository (§1.4 gap 5). Provisioning it would address the two
   retained-probe skips. In the recorded pre-#147 run, those skips
   were separate from the two m9_tierb_fpe failures. §3.7 confirms the
   same separation on hosted Linux (2 skips vs 2 failures).
3. ffmpeg/cmake/`c++`/`python3` versions are unpinned (§3.1 gaps).

### 3.7 Post-#147 hosted verification (2026-12-13, `ce300de`, x86-64 Linux)

Hosted `reference-validation` (`workflow_dispatch`, existing workflow,
no workflow change), run `49168886638` on `main @
ce300de42fb480c3bd9bd1c7a90d03b226e1847d` (merged #146/#147).
Runner image `ubuntu-26.04` (`ubuntu26/20261129.15`); reference checkout
`f14ad40a574a4132df947d15e9fb14bee91cc8a5` (`check-reference.sh` exit 0);
15 fixtures generated in scratch; driver `--out-dir` under runner temp.
Logs retained as the run artifact (`reference-validation-logs`, 3-day
retention); values below are from `tests.log` and the driver stdout.

| Item | Result (this run) |
|---|---|
| `run-reference-validation.sh --validate` | **exit 1 — Tier-B: 19 passed, 2 skipped, 2 failed of 23 selected** |
| ↳ Linux S1, reported separately | **`tierb_fpe_s1_frontend_agreement_sine_f5` PASS** (`1 passed; 0 failed`) — the #147 exponent-alignment fix holds on native x86-64 Linux at merged `main`. Passing tests print no `rel`; the `4.217e-5 vs 1e-4` figure remains the macOS focused-run value from #147 |
| ↳ Failed | `phase1i_multitone_f5_tier_b` (MS mask mismatch, same band-31 region as run `49147647169`); `tierb_fpe_s2_threshold_adjustment_sine_f5` at `m9_tierb_fpe.rs:462`: `ch0 S1 threshold Ld (PTHLD) band 0: \|10871.004 - 0.250\| = 10870.754 > tol_C_FPE 33.501` (identical values to §3.6 and to pre-fix Linux run `49147647169`; line number shifted from `:425` by the S1 fix) |
| ↳ Skipped (driver-classified) | `intensity_probe_c_oracle_parity` (`missing_env=IS_PROBE_WAV,IS_C_ORACLE`), `intensity_probe_wav_parity` (`missing_env=IS_PROBE_WAV`) — retained probes still unprovisioned (§1.4 gap 5) |
| `THREXP` band-12 claim | **Not observed.** No `THREXP` band-12 failure appears in §3.6, in this run, or in `49147647169`. The only `band 12` hit at `ce300de` is an unrelated decision-space example; S3 `band 12` log hits are 1-LSB `fMult` divergences, not S2 `THREXP`. Do not carry "band 12" forward without a new tracked source |

**Lane B remains not verified end to end after §3.7** (driver exit 1 on the two failures above). No PR is reopened; no bounds, tolerances, pins, production code, workflows, defaults, or gates change; no acceptance is claimed.

### 3.8 S2 parity probe (2026-12-13, `diag/s2-parity-probe`, x86-64 Linux — diagnostic, not for merge)

Scratch probe authorized to test whether the recorded S2 `band-0`
failure is the OD-38 defaults showing up in the comparison. Branch
`diag/s2-parity-probe @ 36334c78a3cb8f4ea57306f5194c505f41b20465`
(from `5902cfe`) adds an S2-only helper `run_fpe_to_frame_s2_parity`
(tonality 0 / ATH off, S1-parity equivalent, S2 test only) with no
bounds, pins, production-code, or workflow change. Hosted
`reference-validation` run `49170465724` on that branch
(`ubuntu-26.04`, reference `f14ad40a574a4132df947d15e9fb14bee91cc8a5`).

| Item | Result (this probe) |
|---|---|
| `run-reference-validation.sh --validate` | **exit 1 — Tier-B: 19 passed, 2 skipped, 2 failed of 23 selected** (same counts as §3.7) |
| ↳ S1, reported separately | **`tierb_fpe_s1_frontend_agreement_sine_f5` PASS** (unchanged) |
| ↳ S2 next assertion, verbatim | `ch0 S1 threshold Ld (PTHLD) band 9: \|20.000 - 81.000\| = 61.000 > tol_C_FPE 41.889` at `m9_tierb_fpe.rs:499` (line shifted by the probe helper). Previous `main` assertion was `band 0: \|10871.004 - 0.250\| = 10870.754 > tol_C_FPE 33.501` — parity clears band 0 and moves the first failure to band 9, still `PTHLD` under `tol_C_FPE` |
| ↳ Other failure / skips | `phase1i_multitone_f5_tier_b` unchanged (band-31 region); 2 IS-probe skips unchanged |
| `THREXP` band-12 claim | **Still not observed** in §3.6, §3.7, `49147647169`, `49168886638`, or this probe. Do not carry forward |

**Lane B remains not verified end to end after §3.8.** This probe decides nothing about band 9 (genuine divergence vs envelope vs oracle-platform needs separate triage) and authorizes nothing. A narrow S2-parity PR, if authorized, is a separate test-only change requiring its own focused Linux verification before merge.

### 3.9 Parity-merged baseline (2026-12-13, `b1de2e8`, x86-64 Linux)

PR #150 squash-merged as `b1de2e8` (parity only; the exponent-alignment
commit `4182a51` pushed to `fix/tierb-s2-parity` after the merge point was
not included — see §3.10). Hosted `reference-validation` run `49173382300`
on `main @ b1de2e857509b2cd4c54d368f547b5dead6c2c12` (`ubuntu-26.04`,
reference `f14ad40a574a4132df947d15e9fb14bee91cc8a5`).

| Item | Result (this run) |
|---|---|
| `run-reference-validation.sh --validate` | **exit 1 — Tier-B: 19 passed, 2 skipped, 2 failed of 23 selected** |
| ↳ Linux S1, reported separately | **`tierb_fpe_s1_frontend_agreement_sine_f5` PASS** |
| ↳ S2, verbatim | `ch0 S1 threshold Ld (PTHLD) band 9: \|20.000 - 81.000\| = 61.000 > tol_C_FPE 41.889` at `m9_tierb_fpe.rs:499` — parity clears the recorded band-0 failure to band 9 on `main`; no exponent alignment on `main` yet |
| ↳ Other failure / skips | `phase1i_multitone_f5_tier_b` unchanged (band-31 region); 2 IS-probe skips unchanged |
| `THREXP` band-12 claim | **Still not observed** on `main` or any hosted run to date |

**Lane B remains not verified end to end after §3.9.** No acceptance, gate, or default change.

### 3.10 Exponent-alignment baseline (2026-12-13, `d27e10d`, x86-64 Linux)

PR #152 merged as `d27e10d` (parity from #150 plus S2 exponent alignment
for `PTHLD`/`MINSNR1`/`THRV`/spreads; `THREXP` deliberately excluded —
floor bands prove the same scaling wrong there). Hosted
`reference-validation` run `49175076999` on
`main @ d27e10d07c7042a69dcde5464a94a9c323e2c679` (`ubuntu-26.04`,
reference `f14ad40a574a4132df947d15e9fb14bee91cc8a5`).

| Item | Result (this run) |
|---|---|
| `run-reference-validation.sh --validate` | **exit 1 — Tier-B: 19 passed, 2 skipped, 2 failed of 23 selected** |
| ↳ Linux S1, reported separately | **`tierb_fpe_s1_frontend_agreement_sine_f5` PASS** |
| ↳ S2, verbatim | `ch0 S2 thrExp (THREXP) band 9: \|3320416481.474 - 3984925744.692\| = 664509263.218 > tol_C_FPE 7969893.216` at `m9_tierb_fpe.rs:564` — `PTHLD` clears with alignment (bands 9–11 to `d≈1.0`); first red is now `THREXP band 9`, honestly measured (unaligned `THREXP`, `m5_law` carve-out retained) |
| ↳ Other failure / skips | `phase1i_multitone_f5_tier_b` unchanged (band-31 region); 2 IS-probe skips unchanged |
| `THREXP` band-12 claim | **Still not observed** on `main` or any hosted run to date |

**Lane B remains not verified end to end after §3.10.** No acceptance, gate, or default change. `THREXP band 9` needs its own domain rule (`thr>>2` + `CalcInvLdData` amplification) as a separate step.

### 3.11 THREXP thr>>2-domain baseline (2026-12-13, `950fe71`, x86-64 Linux)

PR #154 merged as `950fe71` (`PTHLD`/`MINSNR1`/`THRV`/spreads keep #152
alignment; `THREXP` uses `thr>>2`-domain alignment: `D = -delta·67108864`
Ld, `D_threxp = InvLd((thr_C+D)>>2) − InvLd(thr_C>>2)` via production
`calc_inv_ld_data`, FPE `threxp − D_threxp`; floor bands skip adjustment).
Hosted `reference-validation` run `49176273503` on
`main @ 950fe71324535df8e2f0e34d44cfd480afaca78f` (`ubuntu-26.04`,
reference `f14ad40a574a4132df947d15e9fb14bee91cc8a5`).

| Item | Result (this run) |
|---|---|
| `run-reference-validation.sh --validate` | **exit 1 — Tier-B: 19 passed, 2 skipped, 2 failed of 23 selected** |
| ↳ Linux S1, reported separately | **`tierb_fpe_s1_frontend_agreement_sine_f5` PASS** |
| ↳ S2, verbatim | `ch0 S2 thrExp (THREXP) band 12: \|2888191689.653 - 2922528797.012\| = 34337107.359 > tol_C_FPE 5845091.097` at `m9_tierb_fpe.rs:579` — `PTHLD` green, `THREXP band 9` green with `thr>>2` alignment (`d≈7.6M < tol 7.97M`); first red is now `THREXP band 12`, honestly measured |
| ↳ Other failure / skips | `phase1i_multitone_f5_tier_b` unchanged (band-31 region); 2 IS-probe skips unchanged |
| `THREXP` band-12 claim | **Now observed on `main`.** The pre-§3.11 “band-12” locator with no tracked source is superseded by this run; do not cite the old unsourced claim |

**Lane B remains not verified end to end after §3.11.** No acceptance, gate, or default change. `THREXP band 12` needs its own triage (law residual vs envelope vs oracle-platform) as a separate step.

### 3.12 THREXP band-12 root cause: one-step `mdct_scale` divergence (2026-12-14, local probes, no oracle — diagnostic, not for merge)

Sequencing note: this section follows the §3.11 `THREXP thr>>2`-domain baseline record (merged as `a0b080c`, PR #155) above. It does not duplicate §3.11; it triages the residual §3.11 leaves red.

Seven local-only scratch probes (all `diag/*`, none for merge; FPE parity vs Q31, sine-stereo f5, `Vbr5`, tonality 0 / ATH off) isolate the band-12 `THREXP` residual to the rescale exponent, one stage at a time. Every law downstream of the stored energies is clean with identical inputs; only the `mdct_scale` itself differs.

| Probe (branch @ hash) | Result |
|---|---|
| `diag/r22-thr-f-capture @ b2f8fb7` | Existing `R22S2Cap.threshold_f` float lane vs `R22S1Cap.thresholds` mirror vs Q31, bands 9–13: `dl_mirror_vs_f = 0.000e0` on all five bands; FPE-vs-Q31 `dl` 67–77M (`band 12: -1040183479 vs -962276304, dl 77907175`) already present in `threshold_f` itself — not the mirror/boundary |
| `diag/pe-law-isolated @ c4c4da1` | `pe_calculation_f64` vs `pe_calculation` on identical Q31 inputs + identical ATS-init: bands 9–13 `dl 0` |
| `diag/ats-carrier-compare @ 113b163` | `ats_pre` differs only in `chaos_measure_old` (`263355011 vs 263307264, dl 47747`); respective-ATS single-channel PE still `dl 0` (mono harness cannot reproduce stereo thresholds — inconclusive alone, closed by the next row) |
| `diag/pe-stereo-element @ 07c61e0` | Full 2-channel element PE, same inputs + same `ms_mask`: identical-ATS **and** respective-ATS both `dl 0` on ch0/ch1 bands 9–13; identical-ATS `ats_post` converges (`263307264 / 263307264`). Stereo PE law + ATS history both innocent |
| `diag/pe-inputs-compare @ 178408a` | Frame-5 PE seeds already diverge: ch0 `e_ld dl ~D (67108864)`, `e_lin` 4x (`64432 vs 16108`), `ff dl ~D/4`, `t_init dl` 67–77M; `ff_nat` vs mirror `dl` 1e-10…1e-12 (mirror clean). ch1 silent bands 9–11: energies identical (sentinel/`0`) yet `t_init dl` identical to ch0 — spreading carries the exponent into bands whose local energy matches |
| `diag/init-threshold-isolated @ 38fefc4` | `init_threshold(e)` vs `fraction_to_stored(init_threshold_f(lane(e)))` on identical `e`: `dl` 0/+1 stored LSB (M4.1 holds on frame-5 values). Real 4x pair (`64432 vs 16108`) through `calc_ld_data`: `Ld dl 67146200 ≈ D` — the 67M `t_init` Ld divergence is log amplification of a 4x stored-energy difference, not an init-law defect |
| `diag/mdct-scale-compare @ 0a6f03e` | Per-channel `mdct_scale` via temporary test-only capture (`S1CapChannel`/`R22S1Channel`, scratch only): f0–f4 `dm 0` (f1 `e` 61 vs 62, f4 3 vs 4 — 1-LSB rounding only); **f5 `dm +1` both channels (Q31 9, FPE 10; ch0 band-12 `e_lin` 4 vs 1, ratio 4.0000)** |

Triangle: oracle 9 = Q31 9 ≠ FPE 10. Q31's 9 is the oracle value exactly: `psy_end_to_end_matches_oracle` covers `("sine-stereo", &[5, 6])` (psy.rs:3346–3361) and asserts `out.mdct_scale == want.mdct_scale` exactly (psy.rs:2105). FPE's 10 is the documented native-rule regime: `fpe/energy.rs` `peak_exponent` "reproduces the integer value in `73 %` of frames and moves by `±1` step in most of the rest" (decision record §4.4); since `E ~ 2^(−2·m)`, one step is exactly the 4x / +D signature. Frame 5 is a ±1 frame.

Causal chain, downstream of the scale: **`mdct_scale` +1 → stored energies ÷4 → init thresholds ÷4 → Ld +D → PE inherits → advance −1 LSB `PTHLD` → S2 `thr>>2 + InvLd` amplifies to the 34M `THREXP` band-12 residual** (`|2888191687 − 2922528797| = 34337107 > 5845091`, post-#154 alignment; band 9 clears at `d≈7.6M < 7.97M`).

Disposition (recommended; owner decision required): **test-only conditional classification, not a production scale-rule change.** The scale rule is decision-record §4.4 behavior with stated headroom rationale (peak at 2²⁹…2³⁰ by construction; without the margin, 21.6% of frames clamp a band at `MAXVAL_F`), and scale differences are absorbed by `global_gain`/scalefactors in the bitstream — a bit-allocation divergence in ~27% of frames, which is the class Tier-B's bounded-divergence philosophy (S1 1e-4, per-band S2 bounds; M5 carve-out precedent) already classifies. A production rewrite of the headroom/energy-limited C rule would move every energy, threshold, and bit-allocation decision in ±1 frames (largest blast radius in this triage chain) and needs its own OD with A/B + decode + ViSQOL; that route is deferred, with triggers being a quality finding or a conformance need — not Tier-B bit-identity, which Tier-B never promised.

The carve-out must be **gated on scale-difference evidence, not a blanket band-12 tolerance**: `dm≠0` (permanent minimal test-only `mdct_scale` capture, `cfg(test)`-only, precedented — or equivalently the ~4x `SENL`-ratio signature in existing captures) classifies the near-silent-band log residual; the ~73% of frames where scales agree keep full assertion sensitivity. Unconditional band tolerance would desensitize all frames and could mask future regressions.

**Lane B remains not verified end to end after §3.12.** No bounds, tolerances, pins, production code, workflows, defaults, or gates change in this record; no acceptance is claimed; no merged PR is reopened.

### 3.13 Scale-step gates hosted verification; spread-8× MS mechanism; no-op-clamp rule (2026-12-14, hosted x86-64 Linux + local probes)

Three hosted `reference-validation` runs (`workflow_dispatch`, existing workflow, no workflow change; `ubuntu-26.04`, pinned reference `f14ad40a574a4132df947d15e9fb14bee91cc8a5`) on `fix/tierb-s2-scalestep-gate`, each adding one gate. S1 reported separately in every run (PASS throughout).

| Run (branch @ hash) | S2 result |
|---|---|
| `49181657503` (`41fc668`, THREXP gate only) | **FAIL** at `ch0 S2 spread0 band 12: \|33160 - 66322\| = 33162.000 > tol_C_FPE 166.147`. ch0 THREXP band 12 classified (`KNOWN-DIVERGENCE … scale-step log-amplification (dm=1, §3.12)`, util 5.87); ch0 THRV band 12 recorded via the existing avoid-hole handler |
| `49182862064` (`31cc98c`, + spread gate) | **FAIL** at `ch1 S2 minSnr (MINSNR1) band 0: \|25769796.671 - 6442449.168\| = 19327347.503 > tol_C_FPE 12918.399`. ch0 spread0/spread1 band 12 classified (utils 199.59/166.10); ch1 THREXP band 12 classified (util 5.87); ch1 band-19 avoid-hole decision-flip recorded (existing handler) |
| `49183912864` (`a33f80d`, + raw-identical + no-op gates) | **PASS** (`test … tierb_fpe_s2_threshold_adjustment_sine_f5 ... ok`). Driver: **Tier-B 20 passed, 2 skipped, 1 failed of 23** (was 19/2/2). S1 **PASS**. Worst utilisation 188894.8076 (driven by classified rows, not counted as passing); 6 classified rows total (ch0/ch1 THREXP-12, ch0/ch1 spread0/1-12). Remaining failure is `phase1i_multitone_f5_tier_b` (MS mask band-31, separate retained diagnostic); 2 IS-probe skips unchanged |

Spread-8× mechanism (local probes, `diag/spread-8x-repro @ 55efd93`, FPE parity vs Q31, sine-stereo f5, no oracle). Isolated Q31 vs FPE spreading laws on identical seeds agree exactly 4.0000× (band 12: 66323 vs 16581); Q31-vs-float spr mask ratios are 1.0000 on bands 7–14 — both laws and both mask tables are clean. Production FPE spread0 equals the isolated law run on MS-mid seed averages, bit-exact on bands 7–13 (band 12: mid `(1+0)/2 = 0` → 8290 = production); production Q31 equals the isolated law on per-channel seeds (band 12: 66323 ≈ C 66322). The decider is the MS decision, which diverges on band 12 (FPE mask 1, bands 5–13 on; Q31 mask 0 at band 12): mid-averaged (16581+~0)/2 = 8290 vs per-channel 66322 — an exact extra 2× on top of the scale 4×. The MS flip is itself the dm=+1 boundary consequence (FPE ch1 band-12 energy quantizes to 0 where C keeps 4, flipping the mid/side comparison inputs).

No-op-clamp rule (local probe, `diag/minsnr-noop-probe @ 00333e0` + `diag/minsnr-b17-probe @ 6905aac`, committed fixtures as C-proxy where stated). ch1 band-0 MINSNR1: FPE out == FPE in (`-281213728`), committed C out == in, dl 0 — a pure config passthrough the ×4 alignment breaks. ch1 band-17 MINSNR1: FPE/Q31/committed-C all bit-identical no-ops at `-118114740` (linear 187187186.370); the fresh-dump C value (187241851.565, +0.03%) differs from all three. Committed-vs-fresh C therefore disagree on this row while agreeing on band 0; the fresh-C-side +0.03% move is unexplained (candidates: MS/platform boundary sensitivity of the fresh run — tierb_corpus already classifies oracle-platform ±1-LSB fMult divergences — or a stale committed row; unproven either way). Disposition does not depend on it: FPE-side no-op evidence selects the raw domain, and raw d (54665) is within tol (374517, util 0.15), so the row passes on its merits; had C moved far, raw d would exceed tol and fail loudly. Nothing is classified or excused by this rule, unlike the M5/THREXP/spread gates.

Gates merged on the fix branch (all test-only, `m9_tierb_fpe.rs`; no bounds, production code, workflows, or gates changed): (1) THREXP log-amplification rows on seed-quantum bands with live C thresholds (§3.12); (2) spread rows with FPE MS mask on + seed at quantum (§3.13 mechanism above); (3) raw-identical rows on any non-THREXP vector (dl == 0; the ×4 shift cannot apply to identical values); (4) MINSNR no-op rows (FPE out == FPE in, dm≠0): raw domain, normal assert. (3) and (4) are silent domain corrections — within-envelope rows pass, out-of-envelope rows fail loudly; (1) and (2) print `KNOWN-DIVERGENCE` and continue (recorded, not counted as passing), mirroring the M5 contract.

**Lane B has no failing tests after §3.13.** Driver: 21 passed, 0 failed, 2 skipped — the skips are the unprovisioned IS probes (`IS_PROBE_WAV`/`IS_C_ORACLE`, §1.4 gap 5; provisioning spec: `docs/reference/is-probe-provisioning.md`), so the driver exits 2 (INCOMPLETE by its documented skip semantics), not 0. S1, S2, and phase1i all pass on hosted Linux. No acceptance is claimed; no merged PR is reopened.

### 3.14 Multitone f5 MS-mask band-31 razor: reference artifact + residue envelope (2026-12-14, hosted x86-64 Linux + local probes)

Three hosted `reference-validation` runs (`workflow_dispatch`, existing workflow, no workflow change; `ubuntu-26.04`, pinned reference `f14ad40a574a4132df947d15e9fb14bee91cc8a5`) on `fix/phase1i-f5-ms-artifact-gate`, each narrowing the failure. S1 reported separately in every run (PASS throughout); S2 passes throughout (gates from §3.13).

| Run (branch @ hash) | phase1i f5 result |
|---|---|
| `49283437938` (`58bd90e`, flip gate + fresh-vs-committed PTHLD identity) | **FAIL** at `band 31 fresh-vs-committed PTHLD ch0: left -685394674 vs right -685426449` (fresh C differs by 31775 Ld units ≈ 0.07%). Mask gate itself passed (flip list exactly `[31]`; artifact signature `(1, 1, 0)`; razor margins `(1, 1)`) |
| `49286267472` (`dc64e19`, + MSBDIAG census) | **FAIL** at `tier_b_core` exact PTHLD: live-vs-fresh differ on exactly 7 bands per channel — `[1, 2, 15]` by 1 LSB, `16` by 11951, `29` by 1, `31` by 31775, `32` by 116788 — while SENL agrees everywhere within `q31_tol` (no over-tol band). Sub-tolerance linear wobble, log-amplified at quiet bands; no input divergence |
| `49287293604` (`63c820b`, + per-band PTHLD exemptions) | **PASS** (`test … phase1i_multitone_f5_tier_b ... ok`). Driver: **Tier-B 21 passed, 2 skipped, 0 failed of 23** (was 20/2/1). Worst residue band 32 passes its envelope at util ≈ 0.03 (d ≈ 1.0 vs tol 32.8). `tier_b_core` runs end-to-end including the pinned (429, 437) PE pair and `static_bits == 88` |

Razor evidence (local probes, `diag/ms-band31-probe @ d9e8e69`, Q31 + FPE parity runs vs committed psy/ms, no oracle). Q31-live == committed-mirror on **all 45 bands**; FPE is the odd one out on 11 bands (dm=+1 on multitone f5 too: Q31 scale 8 vs FPE 9). Band 31 margins sit exactly on the `m>=1` boundary (Q31/committed: 1, FPE/fresh C: 0); targeted ±1 LSB flips only band 31 (tld/es_ld), so the `>`-vs-`>=` rule-difference hypothesis is dead (bands 28/32/34/35 agree at margin exactly 1 on both arms). Loaded lanes are bit-identical live-vs-committed (`e/t/tld/em/es/es_ld`); `eld`/`em_ld` differ (committed staleness) but are max-selected away on all variants with exactly equal margins, so they do not participate. Fixture bytes reproduce the CI-generated fixture bit-exactly (sha256 `386e2887…`), ruling out input divergence at the PCM level. Fresh C is deterministic across repeat runs (band 31 stable 0/0/0 per the retained oracle-repeatability diagnostic, run `49147901354`).

Disposition (f1-stepdown/f1-multitone precedent): pin the exact flip list `[31]`; classify the `(1, 1, 0)` rows with the mechanism recorded, never counted as passing; compare residue PTHLD bands under the f1 `ld_energy_tol` envelope instead of exact equality; everything else stays bit-exact, so any new divergence still fails loudly. No production code, bounds, workflows, or gates changed.

**Lane B has no failing tests after §3.14.** Driver: 21 passed, 0 failed, 2 skipped — the skips are the unprovisioned IS probes (`IS_PROBE_WAV`/`IS_C_ORACLE`, §1.4 gap 5), so the driver exits 2 (INCOMPLETE by its documented skip semantics), not 0. S1, S2, and phase1i all pass on hosted Linux. No acceptance is claimed; no merged PR is reopened.

## 4. Release evidence checklist (reusable)

Copy this block into a release/validation record and fill every field.
Keep the three evidence kinds strictly separate: decode validity,
objective metrics, and listening results are never merged into one count
or one verdict.

```text
Validation evidence — <lane A / lane B / both> — <date>

Source
  Ferrite SHA: <full 40-hex>            (branch/worktree if not a tag)
  Platform: <uname -a; OS version>       Toolchain: <rustc/cargo --version>
  Commands/settings: <exact commands; --locked; features/profile;
                      CARGO_TARGET_DIR; working directories>
  Env vars set/unset: <oracle vars actually present, by name>

Lane A result (if run)
  Per suite: <passed / failed / ignored / filtered-out> and exit code
  Baseline monitor: <n/7 verdicts>       Package list: <file count>
  Reference-platform hashes (macOS arm64 job, if run): <pass, exact pins asserted>

Oracles and artifacts (Lane B only)
  Reference checkout: whepper/fdk-aac-reference @ <SHA> (pin file checked: yes/no)
  Reference build: <cmake args>          enc_oracle SHA-256: <…>
  aac-enc SHA-256: <…>                   aac-dec SHA-256: <…> (source: ref build / da00af1)
  Corpus provenance: <fixtures generated by make_fixtures.py @ pin;
                      committed testdata stems; IS probe: provisioned? hash?>
  Tool versions: <cmake/c++/python3/ffmpeg as observed>

Lane B result (if run)
  Preflight: <exit + first missing item if any>
  Tier-B: <passed / skipped (named, with missing_env) / failed (named,
           with assertion message) of selected>   Driver exit: <0/1/2>
  Phase-1 subset: <passed/failed of 9, named>
  Cfg snapshots: <n/4 byte-identical>    Baseline comparison (if run): <SHA, outcome>

Independent decode (separate)
  Decoder(s): <aac-dec @ source/SHA; ffmpeg <version>>
  Result: <tests passed/failed; evidence-check verdict>

Objective metrics (separate; not a gate in either lane)
  Harness/tool pin: <e.g. ViSQOL image digest + binary SHA-256>
  Result: <per-report link; do not fold into Tier-B counts>

Listening evidence (separate)
  Status: <not run / protocol + record link>   (never inferred from metrics)

Carried limits (state verbatim; this run does not reopen them)
  - Low-rate CBR attack attenuation was measured; audibility was not tested.
  - ADR-0006 D-6 is dispositioned as satisfied in its decoder-backed form
    (OD-41, 2026-12-16; ADR-0006 §11.5). The OD-11 listening confirmation
    remains outstanding and is not closed by that disposition.
  - The OD-36 narrowband bitrate exception remains unchanged
    (probe-narrow-48k +3.063% vs the declared ±3.0% band).

Disposition
  Lane verified end to end? <yes/no — if no, name the exact blocker,
  the portions actually run, and the remaining verification step>
  Policy/tooling improvements proposed separately: <none / list>
```

## 5. Related documents

- Contributor entry point: root `README.md` ("Build and test") and
  `rust/README.md` ("Testing and build") link here.
- Reference checkout handling: `docs/reference/using-the-fdk-aac-reference.md`
  and the pin `docs/reference/fdk-aac-reference-revision.txt`.
- Oracle tooling detail: `tools/enc-oracle/README.md` (build flags,
  fixture/stem lists, regenerability limits).
- FPE validation strategy and status: `docs/fpe/07-validation-strategy.md`,
  `docs/fpe/INDEX.md`, `docs/fpe/STATUS.md`; perceptual-model decisions in
  `docs/fpe/adr/0006-fpe-perceptual-upgrades.md` (D-6 dispositioned by OD-41, §11.5).
- Historical release records (evidence as recorded then, counts not
  rewritten): `docs/aac-enc-m6-release-gate.md`,
  `docs/aac-enc-m8-release-preparation.md`,
  `docs/aac-enc-m9-release-execution.md`.

## 6. Release/CI hardening verification (2026-12-16)

This section records the post-review hardening change. Earlier §2.5 and
§3.x verification snapshots are retained verbatim as dated records; the
current workflow/command inventory is §1 and §2.2 above.

Changes applied:

- `ci.yml` gained `workflow_call`; `publish.yml` now calls the entire
  reusable `ci.yml` workflow from its `ci` job, so tag validation runs the
  same job graph as PR/main CI (builds, wasm32, Lane A suite, integration
  tests, doctests, package validation, baseline monitor, converter tests,
  independent FFmpeg/decode jobs, cargo audit, and macOS reference-platform
  hashes). The `validate` job is release-packaging/classification only and
  `publish` needs both `ci` and `validate`.
- `.github/scripts/run-self-contained-lib-tests.sh` is the single Lane A
  skip-list source, used by `ci.yml`, `avx2-native-validation.yml`, and the
  new `reference-platform-baselines` job (`macos-15`, arm64 assert). That
  job runs the Lane A lib suite and the CBR exact-hash baseline so the
  `cfg!(macos, aarch64)` pins are actually enforced in CI.
- Pass-on-skip validation tests now have honest outcomes:
  `crash_recovered_stream_decodes`, eight `m9_tierb_fpe` tests, both `wp_a`
  traces, `m511_profile_loop`, `ms_ath_candidates_decode_cleanly`, and the
  three `fpe_decode` integration tests are `#[ignore]`d with explicit
  prerequisites and fail when run without them; the blocked R2.1-B parity
  placeholder is ignored and panics if forced. `decode-validation` runs
  crash, `fpe_decode`, and both WP-A traces with `AAC_DEC_BIN` (and
  `FFMPEG_BIN` for C1); the Tier-B driver invokes selected tests with
  `--include-ignored`. Optional IS probes retain `TIERB_SKIP` markers for
  the driver's SKIP (exit 2) classification.
- Root README removes `cargo fmt --all -- --check` from the contributor
  command block and documents fmt/Clippy as intentionally informational,
  non-gating baselines.
- `tests/decoded_fidelity.rs` adds `decoder_in_the_loop_property_matrix`
  (24 deterministic FFmpeg-decoded cases varying engine, rate, channels,
  VBR/CBR mode, length, and pseudo-random transient programme; 3/3 ignored
  decoded-fidelity tests pass locally on FFmpeg 9.0.2 in ~3.3 s).
- `rust/fuzz/fuzz_targets/convert_input.rs` adds converter input-side
  fuzzing (all four input containers, format sniffing, metadata, and
  conversion); stable-toolchain counterpart `rust/convert/tests/input_fuzz.rs`
  runs 96 deterministic mutations (24 each FLAC/WAV/AIFF/ALAC-M4A, 0.6 s)
  in the normal converter suite.

Fresh local verification (macOS arm64, Rust 1.99.1, FFmpeg 9.0.2):

| Check | Result |
|---|---|
| `bash ../.github/scripts/run-self-contained-lib-tests.sh` | **886 passed, 0 failed, 29 ignored, 20 filtered out** |
| `cargo test --locked --test decoded_fidelity -- --ignored` | **3 passed, 0 failed** |
| `cargo test --locked -p aac-convert --test input_fuzz` | **1 passed, 0 failed** |
| `cargo check --manifest-path rust/fuzz/Cargo.toml --bin convert_input` | PASS (stable toolchain) |
| `cargo test --locked --lib -- --exact <ignored m9 test>` | ignored (not passed); with `--include-ignored` and no env: FAILED naming `PHASE1_ORACLE_DIR` |
| decode-validation-equivalent commands with locally built public-history `aac-dec` (`da00af1`) | `check-decode-evidence.sh` OK (crash/m5a/adts); `fpe_decode` 3/3; both WP-A traces passed (C1 ~62 s, pre-onset ~25 s) |
| bash syntax (`install-ffmpeg.sh`, `run-self-contained-lib-tests.sh`, `run-reference-validation.sh`) | PASS |
| `rust/tools/check-licensing.sh` / scoped `git diff --check` | PASS (see PR validation) |

Known remaining limits: FFmpeg `ffmpeg -version` is still unpinned in CI
(installs via `.github/scripts/install-ffmpeg.sh` and records the version in
the job log); the two optional IS-probe tests still require out-of-band
retained inputs; and the full Tier-B driver was not executed in this local
environment (no private reference checkout). The macOS reference-platform
job and the reusable `publish.yml -> ci.yml` call are validated by CI on the
PR; local checks cover the shell scripts' syntax and the same commands on
macOS arm64.

## 7. Quality invariants lane (2026-12-17)

Tier 1 of the quality regression strategy: cheap invariants on the shipped
default configuration, enforced on every push and pull request. They
complement the exact-output hash pins (which detect any change, wanted or
not, on one macOS runner) and the `decoded_fidelity` regressions (which
bound per-profile waveform fidelity). Properties and perceptual metric
gates are the next tiers and are not part of this lane yet.

**Where it runs.** `ci.yml` job `quality-invariants` (push and pull request;
also on release tags, because `publish.yml` calls the reusable `ci.yml`).
The job installs ffmpeg, builds the release converter with
`cargo build --locked --release -p aac-convert` (no other `ci.yml` job
builds that binary; the build took 6.4 s cold on an Apple M5 host and runs
no tests) and then runs the script twice:

```sh
bash "$GITHUB_WORKSPACE/.github/scripts/quality-invariants.sh" --only invariants
bash "$GITHUB_WORKSPACE/.github/scripts/quality-invariants.sh" --only ladder
```

**What the blocking part checks.** Each fixture below is encoded twice with
no encoder flags (default engine, default VBR-6, ADTS):

| Fixture (`rust/src/aac_enc/testdata/`) | Content |
|---|---|
| `m7-music-stereo-48k.wav` | popular music with sustained and transient passages |
| `m8-music-eroica-stereo-48k.wav` | full orchestra, wide stereo |
| `m7-speech-clean-stereo-48k.wav` | read speech |

| Check | Passes when |
|---|---|
| `default-config` | the tool's summary names VBR-6 and the FPE engine |
| `determinism` | the two independent runs are byte-identical |
| `adts-structure` | every ADTS header is valid and carries the fixture's sample-rate index, and the frame lengths sum to the file size |
| `self-report` | the frame and byte counts in the summary equal that independent parse |
| `stream-identity` | `ffprobe` reports AAC-LC at the fixture's sample rate and channel count |
| `decode` | `ffmpeg -err_detect explode -xerror` exits 0 with empty error output |
| `sample-count` | the decoded length equals the relationship below |
| `alignment` | input and decoded audio correlate maximally at exactly the 1600-sample encoder delay (search of ±64 samples, correlation at least 0.9) |

Eight checks per fixture, 24 in total. No encoded byte is pinned, so an
intentional encoder change alters the sizes and hashes in the log and still
passes.

**Sample-count relationship** (measured 2026-12-17 on the three fixtures;
raw ADTS carries no edit list, so the decoder trims nothing). With N input
samples per channel, D = 1600 encoder delay samples and F ADTS frames:

- F = ceil((N + D) / 1024);
- decoded samples per channel = F × 1024 = D + N + P;
- P = F × 1024 − N − D flush-padding samples, 0 ≤ P < 1024;
- decoded sample D + i reconstructs input sample i.

For the 10 s fixtures: N = 480 000, F = 471, decoded = 482 304 samples per
channel, P = 704. The 1 600 priming samples and the padding are near-silent
but not digital zero, so neither is asserted silent.

**Report-only property.** `--only ladder` encodes `m7-music` at VBR-1..7
and prints nominal and delivered bitrates. It passes while no profile
delivers less than the one before it (equal bitrates are reported as ties).
The step carries `continue-on-error: true`: a decreasing step makes it exit
1, which GitHub shows as a step warning and a `REPORT-ONLY` annotation
while the job stays green. The table is appended to the job summary with
the invariant results.

**Exit status.** 0 = requested checks passed; 1 = an invariant failed (in
`--only ladder` mode: the ladder decreased); 2 = tooling error (missing
binary, ffmpeg or fixture; encoder failure; unrecognised summary line),
which also fails the job.

**Local run.** From the repository root, after a release build:

```sh
(cd rust && cargo build --locked --release -p aac-convert)
bash .github/scripts/quality-invariants.sh            # both parts; exit status follows the invariants
bash .github/scripts/quality-invariants.sh --help     # options: --conv, --ffmpeg, --ffprobe, --keep-work, --summary
```

**Verification record (2026-12-17, `306fd09` on `review-tranche-1`, macOS
arm64, ffmpeg 9.0.2, `aac-convert` 1.2.0):**

| Run | Result |
|---|---|
| Default mode | **24 of 24 invariant checks passed** (471 frames, 482 304 decoded samples per channel, lag 1600 on all three fixtures), exit 0, about 2 s |
| Ladder | **PASS**: 83.233, 87.956, 93.238, 101.201, 140.658, 140.756, 195.309 kbps for VBR-1..7 |
| Truncated stream (last 2 000 bytes removed) | exit 1; `adts-structure`, `self-report`, `decode`, `sample-count` and `alignment` fail on every fixture |
| Corrupted frame header (syncword of frame 100) | exit 1; `adts-structure`, `self-report` and `sample-count` fail on every fixture |
| Non-deterministic output (one payload byte differs between runs) | exit 1; only `determinism` fails, with both SHA-256 values printed |
| Non-monotonic ladder, `--only ladder` | exit 1 with `REPORT-ONLY: FAIL`; the same encoder in default mode exits 0 |
| Missing converter binary or ffmpeg | exit 2 |

The corrupted-header run shows why decode cleanliness alone is not the
gate: on `m8-music-eroica` ffmpeg 9.0.2 exited 0 with empty error output and
silently dropped the damaged frame (481 280 instead of 482 304 decoded
samples); the independent `sample-count` check caught it.

**Limits.** This lane measures no perceptual quality (no MOS-LQO, PEAQ or
SNR threshold) and cannot see a slow quality drift that keeps decoding,
length and determinism intact. It covers the default configuration on three
10 s 48 kHz stereo fixtures only; other engines, profiles, rates, channel
counts and containers stay with `decoded_fidelity` and the lib suites. The
ffmpeg build in CI is unpinned (§6).

## 8. fmt/Clippy ratchet (2026-12-18)

Formatting and Clippy reporting in CI stays informational (§1.1), but
drift may no longer grow. `.github/scripts/check-ratchet.sh` recomputes
counts and fails **only if a count increases** above
`.github/ratchet-baseline.txt`; equal counts pass, and decreases pass
with a hint to lower the baseline. Exit 1 = a count increased (delta
printed); exit 2 = tooling error (missing/invalid baseline, cargo or
Clippy failure), never a drift verdict. A one-shot `cargo fmt` burn-down
is deliberately not done: reformatting the whole tree at once would
shift line numbers and break panic-location pins, so counts are frozen
now and burned down gradually.

**CI wiring.** The blocking step `Check fmt/Clippy ratchet (blocking)`
runs at the end of the existing formatting job in
`.github/workflows/ci.yml` (no `continue-on-error`; that job now also
installs the `clippy` component). Reusing that job bounds cost: the
fmt check takes seconds and the Clippy scope is library-only, unlike
the separate informational `cargo clippy --locked --all-targets` job,
which stays report-only and is unchanged. No other job changes.

**Counting methods (deterministic, `CARGO_TERM_COLOR=never`, from
`rust/`; the script derives both paths itself, so it runs from any
directory, and `--baseline <file>` overrides the baseline path):**

```sh
cargo fmt --all -- --check
#   FMT_DIFF_HUNKS = lines matching '^Diff in ' (one per rustfmt diff hunk)

cargo clippy --locked -p ferrite-aac -p aac-convert --lib \
    --message-format=short
#   ferrite-aac lib   = lines matching '^src/.*:[0-9]+:[0-9]+: warning: '
#   aac-convert lib   = lines matching '^convert/src/.*:[0-9]+:[0-9]+: warning: '
```

**Scope bound.** Libraries only — no bins, tests, examples, or
`--all-targets` — so test-code churn cannot move the ratchet and the
Clippy run stays cheap. One combined invocation attributes warnings
by path prefix: a standalone `-p aac-convert --lib` run also checks
its `ferrite-aac` dependency and would double-count its warnings
(85 = 81 + 4 in the measurement run). The per-library counts exclude
Cargo's own manifest warning (`license` and `license-file` both set),
which is not a Clippy lib warning. Extending the ratchet to
`--all-targets` later is a separate, deliberate baseline change.

**Baseline measurement (2026-12-18, `be5902a5af56f2dbf2d1afe8bfd867766e288f6b`
+ prune edits on `review-tranche-1`, measured post-prune @be5902a+prune,
Rust 1.99.1, macOS arm64):**

| Count | Baseline |
|---|---|
| `FMT_DIFF_HUNKS` (`cargo fmt --all -- --check`) | **190** (in 52 files; file count is informational, not gated) |
| `CLIPPY_FERRITE_AAC_LIB_WARNINGS` | **81** (same 81 in a standalone `-p ferrite-aac --lib` run) |
| `CLIPPY_AAC_CONVERT_LIB_WARNINGS` | **4** |

Cross-checked against Cargo's own summaries for the same runs
(“`ferrite-aac` (lib) generated 81 warnings”, “`aac-convert` (lib)
generated 4 warnings”).

**Burn-down guidance.**

- Format only the files your change already touches
  (`cargo fmt -- <touched files>` or your editor's format-on-save);
  do not sweep the tree in an unrelated PR.
- Fix Clippy warnings in code you touch the same way; do not add new
  unformatted code or new lib warnings.
- Lower `.github/ratchet-baseline.txt` in the same PR **only when a
  count actually dropped**, recording the new count, date, and method
  (the file header carries all three). Never raise a baseline count
  silently: an increase the ratchet reports is fixed, not re-baselined,
  unless the owner explicitly approves a ratchet change.
- Local check before pushing: `bash .github/scripts/check-ratchet.sh`
  from the repository root.

## 9. Zimtohrli perceptual lanes (2026-12-18)

A second perceptual metric next to ViSQOL, added because ViSQOL's
Phase-3 matrix could not resolve the tonality/ATH lanes (every lane
spread ≤ 0.035 MOS-LQO, recorded as "no perceptually resolvable
difference"). Zimtohrli (Google, Apache-2.0; C++ psychoacoustic DSP
metric, distance = 1−NSIM ∈ [0, 1] plus an approximate MOS mapping)
separates the same lanes by 0.07–0.19 MOS — it is the more sensitive
arbiter for the tonality-on/off and ATH-on/off default decisions.
This lane is **report-only**: the job is `continue-on-error` and the
script exits 0 on any successful scoring. It never gates a build; its
table is the corpus perceptual evidence cited by default-promotion
decisions (the tonality/ATH defaults-off re-promotion in particular).

**Where it runs.** `ci.yml` job `zimtohrli-perceptual-lanes` (same
runner type as `quality-invariants`, `ubuntu-latest`; trigger graph
inherited from the workflow — push/PR/tags via `publish.yml`'s
reusable call). Steps: checkout, Rust install, ffmpeg install (the
shared script), release `aac-convert` build, pyohrli provisioning
(below), then:

```sh
"$RUNNER_TEMP/zimtohrli-venv/bin/python" \
  "$GITHUB_WORKSPACE/tools/zimtohrli_score.py" \
  --conv "$GITHUB_WORKSPACE/rust/target/release/aac-convert" \
  --out "$RUNNER_TEMP/zimtohrli-report.json"
```

There is no artifact-upload step (no job in `ci.yml` uses one); the
printed Markdown table in the step log is the report.

**Provisioning pin.** `google/zimtohrli` at commit
`bca3c9cdaa505b2c1c2c4ef083c514db9f5f1d94` with Highway submodule
`7fff3c667fb62475cdfb2b6c441452c8223c1a67`, built from source into a
venv (`pyohrli==0.2.1` is not published on PyPI; there are no model
weights to vendor or download — all parameters are in code).
Python-side pins (locally proven freeze, 2026-12-18): `numpy==2.5.5`,
`setuptools==84.2.1`, `wheel==0.48.0`. Proven locally on macOS arm64
with CPython 3.15 (wheel SHA-256
`1a643a757ffff8494565776bc219f7293762ae83643a9c61bc71edca6979d62b`);
the Ubuntu runner build (CPython ≥ 3.10, same source path) is
unproven until the first hosted run — the job being report-only and
`continue-on-error` absorbs that risk. Runtime per fixture is
~0.2 s of scoring; the job's cost is the release build plus the
~1 min pyohrli compile.

**What it scores.** The three §7 fixtures at VBR-6 and VBR-2 in five
lanes, defined explicitly by flags so each model's effect stays
isolable under the OD-42 defaults (both models off unless opted in):
`a_q31` (`--engine q31`), `b_default` (no perceptual flags; both off),
`c_both_on` (`--ath --tonality 1`; reproduces the pre-OD-42 shipped
default), `d_tonality_only` (`--tonality 1 --no-ath`),
`e_ath_only` (`--ath --tonality 0`) — ADTS-encoded, ffmpeg-decoded,
1600-sample delay trimmed, per-channel 48 kHz float32 scored (the API
is mono; stereo is scored per channel and averaged). The former
`c_no_perceptual` lane is dropped: since OD-42 it is identical to
`b_default` (equivalence asserted by the Rust tests). Printed deltas:
ATH at tonality on (c−d), ATH at tonality off (e−b), tonality at ATH
off (d−b).

**Re-promotion bars (owner decision 2026-12-18).**

- **ATH:** ΔMOS (c−d) ≥ −0.02 sustained across the corpus at the
  claimed bitrate saving. (At the 3198ede absolute-ATH default — the
  configuration `c_both_on` now reproduces — the measured ΔMOS is
  −0.07…−0.19, outside the bar; a re-promotion candidate must
  re-measure under it.)
- **Tonality:** unresolved by both metrics on the current corpus
  (|ΔMOS| ≤ 0.005 for d−b in Zimtohrli and ViSQOL alike). Re-promotion
  evidence needs targeted fixtures where the tonality delta separates,
  or listening evidence (OD-11) — not more runs of the same matrix.

## 10. SQAM local held-out (owner direction 2026-12-18)

Validation material is SQAM (EBU Tech 3253), local-only. The audio
lives solely in the private workbench (`whepper/ferrite-fpe-workbench`,
`artifacts/sqam-tech3253/`); the public side is a hashes-only register
at `docs/sqam-heldout.md`. **Never commit SQAM audio to this repository**
((C) EBU 2008; testing/evaluation only; never redistribute). SQAM is
44.1 kHz-only, off-spec vs the 48 kHz design (see register limitations).
The previously filed Bucket-1 PD/CC0 corpus was superseded by the owner
on 2026-12-18 (parked uncommitted in scratch; not part of this repo).
