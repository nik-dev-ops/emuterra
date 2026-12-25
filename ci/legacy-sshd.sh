#!/usr/bin/env bash
# Start an OpenSSH server with legacy algorithms for the ignored legacy tests.
#
# Usage: bash ci/legacy-sshd.sh build|start|stop

set -euo pipefail

PORT="${LEGACY_SSHD_PORT:-2243}"
BASE="${HOME}/legacy-sshd"
SRC="${BASE}/src"
CTX="${BASE}/ctx"
IMAGE="emuterra-legacy-sshd:4.3p2"
CONTAINER="emuterra-legacy-sshd"

OPENSSH_URL="https://cdn.openbsd.org/pub/OpenBSD/OpenSSH/portable/openssh-4.3p2.tar.gz"
OPENSSH_SHA256="4ba757d6c933e7d075b6424124d92d197eb5d91e4a58794596b67f5f0ca21d4f"
OPENSSL_URL="https://www.openssl.org/source/old/0.9.x/openssl-0.9.8zh.tar.gz"
OPENSSL_SHA256="f1d9f3ed1b85a82ecf80d0e2d389e1fda3fca9a4dba0bf07adbf231e1a5e2fd6"

sha256_check() {
    local file="$1" want="$2"
    local have
    have="$(sha256sum "$file" | cut -d" " -f1)"
    if [ "$have" != "$want" ]; then
        echo "sha256 mismatch for $file (have $have)" >&2
        exit 1
    fi
}

fetch() {
    local url="$1" name="$2" want="$3"
    mkdir -p "$SRC"
    if [ ! -f "${SRC}/${name}" ]; then
        wget -q -O "${SRC}/${name}.part" "$url"
        mv "${SRC}/${name}.part" "${SRC}/${name}"
    fi
    sha256_check "${SRC}/${name}" "$want"
}

write_dockerfile() {
    mkdir -p "$CTX"
    cat > "${CTX}/Dockerfile" <<'EOF'
# The OpenSSH 4.3p2 test server. Everything below runs in
# a throwaway image; the host system packages are never touched.
FROM ubuntu:22.04
ENV DEBIAN_FRONTEND=noninteractive
# A 2006 source tree wants a toolchain its own era could have met; the gcc
# of this base image is new enough to compile it and old enough to stay
# silent about the C dialect the tree was written in.
RUN apt-get update \
 && apt-get install -y --no-install-recommends \
      build-essential zlib1g-dev m4 perl wget ca-certificates \
 && rm -rf /var/lib/apt/lists/*
# The fixture account and the privsep user, container-local.
RUN useradd -r -m -d /var/empty -s /usr/sbin/nologin sshd \
 && useradd -m legacyuser \
 && echo 'legacyuser:legacy-fixture-password' | chpasswd
COPY openssh-4.3p2.tar.gz openssl-0.9.8zh.tar.gz /usr/local/src/
RUN set -ex \
 && cd /usr/local/src \
 && tar xzf openssl-0.9.8zh.tar.gz \
 && cd openssl-0.9.8zh \
 && ./config no-asm no-shared no-threads no-ssl2 --prefix=/usr/local/openssl-0.9.8 \
 && make -j"$(nproc)" \
 && make install_sw \
 && cd /usr/local/src \
 && tar xzf openssh-4.3p2.tar.gz \
 && cd openssh-4.3p2 \
 && LIBS=-lz ./configure --prefix=/usr/local/openssh-4.3p2 \
      --sysconfdir=/usr/local/openssh-4.3p2/etc \
      --with-ssl-dir=/usr/local/openssl-0.9.8 --with-zlib=/usr \
      --without-pam --without-selinux --without-kerberos5 \
      --with-privsep-path=/var/empty --with-privsep-user=sshd \
 && make -j"$(nproc)" \
 && make install \
 && install -d /var/empty /var/run
# The 4.3-era sshd_config: loopback inside the container, password auth,
# privilege separation off (the switch still says `UsePrivilegeSeparation`),
# its own host keys generated at start, never the distribution's.
RUN set -ex \
 && mkdir -p /usr/local/openssh-4.3p2/etc \
 && printf '%s\n' \
      'Port 22' \
      'ListenAddress 0.0.0.0' \
      'HostKey /usr/local/openssh-4.3p2/etc/ssh_host_rsa_key' \
      'UsePrivilegeSeparation no' \
      'StrictModes no' \
      'PasswordAuthentication yes' \
      'PermitRootLogin no' \
      'PermitEmptyPasswords no' \
      'ChallengeResponseAuthentication no' \
      'UseDNS no' \
      'PidFile /var/run/sshd.pid' \
      > /usr/local/openssh-4.3p2/etc/sshd_config
CMD ["sh", "-c", "test -f /usr/local/openssh-4.3p2/etc/ssh_host_rsa_key || /usr/local/openssh-4.3p2/bin/ssh-keygen -q -t rsa -b 2048 -N '' -f /usr/local/openssh-4.3p2/etc/ssh_host_rsa_key < /dev/null; exec /usr/local/openssh-4.3p2/sbin/sshd -D -e -f /usr/local/openssh-4.3p2/etc/sshd_config"]
EOF
}

cmd_build() {
    fetch "$OPENSSH_URL" openssh-4.3p2.tar.gz "$OPENSSH_SHA256"
    fetch "$OPENSSL_URL" openssl-0.9.8zh.tar.gz "$OPENSSL_SHA256"
    write_dockerfile
    cp -f "${SRC}/openssh-4.3p2.tar.gz" "${SRC}/openssl-0.9.8zh.tar.gz" "$CTX/"
    docker build -t "$IMAGE" "$CTX"
    echo "image $IMAGE built"
}

cmd_start() {
    docker rm -f "$CONTAINER" >/dev/null 2>&1 || true
    docker run -d --rm --name "$CONTAINER" -p 127.0.0.1:"${PORT}":22 "$IMAGE"
    for _ in 1 2 3 4 5 6 7 8 9 10; do
        if (exec 3<>"/dev/tcp/127.0.0.1/${PORT}") 2>/dev/null; then
            exec 3<&- 3>&- 2>/dev/null || true
            break
        fi
        sleep 1
    done
    docker logs "$CONTAINER" 2>&1 | head -5 || true
    echo "legacy sshd 4.3p2 listening on 127.0.0.1:${PORT} (WSL)"
}

cmd_stop() {
    docker stop "$CONTAINER" >/dev/null 2>&1 || true
    echo "legacy sshd stopped"
}

if [ "${1:-}" = "start" ] && [ -n "${2:-}" ]; then
    PORT="$2"
fi

case "${1:-}" in
    build) cmd_build ;;
    start) cmd_start ;;
    stop)  cmd_stop ;;
    *) echo "usage: $0 build | start [port] | stop" >&2; exit 2 ;;
esac
