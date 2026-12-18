# Platform determinism — root-cause study (P2 item A)

Date: 2026-12-18
Worktree: `/private/var/folders/6h/83xm7ljx4sz5njxdhkjsq53h0000gn/T/opencode/p2p3/p2-investigate`, branch `p2-investigate`, study baseline `5e94245` (the only repo commit on the branch, `8e60484`, is release hygiene/docs and does not touch encoder code or pins). **No FPE production code, pins, tolerances or governance records were modified by this study.**

Report-only. Scratch material and raw logs are under `/private/var/folders/6h/83xm7ljx4sz5njxdhkjsq53h0000gn/T/opencode/p2p3/scratch-a/` and `/private/.../scratch-b/` (outside the worktree).

---

## 1. Summary

1. **Concrete platform math-library dependence exists in the code, in the predicted place.** Both encode engines call platform `libm` f64 transcendentals: `f64::log2` (11 production call-site lines), `f64::exp2` (2), `f64::ln` (1) and `f64::atan` (1, in `SfbConfig::new` bark metadata). On this host, macOS arm64 and Docker Linux x86-64 (Debian 13, glibc 2.41) produced different f64 bits for random `log2`, `ln`, `exp2` and FPE-style `log2(v/2^31)/64` inputs (apparent 1-ULP-class differences).
2. **The review's specific evidence — “11 of 15 stream hashes differ between macOS arm64 and Linux” — does not hold as a same-commit platform comparison.** At both current HEAD (`5e94245`) and the OD-36/OD-37 commit (`e67641b`), macOS arm64 and Linux x86-64 produced **byte-identical** `q_len`/`q_hash`/`f_len`/`f_hash` rows on all 15 `r21b_p0b` materials (381 frames, both engines) and the same 4,449-row canonical digest `0x4a75_9b85_b5ff_74a6`. The eleven moved hashes in OD-37 are the P2.4 float-TNS **code change** (identical on both platforms), compared against Linux literals recorded at the earlier OD-35 commit (`50cf462`, pre-P2.4) that OD-36 left as placeholders pending macOS. OD-37 §5's wording and review finding P2 conflate that code movement with platform divergence.
3. **Not implicated:** FMA contraction (`mul_add` absent from production; no fast-math or target flags), SIMD (NEON/AVX2/scalar kernels are integer and match; reviewer probe and project tests agree), f32 MDCT/front-end (same bytes cross-platform), exact power-of-two `2f64.powi` scaling (`fpe/thresholds.rs`, 6 sites; exact for reachable exponents) and hardware `sqrt` (`pe_f64.rs`, 2 sites; IEEE correctly rounded). `round`/`floor`/`ceil`/`abs` are exact.
4. **Residual risk is real but not demonstrated on tested material.** A 1-ULP libm difference can in principle cross a decision or rounding boundary on a different input; since exact hashes are only asserted on macOS arm64, Linux CI would not catch such a drift today (Linux prints hashes and checks lengths only).
5. **Cheap prototype:** in a scratch copy only, replacing production libm transcendental calls with the pure-Rust `libm = "0.2"` crate made the 15 `r21b_p0b` stream hashes identical between macOS arm64 and Linux x86-64 and **identical to the current pinned values** (zero movement on those pins), and `production_baseline` passed 3/3 on macOS with its exact hash assertions unchanged. This is a promising deterministic-math option, not a landed or fully validated change.

---

## 2. Evidence inspected

Project records (authoritative context):

- `docs/fpe/05-floating-point-translation-spec.md` §2 (no correct-rounding/1-ULP claim for `log2`; measured cross-platform envelope), §1.4/§6.8 (Ld conventions).
- `docs/fpe/adr/0002-floating-point-representation.md` (f64 value arithmetic, no FMA contraction, ARM64 reference target, log2 accuracy implementation-defined).
- `docs/fpe/08-performance-strategy.md` §6 (determinism controls; `log2` not claimed bit-identical across platforms).
- `docs/fpe/10-risk-register.md` R-18 (cross-arch numerical difference), `docs/fpe/assessment/a5-n2-owner-decision.md` (N-2 legacy macOS evidence partial; Linux x86-64 leg open; no general cross-platform equivalence claim), `docs/fpe/assessment/M4.4-WP1-evidence-reconciliation.md` (reference-platform-only validity; “rerun required on any toolchain/platform/libm change”; A5/A6 libm ≤1-ULP assumptions).
- `docs/fpe/assessment/Phase2-OD36-float-tns-pin-rerecord-2026-12-14.md`, `Phase2-OD37-macos-aarch64-canonical-pin-record-2026-12-15.md`, `rust/src/aac_enc/fpe/tests/is_ms.rs` (macOS-gated `f_hash`/digest pins; OD-35/36/37 provenance comments).
- `docs/ferrite-critical-review-2026-12-17.md` P2 “Platform-dependent output” and its raw source in the private workbench `whepper/ferrite-fpe-workbench` under `artifacts/ferrite-critical-review-2026-12-17/` (`arch-report.md`, `arch/arm64_libm.txt`, `arch/x86_libm.txt`, `arch/arm64_hash*.txt`, `arch/x86_hash*.txt`).

Direct measurements run for this study:

- Rust 1.99.1 on both sides.
- Host: macOS 27.0.x, `arm64` (Apple Silicon).
- Linux: Docker image `rust:1.99.1` (`--platform linux/amd64`, OrbStack/Rosetta on the same Apple Silicon host), Debian GNU/Linux 13 (trixie), glibc 2.41, `x86_64`, no AVX2 flag (scalar quantizer fallback; NEON on macOS arm64). **Caveat:** Linux x86-64 was Rosetta-emulated, not native x86 hardware; libm code is x86-64 Debian glibc, and floating-point results matched the project's recorded macOS/OD-37 values closely enough to settle the OD-37 question, but this is not a native-hardware benchmark.

Exact logs/artifacts in `scratch-a/`:

- `libm_probe.rs`, `libm-probe-macos-arm64.txt`, `libm-probe-linux-x86_64.txt`
- `host-macos-r21b.log`, `docker-linux-amd64-r21b.log`
- `e676-host.log`, `e676-docker.log`
- `proto-host.log`, `proto-docker.log`, `proto-production-baseline-host.log`
- Workbench copies: `workbench/arch-report.md`, `workbench/arch_arm64_libm.txt`, `workbench/arch_x86_libm.txt`, `workbench/arch_arm64_hash*.txt`, `workbench/arch_x86_hash*.txt`

---

## 3. Root-cause source map (current HEAD `5e94245`)

Production code (test modules and `#[cfg(test)]` helpers excluded) calls platform f64 math at:

| File / line | Expression | Role / engine | Notes |
|---|---|---|---|
| `rust/src/aac_enc/fpe/energy.rs:155` | `peak.log2()` | `peak_exponent` → `mdct_scale` (FPE) | `ceil(log2(peak))`; exact powers of two exact; non-power-of-two peak could in principle cross an integer `ceil` only within ~1 ULP of a power of two. |
| `fpe/energy.rs:241` | `e_f.log2() / 64.0` | `ld_of_fraction` (FPE rescale/TNS energy Ld) | Continuous f64 Ld consumed down the FPE lane. |
| `fpe/energy.rs:422` | `v.log2() / 64.0` | `calc_ms_energies_f_into` M/S Ld closure (FPE) | Production; `log2frac_f` at `:437` is `#[cfg(test)]`. |
| `fpe/output.rs` → `sfb.rs:191` | `value.log2() / 64.0` | `ld_data` via `regroup_ld_f_into` (FPE short-block regroup) | |
| `rust/src/aac_enc/ld_float.rs:69` | `x.log2() / 64.0` | `ld_f` (f64 S1 PE/S2/S4 primitives) | Wired on the FPE arm by P2.5a-4b (OD-39); consumed by `pe_f64.rs` and `threshold_vbr_f64.rs`. |
| `ld_float.rs:99` | `(64.0 * ld).exp2()` | `inv_ld_f` (f64 S1/S2/S4 primitives) | Consumed by `pe_f64.rs` weighting and `threshold_vbr_f64.rs` (`calc_thresh_exp_f64_into`, `inv_ld_lane`, etc.). |
| `rust/src/aac_enc/scf.rs:775` | `(k as f64).exp2()` | `ScfLd for f64::inv_ld_shr` (S4 SCF-Ld, FPE) | |
| `rust/src/aac_enc/energy.rs:199,407,458` | `(... as f64 / 2^31).log2() / 64.0` | Q31 float-Ld helper lanes (Q31 reference engine) | Q31 values later pass through f64→i32 rounding (`q31_of_ld_f`), which absorbed 1-ULP differences in practice. |
| `rust/src/aac_enc/psy.rs:1855,1878,1892` | `(... as f64 / 2^31).log2() / 64.0` | `grouped_ld*` (Q31 engine) | Same rounding absorption in practice. |
| `rust/src/aac_enc/config.rs:791` | `(nominal / target).ln().abs()` | `BitrateMode::psy_profile` CBR→VBR profile-selection score | Production CBR configuration path; affects profile mapping comparisons only. |
| `rust/src/aac_enc/sfb.rs:500,504` | `13.3 * x2.atan() + 3.5 * x1.atan().powi(2)` | `bark_of_line` in `SfbConfig::new` | `bark` vector is built at construction but its only accessor `bark()` is `#[allow(dead_code)]`; no encode-decision consumer was found, so output-neutral metadata, but still a libm call during encoder construction. |
| `fpe/thresholds.rs` 6 sites (`246, 325, 328, 496, 507, 508`) | `2f64.powi(...)` | Exact power-of-two scale alignment (FPE) | Base 2.0 with small integer exponents: results are exact normal powers of two; docs assert bit-exactness. Left unchanged in the prototype; not a demonstrated difference source. |
| `pe_f64.rs:188,220` | `x.abs().sqrt()` | Form-factor sum (FPE) | Hardware IEEE `sqrt` (correctly rounded on SSE2/NEON); left unchanged in the prototype. |

Exact operations (`round`, `floor`, `ceil`, `abs`, `fract`) are not libm-accuracy issues. Test-only calls (e.g. `powf` in `stream_driver.rs` phase1 tests, `bark_of_line` test use, `wp_a.rs` diagnostics) do not feed production output.

Not implicated by code inspection or measurements:

- **FMA contraction:** no `mul_add` in production; Rust does not contract plain `*`/`+`; no `RUSTFLAGS`/`target-cpu`/`fast-math` flags (`rust/.cargo/config.toml` has aliases only); no `build.rs` (reviewer verified; workflow files contain no compiler-flag overrides).
- **SIMD:** `quant_neon`/`quant_avx2`/`intensity_neon`/`intensity_avx2` are integer kernels with scalar fallbacks. The reviewer probe found arm64 NEON vs x86-64 scalar identical across all 60 probed streams (14,160 frames, both engines, VBR/CBR/mono/44.1 kHz); our same-commit comparisons also matched across arm64 NEON and x86-64 scalar.
- **f32 MDCT/front-end:** fixed-order f32, no reassociation; identical stream bytes cross-platform.
- **`f64::log2` of exact powers of two / Q31-rounded Ld:** exact values agree; in our 200,000-sample Q31 fraction corpus, the `q31_of_ld` rounding hash was identical between macOS arm64 and Linux x86-64 despite differing raw `log2` bits.

The declared policy in `docs/fpe/05` §2 and `docs/fpe/adr/0002` already says no correct-rounding/1-ULP claim is made for `log2`; `08` §6 notes `log2` is not claimed bit-identical across platforms. So the code-level root cause is *known and documented*, not an accidental use of an unexpected API.

---

## 4. Measurements

### 4.1 Platform libm actually differs on random inputs

- **Reviewer workbench probe** (`arch-report.md` A2; `arch/arm64_libm.txt`, `arch/x86_libm.txt`): on one macOS host, arm64 and x86-64-under-Rosetta libm slices differed by 1 ULP for `log2` on 76/200,000 inputs, `ln` on 1, and `10^x` on 273; FNV hashes of corpus `ld=log2(v/2^31)/64`, `ln(v/2^31)`, `10^dB`, `sin`/`cos`/`tan`/`asin`/`acos` differed between the slices, while `exp2(64*ld)` and `exp2(ld/64)` hashes matched in that probe. None of the 76 `log2` cases changed the Q31-rounded Ld value. The same probe found all 22 `hash` + 40 `hashlong` stream rows identical across arm64 NEON and x86-64 scalar.
- **Our probe** (`scratch-a/libm_probe.rs`, Rust 1.99.1 both sides; 200,000 deterministic positive-normal inputs and 200,000 positive i32 fraction inputs): macOS arm64 vs Docker Debian 13 glibc 2.41 x86-64:

| Hash (FNV-1a 64 of f64 output bits) | macOS arm64 | Linux x86-64 glibc 2.41 | Same? |
|---|---|---|---|
| `log2` over 200k fixed inputs | `0xc733afbb7e1f1b4a` | `0x503ffe47bb0e323f` | no |
| `ln` over 200k fixed inputs | `0x90a83a8061aee614` | `0x66df709ba678a4fd` | no |
| `exp2(non-integer)` over 200k fixed inputs | `0xf784707eaf413e5c` | `0xfe1a35e273d294ed` | no |
| corpus `ld = log2(v/2^31)/64` | `0x994a0c0dc1d6746f` | `0x1af04e9cbfbe75aa` | no |
| corpus `exp2(64*ld)` | `0x3bddbd9967072157` | `0x7ab015d4b92b4b35` | no |
| corpus `q31_of_ld` (`round(ld*2^31)`) | `0xf5b29c062ded5bd9` | `0xf5b29c062ded5bd9` | **yes** |
| `log2(3)`, `log2(7)`, `log2(1024)`, `ln(10)`, `exp2(0.5)` | same | same | yes |

This confirms real platform libm differences (1-ULP-class) between macOS arm64 and Linux x86-64 glibc on random inputs, while exact/simple values agree and Q31 Ld rounding absorbed all sampled differences.

### 4.2 Same-commit encode byte comparison

**Current HEAD `5e94245`** — `cargo test --locked --lib r21b_p0b_byte_baseline_is_pinned -- --nocapture` on host macOS arm64 and in Docker Linux x86-64:

- All 15 `r21b_p0b` materials: **identical** `q_len`, `q_hash`, `f_len`, `f_hash` between macOS arm64 and Linux x86-64 (381 frames, both Q31 and FPE lanes).
- Identical canonical evidence digest: `R21B-EVIDENCE-DIGEST rows=4449 fnv1a64=0x4a759b85b5ff74a6` on both; both tests passed (macOS asserts the digest; Linux prints it).
- `production_baseline` passed 3/3 on both platforms (macOS asserts exact hashes; Linux checks lengths only and prints “exact hash not enforced on this target” for each row, so that test is not a Linux exact-byte assertion).

**OD-36/OD-37 commit `e67641b`** (source exported with `git archive`; no worktree change) — same test on host and Docker:

- All 15 printed `q_len`/`q_hash`/`f_len`/`f_hash` rows are **identical** between macOS arm64 and Linux x86-64 and match the OD-37-recorded macOS literals in `is_ms.rs` (e.g. `sine-stereo` `f_len=3209 f_hash=0x2ad1d9f8abf8f956`, `probe-outphase-48k` `f_len=719 f_hash=0x0f1d75f4c3b1fe50`, `silence-stereo` unchanged).
- Host test reported `FAILED` because at `e67641b` the macOS-gated literals were intentionally left at the pre-P2.4 OD-35 values (the “pending on macOS” note); the *printed rows* are identical to Linux and to OD-37's recorded values. Docker test passed because hashes are not enforced there.
- **Interpretation:** OD-37 §5 compared macOS values at `e67641b` against the OD-35 literals carried in `is_ms.rs` from Linux at `50cf462` (pre-P2.4). Those eleven literals changed because P2.4's float TNS moved them on **both** platforms, not because macOS and Linux differ. The review's “11 of 15 hashes differ between macOS arm64 and Linux” is therefore a misreading of OD-37's pending-placeholder comparison. A same-commit Linux-vs-macOS measurement shows zero differing streams on this corpus (and the reviewer's own macOS arm64-vs-x86-64 probe found zero differing streams at `03988db`).

### 4.3 Pin enforcement today

Exact-hash assertions are gated on `cfg!(all(target_os = "macos", target_arch = "aarch64"))`:

- `rust/src/aac_enc/fpe/tests/is_ms.rs` (f_hash/digest as listed above, ~lines 4394, 4430, 4594, 4717)
- `rust/src/aac_enc/production_baseline.rs` (lines ~235, 279, 429)
- `rust/src/aac_enc/stream_driver.rs` (`enforce_hash` ~line 10328)
- `rust/src/aac_enc/fpe/tests/m4_2_advance_mirror.rs` (~618, 666)
- `rust/tests/cbr.rs` (~702, 1135, 1163)

On Linux these tests check lengths/frame counts (and print hashes) but do not fail on a hash change. CI's `reference-platform-baselines` job runs the exact-hash suite on `macos-15` arm64. Thus a future cross-platform divergence would not be caught unless it changed byte lengths.

---

## 5. Options, consequences, effort/risk

| Option | What changes | Consequences / pins / approval | Effort | Risk | Assessment |
|---|---|---|---|---|---|
| **O1. Keep as-is, document** | No code/pin change; optionally correct the misleading OD-37/review wording via owner/FPE record | No output or pin change. Residual libm sensitivity remains unguarded on Linux. | S | Low | Correct baseline but does not add cross-platform assurance. |
| **O2. Per-platform pins (add Linux x86-64 exact hashes; assert them in Linux CI)** | Test-only/CI/docs: record Linux hashes for `r21b_p0b`, `production_baseline`, `cbr` etc. and run hash assertions there (or enforce both platforms with separate constants). Existing macOS pins unchanged; outputs unchanged. | New Linux pin literals + docs noting platform-specific hashes; likely an owner/FPE governance note since pin records are governed, but no numeric movement. Catches real future divergence on Linux; does not make bytes portable between platforms. | S (under a day) | Low (test/docs churn; Linux hashes currently same as macOS so can be recorded directly, but must re-run on native x86 CI) | **Immediate low-risk complement.** Also correct OD-37 §5 wording in FPE record when owner approves. |
| **O3. Deterministic math (own fixed kernels or pure-Rust crate)** | Replace the 15 production libm transcendental call-site lines (7 files: `config.rs`, `energy.rs`, `fpe/energy.rs`, `ld_float.rs`, `psy.rs`, `scf.rs`, `sfb.rs`) with deterministic f64 `log2`/`exp2`/`ln`/`atan` (fixed operation order, no FMA; optionally replace exact `2f64.powi` with bit construction later). Prototype using `libm = "0.2"` in scratch copy only. | **Prototype result:** all 15 `r21b_p0b` stream hashes (FPE + Q31) and 4,449-row digest identical to current pins on macOS arm64 **and** Linux x86-64; `production_baseline` 3/3 passed on macOS with exact hashes unchanged. Full pin suite (`aac-convert` goldens, `cbr`, `alloc_budget`, examples, all FPE pins) still must be run. In principle outputs/pins can move if any input sits on a rounding/decision boundary → if any pin moves: new OD + pin re-record + `BASELINES.md` entry + tests/docs. Even with zero movement, this changes the libm implementation identity: M4.4 WP1 evidence explicitly says **“rerun required on any toolchain/platform/libm change”** and relies on A5/A6 libm ≤1-ULP assumptions, and `05` §2 declares the measured accuracy envelope; **owner/FPE approval and a decision on M4.4 evidence re-validation/scope are required.** If adding a crate: first runtime encode-path dependency (licensing/NOTICE review). Own kernels avoid dependency but need documented accuracy/range proof and tests. | S–M (1–3 days incl. validation; prototype took minutes) | Medium (numerical proof/coverage, governance/evidence validity, dependency decision) | **Recommended medium-term if byte-reproducible cross-platform output is a requirement.** Prototype suggests low pin churn, but FPE approval is the gate. |
| **O4. Move canonical/reference platform to Linux x86-64 (or add native x86 reference)** | Change which platform asserts exact pins; update CI/reference docs. | M4.4 acceptance and many pins are explicitly reference-platform-only `aarch64-apple-darwin`; moving reference invalidates/re-scopes accepted records and FPE evidence; outputs unchanged on each platform but cross-platform difference remains. Owner decision required; large documentation/governance churn. | S–M | Medium–high governance churn | Not recommended now; O2 gives Linux coverage without invalidating macOS reference records. |
| **O5. Rely on Q31 for reproducibility** | Document Q31 as byte-reproducible engine | Q31 also calls `f64::log2` in `energy.rs`/`psy.rs`/`sfb.rs` seams and `ln` in CBR mapping, so it is not strictly libm-free either; current corpus matches cross-platform but no stronger guarantee. | S | Low–medium | Not a substitute for O2/O3. |

Other notes for option costs: project convention requires old pin values retained verbatim in dated comments, governance registration (`INDEX.md`/`STATUS.md`/`BASELINES.md` for pin movements), and licensing checks with no header rewrites. Any production math change is an FPE-affecting change and must not be made under this P2 hygiene task.

---

## 6. Recommendation

1. **Correct the premise in governance, not silently:** ask the owner/FPE record to fix OD-37 §5's “11 moved f_hash differ from Linux literals” description (they are P2.4 code movement relative to pre-P2.4 OD-35 placeholders; same-commit macOS vs Linux is identical) and update the critical-review P2 wording accordingly. This report makes no FPE doc edit.
2. **Short term (safe, no output change):** implement **O2** — add Linux x86-64 exact-hash assertions/pins on the self-contained suite (and `production_baseline`/`cbr` where macOS-only today), so both validated platforms enforce their exact bytes. Because current Linux hashes equal macOS hashes on the tested corpora, record them on native x86 CI; keep existing macOS literals untouched.
3. **Medium term (only if reproducible bytes across platforms is a requirement):** pursue **O3** under a new bounded FPE owner decision: deterministic pure-Rust `log2`/`exp2`/`ln`/`atan` (own validated kernels preferred, or pinned pure-Rust `libm` crate if adding a dependency is acceptable), with a full pinned-suite + cross-platform comparison, explicit decision on M4.4 WP1 evidence re-validation/scope, and pin re-records only if actually moved. The scratch prototype indicates this preserves all tested r21b and `production_baseline` pins while giving bit-identical output across macOS arm64 and Linux x86-64; that must be confirmed on the full suite and native hardware.
4. Do **not** move the canonical reference to Linux or rewrite history/records.

**Owner/FPE approval needed:** any production math change (O3) and any governance record correction; O2's new Linux pin records should be acknowledged under the existing pin-record process. No blockers prevented this study; the only limitation is that Linux x86-64 was emulated via Rosetta/OrbStack, not native x86 hardware.

---

## 7. Prototype detail (scratch only)

- Scratch copy: `/private/var/folders/6h/83xm7ljx4sz5njxdhkjsq53h0000gn/T/opencode/p2p3/scratch-a/rust-libm-proto/` (copy of `rust/` at `5e94245`; worktree untouched).
- Added `libm = "0.2"` to `[dependencies]` in the scratch `Cargo.toml`; replaced production expressions in `config.rs`, `energy.rs`, `fpe/energy.rs`, `ld_float.rs`, `psy.rs`, `scf.rs`, `sfb.rs` (`log2`→`libm::log2`, `exp2`→`libm::exp2`, `ln`→`libm::log`, `atan`→`libm::atan`). Exact `powi`, hardware `sqrt`, round/floor/ceil/abs left unchanged.
- Results:
  - macOS arm64 host: `r21b_p0b_byte_baseline_is_pinned` passed; all 15 rows equal current pins (`f_len`/`f_hash`/`q_len`/`q_hash`); digest `0x4a759b85b5ff74a6`; `production_baseline` 3/3 passed with exact hash assertions.
  - Linux x86-64 Docker/glibc 2.41: `r21b_p0b_byte_baseline_is_pinned` passed; all 15 rows and digest equal macOS output and current pins.
- Not executed in prototype: full `ferrite-aac` suite, `aac-convert` suite/goldens, `cbr` integration pins, native x86 hardware, dependency-license/NOTICE review for `libm` crate, or M4.4 evidence re-run. Those are required before landing O3.
