# Changelog

All notable changes to Ferrite (`ferrite-aac` and `aac-convert`, versioned
together on the release train) are recorded here, newest first. The format
follows the per-release style used since 0.4.0: a
`## [version] - YYYY-MM-DD` heading with bold-lead bullets.

This file is introduced with 1.1.0. Releases before 1.1.0 had no
`CHANGELOG.md`; their changelog entries live at the top of their
per-release notes under `rust/docs/releases/` (detailed release notes for
every release, including 1.1.0, live there too).

## [2.1.0] - 2026-12-25

- **Multichannel AAC-LC encoder library** (`ferrite-aac`; library scope; no
  change to existing mono/stereo output or public API compatibility). Adds
  multichannel AAC-LC encoding for 1–8 interleaved channels at 44.1/48 kHz on
  both the FPE (default) and Q31 engines: mono, stereo, 3.0, 4.0, 5.0, 5.1,
  6.1 and 7.1, selected by channel count (`ChannelMode::from_channel_count`);
  the two additional 8-channel variants (7.1-rear configuration 12 and
  7.1-top-front configuration 14) remain crate-internal and are not selectable
  through the public API. Frames write multiple elements (SCE/CPE/LFE in
  upstream FDK order before `ID_END`) with per-element psychoacoustics,
  bit-reservoir redistribution and LFE structural early-outs; CBR targets are
  validated per effective (non-LFE) channel and existing mono/stereo CBR
  semantics are unchanged. Transports: ADTS (optional CRC) for channel
  configurations 1–7; Raw access units (paired with
  `audio_specific_config()`) for every reachable layout including 6.1
  (configuration 11) — per owner decision D2, ADTS `channel_configuration` is
  3 bits, so 6.1 + ADTS is rejected by `Encoder::new` with
  `EncodeError::UnsupportedConfiguration`. Input PCM is interleaved in WAV
  channel order (owner decision D3); the fixed FDK `mapCfg` WAV→coder channel
  mapping is applied internally and the encoder does not resample, downmix or
  remap channels. Mono/stereo output is byte-identical to 2.0.3 on both
  engines and both transports. Validation: local macOS CoreAudio decode,
  channel-order and LFE checks for all layouts, engines and transports (Raw
  6.1 via its ASC included), FFmpeg decoder tests wired into CI, reference
  `aac-dec` tests wired into CI for ADTS configs 1–6 channel-order identity
  and 5.1 LFE isolation plus config 7 successful decode under the pinned FDK
  decoder's default 6-channel PCM downmix, ASC/transport/determinism/regression
  coverage, and a report-only release benchmark — see
  [docs/evidence/mc5-validation-2026-12-25.md](docs/evidence/mc5-validation-2026-12-25.md).
  Local FFmpeg 9.1 encoder validation passed (9/0) after the MC.7 remediation
  below; the historical local-FFmpeg-broken limitation applied only while
  MC.5 was prepared and the report is preserved verbatim. The reference
  `aac-dec` decoder (`AAC_DEC_BIN`) remains CI-only/unavailable locally. The
  desktop GUI remains mono/stereo; no production binary distribution is
  advertised (source-only release preparation; no tag or publish performed by
  this change).

- **Multichannel `aac-convert` library + CLI** (`aac-convert`;
  OD-AAC-CONVERT-MC-1). Extends the converter library and CLI to 1–8-channel
  FLAC, WAV, AIFF and ALAC-in-M4A inputs for HandBrake/video-pipeline use
  (not music-library conversion), selecting the layout by channel count in
  canonical WAV order with channels passed through unchanged (no remapping or
  mask validation; FLAC 4-channel quad and 7-channel 6.1 order and
  noncanonical masks are count-interpreted, documented caveat). M4A supports
  all eight layouts including 6.1 (Raw access units, `mp4a.channelcount =
  channels`, 2-byte 4-bit AudioSpecificConfig including config 11, no `chan`
  box, fast-start and encoded-media-duration timing); ADTS supports channel
  configurations 1–7 only, and 6.1 + `--format adts` fails before temp output
  or encoder creation with `UnsupportedChannelsForFormat` and actionable
  `--format m4a` guidance, the batch category `UnsupportedChannelsForFormat`,
  and format-aware dry-run planning via additive
  `probe_planned_input_for_format` (existing `probe_planned_input`/
  `PlannedInput` preserved). For >2-channel output the converter is
  deliberately audio-only: no loudness/ReplayGain/`iTunNORM` analysis or album
  prepass, no source/user metadata tags, no cover-art embedding/extraction or
  album artwork preparation, no gapless signalling (`iTunSMPB`, `edts`/`elst`),
  and M4A `ilst` keeps only the technical `©too` encoder identity; every
  multichannel file emits the intentional notice
  `multichannel audio-only: loudness/ReplayGain, metadata tags, cover art,
  and gapless signalling are omitted for multichannel inputs`. Batch planning,
  dry-run, parallel workers, skip-existing, progress, atomic publication and
  stdio work for multichannel files; mixed albums retain mono/stereo behavior.
  CLI `--bitrate` generic cap is 1120 kbit/s with per-effective-channel
  guidance/encoder validation (mono 16–256; multichannel 16–160 per effective
  channel: stereo 32–320, 5.1 80–800, 6.1 96–960, 7.1 112–1120); VBR nominal
  reporting uses effective channels; verbose layout labels are `mono`,
  `stereo`, `3.0`, `4.0`, `5.0`, `5.1`, `6.1`, `7.1`. Public
  `ConvertOptions`/`BatchOptions` fields and existing signatures are
  unchanged; mono/stereo converter behavior and output bytes are unchanged.
  Local FFmpeg 9.1 (with `-strict strict` for config-7 WAV-order validation)
  and CoreAudio decoded actual converter outputs for all eight layouts,
  channels/LFE and metadata checks (FFmpeg-gated converter tests 9/0). See the
  [`aac-convert` multichannel spec](docs/aac-convert-multichannel-spec.md) and
  [implementation evidence](docs/evidence/aac-convert-multichannel-implementation-2026-12-25.md).

- **MC.7 encoder `element_instance_tag` remediation** (`ferrite-aac`;
  OD-MC-7). Assigns per-element-type `element_instance_tag` values in element
  order in `stream_driver.rs`, matching upstream FDK `it_cnt[elType]++` (SCE
  type 0, CPE type 1, LFE type 3, counters starting at 0 per frame) instead of
  writing tag 0 for every element. Fixes FFmpeg 9.1's fatal 7.1 rejection
  (`channel element 1.0 duplicate` on the third CPE tag 0) and removes
  duplicate-tag diagnostics for 4.0–6.1 while preserving element order, ASC,
  ADTS headers and container wrapping. Mono, stereo and 3.0 outputs are
  byte-identical; 4.0–7.1 and crate-internal aliases 12/14 change only 4-bit
  tag values with unchanged frame/container lengths and unchanged rate-control
  decisions. Added an all-10-mode tag unit test and corrected a pre-existing
  test-only raw-M4A frame-count assertion so the local FFmpeg lane runs.
  Local FFmpeg 9.1 validation passed for encoder validation (9/0, 4 CoreAudio
  + 5 FFmpeg) and converter ignored decode tests (9/0, including 7.1 ADTS/M4A
  channel order and LFE with `-strict strict`), alongside unchanged
  mono/stereo/3.0 hashes and full regression gates. See
  [OD-MC-7](docs/aac-enc-mc7-od7-request.md) and
  [remediation evidence](docs/evidence/mc7-element-instance-tag-remediation-2026-12-25.md).

- **Post-release-prep CI remediation: zero-alloc `push_into` and reference
  `aac-dec` 7.1 expectation** (`ferrite-aac` + tests; PR #195,
  behavior-preserving). Restores steady-state zero-allocation
  `Encoder::push_into` after MC.2's element-aware driver by replacing
  per-frame element/QC/write-stage `Vec` containers with fixed stack arrays
  and reusable per-stream scratch pools (`FrameScratch`/`QcMultiScratch`) on
  both Q31 and FPE; `alloc_budget` now measures `push_into` **0.000**
  allocations/frame vs `push` **3.000** on both engines (was `push_into`
  23.000 vs `push` 26.000 from MC.2). Outputs are byte-identical: mono/stereo
  goldens/baseline/CBR/resample gates pass and a baseline-vs-current converter
  SHA-256 comparison matched all 30 layout/engine/transport pairs (all 8
  layouts M4A, ADTS configs 1–7, both engines). Corrects
  `multichannel_reference_decode`: the pinned FDK `aac-dec` decoder defaults
  PCM output to 6 channels (`pcmDmx_Reset` `numOutChannelsMax = 6`, with no
  `AAC_PCM_MAX_OUTPUT_CHANNELS` override), so ADTS config 7 (7.1) now asserts
  successful decode, 48 kHz, 6 output channels, decoded-length tolerance and
  non-silence (not 8-channel identity/LFE); configs 1–6 keep all
  channel-order/LFE assertions, and full 8-channel 7.1 order/LFE remains
  validated by FFmpeg 9.1 + CoreAudio. See
  [MC.8 remediation evidence](docs/evidence/mc8-release-validation-remediation-2026-12-25.md).

- **Docs and release preparation: multichannel encoder + converter matrix
  and 2.1.0 notes** (`docs`; docs/release prep only, no behavior change).
  `rust/docs/encoder-integration.md` documents the encoder 1–8 channel matrix
  (layouts, ADTS configs 1–7, Raw all layouts including 6.1, D2 6.1+ADTS
  rejection, D3 WAV order/`mapCfg`, crate-internal 8-channel aliases, CBR per
  effective channel) and the 2.1.x release line; the root `README.md`,
  `rust/README.md`, `rust/docs/encoder-pipeline.md`, `rust/docs/vbr-profiles.md`,
  `rust/docs/user-manual.md`, `rust/convert/README.md` and the crate docs
  describe the `ferrite-aac` and `aac-convert` multichannel matrix (converter
  audio-only above two channels) while keeping the desktop GUI mono/stereo.
  Converter documentation work package covers `rust/convert/README.md`,
  `rust/docs/user-manual.md`, `rust/docs/aac-convert-integration-contract.md`,
  root `README.md`, `docs/README.md` entries and converter evidence. Adds
  `docs/aac-enc-mc7-od7-request.md`,
  `docs/evidence/mc7-element-instance-tag-remediation-2026-12-25.md`, and
  `rust/docs/releases/v2.1.0.md`; updates 2.1.0 release notes, current-state
  docs and historical-evidence status pointers. Version bumped 2.0.3 → 2.1.0
  for `ferrite-aac` and `aac-convert` (versioned together on the release
  train; no tag or publish performed).

## [2.0.3] - 2026-12-23

- **Metadata: round fractional BPM tags for `tmpo`** (`aac-convert`): fractional `bpm` values round to the nearest integer (half away from zero); non-numeric, negative, non-finite or out-of-range values still skip `tmpo` with a warning.

- **Converter: buffer temp output and write M4A payload once** (`aac-convert`;
  converter only, no encoder or output change). Temp output is buffered
  through a 64 KiB `BufWriter` so frame writes coalesce, and the exact
  final M4A `moov` size is reserved before streaming (predicted source
  frames plus pre-built tags/gapless sizing), the head sparse-extended
  via `set_len`/`seek`, the AAC payload written once at its final offset,
  and `ftyp`/`moov`/`mdat` patched in place in `finish`; the legacy
  relocation path and payload-shift fallback are retained for unavailable
  frame counts, co64/>4 GiB boundaries, or size mismatches. Container-
  reported total frames are exposed from `AudioSource` with metadata
  errors deferred to preserve decode/verify/gapless failure precedence.
  Measured on the standard 30 s fixture: M4A byte-identical (sha256
  `659dd37c51f3203216ed4e73950b06a35e605dc4a5b24c80bd8f2ac8123e7ba5`) with
  859,166 write bytes / 17 writes = 1.0000× file size (was 1,724,692 B /
  35 writes); ADTS, tagged/cover, resampled, gapless and ALAC outputs
  unchanged.

- **Docs: archive transient refine/threshold evidence** (`docs`;
  report-only objective evidence, not listening, not owner acceptance, not
  implementation authorization; no code/default/pin/test/gate change). Filed
  both scratch `RESULTS.md` reports verbatim (`refine/RESULTS.md`,
  `threshold/RESULTS.md`), per-variant/combined result JSONs, trace summaries,
  variant/instrumented diffs, scripts, and a manifest (included + external
  SHA-256/bytes) under
  [docs/evidence/transient-refine-threshold-2026-12-22/README.md](docs/evidence/transient-refine-threshold-2026-12-22/README.md).
  Attack-frame refinement spend rejected (burst pre3 unchanged −28.1 dB,
  castanet inSNR +0.2 dB, A16 burst kbps +30.6 %); Short seed-gain floors
  −48/−54/−60 rejected/invalid (castanet inSNR 6.8→4.1/3.6/3.4 dB, crashes
  10/12/12 vs baseline 2; burst crashes 0/2/5); forced block-switch stopped
  because FPE already emits Start/Short/Stop on all attacks; threshold
  spreading ×0.75/0.5/0.25 null, post-S2 threshold offset −1.5/−3/−6 dB
  rejected/invalid (thresholds drop ≈1.05/2.09/4.18 dB yet attack coded
  bands/lines unchanged, castanet inSNR −0.2/−0.8/−1.2 dB, crashes 2→6/7,
  T2-60 castanet kbps +29.8 %), minSNR +3/+6 dB rejected (zero attack-frame
  bound hits). Seven falsified lever families total; pre-echo stays parked,
  reopen trigger is listening ABX on exposed percussion in musical context at
  defaults (OD-11 deferred); Apple-class pre-window/PE redesign gated by that
  listening; do not re-propose archived levers. No audio, binaries, repo copies,
  or ffmpeg source included.

- **Docs: M4.4 WP1 libm re-validation accepted by addendum** (`docs`;
  owner acceptance by addendum, docs-only; no code, test, pin, default, CI,
  gate, or authorization change). Records the 2026-12-19 digest decision
  ("Accept the M4.4 WP1 re-validation evidence by addendum?" → "Accept by
  addendum (recommended)"; no OD number recorded) accepting
  `docs/evidence/m44-wp1-revalidation-2026-12-19/` (manifest SHA-256
  `3bc8f62ffd70cebb39f432641ab2c24af9a8e0e08de4d6874883b879953d3489`;
  baseline `main @ 6e01b07`, Ferrite 2.0.2) as post-libm re-validation
  evidence for continued project use within its recorded limitations
  (reference-platform-only; re-implementation, not production instrumentation;
  A1–A6 conditional; two-run determinism on this machine only; no independent
  review performed; raw artifacts external with manifest hashes). Addendum:
  [docs/fpe/assessment/M4.4-WP1-revalidation-libm-owner-addendum-2026-12-19.md](docs/fpe/assessment/M4.4-WP1-revalidation-libm-owner-addendum-2026-12-19.md).
  Does not reopen or alter the 1 December 2026 M4.4 owner acceptance, its
  limitations, or any gate, milestone, or authorization; the proposed draft
  remains preserved verbatim (still DRAFT); the addendum supersedes the
  pending disposition for current state only.

- **Docs: archive transient pre-echo falsification evidence** (`docs`;
  report-only objective evidence, not listening, not owner acceptance, not
  implementation authorization; owner disposition "Keep parked + archive
  evidence"). Filed `RESULTS.md`/`REPORT.md` verbatim with compact scripts,
  generator, result JSONs, and a manifest (included + external SHA-256/bytes)
  under
  [docs/evidence/transient-pre-echo-falsification-2026-12-19/README.md](docs/evidence/transient-pre-echo-falsification-2026-12-19/README.md).
  `MIN_REMAINING_F` floor ÷10/÷100 was falsified as a lever; `MIN_ATTACK_NRG`
  ÷100 is a quiet-attack-only fix already shipped as `MIN_ATTACK_NRG_FPE`
  (bit-identical above the gate); grant caps ×2/×4 are non-binding and
  destabilize castanet, and finest `[2,2,2,2]` grouping is null. Cross-links
  the FDK-family-shared Phase 3 transient pre-echo oracle (fdkaac parity,
  Apple `aac_at` outlier). Reopen trigger is listening ABX on exposed
  percussion in musical context at defaults (OD-11 deferred); do not run
  Perplexity WP-2/WP-3 sweeps. No code, default, pin, test, gate, acceptance,
  or authorization change; no audio, binaries, or repo copies included.

- **Docs: M4.4 WP1 full-domain re-validation with deterministic libm**
  (`docs`; report-only evidence, pending owner acceptance by addendum; no
  code, pin, default, gate or authorization change). Re-ran the M4.4 WP1
  recovery invariant and Rev 3.6 D1/D2 cap over all `2^31` stored values at
  the Ferrite 2.0.2 baseline (`6e01b07`) with production `libm 0.2.16`
  semantics: two byte-identical runs, 0 recovery failures, 0 cap violations,
  max error `1.19209289550781250e-7` stored LSB at `st = 721653899` (128×
  below the `2^-16` cap), exact `0.25` at `st = 0`, 94/94 boundary probes;
  comparison variants all pass and the historical-platform variant
  reproduces the archived WP2 `chunks.txt` byte-for-byte. Evidence package:
  [docs/evidence/m44-wp1-revalidation-2026-12-19/README.md](docs/evidence/m44-wp1-revalidation-2026-12-19/README.md).
  Not an acceptance, gate closure, or authorization; reference-platform-only
  and other limitations are recorded in the package.

## [2.0.2] - 2026-12-19

- **Converter: exact-zero samples skip TPDF dither** (`aac-convert`; converter
  only, no encoder change). With the default TPDF reduction enabled,
  exact-zero wide-source samples (`+0.0`/`-0.0`, covering 24-bit integer,
  32-bit integer and 32-bit float inputs) now render as `0` instead of ±1 LSB
  dither noise. The deterministic splitmix64 generator still advances once per
  sample exactly as before, so every nonzero sample keeps its pre-change
  dither value and output byte-for-byte; sub-LSB/small nonzero values, NaN/Inf,
  16-bit input and `--dither none` are unchanged. Measured mono 10 s 24-bit
  48 kHz exact digital silence at default FPE VBR-6 drops from 106,422 ADTS
  bytes (85.14 kbit/s, decoded −97.17 dBFS noise) to 6,123 bytes
  (4.90 kbit/s, decoded digital zero), matching 16-bit silence and
  `--dither none`. Nonzero audio output is unchanged; the
  `stereo-48k-24.flac` zero-touch golden moves only because that fixture
  contains an exact-zero frame (frame 500).

- **Docs: archive float-quantizer study and close P1 item** (`docs`;
  report-only). The exact-float SCF/quantizer variants A/B/C and optimized B
  study are filed under `docs/evidence/float-quantizer-2026-12-19/` with the
  independent Kimi K3.1 Pro review (PASS WITH FINDINGS) and its
  qualifications recorded in the archive README; variants A/B/C were rejected
  and optimized B rejected at matched bitrate, closing the critical review's
  P1 item “Float engine keeps fixed-point limits” as not adopted on current
  evidence (OD-40 hybrid SCF + Q31 quantizer retained). No encoder, pin,
  default or gate change.

- **Docs: adopt evidence-growth policy** (`docs`). New
  `docs/evidence/README.md` records that future evidence packages commit
  summaries, manifests, and small essential artifacts to git while bulk raw
  dumps, logs, and audio stay external with recorded SHA-256 hashes and
  provenance; existing evidence history is preserved and no history rewrite
  is authorized.

- **Deterministic pure-Rust encoder math** (`ferrite-aac`; no
  output or pin change). Production f64 `log2`/`ln`/`exp2`/`atan` call sites
  in `config.rs`, `energy.rs`, `fpe/energy.rs`, `ld_float.rs`, `psy.rs`,
  `scf.rs` and `sfb.rs` now use the pure-Rust `libm` crate (exact-pinned
  `libm = "=0.2.16"`, MIT) instead of platform libm, so the encoder math
  path is deterministic across macOS arm64 and Linux x86-64 for the pinned
  ADTS corpus (byte-identical hashes verified). Converter loudness analysis
  and rubato resampling still use platform math; no universal converter,
  resampled-stream, or M4A cross-platform determinism is claimed. Exact
  `2f64.powi`, hardware `sqrt`,
  rounding helpers and test-only helpers are unchanged. Every existing pin is
  unchanged (full suite and cross-platform pinned-suite hashes verified;
  r21b digest `0x4a759b85b5ff74a6`); no pin re-record. `rust/NOTICE` and
  `rust/LICENSE-FDK-AAC` are unchanged; the dependency notice is documented in
  `rust/THIRD-PARTY-NOTICES.md` and `rust/convert/THIRD-PARTY-NOTICES.md`.

## [2.0.1] - 2026-12-19

- **Docs: README quality section cites current SQAM evidence** (`docs`; no encoder
  change). The README perceptual-quality section now reports the 16-track SQAM
  VBR-1..7 medians from `docs/evidence/sqam-matrix-2026-12-18/SUMMARY.md` with
  scope limits, and no longer presents the earlier 2026-12-10 four-fixture
  `aac-convert` 0.9.0 ViSQOL sweep as current output; that benchmark is marked
  historical in `rust/docs/benchmarks/visqol-vbr-sweep.md` (numbers preserved) and
  related docs.

- **CI hygiene** (`ci`, docs; no behavior change). Workflow action references
  are pinned and the latest-stable toolchain check is fixed; stale integration
  docs are refreshed, and the quality-invariants summary parser accepts the
  delivered-bitrate field.

- **Evidence archive** (`docs`; report-only). The P2 platform-determinism and
  evidence-weight studies are filed under
  `docs/evidence/p2-engineering-2026-12-18/`; no encoder, converter, or gate
  change.

- **P3 polish fixes** (`aac-convert`, docs; encoder output unchanged). The
  ADTS CRC doc comment now states the correct `0xAEE7` check value. Unknown
  single-dash option-like tokens such as `-overwrite` are rejected as usage
  errors instead of being parsed as glued `-o<path>` output (documented
  path-like `-o` forms still work). Cover-art selection compares source-folder
  JPEG/PNG resolution with each member's selected embedded cover using a
  bounded header parse: higher resolution wins, while equal/unknown dimensions
  keep the source-folder tie-break and embedded tier rules. Converter error
  messages preserve underlying I/O causes; the single-file summary reports
  delivered bitrate alongside nominal bitrate. A fast stop-band attenuation
  test now pins the resampler's alias rejection (measured ~84 dB on the 16-bit
  output floor).

- **Internal refactor** (`ferrite-aac`; no API or output change).
  `StreamEncoder::step_frame_inner` is split into stage helpers in
  `stream_driver.rs`; pinned outputs are unchanged.

- **FPE CBR rate-control rework** (`ferrite-aac`, `aac-convert`). On the
  FPE engine only, CBR now uses a 6,144-bit/effective-channel reservoir
  (12,288 bits stereo) whose per-frame raw envelope is capped at the
  element-buffer bound (`MIN_BUFSIZE_PER_EFF_CHAN * channels`), allowing
  bounded transient carry-over without requesting an unsatisfiable frame.
  The QC loop allows 48 gain iterations and 100 outer passes, replaces
  crash-recovery band dropping with smooth bounded gain bumps on starved
  frames, and spends spare budget on finer quantization down to the frame
  floor in at most 16 bounded steps before fill padding (stopping and
  restoring cleanly on no progress, max-envelope overshoot or step bound).
  Q31 CBR keeps the baseline 1,024-bit/effective-channel reservoir,
  5-iteration/25-pass bounds, crash-recovery band drop and fill padding;
  Q31 CBR output bytes, Q31 VBR-1..6 and FPE VBR-1..7 are byte-identical
  to the previous baseline (pinned), and the fixed 160 kbit/s per
  effective channel FPE CBR profile mapping is unchanged. FPE CBR bytes
  intentionally change, and FPE CBR valid ADTS frames can peak up to the
  element-buffer cap. A follow-up test-only fix keeps the FPE CBR MAX_QUANT
  test within the scalar quantizer envelope; production code is unchanged
  by it.

- **FPE CBR mapping threshold corrected to 160 kbit/s per effective channel**
  (`ferrite-aac`, `aac-convert`). On the FPE engine, CBR targets now resolve
  directly to VBR-7 only at or above 160 kbit/s per effective channel
  (320 kbit/s stereo; mono ≥160 kbit/s). Lower CBR targets use the existing
  nearest-profile mapping over VBR-1..6, so stereo CBR 192/256 kbit/s resolve
  to VBR-6 again (matching the pre-2.0.0 behavior). This corrects the 2.0.0
  rule that resolved FPE CBR targets at or above 96 kbit/s per effective
  channel to VBR-7; `VbrMode::ALL`, the public API and the Q31 mapping are
  unchanged.

- **Docs: encoder pipeline explainer** (`rust/docs`; no behavior change). New
  `encoder-pipeline.md` describes the converter/encoder pipeline, frame
  control, thresholds, quantization and rate control, with a settings-effect
  table; linked from the user manual.

## [2.0.0] - 2026-12-18

- **BREAKING: ATH and tonality models removed entirely** (`ferrite-aac`,
  `aac-convert`, GUI; owner direction 2026-12-18, on the SQAM matrix
  evidence in `docs/evidence/sqam-matrix-2026-12-18/SUMMARY.md` — ATH-only at
  VBR-5 spent 51.5% fewer bits while scoring worse on 16/16 tracks on
  both metrics; tonality showed no measurable effect). The CLI flags
  `--ath`, `--no-ath`, `--ath-lref`, `--tonality` and `--no-perceptual`
  and the GUI tonality/ATH settings are removed, the FPE threshold lane
  keeps only its both-off behaviour, and the encoder identification is
  always the bare lane label (`Ferrite <version> (FPE)` / `(Q31)`; no
  suffixed forms). Both models had been off by default since OD-42
  (1.3.0), so **default output is byte-identical** to 1.3.0 defaults;
  Q31 is unchanged. Removed flags are now unknown-option usage errors.

  **Removed public API items** (migration checklist):
  - `aac-convert` removed items: `PerceptualOptions`,
    `PerceptualRequest`, `ConvertError::PerceptualModelsRequireFpe`,
    `default_perceptual_for`, `validate_tonality`,
    `validate_ath_level_reference`, `TONALITY_MIN`, `TONALITY_MAX`, and
    the `perceptual` fields of `EncodingRequest`, `ResolvedEncoding`,
    `ConvertOptions` and `BatchOptions`.
  - `ferrite-aac` removed `EncoderConfig` methods/accessors:
    `with_tonality_strength`, `tonality_strength`, `with_ath`,
    `ath_enabled`, `with_ath_level_reference`, `ath_level_reference`,
    `with_ath_max_db_re_fs`, `ath_max_db_re_fs`.

- **VBR-7 tuned to quality factor 0.035** (`ferrite-aac`, `aac-convert`, GUI/docs).
  The opt-in top tier shipped in 1.3.0 with quality factor 0.0, which
  delivered ~354 kbit/s stereo music average in the defaults-off regime —
  well above the intended next step over the shared 192 kbit/s nominal.
  At 0.035 (Q31 `0x047ae148`) it centres near 256 kbit/s (measured
  257.2 kbit/s on m7-music+eroica, defaults off) at a measured waveform-SNR
  cost of −1.5/−3.5 dB per fixture and ≤0.009 Zimtohrli MOS versus q=0.
  Bandwidth (20 kHz), nominal bitrates, defaults, and the CBR mapping are
  unchanged.

- **FPE CBR high targets now resolve to VBR-7** (`ferrite-aac`,
  `aac-convert`, GUI). CBR psychoacoustic-profile resolution is
  engine-aware: on the FPE engine, targets at or above 96 kbit/s per
  effective channel (e.g. 192/256 kbit/s stereo, 96/128 kbit/s mono) now
  use the tuned VBR-7 parameters instead of the nearest VBR-1..6 profile,
  so high FPE CBR encodes leave the VBR-6 quality plateau at the same
  delivered target rate. `VbrMode::ALL` stays at profiles 1–6 (public
  type unchanged) and the Q31 mapping is untouched — Q31 CBR output is
  byte-identical to before.

## [1.3.0] - 2026-12-18

- **`--resample auto` is now the default** (`aac-convert`, GUI). Hi-Res
  input above 48 kHz (88.2, 96, 176.4, 192 kHz, …) now converts by default
  instead of failing with `UnsupportedSampleRate`. `auto` engages only
  above 48 kHz — rates the former `off` default rejected outright — so
  resampling itself changes no previously succeeding conversion (44.1/48
  kHz still passes through untouched).
  `--resample off` remains available explicitly for the historical
  rejection, and `convert_file` keeps its explicit-`off` behavior.
- **Dry-run and GUI plans probe inputs before converting**
  (`aac-convert`, GUI). `--dry-run` now probes each input header (without
  decoding): planned resampling is reported
  (`plan <in> -> <out> (96000 Hz → 48000 Hz, resampled)`), and an input the
  conversion would reject (e.g. an unsupported sample rate) fails in the
  plan with a non-zero exit instead of mid-batch. The GUI plan preview
  applies the same shared probe (`probe_planned_input`): resampling-bound
  files are annotated and unsupported files are blocked before conversion
  starts.
- **Perceptual models off by default; absolute ATH on the opt-in path**
  (`ferrite-aac`, `aac-convert`, GUI; owner decision OD-42, 2026-12-18).
  Tonality and ATH — on by default since OD-38/OD-41 — are now both
  opt-in (`--tonality 1`, `--ath`; library builders likewise), so default
  FPE output returns to the pre-OD-38 both-off stream and the ATH fix
  below no longer changes any default conversion. Opted in, the ATH now
  binds at absolute level instead of frame-peak level (the peak reference
  swung 54–60 dB; absolute lane scaling G = 2^21/2^15): files are smaller
  (bits −11…−26% on the measured corpus) at a measured waveform SNR cost
  of −0.8…−2.7 dB — sub-threshold content is removed rather than
  preserved. Flags are unchanged (`--ath-lref` still requires ATH on),
  `--no-ath` output is byte-identical, and Q31 is unaffected.
- **FPE-only quiet-attack gate** (`ferrite-aac`). On the FPE lane only
  (lane-level seam, independent of the perceptual opt-ins), the
  block-switch attack threshold is lowered to `MIN_ATTACK_NRG/100`
  (via the `with_config` seam), restoring short-window decisions for
  quiet attacks measured at −50…−60 dBFS. The Q31 lane keeps the
  upstream threshold and its pinned outputs are unchanged.
- **Opt-in VBR-7 top tier** (`ferrite-aac`, `aac-convert`, GUI). New Ferrite
  profile: VBR-6 settings with quality factor 0.0, spending substantially
  more bits within the unchanged nominal rate and frame cap. `VbrMode::ALL`
  is deliberately unchanged at profiles 1–6, so the CBR nearest-profile
  mapping and every existing default are unaffected; the tier is selectable
  explicitly (`VbrMode::Vbr7`, `--vbr 7`) only.
- **Tag-mapping completion** (`aac-convert`, GUI). M4A output no longer
  drops most source tags. `COMMENT` and `DESCRIPTION` map to the comment
  atom; `LYRICS`/`UNSYNCEDLYRICS` map to `©lyr`; `GROUPING` to `©grp`;
  `COPYRIGHT` to `cprt`; `COMPILATION`/`TCMP` to the `cpil` flag; `BPM` to
  `tmpo`; and the `*SORT` keys to the `sonm`/`soar`/`soaa`/`soal`/`soco`
  sort-order atoms. Every other text key (ISRC, label, catalogue number,
  MusicBrainz IDs, …) is written as a `----` freeform atom with the mean
  `com.apple.iTunes` instead of being discarded. The converter-owned names
  (`encoder` and the ReplayGain/iTunNORM keys) are still never copied. A
  tag that cannot be represented at all (binary value, unnameable key) is
  now reported once per file as a `tags not copied` warning in single-file,
  batch and GUI conversions, and `--verbose` lists the freeform tags
  written. `TagDiagnostics` gains a `freeform` name list; `mapped` now
  counts the extended native atoms too (up to 20).
- **Loudness measured after resampling, with true-peak protection**
  (`aac-convert`). Loudness analysis now runs on the post-resample
  signal, so ultrasonic energy removed by resampling no longer leaks
  into the measurement. Hot input that risks clipping reports a
  warning, and a positive loudness gain is reduced so the true peak
  stays at or below −1 dBTP; the measured true peak is recorded in
  the loudness tags.
- **CI quality gates** (internal, no behaviour change). A blocking
  `quality-invariants` CI job checks decode, sample-count/length,
  alignment and determinism on the default VBR-6 fixtures and reports
  the delivered-bitrate ladder (VBR-1…7, report-only), and a
  fmt/Clippy ratchet freezes the current drift counts and fails only
  on an increase. See `docs/validation-lanes.md`.

## [1.2.0] - 2026-12-16

- **Opt-in CRC-protected ADTS frames** (`ferrite-aac`, PR #164).
  ADTS frames can now carry the optional 16-bit CRC check word
  (`protection_absent = 0`) in addition to the existing unprotected form
  (`protection_absent = 1`, unchanged and still the default). The new mode
  is selected explicitly per encoder configuration; no existing API, default,
  or output changes.
- **Desktop GUI released** (PR #165). The macOS desktop converter in
  [`gui/`](gui/README.md) is no longer a proof of concept and ships as
  `ferrite-gui` 1.0.0 alongside this release. It exposes the same conversion
  options and defaults as `aac-convert`, links the converter library
  directly, and supports a conversion queue with automatic plan preview,
  background conversion with progress and cancellation, persistent
  settings, and light/dark appearance. Packaging remains macOS-only and the
  app bundle is unsigned; see `gui/THIRD-PARTY-NOTICES.md`.
- **Fuzzing and stress coverage** (PR #163). `ferrite-aac` gains a libFuzzer
  target and a deterministic API stress test, wired into CI. No library or
  CLI behavior change.

## [1.1.0] - 2026-12-11

- **Zero-alloc `f32` PCM input** (`ferrite-aac`, PRs #138, #140).
  `Encoder::push_f32`, `Encoder::push_f32_into`, and
  `Encoder::push_f32_into_buffer` mirror the `i16` `push` / `push_into` /
  `push_into_buffer` APIs 1-to-1 (after #140, `push_f32_into` has the exact
  `push_into` signature apart from the sample type, including separate
  `out` / `frame_lengths` caller buffers). Conversion happens directly into
  the feeder's existing per-channel staging buffers — no temporary
  `Vec<i16>` is allocated — with panic-free clamping (`NaN` → `0`,
  `<= -1.0` including `-inf` → `i16::MIN`, `>= 1.0` including `+inf` →
  `i16::MAX`, otherwise `round(sample * 32768.0)` ties-away-from-zero,
  `-0.0` → `0`). Every `i16` value round-trips exactly through
  `v as f32 / 32768.0`, so quantized `f32` input encodes byte-identically
  to the equivalent `i16` programme. No existing API, default, or ADTS
  output changes.
- **`TransportType::Raw` emission and `Encoder::audio_specific_config()`**
  (`ferrite-aac`, PR #141). The `Raw` variant existed in 1.0.0 but
  `Encoder::new` rejected it; it is now accepted and emits bare AAC-LC
  access units with no 7-byte ADTS header through every sink (`push`,
  `push_into`, `push_into_buffer`, the `push_f32_*` family, and all flush
  forms). New `EncoderConfig::with_transport(...)` builder (ADTS remains
  the default everywhere), new infallible
  `Encoder::audio_specific_config() -> [u8; 2]` returning the ISO/IEC
  14496-3 AAC-LC AudioSpecificConfig, and new `Encoder::transport()` /
  `AdtsFrame::transport()` / `AdtsBuffer::transport()` accessors. Rate
  control is transport-independent (the ADTS header bits stay budgeted),
  so every Raw frame is byte-identical to `adts_frame[7..]` of the
  equivalent ADTS frame.
- **stdin (`-`) and stdout (`-o -`) piping** (`aac-convert`, PR #142).
  New `-o` / `--output` flag (separate, `=`-joined, and glued `-o<path>`
  forms) complementing the historical positional pair, with `-` accepted
  in either positional slot. Input format (WAV / FLAC / AIFF /
  ALAC-in-M4A) is probed from the stream bytes; stdout defaults to ADTS,
  and `--format m4a` writes a complete fast-start M4A (moov before mdat)
  to stdout. Streams are staged through a seekable temp directory so the
  file-to-file pipeline runs unchanged — piped bytes are byte-identical
  to file output by construction, and a late decode failure emits no
  partial audio. When stdout carries audio it carries only audio bytes:
  banner, warnings, summaries, and usage errors go to stderr. Directory
  and batch-to-stdout forms and other incompatible combinations are
  rejected with exit 2 and empty stdout. No library API change.
- **Safety and panic hardening** (PR #136). Audit of every `unsafe`
  occurrence in both crates (106 sites; `aac-convert` has none): the NEON
  and AVX2 SIMD kernels (`intensity_neon`, `quant_neon`,
  `intensity_avx2`, `quant_avx2`), their dispatchers, and
  `common::checked_cast` were verified sound with no SIMD code changes
  needed. Two reachable panics on untrusted input were fixed: a Symphonia
  `u16` channel-count overflow while probing WAV/AIFF headers is now
  rejected by a `probe_hazard` preflight at all three probe sites with
  the typed errors release builds already reach, and tripping
  `MAX_OUTER_PASSES` in `qc_main_frame_slice` now returns a clean
  `QcError::QuantError` (mapped to `FrameFailed`) instead of panicking.
  Zero public API changes and zero output changes for valid inputs.
- **Docs and CI** (PRs #135, #137). Runnable crate-level doctests for
  both crates (a three-example `ferrite-aac` quickstart — VBR, CBR, and
  flush — compiled and executed, plus `aac-convert` entry-point examples
  checked under `cargo test --doc`); the workspace builds docs cleanly
  under `RUSTDOCFLAGS="-D warnings"`; and CI now runs automated
  `cargo-semver-checks` (pinned 0.52.0) against the published crates.io
  baseline for both `ferrite-aac` and `aac-convert`
  (`.github/workflows/semver-checks.yml`).
- **Migration from `1.0.0` is not required.** 1.1.0 is additive and
  semver-compatible: no API removed or changed incompatibly, encoder
  defaults unchanged (FPE with `tonality=1.0` + ATH@96, VBR-6 default,
  CBR opt-in, Q31 default-off for both perceptual models). For an
  unchanged ADTS or M4A configuration the only output difference from
  1.0.0 is the `Ferrite 1.1.0 (…)` version string in the M4A `©too` atom
  and the converter summary line. Full notes:
  [`rust/docs/releases/v1.1.0.md`](rust/docs/releases/v1.1.0.md).

## [1.0.0] - 2026-12-11

- **Semver-stable 1.0.0 public API** (PRs #127–#128), **FPE VBR-1..4
  perceptual tuning** (PRs #129–#130, #133), **CBR target-bitrate mode**
  (PR #131), and **profile-driven SIMD/hotspot speedups** (PR #132). The
  full 1.0.0 changelog entry is at the top of
  [`rust/docs/releases/v1.0.0.md`](rust/docs/releases/v1.0.0.md); releases
  before 1.0.0 are recorded in the per-release notes in
  `rust/docs/releases/`.
