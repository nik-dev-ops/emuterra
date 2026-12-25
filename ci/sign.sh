#!/usr/bin/env bash
# Sign a release directory, or verify its signatures.
#
# Usage: bash ci/sign.sh sign|verify --dist DIR --minisign-public PATH [--minisign-secret PATH]

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

MODE=""
DIST="${CARGO_TARGET_DIR:-$ROOT/target}/dist"
MANIFEST=""
MINISIGN_SECRET=""
MINISIGN_PUBLIC=""
PFX=""
THUMBPRINT=""
PASS_ENV="EMUTERRA_SIGN_PASSPHRASE"

UNSIGNED=()
UNVERIFIED=()
FAILED=0
SKIPPED=0
ALLOW_UNSIGNED_AUTHENTICODE=0

log() { printf '%s\n' "$*" >&2; }
die() { printf 'sign: %s\n' "$*" >&2; exit 1; }
note() { printf 'sign: %s\n' "$*" >&2; }

usage() {
    sed -n '2,40p' "$0" | sed 's/^# \{0,1\}//'
}

have() { command -v "$1" >/dev/null 2>&1; }

while [ $# -gt 0 ]; do
    case "$1" in
        sign|verify) MODE="$1"; shift ;;
        --dist) DIST="${2:-}"; shift 2 ;;
        --manifest) MANIFEST="${2:-}"; shift 2 ;;
        --minisign-secret) MINISIGN_SECRET="${2:-}"; shift 2 ;;
        --minisign-public) MINISIGN_PUBLIC="${2:-}"; shift 2 ;;
        --authenticode-pfx) PFX="${2:-}"; shift 2 ;;
        --authenticode-thumbprint) THUMBPRINT="${2:-}"; shift 2 ;;
        --authenticode-password-env) PASS_ENV="${2:-}"; shift 2 ;;
        --allow-unsigned-authenticode) ALLOW_UNSIGNED_AUTHENTICODE=1; shift ;;
        -h|--help) usage; exit 0 ;;
        *)
            printf 'sign: unknown argument: %s\n' "$1" >&2
            usage >&2
            exit 2
            ;;
    esac
done

if [ -z "$MODE" ]; then
    printf 'sign: no mode; use `sign` or `verify`\n' >&2
    usage >&2
    exit 2
fi

if [ -z "$MANIFEST" ]; then
    MANIFEST="$DIST/manifest.json"
fi

inside_repo() {
    local root p
    root="$(realpath -m "$ROOT")"
    p="$(realpath -m "$1")"
    case "$p" in
        "$root"|"$root"/*) return 0 ;;
        *) return 1 ;;
    esac
}

refuse_key_in_repo() {
    local path="$1" what="$2"
    [ -n "$path" ] || return 0
    if inside_repo "$path"; then
        log "sign: REFUSED — the $what at $path is inside the repository."
        log "sign:   A key in the repository is a key a clone carries."
        log "sign:   Put it outside (a hardware token, a cloud HSM, or a path"
        log "sign:   outside $ROOT) and give that path to this script."
        exit 1
    fi
}

list_artefacts() {
    local f
    [ -d "$DIST" ] || return 0
    while IFS= read -r f; do
        basename "$f"
    done < <(find "$DIST" -maxdepth 1 -type f \
        ! -name 'SHA256SUMS' ! -name 'SHA256SUMS.minisig' \
        ! -name '*.minisig' ! -name '*.signed' | LC_ALL=C sort)
}

list_exes() {
    local f
    [ -d "$DIST" ] || return 0
    while IFS= read -r f; do
        basename "$f"
    done < <(find "$DIST" -maxdepth 1 -type f -name '*.exe' | LC_ALL=C sort)
}

say_unsigned() { UNSIGNED+=("$1"); SKIPPED=1; }
say_unverified() { UNVERIFIED+=("$1"); SKIPPED=1; }

report() {
    local item
    for item in ${UNSIGNED[@]+"${UNSIGNED[@]}"}; do
        log "sign: UNSIGNED: $item"
    done
    for item in ${UNVERIFIED[@]+"${UNVERIFIED[@]}"}; do
        log "sign: NOT VERIFIED: $item"
    done
}

write_sums() {
    local f
    : >"$DIST/SHA256SUMS"
    while IFS= read -r f; do
        [ -n "$f" ] || continue
        (cd "$DIST" && sha256sum -- "$f") >>"$DIST/SHA256SUMS"
    done < <(list_artefacts)
    log "sign: wrote SHA256SUMS ($(wc -l <"$DIST/SHA256SUMS" | tr -d ' ') artefacts)"
}

minisign_sign_one() {
    minisign -S -s "$MINISIGN_SECRET" -m "$1"
}

authenticode_sign_one() {
    local exe="$1" out="$DIST/$(basename "$exe").signed"
    if have osslsigncode; then
        if [ -z "$PFX" ]; then
            die "osslsigncode is installed but no --authenticode-pfx was given (a store thumbprint is a Windows thing)"
        fi
        if [ -z "$(printenv "$PASS_ENV" 2>/dev/null || true)" ]; then
            die "the password of the PKCS#12 file is not in the environment variable $PASS_ENV"
        fi
        osslsigncode sign -pkcs12 "$PFX" -pass "env:$PASS_ENV" -h sha256 \
            -in "$exe" -out "$out"
        mv "$out" "$exe"
    elif have signtool; then
        if [ -z "$THUMBPRINT" ]; then
            die "signtool is installed but no --authenticode-thumbprint was given"
        fi
        signtool sign /fd SHA256 /td SHA256 /sha1 "$THUMBPRINT" "$exe"
    else
        die "neither osslsigncode nor signtool is installed"
    fi
    log "sign: signed $exe (Authenticode)"
}

do_sign() {
    local exes item
    refuse_key_in_repo "$MINISIGN_SECRET" "minisign secret key"
    refuse_key_in_repo "$PFX" "Authenticode certificate"

    if [ ! -d "$DIST" ]; then
        die "there is no artefact directory at $DIST"
    fi

    exes="$(list_exes)"

    if [ -z "$MINISIGN_SECRET" ] || [ -z "$MINISIGN_PUBLIC" ]; then
        say_unsigned "SHA256SUMS and the update manifest (no minisign key was given)"
    elif ! have minisign; then
        say_unsigned "SHA256SUMS and the update manifest (minisign is not installed)"
    elif [ ! -f "$MANIFEST" ]; then
        say_unsigned "the update manifest (there is none at $MANIFEST)"
    fi
    if [ -n "$exes" ] && [ -z "$PFX" ] && [ -z "$THUMBPRINT" ]; then
        if [ "$ALLOW_UNSIGNED_AUTHENTICODE" -eq 1 ]; then
            log "sign: UNSIGNED BY DECISION: the Windows executables (no Authenticode certificate yet)"
        else
            say_unsigned "the Windows executables (no Authenticode certificate was given)"
        fi
    fi

    if [ "$SKIPPED" -ne 0 ]; then
        report
        log "sign: nothing was signed. Give the key locations and run this again."
        exit 77
    fi

    while IFS= read -r item; do
        [ -n "$item" ] || continue
        if [ "$ALLOW_UNSIGNED_AUTHENTICODE" -eq 1 ] && [ -z "$PFX" ] && [ -z "$THUMBPRINT" ]; then
            log "sign: SKIP (unsigned by decision): $(basename "$item") (Authenticode)"
        else
            authenticode_sign_one "$DIST/$item"
        fi
    done <<EOF
$exes
EOF

    write_sums
    minisign_sign_one "$DIST/SHA256SUMS"
    log "sign: signed SHA256SUMS (minisign)"
    minisign_sign_one "$MANIFEST"
    log "sign: signed $(basename "$MANIFEST") (minisign)"

    do_verify
}

verify_exe() {
    local exe="$1"
    if [ "$ALLOW_UNSIGNED_AUTHENTICODE" -eq 1 ] && [ -z "$PFX" ] && [ -z "$THUMBPRINT" ]; then
        log "sign: SKIP (unsigned by decision): $(basename "$exe")"
        return
    fi
    if have osslsigncode; then
        if ! osslsigncode verify -in "$exe" >/dev/null 2>&1; then
            log "sign: the Authenticode signature over $(basename "$exe") does not verify"
            FAILED=1
            return
        fi
    elif have signtool; then
        if ! signtool verify /pa "$exe" >/dev/null 2>&1; then
            log "sign: the Authenticode signature over $(basename "$exe") does not verify"
            FAILED=1
            return
        fi
    else
        say_unverified "the Authenticode signature over $(basename "$exe") (neither osslsigncode nor signtool is installed)"
        return
    fi
    log "sign: verified $(basename "$exe") (Authenticode)"
}

do_verify() {
    local exes item sig
    refuse_key_in_repo "$PFX" "Authenticode certificate"

    if [ ! -d "$DIST" ]; then
        log "sign: there is no artefact directory at $DIST — nothing to verify"
        exit 77
    fi

    if [ ! -f "$DIST/SHA256SUMS" ]; then
        say_unsigned "everything (there is no SHA256SUMS in $DIST)"
        report
        log "sign: nothing was signed there. Run 'ci/sign.sh sign' first."
        exit 77
    fi

    if ! (cd "$DIST" && sha256sum -c SHA256SUMS); then
        log "sign: the checksums do not match the artefacts"
        FAILED=1
    fi

    for item in "SHA256SUMS:$DIST/SHA256SUMS" "$MANIFEST:$MANIFEST"; do
        local name="${item%%:*}" file="${item#*:}"
        name="$(basename "$file")"
        sig="$file.minisig"
        [ -f "$file" ] || continue
        if [ ! -f "$sig" ]; then
            say_unsigned "$name (there is no $name.minisig)"
        elif ! have minisign; then
            say_unverified "the minisign signature over $name (minisign is not installed)"
        elif [ -z "$MINISIGN_PUBLIC" ] || [ ! -f "$MINISIGN_PUBLIC" ]; then
            say_unverified "the minisign signature over $name (no public key was given)"
        elif ! minisign -V -p "$MINISIGN_PUBLIC" -x "$sig" -m "$file" >/dev/null 2>&1; then
            log "sign: the minisign signature over $name does not verify"
            FAILED=1
        else
            log "sign: verified $name (minisign)"
        fi
    done

    exes="$(list_exes)"
    while IFS= read -r item; do
        [ -n "$item" ] || continue
        verify_exe "$DIST/$item"
    done <<EOF
$exes
EOF

    report
    if [ "$FAILED" -ne 0 ]; then
        exit 1
    fi
    if [ "$SKIPPED" -ne 0 ]; then
        log "sign: some of the release is unsigned or was not verified."
        exit 77
    fi
    log "sign: everything is signed and every check passed."
}

case "$MODE" in
    sign) do_sign ;;
    verify) do_verify ;;
    *) die "unknown mode: $MODE" ;;
esac
