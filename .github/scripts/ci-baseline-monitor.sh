#!/usr/bin/env bash
# ci-baseline-monitor.sh — keep the seven known R2.2 baseline divergences
# visible without making their historical assertions part of CI gating.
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
#   - EXPECTED BASELINE FAILURE
#   - UNEXPECTEDLY PASSING — BASELINE MAY HAVE CHANGED
#   - UNEXPECTED EXECUTION ERROR
#
# EXPECTED BASELINE FAILURE is deliberately narrow. It requires the exact
# test to be the only executed test, exactly one failure, a nonzero exit, and
# that test's own known assertion block: panic location, assertion context,
# observed (left) and pinned (right) values. Any other failure is unexpected.
#
# Exit status:
#   0 — all tests produced an allowed classification (expected failures and
#       unexpected passes are reported, but do not fail the workflow)
#   1 — at least one test was an unexpected execution error (build failure,
#       wrong test name, crash, ignored test, changed signature, etc.)
#
# This script never edits tests, assertions, baselines, or evidence.

set -uo pipefail

readonly EXPECTED_FAILURE_VERDICT='EXPECTED BASELINE FAILURE'
readonly UNEXPECTED_PASS_VERDICT='UNEXPECTEDLY PASSING — BASELINE MAY HAVE CHANGED'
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

# failure_signature_matches <log> <test> <location> <context> <observed> <pinned>
#
# Requires exactly one panic in the log and that it is the named test at the
# expected source location. The three lines following the panic line must be
# exactly the known assertion context and left/right values. This associates
# the numbers with the specific assertion instead of matching them anywhere
# in the output.
failure_signature_matches() {
    local log=$1
    local test_name=$2
    local location=$3
    local context=$4
    local observed=$5
    local pinned=$6
    local panic_count
    local panic_line
    local actual
    local expected

    panic_count=$(grep -c 'panicked at' "$log" || true)
    [[ "$panic_count" -eq 1 ]] || return 1

    # The thread-id parenthetical varies per run; require the exact test name
    # and source location, but allow that optional "(12345)" fragment.
    panic_count=$(grep -F "thread '${test_name}'" "$log" \
        | grep -cF " panicked at ${location}:" || true)
    [[ "$panic_count" -eq 1 ]] || return 1

    panic_line=$(grep -nF "thread '${test_name}'" "$log" \
        | grep -F " panicked at ${location}:" \
        | cut -d: -f1 || true)
    [[ -n "$panic_line" ]] || return 1

    actual=$(sed -n "$((panic_line + 1)),$((panic_line + 3))p" "$log")
    expected=$(printf "assertion \`left == right\` failed: %s\n  left: %s\n right: %s" \
        "$context" "$observed" "$pinned")
    [[ "$actual" == "$expected" ]]
}

# known_failure_signature <test> <log>
#
# Signatures below are taken from the real Rust 1.99.1 libtest output for the
# current test sources. A source change that moves or changes one of these
# assertions intentionally falls through to UNEXPECTED EXECUTION ERROR until
# the signature is reviewed.
#
# Signature review, 1 December 2026 - M4.4 downstream movement (PR #22): the
# owner-accepted M4.4 float threshold-spreading kernel moved the OBSERVED
# (left) values of five signatures below. Mechanism: the kernel's documented
# threshold-lane movement (realized maximum <= 1 stored LSB per band, as
# asserted by the M4.4 mirror-matrix test) propagates into downstream IS/MS
# band decisions and flips near-boundary decisions between the FPE float
# path and the Q31 reference. This is the downstream-movement limitation the
# owner acceptance (docs/fpe/assessment/M4.4-owner-acceptance-2026-12-01.md,
# Gate 4 corpus-widening evidence) accepted for M4.4; it is not a new defect.
# Only the observed left values were re-recorded from execution at the
# accepted merge tree; the values are identical on aarch64 and x86-64 (plain
# and AVX2 builds) and deterministic across repeat runs (verified twice per
# tree). The PINNED (right) values - the historical R2.1-B expectations -
# are NOT rebaselined; no test, assertion, tolerance, pin, gating step, or
# CI skip rule is touched. Attribution: reverting only the M4.4 spreading
# call site (back to Q31 delegation) restores every pre-M4.4 signature
# exactly (scratch-verified 2026-12-01).
#
# Signature review, 1 December 2026 - M5 downstream movement (PR #28, owner
# movement disposition granted in the project conversation, recorded per the
# OD-4 precedent): the OD-6-authorized M5 PCM-floor call-site swap moved the
# OBSERVED (left) values of all six r21b_p0b_* signatures below. Mechanism:
# the float floor stores round(max(T_f/16, pcm_f*2^(∓es))) at the single
# 05 §7 boundary where the Q31 kernel truncates (>>4 / >>es), moving stored
# thresholds by <= +1 LSB per band (recorded M5 law, M5 implementation
# report §5); that movement propagates into downstream IS/MS band decisions
# and flips near-boundary FPE-vs-Q31 decisions, as at M4.4. Old -> new
# observed (left) values, retained here as the adjacent history block (the
# pre-M5 values also remain in this table's git history, exactly as PR #23
# did); the PINNED (right) values are NOT rebaselined:
#   r21b_p0b_aggregates_are_pinned:            'agreeing frames' 348 -> 156 (pinned 365)
#   r21b_p0b_canonical_evidence_is_emitted:    'evidence population' 149 -> 3128 (pinned 30)
#   r21b_p0b_byte_baseline_is_pinned:          'sine-stereo: FPE ADTS byte length' 3140 -> 3128 (pinned 3147)
#   r21b_p0b_per_finding_evidence_is_complete_and_traceable: 'evidence population' 149 -> 3128 (pinned 30)
#   r21b_p0b_stable_identifiers_are_unique_and_deterministic: 'evidence population' 149 -> 3128 (pinned 30)
#   r21b_p0b_unsupported_frame_is_explicit:   'exactly one unsupported finding (F-01)' 37 -> 1328 (pinned 1)
#   (g1_probe_corpus_aggregate is unchanged: 47/3.)
# The new left values were re-recorded from execution at the M5 branch tree
# and are deterministic across repeat runs (verified twice). No test,
# assertion, tolerance, pin, gating step, or CI skip rule is touched; the
# 22-rule skip list is unchanged. Q31 remains the production default and
# numerical reference.
#
# Signature review, 2 December 2026 - M6 downstream movement (PR #32, owner
# movement disposition OD-8 granted in the project conversation, recorded
# per the OD-4 precedent): the OD-7-authorized M6 pre-echo float call-site
# swap moved the OBSERVED (left) values of all six r21b_p0b_* signatures
# below again. Mechanism: the M6 pre-echo value lane compares the m_nm1
# shift branch exactly in f64 (T*2^-(scaling+1) > cap) where the Q31 kernel
# compares the arithmetic-shift-truncated value (T >> (scaling+1) > cap),
# and stores the single 05 §7 boundary round-to-nearest image; the
# resulting stored-threshold movement (bounded per band by the cap/floor
# terms except across a flipped shift branch, up to 2^(scaling+1) LSB -
# the documented M6 law, M6 implementation report §5/§7) propagates into
# downstream IS/MS band decisions and flips near-boundary FPE-vs-Q31
# decisions, as at M4.4/M5. Old -> new observed (left) values, retained
# here as the adjacent history block (the pre-M5 and pre-M4.4 values also
# remain in this table's git history, exactly as PR #23 did); the PINNED
# (right) values are NOT rebaselined:
#   r21b_p0b_aggregates_are_pinned:            'agreeing frames' 156 -> 152 (pinned 365)
#   r21b_p0b_canonical_evidence_is_emitted:    'evidence population' 3128 -> 3138 (pinned 30)
#   r21b_p0b_byte_baseline_is_pinned:          'sine-stereo: FPE ADTS byte length' 3128 -> 3162 (pinned 3147; observed f_len=3162 f_hash=0x0b7a13e695cf6832)
#   r21b_p0b_per_finding_evidence_is_complete_and_traceable: 'evidence population' 3128 -> 3138 (pinned 30)
#   r21b_p0b_stable_identifiers_are_unique_and_deterministic: 'evidence population' 3128 -> 3138 (pinned 30)
#   r21b_p0b_unsupported_frame_is_explicit:   'exactly one unsupported finding (F-01)' 1328 -> 1330 (pinned 1)
#   (g1_probe_corpus_aggregate is unchanged: 47/3.)
# The new left values were re-recorded from execution at the M6 branch tree
# and are deterministic across repeat runs (verified twice). No test,
# assertion, tolerance, pin, gating step, or CI skip rule is touched; the
# 22-rule skip list is unchanged. Q31 remains the production default and
# numerical reference.
#
# Signature review, 2 December 2026 - OD-13 pin re-record (LINE NUMBERS ONLY;
# OD-13 granted 2 December 2026 by explicit owner statement in the project
# conversation, recorded per the OD-4 precedent, together with the owner's
# ratification of the OD-12 split default and of the six test-only lane
# naming edits in src/aac_enc/fpe/tests/is_ms.rs): those six test-only edits
# name their representation lane explicitly, adding four source lines above
# each affected assertion. No assertion, value, tolerance, pin, gating step,
# or CI skip rule changed, so only the six recorded panic LOCATIONS were
# re-recorded from execution on this tree. Old -> new locations, retained
# here as the adjacent history block (the old values also remain in this
# file's git history, exactly as PR #23 did); every observed (left) and
# pinned (right) value is unchanged:
#   r21b_p0b_aggregates_are_pinned:            is_ms.rs:3463:9 -> 3467:9 ('agreeing frames' 152/365)
#   r21b_p0b_canonical_evidence_is_emitted:    is_ms.rs:4037:9 -> 4041:9 ('evidence population' 3138/30)
#   r21b_p0b_byte_baseline_is_pinned:          is_ms.rs:3966:13 -> 3970:13 ('sine-stereo: FPE ADTS byte length' 3162/3147; observed f_len=3162 f_hash=0x0b7a13e695cf6832)
#   r21b_p0b_per_finding_evidence_is_complete_and_traceable: is_ms.rs:3500:9 -> 3504:9 ('evidence population' 3138/30)
#   r21b_p0b_stable_identifiers_are_unique_and_deterministic: is_ms.rs:4079:9 -> 4083:9 ('evidence population' 3138/30)
#   r21b_p0b_unsupported_frame_is_explicit:    is_ms.rs:3688:9 -> 3692:9 ('exactly one unsupported finding (F-01)' 1330/1)
#   (g1_probe_corpus_aggregate is unchanged: probe_envelope.rs:982:5, 47/3.)
# The monitor classifies all 7/7 signatures and exits 0 on this tree. The
# production default is FPE (OD-12); Q31 remains the selectable numerical
# reference.
#
# Signature review, 3 December 2026 - OD-17 pin re-record (M7.1 MS energies;
# OD-17 granted 3 December 2026 by explicit owner statement in the project
# conversation, recorded per the OD-4 precedent, together with the OD-16
# M7.1 implementation authorization): the M7.1 float MS energies move the
# downstream IS/MS evidence population and the near-boundary FPE-vs-Q31
# byte decisions. Old -> new observed (left) values, retained here as the
# adjacent history block (the M6 values above remain verbatim); the PINNED
# (right) values are NOT rebaselined:
#   r21b_p0b_aggregates_are_pinned:            'agreeing frames' 152 (unchanged; pinned 365)
#   r21b_p0b_canonical_evidence_is_emitted:    'evidence population' 3138 -> 3159 (pinned 30)
#   r21b_p0b_byte_baseline_is_pinned:          'sine-stereo: FPE ADTS byte length' 3162 -> 3217 (pinned 3147)
#   r21b_p0b_per_finding_evidence_is_complete_and_traceable: 'evidence population' 3138 -> 3159 (pinned 30)
#   r21b_p0b_stable_identifiers_are_unique_and_deterministic: 'evidence population' 3138 -> 3159 (pinned 30)
#   r21b_p0b_unsupported_frame_is_explicit:   'exactly one unsupported finding (F-01)' 1330 -> 1342 (pinned 1)
#   (g1_probe_corpus_aggregate is unchanged: 47/3.)
# The new left values were re-recorded from execution on the M7.1 branch
# tree; no test, assertion, tolerance, pin, gating step, or CI skip rule is
# touched. Q31 remains the selectable numerical reference.
#
# Signature review, 6 December 2026 - C1 seam-cleanup downstream movement
# (owner disposition 6 December 2026: the project conversation instruction
# "I follow your recommendations here", recorded per the OD-4 precedent,
# together with the recorded recommendation that the pre-echo history keep
# its stored 05 s7 image so the derived q31_tol envelope stays valid -- the
# differential corpus audit is green again, 0 value / 0 Ld). The
# single-boundary quantization in the FPE threshold chain (one
# fraction_to_stored per band per window instead of one per stage) moves the
# stored threshold lane by one LSB exactly on the bands whose intermediate
# rounding used to push them across the s7 boundary; that movement
# propagates into downstream IS/MS near-boundary decisions and the R2.2
# evidence population, as at M4.4/M5/M6/M7.1. Old -> new observed (left)
# values, retained here as the adjacent history block (the M7.1 values above
# remain verbatim); the PINNED (right) values are NOT rebaselined and the
# 22-rule skip list is unchanged:
#   r21b_p0b_aggregates_are_pinned:            'agreeing frames' 152 -> 154 (pinned 365)
#   r21b_p0b_canonical_evidence_is_emitted:    'evidence population' 3159 -> 3137 (pinned 30)
#   r21b_p0b_byte_baseline_is_pinned:          'sine-stereo: FPE ADTS byte length' 3217 (unchanged; pinned 3147;
#                                              observed f_hash 0xda6dff10b22d3949 unchanged. Two of the 15 pinned
#                                              streams change content at identical length: sine-stereo-44100
#                                              0x55c7654f5f9f4446 -> 0xbd60f32ca0fc7e46, probe-narrow-48k
#                                              0xa4fa76bf34bdb2e0 -> 0xe16050cb221b0682; the other 13 are
#                                              byte-identical, and all 15 Q31 q_len/q_hash values are unchanged.)
#   r21b_p0b_per_finding_evidence_is_complete_and_traceable: 'evidence population' 3159 -> 3137 (pinned 30)
#   r21b_p0b_stable_identifiers_are_unique_and_deterministic: 'evidence population' 3159 -> 3137 (pinned 30)
#   r21b_p0b_unsupported_frame_is_explicit:   'exactly one unsupported finding (F-01)' 1342 -> 1336 (pinned 1)
#   (g1_probe_corpus_aggregate is unchanged: 47/3.)
# The new left values were re-recorded from execution on the seam-cleanup
# branch tree and are deterministic across repeat runs; the probe-corpus
# aggregate rows it prints are byte-identical to the pre-change tree on both
# x86-64 hosts. No test, assertion, tolerance, pin, gating step, or CI skip
# rule is touched. Q31 remains the selectable numerical reference.
known_failure_signature() {
    local test_name=$1
    local log=$2

    case "$test_name" in
        'aac_enc::fpe::tests::is_ms::gate_tests::r21b_p0b_aggregates_are_pinned')
            failure_signature_matches "$log" "$test_name" \
                'src/aac_enc/fpe/tests/is_ms.rs:3467:9' \
                'agreeing frames' 154 365
            ;;
        'aac_enc::fpe::tests::is_ms::gate_tests::r21b_p0b_canonical_evidence_is_emitted')
            failure_signature_matches "$log" "$test_name" \
                'src/aac_enc/fpe/tests/is_ms.rs:4041:9' \
                'evidence population' 3137 30
            ;;
        'aac_enc::fpe::tests::is_ms::gate_tests::r21b_p0b_byte_baseline_is_pinned')
            failure_signature_matches "$log" "$test_name" \
                'src/aac_enc/fpe/tests/is_ms.rs:3970:13' \
                'sine-stereo: FPE ADTS byte length' 3217 3147
            ;;
        'aac_enc::fpe::tests::is_ms::gate_tests::r21b_p0b_per_finding_evidence_is_complete_and_traceable')
            failure_signature_matches "$log" "$test_name" \
                'src/aac_enc/fpe/tests/is_ms.rs:3504:9' \
                'evidence population' 3137 30
            ;;
        'aac_enc::fpe::tests::is_ms::gate_tests::r21b_p0b_stable_identifiers_are_unique_and_deterministic')
            failure_signature_matches "$log" "$test_name" \
                'src/aac_enc/fpe/tests/is_ms.rs:4083:9' \
                'evidence population' 3137 30
            ;;
        'aac_enc::fpe::tests::is_ms::gate_tests::r21b_p0b_unsupported_frame_is_explicit')
            failure_signature_matches "$log" "$test_name" \
                'src/aac_enc/fpe/tests/is_ms.rs:3692:9' \
                'exactly one unsupported finding (F-01)' 1336 1
            ;;
        'aac_enc::fpe::tests::probe_envelope::g1_probe_corpus_aggregate')
            failure_signature_matches "$log" "$test_name" \
                'src/aac_enc/fpe/tests/probe_envelope.rs:982:5' \
                'Class grouped-B count' 47 3
            ;;
        *)
            return 1
            ;;
    esac
}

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
            && "$result_line" == 'test result: ok. 1 passed; 0 failed; 0 ignored;'* ]]; then
            printf '%s\n' "$UNEXPECTED_PASS_VERDICT"
        else
            printf '%s\n' "$EXECUTION_ERROR_VERDICT"
        fi
        return
    fi

    if [[ "$test_line" == "test ${test_name} ... FAILED" \
        && "$result_line" == 'test result: FAILED. 0 passed; 1 failed; 0 ignored;'* ]] \
        && known_failure_signature "$test_name" "$log"; then
        printf '%s\n' "$EXPECTED_FAILURE_VERDICT"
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
    local unexpected_passes=0
    local test_name
    local log
    local status
    local verdict
    local annotation
    local details

    mkdir -p "$log_dir"

    if [[ -n "$summary" ]]; then
        {
            echo '## R2.2 baseline monitor (informational)'
            echo
            echo 'These seven known baseline divergences are excluded from the gating'
            echo 'test command and executed individually here. An expected failure must'
            echo "carry that test's exact known assertion signature. Execution errors"
            echo 'gate; an unexpectedly passing test does not authorize a baseline update.'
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
            "$EXPECTED_FAILURE_VERDICT")
                annotation='notice'
                ;;
            "$UNEXPECTED_PASS_VERDICT")
                annotation='warning'
                unexpected_passes=$((unexpected_passes + 1))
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

    if (( execution_errors > 0 )); then
        printf 'ci-baseline-monitor: %d test(s) did not match an allowed classification\n' \
            "$execution_errors" >&2
        exit 1
    fi

    printf 'ci-baseline-monitor: all %d tests matched an allowed classification (%d unexpectedly passing)\n' \
        "${#tests[@]}" "$unexpected_passes"
}

# Allow the classifier tests to source the functions without running a monitor.
if [[ "${BASH_SOURCE[0]}" == "$0" ]]; then
    main "$@"
fi
