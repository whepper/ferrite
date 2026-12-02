#!/usr/bin/env bash
# Classifier tests for ci-baseline-monitor.sh.
#
# Run from anywhere:
#   bash .github/scripts/tests/ci-baseline-monitor-classifier-test.sh
#
# The fixtures below are minimal reproductions of Rust 1.99.1 libtest output.
# Signature values are the real values captured from the current test suite
# (debug and release agree) and are deliberately duplicated here as the test
# oracle for the monitor's own signature table. Re-align this oracle in the
# same change that re-records a signature: a monitor pin re-record that leaves
# it behind silently fails the 'known signature' checks.

set -uo pipefail

script_dir=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# Dynamic path keeps this runnable from any directory; the sourced monitor is
# validated independently by the shellcheck invocation.
# shellcheck disable=SC1091
source "${script_dir}/../ci-baseline-monitor.sh"


tmpdir=$(mktemp -d)
trap 'rm -rf "$tmpdir"' EXIT

checks=0
failures=0

record_failure() {
    printf 'FAIL: %s\n' "$1" >&2
    failures=$((failures + 1))
}

assert_verdict() {
    local expected=$1
    local actual=$2
    local label=$3
    checks=$((checks + 1))
    if [[ "$actual" != "$expected" ]]; then
        record_failure "$label (expected '$expected', got '$actual')"
    fi
}

# Test|panic location|assertion context|observed left|pinned right
signatures=(
    'aac_enc::fpe::tests::is_ms::gate_tests::r21b_p0b_aggregates_are_pinned|src/aac_enc/fpe/tests/is_ms.rs:3467:9|agreeing frames|152|365'
    'aac_enc::fpe::tests::is_ms::gate_tests::r21b_p0b_canonical_evidence_is_emitted|src/aac_enc/fpe/tests/is_ms.rs:4041:9|evidence population|3138|30'
    'aac_enc::fpe::tests::is_ms::gate_tests::r21b_p0b_byte_baseline_is_pinned|src/aac_enc/fpe/tests/is_ms.rs:3970:13|sine-stereo: FPE ADTS byte length|3162|3147'
    'aac_enc::fpe::tests::is_ms::gate_tests::r21b_p0b_per_finding_evidence_is_complete_and_traceable|src/aac_enc/fpe/tests/is_ms.rs:3504:9|evidence population|3138|30'
    'aac_enc::fpe::tests::is_ms::gate_tests::r21b_p0b_stable_identifiers_are_unique_and_deterministic|src/aac_enc/fpe/tests/is_ms.rs:4083:9|evidence population|3138|30'
    'aac_enc::fpe::tests::is_ms::gate_tests::r21b_p0b_unsupported_frame_is_explicit|src/aac_enc/fpe/tests/is_ms.rs:3692:9|exactly one unsupported finding (F-01)|1330|1'
    'aac_enc::fpe::tests::probe_envelope::g1_probe_corpus_aggregate|src/aac_enc/fpe/tests/probe_envelope.rs:982:5|Class grouped-B count|47|3'
)

write_failure_log() {
    local file=$1
    local test_name=$2
    local location=$3
    local context=$4
    local observed=$5
    local pinned=$6

    {
        printf 'running 1 test\n'
        printf 'test %s ... FAILED\n\n' "$test_name"
        printf 'failures:\n\n'
        printf -- '---- %s stdout ----\n' "$test_name"
        printf "thread '%s' (12345) panicked at %s:\n" "$test_name" "$location"
        printf "assertion \`left == right\` failed: %s\n" "$context"
        printf '  left: %s\n' "$observed"
        printf ' right: %s\n' "$pinned"
        printf "note: run with \`RUST_BACKTRACE=1\` environment variable to display a backtrace\n\n"
        printf 'failures:\n    %s\n\n' "$test_name"
        printf 'test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 690 filtered out; finished in 0.01s\n'
    } >"$file"
}

write_pass_log() {
    local file=$1
    local test_name=$2

    {
        printf 'running 1 test\n'
        printf 'test %s ... ok\n\n' "$test_name"
        printf 'test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 690 filtered out; finished in 0.01s\n'
    } >"$file"
}

failure_log="$tmpdir/failure.log"
pass_log="$tmpdir/pass.log"

# 1-3: each known signature is accepted; altered observed or pinned values are not.
for signature in "${signatures[@]}"; do
    IFS='|' read -r test_name location context observed pinned <<< "$signature"
    stem="$tmpdir/${test_name##*::}"

    write_failure_log "${stem}-known.log" "$test_name" "$location" "$context" "$observed" "$pinned"
    assert_verdict "$EXPECTED_FAILURE_VERDICT" \
        "$(classify_log "$test_name" 101 "${stem}-known.log")" \
        "known signature: $test_name"

    write_failure_log "${stem}-observed.log" "$test_name" "$location" "$context" "$((observed + 1))" "$pinned"
    assert_verdict "$EXECUTION_ERROR_VERDICT" \
        "$(classify_log "$test_name" 101 "${stem}-observed.log")" \
        "altered observed value: $test_name"

    write_failure_log "${stem}-pinned.log" "$test_name" "$location" "$context" "$observed" "$((pinned + 1))"
    assert_verdict "$EXECUTION_ERROR_VERDICT" \
        "$(classify_log "$test_name" 101 "${stem}-pinned.log")" \
        "altered pinned value: $test_name"
done

# 4: nonzero exit with an unrelated assertion context is not expected.
test_name='aac_enc::fpe::tests::is_ms::gate_tests::r21b_p0b_aggregates_are_pinned'
write_failure_log "$failure_log" "$test_name" \
    'src/aac_enc/fpe/tests/is_ms.rs:3467:9' 'unrelated assertion' 152 365
assert_verdict "$EXECUTION_ERROR_VERDICT" \
    "$(classify_log "$test_name" 101 "$failure_log")" \
    'unrelated assertion context'

# 4b: identical numeric values and context are insufficient for another test.
canonical='aac_enc::fpe::tests::is_ms::gate_tests::r21b_p0b_canonical_evidence_is_emitted'
per_finding='aac_enc::fpe::tests::is_ms::gate_tests::r21b_p0b_per_finding_evidence_is_complete_and_traceable'
write_failure_log "$failure_log" "$canonical" \
    'src/aac_enc/fpe/tests/is_ms.rs:4041:9' 'evidence population' 3138 30
assert_verdict "$EXECUTION_ERROR_VERDICT" \
    "$(classify_log "$per_finding" 101 "$failure_log")" \
    'same context/values under a different test'

# 4c: the wrong source location is not the known signature.
write_failure_log "$failure_log" "$test_name" \
    'src/aac_enc/fpe/tests/is_ms.rs:9999:9' 'agreeing frames' 152 365
assert_verdict "$EXECUTION_ERROR_VERDICT" \
    "$(classify_log "$test_name" 101 "$failure_log")" \
    'wrong panic location'

# 4d: byte-baseline context is case/assertion specific, not just numbers.
byte_test='aac_enc::fpe::tests::is_ms::gate_tests::r21b_p0b_byte_baseline_is_pinned'
write_failure_log "$failure_log" "$byte_test" \
    'src/aac_enc/fpe/tests/is_ms.rs:3970:13' 'sine-stereo: Q31 ADTS byte length' 3162 3147
assert_verdict "$EXECUTION_ERROR_VERDICT" \
    "$(classify_log "$byte_test" 101 "$failure_log")" \
    'wrong byte-baseline assertion context'

# 5: crash/abort without a harness result is not expected.
{
    printf 'running 1 test\n'
    printf 'test %s ... FAILED\n\n' "$test_name"
    printf 'fatal runtime error: test process aborted\n'
} >"$failure_log"
assert_verdict "$EXECUTION_ERROR_VERDICT" \
    "$(classify_log "$test_name" 134 "$failure_log")" \
    'crash without libtest result'

# 6: missing test / filter mismatch is not expected.
{
    printf 'running 0 tests\n\n'
    printf 'test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 691 filtered out; finished in 0.00s\n'
} >"$failure_log"
assert_verdict "$EXECUTION_ERROR_VERDICT" \
    "$(classify_log "$test_name" 0 "$failure_log")" \
    'missing test / filter mismatch'

# 7: a genuine unexpected pass is reported, not treated as expected or an error.
write_pass_log "$pass_log" "$test_name"
assert_verdict "$UNEXPECTED_PASS_VERDICT" \
    "$(classify_log "$test_name" 0 "$pass_log")" \
    'unexpected pass'

# 8: malformed or incomplete harness output is not expected.
printf 'running 1 test\n' >"$failure_log"
assert_verdict "$EXECUTION_ERROR_VERDICT" \
    "$(classify_log "$test_name" 101 "$failure_log")" \
    'incomplete harness output'

printf 'running 1 test\ntest %s ... FAILED\n\ntest result: FAILED. 1 failed;\n' "$test_name" >"$failure_log"
assert_verdict "$EXECUTION_ERROR_VERDICT" \
    "$(classify_log "$test_name" 101 "$failure_log")" \
    'malformed test result line'

# 9: multiple test results in one invocation are not expected.
write_failure_log "$failure_log" "$test_name" \
    'src/aac_enc/fpe/tests/is_ms.rs:3467:9' 'agreeing frames' 152 365
printf 'test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 690 filtered out; finished in 0.01s\n' \
    >>"$failure_log"
assert_verdict "$EXECUTION_ERROR_VERDICT" \
    "$(classify_log "$test_name" 101 "$failure_log")" \
    'multiple test results'

# 9b: more than one test executing is not expected.
{
    printf 'running 2 tests\n'
    printf 'test %s ... FAILED\n' "$test_name"
    printf 'test aac_enc::fpe::tests::is_ms::gate_tests::some_other_test ... ok\n\n'
    printf 'test result: FAILED. 1 passed; 1 failed; 0 ignored; 0 measured; 689 filtered out; finished in 0.01s\n'
} >"$failure_log"
assert_verdict "$EXECUTION_ERROR_VERDICT" \
    "$(classify_log "$test_name" 101 "$failure_log")" \
    'multiple tests executing'

# 9c: duplicate panic blocks are not expected.
write_failure_log "$failure_log" "$test_name" \
    'src/aac_enc/fpe/tests/is_ms.rs:3467:9' 'agreeing frames' 152 365
printf "thread '%s' (12346) panicked at src/aac_enc/fpe/tests/is_ms.rs:3467:9:\n" "$test_name" \
    >>"$failure_log"
assert_verdict "$EXECUTION_ERROR_VERDICT" \
    "$(classify_log "$test_name" 101 "$failure_log")" \
    'duplicate panic block'

# 9d: exit status and harness status must agree.
write_failure_log "$failure_log" "$test_name" \
    'src/aac_enc/fpe/tests/is_ms.rs:3467:9' 'agreeing frames' 152 365
assert_verdict "$EXECUTION_ERROR_VERDICT" \
    "$(classify_log "$test_name" 0 "$failure_log")" \
    'failed test with zero exit status'

write_pass_log "$pass_log" "$test_name"
assert_verdict "$EXECUTION_ERROR_VERDICT" \
    "$(classify_log "$test_name" 101 "$pass_log")" \
    'passing test with nonzero exit status'

printf 'ci-baseline-monitor classifier tests: %d checks, %d failure(s)\n' "$checks" "$failures"

if (( failures > 0 )); then
    exit 1
fi
