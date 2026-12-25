#!/usr/bin/env bash
# Regenerate and check THIRD-PARTY-NOTICES.txt and the SBOM.
#
# Usage: bash ci/notices.sh

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

CARGO_ABOUT_VERSION="0.6.6"
CARGO_ABOUT_SHA256="e469254eeb25d77b6155b8723a6ef763f5a9cd3e0d2228b9fc3301eeb302f72d"
CARGO_CYCLONEDX_VERSION="0.5.9"
CARGO_CYCLONEDX_SHA256="5d162f67705f0f5038759d73bf546a083bf30e8677c2e944b416bca48d9d69a8"

TARGET_DIR="${CARGO_TARGET_DIR:-$ROOT/target}"
TOOLS_DIR="$TARGET_DIR/notices-tools"
WORK="$TARGET_DIR/notices"

SHIPPED_TARGETS=("x86_64-unknown-linux-gnu" "x86_64-pc-windows-msvc")

log() { printf '%s\n' "$*" >&2; }
die() { printf 'notices: %s\n' "$*" >&2; exit 1; }

tool_version() {
    local bin="$1"
    [ -x "$bin" ] || return 1
    local out args
    for args in "--version" "-V" "cyclonedx --version" "cyclonedx -V"; do
        out="$("$bin" $args 2>/dev/null | head -1)" || continue
        [ -n "$out" ] || continue
        printf '%s\n' "$out" | awk '{print $NF}'
        return 0
    done
    return 1
}

ensure_tool() {
    local name="$1" version="$2" sha="$3"
    local bin="$TOOLS_DIR/bin/$name"

    local have
    have="$(tool_version "$bin" || true)"
    if [ "$have" = "$version" ]; then
        log "TOOL $name $version (already installed)"
        printf '%s\n' "$bin"
        return 0
    fi
    local on_path
    on_path="$(command -v "$name" || true)"
    have="$(tool_version "$on_path" || true)"
    if [ "$have" = "$version" ]; then
        log "TOOL $name $version (on PATH)"
        printf '%s\n' "$on_path"
        return 0
    fi

    local tmp
    tmp="$(mktemp -d)"
    local crate="$tmp/$name-$version.crate"
    local url="https://static.crates.io/crates/$name/$name-$version.crate"
    log "TOOL $name $version (downloading)"
    if ! curl -fsSL --retry 3 -o "$crate" "$url"; then
        rm -rf "$tmp"
        log "TOOL $name $version NOT AVAILABLE (the download failed)"
        return 77
    fi
    if ! printf '%s  %s\n' "$sha" "$crate" | sha256sum -c - >/dev/null 2>&1; then
        rm -rf "$tmp"
        log "TOOL $name $version REFUSED (the SHA-256 does not match the pinned one)"
        return 1
    fi
    tar -xzf "$crate" -C "$tmp"
    if ! cargo install --path "$tmp/$name-$version" --locked --force --root "$TOOLS_DIR" >/dev/null 2>&1; then
        rm -rf "$tmp"
        log "TOOL $name $version NOT AVAILABLE (it did not build)"
        return 77
    fi
    rm -rf "$tmp"
    log "TOOL $name $version (installed)"
    printf '%s\n' "$bin"
}

ABOUT_BIN=""
CYCLEDX_BIN=""
ABOUT_BIN="$(ensure_tool cargo-about "$CARGO_ABOUT_VERSION" "$CARGO_ABOUT_SHA256")" || exit $?
CYCLEDX_BIN="$(ensure_tool cargo-cyclonedx "$CARGO_CYCLONEDX_VERSION" "$CARGO_CYCLONEDX_SHA256")" || exit $?

mkdir -p "$WORK"

if ! cargo fetch --locked >/dev/null 2>&1; then
    log "notices: the cargo registry cache is incomplete; run 'cargo fetch --locked' first" >&2
    exit 77
fi

log "ABOUT (this takes a minute: it reads every licence file of every crate)"
"$ABOUT_BIN" about generate about.hbs \
    --config about.toml \
    --offline \
    --locked \
    --all-features \
    --output-file "$WORK/about.txt"

tree() {
    local out="$1"
    shift
    cargo tree --offline --prefix none --edges normal,build,dev \
        --workspace --features emuterra-cli/trust,emuterra-cli/ai "$@" >"$out"
}

tree "$WORK/tree-all.txt" --target all
for target in "${SHIPPED_TARGETS[@]}"; do
    tree "$WORK/tree-$target.txt" --target "$target"
done

python3 ci/gen-notices.py \
    --about "$WORK/about.txt" \
    --assets assets/NOTICES-assets.toml \
    --lock Cargo.lock \
    --root "$ROOT" \
    --tree-all "$WORK/tree-all.txt" \
    $(for target in "${SHIPPED_TARGETS[@]}"; do printf -- '--tree-shipped %s ' "$WORK/tree-$target.txt"; done) \
    --out THIRD-PARTY-NOTICES.txt

SBOM_DIR="$WORK/sbom"
rm -rf "$SBOM_DIR"
mkdir -p "$SBOM_DIR"
if "$CYCLEDX_BIN" cyclonedx --format json --all-features --target all \
    --manifest-path "$ROOT/Cargo.toml" >/dev/null 2>&1; then
    moved=0
    for produced in "$ROOT"/crates/*/*.cdx.json; do
        [ -e "$produced" ] || continue
        mv "$produced" "$SBOM_DIR/$(basename "$(dirname "$produced")").cdx.json"
        moved=$((moved + 1))
    done
    log "SBOM $SBOM_DIR ($moved files, one per crate of the workspace)"
else
    log "SBOM NOT WRITTEN (cargo-cyclonedx failed)"
fi

python3 ci/check-notices.py --root "$ROOT"
