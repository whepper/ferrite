# M8 full differential validation — bounded report (2026-12-03)

**Status:** IMPLEMENTATION EVIDENCE (bounded) — NOT ACCEPTANCE, NOT GATE CLOSURE. OD-21 granted for the bounded M8 scope. C↔FPE Tier-B (G1/G2) is **BLOCKED**, not passed.

**Baseline:** `origin/main @ f77aa95` (M7.4 merged). Reference platform `aarch64-apple-darwin`, Rust/Cargo 1.99.1.

## 1. Gate status on the recorded evidence

| Gate | Status | Evidence |
|---|---|---|
| G1/G2 C↔FPE Tier-B | **BLOCKED** | requires the pinned C checkout + oracle dumps + decoder; no committed oracle dumps in this tree; `07` §7: no pass is claimed without the reference |
| G3 no regression | **PASS (Tier-A / production-baseline subset only)** | `production_baseline` 2/2 byte-identical; focused 400/7/10; Tier-A 780/0/12. The formal G3 also requires the 15 Tier-B tests (BLOCKED) and a full `cargo package` run (not recorded); those clauses are **not** claimed. |
| G4 numerical safety | **PASS (kernel-level property subset only)** | new `m8_numerical_safety.rs` 3/3: random + edge spectra through the float energy/MS/threshold kernels — finite energies/Ld, non-negative stored values, no boundary panic. The formal corpus/edge-fixture invariant is covered by the existing corpus audit, not re-executed here. |
| G5 decoder | **PASS (CI, cited)** | `Independent AAC decode validation` job passes on PR #44 (see the PR check board); the workflow is `.github/workflows/ci.yml`. |
| G6 performance | **NOT RUN** | M9 (OD-10 objective metrics already recorded at the pre-M7 baseline) |
| G7 licensing | **PASS** | `check-licensing.sh` + `git diff --check` clean |
| G8 review | **PARTIAL** | [independent AI model review](M8-independent-review-2026-12-03.md) registered; it is an AI review, not human/organizational approval |
| G9 default unchanged | **SUPERSEDED** | OD-12 promoted FPE to the production default; Q31 remains the selectable numerical reference |

## 2. Delivered

- `fpe/tests/m8_numerical_safety.rs` (3 tests): deterministic LCG property test over random and edge spectra (zeros, ±1, alternating, true subnormal, single-line) through `rescale_band_energy_into`, `tns_recompute_energy_into`, `calc_ms_energies_f`, and the threshold chain (`clip_cap_f`, `spreading_max_f`, `apply_pcm_floor_f`, `FpePreEchoState`); asserts finite/non-negative outputs, non-vacuity (positive/resolved energy, mid/side, spread propagation, pre-echo change), and no panic.
- **H-1 remediation (OD-22):** a test-only MS-lane dispatch counter asserted by the differential harness, so a Q31 call-site revert fails.
- This report recording the gate status and the Tier-B BLOCKED status.
- [Independent AI model review](M8-independent-review-2026-12-03.md) and the [OD-22 remediation decision](M8-OD22-review-remediation-decision-2026-12-03.md).

## 3. Validation

| Gate | Result |
|---|---|
| New M8 suite | **3/3 pass** |
| Focused `cargo test --lib fpe::` | **400 / 7 / 10** — the same 7 pre-existing red tests |
| Tier-A (ci.yml 22-skip invocation) | **780 / 0 / 12** (22 filtered) |
| R2.2 monitor | **7/7 classified, exit 0** |
| `production_baseline` | **2/2 byte-identical** |
| Licensing / `git diff --check` | clean |

## 4. Boundary

No production arithmetic, Q31 kernel, representation, tolerance, pin, CI, or monitor change. G1/G2 is not claimed. The independent review is an AI model review, not human/organizational approval, not perceptual evidence, and not acceptance. M9 (performance/final audit) and the OD-11 listening trials remain outstanding.
