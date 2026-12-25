//! Part 4 of 4 of the settings table `SPECS`, in table order.

use super::*;

pub(super) const PART_4: &[Spec] = &[
    // ── keyboard ─────────────────────────────────────────────────────────────
    b(
        "keyboard.broadcast_enter_only",
        "false",
        "Only Enter goes to every pane.",
    ),
    // The **chord's** timeout: how long a pending prefix waits for the press
    // that completes it.
    i(
        "keyboard.chord_timeout_ms",
        "1000",
        Some(200.0),
        Some(5000.0),
        "How long a pending chord prefix waits for the press that completes it.",
    ),
    i(
        "keyboard.paste_warning_kb",
        "1024",
        Some(0.0),
        Some(104857600.0),
        "Warning for a large paste.",
    ),
    // ── images ───────────────────────────────────────────────────────────────
    b("images.enabled", "true", "Whether images the server sends are drawn inline."),
    l(
        "images.protocols",
        "[\"kitty\", \"iterm2\"]",
        "The order the image protocols are tried in.",
    ),
    i(
        "images.max_width_cols",
        "200",
        Some(0.0),
        Some(10000.0),
        "The widest an inline image may be drawn, in columns; 0 means no limit.",
    ),
    i(
        "images.max_decode_bytes",
        "16777216",
        Some(1024.0),
        Some(1073741824.0),
        "The largest image that is decoded, in bytes.",
    ),
    i(
        "images.max_concurrent",
        "64",
        Some(1.0),
        Some(1024.0),
        "How many inline images may be drawn at once.",
    ),
    i(
        "images.max_memory_mb",
        "256",
        Some(16.0),
        Some(8192.0),
        "The most memory the inline images may take, in megabytes.",
    ),
    b(
        "images.remote_enabled",
        "true",
        "Whether the server may send images.",
    ),
    s(
        "images.placeholder",
        "image",
        "The text drawn where an image is refused; it is free text — the empty \
         string draws nothing.",
    ),
    e(
        "images.actions",
        "click",
        &["click", "none"],
        "What a click on an inline image does.",
    ),
    // ── AI ───────────────────────────────────────────────────────────────────
    b("ai.enabled", "true", "Whether the AI assistant is available at all."),
    // The **palette's** chord.
    //
    // A **constrained enum**, like every other binding the plan adds: the
    // palette is one feature with one chord, and the list says which two
    // sequences it may hold. The default is `keybinds::PALETTE_SEQUENCE` — the
    // constant the binding table and the schema's rule share, so the two
    // cannot drift.
    e(
        "ai.palette_key",
        crate::keybinds::PALETTE_SEQUENCE,
        &[crate::keybinds::PALETTE_SEQUENCE, "ctrl+alt+i"],
        "The sequence that opens the AI palette.",
    ),
    e(
        "ai.profile",
        "default",
        &["default", "local", "vision"],
        "Active profile from the AI's own profile file.",
    ),
    e(
        "ai.permission",
        "ask",
        &[
            "ask",
            "auto-nondestructive",
            "auto-all",
            "auto-safe",
            "auto",
            "auto-all-destructive",
        ],
        "When an agent has to ask. A host that is not open in the window is asked about at every level.",
    ),
    i(
        "ai.request_timeout_ms",
        "120000",
        Some(1000.0),
        Some(1800000.0),
        "How long one request to the model may take, in milliseconds.",
    ),
    i(
        "ai.max_retries",
        "3",
        Some(0.0),
        Some(20.0),
        "How many times a request that failed with 429 or 5xx is repeated.",
    ),
    // The backoff's three numbers. They are the **same numbers** as
    // `transfer.retry.*`: the backoff is one rule in this program and one
    // rule has one set of numbers.
    i(
        "ai.retry.base_delay_ms",
        "250",
        Some(1.0),
        Some(60000.0),
        "The first wait before a failed request is tried again, in milliseconds.",
    ),
    i(
        "ai.retry.max_delay_ms",
        "30000",
        Some(100.0),
        Some(600000.0),
        "The longest wait between two attempts of a failed request, in milliseconds.",
    ),
    f(
        "ai.retry.jitter",
        "0.2",
        Some(0.0),
        Some(1.0),
        "How much the wait between two attempts is randomised.",
    ),
    b("ai.redact", "true", "Mask keys/passwords before sending."),
    i(
        "ai.context_lines_default",
        "200",
        Some(1.0),
        Some(100000.0),
        "How many lines of the terminal are sent with a request.",
    ),
    i(
        "ai.context_max_bytes",
        "65536",
        Some(1024.0),
        Some(10485760.0),
        "How many bytes of context are sent with a request.",
    ),
    b(
        "ai.include_scrollback_search",
        "false",
        "Send a search result to the AI as well.",
    ),
    b("ai.audit", "true", "Whether the assistant's decisions are written to the audit log."),
    // The empty default is the program's own log directory —
    // `Paths::ai_audit_file` holds the rule.
    s(
        "ai.audit_path",
        "",
        "The audit log's file; empty = the default audit log in the logs folder.",
    ),
    i(
        "ai.budget.max_tokens",
        "32768",
        Some(0.0),
        Some(10000000.0),
        "The most tokens the assistant may use in one session before it stops asking the model.",
    ),
    i(
        "ai.budget.max_calls_per_session",
        "100",
        Some(0.0),
        Some(100000.0),
        "The most requests the assistant may send to the model in one session.",
    ),
    f(
        "ai.budget.max_cost_per_session_usd",
        "1.0",
        Some(0.0),
        Some(10_000.0),
        "Cost per session.",
    ),
    b("ai.mcp.enabled", "true", "Whether the MCP server is started with the window."),
    e(
        "ai.mcp.transport",
        "stdio",
        &["stdio", "listen"],
        "How an MCP server is reached: over stdio, or listening on the port the \
         MCP setting names.",
    ),
    // **The address the MCP server listens on**.
    //
    // The **reader** is `emuterra_ai::mcp::listen::plan`, and it refuses
    // what it does not understand: an address that is not `host:port`, and
    // an address that is **not the loopback** without the opt-in below.
    s(
        "ai.mcp.listen",
        "127.0.0.1:7737",
        "The address the MCP server listens on; only for the listen transport. \
         Empty = no listener.",
    ),
    // **The opt-in for an address that is not the loopback**. The token is
    // generated per install and kept in the credential store — never in
    // this file, which is printed by `config list`.
    b(
        "ai.mcp.allow_remote",
        "false",
        "Whether the MCP server may bind an address that is not the loopback; \
         such a bind also needs a bearer token.",
    ),
    // **The second consent for a non-loopback bind**: the MCP listener speaks
    // plain HTTP, so on a remote address the bearer token and every tool answer
    // cross the network in cleartext. The bind therefore also needs this
    // explicit acknowledgement (the safe route is an SSH tunnel to the
    // loopback).
    b(
        "ai.mcp.allow_remote_cleartext",
        "false",
        "Acknowledges that a non-loopback MCP bind is plain HTTP (the token and the answers are readable on the network); required in addition to allow_remote.",
    ),
    l("ai.mcp.deny", "[]", "The MCP tools that are refused outright."),
    l(
        "ai.mcp.allow_hosts",
        "[]",
        "The hosts the MCP server accepts; empty accepts every host. A session tool checks the host of the session, not a host argument. When the list is not empty, a session whose host cannot be resolved is refused, and a local session is accepted only when the list names local.",
    ),
    // **The command rules**. Read by `emuterra_ai::command_rules`. A rule is a
    // word sequence; `a|b` inside one rule are alternatives for that word.
    l(
        "ai.mcp.rules.deny",
        r#"["rm -rf /", "mkfs", "dd if=", ":(){", "DROP DATABASE", "DROP SCHEMA", "TRUNCATE", "shutdown", "reboot", "poweroff", "halt"]"#,
        "Commands the MCP server refuses without asking at every level except the one that ignores this list.",
    ),
    l(
        "ai.mcp.rules.destructive",
        r#"["rm", "rmdir", "mv", "chmod", "chown", "kill", "pkill", "killall", "systemctl stop|restart|disable|mask", "docker rm", "docker rmi", "docker compose down", "docker system prune", "git push --force", "git reset --hard", "git clean", "apt remove|purge", "DELETE", "UPDATE", "ALTER", "DROP", "INSERT", "GRANT", "REVOKE", ">", "sed -i", "truncate", "crontab -r", "iptables", "userdel"]"#,
        "Commands that ask when only risky commands ask.",
    ),
    l(
        "ai.mcp.rules.safe",
        r#"["ls", "cat", "head", "tail", "less", "grep", "find", "df", "du", "free", "uptime", "whoami", "id", "ps", "top -b -n1", "uname", "hostname", "ip a", "ss", "journalctl", "systemctl status", "docker ps", "docker logs", "docker inspect", "git status", "git log", "git diff", "SELECT", "SHOW", "DESCRIBE", "EXPLAIN", "pwd", "echo", "env", "cd", "wc", "date", "stat", "file", "which", "sort", "uniq", "diff", "md5sum", "sha256sum", "lsblk", "lscpu", "mount", "netstat", "ping -c", "dig", "nslookup", "curl", "kubectl get", "kubectl describe", "kubectl logs", "docker stats", "docker images", "git branch", "git show"]"#,
        "Commands that run without a question when only risky commands ask.",
    ),
    l(
        "ai.mcp.host_permission",
        "[]",
        "Per-host or per-folder permission level, as host-or-folder=level entries; the most specific match wins over the general level.",
    ),
    l(
        "ai.mcp.grants",
        "[]",
        "What an agent may do without asking again, as host=rule entries. The confirmation panel's Always button adds them; remove an entry to be asked again.",
    ),
    i(
        "ai.mcp.quiet_ms",
        "1500",
        Some(100.0),
        Some(60000.0),
        "How long the MCP waits for output to stay quiet before a command in a session is considered finished, in milliseconds.",
    ),
    i(
        "ai.mcp.run_timeout_ms",
        "120000",
        Some(1000.0),
        Some(600000.0),
        "How long the MCP waits for a command in a session or for output to arrive, in milliseconds.",
    ),
    i(
        "ai.mcp.badge_linger_ms",
        "5000",
        Some(0.0),
        Some(60000.0),
        "How long the AI agent badge stays on a tab after an MCP call finished, in milliseconds.",
    ),
    // **The size a vision request may carry**. The image is a **file** in v1
    // — the renderer hands back no pixels — and this is the bound on what
    // such a file may be. It is read by `emuterra_ai::vision`, which is this
    // key's **first reader**: the key is added by the task that reads it.
    i(
        "ai.image_max_bytes",
        "5242880",
        Some(1024.0),
        Some(104857600.0),
        "The size an image file may carry.",
    ),
    // ── serial ───────────────────────────────────────────────────────────────
    l("serial.ports", "[]", "The serial ports to open; empty detects them by itself."),
    b("serial.scan_usb", "true", "Whether the serial ports are looked for on the USB bus."),
    i(
        "serial.baud",
        "115200",
        Some(50.0),
        Some(4000000.0),
        "The serial port's speed, in bits per second.",
    ),
    e(
        "serial.parity",
        "none",
        &["none", "even", "odd"],
        "Whether the serial port uses odd, even or no parity.",
    ),
    // **Five to eight bits** and not nine: `termios` has `CS5`…`CS8` and a
    // Windows `DCB.ByteSize` is 5…8. The schema refuses a ninth bit, so the
    // crate that reads the key never has to refuse one itself.
    i("serial.data_bits", "8", Some(5.0), Some(8.0), "Number of data bits in each serial character (usually 8)."),
    i("serial.stop_bits", "1", Some(1.0), Some(2.0), "Number of stop bits that end each serial character (usually 1)."),
    e(
        "serial.flow_control",
        "none",
        &["none", "rts/cts", "xon/xoff"],
        "The serial port's flow control.",
    ),
    b("serial.echo", "false", "Show typed characters locally, for devices that do not echo them back."),
    e(
        "serial.line_mode",
        "auto",
        &["auto", "raw", "line"],
        "How typed input is sent: \"auto\" decides by the device, \"raw\" sends each key, \"line\" sends a line on Enter.",
    ),
    b("serial.log_enabled", "false", "Whether the serial session is written to a log file."),
    s("serial.log_path", "", "Empty = <config>/serial-<port>.log."),
    e(
        "serial.log_format",
        "raw",
        &["raw", "timestamped"],
        "\"raw\" logs the bytes as they arrive; \"timestamped\" puts the time in front of every line.",
    ),
    b("serial.auto_reconnect", "true", "Open the port again by itself after the device disconnects and returns."),
    i(
        "serial.reconnect_delay_ms",
        "1000",
        Some(100.0),
        Some(600000.0),
        "How long the window waits before it opens the port again, in milliseconds.",
    ),
    // ── update ───────────────────────────────────────────
    //
    // The **updater's** five settings. They are here, and not invented later,
    // because the updater is being built now: the fetch and the staging read
    // four of them, the **rollback** reads the fifth, and the window and the
    // command line read them when the updater is wired into the program.
    //
    // The **server is not named yet**, and that is why `update.url` is empty by
    // default: an empty URL means **no check and no request at all**.
    //
    // The **check is on by default**, and it is the one request the program
    // makes on its own — so the switch that turns it off is in the schema, in
    // front of the person, and not in a document.
    s(
        "update.url",
        "",
        "The base URL of the update server; empty means no check and no request.",
    ),
    e(
        "update.channel",
        "stable",
        &["stable", "beta"],
        "Which versions the program looks for: finished ones, or also beta versions.",
    ),
    b(
        "update.check",
        "true",
        "Whether the program checks for a new version on its own; a check you ask for is never blocked by it.",
    ),
    i(
        "update.check_interval_h",
        "24",
        Some(1.0),
        Some(720.0),
        "The hours between two checks.",
    ),
    b(
        "update.keep_previous",
        "true",
        "Whether the replaced version is kept, so that a version that never starts \
         can be rolled back.",
    ),
    // ── telemetry ───────────────────────────────
    //
    // The **position**, written down in the schema so that a person can read it
    // without reading the source: **nothing is sent**, and the crash reporter
    // `telemetry.enabled` exists **only to state the position**. There is no
    // code path that sends usage data, and the update check is **not**
    // telemetry — it is the one request the program makes on its own.
    //
    // The key is here, and not invented later, so that the day a code path
    // appears the switch is already in front of it and the position is a fact
    // a person can read rather than a promise in a document.
    b(
        "telemetry.enabled",
        "false",
        "Nothing is sent; the About panel states the position.",
    ),
    // The crash reporter: `off` writes the crash file **locally** and sends
    // nothing; `ask` shows every report to the person **before** anything could
    // leave the machine. There is no endpoint — "send" opens a draft.
    e(
        "telemetry.crash_reports",
        "off",
        &["off", "ask"],
        "The crash reporter: write the crash file locally and send nothing, or show \
         every report before anything would leave the machine.",
    ),
    // ── CLI ──────────────────────────────────────────────────────────────────
    e(
        "cli.ssh_default",
        "headless",
        &["headless", "gui", "auto"],
        "What \"emt ssh\" opens: the CLI itself, the window, or by asking.",
    ),
    b("cli.ssh_compat", "true", "Which flags \"emt ssh\" passes on, as the OpenSSH client does."),
    i(
        "cli.ipc_timeout_ms",
        "2000",
        Some(100.0),
        Some(120000.0),
        "How long a CLI call waits for the window's answer, in milliseconds.",
    ),
    i(
        "cli.ipc_retries",
        "1",
        Some(0.0),
        Some(10.0),
        "How many times an IPC call is repeated before it is refused.",
    ),
    i(
        "cli.ipc_max_message_bytes",
        "1048576",
        Some(1024.0),
        Some(67108864.0),
        "The largest IPC frame that is read or written.",
    ),
    // **Empty is the default** and not a path: the tests point it into a
    // temporary directory, and a person may point it wherever they like.
    s(
        "cli.ipc_path",
        "",
        "Where the IPC endpoint is; empty means the default.",
    ),
    // **Zero is a value**: a table of no entries remembers nothing, and
    // every request acts.
    i(
        "cli.ipc_dedup_entries",
        "256",
        Some(0.0),
        Some(65536.0),
        "How many IPC answers are kept for a retry.",
    ),
    i(
        "cli.io_chunk_bytes",
        "65536",
        Some(4096.0),
        Some(1048576.0),
        "How many bytes the CLI reads and writes at a time.",
    ),
    // The Windows half of the resize watch: Windows has no `SIGWINCH`, and the
    // console's resize event can only be read by **consuming** the console's input — so
    // the size is polled instead. The value is the one `emuterra-ptyx`'s own constant
    // carries, and the two are **checked against each other** by
    // `crates/emuterra-ptyx/tests/raw_mode.rs` (the same arrangement as the
    // scrollback's numbers in `crates/emuterra-termcore/tests/scrollback_defaults.rs`).
    i(
        "cli.resize_poll_ms",
        "250",
        Some(50.0),
        Some(5000.0),
        "How often the terminal's size is polled on Windows.",
    ),
    e(
        "cli.pager",
        "auto",
        &["auto", "always", "never"],
        "Whether long output goes through a pager.",
    ),
    i(
        "cli.pager_threshold_lines",
        "200",
        Some(0.0),
        Some(100000.0),
        "Above this it paginates.",
    ),
    // A `settings.toml` that still carries it keeps the value as an unknown
    // key with the usual warning.
    e(
        "cli.exit_codes",
        "standard",
        &["standard", "legacy"],
        "Which set of exit codes the CLI returns.",
    ),
    i(
        "cli.history_limit",
        "10000",
        Some(0.0),
        Some(1000000.0),
        "How many lines of history the CLI reads.",
    ),
    b("cli.completions", "true", "Whether the shell completions are generated."),
    // **On** (the default): the window is started (`emuterra-gui`, detached)
    // and the request is retried once the socket answers. **Off**: the
    // command answers exit `9` and says that no window is running.
    b(
        "cli.open_spawns",
        "true",
        "Whether \"emt open\" starts a window when none runs.",
    ),
    // ── log ──────────────────────────────────────────────────────────────────
    e(
        "log.level",
        "info",
        &["trace", "debug", "info", "warn", "error"],
        "The lowest level written to the log file.",
    ),
    b("log.file", "true", "Whether the log is written to a file."),
    i("log.max_files", "5", Some(1.0), Some(100.0), "How many log files are kept before the oldest is removed."),
    i(
        "log.max_size_mb",
        "10",
        Some(1.0),
        Some(1024.0),
        "How large the log file may grow, in megabytes, before it is rotated.",
    ),
    b(
        "log.redact_secrets",
        "true",
        "Released versions always redact secrets.",
    ),
    b("log.profile_events", "false", "Whether the log records the latency and the throughput of every transfer."),
    i(
        "log.max_binary_mb",
        "24",
        Some(1.0),
        Some(512.0),
        "The largest the command line's own binary may be, in megabytes.",
    ),
];
