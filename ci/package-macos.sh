#!/usr/bin/env bash
# Build Emuterra.app and a .dmg on a Mac.
#
# Usage: bash ci/package-macos.sh [--out DIR] [--check]
#
# Needs the Xcode command line tools and Rust. The bundle is signed ad hoc and
# is not notarized. Exits 77 when this is not a Mac.

set -euo pipefail

cd "$(dirname "$0")/.."

OUT_DIR="dist"
CHECK_ONLY=0
while [ $# -gt 0 ]; do
    case "$1" in
        --out) OUT_DIR="${2:?--out needs a directory}"; shift 2 ;;
        --check) CHECK_ONLY=1; shift ;;
        -h|--help) sed -n '2,7p' "$0"; exit 0 ;;
        *) echo "package-macos: unknown option '$1'" >&2; exit 2 ;;
    esac
done

die() { echo "package-macos: $*" >&2; exit 1; }

VERSION="$(sed -n 's/^version = "\(.*\)"$/\1/p' crates/emuterra-cli/Cargo.toml | head -1)"
[ -n "$VERSION" ] || die "crates/emuterra-cli/Cargo.toml names no version"
PLIST="packaging/macos/Info.plist"
NOTICES="THIRD-PARTY-NOTICES.txt"

for f in "$PLIST" LICENSE "$NOTICES" packaging/README.txt assets/icons/app.png; do
    [ -f "$f" ] || die "$f is missing"
done
grep -q '@VERSION@' "$PLIST" || die "$PLIST has no @VERSION@"
if [ "$CHECK_ONLY" = 1 ]; then
    echo "package-macos: the inputs are complete"
    exit 0
fi

if [ "$(uname -s)" != "Darwin" ]; then
    echo "package-macos: skipped, this is not a Mac" >&2
    exit 77
fi
xcode-select -p >/dev/null 2>&1 \
    || die "the Xcode command line tools are missing; run: xcode-select --install"
export PATH="$HOME/.cargo/bin:$PATH"
command -v cargo >/dev/null 2>&1 || die "Rust is missing; install it from https://rustup.rs"

case "$(uname -m)" in
    arm64) ARCH="arm64" ;;
    x86_64) ARCH="x64" ;;
    *) die "unknown processor $(uname -m)" ;;
esac

echo "== building the programs =="
export MACOSX_DEPLOYMENT_TARGET="11.0"
export SOURCE_DATE_EPOCH="${SOURCE_DATE_EPOCH:-$(date +%s)}"
# The programs must not name the folder or the account they were built in.
export RUSTFLAGS="${RUSTFLAGS:-} --remap-path-prefix=$HOME=/build --remap-path-prefix=$PWD=/src"
export CFLAGS="${CFLAGS:-} -ffile-prefix-map=$HOME=/build"
export CXXFLAGS="${CXXFLAGS:-} -ffile-prefix-map=$HOME=/build"
TARGET_DIR="${CARGO_TARGET_DIR:-target}"
cargo build --profile dist --locked -p emuterra-cli -p emuterra-ui \
    --features emuterra-cli/trust,emuterra-cli/ai

STAGE="$(mktemp -d "${TMPDIR:-/tmp}/emuterra-macos.XXXXXX")"
trap 'rm -rf "$STAGE"' EXIT
ROOT="$STAGE/dmg"
APP="$ROOT/Emuterra.app"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources" "$OUT_DIR"

echo "== making the bundle =="
for bin in emuterra-gui emt; do
    [ -f "$TARGET_DIR/dist/$bin" ] || die "$TARGET_DIR/dist/$bin was not built"
    if LC_ALL=C grep -qF "$HOME/" "$TARGET_DIR/dist/$bin"; then
        die "$bin names the home folder it was built in"
    fi
    cp "$TARGET_DIR/dist/$bin" "$APP/Contents/MacOS/$bin"
    chmod 755 "$APP/Contents/MacOS/$bin"
done
cp LICENSE "$APP/Contents/Resources/LICENSE.txt"
cp "$NOTICES" "$APP/Contents/Resources/$NOTICES"
cp packaging/README.txt "$APP/Contents/Resources/README.txt"
# The bundle's version is numbers only; the full one is what `emt version` says.
sed "s/@VERSION@/${VERSION%%-*}/g" "$PLIST" > "$APP/Contents/Info.plist"
plutil -lint "$APP/Contents/Info.plist"

ICONSET="$STAGE/app.iconset"
mkdir -p "$ICONSET"
for size in 16 32 128 256; do
    sips -z "$size" "$size" assets/icons/app.png \
        --out "$ICONSET/icon_${size}x${size}.png" >/dev/null
done
for size in 16 128; do
    sips -z "$((size * 2))" "$((size * 2))" assets/icons/app.png \
        --out "$ICONSET/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$ICONSET" -o "$APP/Contents/Resources/app.icns"

codesign --force --sign - "$APP/Contents/MacOS/emt"
codesign --force --sign - "$APP"
codesign --verify --deep --strict "$APP"

echo "== checking the bundle =="
"$APP/Contents/MacOS/emt" --version
"$APP/Contents/MacOS/emt" licenses >/dev/null || die "the bundle does not find its licence notices"

echo "== making the disk image =="
ln -s /Applications "$ROOT/Applications"
DMG="$OUT_DIR/emuterra-$VERSION-macos-$ARCH.dmg"
rm -f "$DMG"
hdiutil create -quiet -volname Emuterra -srcfolder "$ROOT" -format UDZO "$DMG"
hdiutil verify -quiet "$DMG"
shasum -a 256 "$DMG"
echo "package-macos: $DMG is ready"
