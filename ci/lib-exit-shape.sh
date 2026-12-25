#!/usr/bin/env bash
# Recognise a test binary that passed and then crashed on exit; sourced by ci/test.sh.

EXIT_SHAPE_TIMEOUT_CODES="124 137 143"

is_timeout_code() {
    local code="$1" c
    for c in $EXIT_SHAPE_TIMEOUT_CODES; do
        [ "$code" = "$c" ] && return 0
    done
    return 1
}

is_exit_after_pass() {
    local log="$1" code="$2"
    [ -n "$code" ] || return 1
    case "$code" in ''|*[!0-9-]*) return 1 ;; esac
    [ "$code" -eq 0 ] && return 1
    is_timeout_code "$code" && return 1
    [ -f "$log" ] || return 1
    grep -qE '^test result: ok\.' "$log" 2>/dev/null || return 1
    if grep -qE '^test result: FAILED' "$log" 2>/dev/null; then return 1; fi
    if grep -q 'panicked' "$log" 2>/dev/null; then return 1; fi
    return 0
}

describe_exit_code() {
    local code="$1"
    printf 'rc=%s (0x%08X)' "$code" "$((code & 0xFFFFFFFF))"
}
