# The Linux build image: Linux clippy for the push gate (W07), the Linux
# release build, the Linux packages and their run proofs (W08).
#
# Driven only by ci/linux-docker.sh, which tags the image with a hash of its
# inputs (this file and rust-toolchain.toml), so the image is rebuilt when, and
# only when, one of them changes.
#
# The base is pinned by its multi-arch index digest; the tag is a reading aid.
# Its toolchain (1.99.1) is the one rust-toolchain.toml names; the RUN below
# re-reads that file so a mismatch fails the image build instead of making
# rustup download another toolchain at run time (runs have no network).
#
# Debian bookworm (glibc 2.36) is older than most current distributions, so
# the shipped Linux binaries need no newer glibc than before.
FROM docker.io/library/rust:1.99.1-slim-bookworm@sha256:f2c004e3d2d8b547e8cf7ffbc29205385f4e71d23e53e4e383065db5e9f822cd

# Build: pkg-config, clang + lld (the linker; bookworm's
# mold 1.10.1 binds some libc functions to a wrong address), cmake + nasm (aws-lc-sys), the
# X11 / xkbcommon / Wayland / Vulkan headers the window crates link or dlopen.
# Packaging: dpkg-dev (dpkg-deb), binutils
# (objdump for the glibc floor), python3 (zip writer, checks), file, xz.
# Run proof: Xvfb, xdotool, Mesa (llvmpipe GL + lavapipe Vulkan).
# git: only so the build scripts can read the commit the source is from.
RUN apt-get update \
 && apt-get install -y --no-install-recommends \
      ca-certificates git pkg-config clang lld cmake nasm make perl \
      libx11-dev libx11-xcb-dev libxcursor-dev libxext-dev libxfixes-dev \
      libxi-dev libxrandr-dev libxrender-dev libxkbcommon-dev libxkbcommon-x11-dev \
      libwayland-dev libvulkan-dev libegl-dev libgl-dev \
      libx11-6 libx11-xcb1 libxcursor1 libxext6 libxfixes3 libxi6 libxrandr2 \
      libxrender1 libxkbcommon0 libxkbcommon-x11-0 libvulkan1 \
      mesa-vulkan-drivers libgl1-mesa-dri libegl1 libegl-mesa0 \
      xvfb xauth xdotool \
      dpkg-dev binutils file xz-utils python3 zlib1g-dev libzstd-dev liblzo2-dev liblz4-dev liblzma-dev curl \
 && rm -rf /var/lib/apt/lists/*

# squashfs-tools 4.7.4 (the AppImage payload): ci/package-linux.sh uses
# `mksquashfs -repro`, which bookworm (4.5.1) and 4.6 do not have. Built from the
# release tarball, checked against its recorded SHA-256.
RUN cd /tmp \
 && curl -fsSLo sq.tgz https://github.com/plougher/squashfs-tools/archive/refs/tags/4.7.4.tar.gz \
 && echo "91c49f9a1ed972ad00688a38222119e2baf49ba74cf5fda05729a79d7d59d335  sq.tgz" | sha256sum -c - \
 && tar -xzf sq.tgz \
 && make -C squashfs-tools-4.7.4/squashfs-tools -j8 \
 && make -C squashfs-tools-4.7.4/squashfs-tools install INSTALL_PREFIX=/usr/local USE_PREBUILT_MANPAGES=y \
 && mksquashfs -version | head -1 \
 && rm -rf /tmp/sq.tgz /tmp/squashfs-tools-4.7.4

# The toolchain the repository asks for, with its components, owned by root and
# read-only to the build user.
COPY rust-toolchain.toml /tmp/toolchain/rust-toolchain.toml
RUN cd /tmp/toolchain \
 && channel="$(sed -n 's/^channel = "\(.*\)"$/\1/p' rust-toolchain.toml)" \
 && rustup toolchain install "$channel" --profile minimal --component clippy --component rustfmt \
 && rustup default "$channel" \
 && test "$(rustc --version | cut -d' ' -f2)" = "$channel" \
 && cargo clippy --version \
 && rm -rf /tmp/toolchain /usr/local/rustup/downloads /usr/local/rustup/tmp \
 && chmod -R a+rX /usr/local/rustup /usr/local/cargo

# A non-root build user. The mount points exist here with its ownership, so a
# fresh named volume starts owned by it.
RUN useradd --create-home --uid 1000 --shell /bin/bash builder \
 && mkdir -p /src /cargo /target /out \
 && chown builder:builder /src /cargo /target /out

# CARGO_HOME is the cache volume (registry + git); the toolchain stays in the
# image (RUSTUP_HOME, /usr/local/cargo/bin on PATH).
ENV CARGO_HOME=/cargo \
    CARGO_TARGET_DIR=/target \
    RUSTUP_HOME=/usr/local/rustup \
    PATH=/usr/local/cargo/bin:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin \
    CARGO_TERM_COLOR=never \
    CARGO_INCREMENTAL=0 \
    LANG=C.UTF-8

USER builder
WORKDIR /src
