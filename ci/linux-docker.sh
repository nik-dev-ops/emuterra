#!/usr/bin/env bash
# Linux clippy, release build, packaging and proof in a pinned Docker image.
#
# Usage: bash ci/linux-docker.sh image|clippy|build-release|package|proof|namecheck|clean ...

set -u -o pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && { pwd -W 2>/dev/null || pwd; })"  # C:/... on Git Bash: native git and docker read it as is
export MSYS_NO_PATHCONV=1   # Git Bash must not rewrite /src, /cargo, ...

IMAGE_REPO="emuterra-linux-build"
VOL_CARGO="emuterra-linux-cargo"
VOL_TARGET="emuterra-linux-target"
LABEL="emuterra.linux-docker=1"
CLI_FEATURES="emuterra-cli/trust,emuterra-cli/ai"
MEMORY="${EMUTERRA_DOCKER_MEMORY:-7g}"

say() { printf 'linux-docker: %s\n' "$*" >&2; }
die() { say "$*"; exit 1; }

command -v docker >/dev/null 2>&1 || die "docker is not on PATH; the Linux builds run in Docker"
docker info >/dev/null 2>&1 || die "the Docker engine does not answer (is Docker Desktop running?)"

image_tag() {
    local sum
    sum="$(cat "$ROOT/ci/docker/Dockerfile" "$ROOT/rust-toolchain.toml" | sha256sum | cut -c1-16)"
    printf '%s:%s' "$IMAGE_REPO" "$sum"
}
IMAGE="$(image_tag)"

ensure_image() {
    if docker image inspect "$IMAGE" >/dev/null 2>&1; then
        say "image $IMAGE is present"
        return 0
    fi
    say "building $IMAGE"
    local ctx
    ctx="$(mktemp -d)" || return 1
    cp "$ROOT/ci/docker/Dockerfile" "$ROOT/rust-toolchain.toml" "$ctx/" || { rm -rf "$ctx"; return 1; }
    docker build --pull=false --label "$LABEL" -t "$IMAGE" "$(cygpath -m "$ctx" 2>/dev/null || echo "$ctx")"
    local rc=$?
    rm -rf "$ctx"
    return $rc
}

CMD="${1:-}"; [ $# -gt 0 ] && shift
HASH="" SRC_DIR="" ARCHIVE=0 OUT_DIR="" VERSION="" ALL=0
while [ $# -gt 0 ]; do
    case "$1" in
        --src) SRC_DIR="${2:-}"; shift 2 ;;
        --archive) ARCHIVE=1; shift ;;
        --out) OUT_DIR="${2:-}"; shift 2 ;;
        --version) VERSION="${2:-}"; shift 2 ;;
        --all) ALL=1; shift ;;
        -h|--help) sed -n '2,50p' "$0"; exit 0 ;;
        -*) say "unknown option $1"; exit 2 ;;
        *) [ -z "$HASH" ] || { say "one hash, not two"; exit 2; }; HASH="$1"; shift ;;
    esac
done

resolve_hash() {
    [ -n "$HASH" ] || { say "$CMD needs a commit hash"; exit 2; }
    local full
    full="$(git -C "$ROOT" rev-parse --verify --quiet "$HASH^{commit}")" || die "'$HASH' is not a commit in this repository"
    HASH="$full"
    EPOCH="$(git -C "$ROOT" log -1 --format=%ct "$HASH")"
}

MADE_WT=""
RUN_LABEL="emuterra.linux-docker.run=$$-$RANDOM"
cleanup() {
    local ids
    ids="$(docker ps -aq --filter "label=$RUN_LABEL" 2>/dev/null)"
    [ -z "$ids" ] || docker rm -f $ids >/dev/null 2>&1
    if [ -n "$MADE_WT" ]; then
        git -C "$ROOT" worktree remove --force "$MADE_WT" >/dev/null 2>&1 || true
    fi
}
trap cleanup EXIT
trap 'exit 143' TERM INT HUP

prepare_source() {
    [ "$ARCHIVE" = "1" ] && { say "source: git archive $HASH (copied into the container)"; return 0; }
    if [ -z "$SRC_DIR" ]; then
        local main
        main="$(dirname "$(git -C "$ROOT" rev-parse --path-format=absolute --git-common-dir)")"
        SRC_DIR="$main/target/linux-src-${HASH:0:12}"
        if [ ! -d "$SRC_DIR" ]; then
            git -C "$ROOT" worktree add --detach "$SRC_DIR" "$HASH" >/dev/null 2>&1 \
                || die "cannot make the source worktree $SRC_DIR"
            MADE_WT="$SRC_DIR"
        fi
    fi
    [ -d "$SRC_DIR" ] || die "--src $SRC_DIR is not a directory"
    local head dirty
    head="$(git -C "$SRC_DIR" rev-parse HEAD 2>/dev/null)" || die "--src $SRC_DIR is not a git checkout"
    [ "$head" = "$HASH" ] || die "REFUSED: $SRC_DIR is at $head, not at $HASH"
    dirty="$(git -C "$SRC_DIR" status --porcelain 2>/dev/null)"
    [ -z "$dirty" ] || die "REFUSED: $SRC_DIR is not clean:
$dirty"
    say "source: $SRC_DIR at $HASH (bind-mounted read-only)"
}

RUSTFLAGS_ALL="-C link-arg=-fuse-ld=lld --remap-path-prefix=/src=/build/src --remap-path-prefix=/cargo=/build/cargo --remap-path-prefix=/target=/build/target"
CFLAGS_ALL="-ffile-prefix-map=/src=/build/src -ffile-prefix-map=/cargo=/build/cargo -ffile-prefix-map=/target=/build/target"

run_in() {
    local net="$1" jobs="$2" script="$3"; shift 3
    local args=(run --rm -i --label "$LABEL" --label "$RUN_LABEL" --init
        --cpus "$jobs" --memory "$MEMORY" --memory-swap "$MEMORY"
        --security-opt no-new-privileges --cap-drop ALL
        -v "$VOL_CARGO:/cargo" -v "$VOL_TARGET:/target"
        -e "CARGO_BUILD_JOBS=$jobs" -e "SOURCE_DATE_EPOCH=$EPOCH"
        -e "EMUTERRA_HASH=$HASH"
        -e "RUSTFLAGS=$RUSTFLAGS_ALL" -e "CFLAGS=$CFLAGS_ALL" -e "CXXFLAGS=$CFLAGS_ALL"
        -e "CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER=clang")
    [ "$net" = "none" ] && args+=(--network none)
    local prelude='set -euo pipefail
export GIT_DIR=/tmp/commit.git
git init -q --bare "$GIT_DIR"
printf "%s\n" "$EMUTERRA_HASH" > "$GIT_DIR/HEAD"
touch -d "@$SOURCE_DATE_EPOCH" "$GIT_DIR/HEAD" "$GIT_DIR/refs" "$GIT_DIR"
'
    if [ "$ARCHIVE" = "1" ]; then
        prelude="$prelude"'tar -x -C /src
'
        git -C "$ROOT" archive --format=tar "$HASH" \
            | docker "${args[@]}" "$@" "$IMAGE" bash -c "$prelude$script"
    else
        local m
        m="$(cygpath -m "$SRC_DIR" 2>/dev/null || echo "$SRC_DIR")"
        docker "${args[@]}" -v "$m:/src:ro" "$@" "$IMAGE" bash -c "$prelude$script" </dev/null
    fi
}

fetch() {
    say "cargo fetch (network)"
    run_in net 4 'cargo fetch --locked'
}

jobs_for() {
    local j="${CARGO_BUILD_JOBS:-$1}"
    [ "$j" -gt 24 ] && j=24
    printf '%s' "$j"
}

BUILD_RELEASE='cargo build --profile dist --locked --offline -p emuterra-cli -p emuterra-ui --features emuterra-cli/trust,emuterra-cli/ai
v="$(/target/dist/emt --version)"; echo "$v"
case "$v" in *"${EMUTERRA_HASH:0:8}"*) ;; *) echo "the binary does not name the commit ${EMUTERRA_HASH:0:8}" >&2; exit 1 ;; esac
python3 /src/ci/docker/serial-proof.py /target/dist/emt
'

timed() {
    local t0 rc
    t0="$(date +%s)"
    "$@"; rc=$?
    say "$CMD: $(( $(date +%s) - t0 ))s wall (rc=$rc)"
    return $rc
}

namecheck() {
    local dir="$1"
    [ -d "$dir" ] || die "namecheck: $dir is not a directory"
    dir="$(cygpath -m "$dir" 2>/dev/null || echo "$dir")"
    local py
    py="$(command -v python3 || command -v python)" || die "namecheck needs python"
    "$py" -I - "$dir" "${USERNAME:-${USER:-}}" "${USERPROFILE:-}" "${HOME:-}" <<'PY'
import io, os, re, sys, tarfile, zipfile
root, user, profile, home = sys.argv[1:5]
# What is searched, case-insensitive, ASCII and UTF-16LE:
#  * the home paths, in both slash spellings, and their "Users/<name>" and
#    "/home/<name>" tails;
#  * the user name as a token (no letter or digit on either side). A bare
#    substring search for a short name finds it inside unrelated words of a
#    20 MB binary (Unicode script tables, for one), which proves nothing.
names = set()
for s in (profile, home):
    s = (s or "").rstrip("\\/")
    if s:
        names.add(os.path.basename(s.replace("\\", "/")))
if user:
    names.add(user)
names = {n for n in names if len(n) >= 2}
paths = set()
for s in (profile, home):
    if s and len(s) >= 4:
        for v in (s, s.replace("\\", "/"), s.replace("/", "\\")):
            paths.add(v.rstrip("\\/"))
for n in names:
    for v in (f"Users/{n}", f"Users\\{n}", f"/home/{n}"):
        paths.add(v)
AN = b"A-Za-z0-9"
pats = []
for p in paths:
    pats.append(re.compile(re.escape(p.encode()), re.I))
    pats.append(re.compile(re.escape(p.encode("utf-16-le")), re.I))
for n in names:
    a = re.escape(n.encode())
    pats.append(re.compile(rb"(?<![" + AN + rb"])" + a + rb"(?![" + AN + rb"])", re.I))
    w = re.escape(n.encode("utf-16-le"))
    pats.append(re.compile(rb"(?<![" + AN + rb"]\x00)" + w + rb"(?![" + AN + rb"]\x00)", re.I))
hits = 0
scanned = 0
def scan(name, data):
    global hits, scanned
    scanned += 1
    for p in pats:
        if p.search(data):
            hits += 1
            print(f"HIT {name}: a host user name or home path")
            return
def ar_members(data):
    # .deb is an ar archive: data.tar.* / control.tar.*
    out = []
    if not data.startswith(b"!<arch>\n"):
        return out
    i = 8
    while i + 60 <= len(data):
        h = data[i:i+60]; name = h[:16].decode().strip().rstrip("/"); size = int(h[48:58])
        out.append((name, data[i+60:i+60+size])); i += 60 + size + (size & 1)
    return out
ARCHIVES = (".tar.gz", ".tgz", ".tar", ".tar.xz", ".zip", ".deb")
def walk_blob(name, data, depth=0):
    # An archive is searched through its unpacked members; its own compressed
    # bytes are noise in which a short name turns up by chance.
    if not name.endswith(ARCHIVES):
        scan(name, data)
    if depth > 3:
        return
    try:
        if name.endswith((".tar.gz", ".tgz", ".tar", ".tar.xz")):
            with tarfile.open(fileobj=io.BytesIO(data)) as t:
                for m in t.getmembers():
                    if m.isfile():
                        walk_blob(f"{name}!{m.name}", t.extractfile(m).read(), depth + 1)
        elif name.endswith(".zip"):
            with zipfile.ZipFile(io.BytesIO(data)) as z:
                for m in z.namelist():
                    walk_blob(f"{name}!{m}", z.read(m), depth + 1)
        elif name.endswith(".deb"):
            for mname, mdata in ar_members(data):
                walk_blob(f"{name}!{mname}", mdata, depth + 1)
    except Exception as exc:
        print(f"WARN {name}: not unpacked ({exc})")
for dp, dn, fn in os.walk(root):
    for f in fn:
        p = os.path.join(dp, f)
        with open(p, "rb") as h:
            walk_blob(os.path.relpath(p, root), h.read())
print(f"namecheck: {scanned} files and members scanned, {len(names)} names + {len(paths)} paths, {hits} hits")
if scanned == 0:
    print("namecheck: FAIL nothing was scanned")
    sys.exit(1)
sys.exit(1 if hits else 0)
PY
}

case "$CMD" in
    image)
        ensure_image
        ;;
    clippy)
        resolve_hash; ensure_image || exit 1; prepare_source
        fetch || exit 1
        J="$(jobs_for 8)"
        timed run_in none "$J" "cargo clippy --workspace --all-targets --locked --offline --features '$CLI_FEATURES' -- -D warnings"
        ;;
    build-release)
        resolve_hash; ensure_image || exit 1; prepare_source
        fetch || exit 1
        timed run_in none "$(jobs_for 24)" "$BUILD_RELEASE"
        ;;
    package)
        resolve_hash
        [ -n "$OUT_DIR" ] || { say "package needs --out DIR"; exit 2; }
        ensure_image || exit 1; prepare_source
        mkdir -p "$OUT_DIR" || exit 1
        fetch || exit 1
        V="${VERSION:+--version $VERSION}"
        OUTM="$(cygpath -m "$(cd "$OUT_DIR" && pwd)" 2>/dev/null || (cd "$OUT_DIR" && pwd))"
        timed run_in none "$(jobs_for 24)" "$BUILD_RELEASE
cd /src
export TMPDIR=/tmp
bash ci/package.sh --bin-dir /target/dist --out /out $V --only portable
bash ci/package-linux.sh --bin-dir /target/dist --out /out $V
" -v "$OUTM:/out" || exit 1
        namecheck "$OUT_DIR"
        ;;
    proof)
        resolve_hash
        [ -n "$OUT_DIR" ] && [ -d "$OUT_DIR" ] || { say "proof needs --out DIR holding the packages"; exit 2; }
        ensure_image || exit 1; prepare_source
        OUTM="$(cygpath -m "$(cd "$OUT_DIR" && pwd)" 2>/dev/null || (cd "$OUT_DIR" && pwd))"
        timed run_in none 4 '
cd /tmp
short="${EMUTERRA_HASH:0:8}"
check_version() { local v; v="$("$1" --version)"; echo "  $v"; case "$v" in *"$short"*) ;; *) echo "FAIL $1 does not name $short" >&2; exit 1 ;; esac; python3 /src/ci/docker/serial-proof.py "$1"; }
n=0
for t in /out/*.tar.gz; do [ -e "$t" ] || continue
  echo "== $t"; d="$(mktemp -d)"; tar -xzf "$t" -C "$d"
  check_version "$(find "$d" -type f -name emt | head -1)"; n=$((n+1)); done
for p in /out/*.deb; do [ -e "$p" ] || continue
  echo "== $p"; dpkg-deb --info "$p" | sed -n "1,12p"; d="$(mktemp -d)"; dpkg-deb -x "$p" "$d"
  check_version "$(find "$d" -type f -name emt | head -1)"; n=$((n+1)); done
for z in /out/*linux-x64-portable.zip; do [ -e "$z" ] || continue
  echo "== $z (portable proof: run from the unpacked copy, nothing written outside, the window draws on Xvfb)"
  d="$(mktemp -d)"; cp "$z" "$d/"
  bash /src/ci/package.sh --bin-dir /target/dist --out "$d/re" --only portable
  a="$(sha256sum < "$z")"; b="$(sha256sum < "$d/re/$(basename "$z")")"
  [ "$a" = "$b" ] || { echo "FAIL the portable zip is not reproducible" >&2; exit 1; }
  echo "  reproducible: identical sha256"; n=$((n+1)); done
[ "$n" -gt 0 ] || { echo "FAIL nothing to prove in /out" >&2; exit 1; }
echo "proof: $n packages proved"
' -v "$OUTM:/out:ro"
        ;;
    namecheck)
        [ -n "$HASH" ] || { say "namecheck needs a directory"; exit 2; }
        namecheck "$HASH"
        ;;
    clean)
        ids="$(docker ps -aq --filter "label=$LABEL")"
        [ -z "$ids" ] || docker rm -f $ids >/dev/null
        for img in $(docker images --format '{{.Repository}}:{{.Tag}}' "$IMAGE_REPO"); do
            if [ "$img" != "$IMAGE" ] && docker rmi "$img" >/dev/null; then say "removed image $img"; fi
        done
        docker image prune -f --filter "label=$LABEL" >/dev/null
        if [ "$ALL" = "1" ]; then
            docker volume rm "$VOL_CARGO" "$VOL_TARGET" >/dev/null 2>&1 || true
            docker rmi "$IMAGE" >/dev/null 2>&1 || true
            say "removed the cache volumes and the image"
        else
            say "kept $IMAGE and the volumes $VOL_CARGO, $VOL_TARGET (clean --all removes them)"
        fi
        ;;
    *)
        sed -n '2,20p' "$0"; exit 2 ;;
esac
