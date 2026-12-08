#!/usr/bin/env bash
# ci-baseline-monitor.sh — keep the seven re-recorded R2.2 baseline assertions
# visible as individual, gating checks.
#
# **OD-35 (2026-12-13, owner-granted):** these seven tests were the documented
# R2.2 baseline *divergences*; the FPE Phase 2 P2.2 re-record brings every pin
# onto the current tree, so all seven now pass. The monitor's expectation
# therefore flips from "expected baseline failure, exact signature" to
# "expected re-recorded baseline pass, drift gates". Any future movement is an
# UNEXPECTED BASELINE DRIFT (a gating error), which is the OD-33 lesson applied
# to all seven: drift must be loud in CI. The complete historical signature
# table is retained verbatim below the verdict constants.
#
# Usage (from rust/, the workflows' default working directory):
#   ci-baseline-monitor.sh [cargo test options...]
#
# Examples:
#   ci-baseline-monitor.sh
#   ci-baseline-monitor.sh --release -p ferrite-aac
#
# Each test is run individually with its exact full libtest path. The script
# records the exit status and output, then reports one of:
#   - EXPECTED RE-RECORDED BASELINE PASS
#   - UNEXPECTED BASELINE DRIFT
#   - UNEXPECTED EXECUTION ERROR
#
# EXPECTED BASELINE PASS is deliberately narrow too. It requires the exact
# test to be the only executed test, exactly one `ok` status line, and exactly
# one `test result: ok. 1 passed; 0 failed;` line. A failing test is
# UNEXPECTED BASELINE DRIFT; malformed output, a build failure, a wrong test
# name, a crash, or a changed filter is an UNEXPECTED EXECUTION ERROR.
#
# Exit status:
#   0 — all seven tests passed and were classified individually
#   1 — at least one test drifted or did not match an allowed classification
#       (build failure, wrong test name, crash, ignored test, drift, etc.)
#
# This script never edits tests, assertions, baselines, or evidence.

set -uo pipefail

readonly EXPECTED_PASS_VERDICT='EXPECTED RE-RECORDED BASELINE PASS'
readonly BASELINE_DRIFT_VERDICT='UNEXPECTED BASELINE DRIFT'
readonly EXECUTION_ERROR_VERDICT='UNEXPECTED EXECUTION ERROR'

readonly tests=(
    'aac_enc::fpe::tests::is_ms::gate_tests::r21b_p0b_aggregates_are_pinned'
    'aac_enc::fpe::tests::is_ms::gate_tests::r21b_p0b_canonical_evidence_is_emitted'
    'aac_enc::fpe::tests::is_ms::gate_tests::r21b_p0b_byte_baseline_is_pinned'
    'aac_enc::fpe::tests::is_ms::gate_tests::r21b_p0b_per_finding_evidence_is_complete_and_traceable'
    'aac_enc::fpe::tests::is_ms::gate_tests::r21b_p0b_stable_identifiers_are_unique_and_deterministic'
    'aac_enc::fpe::tests::is_ms::gate_tests::r21b_p0b_unsupported_frame_is_explicit'
    'aac_enc::fpe::tests::probe_envelope::g1_probe_corpus_aggregate'
)

# expected_pass_signature <log>
#
# OD-35 (2026-12-13). The seven tests below were the documented R2.2 baseline
# divergences; P2.2's re-record puts every pin onto the current tree, so the
# monitor now asserts each one *passes* instead of matching a failure
# signature. The structural requirements are unchanged: exactly one test
# executed, exactly one `ok` status line for that test, exactly one
# `test result: ok. 1 passed; 0 failed;` line. Any panic in the log is a drift,
# not an allowance.
expected_pass_signature() {
    local log=$1
    local panic_count

    panic_count=$(grep -c 'panicked at' "$log" || true)
    [[ "$panic_count" -eq 0 ]] || return 1
}

# single_panic_block <test> <log>
#
# A drift report must be attributable to exactly one panic from the named test;
# a duplicated or multiply-reported block is an execution error, exactly as it
# was when this function lived inside `failure_signature_matches`.
single_panic_block() {
    local test_name=$1
    local log=$2
    local panic_count

    panic_count=$(grep -c 'panicked at' "$log" || true)
    [[ "$panic_count" -eq 1 ]] || return 1

    panic_count=$(grep -F "thread '${test_name}'" "$log" | grep -c ' panicked at ' || true)
    [[ "$panic_count" -eq 1 ]] || return 1
}

# ---------------------------------------------------------------------------
# OD-35 (2026-12-13) ARCHIVE — the superseded failure-signature table.
#
# Every observed/pinned pair the monitor matched before this re-record is kept
# here verbatim so the divergence history stays legible. These are no longer
# accepted classifications: a failing test now reports UNEXPECTED BASELINE
# DRIFT. Historical source locations predate the OD-35 edit pass (each moved by
# the dated comments added in the same change), which is why the archive is
# documentation rather than a match table.
#
#   r21b_p0b_aggregates_are_pinned
#     src/aac_enc/fpe/tests/is_ms.rs:3467:9  'agreeing frames' 154 365
#   r21b_p0b_canonical_evidence_is_emitted
#     src/aac_enc/fpe/tests/is_ms.rs:4041:9  'evidence population' 3137 30
#   r21b_p0b_byte_baseline_is_pinned
#     src/aac_enc/fpe/tests/is_ms.rs:3970:13  'sine-stereo: FPE ADTS byte length' 3217 3147
#   r21b_p0b_per_finding_evidence_is_complete_and_traceable
#     src/aac_enc/fpe/tests/is_ms.rs:3504:9  'evidence population' 3137 30
#   r21b_p0b_stable_identifiers_are_unique_and_deterministic
#     src/aac_enc/fpe/tests/is_ms.rs:4083:9  'evidence population' 3137 30
#   r21b_p0b_unsupported_frame_is_explicit
#     src/aac_enc/fpe/tests/is_ms.rs:3692:9  'exactly one unsupported finding (F-01)' 1336 1
#   g1_probe_corpus_aggregate
#     src/aac_enc/fpe/tests/probe_envelope.rs:982:5  'Class grouped-B count' 47 3
#
# Earlier rows in this table's history (PR #23 / M4.4 152/365, M5 156/365 and
# 3128, OD-17 3159 and 3217, C1 3137 and 1336) remain in this file's git
# history exactly as each of those reviews recorded them.
# ---------------------------------------------------------------------------

# classify_log <test> <exit-status> <log>
#
# Prints exactly one verdict. Anything malformed, unassociated, duplicated,
# or different from the known per-test signature is an execution error.
classify_log() {
    local test_name=$1
    local status=$2
    local log=$3
    local result_count
    local running_count
    local status_line_count
    local running_line
    local test_line
    local result_line

    if [[ ! -f "$log" ]]; then
        printf '%s\n' "$EXECUTION_ERROR_VERDICT"
        return
    fi

    result_count=$(grep -c '^test result:' "$log" || true)
    running_count=$(grep -cE '^running [0-9]+ tests?$' "$log" || true)
    status_line_count=$(grep -cE '^test .+ \.\.\. (ok|FAILED|ignored)$' "$log" || true)
    if [[ "$result_count" -ne 1 || "$running_count" -ne 1 || "$status_line_count" -ne 1 ]]; then
        printf '%s\n' "$EXECUTION_ERROR_VERDICT"
        return
    fi

    running_line=$(grep -m1 -E '^running [0-9]+ tests?$' "$log")
    if [[ "$running_line" != 'running 1 test' ]]; then
        printf '%s\n' "$EXECUTION_ERROR_VERDICT"
        return
    fi

    test_line=$(grep -m1 -F "test ${test_name} ... " "$log")
    result_line=$(grep -m1 '^test result:' "$log")

    if [[ "$status" -eq 0 ]]; then
        if [[ "$test_line" == "test ${test_name} ... ok" \
            && "$result_line" == 'test result: ok. 1 passed; 0 failed; 0 ignored;'* ]] \
            && expected_pass_signature "$log"; then
            printf '%s\n' "$EXPECTED_PASS_VERDICT"
        else
            printf '%s\n' "$EXECUTION_ERROR_VERDICT"
        fi
        return
    fi

    # OD-35: a failure is no longer an allowed classification. It has to look
    # like a real libtest failure to be reported as drift rather than as an
    # execution error (build break, wrong filter, crash).
    if [[ "$test_line" == "test ${test_name} ... FAILED" \
        && "$result_line" == 'test result: FAILED. 0 passed; 1 failed; 0 ignored;'* ]] \
        && single_panic_block "$test_name" "$log"; then
        printf '%s\n' "$BASELINE_DRIFT_VERDICT"
    else
        printf '%s\n' "$EXECUTION_ERROR_VERDICT"
    fi
}

main() {
    if [[ ! -f Cargo.toml ]]; then
        printf 'ci-baseline-monitor: run from rust/ (Cargo.toml not found)\n' >&2
        exit 1
    fi

    local log_dir="${LOG_DIR:-${RUNNER_TEMP:-/tmp}/ci-baseline-monitor}"
    local summary="${GITHUB_STEP_SUMMARY:-}"
    local execution_errors=0
    local baseline_drifts=0
    local test_name
    local log
    local status
    local verdict
    local annotation
    local details

    mkdir -p "$log_dir"

    if [[ -n "$summary" ]]; then
        {
            echo '## R2.2 baseline monitor (OD-35 re-recorded)'
            echo
            echo 'These seven baseline assertions are executed individually here. OD-35'
            echo '(2026-12-13) re-recorded every pin onto the current tree, so each test'
            echo 'must pass; any drift or execution error is a gating failure.'
            echo
        } >> "$summary"
    fi

    for test_name in "${tests[@]}"; do
        log="$log_dir/${test_name##*::}.log"

        echo "::group::baseline monitor: $test_name"
        # A failing test is expected; `set -e` is deliberately not enabled.
        cargo test --locked "$@" --lib -- --exact "$test_name" >"$log" 2>&1
        status=$?
        cat "$log"
        echo '::endgroup::'

        verdict=$(classify_log "$test_name" "$status" "$log")

        case "$verdict" in
            "$EXPECTED_PASS_VERDICT")
                annotation='notice'
                ;;
            "$BASELINE_DRIFT_VERDICT")
                annotation='error'
                baseline_drifts=$((baseline_drifts + 1))
                ;;
            *)
                annotation='error'
                execution_errors=$((execution_errors + 1))
                ;;
        esac

        # Assertion left/right values are the observed-versus-pinned divergence.
        # Keep them first so long R21B-BASELINE summaries cannot crowd them out;
        # the R21B lines remain useful context where no left/right assertion exists.
        details=$(
            {
                grep -E 'panicked at|assertion|^[[:space:]]+left:|^[[:space:]]+right:' "$log" | head -n 8 || true
                grep -E '^R21B' "$log" | head -n 6 || true
                grep -m1 'test result:' "$log" || true
            } | head -n 20
        )
        # For build/runner errors there is no assertion block; show the tail so
        # the failure is visible in the step summary as well as the step log.
        if [[ "$annotation" == 'error' ]]; then
            details=$(tail -n 12 "$log")
        fi

        printf '%s: %s\n' "$verdict" "$test_name"
        if [[ -n "$details" ]]; then
            printf '%s\n' "$details"
        fi
        echo "::${annotation} title=R2.2 baseline monitor::${verdict}: ${test_name}"

        if [[ -n "$summary" ]]; then
            {
                echo "### $verdict"
                echo
                echo "\`$test_name\`"
                echo
                if [[ -n "$details" ]]; then
                    echo '```text'
                    printf '%s\n' "$details"
                    echo '```'
                    echo
                fi
            } >> "$summary"
        fi
    done

    if (( execution_errors > 0 || baseline_drifts > 0 )); then
        printf 'ci-baseline-monitor: %d drifted test(s), %d execution error(s)\n' \
            "$baseline_drifts" "$execution_errors" >&2
        exit 1
    fi

    printf 'ci-baseline-monitor: all %d re-recorded baselines pass\n' "${#tests[@]}"
}

# Allow the classifier tests to source the functions without running a monitor.
if [[ "${BASH_SOURCE[0]}" == "$0" ]]; then
    main "$@"
fi
