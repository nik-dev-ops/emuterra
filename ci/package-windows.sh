#!/usr/bin/env bash
# Build the Windows installer with NSIS (exit 77 when makensis is missing).
#
# Usage: bash ci/package-windows.sh [--bin-dir DIR] [--out DIR] [--version V] [--check]

set -u -o pipefail

cd "$(dirname "$0")/.." || exit 1
export PATH="$HOME/.cargo/bin:$PATH"

BIN_DIR=""
OUT_DIR="dist"
VERSION="${EMUTERRA_VERSION:-}"
CHECK_ONLY=0

while [ $# -gt 0 ]; do
    case "$1" in
        --bin-dir) BIN_DIR="${2:-}"; shift 2 ;;
        --out)    OUT_DIR="${2:-}"; shift 2 ;;
        --version) VERSION="${2:-}"; shift 2 ;;
        --check)  CHECK_ONLY=1; shift ;;
        -h|--help) sed -n '2,40p' "$0"; exit 0 ;;
        *) echo "package-windows: unknown option '$1'" >&2; exit 2 ;;
    esac
done

if [ -z "$VERSION" ]; then
    VERSION="$(sed -n 's/^version = "\(.*\)"$/\1/p' crates/emuterra-cli/Cargo.toml | head -1)"
fi
[ -n "$VERSION" ] || VERSION="0.0.0-dev"
VERSION_NUM="$(printf '%s' "$VERSION" | awk -F. '{printf "%d.%d.%d.0", $1, $2, $3}')"

NSI="packaging/windows/emuterra.nsi"
NOTICES="THIRD-PARTY-NOTICES.txt"
STAGE=""

cleanup() {
    [ -n "$STAGE" ] && rm -rf "$STAGE"
    return 0
}
trap cleanup EXIT

if [ "$CHECK_ONLY" = "1" ]; then
    fail=0
    for f in "$NSI" "LICENSE" "packaging/README.txt" "assets/icons/app.ico"; do
        if [ -f "$f" ]; then
            echo "ok   $f"
        else
            echo "MISS $f" >&2
            fail=1
        fi
    done
    if [ -f "$NOTICES" ]; then
        echo "ok   $NOTICES"
    else
        echo "MISS $NOTICES" >&2
        fail=1
    fi
    need() {
        if grep -qF -- "$2" "$NSI"; then
            echo "ok   nsi: $1"
        else
            echo "MISS nsi: $1" >&2
            fail=1
        fi
    }
    need "per-user install, no elevation"        'RequestExecutionLevel user'
    need "per-user install directory"             '$LOCALAPPDATA\Programs\emuterra'
    need "per-machine install on request"         '/ALLUSERS'
    need "the uninstaller removes the program"      'Delete "$INSTDIR\emt.exe"'
    need "the data survives an uninstall"         '/PURGE'
    need "the licence page"                       'MUI_PAGE_LICENSE'
    need "the licence is installed"               'File "LICENSE.txt"'
    need "the notices file is installed"          'THIRD-PARTY-NOTICES.txt'
    need "a Start-menu entry"                     'CreateShortCut "$SMPROGRAMS'
    need "the window's shortcut goes through the launcher" 'CreateShortCut "$SMPROGRAMS\emuterra\Emuterra.lnk" "$INSTDIR\emt.exe" "launch"'
    need "the uninstaller is written"             'WriteUninstaller'
    need "the Add/Remove Programs entry"          'UninstallString'
    exit "$fail"
fi

if ! command -v makensis >/dev/null 2>&1; then
    cat >&2 <<'EOF'
SKIP: `makensis` is not installed, so the Windows installer was not built.
      This is a missing tool, not a fault in the product.
      On Debian/Ubuntu: sudo apt-get install -y nsis
EOF
    exit 77
fi

if [ -z "$BIN_DIR" ]; then
    if ! cargo xwin --version >/dev/null 2>&1; then
        cat >&2 <<'EOF'
SKIP: `cargo xwin` is not installed, so the Windows binaries were not built
      and the installer was not built either.
      Install it with: cargo install cargo-xwin
EOF
        exit 77
    fi
    echo "== building the Windows binaries (dist profile) =="
    cargo xwin build --profile dist --locked --target x86_64-pc-windows-msvc \
        -p emuterra-cli -p emuterra-ui --features emuterra-cli/trust,emuterra-cli/ai || exit 1
    BIN_DIR="target/x86_64-pc-windows-msvc/dist"
fi

for exe in emt.exe emuterra-gui.exe; do
    if [ ! -f "$BIN_DIR/$exe" ]; then
        echo "package-windows: $BIN_DIR/$exe is missing." >&2
        echo "  The installer cannot be built without it." >&2
        exit 1
    fi
done

STAGE="$(mktemp -d "${TMPDIR:-/tmp}/emuterra-nsis.XXXXXX")" || exit 1
cp "$NSI" "$STAGE/emuterra.nsi" || exit 1
cp "$BIN_DIR/emt.exe" "$STAGE/emt.exe" || exit 1
cp "$BIN_DIR/emuterra-gui.exe" "$STAGE/emuterra-gui.exe" || exit 1
cp "assets/icons/app.ico" "$STAGE/app.ico" || exit 1
cp "$NOTICES" "$STAGE/THIRD-PARTY-NOTICES.txt" || exit 1
cp "packaging/README.txt" "$STAGE/README.txt" || exit 1

cp "LICENSE" "$STAGE/LICENSE.txt" || exit 1

mkdir -p "$OUT_DIR" || exit 1
OUT_DIR="$(cd "$OUT_DIR" && pwd)"
OUTFILE="$OUT_DIR/emuterra-$VERSION-setup.exe"

UAC_DEFINE=""
if find /usr/share /usr/local/share -name 'UAC.nsh' -print -quit 2>/dev/null | grep -q .; then
    UAC_DEFINE="-DHAVE_UAC"
    echo "== the UAC plug-in is present: /ALLUSERS asks for elevation =="
else
    echo "== the UAC plug-in is absent: /ALLUSERS needs an administrator prompt =="
fi

echo "== makensis =="
( cd "$STAGE" && makensis \
    -DVERSION="$VERSION" \
    -DVERSION_NUM="$VERSION_NUM" \
    -DOUTFILE="$OUTFILE" \
    $UAC_DEFINE \
    emuterra.nsi ) || exit 1

if [ ! -f "$OUTFILE" ]; then
    echo "package-windows: makensis reported success but $OUTFILE is not there." >&2
    exit 1
fi

ls -l "$OUTFILE"
echo "package-windows: the installer is $OUTFILE"
