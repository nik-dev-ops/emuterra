# Settings reference

<!-- GENERATED FILE — do not edit it by hand.  -->

All 488 settings keys, grouped by section, for `emt 0.1.0-rc2 (schema 3)`. Read a key with `emt config get <key>` and write it with `emt config set <key> <value>`.

## The columns

| Column | Meaning |
|---|---|
| Key | The key's name in `settings.toml`. |
| Type | `bool`, `int`, `float`, `string` or `list`. |
| Default | The value used when `settings.toml` does not name one. |
| Range | For numbers, `min..max`. A number outside the range is set to the nearest bound, with a warning. |
| Allowed | For keys with fixed choices, the accepted values. Any other value is rejected. |
| Description | What the key does. |

## `ai` — 34 keys

| Key | Type | Default | Range | Allowed | Description |
|---|---|---|---|---|---|
| `ai.audit` | bool | `true` | - | — | Whether the assistant's decisions are written to the audit log. |
| `ai.audit_path` | string | `` | - | — | The audit log's file; empty = the default audit log in the logs folder. |
| `ai.budget.max_calls_per_session` | int | `100` | 0..100000 | — | The most requests the assistant may send to the model in one session. |
| `ai.budget.max_cost_per_session_usd` | float | `1.0` | 0..10000 | — | Cost per session. |
| `ai.budget.max_tokens` | int | `32768` | 0..10000000 | — | The most tokens the assistant may use in one session before it stops asking the model. |
| `ai.context_lines_default` | int | `200` | 1..100000 | — | How many lines of the terminal are sent with a request. |
| `ai.context_max_bytes` | int | `65536` | 1024..10485760 | — | How many bytes of context are sent with a request. |
| `ai.enabled` | bool | `true` | - | — | Whether the AI assistant is available at all. |
| `ai.image_max_bytes` | int | `5242880` | 1024..104857600 | — | The size an image file may carry. |
| `ai.include_scrollback_search` | bool | `false` | - | — | Send a search result to the AI as well. |
| `ai.max_retries` | int | `3` | 0..20 | — | How many times a request that failed with 429 or 5xx is repeated. |
| `ai.mcp.allow_hosts` | list | `[]` | - | — | The hosts the MCP server accepts; empty accepts every host. A session tool checks the host of the session, not a host argument. When the list is not empty, a session whose host cannot be resolved is refused, and a local session is accepted only when the list names local. |
| `ai.mcp.allow_remote` | bool | `false` | - | — | Whether the MCP server may bind an address that is not the loopback; such a bind also needs a bearer token. |
| `ai.mcp.allow_remote_cleartext` | bool | `false` | - | — | Acknowledges that a non-loopback MCP bind is plain HTTP (the token and the answers are readable on the network); required in addition to allow_remote. |
| `ai.mcp.badge_linger_ms` | int | `5000` | 0..60000 | — | How long the AI agent badge stays on a tab after an MCP call finished, in milliseconds. |
| `ai.mcp.deny` | list | `[]` | - | — | The MCP tools that are refused outright. |
| `ai.mcp.enabled` | bool | `true` | - | — | Whether the MCP server is started with the window. |
| `ai.mcp.grants` | list | `[]` | - | — | What an agent may do without asking again, as host=rule entries. The confirmation panel's Always button adds them; remove an entry to be asked again. |
| `ai.mcp.host_permission` | list | `[]` | - | — | Per-host or per-folder permission level, as host-or-folder=level entries; the most specific match wins over the general level. |
| `ai.mcp.listen` | string | `127.0.0.1:7737` | - | — | The address the MCP server listens on; only for the listen transport. Empty = no listener. |
| `ai.mcp.quiet_ms` | int | `1500` | 100..60000 | — | How long the MCP waits for output to stay quiet before a command in a session is considered finished, in milliseconds. |
| `ai.mcp.rules.deny` | list | `["rm -rf /", "mkfs", "dd if=", ":(){", "DROP DATABASE", "DROP SCHEMA", "TRUNCATE", "shutdown", "reboot", "poweroff", "halt"]` | - | — | Commands the MCP server refuses without asking at every level except the one that ignores this list. |
| `ai.mcp.rules.destructive` | list | `["rm", "rmdir", "mv", "chmod", "chown", "kill", "pkill", "killall", "systemctl stop\|restart\|disable\|mask", "docker rm", "docker rmi", "docker compose down", "docker system prune", "git push --force", "git reset --hard", "git clean", "apt remove\|purge", "DELETE", "UPDATE", "ALTER", "DROP", "INSERT", "GRANT", "REVOKE", ">", "sed -i", "truncate", "crontab -r", "iptables", "userdel"]` | - | — | Commands that ask when only risky commands ask. |
| `ai.mcp.rules.safe` | list | `["ls", "cat", "head", "tail", "less", "grep", "find", "df", "du", "free", "uptime", "whoami", "id", "ps", "top -b -n1", "uname", "hostname", "ip a", "ss", "journalctl", "systemctl status", "docker ps", "docker logs", "docker inspect", "git status", "git log", "git diff", "SELECT", "SHOW", "DESCRIBE", "EXPLAIN", "pwd", "echo", "env", "cd", "wc", "date", "stat", "file", "which", "sort", "uniq", "diff", "md5sum", "sha256sum", "lsblk", "lscpu", "mount", "netstat", "ping -c", "dig", "nslookup", "curl", "kubectl get", "kubectl describe", "kubectl logs", "docker stats", "docker images", "git branch", "git show"]` | - | — | Commands that run without a question when only risky commands ask. |
| `ai.mcp.run_timeout_ms` | int | `120000` | 1000..600000 | — | How long the MCP waits for a command in a session or for output to arrive, in milliseconds. |
| `ai.mcp.transport` | string | `stdio` | - | stdio, listen | How an MCP server is reached: over stdio, or listening on the port the MCP setting names. |
| `ai.palette_key` | string | `ctrl+shift+i` | - | ctrl+shift+i, ctrl+alt+i | The sequence that opens the AI palette. |
| `ai.permission` | string | `ask` | - | ask, auto-nondestructive, auto-all, auto-safe, auto, auto-all-destructive | When an agent has to ask. A host that is not open in the window is asked about at every level. |
| `ai.profile` | string | `default` | - | default, local, vision | Active profile from the AI's own profile file. |
| `ai.redact` | bool | `true` | - | — | Mask keys/passwords before sending. |
| `ai.request_timeout_ms` | int | `120000` | 1000..1800000 | — | How long one request to the model may take, in milliseconds. |
| `ai.retry.base_delay_ms` | int | `250` | 1..60000 | — | The first wait before a failed request is tried again, in milliseconds. |
| `ai.retry.jitter` | float | `0.2` | 0..1 | — | How much the wait between two attempts is randomised. |
| `ai.retry.max_delay_ms` | int | `30000` | 100..600000 | — | The longest wait between two attempts of a failed request, in milliseconds. |

## `bookmarks` — 1 key

| Key | Type | Default | Range | Allowed | Description |
|---|---|---|---|---|---|
| `bookmarks.backup_count` | int | `5` | 1..64 | — | How many rotated versions of the bookmarks file are kept. |

## `cli` — 15 keys

| Key | Type | Default | Range | Allowed | Description |
|---|---|---|---|---|---|
| `cli.completions` | bool | `true` | - | — | Whether the shell completions are generated. |
| `cli.exit_codes` | string | `standard` | - | standard, legacy | Which set of exit codes the CLI returns. |
| `cli.history_limit` | int | `10000` | 0..1000000 | — | How many lines of history the CLI reads. |
| `cli.io_chunk_bytes` | int | `65536` | 4096..1048576 | — | How many bytes the CLI reads and writes at a time. |
| `cli.ipc_dedup_entries` | int | `256` | 0..65536 | — | How many IPC answers are kept for a retry. Applies after restart. |
| `cli.ipc_max_message_bytes` | int | `1048576` | 1024..67108864 | — | The largest IPC frame that is read or written. Applies after restart. |
| `cli.ipc_path` | string | `` | - | — | Where the IPC endpoint is; empty means the default. Applies after restart. |
| `cli.ipc_retries` | int | `1` | 0..10 | — | How many times an IPC call is repeated before it is refused. |
| `cli.ipc_timeout_ms` | int | `2000` | 100..120000 | — | How long a CLI call waits for the window's answer, in milliseconds. |
| `cli.open_spawns` | bool | `true` | - | — | Whether "emt open" starts a window when none runs. |
| `cli.pager` | string | `auto` | - | auto, always, never | Whether long output goes through a pager. |
| `cli.pager_threshold_lines` | int | `200` | 0..100000 | — | Above this it paginates. |
| `cli.resize_poll_ms` | int | `250` | 50..5000 | — | How often the terminal's size is polled on Windows. |
| `cli.ssh_compat` | bool | `true` | - | — | Which flags "emt ssh" passes on, as the OpenSSH client does. |
| `cli.ssh_default` | string | `headless` | - | headless, gui, auto | What "emt ssh" opens: the CLI itself, the window, or by asking. |

## `export` — 3 keys

| Key | Type | Default | Range | Allowed | Description |
|---|---|---|---|---|---|
| `export.default_format` | string | `emuterra` | - | emuterra, json, csv, xlsx, mxtsessions, mremoteng, putty | The format the Export sessions dialog starts on. |
| `export.min_passphrase_len` | int | `8` | 1..1024 | — | The shortest passphrase a native (.emtexport) export accepts. |
| `export.mremoteng_kdf_iterations` | int | `1000` | 1000..50000 | — | PBKDF2 iterations an mRemoteNG export declares and encrypts its passwords with. |

## `general` — 7 keys

| Key | Type | Default | Range | Allowed | Description |
|---|---|---|---|---|---|
| `general.confirm_close_with_sessions` | bool | `true` | - | — | Ask before the window closes while a connection is still open, so a stray click does not drop it. |
| `general.lock_stale_ms` | int | `30000` | 0..86400000 | — | Take over a lock older than this (abandoned after a process crash). Applies after restart. |
| `general.lock_wait_ms` | int | `5000` | 0..600000 | — | How long "config set" waits for another writer before giving up; 0 = immediately. |
| `general.restore_connect` | string | `placeholder` | - | placeholder, connect | Whether a restored host pane connects by itself or waits to be asked. Applies after restart. |
| `general.restore_layout_on_start` | bool | `true` | - | — | Reopen the tabs and panes the window had when it was closed. Applies after restart. |
| `general.single_instance` | string | `reuse` | - | reuse, spawn, error | What a second instance of the program does. Applies after restart. |
| `general.start_tab` | string | `browser` | - | browser, last, empty | The tab the window opens on. Applies after restart. |

## `images` — 9 keys

| Key | Type | Default | Range | Allowed | Description |
|---|---|---|---|---|---|
| `images.actions` | string | `click` | - | click, none | What a click on an inline image does. |
| `images.enabled` | bool | `true` | - | — | Whether images the server sends are drawn inline. |
| `images.max_concurrent` | int | `64` | 1..1024 | — | How many inline images may be drawn at once. |
| `images.max_decode_bytes` | int | `16777216` | 1024..1073741824 | — | The largest image that is decoded, in bytes. Applies to new sessions. |
| `images.max_memory_mb` | int | `256` | 16..8192 | — | The most memory the inline images may take, in megabytes. |
| `images.max_width_cols` | int | `200` | 0..10000 | — | The widest an inline image may be drawn, in columns; 0 means no limit. |
| `images.placeholder` | string | `image` | - | — | The text drawn where an image is refused; it is free text — the empty string draws nothing. |
| `images.protocols` | list | `["kitty", "iterm2"]` | - | — | The order the image protocols are tried in. Applies to new sessions. |
| `images.remote_enabled` | bool | `true` | - | — | Whether the server may send images. |

## `keyboard` — 3 keys

| Key | Type | Default | Range | Allowed | Description |
|---|---|---|---|---|---|
| `keyboard.broadcast_enter_only` | bool | `false` | - | — | Only Enter goes to every pane. |
| `keyboard.chord_timeout_ms` | int | `1000` | 200..5000 | — | How long a pending chord prefix waits for the press that completes it. |
| `keyboard.paste_warning_kb` | int | `1024` | 0..104857600 | — | Warning for a large paste. |

## `log` — 7 keys

| Key | Type | Default | Range | Allowed | Description |
|---|---|---|---|---|---|
| `log.file` | bool | `true` | - | — | Whether the log is written to a file. |
| `log.level` | string | `info` | - | trace, debug, info, warn, error | The lowest level written to the log file. |
| `log.max_binary_mb` | int | `24` | 1..512 | — | The largest the command line's own binary may be, in megabytes. |
| `log.max_files` | int | `5` | 1..100 | — | How many log files are kept before the oldest is removed. |
| `log.max_size_mb` | int | `10` | 1..1024 | — | How large the log file may grow, in megabytes, before it is rotated. |
| `log.profile_events` | bool | `false` | - | — | Whether the log records the latency and the throughput of every transfer. |
| `log.redact_secrets` | bool | `true` | - | — | Released versions always redact secrets. |

## `macro` — 4 keys

| Key | Type | Default | Range | Allowed | Description |
|---|---|---|---|---|---|
| `macro.directory` | string | `` | - | — | The directory the macro files live in; empty = <config>/macros. |
| `macro.max_call_depth` | int | `8` | 1..64 | — | How many calls a macro may nest before the playback refuses it. |
| `macro.record_mouse` | bool | `true` | - | — | Record the mouse gestures as well as the keys. |
| `macro.wait_timeout_ms` | int | `30000` | 100..600000 | — | How long a wait for a text may last when the step names no timeout. |

## `parallel` — 7 keys

| Key | Type | Default | Range | Allowed | Description |
|---|---|---|---|---|---|
| `parallel.collect_stdout` | bool | `true` | - | — | Whether the output of each host is collected. |
| `parallel.confirm_above` | int | `10` | 0..100000 | — | A run over this many hosts needs a second Run; 0 = always confirm. |
| `parallel.default_parallel` | int | `4` | 1..64 | — | How many hosts are run on at the same time by default. |
| `parallel.default_timeout_ms` | int | `30000` | 0..3600000 | — | How long a run may take, in milliseconds; 0 means it may run as long as it needs. |
| `parallel.kill_on_failure` | bool | `false` | - | — | In a parallel run, cancel the commands still running on other hosts as soon as one host fails. |
| `parallel.max_hosts` | int | `500` | 1..100000 | — | The most hosts one selection may hold. |
| `parallel.output_limit_bytes` | int | `1048576` | 0..1073741824 | — | Output limit per host. |

## `secrets` — 3 keys

| Key | Type | Default | Range | Allowed | Description |
|---|---|---|---|---|---|
| `secrets.backend` | string | `auto` | - | auto, keyring, vault | Where the saved passwords go: the OS keyring, the encrypted vault file, or whichever of the two this machine can use. Applies after restart. |
| `secrets.vault.idle_lock_seconds` | int | `900` | 0..86400 | — | How many seconds an unlocked vault may sit unused before it locks itself; 0 never locks it. Applies after restart. |
| `secrets.vault.remember` | bool | `false` | - | — | Remember the vault master password on this computer, sealed for this user; turning it off forgets it. |

## `serial` — 14 keys

| Key | Type | Default | Range | Allowed | Description |
|---|---|---|---|---|---|
| `serial.auto_reconnect` | bool | `true` | - | — | Open the port again by itself after the device disconnects and returns. |
| `serial.baud` | int | `115200` | 50..4000000 | — | The serial port's speed, in bits per second. |
| `serial.data_bits` | int | `8` | 5..8 | — | Number of data bits in each serial character (usually 8). |
| `serial.echo` | bool | `false` | - | — | Show typed characters locally, for devices that do not echo them back. |
| `serial.flow_control` | string | `none` | - | none, rts/cts, xon/xoff | The serial port's flow control. |
| `serial.line_mode` | string | `auto` | - | auto, raw, line | How typed input is sent: "auto" decides by the device, "raw" sends each key, "line" sends a line on Enter. |
| `serial.log_enabled` | bool | `false` | - | — | Whether the serial session is written to a log file. |
| `serial.log_format` | string | `raw` | - | raw, timestamped | "raw" logs the bytes as they arrive; "timestamped" puts the time in front of every line. |
| `serial.log_path` | string | `` | - | — | Empty = <config>/serial-<port>.log. |
| `serial.parity` | string | `none` | - | none, even, odd | Whether the serial port uses odd, even or no parity. |
| `serial.ports` | list | `[]` | - | — | The serial ports to open; empty detects them by itself. |
| `serial.reconnect_delay_ms` | int | `1000` | 100..600000 | — | How long the window waits before it opens the port again, in milliseconds. |
| `serial.scan_usb` | bool | `true` | - | — | Whether the serial ports are looked for on the USB bus. |
| `serial.stop_bits` | int | `1` | 1..2 | — | Number of stop bits that end each serial character (usually 1). |

## `sftp` — 49 keys

| Key | Type | Default | Range | Allowed | Description |
|---|---|---|---|---|---|
| `sftp.columns_page` | string | `name,size,modified,type` | - | — | The columns the Files page's panes show, in order: name, size, modified, type. |
| `sftp.columns_sidebar` | string | `name,size,modified` | - | — | The columns the sidebar browser shows, in order: name, size, modified, permissions, owner, type. |
| `sftp.confirm_transfer` | bool | `true` | - | — | Ask where a download, upload or move goes, with its settings, before it starts. |
| `sftp.copy_key` | string | `f5` | - | — | The sequence that copies the selection to the other pane. — a binding is a sequence: one or two space-separated steps (a step may be written with spaces around its +), a step is ctrl, shift and/or alt and exactly one key (one character, or one of the named keys f1-f12, home, end, delete, backspace, insert, pageup, pagedown, up, down, left, right, tab, backtab, enter, escape, space, plus, minus), and the sequence must hold at least one modifier or a named key |
| `sftp.copy_mode` | string | `prompt` | - | prompt, overwrite, skip, rename, newer, resume | What happens when the destination file exists. "newer" replaces it only when the source is newer; "resume" continues a shorter destination file (a transfer to or from a server). |
| `sftp.copy_path_key` | string | `ctrl+shift+c` | - | — | The sequence that copies the full paths of the selection (the folder when nothing is selected). — a binding is a sequence: one or two space-separated steps (a step may be written with spaces around its +), a step is ctrl, shift and/or alt and exactly one key (one character, or one of the named keys f1-f12, home, end, delete, backspace, insert, pageup, pagedown, up, down, left, right, tab, backtab, enter, escape, space, plus, minus), and the sequence must hold at least one modifier or a named key |
| `sftp.copy_selection_key` | string | `ctrl+c` | - | — | The sequence that puts the selection's paths on the clipboard. — a binding is a sequence: one or two space-separated steps (a step may be written with spaces around its +), a step is ctrl, shift and/or alt and exactly one key (one character, or one of the named keys f1-f12, home, end, delete, backspace, insert, pageup, pagedown, up, down, left, right, tab, backtab, enter, escape, space, plus, minus), and the sequence must hold at least one modifier or a named key |
| `sftp.default_sort` | string | `name` | - | name, size, date, type | The column the remote file list is sorted by. |
| `sftp.delete_key` | string | `delete` | - | — | The sequence that deletes the selection. — a binding is a sequence: one or two space-separated steps (a step may be written with spaces around its +), a step is ctrl, shift and/or alt and exactly one key (one character, or one of the named keys f1-f12, home, end, delete, backspace, insert, pageup, pagedown, up, down, left, right, tab, backtab, enter, escape, space, plus, minus), and the sequence must hold at least one modifier or a named key |
| `sftp.diff_text_max_kb` | int | `1024` | 1..65536 | — | The largest file compared as text (the text diff). |
| `sftp.double_click_action` | string | `preview` | - | preview, download, ask | What a double click on a remote file does. |
| `sftp.download_dir` | string | `` | - | — | Where a download lands (empty asks). |
| `sftp.download_key` | string | `ctrl+d` | - | — | The sequence that downloads the selection. — a binding is a sequence: one or two space-separated steps (a step may be written with spaces around its +), a step is ctrl, shift and/or alt and exactly one key (one character, or one of the named keys f1-f12, home, end, delete, backspace, insert, pageup, pagedown, up, down, left, right, tab, backtab, enter, escape, space, plus, minus), and the sequence must hold at least one modifier or a named key |
| `sftp.edit_poll_ms` | int | `1000` | 200..60000 | — | How often the edited file is looked at, in milliseconds. |
| `sftp.editor` | string | `` | - | — | The program that edits a remote file (empty uses the system's own opener). |
| `sftp.filter_key` | string | `ctrl+f` | - | — | The sequence that filters the list by name. — a binding is a sequence: one or two space-separated steps (a step may be written with spaces around its +), a step is ctrl, shift and/or alt and exactly one key (one character, or one of the named keys f1-f12, home, end, delete, backspace, insert, pageup, pagedown, up, down, left, right, tab, backtab, enter, escape, space, plus, minus), and the sequence must hold at least one modifier or a named key |
| `sftp.follow_symlinks` | bool | `false` | - | — | Open the target of a symbolic link instead of the link itself when browsing and transferring. |
| `sftp.follow_terminal_cwd` | bool | `true` | - | — | Follow the working directory the terminal reports. |
| `sftp.hidden_files` | bool | `true` | - | — | List files whose names start with a dot in the file panel. |
| `sftp.hidden_key` | string | `ctrl+h` | - | — | The sequence that shows or hides the hidden entries. — a binding is a sequence: one or two space-separated steps (a step may be written with spaces around its +), a step is ctrl, shift and/or alt and exactly one key (one character, or one of the named keys f1-f12, home, end, delete, backspace, insert, pageup, pagedown, up, down, left, right, tab, backtab, enter, escape, space, plus, minus), and the sequence must hold at least one modifier or a named key |
| `sftp.invert_key` | string | `ctrl+i` | - | — | The sequence that selects everything that is not selected; it may not be the AI palette's chord, which is global and overlaps this context. — a binding is a sequence: one or two space-separated steps (a step may be written with spaces around its +), a step is ctrl, shift and/or alt and exactly one key (one character, or one of the named keys f1-f12, home, end, delete, backspace, insert, pageup, pagedown, up, down, left, right, tab, backtab, enter, escape, space, plus, minus), and the sequence must hold at least one modifier or a named key |
| `sftp.local_start_dir` | string | `~` | - | — | Starting directory on the left. |
| `sftp.mode` | string | `auto` | - | auto, sftp, scp | How the remote side is reached: SFTP, SCP, or SFTP with an SCP fallback. |
| `sftp.move_key` | string | `f6` | - | — | The sequence that moves the selection to the other pane. — a binding is a sequence: one or two space-separated steps (a step may be written with spaces around its +), a step is ctrl, shift and/or alt and exactly one key (one character, or one of the named keys f1-f12, home, end, delete, backspace, insert, pageup, pagedown, up, down, left, right, tab, backtab, enter, escape, space, plus, minus), and the sequence must hold at least one modifier or a named key |
| `sftp.new_file_key` | string | `shift+f4` | - | — | The sequence that makes a new empty file in the current folder. — a binding is a sequence: one or two space-separated steps (a step may be written with spaces around its +), a step is ctrl, shift and/or alt and exactly one key (one character, or one of the named keys f1-f12, home, end, delete, backspace, insert, pageup, pagedown, up, down, left, right, tab, backtab, enter, escape, space, plus, minus), and the sequence must hold at least one modifier or a named key |
| `sftp.new_folder_key` | string | `ctrl+shift+n` | - | — | The sequence that makes a new folder. — a binding is a sequence: one or two space-separated steps (a step may be written with spaces around its +), a step is ctrl, shift and/or alt and exactly one key (one character, or one of the named keys f1-f12, home, end, delete, backspace, insert, pageup, pagedown, up, down, left, right, tab, backtab, enter, escape, space, plus, minus), and the sequence must hold at least one modifier or a named key |
| `sftp.page_delete_key` | string | `f8` | - | — | The sequence that deletes the selection in the Files page's focused pane (Commander). — a binding is a sequence: one or two space-separated steps (a step may be written with spaces around its +), a step is ctrl, shift and/or alt and exactly one key (one character, or one of the named keys f1-f12, home, end, delete, backspace, insert, pageup, pagedown, up, down, left, right, tab, backtab, enter, escape, space, plus, minus), and the sequence must hold at least one modifier or a named key |
| `sftp.page_new_folder_key` | string | `f7` | - | — | The sequence that makes a new folder in the Files page's focused pane (Commander). — a binding is a sequence: one or two space-separated steps (a step may be written with spaces around its +), a step is ctrl, shift and/or alt and exactly one key (one character, or one of the named keys f1-f12, home, end, delete, backspace, insert, pageup, pagedown, up, down, left, right, tab, backtab, enter, escape, space, plus, minus), and the sequence must hold at least one modifier or a named key |
| `sftp.parent_key` | string | `backspace` | - | — | The sequence that goes to the parent directory. — a binding is a sequence: one or two space-separated steps (a step may be written with spaces around its +), a step is ctrl, shift and/or alt and exactly one key (one character, or one of the named keys f1-f12, home, end, delete, backspace, insert, pageup, pagedown, up, down, left, right, tab, backtab, enter, escape, space, plus, minus), and the sequence must hold at least one modifier or a named key |
| `sftp.paste_key` | string | `ctrl+v` | - | — | The sequence that puts the clipboard's paths into the pane. — a binding is a sequence: one or two space-separated steps (a step may be written with spaces around its +), a step is ctrl, shift and/or alt and exactly one key (one character, or one of the named keys f1-f12, home, end, delete, backspace, insert, pageup, pagedown, up, down, left, right, tab, backtab, enter, escape, space, plus, minus), and the sequence must hold at least one modifier or a named key |
| `sftp.path_history` | int | `10` | 0..100 | — | How many visited folders the path box remembers per host (0 = none). |
| `sftp.path_key` | string | `ctrl+l` | - | — | The sequence that edits the full path. — a binding is a sequence: one or two space-separated steps (a step may be written with spaces around its +), a step is ctrl, shift and/or alt and exactly one key (one character, or one of the named keys f1-f12, home, end, delete, backspace, insert, pageup, pagedown, up, down, left, right, tab, backtab, enter, escape, space, plus, minus), and the sequence must hold at least one modifier or a named key |
| `sftp.path_menu_key` | string | `alt+down` | - | — | The sequence that opens the drop-down of the path box. — a binding is a sequence: one or two space-separated steps (a step may be written with spaces around its +), a step is ctrl, shift and/or alt and exactly one key (one character, or one of the named keys f1-f12, home, end, delete, backspace, insert, pageup, pagedown, up, down, left, right, tab, backtab, enter, escape, space, plus, minus), and the sequence must hold at least one modifier or a named key |
| `sftp.path_to_terminal_key` | string | `ctrl+enter` | - | — | The sequence that types the quoted paths of the selection at the terminal prompt, without Enter. — a binding is a sequence: one or two space-separated steps (a step may be written with spaces around its +), a step is ctrl, shift and/or alt and exactly one key (one character, or one of the named keys f1-f12, home, end, delete, backspace, insert, pageup, pagedown, up, down, left, right, tab, backtab, enter, escape, space, plus, minus), and the sequence must hold at least one modifier or a named key |
| `sftp.preserve_attributes` | bool | `false` | - | — | Keep permissions and times. |
| `sftp.refresh_key` | string | `ctrl+r` | - | — | The sequence that asks the server for the listing again. — a binding is a sequence: one or two space-separated steps (a step may be written with spaces around its +), a step is ctrl, shift and/or alt and exactly one key (one character, or one of the named keys f1-f12, home, end, delete, backspace, insert, pageup, pagedown, up, down, left, right, tab, backtab, enter, escape, space, plus, minus), and the sequence must hold at least one modifier or a named key |
| `sftp.remote_start_dir` | string | `cwd` | - | cwd, home, / | The directory an SFTP session starts in. |
| `sftp.rename_key` | string | `f2` | - | — | The sequence that renames the entry under the cursor. — a binding is a sequence: one or two space-separated steps (a step may be written with spaces around its +), a step is ctrl, shift and/or alt and exactly one key (one character, or one of the named keys f1-f12, home, end, delete, backspace, insert, pageup, pagedown, up, down, left, right, tab, backtab, enter, escape, space, plus, minus), and the sequence must hold at least one modifier or a named key |
| `sftp.select_all_key` | string | `ctrl+a` | - | — | The sequence that selects every row. — a binding is a sequence: one or two space-separated steps (a step may be written with spaces around its +), a step is ctrl, shift and/or alt and exactly one key (one character, or one of the named keys f1-f12, home, end, delete, backspace, insert, pageup, pagedown, up, down, left, right, tab, backtab, enter, escape, space, plus, minus), and the sequence must hold at least one modifier or a named key |
| `sftp.select_next_key` | string | `insert` | - | — | The sequence that selects the entry under the cursor and moves down. — a binding is a sequence: one or two space-separated steps (a step may be written with spaces around its +), a step is ctrl, shift and/or alt and exactly one key (one character, or one of the named keys f1-f12, home, end, delete, backspace, insert, pageup, pagedown, up, down, left, right, tab, backtab, enter, escape, space, plus, minus), and the sequence must hold at least one modifier or a named key |
| `sftp.show_owner` | bool | `true` | - | — | Whether the owner of a remote file is shown as its id and its name. |
| `sftp.sort_key` | string | `ctrl+f4` | - | — | The sequence that sorts the listing by the next column and direction. — a binding is a sequence: one or two space-separated steps (a step may be written with spaces around its +), a step is ctrl, shift and/or alt and exactly one key (one character, or one of the named keys f1-f12, home, end, delete, backspace, insert, pageup, pagedown, up, down, left, right, tab, backtab, enter, escape, space, plus, minus), and the sequence must hold at least one modifier or a named key |
| `sftp.sudo_server_paths` | string | `/usr/lib/openssh/sftp-server,/usr/libexec/openssh/sftp-server,/usr/lib/ssh/sftp-server,/usr/libexec/sftp-server` | - | — | The sftp-server programs tried for sudo, in order, comma separated. |
| `sftp.sync_key` | string | `f9` | - | — | The sequence that syncs the pane with the other one. — a binding is a sequence: one or two space-separated steps (a step may be written with spaces around its +), a step is ctrl, shift and/or alt and exactly one key (one character, or one of the named keys f1-f12, home, end, delete, backspace, insert, pageup, pagedown, up, down, left, right, tab, backtab, enter, escape, space, plus, minus), and the sequence must hold at least one modifier or a named key |
| `sftp.transfer_background` | bool | `true` | - | — | Run a confirmed transfer in the queue in the background, and keep working meanwhile. |
| `sftp.transfer_mode` | string | `binary` | - | binary, ascii | "binary" copies bytes unchanged; "ascii" converts line endings in transit. |
| `sftp.upload_key` | string | `ctrl+u` | - | — | The sequence that uploads files into the current folder. — a binding is a sequence: one or two space-separated steps (a step may be written with spaces around its +), a step is ctrl, shift and/or alt and exactly one key (one character, or one of the named keys f1-f12, home, end, delete, backspace, insert, pageup, pagedown, up, down, left, right, tab, backtab, enter, escape, space, plus, minus), and the sequence must hold at least one modifier or a named key |
| `sftp.use_sudo` | bool | `false` | - | — | Run the browser's SFTP channel through sudo on every host that has no switch of its own. |
| `sftp.view_mode` | string | `details` | - | details, list, large-icons | How the remote file list is drawn. |

## `ssh` — 36 keys

| Key | Type | Default | Range | Allowed | Description |
|---|---|---|---|---|---|
| `ssh.accept_and_log_hosts` | string | `` | - | — | The hosts, by exact name, for which accept-and-log is allowed; every other host asks. |
| `ssh.allow_legacy_algorithms_per_host` | bool | `true` | - | — | Whether a host may use SHA-1, set for that host alone. |
| `ssh.auto_reconnect` | bool | `false` | - | — | Reconnect a dropped session on its own, keeping its tab open. |
| `ssh.channel_window_size` | int | `2097152` | 65536..67108864 | — | The window size the channel asks for, as RFC 4254 says. |
| `ssh.compression` | bool | `false` | - | — | Whether the session is compressed with zlib. |
| `ssh.connect_timeout_ms` | int | `15000` | 100..600000 | — | Connection-establishment timeout. |
| `ssh.connection_attempts` | int | `1` | 1..20 | — | How many times a connection is tried before it is reported as failed. |
| `ssh.control_master` | bool | `false` | - | — | Reuse one authenticated connection for matching terminal sessions, SFTP, and tunnels in this window. |
| `ssh.forward_agent` | string | `ask` | - | no, ask, yes | Whether the agent is forwarded to a remote host. |
| `ssh.host_key_changed` | string | `ask` | - | ask, accept-and-log | What to do when a host's key changed. |
| `ssh.io_chunk_bytes` | int | `65536` | 4096..1048576 | — | How many bytes are read from and written to the socket at a time. |
| `ssh.jump_max_depth` | int | `5` | 1..16 | — | How many jump hosts a "ProxyJump" chain may have (a deeper chain is refused before the first connect). |
| `ssh.kbdint.max_exchanges` | int | `10` | 1..50 | — | Hard limit (GHSA-g9g7-5cgw-6v28). |
| `ssh.kbdint.max_prompt_len` | int | `1024` | 1..65536 | — | The longest text a keyboard-interactive prompt may carry. |
| `ssh.kbdint.max_prompts` | int | `8` | 1..50 | — | The most question rounds a server may ask during keyboard-interactive login before the attempt is given up. |
| `ssh.kbdint.reuse_saved_password` | bool | `true` | - | — | Use the saved password for kbdint. |
| `ssh.kbdint.total_timeout_s` | int | `120` | 5..3600 | — | How long a keyboard-interactive exchange may take before the connect gives up. |
| `ssh.keepalive_interval_secs` | int | `30` | 0..3600 | — | How often the session is kept alive, in seconds; 0 turns it off. |
| `ssh.keepalive_retries` | int | `3` | 0..100 | — | How many unanswered keepalives are sent before the session is dropped. |
| `ssh.key_scope` | string | `group` | - | group, host | Group = the hosts directly in one sidebar folder share one key; host = a key per host. |
| `ssh.keygen_type` | string | `ed25519` | - | ed25519, rsa-4096, ecdsa-p256 | The kind of key a rotation generates. |
| `ssh.legacy_algorithms` | string | `auto` | - | auto, off, always | Whether the weak legacy algorithms are offered to the server. |
| `ssh.max_auth_attempts` | int | `3` | 1..10 | — | How many times the authentication is tried before the session is dropped. |
| `ssh.offer_save_typed` | bool | `true` | - | — | Offer to save an interactive SSH command typed in a local terminal as a session. |
| `ssh.password_cache_idle_s` | int | `900` | 0..1800 | — | How long a remembered password stays in this session's memory without being used (0 = for ever). |
| `ssh.password_policy` | string | `always` | - | always, ask, never | The default rule for password login on hosts without a choice of their own: "always" offers it, "ask" asks first, "never" skips it. |
| `ssh.reconnect_base_ms` | int | `500` | 50..60000 | — | The first wait before a dropped session is tried again, in milliseconds. |
| `ssh.reconnect_max_ms` | int | `8000` | 500..600000 | — | The longest wait between two attempts to reconnect, in milliseconds. |
| `ssh.remote_keys_backups` | int | `5` | 1..100 | — | How many backups of an authorized_keys file Emuterra keeps on the server after an edit (only its own backups are ever removed). |
| `ssh.remote_keys_max_accounts` | int | `500` | 1..10000 | — | How many accounts of a server the server-keys view lists when you are connected as root (the rest is counted, not shown). |
| `ssh.remote_keys_parallel` | int | `4` | 1..32 | — | How many hosts of a folder the server-keys preview reads at the same time. |
| `ssh.save_passwords` | bool | `true` | - | — | MAIN switch: asks the first time, not after that. |
| `ssh.sftp_subsystem` | bool | `true` | - | — | Whether the SFTP subsystem is asked for; false falls back to running sftp. |
| `ssh.store_known_hosts` | bool | `true` | - | — | Whether a host key that is not known yet is written to the known-hosts file. |
| `ssh.typed_ssh_never_hosts` | list | `[]` | - | — | Hosts for which the typed SSH save offer was declined permanently. |
| `ssh.x11_forwarding` | bool | `false` | - | — | Whether the X11 display is forwarded to the remote host. |

**`ssh.host_key_changed`** — **The risk.** A host whose key **changed** is the one case in SSH that can be an attack: somebody between you and the host may be the one answering. The default (`ask`) shows both fingerprints and waits for you. `accept-and-log` applies only to the hosts named in `ssh.accept_and_log_hosts`: it connects without trusting the new key (nothing is written to `known_hosts`), sends no password or keyboard-interactive answer to it (only a public key is tried), and writes the host, the old and the new fingerprint and the time to `<config>/logs/host-key-audit.jsonl` — **nothing is shown**. Use it only when you know why the key changed (a rebuilt host, a moved one). A replacement you confirm yourself keeps the old `known_hosts` line as a dated comment.

## `telemetry` — 2 keys

| Key | Type | Default | Range | Allowed | Description |
|---|---|---|---|---|---|
| `telemetry.crash_reports` | string | `off` | - | off, ask | The crash reporter: write the crash file locally and send nothing, or show every report before anything would leave the machine. Applies after restart. |
| `telemetry.enabled` | bool | `false` | - | — | Nothing is sent; the About panel states the position. |

## `terminal` — 120 keys

| Key | Type | Default | Range | Allowed | Description |
|---|---|---|---|---|---|
| `terminal.alt_scroll` | bool | `true` | - | — | A wheel over the alternate screen sends the cursor keys when the program did not ask for the mouse (xterm's mode 1007). |
| `terminal.atlas_dim` | float | `2048` | 256..8192 | — | Glyph atlas edge in pixels; the texture is dim² R8. |
| `terminal.background` | string | `` | - | — | Background; empty = the palette's own background colour. — a colour is a hex value: "#rgb" or "#rrggbb", or empty for the colour it inherits |
| `terminal.bell` | string | `visual` | - | off, visual, sound, both | What happens when the terminal bell rings. |
| `terminal.bold_is_bright` | bool | `true` | - | — | SGR 1 on a colour 0-7 uses the bright column of the palette. |
| `terminal.bold_offset_px` | float | `0.6` | 0..4 | — | How far a bold glyph is drawn a second time to the right, in physical px; 0 disables synthetic bold. |
| `terminal.bracketed_paste` | bool | `true` | - | — | Whether a paste is announced with the bracketed-paste markers. |
| `terminal.broadcast_key` | string | `ctrl+shift+b` | - | — | The sequence that toggles input broadcast. MultiExec also sends terminal keys, including Ctrl+C, to every selected tile. — a binding is a sequence: one or two space-separated steps (a step may be written with spaces around its +), a step is ctrl, shift and/or alt and exactly one key (one character, or one of the named keys f1-f12, home, end, delete, backspace, insert, pageup, pagedown, up, down, left, right, tab, backtab, enter, escape, space, plus, minus), and the sequence must hold at least one modifier or a named key |
| `terminal.cell_aspect_ratio` | float | `1.0` | 0.3..4 | — | Cell width/height ratio; a multiplier on the face's own advance, so 1.0 leaves no space between two glyphs. |
| `terminal.clear_scrollback_key` | string | `ctrl+shift+l` | - | — | The sequence that clears the scrollback; the screen stays. — a binding is a sequence: one or two space-separated steps (a step may be written with spaces around its +), a step is ctrl, shift and/or alt and exactly one key (one character, or one of the named keys f1-f12, home, end, delete, backspace, insert, pageup, pagedown, up, down, left, right, tab, backtab, enter, escape, space, plus, minus), and the sequence must hold at least one modifier or a named key |
| `terminal.clipboard_clear_s` | int | `60` | 1..600 | — | How long a password copied from the host panel stays on the clipboard before it is cleared. |
| `terminal.clipboard_timeout_ms` | int | `500` | 10..60000 | — | How long a clipboard read waits for the program that owns it before giving up, in milliseconds. |
| `terminal.close_tab_key` | string | `ctrl+shift+w` | - | — | The sequence that closes the active tab (and the window when it was the last one); "ctrl+w" is readline's backward-kill-word, so it is not the default. — a binding is a sequence: one or two space-separated steps (a step may be written with spaces around its +), a step is ctrl, shift and/or alt and exactly one key (one character, or one of the named keys f1-f12, home, end, delete, backspace, insert, pageup, pagedown, up, down, left, right, tab, backtab, enter, escape, space, plus, minus), and the sequence must hold at least one modifier or a named key |
| `terminal.copy_key` | string | `ctrl+shift+c` | - | — | The sequence that copies the selection to the clipboard. — a binding is a sequence: one or two space-separated steps (a step may be written with spaces around its +), a step is ctrl, shift and/or alt and exactly one key (one character, or one of the named keys f1-f12, home, end, delete, backspace, insert, pageup, pagedown, up, down, left, right, tab, backtab, enter, escape, space, plus, minus), and the sequence must hold at least one modifier or a named key |
| `terminal.copy_max_bytes` | int | `10485760` | 0..1073741824 | — | How much is copied without asking. |
| `terminal.copy_mode_key` | string | `ctrl+shift+space` | - | — | The sequence that enters copy mode. — a binding is a sequence: one or two space-separated steps (a step may be written with spaces around its +), a step is ctrl, shift and/or alt and exactly one key (one character, or one of the named keys f1-f12, home, end, delete, backspace, insert, pageup, pagedown, up, down, left, right, tab, backtab, enter, escape, space, plus, minus), and the sequence must hold at least one modifier or a named key |
| `terminal.copy_mode_keys` | bool | `true` | - | — | Whether the window's copy mode (vi's keys over the scrollback) is available. |
| `terminal.copy_on_select` | bool | `true` | - | — | Copy as soon as the selection changes. |
| `terminal.cursor_blink` | bool | `true` | - | — | Make the cursor blink; turn it off for a steady cursor. |
| `terminal.cursor_blink_ms` | int | `530` | 50..5000 | — | How long the cursor is visible before it blinks, in milliseconds. |
| `terminal.cursor_color` | string | `` | - | — | Cursor colour; empty = the palette's own cursor colour. — a colour is a hex value: "#rgb" or "#rrggbb", or empty for the colour it inherits |
| `terminal.cursor_style` | string | `block` | - | block, bar, underline, hollow | The shape of the caret. |
| `terminal.cwd_tracking` | bool | `true` | - | — | Track the working directory a program reports (OSC 7); the quiet status line does not display the path. Applies to new sessions. |
| `terminal.decor_thickness_px` | float | `1.0` | 1..6 | — | How thick a drawn rule (underline, strike, overline) is, in physical px. |
| `terminal.default_shell` | string | `` | - | — | The program a local terminal runs; empty uses $SHELL or COMSPEC. |
| `terminal.detach_pane_key` | string | `ctrl+shift+d` | - | — | The sequence that moves the focused pane into a new window of this process, with its session running. — a binding is a sequence: one or two space-separated steps (a step may be written with spaces around its +), a step is ctrl, shift and/or alt and exactly one key (one character, or one of the named keys f1-f12, home, end, delete, backspace, insert, pageup, pagedown, up, down, left, right, tab, backtab, enter, escape, space, plus, minus), and the sequence must hold at least one modifier or a named key |
| `terminal.dim_bold` | bool | `true` | - | — | How a dimmed bold character is drawn. |
| `terminal.double_click_word_chars` | string | `/.-_:=@` | - | — | Characters that are part of a word (a double click selects them with it). |
| `terminal.drop_action` | string | `path` | - | path, upload | What dropping a file on the terminal does: write its path, or upload it. |
| `terminal.fallback_advance_em` | float | `0.6` | 0.3..1 | — | How wide a character is, as a fraction of the font size, when the face has no "0" to measure; the value is written to the log when it is used. |
| `terminal.focus_reporting` | bool | `true` | - | — | Report the window's focus gained and lost to a program that asked for it (xterm's mode 1004). |
| `terminal.font_fallback` | string | `` | - | — | Comma-separated families drawn from, after the bundled JetBrains Mono, for a character the terminal font lacks (tick marks, braille); empty = the platform list; read the first time one is missing. |
| `terminal.font_family` | string | `Consolas` | - | — | Font family; empty = the bundled JetBrains Mono; a proportional face is refused. |
| `terminal.font_ligatures` | bool | `false` | - | — | Join character pairs such as "->" and "==" into one symbol when the font supports it. |
| `terminal.font_size` | float | `9.75` | 4..96 | — | The terminal's font size, in points. |
| `terminal.font_zoom_step` | float | `1.1` | 1.01..4 | — | The factor one Ctrl+wheel notch multiplies the font or the interface by; Out divides by it, so the same factor serves both directions and they cannot disagree. |
| `terminal.foreground` | string | `` | - | — | Main text; empty = the palette's own text colour. — a colour is a hex value: "#rgb" or "#rrggbb", or empty for the colour it inherits |
| `terminal.grapheme_clustering` | bool | `true` | - | — | The terminal does grapheme cluster processing (mode 2027) and says so when a program asks. Applies to new sessions. |
| `terminal.hyperlink_table_max` | int | `4096` | 16..1048576 | — | How many links the session keeps at once; the oldest goes when the table is full. Applies to new sessions. |
| `terminal.hyperlinks` | bool | `true` | - | — | Follow the links a program opens (OSC 8); false reads the sequence and ignores it. Applies to new sessions. |
| `terminal.italic_slant` | float | `0.18` | 0..0.6 | — | How far a cell's top is sheared sideways, in cells; 0 disables the slant. |
| `terminal.line_height` | float | `1.13` | 0.8..3 | — | The height of a row, as a multiple of the font's size. |
| `terminal.mark_prompt_key` | string | `ctrl+shift+m` | - | — | The sequence that marks the cursor's line as a prompt, and sends nothing. — a binding is a sequence: one or two space-separated steps (a step may be written with spaces around its +), a step is ctrl, shift and/or alt and exactly one key (one character, or one of the named keys f1-f12, home, end, delete, backspace, insert, pageup, pagedown, up, down, left, right, tab, backtab, enter, escape, space, plus, minus), and the sequence must hold at least one modifier or a named key |
| `terminal.max_font_size` | float | `48.0` | 4..96 | — | The largest font Ctrl+wheel may reach. |
| `terminal.max_fps` | int | `60` | 10..240 | — | The highest frame rate the terminal is redrawn at. |
| `terminal.max_sequence_len` | int | `4096` | 256..1048576 | — | Anti-DoS limit for ESC/DCS. Applies to new sessions. |
| `terminal.middle_click` | string | `paste` | - | paste, copy, none | Alt+middle ALWAYS copies, whatever this says. |
| `terminal.min_font_size` | float | `8.0` | 4..96 | — | The smallest font Ctrl+wheel may reach, in the same unit as the terminal's font size. |
| `terminal.mouse_bypass_modifier` | string | `shift` | - | shift, alt, none | The modifier key that gives the pointer back to the window while a program is asking for mouse reports; "none" means the program keeps the mouse and the window's own handling (the selection, the context menu) cannot be reached. |
| `terminal.mouse_motion_max_hz` | int | `120` | 1..1000 | — | How many motion reports per second a program asking for every motion may receive; the reports are also de-duplicated to the cell (to the pixel in the 1016 encoding), because an unthrottled 1003 stream saturates the channel. |
| `terminal.mouse_reporting` | bool | `true` | - | — | Send 1006 events to the server. |
| `terminal.new_tab_key` | string | `ctrl+shift+t` | - | — | The sequence that opens a new tab, as the + button does. — a binding is a sequence: one or two space-separated steps (a step may be written with spaces around its +), a step is ctrl, shift and/or alt and exactly one key (one character, or one of the named keys f1-f12, home, end, delete, backspace, insert, pageup, pagedown, up, down, left, right, tab, backtab, enter, escape, space, plus, minus), and the sequence must hold at least one modifier or a named key |
| `terminal.new_window_key` | string | `ctrl+shift+n` | - | — | The sequence that opens a new window of this process with a fresh local shell. — a binding is a sequence: one or two space-separated steps (a step may be written with spaces around its +), a step is ctrl, shift and/or alt and exactly one key (one character, or one of the named keys f1-f12, home, end, delete, backspace, insert, pageup, pagedown, up, down, left, right, tab, backtab, enter, escape, space, plus, minus), and the sequence must hold at least one modifier or a named key |
| `terminal.next_pane_key` | string | `ctrl+alt+right` | - | — | The sequence that moves the focus to the next pane of the tab, in reading order. — a binding is a sequence: one or two space-separated steps (a step may be written with spaces around its +), a step is ctrl, shift and/or alt and exactly one key (one character, or one of the named keys f1-f12, home, end, delete, backspace, insert, pageup, pagedown, up, down, left, right, tab, backtab, enter, escape, space, plus, minus), and the sequence must hold at least one modifier or a named key |
| `terminal.next_prompt_key` | string | `alt+down` | - | — | The sequence that moves the view to the next prompt. — a binding is a sequence: one or two space-separated steps (a step may be written with spaces around its +), a step is ctrl, shift and/or alt and exactly one key (one character, or one of the named keys f1-f12, home, end, delete, backspace, insert, pageup, pagedown, up, down, left, right, tab, backtab, enter, escape, space, plus, minus), and the sequence must hold at least one modifier or a named key |
| `terminal.next_tab_key` | string | `ctrl+tab` | - | — | The sequence that moves to the next tab, wrapping round. — a binding is a sequence: one or two space-separated steps (a step may be written with spaces around its +), a step is ctrl, shift and/or alt and exactly one key (one character, or one of the named keys f1-f12, home, end, delete, backspace, insert, pageup, pagedown, up, down, left, right, tab, backtab, enter, escape, space, plus, minus), and the sequence must hold at least one modifier or a named key |
| `terminal.osc52_allow_read` | bool | `false` | - | — | Let the server read the clipboard (OSC 52); false refuses every read. |
| `terminal.osc52_max_bytes` | int | `102400` | 0..10485760 | — | Clipboard limit via OSC 52. |
| `terminal.osc52_require_confirm` | bool | `true` | - | — | Ask before importing from the server. |
| `terminal.osc_colors` | string | `set` | - | off, query, set | What a program may do with the palette: set it, only answer questions about it, or nothing at all. |
| `terminal.padding_px` | int | `6` | 0..64 | — | The margin around the grid, on all four sides; the first character stops touching the tab bar. |
| `terminal.palette` | string | `classic-dark` | - | — | classic-dark — The terminal's sixteen ANSI colours, its text, background and cursor; drawn from the window's own theme table. |
| `terminal.paste_checks` | list | `["homograph", "pipe_to_shell", "invisible", "redirect_profile", "unpack_root", "newline"]` | - | — | Which paste checks are made before a risky paste is confirmed. |
| `terminal.paste_confirm_risky` | bool | `true` | - | — | Ask before a paste the analyser found something in. |
| `terminal.paste_default_button` | string | `cancel` | - | cancel, paste | Which button Enter presses in the paste question: Cancel or Paste. |
| `terminal.paste_key` | string | `ctrl+shift+v` | - | — | The sequence that pastes the clipboard into the active terminal. — a binding is a sequence: one or two space-separated steps (a step may be written with spaces around its +), a step is ctrl, shift and/or alt and exactly one key (one character, or one of the named keys f1-f12, home, end, delete, backspace, insert, pageup, pagedown, up, down, left, right, tab, backtab, enter, escape, space, plus, minus), and the sequence must hold at least one modifier or a named key |
| `terminal.prev_pane_key` | string | `ctrl+alt+left` | - | — | The sequence that moves the focus to the previous pane of the tab, in reading order. — a binding is a sequence: one or two space-separated steps (a step may be written with spaces around its +), a step is ctrl, shift and/or alt and exactly one key (one character, or one of the named keys f1-f12, home, end, delete, backspace, insert, pageup, pagedown, up, down, left, right, tab, backtab, enter, escape, space, plus, minus), and the sequence must hold at least one modifier or a named key |
| `terminal.prev_prompt_key` | string | `alt+up` | - | — | The sequence that moves the view to the previous prompt. — a binding is a sequence: one or two space-separated steps (a step may be written with spaces around its +), a step is ctrl, shift and/or alt and exactly one key (one character, or one of the named keys f1-f12, home, end, delete, backspace, insert, pageup, pagedown, up, down, left, right, tab, backtab, enter, escape, space, plus, minus), and the sequence must hold at least one modifier or a named key |
| `terminal.prev_tab_key` | string | `ctrl+shift+tab` | - | — | The sequence that moves to the previous tab, wrapping round. — a binding is a sequence: one or two space-separated steps (a step may be written with spaces around its +), a step is ctrl, shift and/or alt and exactly one key (one character, or one of the named keys f1-f12, home, end, delete, backspace, insert, pageup, pagedown, up, down, left, right, tab, backtab, enter, escape, space, plus, minus), and the sequence must hold at least one modifier or a named key |
| `terminal.px_per_pt` | float | `1.3333333` | 0.5..8 | — | Device pixels per point (96/72 at 100% scale). |
| `terminal.quit_key` | string | `ctrl+q` | - | — | The sequence that closes the window; Ctrl+C stays the program's interrupt. — a binding is a sequence: one or two space-separated steps (a step may be written with spaces around its +), a step is ctrl, shift and/or alt and exactly one key (one character, or one of the named keys f1-f12, home, end, delete, backspace, insert, pageup, pagedown, up, down, left, right, tab, backtab, enter, escape, space, plus, minus), and the sequence must hold at least one modifier or a named key |
| `terminal.reflow` | bool | `true` | - | — | Whether the text is laid out again when the window changes size. Applies to new sessions. |
| `terminal.reflow_budget_ms` | int | `8` | 0..200 | — | How much reflow per frame. Applies to new sessions. |
| `terminal.rerun_key` | string | `f3` | - | — | The sequence that puts the last command back on the line, without running it. — a binding is a sequence: one or two space-separated steps (a step may be written with spaces around its +), a step is ctrl, shift and/or alt and exactly one key (one character, or one of the named keys f1-f12, home, end, delete, backspace, insert, pageup, pagedown, up, down, left, right, tab, backtab, enter, escape, space, plus, minus), and the sequence must hold at least one modifier or a named key |
| `terminal.right_click_action` | string | `paste` | - | paste, menu, none | Ctrl+right always opens the menu and Shift+right always pastes, whatever this says. |
| `terminal.scroll_on_keystroke` | bool | `true` | - | — | A keystroke that reaches the shell returns the view to the bottom. |
| `terminal.scroll_on_output` | bool | `false` | - | — | Autoscroll only if the user is at the bottom. |
| `terminal.scrollback_block_lines` | int | `256` | 16..4096 | — | How many lines one compressed scrollback block holds. Applies to new sessions. |
| `terminal.scrollback_hot_lines` | int | `2000` | 1000..1000000 | — | How many of the newest scrollback lines stay as plain rows. Applies to new sessions. |
| `terminal.scrollback_lines` | int | `50000` | 0..5000000 | — | How many lines of scrollback are kept in memory; 0 means as many as fit. Applies to new sessions. |
| `terminal.scrollback_spill_dir` | string | `` | - | — | Where the scrollback file goes; empty = the state directory. Applies to new sessions. |
| `terminal.scrollback_spill_lines` | int | `200000` | 0..50000000 | — | Above this it goes to disk. Applies to new sessions. |
| `terminal.scrollbar` | string | `auto` | - | auto, always, never | When the terminal's scrollbar is drawn. |
| `terminal.scrollbar_fade_ms` | int | `1200` | 0..10000 | — | How long the scrollbar stays after a scroll when the scrollbar setting is "auto"; 0 = never show it at the bottom. |
| `terminal.search_current` | string | `#ffd166` | - | — | Currently found search position. — a colour is a hex value: "#rgb" or "#rrggbb", or empty for the colour it inherits |
| `terminal.search_match` | string | `#b38f00` | - | — | How the other matches of a search are shown. — a colour is a hex value: "#rgb" or "#rrggbb", or empty for the colour it inherits |
| `terminal.select_all_key` | string | `ctrl+shift+a` | - | — | The sequence that selects the whole history and the whole screen. — a binding is a sequence: one or two space-separated steps (a step may be written with spaces around its +), a step is ctrl, shift and/or alt and exactly one key (one character, or one of the named keys f1-f12, home, end, delete, backspace, insert, pageup, pagedown, up, down, left, right, tab, backtab, enter, escape, space, plus, minus), and the sequence must hold at least one modifier or a named key |
| `terminal.select_to_line_end_key` | string | `ctrl+shift+end` | - | — | The sequence that selects from the cursor to the end of its line. — a binding is a sequence: one or two space-separated steps (a step may be written with spaces around its +), a step is ctrl, shift and/or alt and exactly one key (one character, or one of the named keys f1-f12, home, end, delete, backspace, insert, pageup, pagedown, up, down, left, right, tab, backtab, enter, escape, space, plus, minus), and the sequence must hold at least one modifier or a named key |
| `terminal.select_to_line_start_key` | string | `ctrl+shift+home` | - | — | The sequence that selects from the cursor to the start of its line. — a binding is a sequence: one or two space-separated steps (a step may be written with spaces around its +), a step is ctrl, shift and/or alt and exactly one key (one character, or one of the named keys f1-f12, home, end, delete, backspace, insert, pageup, pagedown, up, down, left, right, tab, backtab, enter, escape, space, plus, minus), and the sequence must hold at least one modifier or a named key |
| `terminal.selection_color` | string | `#3a5fcd` | - | — | Background colour of selected text, as #rrggbb; empty uses the theme's colour. — a colour is a hex value: "#rgb" or "#rrggbb", or empty for the colour it inherits |
| `terminal.selection_drag` | string | `stream` | - | stream, block | What a plain drag selects: a stream of text or a rectangle. |
| `terminal.shell_integration` | string | `auto` | - | auto, off | Start the local shell with the shell-integration scripts (auto = yes, off = no). |
| `terminal.shell_login` | bool | `true` | - | — | Start the shell with the login flag. |
| `terminal.shell_marks_max` | int | `10000` | 0..1000000 | — | How many lines may carry "OSC 133" marks at most; 0 = no marks at all. Applies to new sessions. |
| `terminal.split_horizontal_key` | string | `ctrl+shift+o` | - | — | The sequence that cuts the active pane into two stacked halves; the cut is refused when either half would be under the minimum number of rows. — a binding is a sequence: one or two space-separated steps (a step may be written with spaces around its +), a step is ctrl, shift and/or alt and exactly one key (one character, or one of the named keys f1-f12, home, end, delete, backspace, insert, pageup, pagedown, up, down, left, right, tab, backtab, enter, escape, space, plus, minus), and the sequence must hold at least one modifier or a named key |
| `terminal.split_vertical_key` | string | `ctrl+shift+e` | - | — | The sequence that cuts the active pane side by side; the cut is refused when either half would be under the minimum number of columns. — a binding is a sequence: one or two space-separated steps (a step may be written with spaces around its +), a step is ctrl, shift and/or alt and exactly one key (one character, or one of the named keys f1-f12, home, end, delete, backspace, insert, pageup, pagedown, up, down, left, right, tab, backtab, enter, escape, space, plus, minus), and the sequence must hold at least one modifier or a named key |
| `terminal.subpixel_steps` | int | `4` | 1..8 | — | How many horizontal phases the terminal grid uses for subpixel positioning; 1 keeps every glyph on a whole pixel. |
| `terminal.swap_pane_next_key` | string | `ctrl+shift+right` | - | — | The sequence that exchanges the focused pane with the next one, in reading order. — a binding is a sequence: one or two space-separated steps (a step may be written with spaces around its +), a step is ctrl, shift and/or alt and exactly one key (one character, or one of the named keys f1-f12, home, end, delete, backspace, insert, pageup, pagedown, up, down, left, right, tab, backtab, enter, escape, space, plus, minus), and the sequence must hold at least one modifier or a named key |
| `terminal.swap_pane_prev_key` | string | `ctrl+shift+left` | - | — | The sequence that exchanges the focused pane with the previous one, in reading order. — a binding is a sequence: one or two space-separated steps (a step may be written with spaces around its +), a step is ctrl, shift and/or alt and exactly one key (one character, or one of the named keys f1-f12, home, end, delete, backspace, insert, pageup, pagedown, up, down, left, right, tab, backtab, enter, escape, space, plus, minus), and the sequence must hold at least one modifier or a named key |
| `terminal.sync_output_timeout_ms` | int | `150` | 0..60000 | — | How long the terminal holds the frame while a program asks for synchronised output (DEC mode 2026), in milliseconds; 0 means it holds the frame until the program resets the mode. Applies to new sessions. |
| `terminal.syntax` | string | `standard` | - | none, standard, unix-shell, cisco, perl, sql, custom-1, custom-2, custom-3, custom-4, custom-5, custom-6, custom-7, custom-8 | The syntax highlighting definition a terminal uses; "none" turns it off, and a bookmark's own "syntax" overrides this for the session it opens. |
| `terminal.syntax_on_alt_screen` | bool | `false` | - | — | Highlight a full-screen program (vim, htop, less), which draws the alternate screen. |
| `terminal.syntax_overrides_colors` | bool | `false` | - | — | Repaint cells the program coloured itself (ls --color, git diff, grep --color). |
| `terminal.syntax_skip_first_line` | bool | `true` | - | — | Do not highlight the first visible line, so the prompt is not repainted under you. |
| `terminal.text_contrast` | float | `0.0` | 0..1 | — | How much the coverage curve lifts its middle without moving either end. |
| `terminal.text_gamma` | float | `0.6` | 0.1..3 | — | The coverage curve of the terminal's glyphs; 1.0 is the identity and below 1 thins the stems. |
| `terminal.text_gamma_2x` | float | `0.15` | 0.1..3 | — | The coverage curve's gamma at twice the font's size; the curve falls between the two as the size grows. |
| `terminal.text_gamma_inverted` | float | `0.91` | 0.1..3 | — | The coverage curve's gamma for dark text on a light background. |
| `terminal.text_gamma_inverted_2x` | float | `1.9` | 0.1..3 | — | The coverage curve's gamma at twice the font's size, for dark text on a light background. |
| `terminal.underline_offset_px` | float | `0.0` | 0..8 | — | How far below the cell's bottom an underline is drawn, in physical px. |
| `terminal.underlines` | string | `distinct` | - | none, distinct, all | Which underlines the terminal draws: "none", "distinct" (only underlines that differ from links) or "all". Applies to new sessions. |
| `terminal.url_allow_file` | bool | `false` | - | — | Whether a click on a file: link in the terminal may open that file on this machine; off by default, because remote output can name any local path. |
| `terminal.url_detection` | bool | `true` | - | — | Whether a URL in the output is made clickable. Applies to new sessions. |
| `terminal.url_open_modifier` | string | `ctrl` | - | ctrl, none | The modifier a URL needs to be opened by a click: "ctrl", or "none" — which means a URL is never opened, because a plain click is a selection. |
| `terminal.url_underline` | bool | `true` | - | — | Underline the URLs the highlighting finds (the Underline slot; a definition that puts something else in that slot loses that as well). |
| `terminal.wheel_lines` | int | `3` | 1..50 | — | Lines per notch step; Ctrl+wheel zooms the part of the window clicked last and Shift+wheel scrolls a page instead, and neither uses this. |
| `terminal.wheel_multiplier` | float | `1.0` | 0.1..10 | — | Scroll speed multiplier; 2.0 is a page per notch. Not used by Ctrl+wheel or Shift+wheel either. |
| `terminal.zoom_in_key` | string | `ctrl+plus` | - | — | The sequence that makes the part of the window clicked last one step bigger: the terminal's font size when the terminal was clicked, the whole interface's scale when anything else was. — a binding is a sequence: one or two space-separated steps (a step may be written with spaces around its +), a step is ctrl, shift and/or alt and exactly one key (one character, or one of the named keys f1-f12, home, end, delete, backspace, insert, pageup, pagedown, up, down, left, right, tab, backtab, enter, escape, space, plus, minus), and the sequence must hold at least one modifier or a named key |
| `terminal.zoom_out_key` | string | `ctrl+minus` | - | — | The sequence that makes the part of the window clicked last one step smaller: the font when the terminal was clicked, the interface otherwise. — a binding is a sequence: one or two space-separated steps (a step may be written with spaces around its +), a step is ctrl, shift and/or alt and exactly one key (one character, or one of the named keys f1-f12, home, end, delete, backspace, insert, pageup, pagedown, up, down, left, right, tab, backtab, enter, escape, space, plus, minus), and the sequence must hold at least one modifier or a named key |
| `terminal.zoom_reset_key` | string | `ctrl+0` | - | — | The sequence that returns the part of the window clicked last to its setting — the terminal's font size when the terminal was clicked, the interface's scale otherwise. — a binding is a sequence: one or two space-separated steps (a step may be written with spaces around its +), a step is ctrl, shift and/or alt and exactly one key (one character, or one of the named keys f1-f12, home, end, delete, backspace, insert, pageup, pagedown, up, down, left, right, tab, backtab, enter, escape, space, plus, minus), and the sequence must hold at least one modifier or a named key |

## `transfer` — 52 keys

| Key | Type | Default | Range | Allowed | Description |
|---|---|---|---|---|---|
| `transfer.adaptive.enabled` | bool | `true` | - | — | Whether the transfer controller adapts to the measured speed. |
| `transfer.adaptive.interval_ms` | int | `2000` | 100..60000 | — | How often the transfer controller looks at the measured speed, in milliseconds. |
| `transfer.adaptive.min_files` | int | `1` | 1..64 | — | The fewest files the adaptive controller is used for. |
| `transfer.adaptive.rtt_window` | int | `32` | 4..1024 | — | Window for RTT statistics. |
| `transfer.adaptive.step_up` | int | `1` | 1..16 | — | How much the number of parallel streams grows after each healthy interval. |
| `transfer.atomic_replace` | bool | `true` | - | — | Upload via .part + rename. |
| `transfer.atomic_replace_space_threshold_mb` | int | `10000` | 0..10485760 | — | Skip atomic above this. |
| `transfer.auto.multiconn_file_mb` | int | `64` | 1..1048576 | — | Files bigger than this use extra SSH connections. |
| `transfer.auto.rtt_threshold_ms` | int | `25` | 0..10000 | — | Above this round-trip time a transfer uses several channels. |
| `transfer.cache_negative_ttl_ms` | int | `1000` | 0..60000 | — | Caches "does not exist". |
| `transfer.cache_strict` | bool | `false` | - | — | Whether the client asks the server about a file every time, even when the cache knows it. |
| `transfer.checksum_algo` | string | `blake3` | - | blake3, crc32 | The checksum algorithm a transfer is verified with ("blake3" or "crc32"); a settings file that still names the removed "xxh3" is read with the default. |
| `transfer.chunk_size_kb` | int | `4096` | 256..65536 | — | Size of each piece a file is split into for transfer, in KiB; larger pieces suit fast links. |
| `transfer.confirm_before_overwrite` | bool | `true` | - | — | Ask before a transfer replaces a file that already exists at the destination. |
| `transfer.dir_cache_entries` | int | `4096` | 64..65536 | — | How many directories the listing cache keeps. |
| `transfer.dir_cache_ttl_ms` | int | `5000` | 0..3600000 | — | How long a directory listing is kept, in milliseconds; 0 means until the server says it changed. |
| `transfer.file_list_limit` | int | `200000` | 0..100000000 | — | How many entries one directory listing may show. |
| `transfer.global_max_files` | int | `8` | 1..64 | — | Hard ceiling of files in flight across all hosts at once. |
| `transfer.journal_interval_ms` | int | `1000` | 100..60000 | — | How often transfer progress is written to disk. Queue changes and final states are written immediately; this interval applies to progress updates. |
| `transfer.journal_path` | string | `` | - | — | The journal location; empty = the default journal in the cache folder. |
| `transfer.list_batch_size` | int | `256` | 1..8192 | — | How many entries are asked for in one directory listing. |
| `transfer.max_channels` | int | `8` | 1..64 | — | SFTP channels per session. |
| `transfer.max_chunks_per_file` | int | `1` | 1..16 | — | How many parts of one file are transferred at the same time. |
| `transfer.max_depth` | int | `64` | 1..1024 | — | How many levels a copied tree may be. |
| `transfer.max_files` | int | `4` | 1..64 | — | Hard ceiling of files in flight. |
| `transfer.max_memory_mb` | int | `256` | 16..8192 | — | The most memory the transfers may take, in megabytes. |
| `transfer.max_packet_kb` | int | `256` | 34..4096 | — | Largest SFTP packet this client reads. |
| `transfer.max_ssh_connections` | int | `2` | 1..8 | — | Extra SSH connections. |
| `transfer.multiconn.server_budget` | int | `2` | 1..8 | — | Extra transports per host. |
| `transfer.parallel_files` | int | `3` | 1..16 | — | How many files the queue transfers at the same time. |
| `transfer.pipeline_depth` | int | `32` | 1..32 | — | Requests in flight per channel. |
| `transfer.prefetch` | bool | `true` | - | — | Background fetching of metadata. |
| `transfer.prefetch_batch` | int | `64` | 1..1024 | — | How many directory entries are read ahead when a folder transfer is planned. |
| `transfer.priority_levels` | int | `3` | 1..8 | — | How many priority levels the transfer queue offers; a higher level is served first. |
| `transfer.profile` | string | `auto` | - | auto, custom | Which transfer profile a transfer uses. |
| `transfer.rate_limit_bps` | int | `0` | 0..1000000000 | — | The transfer rate limit, in bits per second; 0 means no limit. |
| `transfer.rate_limit_burst_kb` | int | `128` | 0..4096 | — | Burst before the limit. |
| `transfer.rate_limit_scope` | string | `session` | - | session, global | Whether the rate limit is per session or shared by all of them. |
| `transfer.request_kb` | int | `128` | 1..256 | — | Largest SFTP request this client sends. |
| `transfer.retry.base_delay_ms` | int | `250` | 1..60000 | — | The first wait before a failed transfer is tried again, in milliseconds. |
| `transfer.retry.jitter` | float | `0.2` | 0..1 | — | How much the wait between two attempts is randomised. |
| `transfer.retry.max_attempts` | int | `5` | 0..50 | — | Per file and per chunk. |
| `transfer.retry.max_delay_ms` | int | `30000` | 100..600000 | — | The longest wait between two attempts of a failed transfer, in milliseconds. |
| `transfer.show_throughput` | bool | `true` | - | — | Show the speed in the UI. |
| `transfer.small_file_kb` | int | `1024` | 1..65536 | — | The size below which a file is transferred as one small job. |
| `transfer.speed_limit_kib` | int | `0` | 0..10000000 | — | The ceiling on the bytes the transfer queue moves, in KiB per second; 0 means no limit. |
| `transfer.stream_threshold_kb` | int | `8192` | 256..1048576 | — | The size above which a file is streamed instead of being downloaded first. |
| `transfer.timeout.connect_ms` | int | `15000` | 0..600000 | — | Connection-establishment timeout. |
| `transfer.timeout.idle_ms` | int | `30000` | 0..86400000 | — | How long a transfer may stand still, in milliseconds; 0 means it never times out. |
| `transfer.timeout.stall_ms` | int | `15000` | 0..86400000 | — | Disconnect without progress. |
| `transfer.verify` | string | `length` | - | off, length, remote-hash, local, full | How far a transferred file is verified. |
| `transfer.when_done` | string | `nothing` | - | nothing, close_session, notify | What happens when the transfer queue has finished: nothing, close the session, or show a notification. |

## `tunnels` — 12 keys

| Key | Type | Default | Range | Allowed | Description |
|---|---|---|---|---|---|
| `tunnels.auto_start_on_session` | bool | `true` | - | — | Tunnels start with the session. |
| `tunnels.connect_timeout_ms` | int | `10000` | 100..600000 | — | How long a tunnel's channel may take to open. |
| `tunnels.default_bind` | string | `127.0.0.1` | - | — | Bind address; never 0.0.0.0 by default. |
| `tunnels.default_remote_bind` | string | `localhost` | - | — | Bind address on the server for a -R tunnel; never 0.0.0.0 by default. |
| `tunnels.expose_bind_warning` | bool | `true` | - | — | Warn on a bind outside 127.0.0.1. |
| `tunnels.max_connections_per_tunnel` | int | `64` | 1..4096 | — | How many connections one tunnel serves at once. |
| `tunnels.max_parallel` | int | `8` | 1..256 | — | How many tunnels at the same time. |
| `tunnels.metrics_window_s` | int | `60` | 5..3600 | — | How many seconds of traffic the sparkline holds. |
| `tunnels.reconnect` | bool | `true` | - | — | Whether a dropped tunnel is opened again on its own. |
| `tunnels.reconnect_backoff_ms` | int | `5000` | 100..600000 | — | Backoff for reopening. |
| `tunnels.reconnect_max_backoff_ms` | int | `300000` | 1000..3600000 | — | The longest the reconnect backoff may wait. |
| `tunnels.socks_auth` | string | `none` | - | none, password | How a -D proxy authenticates its clients: none, or a user name and a password. |

## `ui` — 105 keys

| Key | Type | Default | Range | Allowed | Description |
|---|---|---|---|---|---|
| `ui.accent` | string | `#4fc3f7` | - | — | The one accent colour: selection, active tab, focus. — a colour is a hex value: "#rgb" or "#rrggbb", or empty for the colour it inherits |
| `ui.animation_ms` | int | `150` | 0..2000 | — | How long interface transitions such as panel slides take, in milliseconds; 0 turns them off. |
| `ui.animations` | bool | `false` | - | — | Whether the window plays short animations. The system's "reduce motion" setting always turns them off. |
| `ui.background_activity` | bool | `true` | - | — | Show a visible mark on background tabs that receive output or finish. |
| `ui.border_units` | int | `1` | 1..4 | — | Panel border width, in spacing units. |
| `ui.chrome_bg` | string | `#2b2b2b` | - | — | The colour behind the window's own chrome. — a colour is a hex value: "#rgb" or "#rrggbb", or empty for the colour it inherits |
| `ui.chrome_font_pt` | float | `9.0` | 4..96 | — | Font size of menu, toolbar, tab and status text in pt. |
| `ui.command_palette_key` | string | `ctrl+shift+y` | - | — | The sequence that opens the command palette (every built action, searchable). — a binding is a sequence: one or two space-separated steps (a step may be written with spaces around its +), a step is ctrl, shift and/or alt and exactly one key (one character, or one of the named keys f1-f12, home, end, delete, backspace, insert, pageup, pagedown, up, down, left, right, tab, backtab, enter, escape, space, plus, minus), and the sequence must hold at least one modifier or a named key |
| `ui.confirm_quit` | bool | `true` | - | — | Whether the window asks before it closes. |
| `ui.corner_radius` | int | `6` | 0..16 | — | Corner radius in px for rounded chrome surfaces; 0 = square corners. |
| `ui.dark_title_bar` | string | `auto` | - | auto, on, off | The window's title bar on Windows: "auto" follows the theme's own darkness, "on" and "off" override it; no other platform has a title bar to draw. |
| `ui.density` | string | `comfortable` | - | comfortable, compact, dense | Changes the padding and the row height. |
| `ui.dialog_list_rows` | int | `8` | 1..100 | — | How many items a list row of a panel shows at once; the rest are reached with the arrow keys. |
| `ui.dialog_windows` | string | `auto` | - | auto, windows, in_window | Where dialogs and panels are shown: "auto" opens a window of its own on Windows and X11 and keeps the sheet inside the window on Wayland, "windows" always opens a window, "in_window" always keeps the sheet inside the window. |
| `ui.display_backend` | string | `auto` | - | auto, x11, wayland | Which display server the window uses. Applies after restart. |
| `ui.double_click_ms` | int | `400` | 100..2000 | — | The window in which two clicks on the same target are one gesture. |
| `ui.dpi_aware` | bool | `true` | - | — | Follow the display's scale factor; "false" draws at the interface's own scale alone. |
| `ui.filter_max_rows` | int | `200` | 1..100000 | — | How many rows the session tree draws after a filter; the rest are counted, not hidden ("emt hosts" still lists every host). |
| `ui.focus_region_back_key` | string | `ctrl+shift+f6` | - | — | The sequence that moves the keyboard to the previous focus region. — a binding is a sequence: one or two space-separated steps (a step may be written with spaces around its +), a step is ctrl, shift and/or alt and exactly one key (one character, or one of the named keys f1-f12, home, end, delete, backspace, insert, pageup, pagedown, up, down, left, right, tab, backtab, enter, escape, space, plus, minus), and the sequence must hold at least one modifier or a named key |
| `ui.focus_region_key` | string | `ctrl+f6` | - | — | The sequence that moves the keyboard to the next focus region — Terminal, Tree, Tabs. — a binding is a sequence: one or two space-separated steps (a step may be written with spaces around its +), a step is ctrl, shift and/or alt and exactly one key (one character, or one of the named keys f1-f12, home, end, delete, backspace, insert, pageup, pagedown, up, down, left, right, tab, backtab, enter, escape, space, plus, minus), and the sequence must hold at least one modifier or a named key |
| `ui.focus_ring` | bool | `true` | - | — | Always-visible focus ring. |
| `ui.focus_ring_px` | int | `2` | 1..8 | — | The width of the focus ring, in pixels. |
| `ui.follow_high_contrast` | bool | `true` | - | — | Draw the window's chrome and dialogs in the system colours when Windows high contrast is on; the terminal keeps its own palette. "false" ignores the operating system's setting. |
| `ui.font_family` | string | `` | - | — | The chrome's font family; empty = the bundled Inter. |
| `ui.font_weights` | list | `["400", "600"]` | - | — | Two chrome font weights; only the largest type step is bold. |
| `ui.help_key` | string | `f1` | - | — | The key that opens the help panel; "Esc" closes it. — a binding is a sequence: one or two space-separated steps (a step may be written with spaces around its +), a step is ctrl, shift and/or alt and exactly one key (one character, or one of the named keys f1-f12, home, end, delete, backspace, insert, pageup, pagedown, up, down, left, right, tab, backtab, enter, escape, space, plus, minus), and the sequence must hold at least one modifier or a named key |
| `ui.home_tab` | bool | `true` | - | — | Show the pinned Home tab as the first tab. |
| `ui.language` | string | `auto` | - | auto, en, sr-Latn | The language of the program's words: "auto" follows the OS locale, the other values are the languages the program comes with. |
| `ui.layout_save_debounce_ms` | int | `1000` | 100..60000 | — | How long the window waits after a change before it writes the layout file. |
| `ui.menu_bar_bg` | string | `#313131` | - | — | Colour behind the menu bar, as #rrggbb; empty uses the theme's colour. — a colour is a hex value: "#rgb" or "#rrggbb", or empty for the colour it inherits |
| `ui.menu_bar_height` | int | `24` | 0..200 | — | Height of the menu bar (Terminal, Sessions, View, …) in px; 0 hides it. |
| `ui.menu_bar_key` | string | `ctrl+f10` | - | — | The sequence that opens the menu bar with its first enabled row highlighted. — a binding is a sequence: one or two space-separated steps (a step may be written with spaces around its +), a step is ctrl, shift and/or alt and exactly one key (one character, or one of the named keys f1-f12, home, end, delete, backspace, insert, pageup, pagedown, up, down, left, right, tab, backtab, enter, escape, space, plus, minus), and the sequence must hold at least one modifier or a named key |
| `ui.note_ms` | int | `1500` | 0..10000 | — | How long a transient message (a zoom, a refusal, a fallback) stays on the bottom bar, in ms; 0 = until the next message. |
| `ui.onboarding_connect_done` | bool | `false` | - | — | Whether the connect first-run step was completed or skipped. Applies after restart. |
| `ui.onboarding_do_not_show` | bool | `false` | - | — | Whether the optional first-run guide is hidden automatically. Applies after restart. |
| `ui.onboarding_find_files_done` | bool | `false` | - | — | Whether the SFTP first-run step was completed or skipped. Applies after restart. |
| `ui.onboarding_import_hosts_done` | bool | `false` | - | — | Whether the import-hosts first-run step was completed or skipped. Applies after restart. |
| `ui.onboarding_started` | bool | `false` | - | — | Whether the optional first-run guide was started. Applies after restart. |
| `ui.overlay_key` | string | `f12` | - | — | The key that shows the frame-time / input->pixel / RSS overlay. — a binding is a sequence: one or two space-separated steps (a step may be written with spaces around its +), a step is ctrl, shift and/or alt and exactly one key (one character, or one of the named keys f1-f12, home, end, delete, backspace, insert, pageup, pagedown, up, down, left, right, tab, backtab, enter, escape, space, plus, minus), and the sequence must hold at least one modifier or a named key |
| `ui.parallel_key` | string | `ctrl+shift+x` | - | — | The sequence that opens the parallel-execution dialog (Tools → Run on many hosts…). — a binding is a sequence: one or two space-separated steps (a step may be written with spaces around its +), a step is ctrl, shift and/or alt and exactly one key (one character, or one of the named keys f1-f12, home, end, delete, backspace, insert, pageup, pagedown, up, down, left, right, tab, backtab, enter, escape, space, plus, minus), and the sequence must hold at least one modifier or a named key |
| `ui.password_reveal_s` | int | `30` | 1..300 | — | How long the host panel shows a saved password before it masks it again. The password is never copied by showing it — only the Copy button does that. |
| `ui.quick_connect_bg` | string | `#3c3c3c` | - | — | The colour behind the sidebar's search band; empty uses the theme's colour. — a colour is a hex value: "#rgb" or "#rrggbb", or empty for the colour it inherits |
| `ui.quick_connect_height` | int | `24` | 0..200 | — | Height of the sidebar's search band in px; 0 hides it. |
| `ui.quick_connect_key` | string | `ctrl+shift+p` | - | — | The sequence that gives the sidebar's search box the keyboard. — a binding is a sequence: one or two space-separated steps (a step may be written with spaces around its +), a step is ctrl, shift and/or alt and exactly one key (one character, or one of the named keys f1-f12, home, end, delete, backspace, insert, pageup, pagedown, up, down, left, right, tab, backtab, enter, escape, space, plus, minus), and the sequence must hold at least one modifier or a named key |
| `ui.recent_connections` | bool | `true` | - | — | Whether recent connections appear on the Home page. |
| `ui.reload_ssh_config_key` | string | `ctrl+shift+r` | - | — | The sequence that reads the ssh config and the bookmarks again and refreshes the sidebar. — a binding is a sequence: one or two space-separated steps (a step may be written with spaces around its +), a step is ctrl, shift and/or alt and exactly one key (one character, or one of the named keys f1-f12, home, end, delete, backspace, insert, pageup, pagedown, up, down, left, right, tab, backtab, enter, escape, space, plus, minus), and the sequence must hold at least one modifier or a named key |
| `ui.renderer` | string | `auto` | - | auto, gpu, cpu | Which renderer draws the window: "auto", "gpu" or "cpu". Applies after restart. |
| `ui.rss_log_seconds` | int | `60` | 0..3600 | — | How often RSS is written to the log; 0 turns the sampler off. Applies after restart. |
| `ui.screen_reader` | string | `auto` | - | auto, on, off | Whether the window publishes an accessibility tree: "auto" and "on" let a screen reader read the window, "off" publishes nothing. Applies after restart. |
| `ui.scrollbar_width` | int | `6` | 2..16 | — | Width of a scrollbar in px; the terminal's is clamped to the terminal's own padding. |
| `ui.search_block_rows` | int | `1000` | 1..1000000 | — | How many rows one frame of the scrollback search reads. |
| `ui.search_case_sensitive` | bool | `false` | - | — | Whether the scrollback search is case sensitive. |
| `ui.search_key` | string | `ctrl+shift+f` | - | — | The sequence that opens the scrollback search. — a binding is a sequence: one or two space-separated steps (a step may be written with spaces around its +), a step is ctrl, shift and/or alt and exactly one key (one character, or one of the named keys f1-f12, home, end, delete, backspace, insert, pageup, pagedown, up, down, left, right, tab, backtab, enter, escape, space, plus, minus), and the sequence must hold at least one modifier or a named key |
| `ui.search_max_rows` | int | `0` | 0..1000000000 | — | Search the newest rows only. 0 searches all history. |
| `ui.search_regex` | bool | `false` | - | — | Whether the scrollback search's pattern is a regular expression. |
| `ui.session_browser_key` | string | `ctrl+shift+s` | - | — | The sequence that focuses the session browser's filter; expands a collapsed sidebar first. — a binding is a sequence: one or two space-separated steps (a step may be written with spaces around its +), a step is ctrl, shift and/or alt and exactly one key (one character, or one of the named keys f1-f12, home, end, delete, backspace, insert, pageup, pagedown, up, down, left, right, tab, backtab, enter, escape, space, plus, minus), and the sequence must hold at least one modifier or a named key |
| `ui.show_help` | bool | `true` | - | — | Whether popup panels show their explanatory help text by default. |
| `ui.show_unsupported_algo_banner` | bool | `true` | - | — | Whether the window warns that a host offers only legacy algorithms. |
| `ui.side_tab_icon_px` | int | `18` | 12..32 | — | Edge of an icon in the sidebar's side-tab strip, in px, before the interface's scale. |
| `ui.side_tab_width` | int | `32` | 0..64 | — | Width of the side-tab strip at the left edge in px; 0 hides the strip; 32 is the folded default. |
| `ui.sidebar_auto_collapse` | bool | `true` | - | — | Collapse the sidebar by itself when the window is narrow, and restore the width you left when it grows back. |
| `ui.sidebar_bg` | string | `#252526` | - | — | The colour behind the session tree. — a colour is a hex value: "#rgb" or "#rrggbb", or empty for the colour it inherits |
| `ui.sidebar_collapsed` | bool | `false` | - | — | Collapse the sidebar to nothing; the side-tab strip stays. |
| `ui.sidebar_filter_mode` | string | `substring` | - | fuzzy, substring | Fuzzy \| substring — how the sidebar's search matches: "substring" is a case-insensitive substring of the name or of the host address; "fuzzy" also accepts a subsequence of the name, scored by contiguous runs and a word-start bonus. |
| `ui.sidebar_folders_first` | bool | `true` | - | — | List a folder's sub-folders above its hosts in the sidebar. |
| `ui.sidebar_import_offered` | bool | `false` | - | — | Whether the one-time offer to import the hosts the sidebar used to show has been made; the window writes it so the offer is made once. |
| `ui.sidebar_max_fraction` | float | `0.6` | 0.2..0.9 | — | The widest the sidebar may be dragged, as a share of the window width (0.1 to 0.9). |
| `ui.sidebar_sort` | string | `manual` | - | manual, name, name-desc, host | Manual \| name \| name-desc \| host — how the sidebar orders hosts and folders: your own order (drag and drop), by name A–Z or Z–A (natural, case-insensitive), or hosts by host name. |
| `ui.sidebar_source` | string | `bookmarks` | - | bookmarks, bookmarks+config | What the sidebar lists: the bookmarks you chose, or the bookmarks and every host of ~/.ssh/config. |
| `ui.sidebar_toggle_key` | string | `ctrl+shift+j` | - | — | The sequence that collapses the sidebar and brings it back (View → Show sidebar). — a binding is a sequence: one or two space-separated steps (a step may be written with spaces around its +), a step is ctrl, shift and/or alt and exactly one key (one character, or one of the named keys f1-f12, home, end, delete, backspace, insert, pageup, pagedown, up, down, left, right, tab, backtab, enter, escape, space, plus, minus), and the sequence must hold at least one modifier or a named key |
| `ui.sidebar_width` | int | `320` | 160..1200 | — | The width of the session tree, in pixels. |
| `ui.small_icon_px` | int | `16` | 12..32 | — | Edge of an icon in a tab or a field, in px, before the interface's scale. |
| `ui.spacing_unit` | int | `4` | 2..16 | — | The size of the window's spacing grid, in pixels. |
| `ui.split_min_cols` | int | `20` | 4..400 | — | How many columns the smaller half of a side-by-side split may have; the split is refused below this. |
| `ui.split_min_rows` | int | `4` | 1..200 | — | How many rows the smaller half of a stacked split may have; the split is refused below this. |
| `ui.splitter_hit_px` | int | `6` | 2..16 | — | Width of the sidebar splitter's hit zone in px, centred on the edge. |
| `ui.status_bar` | bool | `true` | - | — | The strip at the bottom of the window with the connection, size and transfer status. |
| `ui.status_bar_bg` | string | `#3c3c3c` | - | — | Colour behind the status bar, as #rrggbb; empty uses the theme's colour. — a colour is a hex value: "#rgb" or "#rrggbb", or empty for the colour it inherits |
| `ui.status_bar_height` | int | `20` | 0..200 | — | Height of the status strip in px; 0 hides it. |
| `ui.status_date_bg` | string | `#3a6ea5` | - | — | The colour of the date in the status strip. — a colour is a hex value: "#rgb" or "#rrggbb", or empty for the colour it inherits |
| `ui.status_path_bg` | string | `#e6b450` | - | — | The colour of the path in the status strip. — a colour is a hex value: "#rgb" or "#rrggbb", or empty for the colour it inherits |
| `ui.status_time_bg` | string | `#2f7d32` | - | — | The colour of the clock in the status strip. — a colour is a hex value: "#rgb" or "#rrggbb", or empty for the colour it inherits |
| `ui.tab_active_bg` | string | `#0c0c0c` | - | — | The active tab, which matches the terminal. — a colour is a hex value: "#rgb" or "#rrggbb", or empty for the colour it inherits |
| `ui.tab_bar_bg` | string | `#1e1e1e` | - | — | The colour behind the session tabs; empty uses the theme's colour. — a colour is a hex value: "#rgb" or "#rrggbb", or empty for the colour it inherits |
| `ui.tab_bar_height` | int | `28` | 0..200 | — | Height of the session tab strip in px; 0 hides it. |
| `ui.tab_inactive_bg` | string | `#2b2b2b` | - | — | The colour of a session tab that is not in front; empty uses the theme's colour. — a colour is a hex value: "#rgb" or "#rrggbb", or empty for the colour it inherits |
| `ui.text_gamma` | float | `1.0` | 1..3 | — | The coverage curve of the chrome's labels; 1.0 is the identity. |
| `ui.text_muted` | string | `#9a9a9a` | - | — | The colour of the window's secondary text. — a colour is a hex value: "#rgb" or "#rrggbb", or empty for the colour it inherits |
| `ui.text_on_accent` | string | `#101010` | - | — | The colour of text drawn on an accent colour. — a colour is a hex value: "#rgb" or "#rrggbb", or empty for the colour it inherits |
| `ui.text_primary` | string | `#e0e0e0` | - | — | The colour of the window's own text. — a colour is a hex value: "#rgb" or "#rrggbb", or empty for the colour it inherits |
| `ui.theme` | string | `emuterra-dark` | - | emuterra-dark, emuterra-light, solarized, dracula, one-dark, emuterra-classic | The window's colour theme; the values come from the window's own theme table. |
| `ui.toolbar_bg` | string | `#2b2b2b` | - | — | Colour behind the toolbar, as #rrggbb; empty uses the theme's colour. — a colour is a hex value: "#rgb" or "#rrggbb", or empty for the colour it inherits |
| `ui.toolbar_height` | int | `44` | 0..300 | — | Height of the icon toolbar in px; 0 hides it. |
| `ui.toolbar_icon_px` | int | `20` | 16..64 | — | Edge of a toolbar button's icon in px, before the interface's scale. |
| `ui.toolbar_label_px` | int | `12` | 8..16 | — | Size of a toolbar button's label in px, before the interface's scale. |
| `ui.tooltip_delay_ms` | int | `500` | 0..5000 | — | How long the pointer rests on the sidebar's edge before its tooltip appears; 0 shows it at once. |
| `ui.tree_badges` | bool | `true` | - | — | Show the badges of a host in the session tree. |
| `ui.tree_badges_max` | int | `3` | 0..7 | — | How many badges one tree row draws before the rest are summarised as "+N". |
| `ui.tree_icon_px` | int | `18` | 12..32 | — | Edge of an icon in a session tree row, in px, before the interface's scale. |
| `ui.tree_indent` | int | `16` | 4..200 | — | Indent per level of the session tree in px. |
| `ui.tree_row_height` | int | `20` | 8..200 | — | Height of one row in the session tree in px. |
| `ui.tree_visible_rows` | int | `0` | 0..1000 | — | Rows of the session tree that fit; 0 = as many as the sidebar holds. |
| `ui.tunnels_key` | string | `ctrl+shift+u` | - | — | The sequence that opens the tunnels panel (Tools → Tunnels…). — a binding is a sequence: one or two space-separated steps (a step may be written with spaces around its +), a step is ctrl, shift and/or alt and exactly one key (one character, or one of the named keys f1-f12, home, end, delete, backspace, insert, pageup, pagedown, up, down, left, right, tab, backtab, enter, escape, space, plus, minus), and the sequence must hold at least one modifier or a named key |
| `ui.type_scale` | list | `["11", "13", "15"]` | - | — | Three chrome text sizes in pt, small to large. |
| `ui.ui_scale` | float | `1.0` | 0.5..4 | — | The whole interface's scale: the chrome's type and icons and its layout — the band heights, the tree's row and indent, the sidebar's width; 1.0 is the shipped size, and the window's own display factor multiplies it when the display scale is followed. |

## `update` — 5 keys

| Key | Type | Default | Range | Allowed | Description |
|---|---|---|---|---|---|
| `update.channel` | string | `stable` | - | stable, beta | Stable \| beta — the channel the update server is asked for. |
| `update.check` | bool | `true` | - | — | Whether the program checks for a new version on its own; a check you ask for is never blocked by it. |
| `update.check_interval_h` | int | `24` | 1..720 | — | The hours between two checks. |
| `update.keep_previous` | bool | `true` | - | — | Whether the replaced version is kept, so that a version that never starts can be rolled back. |
| `update.url` | string | `` | - | — | The base URL of the update server; empty means no check and no request. |
