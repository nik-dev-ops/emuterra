#!/usr/bin/env bash
# Build and run the whole test suite.
#
# Usage: bash ci/test.sh [cargo test arguments]

set -uo pipefail

cd "$(dirname "$0")/.." || exit 1
WORKSPACE_ROOT="$(pwd)"

. "$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/lib-exit-shape.sh"

. "$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/lib-device-lock.sh"

EXIT_SHAPE_SELFCHECK=0
DEVICE_LOCK_SELFCHECK=0
RUNNER_SELFCHECK=0
for _arg in "$@"; do
    [ "$_arg" = "--exit-shape-self-check" ] && EXIT_SHAPE_SELFCHECK=1
    [ "$_arg" = "--device-lock-self-check" ] && DEVICE_LOCK_SELFCHECK=1
    [ "$_arg" = "--runner-self-check" ] && RUNNER_SELFCHECK=1
done

SELF_CHECK_DIRS=()
self_check_keep() { # <directory this run just made>
    SELF_CHECK_DIRS+=("$1")
}
self_check_remove_kept() {
    local d
    for d in "${SELF_CHECK_DIRS[@]}"; do
        [ -n "$d" ] && rm -rf "$d"
    done
    SELF_CHECK_DIRS=()
    return 0
}

if [ "$EXIT_SHAPE_SELFCHECK" = 1 ]; then
    EMUTERRA_TEST_LOGS="${TMPDIR:-/tmp}/emuterra-exit-shape-selfcheck-$$"
    export EMUTERRA_TEST_LOGS
    mkdir -p "$EMUTERRA_TEST_LOGS" || exit 1
    self_check_keep "$EMUTERRA_TEST_LOGS"
fi
if [ "$DEVICE_LOCK_SELFCHECK" = 1 ]; then
    EMUTERRA_TEST_LOGS="${TMPDIR:-/tmp}/emuterra-device-lock-selfcheck-$$"
    export EMUTERRA_TEST_LOGS
    mkdir -p "$EMUTERRA_TEST_LOGS" || exit 1
    self_check_keep "$EMUTERRA_TEST_LOGS"
fi
if [ "$RUNNER_SELFCHECK" = 1 ]; then
    EMUTERRA_TEST_LOGS="${TMPDIR:-/tmp}/emuterra-runner-selfcheck-$$"
    export EMUTERRA_TEST_LOGS
    mkdir -p "$EMUTERRA_TEST_LOGS" || exit 1
    self_check_keep "$EMUTERRA_TEST_LOGS"
fi

GPU_CRATES=(emuterra-termgpu emuterra-ui)

XVFB_PID=""
CREATED_RUNTIME_DIR=""
TEST_DISPLAY_NUM="${EMUTERRA_TEST_DISPLAY:-96}"
start_display() {
    if [ -n "${DISPLAY:-}" ]; then
        echo "== DISPLAY is already set (${DISPLAY}); using it as it is =="
        export WAYLAND_DISPLAY=""
        return 0
    fi
    if ! command -v Xvfb >/dev/null 2>&1; then
        echo "== no DISPLAY and no Xvfb ==" >&2
        echo "   crates/emuterra-ui/tests/close_leak.rs will fail: it opens a real" >&2
        echo "   window and winit cannot build an EventLoop without a display server." >&2
        echo "   On Debian/Ubuntu: sudo apt-get install -y xvfb" >&2
        return 0
    fi
    while [ -e "/tmp/.X11-unix/X${TEST_DISPLAY_NUM}" ]; do
        TEST_DISPLAY_NUM=$((TEST_DISPLAY_NUM + 1))
    done
    local work
    work="$(mktemp -d "${TMPDIR:-/tmp}/emuterra-test-XXXXXX")"
    local xopts=()
    [ -w /tmp/.X11-unix ] || xopts=(-nolisten unix)
    Xvfb ":${TEST_DISPLAY_NUM}" -screen 0 1280x800x24 "${xopts[@]}" >"$work/xvfb.log" 2>&1 &
    XVFB_PID=$!
    export XDG_RUNTIME_DIR="$work/xdg"
    CREATED_RUNTIME_DIR="$work/xdg"
    mkdir -p "$XDG_RUNTIME_DIR"
    export DISPLAY=":${TEST_DISPLAY_NUM}"
    export WAYLAND_DISPLAY=""
    local ready=0 i
    for i in $(seq 1 100); do
        if command -v xdotool >/dev/null 2>&1; then
            xdotool getdisplaygeometry >/dev/null 2>&1 && { ready=1; break; }
        elif command -v xdpyinfo >/dev/null 2>&1; then
            xdpyinfo >/dev/null 2>&1 && { ready=1; break; }
        elif [ -S "/tmp/.X11-unix/X${TEST_DISPLAY_NUM}" ]; then
            ready=1; break
        fi
        kill -0 "$XVFB_PID" 2>/dev/null || break
        sleep 0.2
    done
    if [ "$ready" -ne 1 ]; then
        echo "== Xvfb never became usable on :${TEST_DISPLAY_NUM}; the window test will fail ==" >&2
        sed 's/^/  | /' "$work/xvfb.log" >&2 2>/dev/null
        return 0
    fi
    echo "== started Xvfb on :${TEST_DISPLAY_NUM} (1280x800x24) for the window test =="
}
start_display
stop_display() {
    [ -n "$XVFB_PID" ] && kill "$XVFB_PID" 2>/dev/null
    [ -n "$CREATED_RUNTIME_DIR" ] && rm -rf "$CREATED_RUNTIME_DIR" 2>/dev/null
    self_check_remove_kept
    return 0
}
trap stop_display EXIT

JOBS="${EMUTERRA_TEST_JOBS:-$(nproc 2>/dev/null || echo 4)}"
case "$JOBS" in
    '' | *[!0-9]*) JOBS="$(nproc 2>/dev/null || echo 4)" ;;
esac

[ "$JOBS" -ge 1 ] || JOBS=1

PLAIN_JOBS="${EMUTERRA_TEST_PLAIN_JOBS:-4}"
case "$PLAIN_JOBS" in
    '' | *[!0-9]*) PLAIN_JOBS=4 ;;
esac
[ "$PLAIN_JOBS" -ge 1 ] || PLAIN_JOBS=1

CARGO_ARGS=()
BIN_ARGS=()
after_sep=0
for arg in "$@"; do
    if [ "$after_sep" -eq 1 ]; then
        BIN_ARGS+=("$arg")
    elif [ "$arg" = "--" ]; then
        after_sep=1
    else
        CARGO_ARGS+=("$arg")
    fi
done

status=0

CLI_FEATURES="emuterra-cli/trust,emuterra-cli/ai"

metadata="$(cargo metadata --no-deps --format-version 1 2>/dev/null)"
GPU_CRATES_PRESENT=()
for c in "${GPU_CRATES[@]}"; do
    case "$metadata" in
        *"\"name\":\"$c\""*) GPU_CRATES_PRESENT+=("$c") ;;
    esac
done

abs_path() {
    case "$1" in
        /*) printf '%s\n' "$1" ;;
        [A-Za-z]:[\\/]* | [A-Za-z]:*) printf '%s\n' "$1" ;;
        *) printf '%s\n' "$WORKSPACE_ROOT/$1" ;;
    esac
}

TEST_TIMEOUT_S="${EMUTERRA_TEST_TIMEOUT:-600}"
case "$TEST_TIMEOUT_S" in
    '' | *[!0-9]*) TEST_TIMEOUT_S=600 ;;
esac
[ "$TEST_TIMEOUT_S" -ge 1 ] || TEST_TIMEOUT_S=1

DRAIN_BOUND_S="${EMUTERRA_TEST_DRAIN_TIMEOUT:-10}"
case "$DRAIN_BOUND_S" in
    '' | *[!0-9]*) DRAIN_BOUND_S=10 ;;
esac
[ "$DRAIN_BOUND_S" -ge 1 ] || DRAIN_BOUND_S=1

LOG_DIR="${EMUTERRA_TEST_LOGS:-$PWD/ci-logs}"
mkdir -p "$LOG_DIR" || { printf 'cannot create %s\n' "$LOG_DIR" >&2; exit 1; }
LOG_DIR="$(cd "$LOG_DIR" && pwd)"
rm -f "$LOG_DIR"/*.log
printf 'logs:         %s\n' "$LOG_DIR"

SHAPE_DIR="$LOG_DIR/exit-after-pass"
RESULTS_DIR="$LOG_DIR/.results"
mkdir -p "$RESULTS_DIR" || { printf 'cannot create %s\n' "$RESULTS_DIR" >&2; exit 1; }

record_test_result() {
    local label="$1" outcome="$2" code="${3:-0}" name
    name="$(printf '%s' "$label" | tr '/ ' '__')"
    printf '%s\t%s\t%s\n' "$label" "$outcome" "$code" >"$RESULTS_DIR/$name.res"
}

print_exit_shape_record() {
    local image="$1" since="$2" ps="" c
    for c in powershell.exe powershell pwsh; do
        if command -v "$c" >/dev/null 2>&1; then ps="$c"; break; fi
    done
    if [ -z "$ps" ] || [ ! -f "$WORKSPACE_ROOT/ci/crash-records.ps1" ]; then
        printf '   exit-after-pass: no PowerShell here, so the machine record for %s was not read\n' "$image"
        return 0
    fi
    "$ps" -NoProfile -ExecutionPolicy Bypass \
        -File "$WORKSPACE_ROOT/ci/crash-records.ps1" \
        -Since "$since" -Pattern "${image%.exe}" 2>&1 | head -24 | sed 's/^/   | /'
}

print_exit_shape_summary() {
    local seen=0 cured=0 persist=0 f label outcome code
    for f in "$RESULTS_DIR"/*.res; do
        [ -e "$f" ] || continue
        IFS=$'\t' read -r label outcome code <"$f"
        case "$outcome" in
            exit-after-pass-seen)
                seen=$((seen + 1))
                printf 'exit-after-pass: %s died after a green log (%s)\n' \
                    "$label" "$(describe_exit_code "$code")" ;;
            exit-after-pass-cured)
                cured=$((cured + 1))
                printf 'exit-after-pass: %s was %s and came back clean on the retry\n' \
                    "$label" "$(describe_exit_code "$code")" ;;
            exit-after-pass-persistent)
                persist=$((persist + 1))
                printf 'exit-after-pass: %s is still %s after the retry\n' \
                    "$label" "$(describe_exit_code "$code")" ;;
        esac
    done
    printf 'exit-after-pass: %s seen, %s cured by a retry, %s persistent\n' \
        "$((seen + cured + persist))" "$cured" "$persist"
}

TASKKILL=""
if device_lock_is_windows; then
    TASKKILL="$(command -v taskkill.exe || true)"
fi

child_winpid() {
    local pid="$1" w
    [ -d "/proc/$pid" ] || return 1
    w="$(cat "/proc/$pid/winpid" 2>/dev/null)"
    case "$w" in '' | *[!0-9]*) return 1 ;; esac
    printf '%s\n' "$w"
}

kill_native_tree() {
    local pid="$1" winpid="${2:-}"
    [ -n "$TASKKILL" ] || return 0
    [ -n "$winpid" ] || winpid="$(child_winpid "$pid" || true)"
    [ -n "$winpid" ] || return 0
    MSYS_NO_PATHCONV=1 "$TASKKILL" /F /T /PID "$winpid" >/dev/null 2>&1 || true
    return 0
}

output_holders() { # <fifo> <label> <pids-before>
    local fifo="$1" label="$2" before="$3" proc pid fd target name found=0
    for proc in /proc/[0-9]*; do
        pid="${proc#/proc/}"
        case " $before " in
            *" $pid "*) continue ;;
        esac
        for fd in "$proc"/fd/*; do
            [ -e "$fd" ] || continue
            target="$(readlink "$fd" 2>/dev/null)" || continue
            case "$target" in
                "$fifo"|"$fifo "*)
                    name="$(tr '\0' ' ' <"$proc/cmdline" 2>/dev/null | cut -c1-60)"
                    printf '   %-28s holder: pid %s %s\n' "$label" "$pid" \
                        "${name:-an unnamed process}"
                    found=$((found + 1))
                    break
                    ;;
            esac
        done
        [ "$found" -ge 3 ] && break
    done
    if [ "$found" -eq 0 ]; then
        printf '   %-28s holder: a native process outside this shell'"'"'s table\n' "$label"
    fi
    return 0
}

list_pids() {
    local p
    for p in /proc/[0-9]*; do
        printf '%s ' "${p#/proc/}"
    done
    printf '\n'
}

process_exited() { # <pid>
    local pid="$1" state
    [ -n "$pid" ] || return 1
    [ -d "/proc/$pid" ] || return 0
    state="$(sed -e 's/^.*) //' -e 's/ .*//' "/proc/$pid/stat" 2>/dev/null)" || return 1
    [ "$state" = "Z" ]
}

last_test_started() {
    [ -f "$1" ] || return 0
    awk '/^test .* \.\.\. /{ last = $0 } END { print last }' "$1" 2>/dev/null \
        | sed 's/ \.\.\..*$//' | sed 's/^test //'
}

run_test_binary() {
    local label="$1" exe="$2" dir="$3" log="${4:-}" threads="${5-}"
    [ -n "$log" ] || log="$LOG_DIR/$(printf '%s' "$label" | tr '/ ' '__').log"
    local image="$(basename "$exe").exe"
    local rc took first_rc since
    since="$(date '+%Y-%m-%d %H:%M:%S')"
    attempt_test_binary "$label" "$exe" "$dir" "$log" "$threads" "$image"
    rc="$attempt_rc" took="$attempt_took"
    if [ -e "$log-timeout-mark" ] || is_timeout_code "$rc"; then
        rm -f "$log-timeout-mark"
        printf '   %-28s TIMED OUT: %s (rc=%s) after %ss\n' "$label" \
            "$(last_test_started "$log")" "$rc" "$took"
        printf '   %-28s log: %s\n' "$label" "$log"
        [ -n "$(last_test_started "$log")" ] || tail -25 "$log" >&2
        record_test_result "$label" timed-out "$rc"
        return 1
    fi
    if [ "$rc" -ne 0 ]; then
        if is_exit_after_pass "$log" "$rc"; then
            local first_rc="$rc"
            local first="$SHAPE_DIR/$(basename "$log" .log).first.log"
            mkdir -p "$SHAPE_DIR" 2>/dev/null || true
            cp "$log" "$first" 2>/dev/null || true
            printf '   %-28s EXIT AFTER PASS (%s) after %ss: every test passed and the process still died\n' \
                "$label" "$(describe_exit_code "$first_rc")" "$took"
            printf '   %-28s the first attempt is kept: %s\n' "$label" "$first"
            record_test_result "$label" exit-after-pass-seen "$first_rc"
            print_exit_shape_record "$image" "$since"
            printf '   %-28s running it once more\n' "$label"
            attempt_test_binary "$label" "$exe" "$dir" "$log" "$threads" "$image"
            rc="$attempt_rc" took="$attempt_took"
            if [ "$rc" -eq 0 ]; then
                printf '   %-28s ok in %ss (after the exit-after-pass retry, whose first attempt was %s)\n' \
                    "$label" "$took" "$(describe_exit_code "$first_rc")"
                record_test_result "$label" exit-after-pass-cured "$first_rc"
                return 0
            fi
            printf '   %-28s FAILED %s after %ss — the exit-after-pass retry did not come back clean (the first attempt was %s)\n' \
                "$label" "$(describe_exit_code "$rc")" "$took" "$(describe_exit_code "$first_rc")"
            [ -n "$log" ] && cat "$log" >&2
            record_test_result "$label" exit-after-pass-persistent "$rc"
            return 1
        fi
        printf '   %-28s FAILED (rc=%s) after %ss\n' "$label" "$rc" "$took"
        [ -n "$log" ] && cat "$log" >&2
        record_test_result "$label" failed "$rc"
        return 1
    fi
    printf '   %-28s ok in %ss\n' "$label" "$took"
    record_test_result "$label" ok "$rc"
    return 0
}

attempt_test_binary() {
    local label="$1" exe="$2" dir="$3" log="$4" threads="$5" image="$6"
    local started watchdog pid rc local_started
    local fifo exit_file pid_file drainer pids_before binary_pid
    started="$(date +%s)"
    pids_before="$(list_pids)"
    printf '   %-28s start (bounded at %ss, log %s)\n' "$label" "$TEST_TIMEOUT_S" \
        "$(basename "$log")"

    fifo="$(mktemp -u "${TMPDIR:-/tmp}/emuterra-test-out-$$-XXXXXX" 2>/dev/null || true)"
    exit_file=""
    pid_file=""
    drainer=""
    binary_pid=""
    if [ -n "$fifo" ]; then
        exit_file="${fifo}.exit"
        pid_file="${fifo}.pid"
        rm -f "$fifo" "$exit_file" "$pid_file"
        if ! mkfifo "$fifo" 2>/dev/null; then
            fifo=""
            exit_file=""
            pid_file=""
        fi
    fi
    if [ -n "$fifo" ]; then
        ( cat "$fifo" >"$log" 2>/dev/null ) &
        drainer=$!
        ( cd "$dir" || exit 1
          "$exe" ${threads:+--test-threads="$threads"} \
              ${BIN_ARGS[0]+"${BIN_ARGS[@]}"} >"$fifo" 2>&1 &
          binary_pid=$!
          printf '%s\n' "$binary_pid" >"$pid_file"
          wait "$binary_pid"
          printf '%s\n' "$?" >"$exit_file" ) >/dev/null 2>&1 &
    else
        exit_file="${TMPDIR:-/tmp}/emuterra-test-exit-$$-$(printf '%s' "$label" | tr -c 'A-Za-z0-9' '_')"
        pid_file="${exit_file}.pid"
        rm -f "$exit_file" "$pid_file"
        ( cd "$dir" || exit 1
          "$exe" ${threads:+--test-threads="$threads"} \
              ${BIN_ARGS[0]+"${BIN_ARGS[@]}"} >"$log" 2>&1 &
          binary_pid=$!
          printf '%s\n' "$binary_pid" >"$pid_file"
          wait "$binary_pid"
          printf '%s\n' "$?" >"$exit_file" ) >/dev/null 2>&1 &
    fi
    pid=$!
    rm -f "$log-timeout-mark"
    (
        trap 'exit 0' TERM INT
        watchdog_i=0
        while [ "$watchdog_i" -lt "$TEST_TIMEOUT_S" ]; do
            sleep 1
            watchdog_i=$((watchdog_i + 1))
        done
        watched_pid=""
        [ -s "$pid_file" ] && watched_pid="$(cat "$pid_file" 2>/dev/null)"
        if [ -n "$watched_pid" ] && process_exited "$watched_pid"; then
            exit 0
        fi
        if kill -0 "$pid" 2>/dev/null; then
            printf '   %-28s TIMED OUT after %ss\n' "$label" "$TEST_TIMEOUT_S" >&2
            local_started="$(last_test_started "$log")"
            if [ -n "$local_started" ]; then
                printf '   %-28s last test started: %s\n' "$label" \
                    "$local_started" >&2
            fi
            winpid=""
            bin_pid="$watched_pid"
            [ -n "$bin_pid" ] || bin_pid="$pid"
            winpid="$(child_winpid "$bin_pid" 2>/dev/null || true)"
            : >"$log-timeout-mark"
            kill -TERM "$bin_pid" 2>/dev/null
            sleep 2
            kill_native_tree "$bin_pid" "$winpid"
            kill -KILL "$bin_pid" 2>/dev/null
            kill -KILL "$pid" 2>/dev/null
        fi
    ) >/dev/null 2>&1 &
    watchdog=$!
    rc=0
    local waited=0
    while [ ! -s "$exit_file" ]; do
        if [ -z "$binary_pid" ] && [ -s "$pid_file" ]; then
            binary_pid="$(cat "$pid_file" 2>/dev/null)"
        fi
        if [ -n "$binary_pid" ] && process_exited "$binary_pid"; then
            break
        fi
        if ! kill -0 "$pid" 2>/dev/null; then
            break
        fi
        if [ "$waited" -ge $((TEST_TIMEOUT_S * 5)) ]; then
            break
        fi
        sleep 0.2
        waited=$((waited + 1))
    done
    if [ -s "$exit_file" ]; then
        rc="$(cat "$exit_file" 2>/dev/null)"
        case "$rc" in
            '' | *[!0-9]*) rc=1 ;;
        esac
    else
        rc=0
    fi
    if [ -n "$drainer" ]; then
        local drained=0
        while kill -0 "$drainer" 2>/dev/null && [ "$drained" -lt $((DRAIN_BOUND_S * 5)) ]; do
            sleep 0.2
            drained=$((drained + 1))
        done
        if kill -0 "$drainer" 2>/dev/null; then
            printf '   %-28s the output is still open; the holders are named below\n' "$label"
            output_holders "$fifo" "$label" "$pids_before"
            kill "$drainer" 2>/dev/null
        fi
        wait "$drainer" 2>/dev/null || true
    fi
    if [ ! -s "$exit_file" ]; then
        if grep -aq '^test result:' "$log" 2>/dev/null; then
            rc=1
            printf '   %-28s the exit was not reported; the log says the tests finished\n' "$label"
        else
            rc=124
        fi
    fi
    kill -TERM "$pid" 2>/dev/null
    wait "$pid" 2>/dev/null || true
    kill "$watchdog" 2>/dev/null
    wait "$watchdog" 2>/dev/null
    kill_native_tree "$pid"
    [ -n "$exit_file" ] && rm -f "$exit_file"
    [ -n "$pid_file" ] && rm -f "$pid_file"
    [ -n "$fifo" ] && rm -f "$fifo"
    attempt_rc="$rc"
    attempt_took=$(( $(date +%s) - started ))
}
print_total() {
    awk '
        /^test result: (ok|FAILED)\. [0-9]+ passed; [0-9]+ failed; [0-9]+ ignored/ {
            binaries++; passed += $4; failed += $6; ignored += $8
        }
        END {
            printf "TOTAL binaries %d passed %d failed %d ignored %d\n",
                   binaries, passed, failed, ignored
        }
    ' "$LOG_DIR"/*.log
}

run_cargo_logged() {
    local name="$1"
    shift
    printf '   cargo: %s\n' "$*"
    "$@" 2>&1 | tee "$LOG_DIR/cargo-$name.log"
    return "${PIPESTATUS[0]}"
}

BUILD_SELECTION=(--workspace --features "$CLI_FEATURES")

TARGET_PKG=()
TARGET_NAME=()
TARGET_SRC=()
TARGET_EXE=()

USED_LOGS=""

log_name_for() {
    local base="$1" name="$2" cand n=2
    cand="${base}_${name}"
    while :; do
        case " $USED_LOGS " in
            *" $cand "*) cand="${base}_${name}_${n}"; n=$((n + 1)) ;;
            *) break ;;
        esac
    done
    USED_LOGS="$USED_LOGS $cand"
    LOG_NAME="$cand.log"
}

target_index() {
    local want_name="$1" want_pkg="$2" i=0
    while [ "$i" -lt "${#TARGET_NAME[@]}" ]; do
        if [ "${TARGET_NAME[$i]}" = "$want_name" ] &&
            [ "${TARGET_PKG[$i]}" = "$want_pkg" ]; then
            printf '%s\n' "$i"
            return 0
        fi
        i=$((i + 1))
    done
    return 1
}

is_gpu_package() {
    local c
    for c in ${GPU_CRATES_PRESENT[0]+"${GPU_CRATES_PRESENT[@]}"}; do
        [ "$c" = "$1" ] && return 0
    done
    return 1
}

pkg_dir() {
    local d="$1"
    d="${d//\\//}"
    case "$d" in
        "$WORKSPACE_ROOT"/*) d="${d#"$WORKSPACE_ROOT"/}" ;;
    esac
    printf '%s\n' "$d"
}

discover_targets() {
    local listing build parsed work rc pkg name src exe
    listing="$(mktemp)"
    build="$(mktemp)"
    parsed="$(mktemp)"
    work="$(mktemp -d)"

    cargo test "${BUILD_SELECTION[@]}" --no-run \
        ${CARGO_ARGS[0]+"${CARGO_ARGS[@]}"} 2>&1 | tee "$build"
    rc=${PIPESTATUS[0]}
    if [ "$rc" -ne 0 ]; then
        echo "FAIL: the build failed (rc=$rc)" >&2
        rm -f "$listing" "$build" "$parsed"
        rm -rf "$work"
        return 1
    fi

    if ! cargo test "${BUILD_SELECTION[@]}" --no-run --message-format=json \
        ${CARGO_ARGS[0]+"${CARGO_ARGS[@]}"} >"$listing"; then
        echo "FAIL: the JSON listing of the build failed" >&2
        rm -f "$listing" "$build" "$parsed"
        rm -rf "$work"
        return 1
    fi

    cat >"$work/parse.awk" <<'AWK'
function val(s, key, pat, p, rest, value) {
    pat = "\"" key "\":\""
    p = index(s, pat)
    if (p == 0) return ""
    rest = substr(s, p + length(pat))
    value = substr(rest, 1, index(rest, "\"") - 1)
    # Cargo JSON-escapes Windows path separators. Decode them before the
    # package and executable paths reach the shared path helpers below.
    gsub(/\\\\/, "\\", value)
    return value
}
{
    if (index($0, "\"reason\":\"compiler-artifact\"") == 0) next
    if (match($0, /"profile":\{[^}]*"test":true/) == 0) next
    exe = val($0, "executable")
    if (exe == "") next
    gsub(/\\/, "/", exe)
    pkg = val($0, "manifest_path")
    gsub(/\\/, "/", pkg)
    sub(/\/Cargo\.toml$/, "", pkg)
    t = substr($0, index($0, "\"target\":{"))
    t = substr(t, 1, index(t, "}") - 1)
    src = val(t, "src_path")
    gsub(/\\/, "/", src)
    print pkg "\t" val(t, "name") "\t" src "\t" exe
}
AWK
    awk -f "$work/parse.awk" "$listing" >"$parsed"

    while IFS=$'\t' read -r pkg name src exe; do
        [ -n "$pkg" ] && [ -n "$exe" ] || continue
        TARGET_PKG+=("$(pkg_dir "$pkg")")
        TARGET_NAME+=("$name")
        TARGET_SRC+=("$src")
        TARGET_EXE+=("$(abs_path "$exe")")
    done <"$parsed"

    sed $'s/\033\\[[0-9;]*[a-zA-Z]//g' "$build" |
        sed -n 's/^[[:space:]]*Executable .* (\(.*\))$/\1/p' | sort -u >"$work/from-human"
    : >"$work/from-json"
    local t_path
    for t_path in ${TARGET_EXE[0]+"${TARGET_EXE[@]}"}; do
        printf '%s\n' "$t_path" >>"$work/from-json"
    done
    sed 's|.*[\\/]||; s|\.exe$||' "$work/from-human" | sort -u >"$work/keys-human"
    sed 's|.*[\\/]||; s|\.exe$||' "$work/from-json" | sort -u >"$work/keys-json"
    local n_listing n_parsed n_human n_json
    n_listing="$(grep -c '' "$listing" || true)"
    n_parsed="$(grep -c '' "$parsed" || true)"
    n_human="$(grep -c '' "$work/keys-human" || true)"
    n_json="$(grep -c '' "$work/keys-json" || true)"
    if [ "$n_parsed" -eq 0 ] || [ ! -s "$work/keys-human" ] || ! diff -q \
        "$work/keys-human" "$work/keys-json" >/dev/null; then
        {
            echo "FAIL: the set of test binaries this script discovered is" >&2
            echo "      not the set \`cargo test\` reports as Executable, so the" >&2
            echo "      suite that runs them is not the suite cargo runs." >&2
            echo "      json lines: $n_listing  test binaries parsed: $n_parsed" >&2
            echo "      binaries cargo printed: $n_human   discovered: $n_json" >&2
            echo "      target directory: $(cargo metadata --no-deps --format-version 1 2>/dev/null |
                sed -n 's/.*"target_directory":"\([^"]*\)".*/\1/p' | head -1)" >&2
            echo "      only in cargo's Executable list:" >&2
            comm -23 "$work/keys-human" "$work/keys-json" | head -20 >&2
            echo "      only in what this script discovered:" >&2
            comm -13 "$work/keys-human" "$work/keys-json" | head -20 >&2
            echo "      cargo's Executable lines, verbatim:" >&2
            grep -a "Executable" "$build" | head -5 >&2
            echo "      first parsed rows, verbatim:" >&2
            head -3 "$parsed" >&2
        }
        rm -f "$listing" "$build" "$parsed"
        rm -rf "$work"
        return 1
    fi
    echo "   discovered $n_json test binaries, the same set cargo's Executable list" \
        "names (compared by file name and hash, not by path spelling)"

    if ! python3 ci/test-inventory.py --check-layout; then
        echo "FAIL: the test layout inventory or module coverage is stale" >&2
        rm -f "$listing" "$build" "$parsed"
        rm -rf "$work"
        return 1
    fi

    local missing=() f pkgdir
    printf '%s\n' ${TARGET_PKG[0]+"${TARGET_PKG[@]}"} | sort -u >"$work/pkgs"
    while IFS= read -r pkgdir; do
        [ -n "$pkgdir" ] || continue
        if grep -q '^autotests = false$' "$pkgdir/Cargo.toml"; then
            continue
        fi
        for f in "$pkgdir"/tests/*.rs; do
            [ -e "$f" ] || continue
            name="$(basename "$f" .rs)"
            target_index "$name" "$pkgdir" >/dev/null || missing+=("$pkgdir/$name")
        done
    done <"$work/pkgs"
    if [ "${#missing[@]}" -ne 0 ]; then
        {
            echo "FAIL: no test binary found for: ${missing[*]}" >&2
            echo "      test binaries this script discovered: ${#TARGET_EXE[@]}" >&2
            echo "      target directory: $(cargo metadata --no-deps --format-version 1 2>/dev/null |
                sed -n 's/.*"target_directory":"\([^"]*\)".*/\1/p' | head -1)" >&2
        }
        rm -f "$listing" "$build" "$parsed"
        rm -rf "$work"
        return 1
    fi

    rm -f "$listing" "$build" "$parsed"
    rm -rf "$work"
    return 0
}

TEST_T0="$(date +%s)"
phase_mark() {
    printf '== %s (t+%ss) ==
' "$1" "$(( $(date +%s) - TEST_T0 ))"
}

run_discovered_targets() {
    local -a plain=() serial_plain=() device=() free=()
    local i=0 pkgbase src k lbl
    while [ "$i" -lt "${#TARGET_EXE[@]}" ]; do
        pkgbase="${TARGET_PKG[$i]##*/}"
        src="${TARGET_SRC[$i]}"
        if is_gpu_package "$pkgbase"; then
            if [ "$pkgbase" = "emuterra-ui" ] && [ "${TARGET_NAME[$i]}" = "model" ]; then
                serial_plain+=("$i")
            elif grep -q 'adapter_and_device' "$src"; then
                device+=("$i")
            else
                free+=("$i")
            fi
        else
            lbl="$pkgbase/${TARGET_NAME[$i]}"
            case "$lbl" in
                emuterra-ui/locale|emuterra-ui/serial|emuterra-session/integration|\
                emuterra-ui/edit_i18n|emuterra-ui/i18n_overrides|\
                emuterra-ui/live_language|emuterra-ui/menu_i18n|\
                emuterra-ui/panel_text_fits_sr|emuterra-ui/parallel_dialog_sr|\
                emuterra-ui/settings_label_fallback|emuterra-serial/*|\
                emuterra-ptyx/*|emuterra-ipc/*|emuterra-sshfs/client|\
                emuterra-parallel/targets|emuterra-parallel/scheduler)
                    serial_plain+=("$i") ;;
                *) plain+=("$i") ;;
            esac
        fi
        i=$((i + 1))
    done

    echo
    phase_mark "${#serial_plain[@]} process-sensitive or COM-port binaries run serially"
    i=0
    while [ "$i" -lt "${#serial_plain[@]}" ]; do
        k="${serial_plain[$i]}"
        lbl="${TARGET_PKG[$k]##*/}/${TARGET_NAME[$k]}"
        log_name_for "${TARGET_PKG[$k]##*/}" "${TARGET_NAME[$k]}"
        local threads=""
        if grep -q '^autotests = false$' "${TARGET_PKG[$k]}/Cargo.toml"; then
            threads="8"
            case "$lbl" in
                emuterra-ui/locale|emuterra-ui/serial|emuterra-session/integration|\
                emuterra-ui/edit_i18n|emuterra-ui/i18n_overrides|\
                emuterra-ui/live_language|emuterra-ui/menu_i18n|\
                emuterra-ui/panel_text_fits_sr|emuterra-ui/parallel_dialog_sr|\
                emuterra-ui/settings_label_fallback|emuterra-serial/*|\
                emuterra-ptyx/*|emuterra-ipc/*|emuterra-sshfs/client|\
                emuterra-parallel/targets|emuterra-parallel/scheduler) threads="1" ;;
            esac
        fi
        run_test_binary "$lbl" "${TARGET_EXE[$k]}" "${TARGET_PKG[$k]}" \
            "$LOG_DIR/$LOG_NAME" "$threads" || status=1
        i=$((i + 1))
    done

    BG_EARLY=()
    BG_PIDS=()
    BG_LABELS=()
    BG_LOGS=()
    BG_RCS=()
    local -a rest_free=()
    for k in "${free[@]}"; do
        case "${TARGET_PKG[$k]##*/}/${TARGET_NAME[$k]}" in
            emuterra-ui/serial|emuterra-ui/window_parallel) BG_EARLY+=("$k") ;;
            *) rest_free+=("$k") ;;
        esac
    done
    free=("${rest_free[@]}")

    local -a cli_plain=() heavy=() light=()
    for k in "${plain[@]}"; do
        case "${TARGET_PKG[$k]##*/}/${TARGET_NAME[$k]}" in
            emuterra-cli/integration) cli_plain=("$k" "${cli_plain[@]}") ;;
            emuterra-cli/*) cli_plain+=("$k") ;;
            emuterra-core/integration|emuterra-ui/settings_page|emuterra-ui/emuterra_ui|            emuterra-secrets/*|emuterra-sshfs/backend|            emuterra-session/*|emuterra-transfer/*|emuterra-ai/*) heavy+=("$k") ;;
            *) light+=("$k") ;;
        esac
    done
    local -a plain_sorted=("${heavy[@]}" "${light[@]}")

    echo
    phase_mark "${#plain[@]} independent CPU-only binaries, a sliding pool of $PLAIN_JOBS (${#cli_plain[@]} of the command line first)"
    start_bg
    run_pool "$PLAIN_JOBS" plain "${cli_plain[@]}"
    run_pool "$PLAIN_JOBS" plain "${plain_sorted[@]}"

    echo
    phase_mark "the GPU crates: ${#device[@]} binaries take a wgpu device and run one at a time"

    i=0
    while [ "$i" -lt "${#device[@]}" ]; do
        k="${device[$i]}"
        lbl="${TARGET_PKG[$k]##*/}/${TARGET_NAME[$k]}"
        log_name_for "${TARGET_PKG[$k]##*/}" "${TARGET_NAME[$k]}"
        if ! device_lock_acquire "$lbl"; then
            printf '   %-28s FAILED: the GPU device lane was held by another runner past %ss\n' \
                "$lbl" "${EMUTERRA_DEVICE_LOCK_TIMEOUT_S:-3600}"
            record_test_result "$lbl" device-lock-timeout 124
            status=1
        else
            export EMUTERRA_GPU_LOCK_HELD=1
            run_test_binary "$lbl" "${TARGET_EXE[$k]}" \
                "${TARGET_PKG[$k]}" "$LOG_DIR/$LOG_NAME" "1" || status=1
            unset EMUTERRA_GPU_LOCK_HELD
            device_lock_release
        fi
        i=$((i + 1))
    done

    phase_mark "the device-free GPU-crate binaries: ${#free[@]} more, up to $JOBS at a time, one libtest thread each (EMUTERRA_TEST_JOBS)"
    run_pool "$JOBS" single "${free[@]}"
    phase_mark "waiting for the background binaries (${BG_LABELS[*]:-none})"
    join_bg
}

run_pool() {
    local max="$1" rule="$2"
    shift 2
    local -a queue=("$@")
    local -A pid_label=() pid_log=()
    local next=0 running=0 k lbl threads dp rc logf
    while [ "$next" -lt "${#queue[@]}" ] || [ "$running" -gt 0 ]; do
        while [ "$next" -lt "${#queue[@]}" ] && [ "$running" -lt "$max" ]; do
            k="${queue[$next]}"
            next=$((next + 1))
            lbl="${TARGET_PKG[$k]##*/}/${TARGET_NAME[$k]}"
            log_name_for "${TARGET_PKG[$k]##*/}" "${TARGET_NAME[$k]}"
            logf="$LOG_DIR/$LOG_NAME"
            threads="1"
            if [ "$rule" = plain ]; then
                threads=""
                if grep -q '^autotests = false$' "${TARGET_PKG[$k]}/Cargo.toml"; then
                    threads="8"
                fi
            fi
            run_test_binary "$lbl" "${TARGET_EXE[$k]}" "${TARGET_PKG[$k]}" "$logf" "$threads" &
            pid_label[$!]="$lbl"
            pid_log[$!]="$logf"
            running=$((running + 1))
        done
        [ "$running" -gt 0 ] || break
        rc=0
        dp=""
        wait -n -p dp || rc=$?
        local bgi bg_hit=0
        for bgi in "${!BG_PIDS[@]}"; do
            if [ -n "${BG_PIDS[$bgi]}" ] && [ "$dp" = "${BG_PIDS[$bgi]}" ]; then
                BG_RCS[$bgi]="$rc"
                bg_hit=1
            fi
        done
        [ "$bg_hit" = 1 ] && continue
        [ -n "${pid_label[$dp]:-}" ] || continue
        running=$((running - 1))
        if [ "$rc" -ne 0 ]; then
            echo "FAIL: ${pid_label[$dp]} exited $rc (a bash status, not the child's exit code — see its own line above)" >&2
            status=1
        fi
        grep -aE '^test result:' "${pid_log[$dp]}" || true
    done
}

start_bg() {
    local k bgi=0 label
    BG_RUN=()
    for k in "${BG_EARLY[@]}"; do
        label="${TARGET_PKG[$k]##*/}/${TARGET_NAME[$k]}"
        log_name_for "${TARGET_PKG[$k]##*/}" "${TARGET_NAME[$k]}"
        BG_LABELS[$bgi]="$label"
        BG_LOGS[$bgi]="$LOG_DIR/$LOG_NAME"
        BG_RUN[$bgi]="$k"
        bgi=$((bgi + 1))
    done
    [ "$bgi" -gt 0 ] || return 0
    (
        local rc_all=0 j threads
        for j in "${!BG_RUN[@]}"; do
            k="${BG_RUN[$j]}"
            threads="1"
            [ "${BG_LABELS[$j]}" = "emuterra-ui/window_parallel" ] && threads="8"
            run_test_binary "${BG_LABELS[$j]}" "${TARGET_EXE[$k]}" "${TARGET_PKG[$k]}" "${BG_LOGS[$j]}" "$threads" || rc_all=1
        done
        exit "$rc_all"
    ) &
    BG_PIDS[0]="$!"
}

join_bg() {
    local rc=0 j
    [ -n "${BG_PIDS[0]:-}" ] || return 0
    if [ -z "${BG_RCS[0]:-}" ]; then
        wait "${BG_PIDS[0]}" || rc=$?
    else
        rc="${BG_RCS[0]}"
    fi
    if [ "$rc" -ne 0 ]; then
        echo "FAIL: ${BG_LABELS[*]} exited $rc (a bash status, not the child's exit code - see its own line above)" >&2
        status=1
    fi
    for j in "${!BG_LOGS[@]}"; do
        grep -aE '^test result:' "${BG_LOGS[$j]}" || true
    done
    BG_PIDS[0]=""
}

exit_shape_self_check() {
    local fixtures="${TMPDIR:-/tmp}/emuterra-exit-shape-fixtures-$$"
    mkdir -p "$fixtures" || return 1
    self_check_keep "$fixtures"
    local f mode rc fails=0 saw
    for mode in cured persistent failed panic; do
        f="$fixtures/$mode.sh"
        cat >"$f" <<'FIXTURE'
#!/usr/bin/env bash
# A stand-in for one libtest binary. `counter` says which attempt this is.
mode="$(basename "$0" .sh)"
dir="$(dirname "$0")"
counter="$dir/$mode.count"
n=$(( $(cat "$counter" 2>/dev/null || echo 0) + 1 ))
echo "$n" >"$counter"
if [ "$mode" = failed ]; then
    echo "test self_check[$mode] ... FAILED"
    echo "test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s"
    exit 101
fi
if [ "$mode" = panic ]; then
    echo "test self_check[$mode] ... "
    echo "thread 'main' panicked at self_check.rs:1:1: explicit panic"
    echo "error: test failed, to rerun pass `--bin`"
    exit 101
fi
echo "test self_check[$mode] ... ok"
echo "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s"
if [ "$mode" = persistent ]; then
    kill -ABRT $$
    exit 134
fi
if [ "$mode" = cured ] && [ "$n" -lt 2 ]; then
    kill -ABRT $$
    exit 134
fi
exit 0
FIXTURE
        chmod +x "$f"
    done

    printf '== the exit-after-pass self-check (fixtures only, nothing is built) ==\n'

    rc=0
    run_test_binary "self/cured" "$fixtures/cured.sh" "$fixtures" "$LOG_DIR/self_cured.log" || rc=$?
    [ "$rc" -eq 0 ] || { echo "CHECK FAILED: the cured fixture did not come back green (rc=$rc)"; fails=$((fails + 1)); }
    [ "$(cat "$fixtures/cured.count" 2>/dev/null)" = 2 ] \
        || { echo "CHECK FAILED: the cured fixture was started $(cat "$fixtures/cured.count" 2>/dev/null) times, not 2"; fails=$((fails + 1)); }
    [ -s "$SHAPE_DIR/self_cured.first.log" ] \
        || { echo "CHECK FAILED: the first attempt's log was not kept in $SHAPE_DIR"; fails=$((fails + 1)); }
    grep -q $'\texit-after-pass-cured\t' "$RESULTS_DIR/self_cured.res" 2>/dev/null \
        || { echo "CHECK FAILED: the outcome is not recorded as cured"; fails=$((fails + 1)); }

    rc=0
    run_test_binary "self/persistent" "$fixtures/persistent.sh" "$fixtures" "$LOG_DIR/self_persistent.log" >/dev/null 2>&1 || rc=$?
    [ "$rc" -ne 0 ] || { echo "CHECK FAILED: the persistent fixture did not fail the run"; fails=$((fails + 1)); }
    [ "$(cat "$fixtures/persistent.count" 2>/dev/null)" = 2 ] \
        || { echo "CHECK FAILED: the persistent fixture was not retried exactly once"; fails=$((fails + 1)); }
    grep -q $'\texit-after-pass-persistent\t' "$RESULTS_DIR/self_persistent.res" 2>/dev/null \
        || { echo "CHECK FAILED: the outcome is not recorded as persistent"; fails=$((fails + 1)); }

    for mode in failed panic; do
        rc=0
        run_test_binary "self/$mode" "$fixtures/$mode.sh" "$fixtures" "$LOG_DIR/self_$mode.log" >/dev/null 2>&1 || rc=$?
        [ "$rc" -ne 0 ] || { echo "CHECK FAILED: the $mode fixture did not fail the run"; fails=$((fails + 1)); }
        [ "$(cat "$fixtures/$mode.count" 2>/dev/null)" = 1 ] \
            || { echo "CHECK FAILED: the $mode fixture was started $(cat "$fixtures/$mode.count" 2>/dev/null) times — the shape retried a run that is not the shape"; fails=$((fails + 1)); }
        grep -q $'\tfailed\t' "$RESULTS_DIR/self_$mode.res" 2>/dev/null \
            || { echo "CHECK FAILED: the $mode outcome is not recorded as a plain failure"; fails=$((fails + 1)); }
    done

    local truncated
    truncated=$(bash -c 'r() { return 3221226505; }; r; echo $?')
    [ "$truncated" = 9 ] \
        || { echo "CHECK FAILED: a 32-bit crash code through a bash status read $truncated, not 9"; fails=$((fails + 1)); }
    [ "$(describe_exit_code 3221226505)" = "rc=3221226505 (0xC0000409)" ] \
        || { echo "CHECK FAILED: describe_exit_code did not name the whole code"; fails=$((fails + 1)); }

    local total
    total=$(print_total)
    case "$total" in
        "TOTAL binaries 3 passed 2 failed 1 ignored 0") : ;;
        *) echo "CHECK FAILED: TOTAL did not count each log exactly once: $total"; fails=$((fails + 1)) ;;
    esac

    if [ -n "${EMUTERRA_EXIT_SHAPE_CRASH_EXE:-}" ]; then
        rc=0
        run_test_binary "self/crash" "$EMUTERRA_EXIT_SHAPE_CRASH_EXE" \
            "$(dirname "$EMUTERRA_EXIT_SHAPE_CRASH_EXE")" "$LOG_DIR/self_crash.log" || rc=$?
        printf 'CRASH-FIXTURE-RETURN=%s\n' "$rc"
        printf 'CRASH-FIXTURE-RECORD=%s\n' "$(cat "$RESULTS_DIR/self_crash.res" 2>/dev/null)"
        [ "$rc" -ne 0 ] \
            || { echo "CHECK FAILED: a process that died after a green log did not fail the run"; fails=$((fails + 1)); }
    fi

    print_exit_shape_summary
    rm -rf "$fixtures"
    if [ "$fails" -gt 0 ]; then
        echo "EXIT-SHAPE-SELFCHECK=FAILED ($fails)"
        return 1
    fi
    local shown=7
    [ -n "${EMUTERRA_EXIT_SHAPE_CRASH_EXE:-}" ] && shown=$((shown + 1))
    echo "EXIT-SHAPE-SELFCHECK=OK (4 fixtures$([ -n "${EMUTERRA_EXIT_SHAPE_CRASH_EXE:-}" ] && printf ' + the named crash program'), $shown checks)"
    return 0
}

if [ "$EXIT_SHAPE_SELFCHECK" = 1 ]; then
    exit_shape_self_check
    exit $?
fi

runner_self_check() {
    local fixtures="${TMPDIR:-/tmp}/emuterra-runner-fixtures-$$"
    mkdir -p "$fixtures" || return 1
    self_check_keep "$fixtures"
    local f rc fails=0 started took

    cat >"$fixtures/plain.sh" <<'FIXTURE'
#!/usr/bin/env bash
echo "test self_check[plain] ... ok"
echo "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s"
exit 0
FIXTURE
    cat >"$fixtures/holder.sh" <<'FIXTURE'
#!/usr/bin/env bash
# A binary that is done at once and leaves a detached grandchild that still
# holds the output open.
echo "test self_check[holder] ... ok"
echo "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s"
( sleep 30 & ) &
exit 0
FIXTURE
    chmod +x "$fixtures/plain.sh" "$fixtures/holder.sh"

    printf '== the runner self-check (fixtures only, nothing is built) ==\n'

    rc=0
    run_test_binary "self/plain" "$fixtures/plain.sh" "$fixtures" "$LOG_DIR/self_plain.log" || rc=$?
    [ "$rc" -eq 0 ] || { echo "CHECK FAILED: the plain fixture did not come back green (rc=$rc)"; fails=$((fails + 1)); }
    grep -q '^test result: ok\.' "$LOG_DIR/self_plain.log" 2>/dev/null \
        || { echo "CHECK FAILED: the plain fixture's log does not hold its own output"; fails=$((fails + 1)); }

    started="$(date +%s)"
    rc=0
    holder_output="$(run_test_binary "self/holder" "$fixtures/holder.sh" "$fixtures" "$LOG_DIR/self_holder.log" 2>&1)" || rc=$?
    took=$(( $(date +%s) - started ))
    printf '%s\n' "$holder_output"
    [ "$rc" -eq 0 ] || { echo "CHECK FAILED: the holder fixture did not come back green (rc=$rc)"; fails=$((fails + 1)); }
    [ "$took" -lt 60 ] \
        || { echo "CHECK FAILED: the runner waited ${took}s for a binary that exited at once"; fails=$((fails + 1)); }
    grep -q '^test result: ok\.' "$LOG_DIR/self_holder.log" 2>/dev/null \
        || { echo "CHECK FAILED: the holder fixture's log does not hold its own output"; fails=$((fails + 1)); }
    printf '%s\n' "$holder_output" | grep -q 'holder: pid ' \
        || { echo "CHECK FAILED: the runner did not name the holder of the output"; fails=$((fails + 1)); }

    if [ "$fails" -eq 0 ]; then
        echo "RUNNER-SELFCHECK=OK (2 fixtures, the holder waited ${took}s, the holder is named)"
        return 0
    fi
    echo "RUNNER-SELFCHECK=FAILED ($fails checks)"
    return 1
}

if [ "$RUNNER_SELFCHECK" = 1 ]; then
    runner_self_check
    exit $?
fi

device_lock_self_check() {
    local fixtures="${TMPDIR:-/tmp}/emuterra-device-kill-fixtures-$$"
    mkdir -p "$fixtures/runnerA" "$fixtures/runnerB" || return 1
    self_check_keep "$fixtures"
    export EMUTERRA_DEVICE_LOCK="$fixtures/machine.lock"
    local fails=0 rc victim_pid decoy_pid vchild dchild win out

    printf '== the device-lane self-check (fixtures only, nothing is built) ==\n'

    if ! ci_device_lock_self_check; then
        fails=$((fails + 1))
    fi

    for d in runnerA runnerB; do
        cat >"$fixtures/$d/hang-twin.sh" <<'FIXTURE'
#!/usr/bin/env bash
# A stand-in for one device-taking binary: ignores TERM, holds a native child.
trap '' TERM INT
out="$(dirname "$0")"
printf '%s\n' "$$" >"$out/self.pid"
if [ -n "${MSYSTEM:-}" ]; then
    ping -n 600 127.0.0.1 >/dev/null 2>&1 &
else
    sleep 600 &
fi
# The child's **Win32** pid where there is one: a pid a grandchild process
# records is only useful to a reader that can name it, and across bash
# instances that is `tasklist`, which reads Windows pids.
child="$(cat "/proc/$!/winpid" 2>/dev/null || printf '%s' "$!")"
printf '%s\n' "$child" >"$out/child.pid"
wait
FIXTURE
        chmod +x "$fixtures/$d/hang-twin.sh"
    done

    "$fixtures/runnerB/hang-twin.sh" >/dev/null 2>&1 &
    sleep 1
    decoy_pid="$(cat "$fixtures/runnerB/self.pid" 2>/dev/null || echo 0)"
    dchild="$(cat "$fixtures/runnerB/child.pid" 2>/dev/null || echo 0)"
    TEST_TIMEOUT_S=2
    rc=0
    run_test_binary "self/hang" "$fixtures/runnerA/hang-twin.sh" \
        "$fixtures/runnerA" "$LOG_DIR/self_hang.log" >/dev/null 2>&1 || rc=$?
    [ "$rc" -ne 0 ] || { echo "CHECK FAILED: the hung fixture did not fail the run"; fails=$((fails + 1)); }
    grep -q $'\ttimed-out\t' "$RESULTS_DIR/self_hang.res" 2>/dev/null \
        || { echo "CHECK FAILED: the hung fixture is not recorded as timed-out"; fails=$((fails + 1)); }

    victim_pid="$(cat "$fixtures/runnerA/self.pid" 2>/dev/null || echo 0)"
    vchild="$(cat "$fixtures/runnerA/child.pid" 2>/dev/null || echo 0)"
    kill -0 "$victim_pid" 2>/dev/null \
        && { echo "CHECK FAILED: the timed-out victim (pid $victim_pid) is still running"; fails=$((fails + 1)); }
    if device_lock_is_windows && [ "$vchild" != 0 ]; then
        device_lock_pid_alive "$vchild" \
            && { echo "CHECK FAILED: the victim's native child (pid $vchild) survived the timeout"; fails=$((fails + 1)); }
    fi
    kill -0 "$decoy_pid" 2>/dev/null \
        || { echo "CHECK FAILED: the decoy (pid $decoy_pid, same image name as the victim) died with it"; fails=$((fails + 1)); }
    if device_lock_is_windows && [ "$dchild" != 0 ]; then
        device_lock_pid_alive "$dchild" \
            || { echo "CHECK FAILED: the decoy's native child (pid $dchild) was reached by the kill"; fails=$((fails + 1)); }
    fi
    local dwin
    dwin="$(child_winpid "$decoy_pid" 2>/dev/null || true)"
    kill -KILL "$decoy_pid" 2>/dev/null
    kill_native_tree "$decoy_pid" "$dwin"
    for f in "$fixtures"/runner*/child.pid; do
        [ -f "$f" ] || continue
        c="$(cat "$f" 2>/dev/null)"
        device_lock_pid_alive "$c" && \
            MSYS_NO_PATHCONV=1 "$TASKKILL" /F /PID "$c" >/dev/null 2>&1
    done 2>/dev/null

    local im_kill='//''IM'
    grep -q "$im_kill" "${BASH_SOURCE[0]}" \
        && { echo "CHECK FAILED: an image-name kill (/IM) is back in ci/test.sh"; fails=$((fails + 1)); }
    grep -q 'EMUTERRA_GPU_LOCK_HELD=1' "${BASH_SOURCE[0]}" \
        || { echo "CHECK FAILED: the device half does not export EMUTERRA_GPU_LOCK_HELD"; fails=$((fails + 1)); }
    grep -q 'device_lock_acquire' "${BASH_SOURCE[0]}" \
        || { echo "CHECK FAILED: the device half does not take the machine-wide lane"; fails=$((fails + 1)); }

    rm -rf "$fixtures"
    unset EMUTERRA_DEVICE_LOCK
    if [ "$fails" -gt 0 ]; then
        echo "DEVICE-LOCK-SELFCHECK=FAILED ($fails)"
        return 1
    fi
    echo "DEVICE-LOCK-SELFCHECK=OK (the lane fixtures, the timeout-kill scope, the wiring)"
    return 0
}

if [ "$DEVICE_LOCK_SELFCHECK" = 1 ]; then
    device_lock_self_check
    exit $?
fi

echo "== one build for the whole workspace, then every binary out of it =="
if ! discover_targets; then
    status=1
else
    tests_started="$(date +%s)"
    run_discovered_targets
    tests_finished="$(date +%s)"
    printf 'TEST-BINARY-PHASE-WALL=%ss\n' "$((tests_finished - tests_started))"
fi

run_cargo_logged doc cargo test "${BUILD_SELECTION[@]}" --doc \
    ${CARGO_ARGS[0]+"${CARGO_ARGS[@]}"} \
    ${BIN_ARGS[0]+--} ${BIN_ARGS[0]+"${BIN_ARGS[@]}"} \
    || status=1

ref_bin="${CARGO_TARGET_DIR:-target}/debug/emt"
case "$ref_bin" in /*|[A-Za-z]:*) ;; *) ref_bin="$PWD/$ref_bin" ;; esac
if [ -x "$ref_bin" ]; then
    python3 docs/guide/gen-settings-reference.py --check --binary "$ref_bin" || status=1
else
    python3 docs/guide/gen-settings-reference.py --check || status=1
fi

print_total

exit $status
