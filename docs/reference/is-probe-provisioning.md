# IS-probe provisioning (Tier-B gap 5)

Lane B's only remaining gap after §3.14 is the two intensity-stereo probe
tests, which skip without maintainer-supplied inputs
(`TIERB_SKIP … missing_env=IS_PROBE_WAV[,IS_C_ORACLE]`, driver exit 2
INCOMPLETE by its documented skip semantics — not a failure). This note
specifies exactly what to supply so a provisioned run can go green.

## Required inputs

| Variable | What it must be |
|---|---|
| `IS_PROBE_WAV` | Path to a retained 16-bit PCM WAV file (`RIFF`/`WAVE`, format tag 1, 16 bits; stereo). The harness runs it at 48 kHz (`run_at(48000, …)`), so the file must be a 48 kHz stereo WAV with at least 96 × 1024 samples per channel (frames up to 95 are referenced). The file *stem* selects pinned expectations (see below). |
| `IS_C_ORACLE` | Path to an `enc_oracle` binary built from the pinned reference checkout (same pin as Lane B: `f14ad40a574a4132df947d15e9fb14bee91cc8a5`). Build with the driver's exact Stage 2 command, run with the reference checkout as CWD: `c++ -std=c++11 -O2 -I cpp/libAACenc/src -I cpp/libFDK/include -I cpp/libSYS/include -I cpp/libMpegTPEnc/include -I . tools/enc-oracle/enc_oracle.cpp wavreader.c -L <ref-build> -lfdk-aac -Wl,-rpath,<ref-build> -o <ref-build>/enc_oracle`. |
| `IS_PROBE_OUT` (optional) | Output path for the per-frame IS digest dump (`{frame} {is_bands} {digest}` per line). Diagnostic only. |

The oracle is invoked as `enc_oracle <wav> <dump>` and must exit 0.
The dump must contain `FRAME <n> CH <c>` headers with `ISB` / `ISS`
integer vectors (channel 1) and an `MSD <digest> …` line per frame —
the same block layout the S1 oracle dumps use.

## Recognized probe stems and pinned expectations

The WAV file stem (basename without extension) selects hard-coded
expectations in `stream_driver.rs` (`expected_residual`,
`known_scale_frame`, `expected_scale_mismatches`,
`expected_scale_positions`, `expected_scale_compared`,
`expected_band_sets`). Only these stems have expectations; any other
stem runs with zero pinned residuals (every mismatch fails loudly):

- `noise-like-in-phase`, `noise-like-out-phase`
- `tones-in-phase`, `tones-out-phase`
- `narrowband-in-phase`, `narrowband-out-phase`

Expectations pin exact IS band sets per frame, exact scale-mismatch
positions (74 tuples captured from the retained-oracle evidence run
F05), and frame allowlists — e.g. `tones-in-phase` expects 38 scale
mismatches at fixed `(frame, band)` positions and band sets
`(2043, 2016)`. **Supply the exact retained bytes: the expectations
are content-pinned, so a regenerated or substituted WAV with the same
stem will fail loudly on changed band sets.** There is no
in-repo pin, hash, or copy of these files (validation-lanes §1.4
gap 5); record the sha256 of whatever is provisioned on its first
Tier-B run.

## Consuming tests

- `aac_enc::stream_driver::is_integration_tests::intensity_probe_wav_parity`
  (needs `IS_PROBE_WAV`): runs the full encoder over the WAV, prints
  `IS_PROBE_WAV {path}: frames=… is_frames=… is_bands=… books15=…`.
  Informational census; fails only on harness errors.
- `aac_enc::stream_driver::is_integration_tests::intensity_probe_c_oracle_parity`
  (needs both): replays `enc_oracle` on the WAV and asserts per-frame
  IS band-set equality against pinned residuals, plus scale-mismatch
  positions/counts per stem. This is the binding Tier-B check.

## Validation procedure

```sh
IS_PROBE_WAV=/path/to/<stem>.wav IS_C_ORACLE=/path/to/enc_oracle \
  cargo test --locked -p ferrite-aac --lib -- --exact \
  aac_enc::stream_driver::is_integration_tests::intensity_probe_c_oracle_parity \
  --nocapture
```

and the same with `intensity_probe_wav_parity` (needs only
`IS_PROBE_WAV`). Both must pass with no `TIERB_SKIP` line. Then run
the full driver (`run-reference-validation.sh --validate`); the two
IS entries move from skipped to passed, and a fully green run exits 0.

## Acceptance

Both tests PASS (exact band-set equality, or the pinned residual
positions/counts where the stem declares them). A same-count mismatch
on a *different* band, or any unlisted residual, fails — by design,
so future MS/IS regressions cannot hide behind the pins. On the
first provisioned run, record the WAV sha256 values and the
`enc_oracle` SHA-256 in the validation-lanes §3 record alongside the
driver counts.
