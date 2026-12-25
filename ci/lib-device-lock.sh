#!/usr/bin/env bash
# Serialise tests that use the GPU; sourced by ci/test.sh.

device_lock_is_windows() {
    case "${OS:-}${MSYSTEM:-}" in
        Windows* | MINGW* | MSYS* | CYGWIN*) return 0 ;;
        *) return 1 ;;
    esac
}

device_lock_path() {
    if [ -n "${EMUTERRA_DEVICE_LOCK:-}" ]; then
        printf '%s\n' "$EMUTERRA_DEVICE_LOCK"
        return 0
    fi
    printf '%s/emuterra-gpu-device.lock\n' "${TMPDIR:-/tmp}"
}

device_lock_int_env() { # <name> <default>
    local v="${1:-}" d="${2:-}"
    case "$v" in '' | *[!0-9]*) printf '%s\n' "$d" ;; *) printf '%s\n' "$v" ;; esac
}

device_lock_self_winpid() {
    local pid="${1:-${BASHPID:-$$}}" w
    w="$(cat "/proc/$pid/winpid" 2>/dev/null)"
    [ -n "$w" ] || w="$pid"
    printf '%s\n' "$w"
}

device_lock_now() { date +%s; }

device_lock_beat() {
    local dir="${DEVICE_LOCK_HELD_DIR:-}" me="${BASHPID:-$$}"
    [ -n "$dir" ] || return 0
    local pid win name since
    pid="$(sed -n 's/^pid=//p' "$dir/holder" 2>/dev/null)"
    [ "$pid" = "$me" ] || return 0
    win="$(sed -n 's/^winpid=//p' "$dir/holder" 2>/dev/null)"
    name="$(sed -n 's/^name=//p' "$dir/holder" 2>/dev/null)"
    since="$(sed -n 's/^since=//p' "$dir/holder" 2>/dev/null)"
    printf 'pid=%s\nwinpid=%s\nname=%s\nsince=%s\nbeat=%s\n' \
        "$pid" "$win" "$name" "$since" "$(device_lock_now)" >"$dir/holder" 2>/dev/null
}

DEVICE_LOCK_HOLDER_PID=''
DEVICE_LOCK_HOLDER_WINPID=''
DEVICE_LOCK_HOLDER_NAME=''
DEVICE_LOCK_HOLDER_SINCE=''
DEVICE_LOCK_HOLDER_BEAT=''
device_lock_read_holder() {
    local dir="$1"
    DEVICE_LOCK_HOLDER_PID=''
    DEVICE_LOCK_HOLDER_WINPID=''
    DEVICE_LOCK_HOLDER_NAME=''
    DEVICE_LOCK_HOLDER_SINCE=''
    DEVICE_LOCK_HOLDER_BEAT=''
    [ -f "$dir/holder" ] || return 2
    DEVICE_LOCK_HOLDER_PID="$(sed -n 's/^pid=//p' "$dir/holder" 2>/dev/null)"
    DEVICE_LOCK_HOLDER_WINPID="$(sed -n 's/^winpid=//p' "$dir/holder" 2>/dev/null)"
    DEVICE_LOCK_HOLDER_NAME="$(sed -n 's/^name=//p' "$dir/holder" 2>/dev/null)"
    DEVICE_LOCK_HOLDER_SINCE="$(sed -n 's/^since=//p' "$dir/holder" 2>/dev/null)"
    DEVICE_LOCK_HOLDER_BEAT="$(sed -n 's/^beat=//p' "$dir/holder" 2>/dev/null)"
    return 0
}

device_lock_pid_alive() { # <pid> — the machine's own process list, where it
    local pid="$1" tl out
    case "${pid:-}" in '' | *[!0-9]*) return 1 ;; esac
    if device_lock_is_windows && \
        tl="$(command -v tasklist.exe 2>/dev/null)"; then
        out="$(MSYS_NO_PATHCONV=1 "$tl" /FI "PID eq $pid" /NH 2>/dev/null)" || out=''
        case "$out" in
            *" $pid "* | "$pid "*) return 0 ;;
            *) return 1 ;;
        esac
    fi
    kill -0 "$pid" 2>/dev/null
}

device_lock_holder_dead() {
    local dir="$1" stale now last beat
    stale="$(device_lock_int_env "${EMUTERRA_DEVICE_LOCK_STALE_S:-}" 45)"
    device_lock_read_holder "$dir" || return $?
    now="$(device_lock_now)"
    beat="${DEVICE_LOCK_HOLDER_BEAT:-}"
    case "$beat" in '' | *[!0-9]*) beat=0 ;; esac
    if [ "$beat" -gt 0 ] && [ $((now - beat)) -le "$stale" ]; then return 1; fi
    last="${beat:-${DEVICE_LOCK_HOLDER_SINCE:-0}}"
    case "$last" in '' | *[!0-9]*) last=0 ;; esac
    if [ "$last" -gt 0 ] && [ $((now - last)) -gt "$stale" ]; then return 0; fi
    if ! device_lock_pid_alive "${DEVICE_LOCK_HOLDER_PID:-}" \
        && ! device_lock_pid_alive "${DEVICE_LOCK_HOLDER_WINPID:-}"; then
        [ "${DEVICE_LOCK_HOLDER_SINCE:-0}" -gt 0 ] \
            && [ $((now - DEVICE_LOCK_HOLDER_SINCE)) -gt 10 ] && return 0
    fi
    return 1
}

device_lock_acquire() {
    local label="${1:-runner}" dir waited=0 next_log=0 rc age
    local timeout stale me win
    [ "${EMUTERRA_DEVICE_LOCK_DISABLE:-}" = "1" ] && return 0
    me="${BASHPID:-$$}"
    win="$(device_lock_self_winpid "$me")"
    dir="$(device_lock_path)"
    timeout="$(device_lock_int_env "${EMUTERRA_DEVICE_LOCK_TIMEOUT_S:-}" 3600)"
    stale="$(device_lock_int_env "${EMUTERRA_DEVICE_LOCK_STALE_S:-}" 45)"
    mkdir -p "$(dirname "$dir")" 2>/dev/null || true
    while :; do
        if mkdir "$dir" 2>/dev/null; then
            printf 'pid=%s\nwinpid=%s\nname=%s\nsince=%s\nbeat=%s\n' \
                "$me" "$win" "$label" \
                "$(device_lock_now)" "$(device_lock_now)" >"$dir/holder" 2>/dev/null
            DEVICE_LOCK_HELD_DIR="$dir"
            DEVICE_LOCK_HB_PID=''
            (
                while :; do
                    sleep 10
                    kill -0 "$me" 2>/dev/null || exit 0
                    [ -d "$dir" ] || exit 0
                    [ -f "$dir/holder" ] || exit 0
                    sed -n 's/^pid=//p' "$dir/holder" 2>/dev/null | grep -qx "$me" || exit 0
                    printf 'pid=%s\nwinpid=%s\nname=%s\nsince=%s\nbeat=%s\n' \
                        "$me" "$win" "$label" \
                        "$(sed -n 's/^since=//p' "$dir/holder" 2>/dev/null)" \
                        "$(date +%s)" >"$dir/holder" 2>/dev/null
                done
            ) &
            DEVICE_LOCK_HB_PID=$!
            disown "$DEVICE_LOCK_HB_PID" 2>/dev/null || true
            return 0
        fi
        device_lock_read_holder "$dir"
        rc=$?
        if [ "$rc" = 2 ]; then
            age=$(( $(device_lock_now) - $(stat -c %Y "$dir" 2>/dev/null || device_lock_now) ))
            if [ "$age" -gt "$stale" ]; then
                printf 'device-lock: taking over a holder-less lock directory %ss old\n' "$age"
                rm -rf "$dir"
                continue
            fi
        elif device_lock_holder_dead "$dir"; then
            printf 'device-lock: taking over the stale lock of %s (pid %s, winpid %s) — the holder is gone\n' \
                "${DEVICE_LOCK_HOLDER_NAME:-?}" "${DEVICE_LOCK_HOLDER_PID:-?}" \
                "${DEVICE_LOCK_HOLDER_WINPID:-?}"
            rm -rf "$dir"
            continue
        fi
        if [ "$waited" -ge "$next_log" ]; then
            printf 'device-lock: waiting for the GPU device lane (holder %s, pid %s, %ss waited)\n' \
                "${DEVICE_LOCK_HOLDER_NAME:-starting}" "${DEVICE_LOCK_HOLDER_PID:-?}" "$waited"
            next_log=$((waited + 30))
        fi
        sleep 2
        waited=$((waited + 2))
        if [ "$waited" -ge "$timeout" ]; then
            printf 'device-lock: TIMEOUT after %ss waiting for %s (pid %s)\n' \
                "$waited" "${DEVICE_LOCK_HOLDER_NAME:-?}" "${DEVICE_LOCK_HOLDER_PID:-?}"
            return 1
        fi
    done
}

device_lock_release() {
    local dir="${DEVICE_LOCK_HELD_DIR:-}" me="${BASHPID:-$$}"
    [ "${EMUTERRA_DEVICE_LOCK_DISABLE:-}" = "1" ] && return 0
    [ -n "$dir" ] || return 0
    if [ -f "$dir/holder" ] && \
        sed -n 's/^pid=//p' "$dir/holder" 2>/dev/null | grep -qx "$me"; then
        rm -rf "$dir"
    fi
    [ -n "${DEVICE_LOCK_HB_PID:-}" ] && kill "$DEVICE_LOCK_HB_PID" 2>/dev/null
    DEVICE_LOCK_HELD_DIR=''
    DEVICE_LOCK_HB_PID=''
    return 0
}

DEVICE_LOCK_HELD_DIR=''
DEVICE_LOCK_HB_PID=''

ci_device_lock_self_check() {
    local fails=0 d out rc pid waited now_s
    d="${TMPDIR:-/tmp}/emuterra-device-lock-fixtures-$$"
    rm -rf "$d"; mkdir -p "$d" || return 1
    if declare -F self_check_keep >/dev/null 2>&1; then
        self_check_keep "$d"
    elif [ "${BASH_SOURCE[0]}" = "$0" ]; then
        trap "rm -rf '$d'" EXIT
    fi
    export EMUTERRA_DEVICE_LOCK="$d/device.lock"
    local lib="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/lib-device-lock.sh"

    (
        . "$lib"
        device_lock_acquire "holder-serial" || exit 1
        printf 'ACQUIRED\n'
        sleep 2
        device_lock_release
        printf 'RELEASED\n'
    ) >"$d/a.out" 2>&1 &
    pid=$!
    waited=0
    while [ ! -d "$EMUTERRA_DEVICE_LOCK" ] && [ "$waited" -lt 100 ]; do
        sleep 0.1; waited=$((waited + 1))
    done
    out="$(
        . "$lib"
        device_lock_acquire "second-serial" || exit 1
        printf 'ACQUIRED\n'
        device_lock_release
    )" || out="ACQUIRE-FAILED"
    wait "$pid" 2>/dev/null
    printf '%s\n' "$out" | grep -q 'device-lock: waiting' \
        || { echo "CHECK FAILED: the second holder did not say it waited"; fails=$((fails + 1)); }
    printf '%s\n' "$out" | grep -q 'ACQUIRED' \
        || { echo "CHECK FAILED: the second holder never got the lane"; fails=$((fails + 1)); }
    grep -q 'RELEASED' "$d/a.out" \
        || { echo "CHECK FAILED: the first holder never released"; fails=$((fails + 1)); }

    (
        . "$lib"
        device_lock_acquire "holder-killed" || exit 1
        sleep 60
    ) >/dev/null 2>&1 &
    pid=$!
    waited=0
    while [ ! -f "$EMUTERRA_DEVICE_LOCK/holder" ] && [ "$waited" -lt 100 ]; do
        sleep 0.1; waited=$((waited + 1))
    done
    kill -9 "$pid" 2>/dev/null
    wait "$pid" 2>/dev/null
    out="$(
        . "$lib"
        export EMUTERRA_DEVICE_LOCK_STALE_S=10
        device_lock_acquire "after-kill" || exit 1
        printf 'ACQUIRED\n'
        device_lock_release
    )"
    printf '%s\n' "$out" | grep -q 'taking over the stale lock' \
        || { echo "CHECK FAILED: the killed holder's lock was not named stale"; fails=$((fails + 1)); }
    printf '%s\n' "$out" | grep -q 'ACQUIRED' \
        || { echo "CHECK FAILED: the killed holder's lock was not taken over"; fails=$((fails + 1)); }

    mkdir -p "$EMUTERRA_DEVICE_LOCK"
    printf 'pid=%s\nwinpid=%s\nname=ghost\nsince=%s\nbeat=%s\n' \
        "${BASHPID:-$$}" "$(device_lock_self_winpid)" "$(($(device_lock_now) - 300))" \
        "$(($(device_lock_now) - 300))" >"$EMUTERRA_DEVICE_LOCK/holder"
    out="$(
        . "$lib"
        export EMUTERRA_DEVICE_LOCK_STALE_S=45
        device_lock_acquire "after-silence" || exit 1
        printf 'ACQUIRED\n'
        device_lock_release
    )"
    printf '%s\n' "$out" | grep -q 'taking over the stale lock' \
        || { echo "CHECK FAILED: a silent heartbeat was not convicted"; fails=$((fails + 1)); }
    printf '%s\n' "$out" | grep -q 'ACQUIRED' \
        || { echo "CHECK FAILED: a silent heartbeat was not taken over"; fails=$((fails + 1)); }

    mkdir -p "$EMUTERRA_DEVICE_LOCK"
    now_s="$(device_lock_now)"
    printf 'pid=999999999\nwinpid=999999999\nname=exec-holder\nsince=%s\nbeat=%s\n' \
        "$((now_s - 60))" "$now_s" >"$EMUTERRA_DEVICE_LOCK/holder"
    out="$(
        . "$lib"
        export EMUTERRA_DEVICE_LOCK_STALE_S=45 EMUTERRA_DEVICE_LOCK_TIMEOUT_S=6
        device_lock_acquire "after-handoff" || printf 'TIMED-OUT\n'
    )"
    printf '%s\n' "$out" | grep -q 'TIMED-OUT' \
        || { echo "CHECK FAILED: the lane was taken from a holder whose beat was live"; fails=$((fails + 1)); }
    if printf '%s\n' "$out" | grep -q 'taking over'; then
        echo "CHECK FAILED: a live beat was convicted by the dead-pid fast path"; fails=$((fails + 1))
    fi
    [ -f "$EMUTERRA_DEVICE_LOCK/holder" ] \
        || { echo "CHECK FAILED: the waiting acquirer cleared a beating holder's lock"; fails=$((fails + 1)); }
    printf 'pid=999999999\nwinpid=999999999\nname=exec-holder\nsince=%s\nbeat=%s\n' \
        "$((now_s - 360))" "$((now_s - 300))" >"$EMUTERRA_DEVICE_LOCK/holder"
    out="$(
        . "$lib"
        export EMUTERRA_DEVICE_LOCK_STALE_S=45
        device_lock_acquire "after-handoff-silent" || exit 1
        printf 'ACQUIRED\n'
        device_lock_release
    )"
    printf '%s\n' "$out" | grep -q 'taking over the stale lock' \
        || { echo "CHECK FAILED: the exec hand-off's lock was not convicted when its beat went silent"; fails=$((fails + 1)); }
    printf '%s\n' "$out" | grep -q 'ACQUIRED' \
        || { echo "CHECK FAILED: the exec hand-off's silent lock was not taken over"; fails=$((fails + 1)); }

    . "$lib"
    device_lock_acquire "polite" || { echo "CHECK FAILED: could not acquire after the fixtures"; fails=$((fails + 1)); }
    [ -d "$(device_lock_path)" ] || { echo "CHECK FAILED: the lock directory is missing while held"; fails=$((fails + 1)); }
    device_lock_release
    [ ! -e "$(device_lock_path)" ] \
        || { echo "CHECK FAILED: device_lock_release left the lock directory behind"; fails=$((fails + 1)); }

    rm -rf "$d"
    if [ "$fails" -gt 0 ]; then
        echo "DEVICE-LOCK-SELFCHECK=FAILED ($fails)"
        return 1
    fi
    echo "DEVICE-LOCK-SELFCHECK=OK (5 fixtures, 14 checks)"
    return 0
}

if [ "${BASH_SOURCE[0]}" = "$0" ] && [ "${1:-}" = "--self-check" ]; then
    ci_device_lock_self_check || exit 1
    exit 0
fi
