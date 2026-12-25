#!/usr/bin/env bash
# Remove stale build artefacts from target directories.
#
# Usage: bash ci/clean-target.sh [TARGET_DIR...]

set -uo pipefail
cd "$(dirname "$0")/.." || exit 1

dirs=("$@")
[ ${#dirs[@]} -eq 0 ] && dirs=(target /var/tmp/emuterra-main-win)

process_uses_target() {
    local pid=$1 requested=$2 root cwd args env_target
    root=$(realpath -m "$requested")
    cwd=$(readlink "/proc/$pid/cwd" 2>/dev/null) || return 1
    cwd=$(realpath -m "$cwd")
    args=$(tr '\0' ' ' <"/proc/$pid/cmdline" 2>/dev/null) || return 1
    env_target=$(tr '\0' '\n' <"/proc/$pid/environ" 2>/dev/null |
        awk -F= '$1 == "CARGO_TARGET_DIR" { sub(/^[^=]*=/, ""); print; exit }')
    if [ -n "$env_target" ]; then
        case "$env_target" in
            /*) env_target=$(realpath -m "$env_target") ;;
            *) env_target=$(realpath -m "$cwd/$env_target") ;;
        esac
    fi
    [ "$env_target" = "$root" ] && return 0
    case "$cwd" in "$root"|"$root"/*) return 0 ;; esac
    case "$args" in *"$root/"*|*"$requested/"*) return 0 ;; esac
    if [ -z "$env_target" ] && [ "$(dirname "$root")" = "$cwd" ] &&
        [ "$(basename "$root")" = "target" ]; then
        return 0
    fi
    return 1
}
for target in "${dirs[@]}"; do
    for pid in $(pgrep -x cargo 2>/dev/null || true) \
        $(pgrep -x rustc 2>/dev/null || true); do
        if process_uses_target "$pid" "$target"; then
            echo "clean-target: cargo/rustc is using $target — not cleaning" >&2
            exit 75
        fi
    done
done

before=$(df -B1M --output=used / | tail -1)
target_bytes() {
    local total=0 d size
    for d in "$@"; do
        [ -d "$d" ] || continue
        size=$(du -sB1 "$d" | awk 'NR == 1 { print $1 }')
        total=$((total + size))
    done
    printf '%s\n' "$total"
}
format_bytes() {
    awk -v n="$1" 'BEGIN {
        if (n >= 1073741824) printf "%.1f GiB", n / 1073741824
        else if (n >= 1048576) printf "%.1f MiB", n / 1048576
        else printf "%.1f KiB", n / 1024
    }'
}
report_profile_sizes() {
    local d p sub size
    for d in "$@"; do
        for p in "$d"/debug "$d"/release "$d"/dist "$d"/*/debug "$d"/*/release; do
            [ -d "$p" ] || continue
            printf '  %s' "$p"
            for sub in deps incremental build examples; do
                if [ -d "$p/$sub" ]; then
                    size=$(du -sB1 "$p/$sub" | awk 'NR == 1 { print $1 }')
                else
                    size=0
                fi
                printf '  %s=%s' "$sub" "$(format_bytes "$size")"
            done
            printf '\n'
        done
    done
}
target_before=$(target_bytes "${dirs[@]}")
printf 'clean-target: target directories before pruning: %s\n' "$(format_bytes "$target_before")"
report_profile_sizes "${dirs[@]}"

prune_profile() { # $1 = a profile dir such as target/debug
    local p=$1
    [ -d "$p" ] || return 0
    python3 - "$p" <<'PY'
import os, re, sys, shutil, time
root = sys.argv[1]
# A compilation may produce several valid units with the same visible stem but
# different features. Give the active working set a full day of protection so
# the cleanup cannot mistake a recently-built feature variant for a stale hash.
recent_cutoff = time.time() - 24 * 60 * 60
# deps/examples: `<stem>-<16 hex>` plus extensions (`.d`, `.rlib`, `.rmeta`,
# `.<cgu>.rcgu.o` left by an interrupted link). The newest hash of a stem is
# the one the next build uses; every file of an older hash goes.
files_re = re.compile(r'^(?P<stem>.+?)-(?P<hash>[0-9a-f]{16})(?P<ext>\..*)?$')
# incremental/build/.fingerprint: `<stem>-<hash>` directories, the hash being
# 16 hex (build, fingerprint) or 13 base-32 characters (incremental).
dirs_re = re.compile(r'^(?P<stem>.+)-(?P<hash>[0-9a-f]{16}|[0-9a-z]{13})$')
removed = 0
def size_of(full):
    if os.path.isdir(full):
        t = 0
        for dp, _, fs in os.walk(full):
            for f in fs:
                try: t += os.path.getsize(os.path.join(dp, f))
                except OSError: pass
        return t
    try: return os.path.getsize(full)
    except OSError: return 0
def drop(full):
    global removed
    removed += size_of(full)
    if os.path.isdir(full): shutil.rmtree(full, ignore_errors=True)
    else:
        try: os.remove(full)
        except OSError: pass
crate_re = re.compile(r'(?:^|[\s/])crates/([^/\s]+)/')
def crate_of_d(path):
    # The crate an artefact was built from, read from its `.d` file: the first
    # dependency under `crates/<crate>/`. Two crates can have a test binary of
    # the same name (`transport` in emuterra-ipc and emuterra-update-http), and
    # then `transport-<hashA>` and `transport-<hashB>` are two artefacts, not an
    # old one and a new one. A `.d` that names no workspace crate (a third-party
    # dependency) gives '' and is grouped by stem alone, as before.
    try:
        txt = open(path, encoding='utf-8', errors='replace').read()
    except OSError:
        return None
    m = crate_re.search(txt)
    return m.group(1) if m else ''
def prune_files(d):
    if not os.path.isdir(d): return
    entries = []
    recent = set()
    crate = {}   # (stem, hash) -> crate dir name, '' for none; absent = no .d file
    for name in os.listdir(d):
        full = os.path.join(d, name)
        if not os.path.isfile(full): continue
        m = files_re.match(name)
        if not m: continue
        ext = m.group('ext') or ''
        entries.append((m.group('stem'), m.group('hash'), ext, full))
        if os.path.getmtime(full) >= recent_cutoff:
            recent.add((m.group('stem'), m.group('hash')))
        if ext == '.d':
            c = crate_of_d(full)
            if c is not None: crate[(m.group('stem'), m.group('hash'))] = c
    newest = {}   # (stem, crate, kind) -> (mtime, hash)
    for stem, h, ext, full in entries:
        if ext.endswith('.o') or (stem, h) not in crate: continue
        kind = 'lib' if ext in ('.rlib', '.rmeta', '.so', '.a') else ('d' if ext == '.d' else 'bin')
        mt = os.path.getmtime(full)
        k = (stem, crate[(stem, h)], kind)
        if k not in newest or mt > newest[k][0]:
            newest[k] = (mt, h)
    keep = {}
    for (stem, c, _), (_, h) in newest.items():
        keep.setdefault((stem, c), set()).add(h)
    for stem, h, ext, full in entries:
        if ext.endswith('.rcgu.o') and os.path.getmtime(full) < recent_cutoff:
            drop(full)   # an object file of a link that finished or died
        elif (
            (stem, h) in crate
            and h not in keep[(stem, crate[(stem, h)])]
            and (stem, h) not in recent
        ):
            drop(full)
crate_b = re.compile(rb'crates/([^/\0\s]+)/')
def crate_of_incremental(full):
    # `incremental/<crate>-<13>` is per crate **name**: two crates with a test of
    # the same name have one each. What tells them apart is the source path the
    # session's `query-cache.bin` carries. None = cannot tell, so the directory
    # is kept (when nothing distinguishes two crates, keep all of that stem).
    for dp, _, fs in os.walk(full):
        for f in fs:
            if f == 'query-cache.bin':
                try:
                    m = crate_b.search(open(os.path.join(dp, f), 'rb').read())
                except OSError:
                    continue
                if m: return m.group(1).decode('utf-8', 'replace')
    return None
hex_re = re.compile(r'[-_][0-9a-f]{16}')
def unit_kind(full):
    # `build/` and `.fingerprint/` hold one directory per **unit**, and one
    # package has several units under the same `<stem>-<hash>` spelling: the
    # build script's compile, its run, and the library (`.fingerprint/
    # proc-macro2-*` x3). They are told apart by what is inside; keeping only the
    # newest directory of the stem deleted the others and rebuilt every
    # build-script crate on the next cargo run.
    try:
        return tuple(sorted(hex_re.sub('', n) for n in os.listdir(full)))
    except OSError:
        return ()
def latest_mtime(full):
    latest = os.path.getmtime(full)
    for dp, dirs, fs in os.walk(full):
        for name in dirs + fs:
            try:
                latest = max(latest, os.path.getmtime(os.path.join(dp, name)))
            except OSError:
                pass
    return latest
def prune_dirs(d, by_crate=False, by_kind=False):
    if not os.path.isdir(d): return
    groups = {}
    for name in os.listdir(d):
        full = os.path.join(d, name)
        if not os.path.isdir(full): continue
        m = dirs_re.match(name)
        if not m: continue
        key = m.group('stem')
        if by_crate:
            c = crate_of_incremental(full)
            key = (key, c if c is not None else full)
        if by_kind:
            key = (key, unit_kind(full))
        groups.setdefault(key, []).append((latest_mtime(full), full))
    for items in groups.values():
        items.sort(reverse=True)
        for mtime, full in items[1:]:
            if mtime < recent_cutoff:
                drop(full)
prune_files(os.path.join(root, "deps"))
prune_files(os.path.join(root, "examples"))
prune_dirs(os.path.join(root, "incremental"), by_crate=True)
for sub in ("build", ".fingerprint"):
    prune_dirs(os.path.join(root, sub), by_kind=True)
print(f"  {root}: removed {removed/2**30:.1f} GiB of superseded artefacts")
PY
}

for d in "${dirs[@]}"; do
    [ -d "$d" ] || continue
    for p in "$d"/debug "$d"/release "$d"/dist "$d"/*/debug "$d"/*/release; do
        prune_profile "$p"
    done
    rm -rf "$d"/measure-* "$d"/emuterra-gui-before "$d"/mprobe "$d"/tmp/* 2>/dev/null
done

after=$(df -B1M --output=used / | tail -1)
target_after=$(target_bytes "${dirs[@]}")
printf 'clean-target: target directories %s -> %s; disk used %s -> %s GiB\n' \
    "$(format_bytes "$target_before")" "$(format_bytes "$target_after")" \
    "$((before/1024))" "$((after/1024))"
report_profile_sizes "${dirs[@]}"
