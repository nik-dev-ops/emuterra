#!/usr/bin/env bash
# Build, package, sum and sign a release.
#
# Usage: bash ci/release.sh <version> [--out DIR] [--skip-build]

set -u -o pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT" || exit 1
export PATH="$HOME/.cargo/bin:$PATH"

VERSION=""
OUT_DIR="dist"
SKIP_BUILD=0
LINUX_TARGET_DIR="target/dist"
WINDOWS_TARGET="x86_64-pc-windows-msvc"
WINDOWS_TARGET_DIR="target/$WINDOWS_TARGET/dist"

export EMUTERRA_SSH_CONFIG="${EMUTERRA_SSH_CONFIG:-/nonexistent/emuterra-no-such-config}"

log() { printf '%s\n' "$*" >&2; }
die() { printf 'release: %s\n' "$*" >&2; exit 1; }
usage() { sed -n '2,45p' "$0" | sed 's/^# \{0,1\}//'; }

while [ $# -gt 0 ]; do
    case "$1" in
        --out) OUT_DIR="${2:-}"; shift 2 ;;
        --skip-build) SKIP_BUILD=1; shift ;;
        -h|--help) usage; exit 0 ;;
        -*) printf 'release: unknown option %s\n' "$1" >&2; usage >&2; exit 2 ;;
        *)
            if [ -n "$VERSION" ]; then
                printf 'release: one version, not two (%s and %s)\n' "$VERSION" "$1" >&2
                exit 2
            fi
            VERSION="$1"
            shift
            ;;
    esac
done

if [ -z "$VERSION" ]; then
    printf 'release: a version is required\n' >&2
    usage >&2
    exit 2
fi

MANIFEST_VERSION="$(sed -n 's/^version = "\(.*\)"$/\1/p' crates/emuterra-cli/Cargo.toml | head -1)"
UI_VERSION="$(sed -n 's/^version = "\(.*\)"$/\1/p' crates/emuterra-ui/Cargo.toml | head -1)"

case "$VERSION" in
    *[!0-9A-Za-z.+-]*|"")
        die "'$VERSION' is not a version (want MAJOR.MINOR.PATCH or MAJOR.MINOR.PATCH-pre)"
        ;;
esac
if ! printf '%s' "$VERSION" | grep -Eq '^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.]+)?$'; then
    die "'$VERSION' is not a version (want MAJOR.MINOR.PATCH or MAJOR.MINOR.PATCH-pre)"
fi
if [ "$VERSION" != "$MANIFEST_VERSION" ]; then
    die "the version '$VERSION' is not the one in crates/emuterra-cli/Cargo.toml ('$MANIFEST_VERSION').
       The version that ships is the command line's own. Set it with:
           sed -i 's/^version = .*/version = \"$VERSION\"/' crates/emuterra-cli/Cargo.toml crates/emuterra-ui/Cargo.toml
           cargo metadata --no-deps --format-version 1 >/dev/null   # updates Cargo.lock
       and commit the two manifests and Cargo.lock before cutting the release."
fi
if [ "$UI_VERSION" != "$VERSION" ]; then
    die "crates/emuterra-ui/Cargo.toml says '$UI_VERSION' and the release is '$VERSION'.
       The window and the command line are one program and carry one version."
fi

DIRTY="$(git status --porcelain)"
if [ -n "$DIRTY" ]; then
    log "release: REFUSED — the working tree is not clean:"
    printf '%s\n' "$DIRTY" >&2
    log "release:   Commit or remove these changes and run this again."
    exit 1
fi

COMMIT="$(git rev-parse HEAD)"
SHORT_COMMIT="$(git rev-parse --short HEAD)"

if [ ! -f "EULA.txt" ]; then
    die "there is no EULA.txt; the product ships under a licence or it does not ship."
fi
PRE_RELEASE=0
case "$VERSION" in *-*) PRE_RELEASE=1 ;; esac
if grep -qi 'draft' EULA.txt; then
    if [ "$PRE_RELEASE" = "1" ]; then
        log "release: LICENCE — EULA.txt is the DRAFT, accepted for the pre-release $VERSION."
        log "release:   A final release is refused until a reviewed EULA replaces it."
    else
        die "EULA.txt is still the DRAFT and $VERSION is a final release.
       A final release needs a reviewed licence. Cut a pre-release
       (for example ${VERSION}-rc1) or replace EULA.txt first."
    fi
else
    log "release: LICENCE — EULA.txt is not the draft."
fi

log "release: $VERSION from $SHORT_COMMIT ($(git log -1 --format=%cs))"

SOURCE_DATE_EPOCH="$(git log -1 --format=%ct)"
export SOURCE_DATE_EPOCH
log "release: SOURCE_DATE_EPOCH=$SOURCE_DATE_EPOCH"

gate() {
    local label="$1"
    shift
    log "== gate: $label =="
    if ! timeout 600 "$@"; then
        die "the gate '$label' failed; nothing was packaged."
    fi
}
gate "notices" python3 ci/check-notices.py
gate "the package scripts" bash ci/package.sh --check
gate "links" python3 ci/check-links.py
gate "settings names" python3 ci/check-named-keys.py

mkdir -p "$OUT_DIR" || exit 1
SKIPS=()

if [ -d "$OUT_DIR" ]; then
    find "$OUT_DIR" -maxdepth 1 -type f \
        \( -name 'emuterra-*' -o -name 'manifest.json' -o -name 'SHA256SUMS*' \
           -o -name 'THIRD-PARTY-NOTICES.txt' -o -name 'EULA.txt' \
           -o -name 'release-report.txt' -o -name '*.minisig' \) -delete
    rm -rf "$OUT_DIR/sbom"
fi

skip() { SKIPS+=("$1"); log "SKIP: $1"; }

if [ "$SKIP_BUILD" = "1" ]; then
    log "release: --skip-build — using the binaries already in $LINUX_TARGET_DIR and $WINDOWS_TARGET_DIR"
else
    log "== building Linux (dist profile) =="
    timeout 3600 cargo build --profile dist --locked --workspace \
        --features emuterra-cli/trust,emuterra-cli/ai || die "the Linux dist build failed"
fi
[ -f "$LINUX_TARGET_DIR/emt" ] || die "$LINUX_TARGET_DIR/emt is missing"
[ -f "$LINUX_TARGET_DIR/emuterra-gui" ] || die "$LINUX_TARGET_DIR/emuterra-gui is missing"

WINDOWS_BIN_DIR=""
if [ "$SKIP_BUILD" = "0" ] && cargo xwin --version >/dev/null 2>&1; then
    log "== building Windows ($WINDOWS_TARGET, dist profile) =="
    if timeout 3600 cargo xwin build --profile dist --locked --target "$WINDOWS_TARGET" \
        -p emuterra-cli -p emuterra-ui --features emuterra-cli/trust,emuterra-cli/ai; then
        WINDOWS_BIN_DIR="$WINDOWS_TARGET_DIR"
    else
        skip "the Windows binaries (cargo xwin build failed)"
    fi
elif [ "$SKIP_BUILD" = "0" ]; then
    skip "the Windows binaries (cargo xwin is not installed)"
else
    if [ -f "$WINDOWS_TARGET_DIR/emt.exe" ]; then
        WINDOWS_BIN_DIR="$WINDOWS_TARGET_DIR"
    else
        skip "the Windows binaries (no build in $WINDOWS_TARGET_DIR and --skip-build was given)"
    fi
fi
if [ -n "$WINDOWS_BIN_DIR" ]; then
    for exe in emt.exe emuterra-gui.exe; do
        [ -f "$WINDOWS_BIN_DIR/$exe" ] || die "$WINDOWS_BIN_DIR/$exe is missing"
    done
fi

package() {
    local label="$1"
    shift
    log "== packaging: $label =="
    local captured rc reason
    captured="$(mktemp "${TMPDIR:-/tmp}/emuterra-release-package.XXXXXX")" || exit 1
    bash ci/package.sh --out "$OUT_DIR" --version "$VERSION" "$@" 2>&1 | tee "$captured" >&2
    rc=${PIPESTATUS[0]}
    if [ "$rc" = "77" ]; then
        reason="$(grep -m1 '^SKIP:' "$captured" | sed 's/^SKIP: *//' || true)"
        skip "$label — ${reason:-the machine has no tool for it}"
    elif [ "$rc" != "0" ]; then
        rm -f "$captured"
        die "packaging '$label' failed"
    fi
    rm -f "$captured"
}

package "the Linux portable zip" --only portable --bin-dir "$LINUX_TARGET_DIR"
package "the Linux packages" --only linux --bin-dir "$LINUX_TARGET_DIR"
if [ -n "$WINDOWS_BIN_DIR" ]; then
    package "the Windows portable zip" --only portable --bin-dir "$WINDOWS_BIN_DIR"
    package "the Windows installer" --only windows --bin-dir "$WINDOWS_BIN_DIR"
else
    skip "the Windows packages (there are no Windows binaries)"
fi

for summary in "$OUT_DIR"/*.packages.txt; do
    [ -f "$summary" ] || continue
    while IFS= read -r line; do
        name="${line%%: skipped*}"
        reason="${line#*: skipped}"
        reason="${reason# }"
        if [ -n "$reason" ]; then
            skip "$name — $reason"
        else
            skip "$name"
        fi
    done < <(grep ': skipped' "$summary" || true)
done

SBOM_DIR="$OUT_DIR/sbom"
rm -rf "$SBOM_DIR"
CYCLEDX=""
for candidate in "target/notices-tools/bin/cargo-cyclonedx" "$(command -v cargo-cyclonedx 2>/dev/null)"; do
    if [ -n "$candidate" ] && [ -x "$candidate" ]; then
        CYCLEDX="$candidate"
        break
    fi
done
if [ -z "$CYCLEDX" ]; then
    skip "the SBOM (cargo-cyclonedx is not installed; ci/notices.sh installs it)"
else
    log "== the SBOM (CycloneDX) =="
    if timeout 900 "$CYCLEDX" cyclonedx --format json --all-features --target all \
        --manifest-path "$ROOT/Cargo.toml" >/dev/null 2>&1; then
        mkdir -p "$SBOM_DIR"
        moved=0
        for produced in "$ROOT"/crates/*/*.cdx.json; do
            [ -e "$produced" ] || continue
            mv "$produced" "$SBOM_DIR/$(basename "$(dirname "$produced")").cdx.json"
            moved=$((moved + 1))
        done
        if [ "$moved" = "0" ]; then
            skip "the SBOM (cargo-cyclonedx wrote no files)"
        else
            log "release: SBOM — $moved files, one per crate"
            ( cd "$SBOM_DIR" && sha256sum -- *.cdx.json > SHA256SUMS )
        fi
    else
        rm -f "$ROOT"/crates/*/*.cdx.json
        skip "the SBOM (cargo-cyclonedx failed)"
    fi
fi

cp THIRD-PARTY-NOTICES.txt "$OUT_DIR/THIRD-PARTY-NOTICES.txt" || die "cannot copy the notices"
cp EULA.txt "$OUT_DIR/EULA.txt" || die "cannot copy the licence"

BASE_URL="${EMUTERRA_UPDATE_BASE_URL:-https://updates.emuterra.invalid/releases/$VERSION/}"
case "$BASE_URL" in */) : ;; *) BASE_URL="$BASE_URL/" ;; esac
CHANNEL="stable"
if [ "$PRE_RELEASE" = "1" ]; then
    CHANNEL="beta"
fi
MANIFEST="$OUT_DIR/manifest.json"

artefact_for() {
    local target="$1" file="$2"
    [ -f "$OUT_DIR/$file" ] || return 1
    python3 - "$OUT_DIR/$file" "$BASE_URL" "$target" <<'PY'
import hashlib
import json
import os
import sys

path, base, target = sys.argv[1], sys.argv[2], sys.argv[3]
with open(path, "rb") as handle:
    digest = hashlib.sha256(handle.read()).hexdigest()
print(json.dumps({
    "name": target,
    "url": base + os.path.basename(path),
    "size": os.path.getsize(path),
    "sha256": digest,
}, sort_keys=True))
PY
}

{
    printf '{\n'
    printf '  "version": %s,\n' "$(python3 -c 'import json,sys; print(json.dumps(sys.argv[1]))' "$VERSION")"
    printf '  "channel": "%s",\n' "$CHANNEL"
    printf '  "artefacts": [\n'
    first=1
    for entry in \
        "x86_64-unknown-linux-gnu:emuterra-$VERSION-linux-x64.tar.gz" \
        "x86_64-pc-windows-msvc:emuterra-$VERSION-setup.exe" \
        "x86_64-pc-windows-msvc:emuterra-$VERSION-x64-portable.zip"
    do
        target="${entry%%:*}"
        file="${entry#*:}"
        line="$(artefact_for "$target" "$file")" || continue
        if [ "$first" = "1" ]; then first=0; else printf ',\n'; fi
        printf '    %s' "$line"
    done
    printf '\n  ]\n}\n'
} > "$MANIFEST" || die "cannot write $MANIFEST"
log "release: the update manifest is $MANIFEST (channel $CHANNEL, base $BASE_URL)"
case "$BASE_URL" in
    *".invalid"*) log "release:   the URL base is a PLACEHOLDER (RFC 2606 .invalid): there is no update server yet." ;;
esac

write_sums() {
    : > "$OUT_DIR/SHA256SUMS" || return 1
    local f
    while IFS= read -r f; do
        [ -n "$f" ] || continue
        ( cd "$OUT_DIR" && sha256sum -- "$f" ) >> "$OUT_DIR/SHA256SUMS" || return 1
    done < <(find "$OUT_DIR" -maxdepth 1 -type f \
        ! -name 'SHA256SUMS' ! -name 'SHA256SUMS.minisig' \
        ! -name '*.minisig' ! -name '*.signed' ! -name 'release-report.txt' \
        -printf '%f\n' | LC_ALL=C sort)
}
write_sums || die "cannot write $OUT_DIR/SHA256SUMS"
log "release: SHA256SUMS — $(wc -l < "$OUT_DIR/SHA256SUMS" | tr -d ' ') artefacts"

UNSIGNED=()
SIGNING="not requested (no key was given)"
SIGN_ARGS=(--dist "$OUT_DIR" --manifest "$MANIFEST")
if [ -n "${EMUTERRA_MINISIGN_SECRET:-}" ] && [ -n "${EMUTERRA_MINISIGN_PUBLIC:-}" ]; then
    SIGN_ARGS+=(--minisign-secret "$EMUTERRA_MINISIGN_SECRET" --minisign-public "$EMUTERRA_MINISIGN_PUBLIC")
fi
if [ -n "${EMUTERRA_AUTHENTICODE_PFX:-}" ]; then
    SIGN_ARGS+=(--authenticode-pfx "$EMUTERRA_AUTHENTICODE_PFX")
fi
if [ -n "${EMUTERRA_AUTHENTICODE_THUMBPRINT:-}" ]; then
    SIGN_ARGS+=(--authenticode-thumbprint "$EMUTERRA_AUTHENTICODE_THUMBPRINT")
fi
if [ "${EMUTERRA_ALLOW_UNSIGNED_AUTHENTICODE:-0}" = "1" ]; then
    SIGN_ARGS+=(--allow-unsigned-authenticode)
fi
if [ -n "${EMUTERRA_MINISIGN_SECRET:-}" ] || [ -n "${EMUTERRA_AUTHENTICODE_PFX:-}" ] \
    || [ -n "${EMUTERRA_AUTHENTICODE_THUMBPRINT:-}" ]; then
    log "== signing =="
    if bash ci/sign.sh sign "${SIGN_ARGS[@]}"; then
        SIGNING="signed (ci/sign.sh sign, exit 0)"
    else
        rc=$?
        if [ "$rc" = "77" ]; then
            SIGNING="unsigned (ci/sign.sh sign, exit 77)"
            log "release: SIGNING — 77: the release is unsigned; ci/sign.sh named every artefact."
        else
            die "signing failed (ci/sign.sh sign, exit $rc)"
        fi
    fi
else
    SIGNING="unsigned (no key paths were given)"
    log "== signing: SKIP — no key paths were given =="
    UNSIGNED+=("SHA256SUMS and the update manifest (no minisign key was given)")
    for exe in "$OUT_DIR"/*.exe; do
        [ -f "$exe" ] || continue
        UNSIGNED+=("$(basename "$exe") (no Authenticode certificate was given)")
    done
    for zip in "$OUT_DIR"/*-portable.zip; do
        [ -f "$zip" ] || continue
        case "$(basename "$zip")" in
            *-linux-*-portable.zip)
                ;;
            *-x64-portable.zip)
                UNSIGNED+=("the Windows executables inside $(basename "$zip") (no Authenticode certificate was given)")
                ;;
        esac
    done
    for item in "${UNSIGNED[@]}"; do
        log "release: UNSIGNED: $item"
    done
    log "release:   The OV Authenticode certificate and the minisign release key are not configured."
    log "release:   Nothing is generated or committed here."
fi

REPORT="$OUT_DIR/release-report.txt"
{
    echo "# emuterra release $VERSION"
    echo "# commit: $COMMIT"
    echo "# built: $(date -u +%Y-%m-%dT%H:%M:%SZ) (SOURCE_DATE_EPOCH=$SOURCE_DATE_EPOCH)"
    echo "# host: $(uname -srm)"
    echo "# signing: $SIGNING"
    echo "# channel: $CHANNEL"
    echo "# update base: $BASE_URL"
    echo "#"
    echo "# every file in this directory except this report, SHA256SUMS and the"
    echo "# signatures is listed in SHA256SUMS; the SBOM directory has its own."
    echo
    echo "ARTEFACTS"
    for file in "$OUT_DIR"/*; do
        [ -f "$file" ] || continue
        name="$(basename "$file")"
        case "$name" in
            release-report.txt) continue ;;
        esac
        size="$(stat -c '%s' "$file")"
        hash="$(sha256sum "$file" | cut -d' ' -f1)"
        printf '%-52s %12s  %s\n' "$name" "$size" "$hash"
    done
    if [ -d "$SBOM_DIR" ]; then
        for file in "$SBOM_DIR"/*.cdx.json; do
            [ -f "$file" ] || continue
            size="$(stat -c '%s' "$file")"
            hash="$(sha256sum "$file" | cut -d' ' -f1)"
            printf '%-52s %12s  %s\n' "sbom/$(basename "$file")" "$size" "$hash"
        done
    fi
    echo
    echo "SKIPS"
    if [ "${#SKIPS[@]}" = "0" ]; then
        echo "  none"
    else
        for item in "${SKIPS[@]}"; do
            echo "  $item"
        done
    fi
    echo
    echo "UNSIGNED"
    if [ "${#UNSIGNED[@]}" = "0" ]; then
        echo "  nothing (signing ran)"
    else
        for item in "${UNSIGNED[@]}"; do
            echo "  $item"
        done
    fi
} > "$REPORT" || die "cannot write $REPORT"

echo
echo "== the release =="
cat "$REPORT"
echo
echo "== verify it =="
echo "  bash ci/verify-release.sh --dist $OUT_DIR --version $VERSION"
echo
log "release: done — $(find "$OUT_DIR" -maxdepth 1 -type f | wc -l | tr -d ' ') files in $OUT_DIR"
exit 0
