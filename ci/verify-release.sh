#!/usr/bin/env bash
# Verify a release directory made by ci/release.sh.
#
# Usage: bash ci/verify-release.sh [--dist DIR] [--version V]

set -u -o pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT" || exit 1

DIST="dist"
VERSION=""

while [ $# -gt 0 ]; do
    case "$1" in
        --dist) DIST="${2:-}"; shift 2 ;;
        --version) VERSION="${2:-}"; shift 2 ;;
        -h|--help) sed -n '2,40p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
        *) printf 'verify-release: unknown option %s\n' "$1" >&2; exit 2 ;;
    esac
done

DIST="$(cd "$DIST" 2>/dev/null && pwd)" || {
    printf 'verify-release: there is no release directory at %s\n' "$DIST" >&2
    exit 2
}

FAILS=0
SKIPS=0
ok()   { printf 'OK   %s\n' "$*"; }
skip() { printf 'SKIP: %s\n' "$*"; SKIPS=$((SKIPS + 1)); }
fail() { printf 'FAIL %s\n' "$*"; FAILS=$((FAILS + 1)); }

WORK="$(mktemp -d "${TMPDIR:-/tmp}/emuterra-verify.XXXXXX")" || exit 1
XVFB_PID=""
cleanup() {
    [ -n "$XVFB_PID" ] && kill "$XVFB_PID" 2>/dev/null
    rm -rf "$WORK"
    return 0
}
trap cleanup EXIT

export EMUTERRA_SSH_CONFIG="/nonexistent/emuterra-no-such-config"

if [ -z "$VERSION" ] && [ -f "$DIST/manifest.json" ]; then
    VERSION="$(python3 - "$DIST/manifest.json" <<'PY'
import json
import sys

try:
    print(json.load(open(sys.argv[1], encoding="utf-8"))["version"])
except Exception:
    pass
PY
)"
fi
if [ -z "$VERSION" ]; then
    VERSION="$(sed -n 's/^version = "\(.*\)"$/\1/p' crates/emuterra-cli/Cargo.toml | head -1)"
fi
[ -n "$VERSION" ] || { printf 'verify-release: cannot tell the version\n' >&2; exit 2; }
printf 'verify-release: %s in %s\n\n' "$VERSION" "$DIST"

if [ ! -f "$DIST/SHA256SUMS" ]; then
    fail "checksums — there is no SHA256SUMS in $DIST"
else
    if ( cd "$DIST" && sha256sum -c --quiet SHA256SUMS ); then
        ok "checksums — $(wc -l < "$DIST/SHA256SUMS" | tr -d ' ') files match SHA256SUMS"
    else
        fail "checksums — a file does not match SHA256SUMS"
    fi

    UNLISTED="$(cd "$DIST" && for f in *; do
        [ -f "$f" ] || continue
        case "$f" in
            SHA256SUMS|release-report.txt|*.minisig|*.signed) continue ;;
        esac
        grep -q "  $f\$" SHA256SUMS || printf '%s\n' "$f"
    done)"
    if [ -n "$UNLISTED" ]; then
        fail "checksums — not listed in SHA256SUMS: $(printf '%s ' $UNLISTED)"
    else
        ok "checksums — every artefact is listed"
    fi
fi

if [ ! -f "$DIST/THIRD-PARTY-NOTICES.txt" ]; then
    fail "notices — THIRD-PARTY-NOTICES.txt is not in the release"
elif ! cmp -s "$DIST/THIRD-PARTY-NOTICES.txt" "$ROOT/THIRD-PARTY-NOTICES.txt"; then
    fail "notices — the shipped file is not the repository's THIRD-PARTY-NOTICES.txt"
elif python3 ci/check-notices.py > "$WORK/notices.txt" 2>&1; then
    ok "notices — the shipped file is the repository's and the notices check is clean"
else
    fail "notices — ci/check-notices.py is not clean: $(tail -1 "$WORK/notices.txt")"
fi

if [ ! -d "$DIST/sbom" ]; then
    skip "the SBOM — there is no sbom/ directory (cargo-cyclonedx was not available at build time)"
else
    SBOMS="$(find "$DIST/sbom" -maxdepth 1 -name '*.cdx.json' | wc -l | tr -d ' ')"
    if [ "$SBOMS" = "0" ]; then
        fail "the SBOM — sbom/ holds no CycloneDX file"
    elif ! ( cd "$DIST/sbom" && sha256sum -c --quiet SHA256SUMS ); then
        fail "the SBOM — a file does not match sbom/SHA256SUMS"
    else
        bad="$(python3 - "$DIST/sbom" <<'PY'
import json
import pathlib
import sys

bad = []
for path in sorted(pathlib.Path(sys.argv[1]).glob("*.cdx.json")):
    try:
        data = json.loads(path.read_text(encoding="utf-8"))
    except Exception as error:
        bad.append(f"{path.name}: {error}")
        continue
    if data.get("bomFormat") != "CycloneDX":
        bad.append(f"{path.name}: bomFormat is {data.get('bomFormat')!r}")
print("\n".join(bad))
PY
)"
        if [ -n "$bad" ]; then
            fail "the SBOM — $bad"
        else
            ok "the SBOM — $SBOMS CycloneDX files, checksummed and parsable"
        fi
    fi
fi

if [ ! -f "$DIST/manifest.json" ]; then
    fail "the manifest — manifest.json is not in the release"
else
    MANIFEST_ANSWER="$(python3 - "$DIST/manifest.json" "$DIST" "$VERSION" <<'PY'
import hashlib
import json
import os
import sys

path, dist, version = sys.argv[1], sys.argv[2], sys.argv[3]
try:
    data = json.load(open(path, encoding="utf-8"))
except Exception as error:
    print(f"the manifest does not parse: {error}")
    raise SystemExit(0)
problems = []
if data.get("version") != version:
    problems.append(f"version is {data.get('version')!r}, not {version!r}")
if data.get("channel") not in ("stable", "beta"):
    problems.append(f"channel is {data.get('channel')!r}")
if not data.get("artefacts"):
    problems.append("it names no artefact")
for entry in data.get("artefacts") or []:
    name = entry.get("name")
    url = entry.get("url", "")
    file = os.path.join(dist, os.path.basename(url))
    if not os.path.isfile(file):
        problems.append(f"{name}: {os.path.basename(url)} is not in the directory")
        continue
    size = os.path.getsize(file)
    if entry.get("size") != size:
        problems.append(f"{name}: the manifest says {entry.get('size')} bytes and the file is {size}")
    with open(file, "rb") as handle:
        digest = hashlib.sha256(handle.read()).hexdigest()
    if entry.get("sha256", "").lower() != digest:
        problems.append(f"{name}: the manifest's SHA-256 is not the file's")
if problems:
    print("; ".join(problems))
else:
    print(f"{len(data['artefacts'])} artefact(s), each with the file's own size and SHA-256")
PY
)"
    case "$MANIFEST_ANSWER" in
        *"each with the file's own"*) ok "the manifest — $MANIFEST_ANSWER" ;;
        *) fail "the manifest — $MANIFEST_ANSWER" ;;
    esac
fi

if [ ! -f "$DIST/EULA.txt" ]; then
    fail "the licence — EULA.txt is not in the release"
elif grep -qi 'draft' "$DIST/EULA.txt"; then
    case "$VERSION" in
        *-*) ok "the licence — the DRAFT EULA, which a pre-release ($VERSION) may ship" ;;
        *) fail "the licence — the DRAFT EULA and $VERSION is a final release" ;;
    esac
else
    ok "the licence — EULA.txt is not the draft"
fi

display_answers() {
    local num="$1"
    if command -v xdotool >/dev/null 2>&1; then
        DISPLAY=":${num}" xdotool getdisplaygeometry >/dev/null 2>&1 && return 0
    fi
    [ -S "/tmp/.X11-unix/X${num}" ] && return 0
    grep -qa "@/tmp/.X11-unix/X${num}" /proc/net/unix 2>/dev/null && return 0
    return 1
}

start_xvfb() {
    local num=93
    while [ -e "/tmp/.X11-unix/X${num}" ]; do
        num=$((num + 1))
    done
    Xvfb ":${num}" -screen 0 1280x800x24 >/dev/null 2>&1 &
    XVFB_PID=$!
    local waited=0
    while [ "$waited" -lt 50 ]; do
        if display_answers "$num"; then
            printf '%s' "$num"
            return 0
        fi
        kill -0 "$XVFB_PID" 2>/dev/null || break
        sleep 0.2
        waited=$((waited + 1))
    done
    kill "$XVFB_PID" 2>/dev/null
    XVFB_PID=""
    return 1
}

stop_xvfb() {
    [ -n "$XVFB_PID" ] && kill "$XVFB_PID" 2>/dev/null
    XVFB_PID=""
}

version_of() {
    local program="$1" home="$2"
    HOME="$home" \
    XDG_CONFIG_HOME="$home/.config" \
    XDG_DATA_HOME="$home/.local/share" \
    XDG_CACHE_HOME="$home/.cache" \
    EMUTERRA_SSH_CONFIG="$EMUTERRA_SSH_CONFIG" \
    "$program" --version 2>/dev/null | head -1
}

ZIP="$DIST/emuterra-$VERSION-linux-x64-portable.zip"
if [ ! -f "$ZIP" ]; then
    fail "the Linux portable zip — emuterra-$VERSION-linux-x64-portable.zip is not in the release"
else
    UNPACK="$WORK/linux-zip"
    HOME_DIR="$WORK/linux-zip-home"
    mkdir -p "$UNPACK" "$HOME_DIR"
    python3 - "$ZIP" "$UNPACK" <<'PY'
import sys
import zipfile
with zipfile.ZipFile(sys.argv[1]) as z:
    z.extractall(sys.argv[2])
PY
    TOP="$(find "$UNPACK" -mindepth 1 -maxdepth 1 -type d | head -1)"
    chmod +x "$TOP/emt" "$TOP/emuterra-gui" 2>/dev/null
    if [ ! -f "$TOP/portable.flag" ]; then
        fail "the Linux portable zip — portable.flag is not beside the executables"
    else
        LINE="$(version_of "$TOP/emt" "$HOME_DIR")"
        case "$LINE" in
            "emt $VERSION"*)
                ok "the Linux portable zip — portable.flag beside the executables; '$LINE'"
                ;;
            *)
                fail "the Linux portable zip — --version printed '$LINE'"
                ;;
        esac
        (
            cd "$TOP" || exit 1
            HOME="$HOME_DIR" \
            XDG_CONFIG_HOME="$HOME_DIR/.config" \
            XDG_DATA_HOME="$HOME_DIR/.local/share" \
            XDG_CACHE_HOME="$HOME_DIR/.cache" \
            EMUTERRA_SSH_CONFIG="$EMUTERRA_SSH_CONFIG" \
            "$TOP/emt" config set ui.theme emuterra-dark
        ) >/dev/null 2>&1
        if [ ! -f "$TOP/data/config/settings.toml" ]; then
            fail "the Linux portable zip — the settings were not written into the unpacked copy"
        elif [ -n "$(find "$HOME_DIR" -mindepth 1 | head -1)" ]; then
            fail "the Linux portable zip — it wrote outside its own directory: $(find "$HOME_DIR" -mindepth 1 | head -1)"
        else
            ok "the Linux portable zip — the settings land inside the copy and nothing is written outside"
        fi

        if ! command -v Xvfb >/dev/null 2>&1; then
            skip "the Linux portable window — Xvfb is not installed"
        else
            DISPLAY_NUM="$(start_xvfb)" || {
                skip "the Linux portable window — Xvfb did not start"
                DISPLAY_NUM=""
            }
            if [ -n "${DISPLAY_NUM:-}" ]; then
                (
                    cd "$TOP" || exit 1
                    HOME="$HOME_DIR" \
                    XDG_CONFIG_HOME="$HOME_DIR/.config" \
                    XDG_DATA_HOME="$HOME_DIR/.local/share" \
                    XDG_CACHE_HOME="$TOP/driver-cache" \
                    EMUTERRA_SSH_CONFIG="$EMUTERRA_SSH_CONFIG" \
                    DISPLAY=":${DISPLAY_NUM}" WAYLAND_DISPLAY='' \
                    "$TOP/emuterra-gui" --verify 60
                ) >/dev/null 2>&1
                rc=$?
                stop_xvfb
                if [ "$rc" != "0" ]; then
                    fail "the Linux portable window — it did not draw (exit $rc)"
                elif [ -n "$(find "$HOME_DIR" -mindepth 1 | head -1)" ]; then
                    fail "the Linux portable window — it wrote outside its own directory"
                else
                    ok "the Linux portable window — it drew from the unpacked copy and wrote nothing outside"
                fi
            fi
        fi
    fi
fi

TARBALL="$DIST/emuterra-$VERSION-linux-x64.tar.gz"
if [ ! -f "$TARBALL" ]; then
    fail "the Linux tar.gz — emuterra-$VERSION-linux-x64.tar.gz is not in the release"
else
    UNPACK="$WORK/linux-tar"
    HOME_DIR="$WORK/linux-tar-home"
    mkdir -p "$UNPACK" "$HOME_DIR"
    if ! tar -xzf "$TARBALL" -C "$UNPACK"; then
        fail "the Linux tar.gz — it does not unpack"
    else
        TOP="$(find "$UNPACK" -mindepth 1 -maxdepth 1 -type d | head -1)"
        chmod +x "$TOP/emt" "$TOP/emuterra-gui" 2>/dev/null
        LINE="$(version_of "$TOP/emt" "$HOME_DIR")"
        case "$LINE" in
            "emt $VERSION"*)
                if [ -x "$TOP/emuterra-gui" ] && [ -f "$TOP/THIRD-PARTY-NOTICES.txt" ]; then
                    ok "the Linux tar.gz — unpacked and run: '$LINE' (the window and the notices are in it)"
                else
                    fail "the Linux tar.gz — it holds no window or no notices"
                fi
                ;;
            *)
                fail "the Linux tar.gz — --version printed '$LINE'"
                ;;
        esac
    fi
fi

APPIMAGE="$DIST/emuterra-$VERSION-linux-x64.AppImage"
if [ ! -f "$APPIMAGE" ]; then
    skip "the AppImage — none was built (appimagetool and the AppImage runtime are not on this machine)"
elif ! command -v Xvfb >/dev/null 2>&1; then
    skip "the AppImage — Xvfb is not installed"
else
    HOME_DIR="$WORK/appimage-home"
    mkdir -p "$HOME_DIR"
    DISPLAY_NUM="$(start_xvfb)" || {
        skip "the AppImage — Xvfb did not start"
        DISPLAY_NUM=""
    }
    if [ -n "${DISPLAY_NUM:-}" ]; then
        chmod +x "$APPIMAGE"
        (
            HOME="$HOME_DIR" \
            XDG_CONFIG_HOME="$HOME_DIR/.config" \
            XDG_DATA_HOME="$HOME_DIR/.local/share" \
            XDG_CACHE_HOME="$HOME_DIR/.cache" \
            EMUTERRA_SSH_CONFIG="$EMUTERRA_SSH_CONFIG" \
            DISPLAY=":${DISPLAY_NUM}" WAYLAND_DISPLAY='' \
            "$APPIMAGE" --verify 60
        ) >/dev/null 2>&1
        rc=$?
        stop_xvfb
        if [ "$rc" = "0" ]; then
            ok "the AppImage — it drew under Xvfb"
        else
            fail "the AppImage — it did not draw (exit $rc)"
        fi
    fi
fi

WINDOWS_SEES=""
if command -v powershell.exe >/dev/null 2>&1; then
    WIN_PATH="$(wslpath -w "$DIST" 2>/dev/null || true)"
    if [ -n "$WIN_PATH" ] && timeout 60 powershell.exe -NoProfile -NonInteractive \
        -Command "if (Test-Path '$WIN_PATH') { 'yes' }" 2>/dev/null | grep -q yes; then
        WINDOWS_SEES="$WIN_PATH"
    fi
fi

WINDOWS_ZIP="$DIST/emuterra-$VERSION-x64-portable.zip"
if [ ! -f "$WINDOWS_ZIP" ]; then
    skip "the Windows portable zip — none was built (there were no Windows binaries)"
elif [ -z "$WINDOWS_SEES" ]; then
    skip "the Windows portable zip — Windows cannot see this checkout: \\\\wsl.localhost\\ is not shared, and nothing is written outside the repository"
else
    UNPACK="$WORK/windows-zip"
    mkdir -p "$UNPACK"
    python3 - "$WINDOWS_ZIP" "$UNPACK" <<'PY'
import sys
import zipfile
with zipfile.ZipFile(sys.argv[1]) as z:
    z.extractall(sys.argv[2])
PY
    TOP="$(find "$UNPACK" -mindepth 1 -maxdepth 1 -type d | head -1)"
    TOP_WIN="$(wslpath -w "$TOP")"
    REG_BEFORE="$(timeout 60 powershell.exe -NoProfile -NonInteractive -Command \
        "reg query HKCU\\Software\\emuterra 2>\$null; reg query HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\emuterra 2>\$null; (Get-ChildItem -Recurse \$env:APPDATA\\emuterra -ErrorAction SilentlyContinue | Measure-Object).Count" 2>/dev/null)"
    WINDOWS_ANSWER="$(timeout 180 powershell.exe -NoProfile -NonInteractive -Command "
        \$ErrorActionPreference = 'Stop'
        Set-Location '$TOP_WIN'
        New-Item -ItemType Directory -Force '$TOP_WIN\\win-home' | Out-Null
        \$env:APPDATA = '$TOP_WIN\\win-home\\AppData\\Roaming'
        \$env:LOCALAPPDATA = '$TOP_WIN\\win-home\\AppData\\Local'
        \$env:USERPROFILE = '$TOP_WIN\\win-home'
        \$env:HOME = '$TOP_WIN\\win-home'
        & '.\\emt.exe' --version
        & '.\\emt.exe' config set ui.theme emuterra-dark
        exit \$LASTEXITCODE
    " 2>/dev/null)"
    rc=$?
    REG_AFTER="$(timeout 60 powershell.exe -NoProfile -NonInteractive -Command \
        "reg query HKCU\\Software\\emuterra 2>\$null; reg query HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\emuterra 2>\$null; (Get-ChildItem -Recurse \$env:APPDATA\\emuterra -ErrorAction SilentlyContinue | Measure-Object).Count" 2>/dev/null)"
    VERSION_WIN="$(printf '%s\n' "$WINDOWS_ANSWER" | head -1 | tr -d '\r')"
    if [ "$REG_BEFORE" != "$REG_AFTER" ]; then
        fail "the Windows portable zip — the registry or the user's %APPDATA%\\emuterra changed"
    elif [ "$rc" != "0" ]; then
        fail "the Windows portable zip — it did not run (exit $rc)"
    elif [ ! -f "$TOP/data/config/settings.toml" ]; then
        fail "the Windows portable zip — the settings were not written into the unpacked copy"
    elif [ -n "$(find "$TOP/win-home" -mindepth 1 | head -1)" ]; then
        fail "the Windows portable zip — it wrote outside its own directory: $(find "$TOP/win-home" -mindepth 1 | head -1)"
    else
        case "$VERSION_WIN" in
            "emt $VERSION"*)
                ok "the Windows portable zip — ran from a temporary directory: '$VERSION_WIN'; the settings landed inside it, no registry write, no %APPDATA% write"
                ;;
            *)
                fail "the Windows portable zip — --version printed '$VERSION_WIN'"
                ;;
        esac
    fi
fi

SETUP="$DIST/emuterra-$VERSION-setup.exe"
if [ ! -f "$SETUP" ]; then
    skip "the NSIS installer — emuterra-$VERSION-setup.exe is not in the release (makensis is not installed, or the installer was not built)"
elif [ -z "$WINDOWS_SEES" ]; then
    skip "the NSIS installer — Windows cannot see this checkout: \\wsl.localhost\\ is not shared"
else
    SETUP_WIN="$(wslpath -w "$SETUP")"
    OWNER_INSTALL="$(timeout 60 powershell.exe -NoProfile -NonInteractive -Command \
        "if (Test-Path HKCU:\\Software\\emuterra) { 'yes' } else { 'no' }" 2>/dev/null | tr -d '\r')"
    if [ "$OWNER_INSTALL" = "yes" ]; then
        skip "the NSIS installer — HKCU\\Software\\emuterra already exists (an existing install); refusing to overwrite it"
    else
        NSIS_OUT="$(timeout 600 powershell.exe -NoProfile -NonInteractive -ExecutionPolicy Bypass \
            -File "$(wslpath -w ci/verify-nsis.ps1)" -Setup "$SETUP_WIN" 2>&1 | tr -d '\r')"
        INSTALL_EXIT="$(printf '%s\n' "$NSIS_OUT" | sed -n 's/^install_exit=//p' | head -1)"
        UNINSTALL_EXIT="$(printf '%s\n' "$NSIS_OUT" | sed -n 's/^uninstall_exit=//p' | head -1)"
        INSTALLED_VERSION="$(printf '%s\n' "$NSIS_OUT" | sed -n 's/^version=//p' | head -1)"
        KEPT="$(printf '%s\n' "$NSIS_OUT" | sed -n 's/^kept=//p' | head -1)"
        if [ "$INSTALL_EXIT" != "0" ]; then
            printf '%s\n' "$NSIS_OUT" | sed 's/^/     /' >&2
            fail "the NSIS installer — the silent install failed (exit ${INSTALL_EXIT:-none})"
        elif [ "$UNINSTALL_EXIT" != "0" ]; then
            printf '%s\n' "$NSIS_OUT" | sed 's/^/     /' >&2
            fail "the NSIS installer — the silent uninstall failed (exit ${UNINSTALL_EXIT:-none})"
        elif [ "$KEPT" != "True" ]; then
            printf '%s\n' "$NSIS_OUT" | sed 's/^/     /' >&2
            fail "the NSIS installer — the uninstall did not keep %APPDATA%\\emuterra\\keep-me.txt"
        else
            ok "the NSIS installer — silent install into a temporary profile, run ('$INSTALLED_VERSION'), and the uninstall kept the data"
        fi
    fi
fi

echo
if [ "$FAILS" -gt 0 ]; then
    printf 'verify-release: %d failed, %d skipped\n' "$FAILS" "$SKIPS"
    exit 1
fi
if [ "$SKIPS" -gt 0 ]; then
    printf 'verify-release: every check that could run passed; %d skipped (77)\n' "$SKIPS"
    exit 77
fi
printf 'verify-release: every check ran and passed\n'
exit 0
