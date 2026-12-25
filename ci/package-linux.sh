#!/usr/bin/env bash
# Build the Linux tarball, .deb and AppImage.
#
# Usage: bash ci/package-linux.sh [--bin-dir DIR] [--out DIR] [--version V] [--only both|tar|deb|appimage] [--check]

set -u -o pipefail

cd "$(dirname "$0")/.." || exit 1
export PATH="$HOME/.cargo/bin:$PATH"

BIN_DIR=""
OUT_DIR="dist"
VERSION="${EMUTERRA_VERSION:-}"
CHECK_ONLY=0
ONLY="both"

while [ $# -gt 0 ]; do
    case "$1" in
        --bin-dir) BIN_DIR="${2:-}"; shift 2 ;;
        --out)    OUT_DIR="${2:-}"; shift 2 ;;
        --version) VERSION="${2:-}"; shift 2 ;;
        --only)   ONLY="${2:-}"; shift 2 ;;
        --check)  CHECK_ONLY=1; shift ;;
        -h|--help) sed -n '2,45p' "$0"; exit 0 ;;
        *) echo "package-linux: unknown option '$1'" >&2; exit 2 ;;
    esac
done

case "$ONLY" in
    both|tar|deb|appimage) ;;
    *) echo "package-linux: --only takes both, tar, deb or appimage" >&2; exit 2 ;;
esac

if [ -z "$VERSION" ]; then
    VERSION="$(sed -n 's/^version = "\(.*\)"$/\1/p' crates/emuterra-cli/Cargo.toml | head -1)"
fi
[ -n "$VERSION" ] || VERSION="0.0.0-dev"

NOTICES="THIRD-PARTY-NOTICES.txt"
APPDIR_NAME="emuterra.AppDir"
TARBALL_TOP="emuterra-$VERSION-linux-x64"

max_glibc() {
    local bin="$1"
    if ! command -v objdump >/dev/null 2>&1; then
        echo "unknown (objdump is not installed)"
        return 0
    fi
    local version
    version="$(objdump -T "$bin" 2>/dev/null \
        | grep -o 'GLIBC_[0-9][0-9.]*' \
        | sed 's/^GLIBC_//' \
        | sort -V -u \
        | tail -1)"
    if [ -z "$version" ]; then
        echo "unknown (the file names no GLIBC_ symbol version)"
        return 0
    fi
    echo "GLIBC_$version"
}

if [ "$CHECK_ONLY" = "1" ]; then
    fail=0
    for f in "packaging/linux/emuterra.desktop" "packaging/linux/AppRun" \
             "packaging/linux/emuterra.svg" "packaging/README.txt" "LICENSE" "$NOTICES"; do
        if [ -f "$f" ]; then
            echo "ok   $f"
        else
            echo "MISS $f" >&2
            fail=1
        fi
    done
    if [ -x "packaging/linux/AppRun" ]; then
        echo "ok   AppRun is executable"
    else
        echo "MISS AppRun is not executable" >&2
        fail=1
    fi
    for key in 'Type=Application' 'Exec=emuterra-gui' 'Icon=emuterra' 'Categories='; do
        if grep -qF -- "$key" packaging/linux/emuterra.desktop; then
            echo "ok   desktop: $key"
        else
            echo "MISS desktop: $key" >&2
            fail=1
        fi
    done
    if head -c 5 packaging/linux/emuterra.svg | grep -q "<svg"; then
        echo "ok   the icon is an SVG"
    else
        echo "MISS the icon is not an SVG" >&2
        fail=1
    fi
    exit "$fail"
fi

if [ -z "$BIN_DIR" ]; then
    echo "== building the Linux binaries (dist profile) =="
    cargo build --profile dist --locked --workspace --features emuterra-cli/trust,emuterra-cli/ai || exit 1
    BIN_DIR="target/dist"
fi

for bin in emt emuterra-gui; do
    if [ ! -f "$BIN_DIR/$bin" ]; then
        echo "package-linux: $BIN_DIR/$bin is missing." >&2
        exit 1
    fi
done

mkdir -p "$OUT_DIR" || exit 1
OUT_DIR="$(cd "$OUT_DIR" && pwd)" || exit 1
STAGE="$(mktemp -d "${TMPDIR:-/tmp}/emuterra-linux.XXXXXX")" || exit 1
cleanup() {
    [ -n "${STAGE:-}" ] && rm -rf "$STAGE"
    return 0
}
trap cleanup EXIT

FAKE_HOME="$STAGE/home"
mkdir -p "$FAKE_HOME" || exit 1
SSH_CONFIG="$STAGE/no-such-ssh-config"
export EMUTERRA_SSH_CONFIG="$SSH_CONFIG"

SUMMARY="$OUT_DIR/emuterra-$VERSION-linux-x64.packages.txt"
: > "$SUMMARY" || exit 1
PRODUCED=0
record() {
    if [ "$#" -ge "3" ]; then
        echo "$1: $2 ($3)" >> "$SUMMARY"
    else
        echo "$1: $2" >> "$SUMMARY"
    fi
    if [ "$2" = "built" ]; then
        PRODUCED=$((PRODUCED + 1))
    fi
}

APPDIR="$STAGE/$APPDIR_NAME"
rm -rf "$APPDIR"
mkdir -p "$APPDIR/usr/share/icons/hicolor/scalable/apps" || exit 1
cp "$BIN_DIR/emt" "$APPDIR/emt" || exit 1
cp "$BIN_DIR/emuterra-gui" "$APPDIR/emuterra-gui" || exit 1
cp "LICENSE" "$APPDIR/LICENSE.txt" || exit 1
cp "$NOTICES" "$APPDIR/THIRD-PARTY-NOTICES.txt" || exit 1
cp "packaging/README.txt" "$APPDIR/README.txt" || exit 1
cp "packaging/linux/emuterra.desktop" "$APPDIR/emuterra.desktop" || exit 1
cp "packaging/linux/AppRun" "$APPDIR/AppRun" || exit 1
chmod +x "$APPDIR/AppRun" "$APPDIR/emt" "$APPDIR/emuterra-gui" || exit 1
cp "packaging/linux/emuterra.svg" "$APPDIR/emuterra.svg" || exit 1
cp "packaging/linux/emuterra.svg" "$APPDIR/.DirIcon" || exit 1
cp "packaging/linux/emuterra.svg" \
   "$APPDIR/usr/share/icons/hicolor/scalable/apps/emuterra.svg" || exit 1

GLIBC_GUI="$(max_glibc "$APPDIR/emuterra-gui")"
GLIBC_CLI="$(max_glibc "$APPDIR/emt")"
GLIBC_REPORT="$OUT_DIR/emuterra-$VERSION-linux-x64.glibc.txt"
{
    echo "# the highest GLIBC_ symbol version these binaries need"
    echo "# read with: objdump -T <binary> | grep -o 'GLIBC_[0-9.]*' | sort -V | tail -1"
    echo "# the oldest glibc that can load the program is this version"
    echo "# (the check reads the binary; it never runs it)"
    echo "emuterra-gui: $GLIBC_GUI"
    echo "emt: $GLIBC_CLI"
} > "$GLIBC_REPORT"
echo "== the glibc report =="
cat "$GLIBC_REPORT"
record "$(basename "$GLIBC_REPORT")" "built"

TARBALL="$OUT_DIR/emuterra-$VERSION-linux-x64.tar.gz"
if [ "$ONLY" != "appimage" ] && [ "$ONLY" != "deb" ]; then
    TARDIR="$STAGE/$TARBALL_TOP"
    mkdir -p "$TARDIR" || exit 1
    cp "$BIN_DIR/emt" "$TARDIR/emt" || exit 1
    cp "$BIN_DIR/emuterra-gui" "$TARDIR/emuterra-gui" || exit 1
    cp "LICENSE" "$TARDIR/LICENSE.txt" || exit 1
    cp "$NOTICES" "$TARDIR/THIRD-PARTY-NOTICES.txt" || exit 1
    cp "packaging/README.txt" "$TARDIR/README.txt" || exit 1
    cp "packaging/linux/emuterra.desktop" "$TARDIR/emuterra.desktop" || exit 1
    cp "packaging/linux/emuterra.svg" "$TARDIR/emuterra.svg" || exit 1
    if [ -n "${SOURCE_DATE_EPOCH:-}" ]; then
        tar --sort=name --mtime="@$SOURCE_DATE_EPOCH" --owner=0 --group=0 \
            --numeric-owner -czf "$TARBALL" -C "$STAGE" "$TARBALL_TOP" || exit 1
    else
        tar -czf "$TARBALL" -C "$STAGE" "$TARBALL_TOP" || exit 1
    fi
    echo "package-linux: the tarball is $TARBALL"
    record "$(basename "$TARBALL")" "built"
fi

if [ "$ONLY" != "appimage" ] && [ "$ONLY" != "tar" ]; then
    DEB_FILE="$OUT_DIR/emuterra-$VERSION-linux-x64.deb"
    if ! command -v dpkg-deb >/dev/null 2>&1; then
        echo "package-linux: SKIP the .deb — dpkg-deb is not installed" >&2
        record "$(basename "$DEB_FILE")" "skipped" "dpkg-deb is not installed"
    else
        DEB_ROOT="$STAGE/deb"
        mkdir -p "$DEB_ROOT/DEBIAN" \
                 "$DEB_ROOT/usr/bin" \
                 "$DEB_ROOT/usr/share/applications" \
                 "$DEB_ROOT/usr/share/icons/hicolor/scalable/apps" \
                 "$DEB_ROOT/usr/share/doc/emuterra" || exit 1
        cp "$BIN_DIR/emt" "$DEB_ROOT/usr/bin/emt" || exit 1
        cp "$BIN_DIR/emuterra-gui" "$DEB_ROOT/usr/bin/emuterra-gui" || exit 1
        cp "packaging/linux/emuterra.desktop" \
           "$DEB_ROOT/usr/share/applications/emuterra.desktop" || exit 1
        cp "packaging/linux/emuterra.svg" \
           "$DEB_ROOT/usr/share/icons/hicolor/scalable/apps/emuterra.svg" || exit 1
        cat > "$DEB_ROOT/usr/share/doc/emuterra/copyright" <<'EOF' || exit 1
Format: https://www.debian.org/doc/packaging-manuals/copyright-format/1.0/
Upstream-Name: Emuterra
Source: https://github.com/nik-dev-ops/emuterra

Files: *
Copyright: 2026 The Emuterra contributors
License: GPL-3.0-or-later
 On Debian systems the full text of the GNU General Public License version 3 is
 in /usr/share/common-licenses/GPL-3. The licences of the bundled components are
 in /usr/share/doc/emuterra/THIRD-PARTY-NOTICES.txt.
EOF
        cp "$NOTICES" "$DEB_ROOT/usr/share/doc/emuterra/THIRD-PARTY-NOTICES.txt" || exit 1
        cp "packaging/README.txt" "$DEB_ROOT/usr/share/doc/emuterra/README.txt" || exit 1
        chmod 0755 "$DEB_ROOT/usr/bin/emt" "$DEB_ROOT/usr/bin/emuterra-gui"
        chmod 0755 "$DEB_ROOT/DEBIAN"
        DEB_VERSION="$(printf '%s' "$VERSION" | sed 's/-/~/g')"
        cat > "$DEB_ROOT/DEBIAN/control" <<EOF
Package: emuterra
Version: $DEB_VERSION
Section: net
Priority: optional
Architecture: amd64
Maintainer: Emuterra maintainers <maintainers@emuterra.invalid>
Description: SSH terminal emulator
 A window with bookmarks, an ssh config parser, an embedded terminal, saved
 passwords, SFTP, tunnels and parallel execution.
EOF
        dpkg-deb --build --root-owner-group "$DEB_ROOT" "$DEB_FILE" >/dev/null || exit 1
        echo "package-linux: the .deb is $DEB_FILE"
        record "$(basename "$DEB_FILE")" "built"
    fi
fi

APPIMAGETOOL="${EMUTERRA_APPIMAGETOOL:-}"
if [ -z "$APPIMAGETOOL" ] && command -v appimagetool >/dev/null 2>&1; then
    APPIMAGETOOL="$(command -v appimagetool)"
fi

RUNTIME="${EMUTERRA_APPIMAGE_RUNTIME:-}"

PAYLOAD="$STAGE/appimage.squashfs"
PAYLOAD_LIST="$OUT_DIR/emuterra-$VERSION-linux-x64.AppImage.payload.txt"
PAYLOAD_OK=0
if ! command -v mksquashfs >/dev/null 2>&1; then
    echo "package-linux: SKIP the payload — mksquashfs is not installed" >&2
    record "$(basename "$PAYLOAD_LIST")" "skipped" "mksquashfs is not installed"
else
    echo "== the payload =="
    SQUASHFS_OPTS="-noappend -no-progress -quiet -all-root -no-xattrs -repro"
    mksquashfs "$APPDIR" "$PAYLOAD" $SQUASHFS_OPTS || exit 1
    PAYLOAD_OK=1
    if command -v unsquashfs >/dev/null 2>&1; then
        {
            echo "# what the AppImage carries — the payload's own listing"
            echo "# (the payload is the AppDir, packed; this is what an image would hold)"
            unsquashfs -ll "$PAYLOAD" 2>/dev/null
        } > "$PAYLOAD_LIST"
    else
        {
            echo "# what the AppImage carries — the payload's own listing"
            echo "# unsquashfs is not installed, so the listing could not be read"
        } > "$PAYLOAD_LIST"
    fi
    record "$(basename "$PAYLOAD_LIST")" "built"
fi

APPIMAGE="$OUT_DIR/emuterra-$VERSION-linux-x64.AppImage"
META="$OUT_DIR/emuterra-$VERSION-linux-x64.appimage-meta.txt"
IMAGE_BUILT=0

build_image_with_appimagetool() {
    echo "== appimagetool =="
    ( cd "$STAGE" && ARCH=x86_64 "$APPIMAGETOOL" --no-appstream "$APPDIR_NAME" "$APPIMAGE" ) || return 1
    TOOL_SHA="$(sha256sum "$APPIMAGETOOL" | cut -d' ' -f1)"
    {
        echo "appimagetool: $APPIMAGETOOL"
        echo "appimagetool sha256: $TOOL_SHA"
        if [ -f "ci/appimagetool.sha256" ] \
           && grep -qE '^[0-9a-f]{64}$' "ci/appimagetool.sha256"; then
            PINNED="$(grep -E '^[0-9a-f]{64}$' "ci/appimagetool.sha256" | head -1)"
            if [ "$PINNED" = "$TOOL_SHA" ]; then
                echo "pin: matched ci/appimagetool.sha256"
            else
                echo "pin: MISMATCH — the tool is not the pinned one"
                return 1
            fi
        else
            echo "pin: none written down (ci/appimagetool.sha256 holds no hash)"
        fi
    } > "$META"
    return 0
}

build_image_with_runtime() {
    echo "== the runtime and the payload =="
    if [ "$PAYLOAD_OK" != "1" ]; then
        echo "package-linux: there is no payload to pack into an image." >&2
        return 1
    fi
    cat "$RUNTIME" "$PAYLOAD" > "$APPIMAGE" || return 1
    chmod +x "$APPIMAGE" || return 1
    TOOL_SHA="$(sha256sum "$RUNTIME" | cut -d' ' -f1)"
    {
        echo "runtime: $RUNTIME"
        echo "runtime sha256: $TOOL_SHA"
        echo "payload: the squashfs of $APPDIR_NAME (built with mksquashfs)"
        if [ -f "ci/appimage-runtime.sha256" ] \
           && grep -qE '^[0-9a-f]{64}$' "ci/appimage-runtime.sha256"; then
            PINNED="$(grep -E '^[0-9a-f]{64}$' "ci/appimage-runtime.sha256" | head -1)"
            if [ "$PINNED" = "$TOOL_SHA" ]; then
                echo "pin: matched ci/appimage-runtime.sha256"
            else
                echo "pin: MISMATCH — the runtime is not the pinned one"
                return 1
            fi
        else
            echo "pin: none written down (ci/appimage-runtime.sha256 holds no hash)"
        fi
    } > "$META"
    return 0
}

if [ "$ONLY" = "tar" ] || [ "$ONLY" = "deb" ]; then
    :
elif [ -n "$APPIMAGETOOL" ]; then
    if build_image_with_appimagetool; then
        IMAGE_BUILT=1
    else
        echo "package-linux: the AppImage was not built." >&2
        exit 1
    fi
elif [ -n "$RUNTIME" ] && [ -f "$RUNTIME" ]; then
    if build_image_with_runtime; then
        IMAGE_BUILT=1
    else
        echo "package-linux: the AppImage was not built." >&2
        exit 1
    fi
else
    cat >&2 <<'EOF'
SKIP: neither `appimagetool` nor a runtime file is available, so the AppImage
      was not built. This is a missing tool, not a fault in the product.
      The runtime is the AppImageKit runtime; give its path in
      EMUTERRA_APPIMAGE_RUNTIME and the image is built from it and the
      payload with `mksquashfs`.
EOF
    record "$(basename "$APPIMAGE")" "skipped" "appimagetool is not installed and no runtime was given"
fi

if [ "$IMAGE_BUILT" = "1" ]; then
    {
        echo "glibc (window): $GLIBC_GUI"
        echo "glibc (command line): $GLIBC_CLI"
    } >> "$META"
    cat "$META"
    echo "package-linux: the AppImage is $APPIMAGE"
    record "$(basename "$APPIMAGE")" "built"
    record "$(basename "$META")" "built"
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

draw_check() {
    local label="$1"
    shift
    if ! command -v Xvfb >/dev/null 2>&1; then
        echo "package-linux: SKIP the draw check ($label) — Xvfb is not installed" >&2
        return 0
    fi
    local display_num=96
    while [ -e "/tmp/.X11-unix/X${display_num}" ]; do
        display_num=$((display_num + 1))
    done
    Xvfb ":${display_num}" -screen 0 1280x800x24 >/dev/null 2>&1 &
    local xvfb_pid=$!
    local waited=0
    while [ "$waited" -lt 50 ]; do
        display_answers "$display_num" && break
        kill -0 "$xvfb_pid" 2>/dev/null || break
        sleep 0.2
        waited=$((waited + 1))
    done
    (
        HOME="$FAKE_HOME" \
        XDG_CONFIG_HOME="$FAKE_HOME/.config" \
        XDG_DATA_HOME="$FAKE_HOME/.local/share" \
        XDG_CACHE_HOME="$FAKE_HOME/.cache" \
        DISPLAY=":${display_num}" \
        WAYLAND_DISPLAY='' \
        EMUTERRA_SSH_CONFIG="$SSH_CONFIG" \
        "$@"
    )
    local rc=$?
    kill "$xvfb_pid" 2>/dev/null
    wait "$xvfb_pid" 2>/dev/null
    if [ "$rc" != "0" ]; then
        echo "package-linux: the $label did not draw (exit $rc)" >&2
        return 1
    fi
    echo "package-linux: the $label drew"
    return 0
}

if [ "$ONLY" = "tar" ] || [ "$ONLY" = "deb" ]; then
    :
else
    if ! draw_check "packaged program" "$APPDIR/AppRun" --verify 60; then
        exit 1
    fi
    if [ "$IMAGE_BUILT" = "1" ]; then
        if ! draw_check "AppImage" "$APPIMAGE" --verify 60; then
            exit 1
        fi
    fi
fi

ZIG_REPORT="$OUT_DIR/emuterra-$VERSION-linux-x64.old-glibc.txt"
CLI_ANSWER=""
WINDOW_ANSWER=""
ZIG_VERSION="NOT INSTALLED"

if cargo-zigbuild --version >/dev/null 2>&1; then
    ZIG_VERSION="$(cargo-zigbuild --version 2>&1 | head -1)"
    probe_one() {
        local label="$1"
        shift
        if cargo zigbuild --profile dist --locked \
             --target x86_64-unknown-linux-gnu.2.28 "$@" >/dev/null 2>&1; then
            PROBE_ANSWER="OK"
        else
            PROBE_ANSWER="FAILED (the link needs a newer glibc)"
        fi
        echo "$label: $PROBE_ANSWER"
    }
    CLI_ANSWER="$(probe_one "the command line (emuterra-cli)" \
        -p emuterra-cli --features emuterra-cli/trust,emuterra-cli/ai)"
    WINDOW_ANSWER="$(probe_one "the window (emuterra-gui)" \
        -p emuterra-ui --bin emuterra-gui)"
else
    CLI_ANSWER="the command line (emuterra-cli): NOT PROBED (cargo-zigbuild is not installed)"
    WINDOW_ANSWER="the window (emuterra-gui): NOT PROBED (cargo-zigbuild is not installed)"
fi
{
    echo "# the old-glibc build"
    echo "# the target is x86_64-unknown-linux-gnu.2.28: the oldest glibc a"
    echo "# current distribution still ships."
    echo "# the window is probed as well as the command line."
    echo "cargo-zigbuild: $ZIG_VERSION"
    echo "$CLI_ANSWER"
    echo "$WINDOW_ANSWER"
} > "$ZIG_REPORT"
cat "$ZIG_REPORT"
record "$(basename "$ZIG_REPORT")" "built"

echo "== what was built =="
cat "$SUMMARY"

if [ "$PRODUCED" = "0" ]; then
    echo "package-linux: nothing could be built on this machine — skipped" >&2
    exit 77
fi
exit 0
