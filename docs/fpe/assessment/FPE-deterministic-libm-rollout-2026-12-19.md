# Deterministic pure-Rust libm rollout — owner decision and implementation record

Date: 2026-12-19

Status: **OWNER-APPROVED SCOPED ROLLOUT (2026-12-19 digest decision) — IMPLEMENTATION EVIDENCE RECORDED; NOT AN ACCEPTANCE, GATE CLOSURE, OR AUTHORIZATION FOR OTHER WORK.**

Baseline: `main @ d307e71e5beb4c0c06d7d46eaed524b88180e09f` (Ferrite 2.0.1 release preparation); rebased onto `origin/main @ bfaa33532fe98bfaa1dfed89295876e195a95c0a` (PR #184 docs/evidence-only) before opening the PR. Implementation branch/worktree: `libm-rollout`.

## 1. Authority and scope

The owner approved the scoped deterministic-libm rollout on 2026-12-19 (the
2026-12-19 digest decision; no OD number was recorded in the approval, so this
record uses the dated digest identifier rather than inventing one). Approved
scope: replace the production platform f64 libm transcendental call sites in
the encoder with pure-Rust `libm` crate functions so output is deterministic
across macOS arm64 and Linux x86-64, with **zero pin movement required and no
pin re-records**.

This record is implementation evidence only. It changes no default, tolerance,
gate, test expectation, CI skip, or milestone acceptance/authorization. It
records no `BASELINES.md` entry because no governed pin was re-recorded.

## 2. Implementation

Replaced the 15 production call-site lines in seven files:

| File | Lines | Change |
|---|---|---|
| `rust/src/aac_enc/config.rs` | 791 | `ln` → `libm::log` |
| `rust/src/aac_enc/energy.rs` | 199, 407, 458 | `log2` → `libm::log2` |
| `rust/src/aac_enc/fpe/energy.rs` | 155, 241, 422 | `log2` → `libm::log2` |
| `rust/src/aac_enc/ld_float.rs` | 69, 99 | `log2` → `libm::log2`; `exp2` → `libm::exp2` |
| `rust/src/aac_enc/psy.rs` | 1855, 1878, 1892 | `log2` → `libm::log2` |
| `rust/src/aac_enc/scf.rs` | 775 | `exp2` → `libm::exp2` |
| `rust/src/aac_enc/sfb.rs` | 191, 504 | `log2` → `libm::log2`; two `atan` calls → `libm::atan` |

Unchanged as required: exact `2f64.powi` scaling (`energy.rs:437`,
`fpe/thresholds.rs`), hardware `sqrt` (`pe_f64.rs`), exact
`round`/`floor`/`ceil`/`abs`/`fract`, and test-only helpers (for example
`fpe/energy.rs:437 log2frac_f`, `ld_float.rs:270`, `quant_bench.rs`, test data
and test modules). A production-source audit found no remaining platform f64
transcendental calls in `rust/src` (test-module hits only), `rust/convert/src`,
or `gui/src-tauri/src`.

Dependency and build metadata:

- `rust/Cargo.toml`: added `libm = "0.2.16"` under `[dependencies]`.
- `rust/Cargo.lock`: added `libm 0.2.16` and the `ferrite-aac` dependency edge;
  no other package or version changed.
- `gui/src-tauri/Cargo.lock`: added the `ferrite-aac` dependency edge and the
  `libm 0.2.16` package entry; no other package changed.
- `rust/Android.bp`: added `"liblibm"` to `rustlibs`.

## 3. Licensing and dependency notices

`libm 0.2.16` declares `license = "MIT"` (its bundled `LICENSE.txt` contains
the MIT text plus Apache-2.0 contribution terms and retained third-party
copyright notices including musl/CORE-MATH). Added
`rust/THIRD-PARTY-NOTICES.md` inventorying the `ferrite-aac` production graph,
added `libm` to the linked transitive inventory in
`rust/convert/THIRD-PARTY-NOTICES.md`, and pointed `README.md` and
`rust/README.md` at the inventory. `rust/NOTICE` and `rust/LICENSE-FDK-AAC`
(and the root `NOTICE`) were not edited; all FDK-AAC license blocks and
notices are preserved verbatim. This records factual license metadata, not
legal advice or a clearance conclusion.

## 4. Documentation and governance updates

- Root `CHANGELOG.md` gains an `[Unreleased]` entry; no version change.
- Dated append-only amendments in maintained numerical/licensing docs:
  `docs/fpe/05-floating-point-translation-spec.md` §2,
  `docs/fpe/adr/0002-floating-point-representation.md` (addendum),
  `docs/fpe/08-performance-strategy.md` §6,
  `docs/fpe/10-risk-register.md` (R-18 note), and
  `docs/fpe/12-licensing-provenance.md` (addendum).
- `docs/fpe/INDEX.md` and `docs/fpe/STATUS.md` register this record with
  dated amendment/entry; historical text and prior banners are retained.

## 5. Verification (baseline `d307e71` + change)

Environment unless noted: macOS arm64 (Apple Silicon), Rust/Cargo 1.99.1.

| Gate | Result |
|---|---|
| `cargo test --locked --lib` (`ferrite-aac`) | **776 passed / 0 failed / 39 ignored** |
| `.github/scripts/run-self-contained-lib-tests.sh` | **770 passed / 0 failed / 39 ignored** (6 filtered baseline-monitor tests) |
| `.github/scripts/ci-baseline-monitor.sh` | **all 7 re-recorded baselines pass** |
| `cargo test --locked -p aac-convert` | **464 passed / 0 failed / 9 ignored** (19 test binaries) |
| `cargo test --locked --test cbr` | **8 passed / 0 failed / 1 ignored** |
| `cargo test --locked --test production_api` | **7 passed / 0 failed / 0 ignored** |
| `cargo test --locked --test alloc_budget` | **2 passed / 0 failed / 0 ignored** |
| `cargo test --locked --test stress_api` | **1 passed / 0 failed / 0 ignored** |
| `cargo test --locked --test adts_crc` | **4 passed / 0 failed / 0 ignored** |
| `cargo test --locked --doc` | **16 passed / 0 failed / 0 ignored** |
| `.github/scripts/check-ratchet.sh` | **PASS** — fmt 116 hunks/33 files (baseline 116), clippy `ferrite-aac` 80 (baseline 80), `aac-convert` 4 (baseline 4) |
| `rust/tools/check-licensing.sh` | **PASS** — 96 `rust/src` files carry the notice; converter boundary OK |
| `git diff --check` | **clean** |
| `cargo package --locked -p ferrite-aac --list` | **exit 0, 137 files** including `LICENSE-FDK-AAC`, `NOTICE`, `THIRD-PARTY-NOTICES.md` (verified with `--allow-dirty` before commit and exact clean command after commit) |
| `cargo build --locked`, `cargo build --locked --no-default-features`, `cargo check --locked --target wasm32-unknown-unknown --lib` | **PASS** |
| `.github/scripts/quality-invariants.sh --only invariants` / `--only ladder` | **PASS** — 24/24 invariants checks across 3 fixtures; VBR-1..7 ladder monotonic PASS |

## 6. Cross-platform evidence

Ran the same pinned tests on macOS arm64 and Linux x86-64 in Docker image
`rust:1.99.1` (`--platform linux/amd64`; Debian 13 glibc 2.41 under
OrbStack/Rosetta on the same Apple Silicon host — not native x86 hardware, the
same caveat as the 2026-12-18 determinism report):

- `r21b_p0b_byte_baseline_is_pinned`: all 15 printed `q_len`/`q_hash`/
  `f_len`/`f_hash` rows are **byte-identical between macOS arm64 and Linux
  x86-64 and equal the existing pins**; digest
  `R21B-EVIDENCE-DIGEST rows=4449 fnv1a64=0x4a759b85b5ff74a6` on both.
  Test passed 1/1 on each platform.
- `production_baseline`: 3/3 pass on both platforms. On Linux the test reports
  `exact hash not enforced on this target` while pinning lengths; the actual
  bytes were compared separately across platforms using
  `aac_bench_wav` on the four committed 48 kHz WAV fixtures for VBR-5 and
  VBR-6 × FPE and Q31. All `(bytes, FNV-1a 64 hash)` values match both
  between platforms and against a freshly built baseline `d307e71` tree:

| Fixture | VBR-5 FPE | VBR-5 Q31 | VBR-6 FPE | VBR-6 Q31 |
|---|---|---|---|---|
| `m7-music-stereo-48k` | 249250 / `d2b41a783477161c` | 250926 / `151e37b967d52678` | 255079 / `ad399832b4077489` | 256763 / `d6fc9d2c59cf5c36` |
| `m7-speech-clean-stereo-48k` | 123700 / `eb21fb5a4c31cc11` | 127900 / `ea3183de57cbf39f` | 125211 / `2ff1a487a8e7a623` | 129335 / `7c3e409574ebc62e` |
| `m7-speech-pauses-stereo-48k` | 121254 / `26dcccce3cc4c038` | 125818 / `e64771cc5687e56b` | 122754 / `01924fa71733504c` | 127326 / `6c087bfb228d3bbe` |
| `m8-music-eroica-stereo-48k` | 233107 / `c4fd2d4b697a46d0` | 234229 / `3c40aaae93078019` | 239990 / `ead02f03b42f33e7` | 241021 / `dcf07392921a18b7` |

No pin moved; no pin was re-recorded.

## 7. Limitations and governance notes

- No OD number, acceptance, gate closure, or authorization change is claimed.
  `docs/fpe/BASELINES.md` is untouched because there was no pin re-record.
- The 2026-12-18 study noted that M4.4 WP1 evidence says a rerun is required on
  any libm change and recommended an explicit owner decision on WP1
  re-validation scope. The supplied 2026-12-19 approval records the scoped
  rollout and zero-pin-movement requirement but states no separate WP1
  re-validation/acceptance disposition; this record therefore does not claim
  one and preserves the existing M4.4 acceptance, A1–A6, and reference-platform
  limitations unchanged.
- Linux x86-64 execution was Rosetta-emulated under Docker, not native x86-64
  hardware; native hardware verification remains out of scope of this run.
- Dependency-license documentation is factual inventory, not a legal opinion
  or clearance.

## Addendum — 2026-12-19 post-review qualification (Kimi K3.1 Pro review)

The independent Kimi K3.1 Pro review of the 2.0.2 release range returned
PASS WITH FINDINGS and GO for 2.0.2 after normal release preparation, with
the following scope qualifications recorded here without altering the
original text above:

- The determinism claim is scoped to the **encoder math path** and to
  **byte-identical output on the pinned ADTS corpus** across macOS arm64
  and Linux x86-64 (Rosetta-emulated, per §7). It is not a claim of
  universal `aac-convert`, resampled-stream, or M4A cross-platform
  determinism: converter loudness analysis and its warning paths
  (`loudness.rs`/`dither.rs` `log10` uses) and rubato resampling still use
  platform math.
- The `libm` dependency is exact-pinned (`libm = "=0.2.16"`) in the 2.0.2
  release preparation; the lockfile entry is unchanged. Broadening to
  further converter paths is a follow-up decision, not part of 2.0.2.
- M4.4 WP1 re-validation remains an explicit owner decision to be taken
  after the 2.0.2 release. No M4.4 gate is required to publish 2.0.2, and
  this addendum claims no WP1 re-validation or acceptance disposition;
  the §7 preservation of the existing M4.4 state stands.
