#!/usr/bin/env bash
# Run the Lane A self-contained ferrite-aac library suite with the shared
# external-artifact/Tier-B skip list (14 filtered tests plus the six
# monitor-only r21b_p0b tests). Extra arguments are forwarded to
# `cargo test` before `--lib` (for example `--release -p ferrite-aac`).
# Default-ignored decoder/oracle tests (crash recovery, WP-A traces, m9
# Tier-B suite, m511 profiling) are reported as ignored, not filtered, and
# run explicitly in their respective Tier-B/decode-validation jobs.
#
# This is the single source for the Tier-A skip list used by ci.yml,
# avx2-native-validation.yml, and the macOS reference-platform hash job.
# Keep the seven monitor tests named in .github/scripts/ci-baseline-monitor.sh
# out of the batch; the monitor runs each individually and gates drift.
set -euo pipefail

exec cargo test --locked "$@" --lib -- \
    --skip m5a_decode_check \
    --skip m55_streams_match_c_reference \
    --skip phase1_frontend_agreement_sine_f5 \
    --skip phase1e_sine_f5_band16_residue \
    --skip phase1e_onset_f24_bands_causality \
    --skip phase1f_multitone_f1_no_live_divergence \
    --skip phase1f_stepdown_f1_no_live_divergence \
    --skip phase1g_long_flips_residue \
    --skip phase1i_sine44_f5_tier_b \
    --skip phase1i_multitone_f5_tier_b \
    --skip phase1_full_stream_parity \
    --skip intensity_probe_c_oracle_parity \
    --skip intensity_probe_wav_parity \
    --skip intensity_probe_adts_decodes \
    --skip aac_enc::fpe::tests::is_ms::gate_tests::r21b_p0b_aggregates_are_pinned \
    --skip aac_enc::fpe::tests::is_ms::gate_tests::r21b_p0b_canonical_evidence_is_emitted \
    --skip aac_enc::fpe::tests::is_ms::gate_tests::r21b_p0b_byte_baseline_is_pinned \
    --skip aac_enc::fpe::tests::is_ms::gate_tests::r21b_p0b_per_finding_evidence_is_complete_and_traceable \
    --skip aac_enc::fpe::tests::is_ms::gate_tests::r21b_p0b_stable_identifiers_are_unique_and_deterministic \
    --skip aac_enc::fpe::tests::is_ms::gate_tests::r21b_p0b_unsupported_frame_is_explicit
