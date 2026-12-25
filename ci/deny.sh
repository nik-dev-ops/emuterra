#!/usr/bin/env bash
# Dependency checks: advisories, licences and sources, with cargo deny.
#
# Usage: bash ci/deny.sh

set -uo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$REPO_ROOT" || exit 1

REQUIRED="${EMUTERRA_DENY_REQUIRED:-0}"
FAILED=0

say() { printf '%s\n' "$*"; }
skip() {
    if [ "$REQUIRED" = "1" ]; then
        say "FAIL: $1"
        FAILED=1
    else
        say "SKIP: $1"
        say "      (set EMUTERRA_DENY_REQUIRED=1 to make this a failure)"
    fi
}

if ! command -v cargo-deny >/dev/null 2>&1 && ! cargo deny --version >/dev/null 2>&1; then
    skip "cargo-deny is not installed (cargo install cargo-deny): the advisory gate did not run"
else
    say "== cargo deny =="
    if ! cargo deny --config ci/deny.toml check; then
        say "FAIL: cargo deny found something"
        FAILED=1
    fi

fi

say ""
if [ "$FAILED" -eq 0 ]; then
    say "DENY OK"
else
    say "DENY FAILED"
fi
exit "$FAILED"
