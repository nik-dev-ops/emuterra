#!/usr/bin/env bash
# Build release packages.
#
# Usage: bash ci/package.sh [--bin-dir DIR] [--out DIR] [--version V] [--only windows|linux|portable] [--check]

set -u -o pipefail

cd "$(dirname "$0")/.." || exit 1
export PATH="$HOME/.cargo/bin:$PATH"

BIN_DIR=""
OUT_DIR="dist"
VERSION="${EMUTERRA_VERSION:-}"
ONLY="all"

while [ $# -gt 0 ]; do
    case "$1" in
        --bin-dir) BIN_DIR="${2:-}"; shift 2 ;;
        --out)    OUT_DIR="${2:-}"; shift 2 ;;
        --version) VERSION="${2:-}"; shift 2 ;;
        --only)   ONLY="${2:-}"; shift 2 ;;
        --check)  ONLY="check"; shift ;;
        -h|--help) sed -n '2,40p' "$0"; exit 0 ;;
        *) echo "package: unknown option '$1'" >&2; exit 2 ;;
    esac
done

if [ -z "$VERSION" ]; then
    VERSION="$(sed -n 's/^version = "\(.*\)"$/\1/p' crates/emuterra-cli/Cargo.toml | head -1)"
fi
[ -n "$VERSION" ] || VERSION="0.0.0-dev"

export EMUTERRA_SSH_CONFIG="${EMUTERRA_SSH_CONFIG:-/nonexistent/emuterra-no-such-config}"

if [ "$ONLY" = "check" ]; then
    fail=0
    bash ci/package-windows.sh --check || fail=1
    bash ci/package-linux.sh --check || fail=1
    for f in packaging/README.txt packaging/windows/emuterra.nsi \
             LICENSE packaging/linux/emuterra.desktop \
             packaging/linux/AppRun packaging/linux/emuterra.svg; do
        if [ -f "$f" ]; then
            echo "ok   $f"
        else
            echo "MISS $f" >&2
            fail=1
        fi
    done
    exit "$fail"
fi

mkdir -p "$OUT_DIR" || exit 1

PRODUCED=0

if [ -z "$BIN_DIR" ]; then
    echo "== building the Linux binaries (dist profile) =="
    cargo build --profile dist --locked --workspace --features emuterra-cli/trust,emuterra-cli/ai || exit 1
    BIN_DIR="target/dist"
fi

IS_WINDOWS=0
if [ -f "$BIN_DIR/emt.exe" ]; then
    IS_WINDOWS=1
fi

WORK="$(mktemp -d "${TMPDIR:-/tmp}/emuterra-package.XXXXXX")" || exit 1
cleanup() {
    if [ -n "${XVFB_PID:-}" ]; then
        kill "$XVFB_PID" 2>/dev/null
    fi
    rm -rf "$WORK"
    return 0
}
trap cleanup EXIT

build_portable_zip() {    local root="$1" out="$2"
    python3 - "$root" "$out" <<'PY'
import os
import sys
import zipfile

root, out = sys.argv[1], sys.argv[2]
epoch = int(os.environ.get("SOURCE_DATE_EPOCH", "0") or "0")
import time
stamp = time.gmtime(epoch if epoch else time.time())[:6]

entries = []
for dirpath, dirnames, filenames in os.walk(root):
    dirnames.sort()
    for name in sorted(filenames):
        full = os.path.join(dirpath, name)
        entries.append((full, os.path.relpath(full, root)))

with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as z:
    for full, arc in entries:
        info = zipfile.ZipInfo(arc.replace(os.sep, "/"), date_time=stamp)
        executable = os.access(full, os.X_OK)
        info.external_attr = (0o755 if executable else 0o644) << 16
        info.compress_type = zipfile.ZIP_DEFLATED
        with open(full, "rb") as handle:
            z.writestr(info, handle.read())
print("wrote", out, "with", len(entries), "entries")
PY
}

is_windows_host() {
    case "$(uname -s 2>/dev/null)" in
        MINGW*|MSYS*|CYGWIN*|Windows_NT) return 0 ;;
    esac
    [ "${OS:-}" = "Windows_NT" ]
}

prove_portable_zip() {
    local zip="$1"
    local unpack="$WORK/unpack"
    local fakehome="$WORK/home"
    mkdir -p "$unpack" "$fakehome" || return 1
    python3 - "$zip" "$unpack" <<'PY'
import sys
import zipfile
with zipfile.ZipFile(sys.argv[1]) as z:
    z.extractall(sys.argv[2])
PY
    chmod +x "$unpack"/*/emt "$unpack"/*/emuterra-gui 2>/dev/null
    local root
    root="$(find "$unpack" -mindepth 1 -maxdepth 1 -type d | head -1)"
    if [ -z "$root" ]; then
        echo "prove: the zip has no top-level directory" >&2
        return 1
    fi

    if [ ! -f "$root/portable.flag" ]; then
        echo "prove: $root/portable.flag is missing" >&2
        return 1
    fi
    echo "prove: the flag is beside the executables"

    if [ "$IS_WINDOWS" = "1" ] && ! is_windows_host; then
        echo "prove: SKIP the run proof — the zip holds Windows executables and this host is $(uname -s)"
        echo "prove: the flag is beside the executables and the archive is well formed"
        return 0
    fi

    local cli="$root/emt"
    [ -x "$cli" ] || cli="$root/emt.exe"
    if [ ! -x "$cli" ]; then
        echo "prove: the zip holds no command line to run" >&2
        return 1
    fi
    (
        cd "$root" || exit 1
        HOME="$fakehome" \
        XDG_CONFIG_HOME="$fakehome/.config" \
        XDG_DATA_HOME="$fakehome/.local/share" \
        XDG_CACHE_HOME="$fakehome/.cache" \
        "$cli" config set ui.theme emuterra-dark
    ) >/dev/null 2>&1
    local set_rc=$?
    if [ "$set_rc" != "0" ]; then
        echo "prove: 'config set' in the unpacked copy failed (exit $set_rc)" >&2
        return 1
    fi
    if [ ! -f "$root/data/config/settings.toml" ]; then
        echo "prove: the settings were not written into $root/data/config/" >&2
        return 1
    fi
    echo "prove: the settings were written into the unpacked copy"

    local written
    written="$(find "$fakehome" -mindepth 1 | head -5)"
    if [ -n "$written" ]; then
        echo "prove: the program wrote outside its own directory:" >&2
        echo "$written" >&2
        return 1
    fi
    echo "prove: nothing was written outside the unpacked directory"

    local gui="$root/emuterra-gui"
    [ -x "$gui" ] || gui="$root/emuterra-gui.exe"
    if [ ! -x "$gui" ]; then
        echo "prove: the zip holds no window to run — the draw check did not run" >&2
        return 1
    fi
    if ! command -v Xvfb >/dev/null 2>&1; then
        echo "prove: SKIP the draw check — Xvfb is not installed"
        return 0
    fi
    local display_num=97
    while [ -e "/tmp/.X11-unix/X${display_num}" ]; do
        display_num=$((display_num + 1))
    done
    display_answers() {
        local num="$1"
        if command -v xdotool >/dev/null 2>&1; then
            DISPLAY=":${num}" xdotool getdisplaygeometry >/dev/null 2>&1 && return 0
        fi
        [ -S "/tmp/.X11-unix/X${num}" ] && return 0
        grep -qa "@/tmp/.X11-unix/X${num}" /proc/net/unix 2>/dev/null && return 0
        return 1
    }
    Xvfb ":${display_num}" -screen 0 1280x800x24 >/dev/null 2>&1 &
    XVFB_PID=$!
    local waited=0
    while [ "$waited" -lt 50 ]; do
        display_answers "$display_num" && break
        kill -0 "$XVFB_PID" 2>/dev/null || break
        sleep 0.2
        waited=$((waited + 1))
    done
    (
        cd "$root" || exit 1
        HOME="$fakehome" \
        XDG_CONFIG_HOME="$fakehome/.config" \
        XDG_DATA_HOME="$fakehome/.local/share" \
        XDG_CACHE_HOME="$root/driver-cache" \
        DISPLAY=":${display_num}" \
        WAYLAND_DISPLAY= \
        "$gui" --verify 60
    )
    local rc=$?
    kill "$XVFB_PID" 2>/dev/null
    XVFB_PID=""
    if [ "$rc" != "0" ]; then
        echo "prove: the unpacked window did not draw (exit $rc)" >&2
        return 1
    fi
    echo "prove: the unpacked window drew"

    written="$(find "$fakehome" -mindepth 1 | head -5)"
    if [ -n "$written" ]; then
        echo "prove: the window wrote outside its own directory:" >&2
        echo "$written" >&2
        return 1
    fi
    echo "prove: nothing was written outside the unpacked directory (after the window)"
    return 0
}

PORTABLE_STATUS=0
if [ "$ONLY" = "all" ] || [ "$ONLY" = "portable" ]; then
    echo "== the portable zip =="
    if [ "$IS_WINDOWS" = "1" ]; then
        PLATFORM="x64"
        ZIPNAME="emuterra-$VERSION-x64-portable.zip"
    else
        PLATFORM="linux-x64"
        ZIPNAME="emuterra-$VERSION-linux-x64-portable.zip"
    fi
    STAGE="$WORK/portable/emuterra-$VERSION-$PLATFORM-portable"
    mkdir -p "$STAGE" || exit 1
    if [ "$IS_WINDOWS" = "1" ]; then
        cp "$BIN_DIR/emt.exe" "$STAGE/emt.exe" || exit 1
        cp "$BIN_DIR/emuterra-gui.exe" "$STAGE/emuterra-gui.exe" || exit 1
    else
        cp "$BIN_DIR/emt" "$STAGE/emt" || exit 1
        cp "$BIN_DIR/emuterra-gui" "$STAGE/emuterra-gui" || exit 1
    fi
    : > "$STAGE/portable.flag" || exit 1
    cp "LICENSE" "$STAGE/LICENSE.txt" || exit 1
    cp "THIRD-PARTY-NOTICES.txt" "$STAGE/THIRD-PARTY-NOTICES.txt" || exit 1
    cp "packaging/README.txt" "$STAGE/README.txt" || exit 1
    chmod +x "$STAGE/emt" "$STAGE/emuterra-gui" 2>/dev/null

    ZIP="$OUT_DIR/$ZIPNAME"
    build_portable_zip "$WORK/portable" "$ZIP" || exit 1
    PRODUCED=1
    echo "package: the portable zip is $ZIP"

    echo "== proving the portable zip =="
    if prove_portable_zip "$ZIP"; then
        echo "package: the portable zip is proved"
    else
        echo "package: the portable zip FAILED its proof" >&2
        PORTABLE_STATUS=1
    fi
fi

WINDOWS_STATUS=0
LINUX_STATUS=0
if [ "$ONLY" = "all" ] || [ "$ONLY" = "windows" ]; then
    echo "== the Windows installer =="
    bash ci/package-windows.sh --out "$OUT_DIR" --version "$VERSION" \
        ${BIN_DIR:+--bin-dir "$BIN_DIR"}
    rc=$?
    if [ "$rc" = "77" ]; then
        echo "package: the Windows installer was SKIPPED (no makensis)"
    elif [ "$rc" != "0" ]; then
        WINDOWS_STATUS=1
    else
        PRODUCED=1
    fi
fi
if [ "$ONLY" = "all" ] || [ "$ONLY" = "linux" ]; then
    echo "== the Linux packages =="
    bash ci/package-linux.sh --out "$OUT_DIR" --version "$VERSION" \
        ${BIN_DIR:+--bin-dir "$BIN_DIR"}
    rc=$?
    if [ "$rc" = "77" ]; then
        echo "package: the Linux packages were SKIPPED (no appimagetool)"
    elif [ "$rc" != "0" ]; then
        LINUX_STATUS=1
    else
        PRODUCED=1
    fi
fi

if [ "$PORTABLE_STATUS" != "0" ] || [ "$WINDOWS_STATUS" != "0" ] || [ "$LINUX_STATUS" != "0" ]; then
    exit 1
fi
if [ "$PRODUCED" = "0" ]; then
    echo "package: nothing could be built on this machine — skipped" >&2
    exit 77
fi
exit 0
