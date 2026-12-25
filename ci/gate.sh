#!/usr/bin/env bash
# The full local check: run it before you open a pull request or cut a release.
#
# Usage: bash ci/gate.sh        (Git Bash on Windows)
#
# Needs: the Rust toolchain, Python 3, Docker (for the Linux clippy run),
# and cargo-deny. It stops at the first failing step and prints the wall
# time of every step. Logs go to target/gate-logs/.
#
# CARGO_BUILD_JOBS caps the parallelism (default: all cores).

set -uo pipefail

REPO="$(cd "$(dirname "$0")/.." && pwd)" || exit 1
# Git Bash does not search a PATH entry spelled C:/..., so use the POSIX form.
if command -v cygpath >/dev/null 2>&1; then REPO="$(cygpath -u "$REPO")"; fi
cd "$REPO" || exit 1

CLI_FEATURES="emuterra-cli/trust,emuterra-cli/ai"
TD="${CARGO_TARGET_DIR:-$REPO/target}"
LOGROOT="$TD/gate-logs"
mkdir -p "$LOGROOT/bin" || exit 1

say() { printf '%s\n' "$*"; }

case "$(uname -s)" in MINGW*|MSYS*|CYGWIN*) WINDOWS=1 ;; *) WINDOWS=0 ;; esac

# aws-lc-sys needs NASM on Windows; use the prebuilt objects.
export AWS_LC_SYS_PREBUILT_NASM=1
# The Python checks print non-ASCII text that a cp1252 console cannot encode.
export PYTHONUTF8=1

# On Windows `python3` can be the Microsoft Store stub.
if ! python3 --version >/dev/null 2>&1; then
    real_python="$(command -v python || true)"
    if [ -z "$real_python" ]; then
        say "REFUSED: no working python3 or python on PATH"
        exit 1
    fi
    printf '#!/usr/bin/env bash\nexec "%s" "$@"\n' "$real_python" >"$LOGROOT/bin/python3"
    chmod +x "$LOGROOT/bin/python3"
    export PATH="$LOGROOT/bin:$PATH"
fi

# The quality gate reads binary dependencies with dumpbin or objdump.
if [ "$WINDOWS" -eq 1 ] && ! command -v dumpbin >/dev/null 2>&1 \
    && ! command -v llvm-objdump >/dev/null 2>&1 \
    && ! command -v objdump >/dev/null 2>&1; then
    for d in "/c/Program Files (x86)/Microsoft Visual Studio"/*/*/VC/Tools/MSVC/*/bin/Hostx64/x64 \
             "/c/Program Files/Microsoft Visual Studio"/*/*/VC/Tools/MSVC/*/bin/Hostx64/x64; do
        if [ -x "$d/dumpbin.exe" ]; then
            export PATH="$d:$PATH"
            break
        fi
    done
fi

START_ALL="$(date +%s)"
STEP_NAMES=() STEP_SECS=() STEP_RESULTS=()

summary() {
    local i total=$(( $(date +%s) - START_ALL ))
    say ""
    say "== summary =="
    for i in "${!STEP_NAMES[@]}"; do
        printf '%-24s %6ss  %s\n' "${STEP_NAMES[$i]}" "${STEP_SECS[$i]}" "${STEP_RESULTS[$i]}"
    done
    printf '%-24s %6ss\n' "TOTAL" "$total"
}
trap summary EXIT

run_step() {
    local name="$1"; shift
    local log="$LOGROOT/$name.log"
    local t0 t1 rc
    say ""
    say "== $name =="
    t0="$(date +%s)"
    "$@" >"$log" 2>&1
    rc=$?
    t1="$(date +%s)"
    STEP_NAMES+=("$name"); STEP_SECS+=("$((t1 - t0))")
    if [ "$rc" -eq 0 ]; then
        STEP_RESULTS+=("PASS")
        say "PASS $name ($((t1 - t0))s), log: $log"
        tail -5 "$log"
    else
        STEP_RESULTS+=("FAIL (rc=$rc)")
        say "FAIL $name ($((t1 - t0))s, rc=$rc), log: $log"
        tail -40 "$log"
        exit "$rc"
    fi
}

# Fast checks first.
run_step check-links python3 ci/check-links.py
run_step check-docs python3 ci/check-docs.py
run_step check-named-keys python3 ci/check-named-keys.py
run_step test-layout python3 ci/test-inventory.py --check-layout

run_step fmt cargo fmt --all --check
run_step clippy cargo clippy --workspace --all-targets --features "$CLI_FEATURES" -- -D warnings

# On Windows, lint the Linux build too, in the pinned Docker image. It mounts
# this checkout read-only and needs a clean tree at HEAD.
if [ "$WINDOWS" -eq 1 ]; then
    run_step clippy-linux bash ci/linux-docker.sh clippy "$(git rev-parse HEAD)" --src "$(cygpath -m "$REPO")"
fi

run_step deny bash ci/deny.sh
run_step tests bash ci/test.sh

settings_reference() {
    local bin="$TD/debug/emt"
    [ -x "$bin.exe" ] && bin="$bin.exe"
    if [ -x "$bin" ]; then
        python3 docs/guide/gen-settings-reference.py --check --binary "$bin"
    else
        python3 docs/guide/gen-settings-reference.py --check
    fi
}
run_step settings-reference settings_reference

# The size budget measures what is shipped: the release features.
run_step dist-cli cargo build --profile dist -p emuterra-cli --features "$CLI_FEATURES"

plaintext_sink() {
    local bin="$TD/dist/emt"
    [ -f "$bin.exe" ] && bin="$bin.exe"
    python3 ci/check-no-plaintext-sink.py "$bin"
}
run_step plaintext-sink plaintext_sink

quality_gate() {
    local bin="$TD/dist/emt.exe"
    [ -f "$bin" ] || bin="$TD/dist/emt"
    python3 ci/quality-gate.py --require-measured --binary "$bin"
}
run_step quality-gate quality_gate
