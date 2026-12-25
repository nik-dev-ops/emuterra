//! Part 3 of 4 of the settings table `SPECS`, in table order.

use super::*;

pub(super) const PART_3: &[Spec] = &[
    // ── ssh ──────────────────────────────────────────────────────────────────
    b(
        "ssh.save_passwords",
        "true",
        "MAIN switch: asks the first time, not after that.",
    ),
    b(
        "ssh.offer_save_typed",
        "true",
        "Offer to save an interactive SSH command typed in a local terminal as a session.",
    ),
    l(
        "ssh.typed_ssh_never_hosts",
        "[]",
        "Hosts for which the typed SSH save offer was declined permanently.",
    ),
    e(
        "ssh.password_policy",
        "always",
        &["always", "ask", "never"],
        "The default rule for a typed password on hosts without a choice of their own: \"always\" saves it, \"ask\" asks each time, \"never\" does not save it.",
    ),
    i(
        "ssh.max_auth_attempts",
        "3",
        Some(1.0),
        Some(10.0),
        "How many times the authentication is tried before the session is dropped.",
    ),
    // `0` means "never expire within the process".
    i(
        "ssh.password_cache_idle_s",
        "900",
        Some(0.0),
        Some(1800.0),
        "How long a remembered password stays in this session's memory without being used (0 = for ever).",
    ),
    i(
        "ssh.connect_timeout_ms",
        "15000",
        Some(100.0),
        Some(600000.0),
        "Connection-establishment timeout.",
    ),
    i(
        "ssh.connection_attempts",
        "1",
        Some(1.0),
        Some(20.0),
        "How many times a connection is tried before it is reported as failed.",
    ),
    b("ssh.auto_reconnect", "false", "Reconnect a dropped session on its own, keeping its tab open."),
    i(
        "ssh.reconnect_base_ms",
        "500",
        Some(50.0),
        Some(60000.0),
        "The first wait before a dropped session is tried again, in milliseconds.",
    ),
    i(
        "ssh.reconnect_max_ms",
        "8000",
        Some(500.0),
        Some(600000.0),
        "The longest wait between two attempts to reconnect, in milliseconds.",
    ),
    i(
        "ssh.keepalive_interval_secs",
        "30",
        Some(0.0),
        Some(3600.0),
        "How often the session is kept alive, in seconds; 0 turns it off.",
    ),
    i(
        "ssh.keepalive_retries",
        "3",
        Some(0.0),
        Some(100.0),
        "How many unanswered keepalives are sent before the session is dropped.",
    ),
    b("ssh.store_known_hosts", "true", "Whether a host key that is not known yet is written to the known-hosts file."),
    e(
        "ssh.host_key_changed",
        "ask",
        &["ask", "accept-and-log"],
        "What to do when a host's key changed.",
    ),
    s(
        "ssh.accept_and_log_hosts",
        "",
        "The hosts, by exact name, for which accept-and-log is allowed; every other host asks.",
    ),
    b(
        "ssh.allow_legacy_algorithms_per_host",
        "true",
        "Whether a host may use SHA-1, set for that host alone.",
    ),
    e(
        "ssh.legacy_algorithms",
        "auto",
        &["auto", "off", "always"],
        "Whether the weak legacy algorithms are offered to the server.",
    ),
    e(
        "ssh.forward_agent",
        "ask",
        &["no", "ask", "yes"],
        "Whether the agent is forwarded to a remote host.",
    ),
    b(
        "ssh.x11_forwarding",
        "false",
        "Whether the X11 display is forwarded to the remote host.",
    ),
    b("ssh.control_master", "false", "Reuse one authenticated connection for matching terminal sessions, SFTP, and tunnels in this window."),
    b("ssh.sftp_subsystem", "true", "Whether the SFTP subsystem is asked for; false falls back to running sftp."),
    i(
        "ssh.channel_window_size",
        "2097152",
        Some(65536.0),
        Some(67108864.0),
        "The window size the channel asks for, as RFC 4254 says.",
    ),
    b("ssh.compression", "false", "Whether the session is compressed with zlib."),
    i(
        "ssh.io_chunk_bytes",
        "65536",
        Some(4096.0),
        Some(1048576.0),
        "How many bytes are read from and written to the socket at a time.",
    ),
    i(
        "ssh.kbdint.max_exchanges",
        "10",
        Some(1.0),
        Some(50.0),
        "Hard limit (GHSA-g9g7-5cgw-6v28).",
    ),
    i(
        "ssh.kbdint.max_prompts",
        "8",
        Some(1.0),
        Some(50.0),
        "The most question rounds a server may ask during keyboard-interactive login before the attempt is given up.",
    ),
    i(
        "ssh.kbdint.max_prompt_len",
        "1024",
        Some(1.0),
        Some(65536.0),
        "The longest text a keyboard-interactive prompt may carry.",
    ),
    b(
        "ssh.kbdint.reuse_saved_password",
        "true",
        "Use the saved password for kbdint.",
    ),
    // The **wall clock** of one keyboard-interactive attempt.
    //
    // The four limits above bound what a *server* may ask for in one message;
    // this one bounds how long the **dialog** may hold the connect open. A
    // server that answers quickly and asks for ever is exactly the case the
    // exchange limit exists for, and this is the case where the server does
    // not even send a question: the connect would wait for a person who is
    // not there.
    i(
        "ssh.kbdint.total_timeout_s",
        "120",
        Some(5.0),
        Some(3600.0),
        "How long a keyboard-interactive exchange may take before the connect gives up.",
    ),
    // The **depth** of a `ProxyJump` chain.
    //
    // A chain that is deeper is refused **before the first connect** — a cycle
    // is refused the same way — so the number is a bound on what a config may
    // ask for and not on what the program survives.
    i(
        "ssh.jump_max_depth",
        "5",
        Some(1.0),
        Some(16.0),
        "How many jump hosts a \"ProxyJump\" chain may have (a deeper chain is refused \
         before the first connect).",
    ),
    // The kind of key a **rotation** generates. The three names are the ones
    // `emuterra_sshcore::keygen::KeyType` knows, and the two lists are
    // checked against each other by a test
    // (`crates/emuterra-sshcore/tests/keygen_names.rs`) — this crate must not
    // depend on the SSH engine, so the list is written out twice.
    e(
        "ssh.keygen_type",
        "ed25519",
        &["ed25519", "rsa-4096", "ecdsa-p256"],
        "The kind of key a rotation generates.",
    ),
    // A folder's own choice (`[[folder]]` in `bookmarks.toml`) and a run's
    // explicit `--key` both win over this.
    e(
        "ssh.key_scope",
        "group",
        &["group", "host"],
        "Whether the hosts directly in one sidebar folder share one key, or each host has its own.",
    ),
    // The server-keys dialog and `emt key remote`. The bounds keep a
    // connection as root to a very large server from listing everything,
    // and a folder run from opening every host at once.
    i(
        "ssh.remote_keys_max_accounts",
        "500",
        Some(1.0),
        Some(10000.0),
        "How many accounts of a server the server-keys view lists when you are connected as root (the rest is counted, not shown).",
    ),
    i(
        "ssh.remote_keys_backups",
        "5",
        Some(1.0),
        Some(100.0),
        "How many backups of an authorized_keys file Emuterra keeps on the server after an edit (only its own backups are ever removed).",
    ),
    i(
        "ssh.remote_keys_parallel",
        "4",
        Some(1.0),
        Some(32.0),
        "How many hosts of a folder the server-keys preview reads at the same time.",
    ),
    // ── secrets ──────────────────────────────────────────────────────────────
    // Which store the saved passwords go into.
    //
    // The three names are the ones `emuterra_secrets::backend::BackendChoice`
    // knows, and the two lists are checked against each other by a test
    // (`crates/emuterra-secrets/tests/backend.rs`) — the schema crate must not
    // depend on the secrets crate, so the list is written out twice.
    e(
        "secrets.backend",
        "auto",
        &["auto", "keyring", "vault"],
        "Where the saved passwords go: the OS keyring, the encrypted vault file, or \
         whichever of the two this machine can use.",
    ),
    // **The vault's idle auto-lock**. Once unlocked, the key and the decrypted
    // entries stay in memory; after this many seconds without a use the vault
    // locks itself. `0` turns it off. The default is on.
    i(
        "secrets.vault.idle_lock_seconds",
        "900",
        Some(0.0),
        Some(86400.0),
        "How many seconds an unlocked vault may sit unused before it locks itself; 0 never locks it.",
    ),
    // **The remembered master password**: opt-in, per computer. On, the
    // master password is sealed by the platform (DPAPI on Windows, the
    // Secret Service elsewhere) beside the vault and the first unlock of a
    // process needs no question; off forgets the sealed copy at once.
    b(
        "secrets.vault.remember",
        "false",
        "Remember the vault master password on this computer, sealed for this user; turning it off forgets it.",
    ),
    // ── tunnels ──────────────────────────────────────────────────────────────
    s(
        "tunnels.default_bind",
        "127.0.0.1",
        "Bind address; never 0.0.0.0 by default.",
    ),
    i(
        "tunnels.max_parallel",
        "8",
        Some(1.0),
        Some(256.0),
        "How many tunnels at the same time.",
    ),
    b(
        "tunnels.auto_start_on_session",
        "true",
        "Tunnels start with the session.",
    ),
    b("tunnels.reconnect", "true", "Whether a dropped tunnel is opened again on its own."),
    i(
        "tunnels.reconnect_backoff_ms",
        "5000",
        Some(100.0),
        Some(600000.0),
        "Backoff for reopening.",
    ),
    // The ceiling of the reconnect backoff. It is **not** the same number as
    // the backoff's base: the base is the first wait and the ceiling is the
    // longest one, and the delay doubles from the base until it reaches this.
    // The cap is applied **after** the jitter, so the ceiling is on the delay
    // that is really waited.
    i(
        "tunnels.reconnect_max_backoff_ms",
        "300000",
        Some(1000.0),
        Some(3600000.0),
        "The longest the reconnect backoff may wait.",
    ),
    // How many seconds of traffic the panel's sparkline holds. The window is
    // a **count of seconds**, and the seconds with no traffic are zero — a
    // sparkline that leaves a gap lies about the traffic.
    i(
        "tunnels.metrics_window_s",
        "60",
        Some(5.0),
        Some(3600.0),
        "How many seconds of traffic the sparkline holds.",
    ),
    b(
        "tunnels.expose_bind_warning",
        "true",
        "Warn on a bind outside 127.0.0.1.",
    ),
    // How a `-D` proxy authenticates its clients. The default is `none` —
    // **no authentication** — and it is safe only on the loopback: a proxy on
    // a bind outside the loopback without a password is an **open proxy**
    // into the network, and the proxy's own rule refuses it outright, with or
    // without a confirmation. `password` is RFC 1929's user name and password
    // sub-negotiation.
    e(
        "tunnels.socks_auth",
        "none",
        &["none", "password"],
        "How a -D proxy authenticates its clients: none, or a user name and a password.",
    ),
    // How long a tunnel's channel may take to **open**. The bound is on the
    // opening and not on the connection: a channel that opened in time and
    // then carries a slow transfer is not a failure. A channel that does
    // not open in time closes that one socket and the forward keeps
    // listening.
    i(
        "tunnels.connect_timeout_ms",
        "10000",
        Some(100.0),
        Some(600000.0),
        "How long a tunnel's channel may take to open.",
    ),
    // How many connections one tunnel serves **at the same time**. The next
    // accept waits: the backpressure is on the listener's backlog and not on
    // an unbounded list of sockets this program holds.
    i(
        "tunnels.max_connections_per_tunnel",
        "64",
        Some(1.0),
        Some(4096.0),
        "How many connections one tunnel serves at once.",
    ),
    // The address a `-R` tunnel asks the **server** to bind. It is
    // `localhost` — OpenSSH's own meaning of an omitted `-R` bind — and it is
    // the **server's** loopback that counts: the exposure of a remote forward
    // is decided on the far side, and the server's `GatewayPorts` is a
    // setting the program cannot see. A bind outside that loopback needs an
    // explicit confirmation, and `0.0.0.0` is never a default.
    s(
        "tunnels.default_remote_bind",
        "localhost",
        "Bind address on the server for a -R tunnel; never 0.0.0.0 by default.",
    ),
    // ── transfer engine ──────────────────────────────────────────────────────
    e(
        "transfer.profile",
        "auto",
        &["auto", "custom"],
        "Which transfer profile a transfer uses.",
    ),
    i(
        "transfer.max_files",
        "4",
        Some(1.0),
        Some(64.0),
        "Hard ceiling of files in flight.",
    ),
    // The **shared** ceiling: every queue worker the window holds — one per
    // host — moves files out of this one account, so a slow host cannot add
    // to the number of files the machine has in flight at once. It is a
    // ceiling over the hosts, not a second floor: `transfer.parallel_files`
    // stays the per-host floor of the flight, and `transfer.max_files` the
    // per-host ceiling.
    i(
        "transfer.global_max_files",
        "8",
        Some(1.0),
        Some(64.0),
        "Hard ceiling of files in flight across all hosts at once.",
    ),
    // Every file has its own SFTP channel, so these lanes overlap small-file
    // open/write/close round trips; the controller may grow to
    // `transfer.max_files` on a good link.
    i(
        "transfer.parallel_files",
        "3",
        Some(1.0),
        Some(16.0),
        "How many files the queue transfers at the same time.",
    ),
    i(
        "transfer.max_chunks_per_file",
        "1",
        Some(1.0),
        Some(16.0),
        "How many parts of one file are transferred at the same time.",
    ),
    i(
        "transfer.max_channels",
        "8",
        Some(1.0),
        Some(64.0),
        "SFTP channels per session.",
    ),
    // The default is **32** so a fast LAN can keep a useful SFTP window
    // filled even when the server lowers the request size through
    // `limits@openssh.com`. The payload window remains bounded by
    // `pipeline_depth × request_kb`, and each server's advertised limit
    // lowers the request size before any payload is sent. The window does not
    // scale with the file size.
    i(
        "transfer.pipeline_depth",
        "32",
        Some(1.0),
        Some(32.0),
        "Requests in flight per channel.",
    ),
    i(
        "transfer.max_ssh_connections",
        "2",
        Some(1.0),
        Some(8.0),
        "Extra SSH connections.",
    ),
    i(
        "transfer.multiconn.server_budget",
        "2",
        Some(1.0),
        Some(8.0),
        "Extra transports per host.",
    ),
    i(
        "transfer.chunk_size_kb",
        "4096",
        Some(256.0),
        Some(65536.0),
        "Size of each piece a file is split into for transfer, in KiB; larger pieces suit fast links.",
    ),
    i(
        "transfer.small_file_kb",
        "1024",
        Some(1.0),
        Some(65536.0),
        "The size below which a file is transferred as one small job.",
    ),
    i(
        "transfer.stream_threshold_kb",
        "8192",
        Some(256.0),
        Some(1048576.0),
        "The size above which a file is streamed instead of being downloaded first.",
    ),
    i(
        "transfer.max_memory_mb",
        "256",
        Some(16.0),
        Some(8192.0),
        "The most memory the transfers may take, in megabytes.",
    ),
    // The largest SFTP packet this client will read. The check is made
    // **before** the payload is allocated, so a server that declares a
    // length above this is refused instead of given the memory. The range
    // starts at 34 KiB because the smallest packet the protocol has to carry
    // is bigger than that.
    i(
        "transfer.max_packet_kb",
        "256",
        Some(34.0),
        Some(4096.0),
        "Largest SFTP packet this client reads.",
    ),
    // The largest **request** the SFTP client sends. The server's own
    // `limits@openssh.com` may lower it — the client never sends more than
    // the server says it takes — and this is the value in force when the
    // server does not offer the extension. The default was 32 KiB, the
    // minimum OpenSSH's `PROTOCOL` says a server SHOULD accept. At 16 × 128
    // KiB the window is 2 MiB, the same download runs 2.5 MiB/s, and the
    // measured peak process memory did not move (21.2 → 21.5 MiB working
    // set): the client streams to disk and the server caps the size through
    // the extension.
    i(
        "transfer.request_kb",
        "128",
        Some(1.0),
        Some(256.0),
        "Largest SFTP request this client sends.",
    ),
    i(
        "transfer.priority_levels",
        "3",
        Some(1.0),
        Some(8.0),
        "How many priority levels the transfer queue offers; a higher level is served first.",
    ),
    i(
        "transfer.rate_limit_bps",
        "0",
        Some(0.0),
        Some(1000000000.0),
        "The transfer rate limit, in bits per second; 0 means no limit.",
    ),
    e(
        "transfer.rate_limit_scope",
        "session",
        &["session", "global"],
        "Whether the rate limit is per session or shared by all of them.",
    ),
    i(
        "transfer.rate_limit_burst_kb",
        "128",
        Some(0.0),
        Some(4096.0),
        "Burst before the limit.",
    ),
    i(
        "transfer.retry.max_attempts",
        "5",
        Some(0.0),
        Some(50.0),
        "Per file and per chunk.",
    ),
    i(
        "transfer.retry.base_delay_ms",
        "250",
        Some(1.0),
        Some(60000.0),
        "The first wait before a failed transfer is tried again, in milliseconds.",
    ),
    i(
        "transfer.retry.max_delay_ms",
        "30000",
        Some(100.0),
        Some(600000.0),
        "The longest wait between two attempts of a failed transfer, in milliseconds.",
    ),
    f(
        "transfer.retry.jitter",
        "0.2",
        Some(0.0),
        Some(1.0),
        "How much the wait between two attempts is randomised.",
    ),
    e(
        "transfer.verify",
        "length",
        &["off", "length", "remote-hash", "local", "full"],
        "How far a transferred file is verified.",
    ),
    e(
        "transfer.checksum_algo",
        "blake3",
        &["blake3", "crc32"],
        "The checksum algorithm a transfer is verified with (\"blake3\" or \"crc32\"); a settings file that still names the removed \"xxh3\" is read with the default.",
    ),
    b(
        "transfer.atomic_replace",
        "true",
        "Upload via .part + rename.",
    ),
    i(
        "transfer.atomic_replace_space_threshold_mb",
        "10000",
        Some(0.0),
        Some(10485760.0),
        "Skip atomic above this.",
    ),
    i(
        "transfer.journal_interval_ms",
        "1000",
        Some(100.0),
        Some(60000.0),
        "How often transfer progress is written to disk. Queue changes and final states are written immediately; this interval applies to progress updates.",
    ),
    s(
        "transfer.journal_path",
        "",
        "The journal location; empty = the default journal in the cache folder.",
    ),
    i(
        "transfer.dir_cache_entries",
        "4096",
        Some(64.0),
        Some(65536.0),
        "How many directories the listing cache keeps.",
    ),
    i(
        "transfer.dir_cache_ttl_ms",
        "5000",
        Some(0.0),
        Some(3600000.0),
        "How long a directory listing is kept, in milliseconds; 0 means until the server says it changed.",
    ),
    i(
        "transfer.cache_negative_ttl_ms",
        "1000",
        Some(0.0),
        Some(60000.0),
        "Caches \"does not exist\".",
    ),
    b("transfer.cache_strict", "false", "Whether the client asks the server about a file every time, even when the cache knows it."),
    b(
        "transfer.prefetch",
        "true",
        "Background fetching of metadata.",
    ),
    i(
        "transfer.prefetch_batch",
        "64",
        Some(1.0),
        Some(1024.0),
        "How many directory entries are read ahead when a folder transfer is planned.",
    ),
    i(
        "transfer.list_batch_size",
        "256",
        Some(1.0),
        Some(8192.0),
        "How many entries are asked for in one directory listing.",
    ),
    i(
        "transfer.timeout.idle_ms",
        "30000",
        Some(0.0),
        Some(86400000.0),
        "How long a transfer may stand still, in milliseconds; 0 means it never times out.",
    ),
    i(
        "transfer.timeout.stall_ms",
        "15000",
        Some(0.0),
        Some(86400000.0),
        "Disconnect without progress.",
    ),
    i(
        "transfer.timeout.connect_ms",
        "15000",
        Some(0.0),
        Some(600000.0),
        "Connection-establishment timeout.",
    ),
    b("transfer.adaptive.enabled", "true", "Whether the transfer controller adapts to the measured speed."),
    i(
        "transfer.adaptive.min_files",
        "1",
        Some(1.0),
        Some(64.0),
        "The fewest files the adaptive controller is used for.",
    ),
    i(
        "transfer.adaptive.step_up",
        "1",
        Some(1.0),
        Some(16.0),
        "How much the number of parallel streams grows after each healthy interval.",
    ),
    i(
        "transfer.adaptive.interval_ms",
        "2000",
        Some(100.0),
        Some(60000.0),
        "How often the transfer controller looks at the measured speed, in milliseconds.",
    ),
    i(
        "transfer.adaptive.rtt_window",
        "32",
        Some(4.0),
        Some(1024.0),
        "Window for RTT statistics.",
    ),
    i(
        "transfer.auto.rtt_threshold_ms",
        "25",
        Some(0.0),
        Some(10000.0),
        "Above this round-trip time a transfer uses several channels.",
    ),
    i(
        "transfer.auto.multiconn_file_mb",
        "64",
        Some(1.0),
        Some(1048576.0),
        "Files bigger than this use extra SSH connections.",
    ),
    i(
        "transfer.file_list_limit",
        "200000",
        Some(0.0),
        Some(100000000.0),
        "How many entries one directory listing may show.",
    ),
    b(
        "transfer.show_throughput",
        "true",
        "Show the speed in the UI.",
    ),
    b(
        "transfer.confirm_before_overwrite",
        "true",
        "Ask before a transfer replaces a file that already exists at the destination.",
    ),
    // ── The depth of a copied tree ───────────
    //
    // The bound of the **recursive** copy: how many levels below the folder
    // the person named a tree may be. The walk has a **visited set** as well
    // (a link to an ancestor stops it), and this is the other half of the same
    // rule: a tree that is deeper than this is **refused with a reason**
    // instead of being walked for ever.
    i(
        "transfer.max_depth",
        "64",
        Some(1.0),
        Some(1024.0),
        "How many levels a copied tree may be.",
    ),
    // ── SFTP UI ──────────────────────────────────────────────────────────────
    b("sftp.hidden_files", "true", "List files whose names start with a dot in the file panel."),
    e(
        "sftp.double_click_action",
        "preview",
        &["preview", "download", "ask"],
        "What a double click on a remote file does.",
    ),
    e(
        "sftp.default_sort",
        "name",
        &["name", "size", "date", "type"],
        "The column the remote file list is sorted by.",
    ),
    e(
        "sftp.view_mode",
        "details",
        &["details", "list", "large-icons"],
        "How the remote file list is drawn.",
    ),
    s(
        "sftp.local_start_dir",
        "~",
        "Starting directory on the left.",
    ),
    e(
        "sftp.remote_start_dir",
        "cwd",
        &["cwd", "home", "/"],
        "The directory an SFTP session starts in.",
    ),
    e(
        "sftp.copy_mode",
        "prompt",
        &["prompt", "overwrite", "skip", "rename", "newer", "resume"],
        "What happens when the destination file exists. \"newer\" replaces it only when the source is newer; \"resume\" continues a shorter destination file (a transfer to or from a server).",
    ),
    b(
        "sftp.preserve_attributes",
        "false",
        "Keep permissions and times.",
    ),
    b("sftp.follow_symlinks", "false", "Open the target of a symbolic link instead of the link itself when browsing and transferring."),
    b("sftp.show_owner", "true", "Whether the owner of a remote file is shown as its id and its name."),
    // ── The edit of a remote file ──────────
    //
    // `sftp.editor` — the program that opens the **private copy** of a remote
    // file. **Empty means the operating system's own opener** (the same door
    // `crates/emuterra-ui/src/urls.rs` uses), and the setting holds a
    // **program** and not a command line: the copy is the only argument, so
    // there is nothing to quote and nothing to inject.
    s(
        "sftp.editor",
        "",
        "The program that edits a remote file (empty uses the system's own opener).",
    ),
    // `sftp.edit_poll_ms` — how often the copy's time is looked at. There is
    // **no file-watcher package**, so the edit polls; the
    // bound keeps the poll from becoming a spin and keeps it from feeling
    // like nothing happens.
    i(
        "sftp.edit_poll_ms",
        "1000",
        Some(200.0),
        Some(60000.0),
        "How often the edited file is looked at, in milliseconds.",
    ),
    // ── The Files tab ───────────────────────
    //
    // A key is added by the task that **reads** it and never before, and this
    // is that task: the Files tab reads both.
    //
    // `sftp.download_dir` — where a download lands. **Empty means *ask***:
    // a program that chose a folder by itself would put a file where the
    // person did not say.
    s("sftp.download_dir", "", "Where a download lands (empty asks)."),
    // `sftp.transfer_mode` — `binary` or `ascii`. The **binary** mode is the
    // default because SFTP v3 has no text mode and the bytes are the bytes;
    // the ASCII mode is a client-side line-ending conversion and it says what
    // it costs. `sftp.mode` — how the remote side is reached.
    // `auto` asks for the SFTP subsystem and falls back to SCP over `exec`
    // only when the server **refuses** the subsystem; `sftp` never falls
    // back; `scp` never asks for SFTP. A bookmark may pin it.
    e(
        "sftp.mode",
        "auto",
        &["auto", "sftp", "scp"],
        "How the remote side is reached: SFTP, SCP, or SFTP with an SCP fallback.",
    ),
    e(
        "sftp.transfer_mode",
        "binary",
        &["binary", "ascii"],
        "\"binary\" copies bytes unchanged; \"ascii\" converts line endings in transit.",
    ),
    // ── The browser follows the shell's `cd` ───
    //
    // The switch that decides whether the pane follows the working directory the
    // **terminal** reports (`OSC 7`).
    b(
        "sftp.follow_terminal_cwd",
        "true",
        "Follow the working directory the terminal reports.",
    ),
    // ── The text diff's bound ────
    //
    // The bound above which a file is **not** compared as text.
    i(
        "sftp.diff_text_max_kb",
        "1024",
        Some(1.0),
        Some(65536.0),
        "The largest file compared as text (the text diff).",
    ),
    // ── The file pane's keys ────
    k(
        "sftp.copy_key",
        "f5",
        "The sequence that copies the selection to the other pane."),
    k(
        "sftp.move_key",
        "f6",
        "The sequence that moves the selection to the other pane."),
    k(
        "sftp.rename_key",
        "f2",
        "The sequence that renames the entry under the cursor."),
    k(
        "sftp.new_folder_key",
        "ctrl+shift+n",
        "The sequence that makes a new folder."),
    k(
        "sftp.delete_key",
        "delete",
        "The sequence that deletes the selection."),
    k(
        "sftp.refresh_key",
        "ctrl+r",
        "The sequence that asks the server for the listing again."),
    k(
        "sftp.hidden_key",
        "ctrl+h",
        "The sequence that shows or hides the hidden entries."),
    k(
        "sftp.select_all_key",
        "ctrl+a",
        "The sequence that selects every row."),
    // The invert key is a binding **with a rule of its own**: it holds a
    // sequence, and it may **not** hold the palette's chord. The palette is
    // `global`, `global` overlaps `files`, and a chord two features may both be
    // given is a chord nobody can rebind.
    k_with(
        "sftp.invert_key",
        "ctrl+i",
        invert_sequence,
        "The sequence that selects everything that is not selected; it may not be the AI \
         palette's chord, which is global and overlaps this context."),
    k(
        "sftp.filter_key",
        "ctrl+f",
        "The sequence that filters the list by name."),
    k(
        "sftp.path_key",
        "ctrl+l",
        "The sequence that edits the full path."),
    k(
        "sftp.parent_key",
        "backspace",
        "The sequence that goes to the parent directory."),
    k(
        "sftp.sync_key",
        "f9",
        "The sequence that syncs the pane with the other one."),
    // The **sorting**: the column headings were reachable with the mouse only
    // — the click sorted the pane and the sort was remembered, and no key did
    // it. `F4` is the key the pane's own family uses (`F2` renames, `F5`
    // copies, `F6` moves, `F9` syncs) and it is free everywhere else.
    k(
        "sftp.sort_key",
        "ctrl+f4",
        "The sequence that sorts the listing by the next column and direction."),
    // The Commander keys of the Files page (Files redesign, part 7).
    k(
        "sftp.page_new_folder_key",
        "f7",
        "The sequence that makes a new folder in the Files page's focused pane (Commander)."),
    k(
        "sftp.page_delete_key",
        "f8",
        "The sequence that deletes the selection in the Files page's focused pane (Commander)."),
    k(
        "sftp.select_next_key",
        "insert",
        "The sequence that selects the entry under the cursor and moves down."),
    // ── The sidebar browser's toolbar and path box (Files second pass, parts 1–2) ──
    //
    // The keys of the actions the sidebar toolbar gained, and the path box's
    // drop-down. All are bindings with a grammar, for the reason every `*_key`
    // is one.
    k(
        "sftp.download_key",
        "ctrl+d",
        "The sequence that downloads the selection."),
    k(
        "sftp.upload_key",
        "ctrl+u",
        "The sequence that uploads files into the current folder."),
    k(
        "sftp.new_file_key",
        "shift+f4",
        "The sequence that makes a new empty file in the current folder."),
    k(
        "sftp.copy_path_key",
        "ctrl+shift+c",
        "The sequence that copies the full paths of the selection (the folder when nothing is selected)."),
    k(
        "sftp.path_to_terminal_key",
        "ctrl+enter",
        "The sequence that types the quoted paths of the selection at the terminal prompt, without Enter."),
    k(
        "sftp.path_menu_key",
        "alt+down",
        "The sequence that opens the drop-down of the path box."),
    // How many folders the path box remembers per host, newest first. 0 turns
    // the memory off (and forgets what was kept).
    i(
        "sftp.path_history",
        "10",
        Some(0.0),
        Some(100.0),
        "How many visited folders the path box remembers per host (0 = none).",
    ),
    // The transfer confirmation: whether a download, upload or move asks where
    // it goes first, and whether the transfer then runs in the queue in the
    // background. Use sudo: the browser's SFTP channel runs `sudo -n --
    // <sftp-server>`. The host's own toggle (in the state file) overrides the
    // first key; a password is never a setting.
    b(
        "sftp.use_sudo",
        "false",
        "Run the browser's SFTP channel through sudo on every host that has no switch of its own.",
    ),
    s(
        "sftp.sudo_server_paths",
        "/usr/lib/openssh/sftp-server,/usr/libexec/openssh/sftp-server,/usr/lib/ssh/sftp-server,/usr/libexec/sftp-server",
        "The sftp-server programs tried for sudo, in order, comma separated.",
    ),
    b(
        "sftp.confirm_transfer",
        "true",
        "Ask where a download, upload or move goes, with its settings, before it starts.",
    ),
    b(
        "sftp.transfer_background",
        "true",
        "Run a confirmed transfer in the queue in the background, and keep working meanwhile.",
    ),
    // The queue's own controls: the ceiling on the bytes that move and what
    // happens when the queue has finished.
    i(
        "transfer.speed_limit_kib",
        "0",
        Some(0.0),
        Some(10000000.0),
        "The ceiling on the bytes the transfer queue moves, in KiB per second; 0 means no limit.",
    ),
    e(
        "transfer.when_done",
        "nothing",
        &["nothing", "close_session", "notify"],
        "What happens when the transfer queue has finished: nothing, close the session, or show a notification.",
    ),
    // The columns of the sidebar browser and of the Files page's panes: the
    // visible ones, in order, as a comma-separated list of `name`, `size`,
    // `modified`, `permissions`, `owner` and `type`. `name` is always shown.
    // Widths and the sort are remembered in the state file.
    s(
        "sftp.columns_sidebar",
        "name,size,modified",
        "The columns the sidebar browser shows, in order: name, size, modified, permissions, owner, type.",
    ),
    s(
        "sftp.columns_page",
        "name,size,modified,type",
        "The columns the Files page's panes show, in order: name, size, modified, type.",
    ),
    // ── The file pane's copy and paste ──
    //
    // `Ctrl+C` and `Ctrl+V` are **new claims** on two keys the schema left free. So
    // the terminal's `Ctrl+C` stays the child's interrupt, and a pane's `Ctrl+C`
    // copies.
    //
    // The *text* selection inside a pane.
    k(
        "sftp.copy_selection_key",
        "ctrl+c",
        "The sequence that puts the selection's paths on the clipboard."),
    k(
        "sftp.paste_key",
        "ctrl+v",
        "The sequence that puts the clipboard's paths into the pane."),
    // ── parallel exec ────────────────────────────────────────────────────────
    i(
        "parallel.default_parallel",
        "4",
        Some(1.0),
        Some(64.0),
        "How many hosts are run on at the same time by default.",
    ),
    i(
        "parallel.default_timeout_ms",
        "30000",
        Some(0.0),
        Some(3600000.0),
        "How long a run may take, in milliseconds; 0 means it may run as long as it needs.",
    ),
    b(
        "parallel.kill_on_failure",
        "false",
        "In a parallel run, cancel the commands still running on other hosts as soon as one host fails.",
    ),
    b("parallel.collect_stdout", "true", "Whether the output of each host is collected."),
    i(
        "parallel.max_hosts",
        "500",
        Some(1.0),
        Some(100000.0),
        "The most hosts one selection may hold.",
    ),
    i(
        "parallel.confirm_above",
        "10",
        Some(0.0),
        Some(100000.0),
        "A run over this many hosts needs a second Run; 0 = always confirm.",
    ),
    i(
        "parallel.output_limit_bytes",
        "1048576",
        Some(0.0),
        Some(1073741824.0),
        "Output limit per host.",
    ),
    // ── macros ──────────────────────────────────────────────────────────────
    s(
        "macro.directory",
        "",
        "The directory the macro files live in; empty = <config>/macros.",
    ),
    i(
        "macro.wait_timeout_ms",
        "30000",
        Some(100.0),
        Some(600000.0),
        "How long a wait for a text may last when the step names no timeout.",
    ),
    i(
        "macro.max_call_depth",
        "8",
        Some(1.0),
        Some(64.0),
        "How many calls a macro may nest before the playback refuses it.",
    ),
    b(
        "macro.record_mouse",
        "true",
        "Record the mouse gestures as well as the keys.",
    ),
];
