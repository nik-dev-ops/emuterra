# Testing

What is tested, how to run it, and what a change needs. All checks run locally.

## Run the tests

```sh
bash ci/test.sh --no-fail-fast
```

Use the script rather than `cargo test --workspace`. It builds once with the `trust` and `ai` CLI features and runs the GPU crates (`emuterra-termgpu`, `emuterra-ui`) with one test thread, because creating many GPU devices at once can crash software Vulkan drivers. On Linux without a display it starts `Xvfb`, so install `xvfb` first.

For one crate:

```sh
cargo test -p emuterra-termcore
cargo test -p emuterra-termgpu -- --test-threads=1
```

The toolchain is pinned in `rust-toolchain.toml`. On Windows, set `AWS_LC_SYS_PREBUILT_NASM=1`.

Some tests are ignored by default: they need your real SSH config, an OS keychain or a reachable server. Run them by naming the test target, for example:

```sh
cargo test -p emuterra-sshconf --test integration real_config -- --ignored
```

## Kinds of tests

| Kind | What it covers |
|---|---|
| Unit and integration | Each crate's rules; the sans-IO crates are driven with events and a fake clock |
| Protocol loopback | A real SSH and SFTP server in the process or on `127.0.0.1`, with fault injection |
| Golden terminal streams | Recorded byte streams compared with the expected grid |
| Pixel tests | Rendered frames read back, on the GPU and CPU paths |
| Window tests | The application object driven with events, under `Xvfb` on Linux |
| CLI and parity | The built binary, its exit codes and JSON, and window-to-CLI coverage |
| IPC round trip | A real window and the real CLI over the socket |
| Dependency rules | Manifest checks that keep protocol crates free of GUI and runtime dependencies |
| Fuzzing | Terminal grid, kitty graphics, SSH config, SOCKS, SFTP and SCP parsers |
| Benchmarks | Criterion benches in the core, SFTP, terminal and renderer crates |

No test connects to a real host unless you opt in. Use fictional names and RFC 5737 addresses in fixtures.

## Lint and format

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --features emuterra-cli/trust,emuterra-cli/ai -- -D warnings
bash ci/deny.sh
```

`ci/deny.sh` checks licences, advisories and dependency sources. A plain `cargo deny check` does not pick up the configuration.

## Documentation checks

```sh
python ci/check-docs.py
python ci/check-links.py
python ci/check-named-keys.py
```

## Fuzzing

Fuzz targets are in the `fuzz` directory and need a nightly toolchain and `cargo-fuzz`:

```sh
cargo +nightly fuzz run fuzz_grid
```

## Performance budgets

The bounds are a table in [budgets](../budgets.md). The quality gate compares it with the values in `ci/measurements` and with the built program:

```sh
cargo build --profile dist -p emuterra-cli --features emuterra-cli/trust,emuterra-cli/ai
python ci/quality-gate.py --require-measured --binary target/dist/emt
```

With `--require-measured`, a missing measurement fails the gate. Do not change a bound to make a run pass without measuring and explaining why.

## Before a change is merged

Run `bash ci/gate.sh` from a clean tree. It runs the document and test-layout checks, format, clippy on Windows and Linux, dependency checks, tests, the settings reference check, the release CLI build and the quality gate. It stops at the first failure.

## What a change needs

- A test that fails without the change.
- A runtime check in the built program for anything visible or platform-specific; `cargo check` is not a test.
- No deleted, ignored or loosened test to make a run pass.

## See also

- [Building from source](../contributing/building.md)
- [Architecture overview](README.md)
