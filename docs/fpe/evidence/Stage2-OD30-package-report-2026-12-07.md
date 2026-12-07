# Stage 2 OD-30 — combined package report: C1 non-FDK decoder coverage, C2 end-to-end performance baseline, D robustness survey

**Date:** 2026-12-07
**Lifecycle:** **IMPLEMENTED UNDER OD-30 (GRANTED 7 DECEMBER 2026) — MEASUREMENT AND SURVEY ONLY. NOT ACCEPTANCE; NO PERCEPTUAL, UNIVERSAL-INTEROPERABILITY, OR OPTIMIZATION CLAIM; NO PRODUCTION FIX MADE OR AUTHORIZED.**
**Authorization:** [OD-30 request §6 grant](../assessment/Stage2-OD30-post-deferral-work-package-request-2026-12-07.md) (owner: "Let's start on the sub-items.").
**Baseline:** `main @ 66363f2` (PR #69 merge); implementation branch `feat/stage2-od30-package` (first commit records the grant). No production code changed: the only code additions are test-gated (`rust/src/aac_enc/wp_a.rs`) measurement helpers.
**Machine caveat:** all runs in this report executed on the session's sandbox VM (Linux x86-64, gcc 14 toolchain). Timing and decode results are platform-specific statements about this environment and this protocol; they are not universal results.

## 1. C1 — Non-FDK decoder coverage (resolves the D3 (b) marking by evidence)

### 1.1 Provisioning (provenance recorded)

- **Non-FDK decoder:** FFmpeg built from source at pinned commit `fb33681dffb002e930b2c2d229cd1679799f5708` (`git.ffmpeg.org/ffmpeg.git`, full clone at that SHA). Configure: `--disable-everything --disable-doc --disable-programs --enable-ffmpeg --enable-protocol=file --enable-demuxer=aac --enable-decoder=aac --enable-decoder=aac_fixed --disable-autodetect --enable-encoder=pcm_s16le --enable-muxer=wav --enable-filter=aformat --enable-filter=aresample --disable-x86asm`. Binary: `ffmpeg version git-2026-12-07-fb33681`, built with gcc 14 (Debian 14.2.0-19); SHA-256 prefix `d0d568a563157ad6`. **No FDK component is present**: `--disable-autodetect` plus the explicit enable list admits only the native `aac`/`aac_fixed` decoders; `libfdk-aac` was never configured, satisfying the request's prohibition.
- **FDK-lineage comparator:** the pinned-reference `aac-dec` (commit `f14ad40a…`, worktree identity check exit 0, Release build; SHA-256 prefix `725dc48b`), per the M5.a discipline (exit 0 **and** empty stderr; the chunk-walking WAV parser was added because FFmpeg emits LIST chunks and the FDK binary a plain header).
- Invocation contract for both: exit 0 and empty stderr required; structural WAV validation (channels, rate, 16-bit, non-empty). Loud `WP_A_SKIP` when either env (`FFMPEG_BIN`, `AAC_DEC_BIN`) is absent.

### 1.2 Results (all eight fixtures, FPE VBR-5, `cargo test … wp_a_c1 -- --nocapture`, 1 passed)

| Fixture | Units | FDK: n / lag / RMS-vs-src | FFmpeg: n / lag / RMS-vs-src | Cross-decoder RMS |
|---|---|---|---|---|
| click-mono | 25 | 23856 / 1600 / 91.405 | 25600 / 1600 / 88.189 | 0.367 |
| onset-stereo | 49 | 48432 / 1600 / 5.747 | 50176 / 1600 / 8.039 | 0.290 |
| sine-stereo-44100 | 45 | 44395 / 2041 / 8.756 | 46080 / 1600 / 40.825 | 12.652 |
| onset-mono-44100 | 45 | 44395 / 1600 / 6.992 | 46080 / 1600 / 40.049 | 0.305 |
| music-stereo | 471 | 480560 / 1600 / 51.370 | 482304 / 1600 / 51.371 | 0.284 |
| speech-clean-stereo | 471 | 480560 / 1600 / 13.693 | 482304 / 1600 / 13.679 | 0.173 |
| speech-pauses-stereo | 471 | 480560 / 1600 / 16.782 | 482304 / 1600 / 16.771 | 0.179 |
| music-eroica-stereo | 471 | 480560 / 1600 / 127.013 | 482304 / 1600 / 126.954 | 0.321 |

Reading (per stream, under this protocol):

- **Every Ferrite-generated stream decoded cleanly in both decoders** — the first non-FDK-lineage acceptance of generated streams in this project. The D3 (b) "requirement unmet" marking is superseded **by this evidence on these eight streams, under this pinned protocol**; it remains a per-stream statement, **not a universal interoperability claim**.
- Cross-decoder agreement on 48 kHz material is tight (0.17–0.37 RMS in the i16 domain). The FFmpeg decode length is consistently 1600–1744 samples longer (FFmpeg does not apply the FDK trim policy), a decoder framing difference, not an encoder defect.
- **The 44.1 kHz pair needs one honest caution:** `sine-stereo-44100` shows an elevated cross-RMS (12.65) with a 441-sample lag discrepancy — 441 is exactly ten periods of the fixture's pure tone, so the integer-lag alignment is ambiguous on a periodic signal; this figure is unreliable as evidence. `onset-mono-44100` (same rate, non-periodic) shows normal agreement (0.305), so 44.1 kHz handling agrees between decoders. The FFmpeg-vs-source RMS on the two 44.1 kHz items is dominated by the untrimmed tail entering the alignment statistic — a measurement artifact of the untrimmed decode, recorded as such.
- Structural acceptance everywhere: both decoders agreed on channel count; rates matched the sources; all decodes non-empty.

## 2. C2 — End-to-end performance baseline (profile first; no optimization)

Run: `AAC_WAV_INTERLEAVE=1 AAC_WAV_REPS=30 AAC_WAV_WARMUP=2` (OD-25 G6 discipline: balanced arm order, no optional stopping), VBR-6 and VBR-5, `--release --locked`, on the five committed fixtures (the R2.2 four plus `m7-music-stereo-48k-x4`). Q31 arm asserted its committed pins; FPE arm ran pin-skipped per the example's contract. Rows: `WAVBENCH_PAIR name rep fpe_first fpe_ns q31_ns fpe_alloc_calls q31_alloc_calls`.

### 2.1 Distribution (FPE relative to Q31, % of Q31 time; negative = FPE faster)

| Fixture | VBR-6 median | mean | min…max | FPE-slower pairs | VBR-5 median | mean | min…max | FPE-slower |
|---|---|---|---|---|---|---|---|---|
| m7-music-stereo-48k | −0.185 | +2.133 | −6.3…+60.8 | 14/30 | −0.782 | −1.150 | −17.2…+6.7 | 11/30 |
| m7-music-stereo-48k-x4 | −1.244 | −1.043 | −14.7…+10.6 | 12/30 | −1.012 | −0.537 | −8.6…+9.0 | 11/30 |
| m7-speech-clean-stereo-48k | −1.059 | −0.450 | −20.2…+42.2 | 9/30 | −1.230 | +1.079 | −27.4…+53.5 | 11/30 |
| m7-speech-pauses-stereo-48k | −0.973 | +0.397 | −8.1…+29.2 | 9/30 | −1.147 | −1.142 | −8.8…+8.1 | 10/30 |
| m8-music-eroica-stereo-48k | −0.193 | −0.001 | −10.1…+20.7 | 11/30 | −0.858 | +0.570 | −4.8…+29.9 | 11/30 |
| **Aggregate (n=150)** | **−0.851** | +0.207 | −20.2…+60.8 | 55/150 | **−0.953** | −0.236 | −27.4…+53.5 | 54/150 |

Allocation: FPE makes +0.2…+0.36 % more allocator calls per encode (medians), consistent with the M9/OD-24 coarse allocation audit.

### 2.2 Reading (platform-specific)

- **On this platform, end-to-end FPE vs Q31 is a statistical tie with a small FPE-favourable median** (−0.85 % VBR-6, −0.95 % VBR-5). This is **not** a contradiction of OD-10's +1.60 % (Apple M5, different protocol/machine): timing is platform-specific, and both statements stand on their own recorded protocols. Neither number is a target.
- The per-pair spread is large (±tens of percent) — scheduler noise on a shared VM dominates the tails; the medians and the near-even sign counts (55/150 and 54/150 FPE-slower) are the robust summary. Any future optimization claim must use medians with uncertainty on a quieter machine, never per-pair extremes.
- **Hotspot attribution (coarse, honest limitation):** no profiler (`perf`/`valgrind`) exists in this environment, so per-stage attribution was **not** performed; the OD-30 request said "where profiled". What the data does establish: encode time is **per-frame dominated and linear in duration** — the 4×-duration fixture scales 4.00–4.05× in both arms and both modes (median music 103.0 ms → 415.3 ms FPE, 103.6 → 420.0 ms Q31 at VBR-6), so fixed setup cost is negligible and any future hotspot hunt can concentrate on per-frame stage costs. The allocation delta (+0.2–0.36 %) is too small to attribute the timing difference. **Per-stage profiling on a profiling-capable machine remains the open follow-up** for any optimization work.

## 3. D — Robustness survey (findings register, docs-only)

Scope surveyed: the public encoder API (`rust/src/aac_enc/encoder.rs`, `config.rs`, `pcm.rs`, `frame.rs`) and the `aac-convert` application surfaces. Method: enumeration of non-`#[cfg(test)]` panic sites (`panic!`/`unwrap`/`expect`) plus the typed-error enums' documented semantics. **No fix was made or is authorized by OD-30.**

| ID | Class | Finding | Severity | Recommended follow-up shape |
|---|---|---|---|---|
| D-1 | Typed-error discipline (strong) | The encoder API carries typed errors end-to-end: `ConfigError`, `EncodeError` (`UnsupportedConfiguration`, `Config`, `UnalignedInput` with documented retryability, …), `FeederError` (unaligned/`AlreadyFinished` lifecycle), `QcError`; lifecycle exactly-once `finish` enforcement exists. | None (positive finding) | None |
| D-2 | Loud unreachable-path panic (by design) | `rate.rs:510` `init_bits2pe_factor: ELD table path not ported (unreachable at LC)` and a small number of similar proof-helper `expect`s (tns, bitenc) on structurally unreachable branches. | Low | Keep: panic-as-loud-finding matches the repo discipline. Optionally document the invariant next to each in a docs-only pass. |
| D-3 | Validated-invariant `expect` on production paths (`aac-convert`) | e.g. `m4a.rs:89` `NonZeroU32::new(properties.sample_rate).expect("validated sample rate is nonzero")` — sound while the upstream validation holds, a panic if the invariant ever breaks. ~a dozen similar sites across `convert/src/*` (each needs per-site verification of the bounding validation). | Medium (robustness debt, not a live defect) | One bounded request class: "replace validated-invariant `expect`s on input-derived values with typed errors", per module, with the error-contract documented. |
| D-4 | Parse-path slice `expect`s in container parsing | e.g. `m4a.rs:272` `try_into().expect("slice len 4")` inside MP4 header parsing — a malformed input file with a mis-bounded slice would panic instead of returning the typed error. Needs per-site audit of the bounding check before any claim. | Medium | A bounded malformed-input fuzz/audit request over `convert/src/m4a.rs`, `flac.rs`, `meta.rs`: malformed-container corpus → every panic becomes a finding; fixes are typed errors in their own request. |
| D-5 | Convert-app unwrap density | ~170 `unwrap/expect` sites across `convert/src/*`; sampled inspection shows most are in `#[cfg(test)]` modules or infallible-by-construction paths, but the population has not been exhaustively classified. | Low-Medium (inventory gap) | A docs-only classification pass (each site tagged test/infallible/input-derived) as the first deliverable of any convert-robustness request. |
| D-6 | Error-path test coverage | Existing error-path coverage is substantial (M5.h retry/crash trigger map, M5.d flush/termination validation, feeder lifecycle tests); a gap register against D-3/D-4 classes does not exist yet. | Low | Fold into the D-3/D-4 requests rather than a standalone package. |

No data-loss or security-impact defect was found during the survey, so the OD-30 §3 immediate-report clause was not triggered.

## 4. Validation

- `cargo test --locked -p ferrite-aac --lib wp_a` — 9 passed, 0 failed (C1 included, loud-skipped without envs; full pass with both decoders provisioned).
- `cargo build --release --locked --example aac_bench_wav` — exit 0; both benchmark runs exit 0 with 150 pair rows each.
- Full-lib regression state unchanged from the increment-1 documentation (18 pre-existing failures, oracle-gated or stale pins; nothing in this package touches them).
- `bash rust/tools/check-licensing.sh` — exit 0; `git diff --check` — clean.

## 5. Limitations

All statements are per-stream/per-pair, on this platform, under the pinned protocols. C1's result supersedes the D3 (b) marking **by evidence on these streams** and is not a universal interoperability or conformance claim; C2 provides medians with spread on a noisy shared VM and no per-stage profiling (unavailable here); D is a sampled survey whose convert-app site population is inventoried, not exhaustively classified — its findings justify diagnosis, not fixes. No production change was made; each D finding's fix remains its own owner-directed request; the Stage 2 quality track stays deferred per OD-29.
