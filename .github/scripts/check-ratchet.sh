#!/usr/bin/env bash
# check-ratchet.sh — fmt/Clippy ratchet for Ferrite.
#
# Recomputes deterministic drift counts and fails (exit 1) only if a
# count has INCREASED relative to .github/ratchet-baseline.txt.
# Decreases pass (with a hint to lower the baseline in the same PR);
# unchanged counts pass. Exit 2 is a tooling error (missing baseline
# value, cargo/clippy failure), never a drift verdict.
#
# Why a ratchet and not a clean gate: pre-existing fmt drift, if fixed
# with one big-bang `cargo fmt`, would shift line numbers across the
# tree and break panic-location pins. The ratchet freezes today's
# counts so drift cannot grow, while burn-down proceeds file by file
# (see docs/validation-lanes.md section 8).
#
# Counting methods (deterministic; keep in sync with the baseline
# file header and docs/validation-lanes.md section 8):
#
#   fmt:
#     (cd rust && CARGO_TERM_COLOR=never cargo fmt --all -- --check)
#     count = lines matching '^Diff in ' in the combined output
#     (one per rustfmt diff hunk; exit 1 from --check just means
#     drift exists and is expected while the count is above zero).
#
#   clippy, libraries only:
#     (cd rust && CARGO_TERM_COLOR=never cargo clippy --locked \
#         -p ferrite-aac -p aac-convert --lib --message-format=short)
#     ferrite-aac warnings  = lines matching '^src/.*:[0-9]+:[0-9]+: warning: '
#     aac-convert warnings  = lines matching '^convert/src/.*:[0-9]+:[0-9]+: warning: '
#     One combined invocation attributes each warning by its path
#     prefix, so the ferrite-aac warnings that a standalone
#     `-p aac-convert --lib` run also reports (it checks its
#     ferrite-aac dependency) are not double-counted. Scope is the
#     two shipped libraries only: no bins, tests, examples, or
#     --all-targets. The counts match the per-package
#     "generated N warnings" summaries Cargo prints for the same runs.
#
# Usage (from any directory):
#   .github/scripts/check-ratchet.sh [--baseline <file>]
#   --baseline overrides the default .github/ratchet-baseline.txt
#   (used by the negative test with a lowered temporary copy).
#
# Dependencies: bash, cargo (with rustfmt and clippy components, as
# pinned by rust-toolchain.toml), and grep/sed/sort from PATH.
set -uo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/../.." && pwd)"
BASELINE_PATH="$REPO_ROOT/.github/ratchet-baseline.txt"

usage() {
    printf 'usage: %s [--baseline <file>]\n' "$(basename -- "$0")"
}

while [ "$#" -gt 0 ]; do
    case "$1" in
        -h|--help)
            usage
            exit 0
            ;;
        --baseline)
            [ "$#" -ge 2 ] || { usage >&2; exit 2; }
            case "$2" in
                /*) BASELINE_PATH="$2" ;;
                *) BASELINE_PATH="$PWD/$2" ;;
            esac
            shift 2
            ;;
        *)
            printf 'check-ratchet: unknown argument: %s\n' "$1" >&2
            usage >&2
            exit 2
            ;;
    esac
done

fail_tooling() {
    printf 'check-ratchet: TOOLING ERROR: %s\n' "$1" >&2
    exit 2
}

command -v cargo >/dev/null 2>&1 || fail_tooling "cargo not found on PATH"
[ -f "$BASELINE_PATH" ] || fail_tooling "baseline file not found: $BASELINE_PATH"
[ -d "$REPO_ROOT/rust" ] || fail_tooling "workspace directory not found: $REPO_ROOT/rust"

# Read one integer KEY=<non-negative int> value from the baseline.
# The baseline is only grepped, never sourced.
baseline_value() {
    local key="$1" value
    value="$(grep -E "^${key}=" "$BASELINE_PATH" 2>/dev/null | tail -n 1 | cut -d= -f2- | tr -d ' \t\r' || true)"
    case "$value" in
        ''|*[!0-9]*)
            fail_tooling "baseline $BASELINE_PATH lacks a valid ${key}=<count> line"
            ;;
    esac
    printf '%s\n' "$value"
}

# baseline_value runs in a subshell via $(); fail_tooling inside it
# exits only that subshell, so propagate its status with `|| exit 2`.
FMT_BASELINE="$(baseline_value FMT_DIFF_HUNKS)" || exit 2
CLIPPY_FERRITE_BASELINE="$(baseline_value CLIPPY_FERRITE_AAC_LIB_WARNINGS)" || exit 2
CLIPPY_CONVERT_BASELINE="$(baseline_value CLIPPY_AAC_CONVERT_LIB_WARNINGS)" || exit 2

WORK_DIR="$(mktemp -d "${TMPDIR:-/tmp}/ferrite-ratchet.XXXXXX")" \
    || fail_tooling "cannot create a temporary directory"
trap 'rm -rf -- "$WORK_DIR"' EXIT

export CARGO_TERM_COLOR=never

# --- fmt -------------------------------------------------------------
FMT_LOG="$WORK_DIR/fmt.log"
fmt_status=0
(cd "$REPO_ROOT/rust" && cargo fmt --all -- --check) >"$FMT_LOG" 2>&1 || fmt_status=$?
if [ "$fmt_status" -gt 1 ]; then
    cat "$FMT_LOG" >&2
    fail_tooling "cargo fmt --all -- --check exited $fmt_status (expected 0 or 1)"
fi
FMT_COUNT="$(grep -c '^Diff in ' "$FMT_LOG" || true)"
# Informational only (not gated): unique files carrying drift.
grep '^Diff in ' "$FMT_LOG" | sed -E 's/^Diff in //; s/:[0-9]+:$//' | sort -u \
    >"$WORK_DIR/fmt-files.txt" || true
FMT_FILE_COUNT="$(grep -c . "$WORK_DIR/fmt-files.txt" || true)"

# --- clippy (both workspace libraries, one invocation) ---------------
CLIPPY_LOG="$WORK_DIR/clippy.log"
clippy_status=0
(cd "$REPO_ROOT/rust" && cargo clippy --locked -p ferrite-aac -p aac-convert \
    --lib --message-format=short) >"$CLIPPY_LOG" 2>&1 || clippy_status=$?
if [ "$clippy_status" -ne 0 ]; then
    cat "$CLIPPY_LOG" >&2
    fail_tooling "cargo clippy exited $clippy_status"
fi
CLIPPY_FERRITE_COUNT="$(grep -Ec '^src/.*:[0-9]+:[0-9]+: warning: ' "$CLIPPY_LOG" || true)"
CLIPPY_CONVERT_COUNT="$(grep -Ec '^convert/src/.*:[0-9]+:[0-9]+: warning: ' "$CLIPPY_LOG" || true)"

# --- compare ---------------------------------------------------------
printf 'Ferrite fmt/Clippy ratchet (baseline: %s)\n' "$BASELINE_PATH"
printf '  fmt diff hunks (cargo fmt --all -- --check, in %s file(s)): %s (baseline %s, delta %+d)\n' \
    "$FMT_FILE_COUNT" "$FMT_COUNT" "$FMT_BASELINE" "$((FMT_COUNT - FMT_BASELINE))"
printf '  clippy ferrite-aac lib warnings:  %s (baseline %s, delta %+d)\n' \
    "$CLIPPY_FERRITE_COUNT" "$CLIPPY_FERRITE_BASELINE" "$((CLIPPY_FERRITE_COUNT - CLIPPY_FERRITE_BASELINE))"
printf '  clippy aac-convert lib warnings:  %s (baseline %s, delta %+d)\n' \
    "$CLIPPY_CONVERT_COUNT" "$CLIPPY_CONVERT_BASELINE" "$((CLIPPY_CONVERT_COUNT - CLIPPY_CONVERT_BASELINE))"

failures=0
decreased=0
check_one() {
    # $1 label, $2 actual, $3 baseline
    local delta="$(( $2 - $3 ))"
    if [ "$delta" -gt 0 ]; then
        printf 'RATCHET FAIL: %s increased by %d (%s -> %s)\n' "$1" "$delta" "$3" "$2" >&2
        failures=$((failures + 1))
    elif [ "$delta" -lt 0 ]; then
        printf 'note: %s decreased by %d (%s -> %s)\n' "$1" "$((-delta))" "$3" "$2"
        decreased=$((decreased + 1))
    fi
}
check_one "fmt diff hunks" "$FMT_COUNT" "$FMT_BASELINE"
check_one "clippy ferrite-aac lib warnings" "$CLIPPY_FERRITE_COUNT" "$CLIPPY_FERRITE_BASELINE"
check_one "clippy aac-convert lib warnings" "$CLIPPY_CONVERT_COUNT" "$CLIPPY_CONVERT_BASELINE"

if [ "$failures" -gt 0 ]; then
    printf 'check-ratchet: FAIL — %d count(s) above baseline. Fix the new drift; do not raise the baseline without an owner-approved ratchet change (see docs/validation-lanes.md section 8).\n' "$failures" >&2
    if [ "$FMT_COUNT" -gt "$FMT_BASELINE" ]; then
        printf -- '--- files with fmt drift ---\n' >&2
        cat "$WORK_DIR/fmt-files.txt" >&2
    fi
    if [ "$CLIPPY_FERRITE_COUNT" -gt "$CLIPPY_FERRITE_BASELINE" ] \
        || [ "$CLIPPY_CONVERT_COUNT" -gt "$CLIPPY_CONVERT_BASELINE" ]; then
        printf -- '--- clippy warnings (short format) ---\n' >&2
        grep -E '^src/.*:[0-9]+:[0-9]+: warning: |^convert/src/.*:[0-9]+:[0-9]+: warning: ' "$CLIPPY_LOG" >&2 || true
    fi
    exit 1
fi

if [ "$decreased" -gt 0 ]; then
    printf 'check-ratchet: PASS — no count increased. Counts decreased: update .github/ratchet-baseline.txt in this same PR (lower only, with the new counts, date, and method) so the improvement is locked in.\n'
else
    printf 'check-ratchet: PASS — all counts at or below baseline.\n'
fi
exit 0
