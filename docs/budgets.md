# Performance and memory budgets

The limits Emuterra must stay within, for the window (`gui`), the command line
(`cli`) and the benchmarks (`bench`). `ci/quality-gate.py` parses the table below
and fails when a measurement breaks a bound, so this page is the source of the
limits.

## Table format

The table has exactly 12 columns. It is split on `|`, so a cell must not contain
that character. The parser checks the column count, order and allowed values.

| Column | Meaning |
|---|---|
| `id` | Unique identity of the metric. The input files are bound to it by this; an input `id` that does not exist is a gate setup fault, not a "skipped metric". |
| `scope` | `gui`, `cli` or `bench`. |
| `metric` | Human-readable description — what is measured. |
| `unit` | `ms`, `µs`, `s`, `MiB`, `MB`, `count`, `%`. The unit is **explicit in every row** because "30" without it means three different things. |
| `compare` | Direction of the bound. `<` = "measured must be **less** than `limit`", `>` = "measured must be **greater** than `limit`". It is not assumed from the metric name. |
| `limit` | The bound as a number, in the `unit` from the same row. |
| `tol_pct` | Allowed relative deviation, in percent. `-` = no deviation. |
| `tol_basis` | What `tol_pct` is relative to: `baseline` (deviation from the measured value on `main`) or `limit` (deviation from the bound itself). `-` when the row is outside the gate. |
| `rule` | Which gate rule checks the row: `criterion`, `rss`, `fd`, `startup`, `binary`, or `-` for rows the gate does not check. |
| `source` | Where the bound comes from and the command that measures it, or why the row is not measured. The column must not be empty. |
| `measured` | The last actually measured value, or `-` if it was never measured. **A planned value is not entered.** |
| `measured_on` | Date of measurement (`YYYY-MM-DD`) or `-`. |

## Comparison

With `tol_pct = t`:

- `compare = <` fails when `measured > limit × (1 + t/100)`.
- `compare = >` fails when `measured < limit × (1 − t/100)`.
- `tol_basis` says what `limit` means there: the bound itself (`limit`) or the
  value measured on `main` (`baseline`).

Exact equality passes. With `tol_pct = 0` the bound is hard.

The accepted input files are described at the top of `ci/quality-gate.py`.

## Table

<!-- quality-gate:v1 — the table that ci/quality-gate.py parses starts here -->

| id | scope | metric | unit | compare | limit | tol_pct | tol_basis | rule | source | measured | measured_on |
|---|---|---|---|---|---|---|---|---|---|---|---|
| `gui_startup_warm` | gui | Startup → first visible window (warm) | ms | `<` | 300 | 20 | baseline | startup | Release build, process measured from outside | `12.226` | `2026-11-01` |
| `gui_startup_cold` | gui | Startup (cold, first time), including the font atlas | ms | `<` | 700 | 20 | baseline | startup | Release build, process measured from outside | `12.068` | `2026-11-01` |
| `gui_idle_cpu_0_sessions` | gui | Idle CPU, 0 sessions (60 s sample, 1080p) of one core | % | `<` | 1.5 | `-` | `-` | `-` | Release build, process measured from outside | `0.9630` | `2026-11-13` |
| `gui_idle_cpu_1_session` | gui | Idle CPU, 1 session (`bash` idle, keepalive on) | % | `<` | 1.5 | `-` | `-` | `-` | Release build, process measured from outside | `1.233` | `2026-11-01` |
| `gui_idle_cpu_20_sessions` | gui | Idle CPU, 20 sessions | % | `<` | 4 | `-` | `-` | `-` | Release build, process measured from outside | `3.05` | `2026-10-30` |
| `gui_cpu_htop_10hz` | gui | CPU while `top`/`htop` refreshes at 10 Hz (one pane) | % | `<` | 3 | `-` | `-` | `-` | Release build, process measured from outside | `1.267` | `2026-11-01` |
| `gui_input_to_pixel_p95` | gui | Input → pixel (p95, instrumented) | ms | `<` | 16 | 20 | baseline | startup | Release build, process measured from outside | `3.482` | `2026-10-30` |
| `gui_bookmark_click_lan` | gui | Bookmark click → visible shell prompt (LAN, including the handshake) | ms | `<` | 400 | 20 | baseline | startup | Release build against a host on the local network | `38.008` | `2026-11-12` |
| `gui_bookmark_click_wan` | gui | Bookmark click → prompt (WAN, 80 ms RTT) | s | `<` | 1.2 | 20 | baseline | startup | Release build with a simulated 80 ms round trip | `0.864` | `2026-11-13` |
| `gui_filemanager_first_paint` | gui | Opening the file manager with a cached listing (first paint) | ms | `<` | 100 | 20 | limit | startup | `cargo test --release -p emuterra-ui --test model -- --ignored --nocapture --test-threads=1 gui_filemanager_first_paint` | `0.279` | `2026-10-31` |
| `dialog_window_open_ms` | gui | Opening a dialog window (request to its first presented frame) | ms | `<` | 120 | 20 | limit | startup | `cargo test --release -p emuterra-ui --test serial -- --ignored --nocapture --test-threads 1 dialog_window_open_measurement` | `21.17` | `2026-12-16` |
| `dialog_window_private_bytes` | gui | Private bytes held by one open dialog window | MiB | `<` | 10 | - | - | - | Same run as `dialog_window_open_ms`: private bytes with one dialog open, minus the bytes before it opened | `8.87` | `2026-12-16` |
| `gui_idle_rss` | gui | Idle RSS, 0 sessions, the shipped GPU path (Linux and Windows) | MiB | `<` | 200 | 10 | limit | rss | Release build, process measured from outside | `189.559` | `2026-11-12` |
| `gui_rss_per_session` | gui | RSS per session, including scrollback | MiB | `<` | 8 | 10 | limit | rss | Release build, process measured from outside | `7.961` | `2026-11-12` |
| `gui_rss_20_sessions` | gui | RSS, 20 sessions + 20 × 50k scrollback | MiB | `<` | 400 | 10 | limit | rss | Release build, process measured from outside | `155.078` | `2026-10-30` |
| `gui_scrollback_1m_lines` | gui | Scrollback 1 M lines (archived to disk, only the active part in memory) | MiB | `<` | 150 | 10 | limit | rss | Release build, process measured from outside | `7.101` | `2026-11-02` |
| `gui_atlas_vram` | gui | GPU: total atlas texture (2048² R8 per font size) | MiB | `<` | 32 | `-` | `-` | `-` | The window's own report: `emuterra-gui --metrics FILE --verify 120` | `4.000` | `2026-11-12` |
| `gui_open_close_rss_growth` | gui | 200 × open/close sessions: RSS growth | % | `<` | 1 | `-` | `-` | rss | `cargo test --release -p emuterra-ui --test model -- --ignored --nocapture --test-threads=1 gui_open_close_rss_growth` | `0.000` | `2026-10-31` |
| `gui_transfer_1gib_rss` | gui | Transfer 1 GiB — never more than `transfer.max_memory_mb` (256) + 8 | MiB | `<` | 264 | 10 | limit | rss | `cargo test --release -p emuterra-ui --test model -- --ignored --nocapture --test-threads=1 gui_transfer_1gib_rss` | `4.777` | `2026-10-31` |
| `cli_version_cold` | cli | `emt --version` (cold) | ms | `<` | 30 | 20 | baseline | startup | Release build, process measured from outside | `11.047` | `2026-11-12` |
| `cli_startup` | cli | `emt --help` — start-up to the first output (the settings and the catalogue **are** read) | ms | `<` | 100 | 20 | baseline | startup | Release build, process measured from outside | `17.262` | `2026-11-12` |
| `cli_hosts_warm` | cli | `emt hosts --json` (warm, config cached) | ms | `<` | 30 | 20 | baseline | startup | Release build, process measured from outside | 14.71 | 2026-10-16 |
| `cli_hosts_cold` | cli | `emt hosts --json` (cold, first parse of `~/.ssh/config`) | ms | `<` | 150 | 20 | baseline | startup | Release build, process measured from outside | 14.06 | 2026-10-16 |
| `cli_hosts_incremental` | cli | `emt hosts` after a change to 1 file (re-parse only that file) | ms | `<` | 40 | 20 | baseline | startup | Release build, process measured from outside | `21.826` | `2026-10-24` |
| `cli_show_warm` | cli | `emt show web-1` (warm) | ms | `<` | 35 | 20 | baseline | startup | Release build, process measured from outside | `27.047` | `2026-11-15` |
| `cli_ssh_first_prompt_lan` | cli | `emt ssh <host>` → first prompt (LAN, handshake + credentials from the keychain) | ms | `<` | 350 | 20 | baseline | startup | Release build against a host on the local network | `17.456` | `2026-11-12` |
| `cli_ssh_first_prompt_wan` | cli | `emt ssh <host>` → first prompt (WAN, 80 ms RTT) | s | `<` | 1.2 | 20 | baseline | startup | Release build with a simulated 80 ms round trip | `0.720` | `2026-11-12` |
| `cli_run_45_hosts` | cli | `emt run` for 45 hosts (`--parallel 8`) to completion | s | `<` | 3 | 20 | baseline | startup | 45 aliases on a loopback SSH server | `0.065` | `2026-11-12` |
| `cli_idle_rss` | cli | Idle RSS, headless session | MiB | `<` | 25 | 10 | limit | rss | Release build, process measured from outside | 17.76 | 2026-10-16 |
| `cli_run_45_hosts_rss` | cli | RSS, `emt run` with 45 hosts (keeping the output) | MiB | `<` | 120 | 10 | limit | rss | 45 aliases on a loopback SSH server, peak working set | `22.5` | `2026-11-12` |
| `cli_get_1gib_rss` | cli | RSS, `emt get` 1 GiB (8 streams) — `transfer.max_memory_mb` (256) + 15 | MiB | `<` | 271 | 10 | limit | rss | Peak memory over a loopback SFTP server | `20.824` | `2026-11-12` |
| `cli_fd_delta_max` | cli | 200 × open/close sessions: growth in the fd count (Linux) or handle count (Windows) | count | `<` | 5 | `-` | `-` | fd | `cargo test -p emuterra-cli --test open_close_loop`, 200 cycles | 0 | 2026-11-16 |
| `cli_fd_delta_min` | cli | 200 × open/close sessions: drop in the fd/handle count (lower side of the ±5 bound) | count | `>` | -5 | `-` | `-` | fd | Same run as `cli_fd_delta_max` | 0 | 2026-11-16 |
| `cli_binary_size` | cli | Size of the shipped `emt` binary (profile `dist`) | MiB | `<` | 24 | 0 | limit | binary | `cargo build --profile dist -p emuterra-cli --features emuterra-cli/trust,emuterra-cli/ai`, checked by `ci/quality-gate.py --binary` | `22.522` | `2026-12-15` |
| `cli_binary_gui_deps` | cli | GUI libraries in the shipped binary (`libwgpu`, `libX11`) | count | `<` | 0 | 0 | limit | binary | `ci/quality-gate.py --binary` | 0 | 2026-10-19 |
| `parse_10mb` | bench | `parse_10mb` | ms | `<` | 500 | 15 | baseline | criterion | `cargo bench --profile dist -p emuterra-termcore --bench parse_10mb` | `345.51` | 2026-10-31 |
| `scroll_10k_lines` | bench | `scroll_10k_lines` | µs | `<` | 1000 | 15 | baseline | criterion | `cargo bench --profile dist -p emuterra-termcore --bench scroll_10k_lines` | `15.360` | 2026-11-12 |
| `reflow_10k_lines` | bench | `reflow_10k_lines` | ms | `<` | 50 | 15 | baseline | criterion | `cargo bench --profile dist -p emuterra-termcore --bench reflow_10k_lines` | `0.092` | 2026-11-12 |
| `render_200x100_cells` | bench | `render_200x100_cells` | ms | `<` | 2 | 15 | baseline | criterion | `cargo bench --profile dist -p emuterra-termgpu --bench render_200x100_cells` | `1.048` | 2026-11-12 |
| `sftp_list_10k_files` | bench | `sftp_list_10k_files` | ms | `<` | 200 | 15 | baseline | criterion | `cargo bench --profile dist -p emuterra-sshfs --bench sftp_list_10k_files` | `45.015` | 2026-11-12 |
| `sftp_copy_100mb_loopback` | bench | `sftp_copy_100mb_loopback` (throughput) | MB/s | `>` | 50 | 15 | baseline | criterion | `cargo bench --profile dist -p emuterra-sshfs --bench sftp_copy_100mb_loopback` | `238.756` | 2026-11-12 |
| `ssh_handshake_local` | bench | `ssh_handshake_local` | ms | `<` | 80 | 15 | baseline | criterion | `cargo bench --profile dist -p emuterra-core --bench ssh_handshake_local` | `1.924` | 2026-11-12 |
| `cli_hosts_json_cold` | bench | `cli_hosts_json_cold` | ms | `<` | 150 | 15 | baseline | criterion | Release build, a configuration of 200 hosts, one cold run | `51.054` | `2026-11-12` |
| `soak_20_sessions_rss_growth` | cli | RSS growth over a 24 h soak of 20 sessions, from the post-warmup baseline | % | `<` | 10 | `-` | `-` | `-` | A 24-hour run with 20 sessions, sampled every 60 s after a 30-minute warm-up | `-6.712` | `2026-10-25` |


