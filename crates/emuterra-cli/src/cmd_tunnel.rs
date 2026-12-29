//! `emt tunnel ls | add | rm | start | status`.
//!
//! ## What it is
//!
//! ```text
//! emt tunnel ls [--json]
//! emt tunnel add --name NAME (-L|-R|-D) SPEC HOST [--expose]
//! emt tunnel rm NAME
//! emt tunnel start NAME [--expose]
//! emt tunnel status NAME
//! ```
//!
//! The **specification** is OpenSSH's own spelling — `[bind:]port:host:hostport` for `-L` and `-R`,
//! and `[bind:]port` for the SOCKS5 proxy of `-D` — and the **host** is the alias of the session
//! the tunnel rides.
//!
//! ## Where the tunnels live
//!
//! Two places, **one shape**: the ad-hoc tunnels of `tunnels.toml`, **beside** `bookmarks.toml`,
//! and the tunnels a **bookmark** carries in its own `[[bookmark.tunnels]]` table. The listing
//! names **both** and says which is which, because a tunnel that rides a bookmark is removed with
//! `emt bookmark edit` and not with `emt tunnel rm`.
//!
//! The **host** of an ad-hoc tunnel is written in the entry's `host` key: the
//! stored tunnel (`bookmarks::TunnelSpec`) is the shape a **bookmark** uses,
//! and a bookmark's host is the bookmark itself — so the host of a tunnel that
//! stands on its own has to be written down, and the conversion
//! ([`emuterra_tunnels::convert::from_stored`]) takes it as an **argument**
//! for exactly that reason.
//!
//! ## The exit codes
//!
//! | Code | Meaning |
//! |---|---|
//! | `0` | the command did what it was asked |
//! | `2` | a usage fault — a specification that does not parse, a bind outside the loopback without `--expose` |
//! | `5` | there is no tunnel of that name |
//! | `7` | a **port conflict** — the tunnel's port is taken |
//! | `8` | the tunnels file could not be written, or the stored tunnel cannot be run |
//! | `130` | interrupted (`SIGINT`) |
//!
//! ## `start` runs in the **foreground**
//!
//! It holds the tunnel until `SIGINT` (`130`) or `SIGTERM` (`0`), the way `ssh -N` does. There is
//! **no** `--daemon` and **no** `--pidfile`, and a tunnel the **window** owns is not
//! visible from the shell until the window serves the IPC.
//!
//! ## The two refusals that are not about the syntax
//!
//! * **A bind outside the loopback** is refused without `--expose`: a tunnel there is a service on
//!   the network, and the question is a person's answer. The refusal is the tunnels crate's own
//!   [`emuterra_tunnels::bind_ok`] — the panel and the command cannot say two different things
//!   about one bind. A **SOCKS5 proxy** outside the loopback **without a password** is refused
//!   **outright** (the crate's own [`emuterra_tunnels::check_proxy_bind`]): an open proxy into a
//!   private network is not a question, and **no confirmation changes that**.
//! * **A port that is taken** is exit `7`: the port is checked **before** the
//!   tunnel is opened, so the exit code is chosen from the **check** and not
//!   from the English of a message. A port that is taken **between** the
//!   check and the bind is the one case the check cannot see, and the
//!   failure then answers `1` with the driver's own reason.
//!
//! ## Why the credential store is opened late
//!
//! The store is **selected** when the command starts and **read** when a credential is actually
//! wanted: a tunnel that authenticates with a key must not ask anybody for the master password of a
//! vault.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use clap::Subcommand;
use emuterra_core::chain::Hop;
use emuterra_core::connect::LegacyRule;
use emuterra_core::host_key::{HostKeyDecider, KnownHostsVerifier};
use emuterra_core::kbdint::{KbdIntOptions, KbdIntSource};
use emuterra_core::passphrase::KeyringPassphraseSource;
use emuterra_core::password::{KeyringPasswordSource, PasswordAsker, SessionCache};
use emuterra_core::target::{ConfigTargetResolver, ConnectTarget, TargetProvider};
use emuterra_core::{
    AddKeysPolicy, CoreSocksVerifier, HostConnections, RuntimeError, SshTunnelDriver, SystemClock,
    TunnelRuntime,
};
use emuterra_secrets::SecretStore;
use emuterra_session::bookmarks::{Bookmark, TunnelSpec as StoredTunnel};
use emuterra_session::tunnels_file::{tunnels_file_beside, TunnelStore};
use emuterra_session::Settings;
use emuterra_tunnels::model::TunnelKind;

use crate::{Ctx, EXIT_CONFIG, EXIT_GENERAL, EXIT_NOT_FOUND, EXIT_OK, EXIT_TUNNEL, EXIT_USAGE};

/// How long the command waits between two steps of the runtime.
///
/// A tenth of a second is short enough for a failure to be noticed at the
/// second it is due and long enough that an idle tunnel costs nothing. It is
/// the **wait for the interrupt** that is bounded by it, so a tunnel that
/// nobody stops keeps running for ever — and the command notices a signal
/// within a tenth of a second.
const POLL: Duration = Duration::from_millis(100);

/// The commands of `emt tunnel`.
#[derive(Debug, Subcommand)]
pub enum TunnelAction {
    /// List the tunnels that are stored — of the file and of the bookmarks
    Ls,
    /// Store a tunnel
    #[command(
        override_usage = "emt tunnel add --name <NAME> (-L | -R | -D) [--expose] <SPEC> <HOST>",
        after_help = "Exactly one of -L, -R or -D is needed; the specification alone is refused.\n\
                      Examples:\n  \
                      emt tunnel add --name db -L 15432:localhost:5432 web-1\n  \
                      emt tunnel add --name proxy -D 1080 web-1"
    )]
    Add {
        /// The name of the tunnel
        #[arg(long, value_name = "NAME")]
        name: String,
        /// A local forward (`-L`): a listener here, a channel there
        #[arg(short = 'L', conflicts_with_all = ["remote", "dynamic"])]
        local: bool,
        /// A remote forward (`-R`): the server listens, this program carries
        #[arg(short = 'R', conflicts_with_all = ["local", "dynamic"])]
        remote: bool,
        /// A SOCKS5 proxy (`-D`): the client names its own target
        #[arg(short = 'D', conflicts_with_all = ["local", "remote"])]
        dynamic: bool,
        /// The specification — `[bind:]port:host:hostport` (`[bind:]port` for `-D`)
        #[arg(value_name = "SPEC")]
        spec: String,
        /// The host the tunnel rides — the alias of the session
        #[arg(value_name = "HOST")]
        host: String,
        /// The bind is outside the loopback and that is what is wanted
        #[arg(long)]
        expose: bool,
    },
    /// Remove a stored tunnel
    Rm {
        /// The name of the tunnel
        name: String,
    },
    /// Run a tunnel in the foreground, until it is interrupted
    Start {
        /// The name of the tunnel
        name: String,
        /// The bind is outside the loopback and that is what is wanted
        #[arg(long)]
        expose: bool,
    },
    /// Stop a tunnel of the running window (only with `--window`)
    Stop {
        /// The name or the id of the tunnel
        name: String,
    },
    /// Show a stored tunnel and whether its port is free now
    Status {
        /// The name of the tunnel
        name: String,
    },
}

/// Runs one command of `emt tunnel`.
pub fn run(ctx: &Ctx, action: &TunnelAction) -> u8 {
    match action {
        TunnelAction::Ls => ls(ctx),
        TunnelAction::Add {
            name,
            local,
            remote,
            dynamic,
            spec,
            host,
            expose,
        } => add(
            ctx,
            name,
            kind_of(*local, *remote, *dynamic),
            spec,
            host,
            *expose,
        ),
        TunnelAction::Rm { name } => rm(ctx, name),
        TunnelAction::Start { name, expose } => start(ctx, name, *expose),
        TunnelAction::Status { name } => status(ctx, name),
        TunnelAction::Stop { .. } => {
            eprintln!(
                "✗ {}\n  {}",
                crate::i18n::t("cmd.tunnel.stop-needs-window"),
                crate::i18n::t("cmd.tunnel.stop-needs-window-how")
            );
            2
        }
    }
}

// ── the kind ────────────────────────────────────────────────────────────────

/// The kind the flags name — and the refusal of a command that names none or
/// two.
fn kind_of(local: bool, remote: bool, dynamic: bool) -> Option<TunnelKind> {
    match (local, remote, dynamic) {
        (true, false, false) => Some(TunnelKind::Local),
        (false, true, false) => Some(TunnelKind::Remote),
        (false, false, true) => Some(TunnelKind::Dynamic),
        _ => None,
    }
}

/// The word the **file** spells the kind with.
fn kind_word(kind: TunnelKind) -> &'static str {
    kind.as_str()
}

/// Whether a tunnel of this kind may bind this address.
///
/// The two rules are the tunnels crate's **own** — and they are two rules
/// because they are two facts:
///
/// * a **local** forward (`-L`) and a **remote** forward (`-R`) bind the
///   loopback unless the person says otherwise, and saying otherwise is a
///   confirmation;
/// * a **SOCKS5 proxy** (`-D`) outside the loopback **without a password**
///   is refused **outright** — an open proxy into a private network is not a
///   question, and **no confirmation changes that**.
///
/// The refusals are the crate's, so the panel and the command cannot say two
/// different things about one bind.
fn bind_may_bind(
    kind: TunnelKind,
    bind: &str,
    settings: &Settings,
    expose: bool,
) -> Result<(), String> {
    if kind == TunnelKind::Dynamic {
        let auth = emuterra_tunnels::SocksAuth::from_settings(settings);
        return emuterra_tunnels::check_proxy_bind(bind, auth, expose)
            .map_err(|refusal| refusal.reason);
    }
    emuterra_tunnels::bind_ok(bind, expose)
}

// ── the store ───────────────────────────────────────────────────────────────

/// The path of the tunnels file — **beside** the bookmarks file.
///
/// A command that was given `--bookmarks /somewhere/bookmarks.toml` looks for
/// `/somewhere/tunnels.toml`, which is where the person would look for it.
fn tunnels_file(ctx: &Ctx) -> PathBuf {
    match &ctx.bookmarks_path {
        Some(path) => tunnels_file_beside(path),
        None => emuterra_session::Paths::resolve().tunnels_file(),
    }
}

/// The store of the ad-hoc tunnels.
fn tunnel_store(ctx: &Ctx) -> Result<TunnelStore, String> {
    let settings_path = ctx.settings_path.clone().ok_or_else(|| {
        "cannot determine the settings path; pass --config with the path to settings.toml"
            .to_string()
    })?;
    Ok(TunnelStore::with_settings(tunnels_file(ctx), settings_path))
}

/// The bookmarks — and the tunnels they carry.
fn bookmarks(ctx: &Ctx) -> Result<Vec<Bookmark>, String> {
    let path = ctx.bookmarks_path.clone().ok_or_else(|| {
        "cannot determine the bookmarks path; pass --bookmarks with the path to bookmarks.toml"
            .to_string()
    })?;
    let settings_path = ctx.settings_path.clone().ok_or_else(|| {
        "cannot determine the settings path; pass --config with the path to settings.toml"
            .to_string()
    })?;
    let store = emuterra_session::bookmarks::BookmarkStore::with_settings(path, settings_path);
    store.load().map_err(|error| error.to_string())
}

/// Where a stored tunnel came from.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Source {
    /// The ad-hoc tunnels of `tunnels.toml`.
    File,
    /// A bookmark's own tunnels.
    Bookmark(String),
}

impl Source {
    /// The source as a **word** — for a line of text and for the JSON.
    fn label(&self) -> String {
        match self {
            Source::File => "tunnels.toml".to_string(),
            Source::Bookmark(name) => name.clone(),
        }
    }
}

/// A stored tunnel, with the host it rides and where it came from.
#[derive(Debug, Clone)]
struct Found {
    /// The tunnel as it is stored.
    stored: StoredTunnel,
    /// The host it rides — the alias of the session.
    host: String,
    /// Where it came from.
    source: Source,
}

/// Every stored tunnel — of the file first, then of the bookmarks.
fn every_tunnel(ctx: &Ctx) -> Result<Vec<Found>, String> {
    let mut found = Vec::new();
    let store = tunnel_store(ctx)?;
    for stored in store.tunnels().map_err(|error| error.to_string())? {
        // The host of an ad-hoc tunnel is written in its own entry: the
        // stored shape is the one a **bookmark** uses, and a bookmark's host
        // is the bookmark itself.
        let host = stored
            .passthrough
            .get(HOST_KEY)
            .and_then(|value| value.as_str())
            .unwrap_or_default()
            .to_string();
        found.push(Found {
            stored,
            host,
            source: Source::File,
        });
    }
    for bookmark in bookmarks(ctx)? {
        let host = bookmark
            .alias
            .clone()
            .unwrap_or_else(|| bookmark.name.clone());
        for stored in bookmark.tunnels {
            found.push(Found {
                stored,
                host: host.clone(),
                source: Source::Bookmark(bookmark.name.clone()),
            });
        }
    }
    Ok(found)
}

/// The key of the **host** in an ad-hoc tunnel's entry.
const HOST_KEY: &str = "host";

/// The tunnel of that name — the file first, then the bookmarks.
fn find_tunnel(ctx: &Ctx, name: &str) -> Result<Option<Found>, String> {
    Ok(every_tunnel(ctx)?
        .into_iter()
        .find(|found| found.stored.name == name))
}

// ── `ls` ────────────────────────────────────────────────────────────────────

/// `emt tunnel ls`.
fn ls(ctx: &Ctx) -> u8 {
    let found = match every_tunnel(ctx) {
        Ok(found) => found,
        Err(message) => return fault(&message, EXIT_CONFIG),
    };
    if ctx.json {
        let tunnels: Vec<serde_json::Value> = found
            .iter()
            .map(|entry| {
                serde_json::json!({
                    "name": entry.stored.name,
                    "kind": entry.stored.kind,
                    "host": entry.host,
                    "bind": entry.stored.bind,
                    "port": entry.stored.local_port,
                    "target_host": entry.stored.remote_host,
                    "target_port": entry.stored.remote_port,
                    "source": entry.source.label(),
                })
            })
            .collect();
        let document = serde_json::json!({ "tunnels": tunnels });
        println!(
            "{}",
            serde_json::to_string_pretty(&document).unwrap_or_default()
        );
        return EXIT_OK;
    }
    if found.is_empty() {
        println!("{}", crate::i18n::t("cmd.tunnel.none"));
        return EXIT_OK;
    }
    let mut rows: Vec<[String; 6]> = Vec::with_capacity(found.len());
    for entry in &found {
        rows.push([
            entry.stored.name.clone(),
            entry.stored.kind.clone(),
            entry.host.clone(),
            entry.stored.bind.clone(),
            entry.stored.local_port.to_string(),
            entry.source.label(),
        ]);
    }
    print_rows(&["NAME", "KIND", "HOST", "BIND", "PORT", "SOURCE"], &rows);
    EXIT_OK
}

/// Prints the rows under their headings, in columns.
fn print_rows(headings: &[&str], rows: &[[String; 6]]) {
    let mut widths: Vec<usize> = headings
        .iter()
        .map(|heading| crate::table::width(heading))
        .collect();
    for row in rows {
        for (index, cell) in row.iter().enumerate() {
            if crate::table::width(cell) > widths[index] {
                widths[index] = crate::table::width(cell);
            }
        }
    }
    let line = |cells: &[String]| -> String {
        let mut text = String::new();
        for (index, cell) in cells.iter().enumerate() {
            if index + 1 == cells.len() {
                text.push_str(cell);
            } else {
                text.push_str(cell);
                for _ in crate::table::width(cell)..widths[index] + 2 {
                    text.push(' ');
                }
            }
        }
        text.trim_end().to_string()
    };
    let head: Vec<String> = headings.iter().map(|heading| heading.to_string()).collect();
    println!("{}", line(&head));
    for row in rows {
        println!("{}", line(row));
    }
}

// ── `add` ───────────────────────────────────────────────────────────────────

/// `emt tunnel add`.
fn add(
    ctx: &Ctx,
    name: &str,
    kind: Option<TunnelKind>,
    spec: &str,
    host: &str,
    expose: bool,
) -> u8 {
    let Some(kind) = kind else {
        return fault(
            "✗ say which kind of tunnel: -L, -R or -D (the specification alone is not enough)\n  \
             emt tunnel add --name NAME -L [bind:]port:host:hostport HOST\n",
            EXIT_USAGE,
        );
    };
    let name = name.trim();
    let host = host.trim();
    if name.is_empty() {
        return fault("✗ the tunnel needs a name\n", EXIT_USAGE);
    }
    if host.is_empty() {
        return fault("✗ the tunnel needs the host it rides\n", EXIT_USAGE);
    }
    let settings = match ctx.settings_lenient() {
        Ok(settings) => settings,
        Err(error) => return fault(&format!("✗ {error}\n"), error.exit_code()),
    };
    let parsed = match parse_spec(kind, spec) {
        Ok(parsed) => parsed,
        Err(message) => return fault(&format!("✗ {message}\n"), EXIT_USAGE),
    };

    // The **bind**: what the person wrote, or the schema's own default.
    //
    // The default is read out of the schema and not written here, and the
    // **effective** bind is what is stored — so the file says what will
    // happen and not what was left out.
    let default_bind = settings.str_or_default("tunnels.default_bind").to_string();
    let bind = match &parsed.bind {
        Some(bind) => bind.clone(),
        None => default_bind.clone(),
    };
    if let Err(message) = bind_may_bind(kind, &bind, &settings, expose) {
        return fault(&format!("✗ {message}\n"), EXIT_USAGE);
    }

    let store = match tunnel_store(ctx) {
        Ok(store) => store,
        Err(message) => return fault(&format!("✗ {message}\n"), EXIT_CONFIG),
    };
    let existing = match store.tunnels() {
        Ok(existing) => existing,
        Err(error) => return fault(&format!("✗ {error}\n"), EXIT_CONFIG),
    };
    if existing.iter().any(|stored| stored.name == name) {
        return fault(
            &format!(
                "✗ the tunnel `{name}` is already there\n  \
                 `tunnel add` never overwrites — remove it first:\n  \
                 emt tunnel rm {name}\n"
            ),
            EXIT_CONFIG,
        );
    }

    // A host the ssh config and the bookmarks do not know is **warned about**,
    // not refused: the tunnel may be stored before the host is, and a
    // `user@host` or an address is always a host. `tunnel start` is what
    // needs it to resolve.
    if !ctx.quiet && !host_is_resolvable(ctx, host) {
        eprintln!(
            "{}",
            crate::i18n::t_with("cmd.tunnel.unknown-host", &[("host", host)])
        );
    }

    let mut passthrough = std::collections::BTreeMap::new();
    passthrough.insert(HOST_KEY.to_string(), toml::Value::String(host.to_string()));
    let stored = StoredTunnel {
        name: name.to_string(),
        kind: kind_word(kind).to_string(),
        bind,
        local_port: parsed.port,
        remote_host: parsed.target_host,
        remote_port: parsed.target_port,
        autostart: false,
        label: String::new(),
        exit_on_failure: false,
        gateway_ports: false,
        socks_user: String::new(),
        passthrough,
    };
    match store.save_tunnel(stored) {
        Ok(_) => {
            println!("{name}");
            EXIT_OK
        }
        Err(error) => fault(&format!("✗ {error}\n"), EXIT_CONFIG),
    }
}

/// Whether `host` is something a tunnel can ride: an alias of the ssh config,
/// a bookmark (by name or alias), a `user@host` or an address.
fn host_is_resolvable(ctx: &Ctx, host: &str) -> bool {
    if let Ok(path) = crate::resolve_ssh_config(ctx.ssh_config.as_deref()) {
        if crate::cmd_transfer::host_is_known(&path, ctx.bookmarks_path.as_deref(), host) {
            return true;
        }
    }
    bookmarks(ctx).is_ok_and(|all| {
        all.iter()
            .any(|b| b.name == host || b.alias.as_deref() == Some(host))
    })
}

/// What the person wrote, as the three numbers and the two words of a tunnel.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Parsed {
    /// The bind, when the specification named one.
    bind: Option<String>,
    /// The port of the listener.
    port: u16,
    /// The host the far end connects to — empty for a SOCKS5 proxy.
    target_host: String,
    /// The port the far end connects to — `0` for a SOCKS5 proxy.
    target_port: u16,
}

/// Parses OpenSSH's own spelling of a forward.
///
/// `[bind:]port:host:hostport` for `-L` and `-R`, and `[bind:]port` for the
/// SOCKS5 proxy of `-D`. An IPv6 bind is written **in brackets** —
/// `[::1]:15432:localhost:5432` — because a bare `::1` cannot be told from
/// the fields around it.
fn parse_spec(kind: TunnelKind, spec: &str) -> Result<Parsed, String> {
    let spec = spec.trim();
    if spec.is_empty() {
        return Err("the specification is empty".to_string());
    }
    match kind {
        TunnelKind::Dynamic => {
            let (bind, rest) = split_leading_bind(spec)?;
            let (bind, port_text) = match (bind, rest.split(':').count()) {
                (Some(bind), 1) => (Some(bind), rest),
                (None, 1) => (None, rest),
                (None, 2) => {
                    let mut fields = rest.splitn(2, ':');
                    let bind = fields.next().unwrap_or_default().to_string();
                    (Some(bind), fields.next().unwrap_or_default())
                }
                _ => {
                    return Err(format!(
                        "`{spec}` is not a specification\n  \
                         the form of a proxy is [bind:]port"
                    ))
                }
            };
            let port = parse_port(port_text)?;
            if port == 0 {
                return Err("a proxy needs a port of its own".to_string());
            }
            Ok(Parsed {
                bind,
                port,
                target_host: String::new(),
                target_port: 0,
            })
        }
        TunnelKind::Local | TunnelKind::Remote => {
            let (bind, rest) = split_leading_bind(spec)?;
            let fields: Vec<&str> = rest.split(':').map(str::trim).collect();
            let (bind, fields): (Option<String>, Vec<&str>) = match (bind, fields.len()) {
                (Some(bind), 3) => (Some(bind), fields),
                (None, 3) => (None, fields),
                (None, 4) => {
                    let mut fields = fields;
                    let bind = fields.remove(0).to_string();
                    (Some(bind), fields)
                }
                _ => {
                    return Err(format!(
                        "`{spec}` is not a specification\n  \
                         the form is [bind:]port:host:hostport — a bind outside the loopback \
                         needs --expose"
                    ))
                }
            };
            let port = parse_port(fields[0])?;
            let target_host = fields[1].to_string();
            if target_host.is_empty() {
                return Err("the specification names no target host".to_string());
            }
            let target_port = parse_port(fields[2])?;
            if kind == TunnelKind::Local && port == 0 {
                return Err("a local forward needs a port of its own".to_string());
            }
            if target_port == 0 {
                return Err("the target of a forward needs a port".to_string());
            }
            Ok(Parsed {
                bind,
                port,
                target_host,
                target_port,
            })
        }
    }
}

/// Splits a **bracketed** bind off the front of the specification.
///
/// A bind in brackets is the only way an IPv6 address can be written, because
/// a bare `::1` and the fields around it cannot be told apart.
fn split_leading_bind(spec: &str) -> Result<(Option<String>, &str), String> {
    let Some(rest) = spec.strip_prefix('[') else {
        return Ok((None, spec));
    };
    let Some(end) = rest.find(']') else {
        return Err(format!(
            "`{spec}` has a bracket that is never closed\n  \
             a bind in brackets is written [address]:port"
        ));
    };
    let bind = rest[..end].to_string();
    let tail = &rest[end + 1..];
    let Some(tail) = tail.strip_prefix(':') else {
        return Err(format!(
            "`{spec}` has no colon after the bind\n  \
             a bind in brackets is written [address]:port"
        ));
    };
    Ok((Some(bind), tail))
}

/// A port, and the refusal of a port that is not one.
fn parse_port(text: &str) -> Result<u16, String> {
    let text = text.trim();
    text.parse::<u16>()
        .map_err(|_| format!("`{text}` is not a port"))
}

// ── `rm` ────────────────────────────────────────────────────────────────────

/// `emt tunnel rm`.
fn rm(ctx: &Ctx, name: &str) -> u8 {
    let name = name.trim();
    let store = match tunnel_store(ctx) {
        Ok(store) => store,
        Err(message) => return fault(&format!("✗ {message}\n"), EXIT_CONFIG),
    };
    let existing = match store.tunnels() {
        Ok(existing) => existing,
        Err(error) => return fault(&format!("✗ {error}\n"), EXIT_CONFIG),
    };
    if !existing.iter().any(|stored| stored.name == name) {
        // A tunnel that rides a **bookmark** is removed with the bookmark:
        // the answer says where it is, so the person is not left looking.
        if let Ok(bookmarks) = bookmarks(ctx) {
            for bookmark in bookmarks {
                if bookmark.tunnels.iter().any(|stored| stored.name == name) {
                    return fault(
                        &format!(
                            "✗ the tunnel `{name}` rides the bookmark `{}`\n  \
                             it is removed with the bookmark:\n  \
                             emt bookmark edit {}\n",
                            bookmark.name, bookmark.name
                        ),
                        EXIT_NOT_FOUND,
                    );
                }
            }
        }
        return fault(
            &format!("✗ there is no tunnel named `{name}`\n"),
            EXIT_NOT_FOUND,
        );
    }
    match store.remove_tunnel(name) {
        Ok(_) => {
            println!("{name}");
            EXIT_OK
        }
        Err(error) => fault(&format!("✗ {error}\n"), EXIT_CONFIG),
    }
}

// ── `status` ────────────────────────────────────────────────────────────────

/// `emt tunnel status`.
fn status(ctx: &Ctx, name: &str) -> u8 {
    let found = match find_tunnel(ctx, name) {
        Ok(Some(found)) => found,
        Ok(None) => {
            return fault(
                &format!("✗ there is no tunnel named `{name}`\n"),
                EXIT_NOT_FOUND,
            )
        }
        Err(message) => return fault(&format!("✗ {message}\n"), EXIT_CONFIG),
    };
    let stored = &found.stored;
    let target = if stored.kind == "dynamic" {
        String::new()
    } else {
        format!("{}:{}", stored.remote_host, stored.remote_port)
    };
    // The port's state is **asked once**: the check binds the port and lets
    // it go, and asking twice would be two chances for another process to
    // take it between the two.
    let free = port_is_free(&stored.kind, &stored.bind, stored.local_port);
    let state = port_state(&stored.kind, stored.local_port, free);
    if ctx.json {
        let document = serde_json::json!({
            "name": stored.name,
            "kind": stored.kind,
            "host": found.host,
            "bind": stored.bind,
            "port": stored.local_port,
            "target_host": stored.remote_host,
            "target_port": stored.remote_port,
            "source": found.source.label(),
            "port_free": free,
            "port_state": state,
        });
        println!(
            "{}",
            serde_json::to_string_pretty(&document).unwrap_or_default()
        );
    } else {
        println!(
            "{}:   {}",
            crate::i18n::t("cmd.tunnel.field.name"),
            stored.name
        );
        println!(
            "{}:   {}",
            crate::i18n::t("cmd.tunnel.field.kind"),
            stored.kind
        );
        println!(
            "{}:   {}",
            crate::i18n::t("cmd.tunnel.field.host"),
            found.host
        );
        println!(
            "{}:   {}",
            crate::i18n::t("cmd.tunnel.field.bind"),
            stored.bind
        );
        println!(
            "{}:   {}",
            crate::i18n::t("cmd.tunnel.field.port"),
            stored.local_port
        );
        if !target.is_empty() {
            println!("{}: {}", crate::i18n::t("cmd.tunnel.field.target"), target);
        }
        println!(
            "{}: {}",
            crate::i18n::t("cmd.tunnel.field.source"),
            found.source.label()
        );
        println!("{}:  {state}", crate::i18n::t("cmd.tunnel.field.state"));
    }
    // A port that is taken is a **conflict**.
    if free {
        EXIT_OK
    } else {
        EXIT_TUNNEL
    }
}

/// Whether the tunnel's port is free **now**.
///
/// The check is made on the **loopback**: a bind outside it would open the
/// port to the network for the length of the check, and a tunnel that is
/// bound to every interface holds the loopback's port too.
fn port_is_free(kind: &str, bind: &str, port: u16) -> bool {
    if kind == "remote" || port == 0 {
        // The port of a `-R` tunnel is the **server's**, and the program cannot
        // see it: the server chooses it when the specification says `0`.
        return true;
    }
    let address = if emuterra_tunnels::is_loopback(bind) {
        bind.trim()
    } else {
        "127.0.0.1"
    };
    match TcpListener::bind((address, port)) {
        Ok(listener) => {
            drop(listener);
            true
        }
        Err(_) => false,
    }
}

/// The port's state, as a word.
fn port_state(kind: &str, port: u16, free: bool) -> &'static str {
    if kind == "remote" {
        return "the server's port — the program cannot see it";
    }
    if port == 0 {
        return "the operating system chooses it";
    }
    if free {
        "free"
    } else {
        "in use"
    }
}

// ── `start` ─────────────────────────────────────────────────────────────────

/// `emt tunnel start`.
fn start(ctx: &Ctx, name: &str, expose: bool) -> u8 {
    let settings = match ctx.settings_lenient() {
        Ok(settings) => settings,
        Err(error) => return fault(&format!("✗ {error}\n"), error.exit_code()),
    };
    let found = match find_tunnel(ctx, name) {
        Ok(Some(found)) => found,
        Ok(None) => {
            return fault(
                &format!("✗ there is no tunnel named `{name}`\n"),
                EXIT_NOT_FOUND,
            )
        }
        Err(message) => return fault(&format!("✗ {message}\n"), EXIT_CONFIG),
    };
    if found.host.trim().is_empty() {
        return fault(
            &format!(
                "✗ the tunnel `{name}` names no host\n  \
                 the host it rides is written in the `host` key of its entry\n"
            ),
            EXIT_CONFIG,
        );
    }
    let spec = match emuterra_tunnels::convert::from_stored(&found.stored, &found.host) {
        Ok(spec) => spec,
        Err(error) => {
            return fault(&format!("✗ {error}\n"), EXIT_CONFIG);
        }
    };
    let default_bind = settings.str_or_default("tunnels.default_bind").to_string();
    let bind = spec.effective_bind(&default_bind).to_string();
    if let Err(message) = bind_may_bind(spec.kind, &bind, &settings, expose) {
        return fault(&format!("✗ {message}\n"), EXIT_USAGE);
    }
    let socks_user = found.stored.socks_user.clone();

    // The **port conflict** is found **before** the tunnel is opened, so the
    // exit code is chosen from the check and not from the English of a
    // message.
    if !port_is_free(spec.kind.as_str(), &bind, spec.port) {
        return fault(
            &format!(
                "✗ the port {} is already in use\n  \
                 the tunnel `{name}` cannot bind it\n",
                spec.port
            ),
            EXIT_TUNNEL,
        );
    }

    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            return fault(
                &format!("✗ the runtime could not be built: {error}\n"),
                EXIT_GENERAL,
            )
        }
    };
    runtime.block_on(hold(ctx, settings, spec, name, expose, &socks_user))
}

/// Opens the tunnel and holds it until the program is interrupted.
async fn hold(
    ctx: &Ctx,
    settings: Settings,
    spec: emuterra_tunnels::model::TunnelSpec,
    name: &str,
    expose: bool,
    socks_user: &str,
) -> u8 {
    let config_path = match crate::resolve_ssh_config(ctx.ssh_config.as_deref()) {
        Ok(path) => path,
        Err(message) => return fault(&format!("✗ {message}\n"), EXIT_CONFIG),
    };
    let store: Arc<dyn SecretStore> =
        crate::store::selected(ctx, Arc::new(crate::store::TtyUnlocker::from_stdin())).store;
    let provider = Arc::new(
        TunnelProvider::new(&settings, Arc::clone(&store), ctx.bookmarks_path.clone())
            .with_timeout_override(ctx.timeout),
    );
    let connections = match HostConnections::new(
        Arc::new(
            ConfigTargetResolver::new(config_path).with_saved_hosts(ctx.bookmarks_path.clone()),
        ),
        provider,
    ) {
        Ok(connections) => Arc::new(connections),
        Err(error) => return fault(&format!("✗ {error}\n"), EXIT_GENERAL),
    };
    let verifier = Arc::new(CoreSocksVerifier::new(Arc::clone(&store), name, socks_user));
    let driver = SshTunnelDriver::new(connections, &settings, verifier);
    // The **same driver**, kept here: the tunnel's password is committed on
    // the tunnels' own worker, and the verdict has to be said out loud. The
    // driver's copy answers it, and the runtime's copy drives the tunnel.
    let driver: Arc<dyn emuterra_core::TunnelDriver> = driver;
    let mut runtime = TunnelRuntime::new(&settings, Arc::clone(&driver), Arc::new(SystemClock));
    let id = match runtime.add(spec.clone()) {
        Ok(id) => id,
        Err(error) => return fault(&format!("✗ {error}\n"), EXIT_CONFIG),
    };
    match runtime.start(id, expose).await {
        Ok(()) => {}
        Err(RuntimeError::Refused(error)) => {
            return fault(&format!("✗ {error}\n"), EXIT_USAGE);
        }
        Err(RuntimeError::Failed(failure)) => {
            return fault(&format!("✗ {failure}\n"), EXIT_GENERAL);
        }
    }
    eprintln!(
        "emuterra: {}",
        crate::i18n::t_with(
            "cmd.tunnel.up",
            &[
                ("name", name),
                (
                    "host",
                    spec.effective_bind(settings.str_or_default("tunnels.default_bind")),
                ),
                ("port", &spec.port.to_string()),
            ],
        )
    );
    wait_for_the_end(&mut runtime, name, &driver).await
}

/// Waits for the interrupt, and keeps the runtime's step going.
///
/// The step is what the **reconnect rule** lives in: a tunnel whose
/// connection dropped is tried again after a delay that doubles — and a
/// **permanent** failure is not tried again at all.
async fn wait_for_the_end(
    runtime: &mut TunnelRuntime,
    name: &str,
    driver: &Arc<dyn emuterra_core::TunnelDriver>,
) -> u8 {
    #[cfg(unix)]
    {
        let mut interrupt =
            match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::interrupt()) {
                Ok(signal) => signal,
                Err(error) => {
                    return fault(
                        &format!("✗ the interrupt could not be watched: {error}\n"),
                        EXIT_GENERAL,
                    )
                }
            };
        let mut terminate =
            match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
                Ok(signal) => signal,
                Err(error) => {
                    return fault(
                        &format!("✗ the interrupt could not be watched: {error}\n"),
                        EXIT_GENERAL,
                    )
                }
            };
        loop {
            runtime.tick().await;
            crate::say_password_reports(driver.password_reports());
            if tokio::time::timeout(POLL, interrupt.recv()).await.is_ok() {
                eprintln!(
                    "emuterra: {}",
                    crate::i18n::t_with("cmd.tunnel.stopped", &[("name", name)])
                );
                return crate::EXIT_INTERRUPTED;
            }
            if tokio::time::timeout(POLL, terminate.recv()).await.is_ok() {
                eprintln!(
                    "emuterra: {}",
                    crate::i18n::t_with("cmd.tunnel.stopped", &[("name", name)])
                );
                return EXIT_OK;
            }
        }
    }
    #[cfg(not(unix))]
    {
        loop {
            runtime.tick().await;
            crate::say_password_reports(driver.password_reports());
            if tokio::time::timeout(POLL, tokio::signal::ctrl_c())
                .await
                .is_ok()
            {
                eprintln!(
                    "emuterra: {}",
                    crate::i18n::t_with("cmd.tunnel.stopped", &[("name", name)])
                );
                return crate::EXIT_INTERRUPTED;
            }
        }
    }
}

// ── the provider ────────────────────────────────────────────────────────────

/// The provider of a tunnel's host: the trust decision, the password and the
/// passphrase — made **together**.
///
/// The **same** pieces `emt ssh` uses, over the same store and the same
/// host-key verifier: a tunnel that opens a channel to a host must trust that
/// host exactly as a session does.
///
/// It is `pub(crate)` because the **session's** forwards use it too: a
/// forward that runs for the life of a session asks for its host's password
/// through the **same** rules the session does — one trust decision and one
/// password flow, not two.
pub(crate) struct TunnelProvider {
    /// The credential store.
    store: Arc<dyn SecretStore>,
    /// The trust decision.
    decider: Arc<dyn HostKeyDecider>,
    /// The design's promise that a password given once is not asked for
    /// again.
    cache: Arc<SessionCache>,
    /// Whether a password may be remembered.
    policy: emuterra_core::password::PasswordPolicy,
    /// The design's limits.
    kbdint: KbdIntOptions,
    /// `ssh.store_known_hosts` — whether the store may be written at all.
    store_known_hosts: bool,
    /// Who is offered the legacy algorithms.
    legacy: LegacyRule,
    /// `ssh.max_auth_attempts`.
    max_auth_attempts: u8,
    /// `ssh.connect_timeout_ms`, or the global `--timeout`.
    connect_timeout: std::time::Duration,
    /// Where the secrets are read from — the terminal.
    input: Arc<Mutex<Box<dyn Read + Send>>>,
    /// Whether that place is a terminal.
    is_terminal: bool,
    /// Where the prompts go — a **message**, and messages go to stderr.
    notes: Arc<Mutex<dyn FnMut(String) + Send>>,
}

impl TunnelProvider {
    /// The global `--timeout` (milliseconds) replaces the setting.
    pub(crate) fn with_timeout_override(mut self, timeout_ms: Option<u64>) -> Self {
        if let Some(milliseconds) = timeout_ms {
            self.connect_timeout = emuterra_core::connect::flag_timeout(milliseconds);
        }
        self
    }

    /// The **cache** of the caller's own session.
    pub(crate) fn with_cache(mut self, cache: Arc<SessionCache>) -> Self {
        self.cache = cache;
        self
    }

    /// The **trust decision** of the caller — the window's or the CLI's own.
    pub(crate) fn with_decider(mut self, decider: Arc<dyn HostKeyDecider>) -> Self {
        self.decider = decider;
        self
    }

    /// The provider over the store, the settings and the terminal.
    pub(crate) fn new(
        settings: &Settings,
        store: Arc<dyn SecretStore>,
        bookmarks: Option<PathBuf>,
    ) -> Self {
        let input: Arc<Mutex<Box<dyn Read + Send>>> =
            Arc::new(Mutex::new(Box::new(std::io::stdin())));
        let notes: Arc<Mutex<dyn FnMut(String) + Send>> = Arc::new(Mutex::new({
            let stderr = std::io::stderr();
            move |line: String| {
                let mut stderr = stderr.lock();
                let _ = writeln!(stderr, "{line}");
            }
        }));
        Self {
            store,
            decider: Arc::new(
                crate::host_key_tty::TtyDecider::from_stdin()
                    .with_policy(crate::host_key_tty::changed_key_policy(settings))
                    .with_opt_in_hosts(crate::host_key_tty::changed_key_opt_in_hosts(settings)),
            ),
            cache: Arc::new(SessionCache::new(Duration::from_secs(
                settings
                    .num_or_default("ssh.password_cache_idle_s")
                    .max(0.0) as u64,
            ))),
            policy: emuterra_core::password::policy_from_settings(settings),
            kbdint: KbdIntOptions {
                limits: emuterra_core::kbdint::limits_from_settings(settings),
                reuse_saved_password: settings.bool_or_default("ssh.kbdint.reuse_saved_password"),
            },
            store_known_hosts: settings.bool_or_default("ssh.store_known_hosts"),
            legacy: LegacyRule::from_settings(settings, bookmarks),
            max_auth_attempts: emuterra_core::connect::max_auth_attempts_from_settings(settings),
            connect_timeout: emuterra_core::connect::connect_timeout_from_settings(settings),
            input,
            is_terminal: crate::store::stdin_is_a_terminal(),
            notes,
        }
    }
}

/// A reader that takes the **shared** reader's lock for the length of a read.
///
/// The password, the keyboard-interactive answer and the passphrase all come
/// from the same terminal, and a buffered reader that ate the next line would
/// eat a secret.
struct SharedReader {
    inner: Arc<Mutex<Box<dyn Read + Send>>>,
}

impl Read for SharedReader {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let mut guard = self
            .inner
            .lock()
            .map_err(|_| std::io::Error::other("the reader's lock is poisoned"))?;
        guard.read(buf)
    }
}

impl TargetProvider for TunnelProvider {
    fn legacy_algorithms(
        &self,
        target: &ConnectTarget,
        _resolved: &emuterra_sshconf::ResolvedHost,
    ) -> bool {
        self.legacy.allows(&target.name)
    }

    fn max_auth_attempts(&self) -> u8 {
        self.max_auth_attempts
    }

    fn connect_timeout(&self) -> std::time::Duration {
        self.connect_timeout
    }

    fn hop(&self, _target: &ConnectTarget, resolved: &emuterra_sshconf::ResolvedHost) -> Hop {
        let verifier = Arc::new(KnownHostsVerifier::new(
            resolved,
            self.store_known_hosts,
            Arc::clone(&self.decider),
        ));
        let key_just_accepted = {
            let verifier = Arc::clone(&verifier);
            move || verifier.accepted_new_key()
        };
        let asker = Arc::new(crate::cmd_key::TerminalAsker::new(
            &resolved.alias,
            Box::new(SharedReader {
                inner: Arc::clone(&self.input),
            }),
            self.is_terminal,
            false,
            self.policy.remembers_by_default(),
            Arc::clone(&self.notes),
        ));
        let (source, outcome) = KeyringPasswordSource::new(
            Arc::clone(&self.store),
            self.policy,
            Arc::clone(&self.cache),
            asker as Arc<dyn PasswordAsker>,
            Arc::new(key_just_accepted),
        );
        let responder = KbdIntSource::new(
            Arc::clone(&self.store),
            Arc::clone(&self.cache),
            Arc::new(crate::kbdint::TtyKbdInt::new(
                Box::new(SharedReader {
                    inner: Arc::clone(&self.input),
                }),
                self.is_terminal,
                false,
            )),
            self.kbdint,
            emuterra_core::kbdint::KbdIntPersistence {
                policy: self.policy,
                outcome: Some(outcome.clone()),
            },
            &resolved.hostname,
            resolved.port,
            &resolved.user,
        );
        let passphrases = KeyringPassphraseSource::new(
            Arc::clone(&self.store),
            self.policy,
            Arc::new(crate::passphrase::TtyPassphrase::new(
                Box::new(SharedReader {
                    inner: Arc::clone(&self.input),
                }),
                self.is_terminal,
                false,
            )),
        );
        Hop {
            host_key: verifier,
            passwords: Box::new(source),
            kbdint: Some(Box::new(responder)),
            passphrases: Some(Box::new(passphrases)),
            agent_forward: None,
            agent_add: None,
            add_keys: AddKeysPolicy::No,
            outcome: Some(outcome),
        }
    }
}

// ── the fault ───────────────────────────────────────────────────────────────

/// A fault: a message on stderr and a code.
fn fault(message: &str, code: u8) -> u8 {
    eprint!("{message}");
    let _ = std::io::stderr().flush();
    code
}

#[cfg(test)]
mod legacy_tests {
    use super::*;

    /// `ssh.legacy_algorithms = always` reaches a connect of the command line.
    #[test]
    fn the_provider_offers_the_legacy_algorithms_the_setting_asks_for() {
        let mut settings = Settings::default();
        settings
            .set("ssh.legacy_algorithms", "always")
            .expect("the schema takes it");
        let store: Arc<dyn SecretStore> = Arc::new(emuterra_secrets::MemoryStore::new());
        let provider = TunnelProvider::new(&settings, store, None);
        let host = emuterra_sshconf::ResolvedHost::literal("192.0.2.10", None, None);
        assert!(provider.legacy_algorithms(&ConnectTarget::named("192.0.2.10"), &host));
    }
}
