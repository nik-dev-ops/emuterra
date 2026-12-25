# Building Emuterra

Build the programs and release packages from source.

## Prerequisites

- Rust, through `rustup`. The version is pinned in [`rust-toolchain.toml`](../../rust-toolchain.toml) and installs automatically.
- Linux builds: a C toolchain, `pkg-config`, `clang`, `cmake`, `nasm`, `perl`, and the X11, xkbcommon, Wayland, Vulkan and EGL development headers. [`ci/docker/Dockerfile`](../../ci/docker/Dockerfile) lists the exact Debian packages.
- Windows builds: see [Windows](#windows).

## Build

```sh
cargo build --profile dist --locked --workspace --features emuterra-cli/trust,emuterra-cli/ai
```

The binaries are `target/dist/emuterra-gui` (window) and `target/dist/emt` (command line).
The `trust` feature adds the commands that need the trust and credential stores; `ai` adds the AI commands. For a quicker command-line build without them:

```sh
cargo build --release -p emuterra-cli
```

| Profile | Use |
|---|---|
| `dev` (default) | daily development and tests |
| `release` | optimised builds |
| `dist` | shipped binaries: fat LTO, one codegen unit, stripped |
| `release-debug` | `dist` with debug symbols, for profiling |

The output directory is `target/<profile>/`, or `target/<triple>/<profile>/` when you pass `--target`.

## Windows

Native builds need the MSVC build tools, and NASM on `PATH` or `AWS_LC_SYS_PREBUILT_NASM=1`.

To cross-compile from Linux, use `cargo-xwin` with system `clang` and `llvm`. Plain `cargo build --target x86_64-pc-windows-msvc` fails there, because `aws-lc-sys` compiles C.

```sh
sudo apt install clang llvm
cargo install cargo-xwin
rustup target add x86_64-pc-windows-msvc
cargo xwin build --profile dist --locked --target x86_64-pc-windows-msvc \
  -p emuterra-cli -p emuterra-ui --features emuterra-cli/trust,emuterra-cli/ai
```

## Linux in Docker

`ci/linux-docker.sh` builds, packages and checks a given commit in a pinned Debian bookworm image (glibc 2.36):

```sh
bash ci/linux-docker.sh build-release <commit>
bash ci/linux-docker.sh package <commit> --out dist
```

## Packages

| Script | Builds |
|---|---|
| `ci/package.sh` | the portable zip, then calls the two below; `--only windows\|linux\|portable`, `--check` |
| `ci/package-windows.sh` | the NSIS installer (needs `makensis`) |
| `ci/package-linux.sh` | `tar.gz`, `.deb` (needs `dpkg-deb`), AppImage, glibc report |
| `ci/release.sh <version>` | a whole release: builds, packages, SBOM, manifest, `SHA256SUMS` |
| `ci/verify-release.sh` | checks a release directory |

A script whose tool is missing reports a skip and exits `77`.

- AppImage: put `appimagetool` on `PATH` (or set `EMUTERRA_APPIMAGETOOL`), or set `EMUTERRA_APPIMAGE_RUNTIME` to an AppImage runtime and have `mksquashfs`.
- `ci/release.sh` requires a clean tree and a version equal to the one in both `crates/emuterra-cli/Cargo.toml` and `crates/emuterra-ui/Cargo.toml`. It refuses a final (non pre-release) version while `EULA.txt` is a draft.
- Signing runs only when `EMUTERRA_MINISIGN_SECRET`, `EMUTERRA_MINISIGN_PUBLIC` and an Authenticode certificate (`EMUTERRA_AUTHENTICODE_PFX` or `EMUTERRA_AUTHENTICODE_THUMBPRINT`) are set. `EMUTERRA_ALLOW_UNSIGNED_AUTHENTICODE=1` signs with minisign only.
- `EMUTERRA_UPDATE_BASE_URL` sets the base of the URLs in `manifest.json`.

## Checks

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --features emuterra-cli/trust,emuterra-cli/ai -- -D warnings
bash ci/test.sh
cargo deny --config ci/deny.toml check
```

Pass `--config ci/deny.toml`; without it `cargo deny` uses its default policy and rejects allowed licences.
Use `bash ci/test.sh` rather than `cargo test --workspace`. The GPU crates (`emuterra-termgpu`, `emuterra-ui`) create a device per test, so the script runs them with `--test-threads=1`; in parallel they can crash on machines without a usable GPU. `WGPU_BACKEND` selects the backend.

## See also

- [Install Emuterra](../guide/installing.md)
- [The packages](../guide/packages.md)
