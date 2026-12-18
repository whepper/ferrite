# Ferrite — Critical Review: Encoder Quality, Converter and Engineering (2026-12-17)

Review date: 2026-12-17 · Repo: whepper/ferrite @ 03988db (1.2.0 tree, plus 11 unreleased commits) · Scope: ferrite-aac encoder library, aac-convert tool, desktop GUI, quality evidence and engineering hygiene · Method: read-only multi-strand review; lead spot-checks by re-running the release binary (aac-convert 1.2.0) and ffmpeg/Apple decoding. The repository was not modified.

## Summary

Ferrite is a careful, robust port of the FDK-AAC encoder design, but it is not yet a very high quality encoder. Three measured facts cap it today:

* No higher tier: it has no quality tier above FDK's VBR-5 profile; 256 and 320 kbps deliver the default audio plus padding.
* Transients: its transient quality does not improve when more bits are available.
* Evidence: its published quality evidence rests on four weak 10-second items and partly on measurements made before a bug that is now fixed.

The converter is solid, with four high-priority gaps around clipping, loudness for Hi-Res input, Hi-Res defaults and tag preservation.

Priority meanings: P0 blocks a "very high quality" claim. P1 is a high-value improvement to quality or robustness. P2 is engineering health. P3 is polish. Effort: S under a day, M a few days, L weeks or more.

| Priority | Finding | Why it is needed | Effort |
|----------|---------|------------------|--------|
| P0       | No quality tier above the default profile | 256 and 320 kbps deliver the default audio plus padding | S for the profile, M to L to spend spare bits |
| P0       | Transients do not improve with bitrate | Noise before each attack stays about 34 dB below it at every setting | M to L |
| P0       | Quality evidence is stale and too narrow | Claims rest on four 10 s items; 16 of 16 published Q31 VBR-1..4 sizes no longer reproduce | M      |
| P1       | Hearing-threshold model inactive in quiet passages | 24-bit silence costs 79 to 116 kbit/s and comes back as noise | S to M |
| P1       | Float engine keeps fixed-point limits | Up to about 13 percent of bits may be locked to parity with the old design | M to L |
| P1       | No true-peak or clipping protection | Quiet masters get positive gain and can then clip in the player | M      |
| P1       | Loudness tags wrong for resampled Hi-Res | A test track plays about 5 dB too quiet | S to M |
| P1       | Hi-Res files fail by default without warning | A 24/96 library fails every file; dry run reports success | S to M |
| P1       | Lyrics, compilation flag and comments dropped | Tags are lost without notice when converting | M      |
| P1       | Dropout fix not released | Version 1.2.0 still has the defect in the fixed-point engine at low rates | S      |
| P1       | No quality gate in CI | Quality regressions pass; harmless refactors fail hash checks | M to L |
| P2       | 8,846 lines of dead code removed | 16 modules deleted (common tree 14,932 to 6,101 lines); fft/dct chain live via MDCT | S      |
| P2       | Plain cargo test fails by design | About 11 false failures for every contributor | S to M |
| P2       | Format and lint drift left ungated | 184 format hunks and 448 Clippy warnings, both growing | S      |
| P2       | Output differs between platforms | The same input encodes differently on macOS and Linux | M      |
| P2       | One 1,369-line frame function | Every quality change is edited inside one function | M      |
| P2       | 241 MB of evidence files in git | 90 percent of the repository is raw measurement dumps | S      |
| P3       | Smaller fixes | CRC comment, CLI parsing, overshoot on square waves, cover art choice | S      |

## P0: blocks the quality claim

### 1. No quality tier above the default profile

* Cause: VBR-5 and VBR-6 share quality factor 0.070 (rust/src/aac_enc/config.rs:431-452). The rate loop only ever coarsens; it never refines when bits are left (rust/src/aac_enc/rate.rs:2534).
* Measured: on both music fixtures, --bitrate 256 and --bitrate 320 decode to PCM identical to the default VBR-6. The default delivers 169.5 to 189.6 kbps on music and 78 to 80 kbps on speech, against a nominal 192.
* Headroom: a scratch build with the VBR-6 quality factor set to 0 reached 272 and 333 kbps on the two music fixtures, with SNR up by 4.2 and 6.3 dB. This shows headroom, not an audible gain.
* Change: add a top profile with a finer quality factor and full bandwidth, keeping VBR-1 to 6 unchanged. Add a pass that spends spare bits band by band. Until then, warn when padding dominates and print the measured bitrate next to the nominal one.

### 2. Transients do not improve with bitrate

* Measured: for a 4 ms noise burst, the decoded output is bit-identical at VBR-6, 128 kbps and 256 kbps. Noise in the 3 ms before each onset sits 34 dB below the burst (worst 31 dB). Apple's encoder at 256 kbps reaches 81 dB below.
* Castanets: on a castanet-like burst, Ferrite at VBR-6 is 8 to 15 dB worse than Apple's encoder 2 to 4 ms before the attack, while using 2.3 times the bits.
* Likely cause (inferred, not proven): the ported pre-echo control can lower an attack window's threshold by at most 20 dB (rust/src/aac_enc/fpe/constants.rs:59-62). Attacks below about −45 dBFS never get short blocks (rust/src/aac_enc/block_switch.rs:174-178).
* Change: let the pre-echo reduction depend on the available bits at high rates, and lower the attack gate. Add a transient test set that targets −60 dB in the last 5 ms before the attack.

### 3. The quality evidence cannot support the claim

* Stale table: 16 of 16 published Q31 VBR-1 to 4 file sizes do not reproduce at HEAD. For example, music at VBR-1 is now 128,527 bytes against 116,827 in the published data. The README notes the rows predate a fix but still prints the comparison.
* Tuning confounded: the VBR-1 to 4 tuning was selected on the same four fixtures the README publishes (rust/docs/benchmarks/vbr14-tuning.md:118-121). The failures it "fixed" were later traced to the bug repaired in #168 (:8-20). No comparison against the untuned ladder after the fix exists.
* Weak corpus: two of the four items are 16 kHz mono speech recordings duplicated to stereo, and one is a song sourced from Ogg Vorbis (rust/src/aac_enc/testdata/m55-PROVENANCE.txt). ViSQOL mixes stereo to mono and cannot rank scores above 4.68.
* Change: build a corpus of 20 to 30 public-domain items of 30 to 60 s. Keep a held-out set for evaluation only, re-run the sweep at HEAD, and add decoder-backed metrics. Run the listening test the project has already prepared, including source against VBR-6.

## P1: high-value improvements

**Hearing-threshold model in quiet passages.** The absolute threshold of hearing, which is on by default, does nothing when the whole frame is quiet. A 16 kHz tone at −80 dBFS alone is coded in full, with identical file sizes at 96 dB SPL, 120 dB SPL and with the model off. The same tone next to a loud tone is removed at 96 dB SPL.

**Dither noise is encoded.** The converter's dither for 24-bit input creates a noise floor that the encoder then codes, because of the point above. Mono 24-bit digital silence costs 78.9 kbit/s at VBR-6 and decodes to noise at −97 dBFS. 16-bit silence costs 4.9 kbit/s and stays digital zero. Fix the threshold reference, treat exact silence as silence, or use noise-shaped dither.

**Float engine keeps fixed-point limits.** The quantizer is table-based fixed-point on both engines (rust/src/aac_enc/quant.rs:302-335). The scalefactor search keeps the old log-table granularity (rust/src/aac_enc/scf.rs:654-667), which the project's own record ties to a 13.4 percent bitrate difference. Run a proper comparison of exact float maths against the current hybrid, using listening and decoder-backed metrics.

**No true-peak or clipping protection.** Only sample peaks are measured, and the predicted peak is capped at exactly 0 dBFS (rust/convert/src/loudness.rs:287-296). A float source peaking at +2.8 dBFS is clamped with no warning (rust/convert/src/dither.rs:164-176). Decoded AAC peaked 0.16 to 0.36 dBFS above the source on two synthetic signals. Measure a 4-times-oversampled true peak and cap at −1 dBTP.

**Loudness tags for resampled Hi-Res input.** Loudness is measured on the source-rate signal, not the resampled one (rust/convert/src/loudness.rs:85-106). A 96 kHz file with ultrasonic content was tagged −13.95 dB while the encoded audio measured −9.0 LUFS.

**Hi-Res files fail by default.** With the default --resample off, 88.2 and 96 kHz files are rejected. Neither --dry-run nor the GUI plan predicts it: a batch with one valid file of seven reports "7 converted, 0 failed" (rust/convert/src/batch.rs:820-822).

**Tags are dropped.** Only 15 tag keys are mapped (rust/convert/src/meta.rs:90-106). The comment, lyrics, the compilation flag, BPM and ISRC are lost without notice. Map them to the matching iTunes atoms and report anything left out.

**The dropout fix is unreleased.** The spectrum-wipeout fix (#168) is among 11 commits after the tag v1.2.0. In 1.2.0 it affects the fixed-point engine at VBR-1 to 4 and low constant-bitrate rates. Release a 1.2.1.

**No quality gate in CI.** The only waveform check uses a fixed 0.6 correlation threshold for every profile, and exact hashes run only on a macOS arm64 runner. A drop from 0.99 to 0.7 correlation would pass.

## P2: engineering health

* Dead code (erratum): the original claim of 12,015 unreachable lines was wrong. Implementation deleted 16 verified-dead modules totalling 8,846 lines (common tree 14,932 to 6,101 lines), removed the bitflags dependency and the blanket allow in rust/src/lib.rs, and production pins are byte-identical. The rest is live: rust/src/aac_enc/transform.rs uses Mdct::mdct, rust/src/common/mdct.rs:106 uses super::dct::dctiv, and dct uses fft, checked_cast and sine_tables, so arrayvec and paste stay. Still to prune: fft/dct to production lengths and the unused Mdct::imdct, which internal tests currently cover across many sizes.
* Monolithic driver: rust/src/aac_enc/stream_driver.rs is 10,805 lines, of which 2,751 are production. step_frame_inner is 1,369 lines long. The two engines share roughly half their code as duplicates.
* Default test run fails: about eleven tests need an external oracle and are excluded by 20 skip filters in a shell script, not by #[ignore]. Formatting and Clippy are informational only in CI, and no workflow runs fuzzing although CHANGELOG.md:29 says it is wired in.
* Hash-pin overhead: seven of 41 recorded owner decisions exist only to re-record pinned values. Replace the float-engine pins with property and metric checks.
* Platform-dependent output: the float engine's output depends on the platform maths library. The project's own records show 11 of 15 stream hashes differ between macOS arm64 and Linux.
* Stack and WebAssembly: encoding needs more than 128 KiB of stack, while the wasm32 build is only compile-checked in CI.
* API: EncoderConfig accepts 72 combinations and the encoder accepts 4. There is no reset().
* Constant-bitrate mode: its bit reservoir is 1024 bits per channel against 6,144 for VBR, and it scored 0.6 to 0.9 dB below VBR at the same rate on music.
* Converter details: batch runs analyse loudness on one core before any encoding starts (21.65 s against 9.09 s for 200 files without it); Ctrl-C leaves temp files behind; error messages drop the cause; the summary prints the nominal bitrate, while VBR-1 delivered 77.5 to 98.8 kbit/s on dense material against a nominal 40.
* Release hygiene: the latest-stable toolchain job has never run and would be overridden by rust-toolchain.toml. The GitHub release v1.2.0 has no assets. 14 of 36 action references are unpinned tags.
* Documentation: docs/evidence holds 1,017 files and 241.5 MB, which is 89.6 percent of tracked bytes. docs/fpe/STATUS.md carries three amendment banners telling readers which parts are no longer true. The README shows dependency version 1.1.0 against manifest 1.2.0.

## P3: polish

* The ADTS CRC comment gives check value 0xFEE8 while the test asserts 0xAEE7 (rust/src/aac_enc/adts.rs:221 and :292).
* -overwrite is parsed as -o verwrite and writes a file named verwrite.
* A full-scale square wave overshoots by 1.3 to 1.8 dB on decode, and DC offset is passed through.
* A cover image in the source folder always replaces an embedded one of higher resolution.
* The resampler has no stop-band test.

## What is solid and should be kept

* Bitstream integrity: every output decoded cleanly in FFmpeg and Apple's decoder. The writer refuses any frame whose counted and written bits differ. M4A output is gapless.
* Robustness: no panic occurred in 416 adversarial runs, and 16-bit silence stays digital zero.
* Steady-state accuracy: tone levels are within 0.06 dB, with no spectral holes. Quiet detail survives loud bursts, and anti-phase stereo is exact.
* Performance and safety: no allocations per frame after warm-up, and about 411 times realtime for stereo VBR-6. Unsafe code is confined to 76 sites in seven SIMD files, each with a scalar fallback.
* Converter design: streaming memory use, atomic output files that are never overwritten, and careful malformed-input guards.

## Limits of this review

* No listening test: every quality statement is an objective measurement on synthetic signals or the four repository fixtures. ViSQOL was not re-run because it is not installed here.
* Reference encoder: Apple comparisons used its encoder through FFmpeg 9.0.2 on macOS.
* Not measured: AVX2 output and Linux output.
* Permission guard: a few commands were refused and not retried, including reading the upstream CBR source. None affects the conclusions.
* Left out: one reviewer's observation that quiet stereo side content is dropped did not reproduce in my own test, so it is not in the findings.

## Suggested order of work


1. Release 1.2.1 with the dropout fix, and make cargo test pass by default.
2. Build the broader corpus and decoder-backed metric checks, so later changes can be judged.
3. Add the top profile and the bit-spending pass, then fix transient handling and the quiet-passage threshold.
4. Fix the converter: true peak, resampled loudness, Hi-Res planning and tags.
5. Remove dead code, split the frame function, and make format and lint checks gating.

Provenance: produced as a chat report on 2026-12-17 and filed here at the owner's request. It follows the Ferrite complete project review of 2026-12-16 at a newer baseline. The repository itself was not changed by this review.
