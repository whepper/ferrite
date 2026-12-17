#!/usr/bin/env bash
# Run the Lane A self-contained ferrite-aac library suite. Extra arguments
# are forwarded to `cargo test` before `--lib` (for example
# `--release -p ferrite-aac`); run from `rust/`, as ci.yml does.
#
# The 14 external-artifact tests (Phase-1 oracle dumps, M55 C streams,
# m5a/IS-probe ADTS decode, retained IS probes) are `#[ignore]`d in source
# with their required env var/dir and lane, so a plain
# `cargo test -p ferrite-aac --lib` reports them ignored instead of failing
# or needing shell `--skip` filters. The Tier-B driver
# (rust/tools/run-reference-validation.sh) runs all 14 explicitly with
# `--include-ignored`; CI's decode-validation job runs the m5a and
# IS-probe ADTS subset that way too. Likewise, the other
# default-ignored decoder/oracle tests (crash recovery, WP-A traces, m9
# Tier-B suite, m511 profiling) are reported as ignored, not filtered, and
# run explicitly in their respective Tier-B/decode-validation jobs.
#
# The only remaining `--skip` list is the six `r21b_p0b_*` tests below:
# ci-baseline-monitor.sh runs each one individually and gates on its exact
# per-test verdict (OD-35), so they stay out of this batch command. The
# seventh monitor test, `probe_envelope::g1_probe_corpus_aggregate`, is
# deliberately NOT skipped (OD-33): drift is enforced in this batch too.
#
# This script is the single source for the ferrite-aac `--lib` batch used
# by ci.yml, avx2-native-validation.yml, publish.yml (via reusable
# ci.yml), and the macOS reference-platform hash job.
set -euo pipefail

exec cargo test --locked "$@" --lib -- \
    --skip aac_enc::fpe::tests::is_ms::gate_tests::r21b_p0b_aggregates_are_pinned \
    --skip aac_enc::fpe::tests::is_ms::gate_tests::r21b_p0b_canonical_evidence_is_emitted \
    --skip aac_enc::fpe::tests::is_ms::gate_tests::r21b_p0b_byte_baseline_is_pinned \
    --skip aac_enc::fpe::tests::is_ms::gate_tests::r21b_p0b_per_finding_evidence_is_complete_and_traceable \
    --skip aac_enc::fpe::tests::is_ms::gate_tests::r21b_p0b_stable_identifiers_are_unique_and_deterministic \
    --skip aac_enc::fpe::tests::is_ms::gate_tests::r21b_p0b_unsupported_frame_is_explicit
