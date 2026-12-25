use crate::cmd_hosts::{not_found, suggest};
use crate::{load_ssh_config, resolve_ssh_config, Ctx, EXIT_CONFIG, EXIT_OK};
use emuterra_session::syntax::{effective_syntax, SyntaxSource};
use emuterra_sshconf::chain::{chain_text, validate_chain, ConfigResolver};
use emuterra_sshconf::{resolve_with, ParsedConfig, ResolveOpts, ResolvedHost};

/// `emt show HOST` — the resolved profile with the origin of every value.
///
/// This is the "why" of a UI in the terminal: the user sees that `Port 22` came
/// from the `Host *` block in `~/.ssh/config:2` and not from an assumption of the
/// application.
pub fn run(ctx: &Ctx, alias: &str) -> u8 {
    let path = match resolve_ssh_config(ctx.ssh_config.as_deref()) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("✗ {e}");
            return EXIT_CONFIG;
        }
    };
    let (cfg, opts) = load_ssh_config(&path);

    // The list of known aliases has to see the included files too, otherwise
    // `show` would say "no host named" for any host from `~/.ssh/config.d/*`.
    let report = cfg.scan_all(&opts);
    // The config **in hand**: the path, the parsed config, the resolution's
    // options and the walk above. The rows below and the key and the password
    // read it, so the file is walked **once**.
    let config = emuterra_session::hosts::ConfigInHand {
        path: &path,
        parsed: &cfg,
        opts: &opts,
        report: &report,
    };
    let known = report
        .hosts
        .iter()
        .flat_map(|b: &emuterra_sshconf::HostBlock| b.patterns.iter())
        .filter(|p| emuterra_sshconf::is_concrete_alias(p));
    if !known.clone().any(|a| a == alias) {
        return not_found(alias, suggest(alias, known.map(|s| s.as_str())));
    }

    let h = resolve_with(&cfg, alias, &opts);

    // `default → settings → bookmark`, and the **runtime** layer is not here
    // — it is a pane's own choice, made in the window and never written
    // down.
    let (syntax_name, syntax_source) = the_effective_syntax(ctx, alias);

    if ctx.json {
        let mut origins = serde_json::Map::new();
        for (k, o) in &h.origins {
            origins.insert(
                k.clone(),
                serde_json::json!({
                    "file": o.file.display().to_string(),
                    "line": o.line,
                    "block": o.block,
                }),
            );
        }
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "alias": h.alias,
                "hostname": h.hostname,
                "port": h.port,
                "user": h.user,
                "identity_files": h.identity_files,
                "identities_only": h.identities_only,
                "auth": format!("{:?}", h.auth).to_lowercase(),
                "pubkey_auth": h.pubkey_auth,
                "password_prompts": h.password_prompts,
                "strict_host_key_checking": format!("{:?}", h.strict_host_key_checking).to_lowercase(),
                "forward_agent": h.forward_agent.as_str(),
                "add_keys_to_agent": h.add_keys_to_agent,
                "proxy_jump": h.proxy_jump.iter().map(|hop| serde_json::json!({
                    "user": hop.user,
                    "host": hop.host,
                    "port": hop.port,
                    "label": hop.label(),
                })).collect::<Vec<_>>(),
                "proxy_command": h.proxy_command,
                "known_hosts_files": h.known_hosts_files,
                "kex": h.kex,
                "host_keys": h.host_keys,
                "ciphers": h.ciphers,
                "macs": h.macs,
                "syntax": {
                    "name": syntax_name,
                    "source": syntax_source.as_str(),
                },
                "key": the_key_in_json(ctx, alias, &config),
                "origins": origins,
                "diagnostics": h.diagnostics.iter().map(|d| format!("{d:?}")).collect::<Vec<_>>(),
            }))
            .unwrap_or_default()
        );
        return EXIT_OK;
    }

    println!("{alias}");

    // The displayed names are human; the origin is looked up under the name of
    // the **directive** (as written in the config, only lowercased) — matching
    // them by similarity is impossible, so the (label, directive) pair is
    // explicit.
    let origin_of = |directive: &str| {
        h.origins
            .get(&directive.to_ascii_lowercase())
            .map(|o| format!("  \u{2190} {}:{}", o.file.display(), o.line))
            .unwrap_or_else(|| "  \u{2190} default".to_string())
    };
    let row = |label: &str, directive: &str, v: String| {
        println!("  {label:<24} {v}{}", origin_of(directive));
    };

    row("hostname", "HostName", h.hostname.clone());
    row("port", "Port", h.port.to_string());
    row("user", "User", h.user.clone());
    row(
        "auth",
        "PreferredAuthentications",
        format!("{:?}", h.auth).to_lowercase(),
    );
    // The methods of `PreferredAuthentications` that this build does **not**
    // implement — said **here**, because a person who reads their profile must
    // learn that the method their config names is not in force. Without the
    // note, the row above is a method list that quietly lost a member.
    for method in unsupported_auth_methods(&h) {
        println!(
            "    {}",
            crate::i18n::t_with(
                "cmd.show.note",
                &[(
                    "note",
                    &emuterra_sshconf::unsupported::unsupported_auth_sentence(&method),
                )]
            )
        );
    }
    row(
        "identity_files",
        "IdentityFile",
        if h.identity_files.is_empty() {
            "\u{2014}".into()
        } else {
            h.identity_files.join(", ")
        },
    );
    row(
        "host key checking",
        "StrictHostKeyChecking",
        format!("{:?}", h.strict_host_key_checking).to_lowercase(),
    );
    row(
        "password prompts",
        "NumberOfPasswordPrompts",
        h.password_prompts.to_string(),
    );
    row(
        "forward agent",
        "ForwardAgent",
        h.forward_agent.as_str().to_string(),
    );
    row(
        "add keys to agent",
        "AddKeysToAgent",
        h.add_keys_to_agent
            .clone()
            .unwrap_or_else(|| "no".to_string()),
    );

    // The **chain**: the hops, in the order they are used, and the reason a
    // chain that is refused is named **here** and not only when a connect
    // is attempted — a person who reads their profile should learn that the
    // chain is a cycle without opening a session to find out.
    let (chain_line, chain_note) = the_chain(ctx, &h, &cfg, &opts);
    row("proxy jump", "ProxyJump", chain_line);
    if let Some(note) = chain_note {
        println!(
            "    {}",
            crate::i18n::t_with("cmd.show.note", &[("note", &note)])
        );
    }
    // A `ProxyCommand` is **reported**, not ignored: this build does not run a
    // program out of the config, and a chain the person believes is in force
    // and is not is the fault this row exists to prevent.
    if let Some(command) = &h.proxy_command {
        row(
            "proxy command",
            "ProxyCommand",
            crate::i18n::t_with("cmd.show.not-supported", &[("what", command)]),
        );
    }

    // The **key** and the **password**.
    //
    // The two rows come from `emuterra_core::host_details`, which is the
    // **same** function the window's host panel uses.
    for line in the_key_and_the_password(ctx, alias, &config) {
        println!("  {line}");
    }

    // The **syntax highlighting definition**, and the layer it came from.
    //
    // The other rows print a `file:line` because the ssh config says where a
    // value came from; this one prints a **layer** instead, because a syntax
    // definition comes from the settings file or from a bookmark and neither
    // of those has a line to point at.
    println!(
        "  {:<24} {}",
        crate::i18n::t("cmd.show.syntax-label"),
        crate::i18n::t_with(
            "cmd.show.syntax-row",
            &[("syntax", &syntax_name), ("source", syntax_source.as_str())]
        )
    );
    if !emuterra_session::syntax::is_known(&syntax_name) {
        println!(
            "    {}",
            crate::i18n::t_with("cmd.show.syntax-unknown", &[("name", &syntax_name)])
        );
    }

    if h.kex.iter().any(|k| k.ends_with("-sha1"))
        || h.ciphers.iter().any(|c| c.contains("3des"))
        || h.host_keys.iter().any(|k| k == "ssh-rsa")
    {
        println!("\n  {}", crate::i18n::t("cmd.show.legacy"));
        for (label, list) in [
            (crate::i18n::t("cmd.show.kex"), &h.kex),
            (crate::i18n::t("cmd.show.host-keys"), &h.host_keys),
            (crate::i18n::t("cmd.show.ciphers"), &h.ciphers),
            (crate::i18n::t("cmd.show.macs"), &h.macs),
        ] {
            let weak: Vec<&str> = list
                .iter()
                .filter(|a| a.ends_with("-sha1") || a.contains("3des") || *a == "ssh-rsa")
                .map(|s| s.as_str())
                .collect();
            if !weak.is_empty() {
                println!(
                    "    {}",
                    crate::i18n::t_with(
                        "cmd.show.weak",
                        &[("label", &label), ("names", &weak.join(", "))]
                    )
                );
            }
        }
    }
    EXIT_OK
}

/// The authentication methods of this host's config that this build does
/// **not** implement — the names, in the order the config wrote them.
///
/// They come out of the **diagnostics** the resolution carries, so the note
/// this prints and the note `emt validate` prints are the same fact.
fn unsupported_auth_methods(host: &ResolvedHost) -> Vec<String> {
    host.diagnostics
        .iter()
        .filter_map(|d| match d {
            emuterra_sshconf::Diagnostic::UnsupportedAuthMethod { method, .. } => {
                Some(method.clone())
            }
            _ => None,
        })
        .collect()
}

/// The chain of the host, and the note when it is refused.
///
/// The chain is **validated**, not only read: the row shows the hops in the
/// order they are used, and a chain that is refused says why. The
/// validation is the same one `emt connect --dry-run` does — the same
/// function, so the two commands cannot disagree about a chain.
fn the_chain(
    ctx: &Ctx,
    host: &ResolvedHost,
    parsed: &ParsedConfig,
    opts: &ResolveOpts,
) -> (String, Option<String>) {
    if host.proxy_jump.is_empty() {
        return ("\u{2014}".to_string(), None);
    }
    let resolver = ConfigResolver::new(parsed.clone(), opts.clone());
    // The bound comes from **the one loader**, so a `--profile` that raises it
    // raises it here too. A fault (a profile that is not there) is the
    // schema's own default — the chain is still shown, and the fault is
    // reported by the program before the command runs.
    let max_depth = crate::jump_max_depth(ctx).unwrap_or_else(|_| {
        emuterra_session::defaults::default_i64("ssh.jump_max_depth").max(1) as usize
    });
    match validate_chain(host, &resolver, max_depth) {
        Ok(chain) => (chain_text(&chain), None),
        Err(error) => {
            // The **spellings** — the hops as they were written — because the
            // chain that could not be built has no resolved hops to show.
            let written = host
                .proxy_jump
                .iter()
                .map(|hop| hop.label())
                .collect::<Vec<_>>()
                .join(" \u{2192} ");
            (written, Some(error.to_string()))
        }
    }
}

/// The key in use, and whether a password is saved — as the lines `emt
/// show` prints.
///
/// ## Why these rows are behind the `trust` feature
///
/// The **fingerprint** is a SHA-256 over the key's bytes and the **saved
/// password** lives in the credential store: the first needs the SSH stack
/// (`russh`) and the second needs the keyring. Both are behind the `trust`
/// feature, and the default build is measured at **47 packages** against a
/// bound of **58** — `russh` alone would take it to 165
/// (`crates/emuterra-cli/tests/budget.rs`).
///
/// So the **shipped** build (the one with `trust`) prints both, and the fast
/// build says in one line that it cannot answer — the same precedent
/// `cmd_password.rs` sets with *"this build of Emuterra has no `password`
/// command"*.
#[cfg(feature = "trust")]
fn the_key_and_the_password(
    ctx: &Ctx,
    alias: &str,
    config: &emuterra_session::hosts::ConfigInHand<'_>,
) -> Vec<String> {
    let bookmarks = ctx
        .bookmarks_path
        .clone()
        .unwrap_or_else(|| emuterra_session::paths::Paths::resolve().bookmarks_file());
    // The store is **chosen** by `secrets.backend` and is **not** prepared
    // here: `show` is a report, and a report must not ask a person for a
    // master password. A vault that is locked says so in the note beside the
    // answer — "there is no saved password" and "the store could not be read"
    // are different facts.
    let selected = crate::store::selected(
        ctx,
        std::sync::Arc::new(crate::store::TtyUnlocker::from_stdin()),
    );
    // The **config is passed down, not read again**: `run` parsed the file two
    // rows above, and the answer below needs the same file.
    key_and_password_lines_with(alias, config, &bookmarks, selected.store.as_ref())
}

/// The key in use, and whether a password is saved — as the lines `emt
/// show` prints.
///
/// ## Why the store is an **argument**
///
/// Because a test must not read the person's own keyring: the read is a side
/// effect on the user's machine (and on macOS it can open a dialog), and the
/// test's own `MemoryStore` is the only store a test may touch. The
/// **product's** store is what [`the_key_and_the_password`] hands over.
#[cfg(feature = "trust")]
pub fn key_and_password_lines(
    alias: &str,
    ssh_config: &std::path::Path,
    bookmarks: &std::path::Path,
    store: &dyn emuterra_secrets::SecretStore,
) -> Vec<String> {
    let (parsed, opts) = crate::load_ssh_config(ssh_config);
    let report = parsed.scan_all(&opts);
    let config = emuterra_session::hosts::ConfigInHand {
        path: ssh_config,
        parsed: &parsed,
        opts: &opts,
        report: &report,
    };
    key_and_password_lines_with(alias, &config, bookmarks, store)
}

/// The same lines, from the config **the caller has already parsed**.
///
/// This is the door `emt show` goes through, and the reason it exists is
/// the row `cli_show_warm`: one command read the 200-host fixture three times
/// (its own resolution, the host browser, and the browser's fault report) for
/// rows that are all about **one** file. The parse is done once, in `run`, and
/// handed down.
#[cfg(feature = "trust")]
pub fn key_and_password_lines_with(
    alias: &str,
    config: &emuterra_session::hosts::ConfigInHand<'_>,
    bookmarks: &std::path::Path,
    store: &dyn emuterra_secrets::SecretStore,
) -> Vec<String> {
    use emuterra_core::host_details::host_details_with;

    let details = match host_details_with(alias, config, bookmarks, store, None) {
        Ok(d) => d,
        Err(e) => return vec![format!("{:<24} {e}", "key")],
    };

    let mut lines = Vec::new();
    for identity in &details.identities {
        lines.push(format!(
            "{:<24} {}  {}  {}",
            "key",
            identity.path.display(),
            identity.algorithm.as_deref().unwrap_or("unknown"),
            identity
                .fingerprint_sha256
                .as_deref()
                .unwrap_or(identity.note.as_deref().unwrap_or("unknown"))
        ));
    }
    if details.identities.is_empty() {
        lines.push(format!("{:<24} no identity file", "key"));
    }
    // The **note** beside the answer: "there is no saved password" and "the
    // store could not be read" are different facts, and only the second one
    // has a remedy.
    let mut saved = if details.password_saved {
        "yes".to_string()
    } else {
        "no".to_string()
    };
    if let Some(note) = &details.store_note {
        saved = format!("{saved} ({note})");
    }
    lines.push(format!("{:<24} {saved}", "password saved"));
    lines
}

/// The default build's answer: it cannot say, and it says so.
#[cfg(not(feature = "trust"))]
fn the_key_and_the_password(
    _ctx: &Ctx,
    _alias: &str,
    _config: &emuterra_session::hosts::ConfigInHand<'_>,
) -> Vec<String> {
    vec![
        "key                   not shown: this build has no SSH stack\n\
         password saved        not shown: this build has no credential store\n\
         build with --features emuterra-cli/trust to see them"
            .to_string(),
    ]
}

/// The key in use, and whether a password is saved — as JSON.
#[cfg(feature = "trust")]
fn the_key_in_json(
    ctx: &Ctx,
    alias: &str,
    config: &emuterra_session::hosts::ConfigInHand<'_>,
) -> serde_json::Value {
    let bookmarks = ctx
        .bookmarks_path
        .clone()
        .unwrap_or_else(|| emuterra_session::paths::Paths::resolve().bookmarks_file());
    let selected = crate::store::selected(
        ctx,
        std::sync::Arc::new(crate::store::TtyUnlocker::from_stdin()),
    );
    // The same **one** reading as the text display: the `--json` half of `show`
    // is the same command, and a profile that parses twice in one display and
    // three times in the other is two answers to one question.
    key_and_password_json_with(alias, config, &bookmarks, selected.store.as_ref())
}

/// The key in use, and whether a password is saved — as JSON.
///
/// The store is an **argument** for the reason
/// [`key_and_password_lines`]'s is.
#[cfg(feature = "trust")]
pub fn key_and_password_json(
    alias: &str,
    ssh_config: &std::path::Path,
    bookmarks: &std::path::Path,
    store: &dyn emuterra_secrets::SecretStore,
) -> serde_json::Value {
    let (parsed, opts) = crate::load_ssh_config(ssh_config);
    let report = parsed.scan_all(&opts);
    let config = emuterra_session::hosts::ConfigInHand {
        path: ssh_config,
        parsed: &parsed,
        opts: &opts,
        report: &report,
    };
    key_and_password_json_with(alias, &config, bookmarks, store)
}

/// The same value, from the config **the caller has already parsed** — see
/// [`key_and_password_lines_with`].
#[cfg(feature = "trust")]
pub fn key_and_password_json_with(
    alias: &str,
    config: &emuterra_session::hosts::ConfigInHand<'_>,
    bookmarks: &std::path::Path,
    store: &dyn emuterra_secrets::SecretStore,
) -> serde_json::Value {
    use emuterra_core::host_details::host_details_with;

    match host_details_with(alias, config, bookmarks, store, None) {
        Ok(details) => serde_json::json!({
            "identities": details.identities.iter().map(|i| serde_json::json!({
                "path": i.path.display().to_string(),
                "algorithm": i.algorithm,
                "fingerprint_sha256": i.fingerprint_sha256,
                "note": i.note,
                "in_agent": i.in_agent,
            })).collect::<Vec<_>>(),
            "password_saved": details.password_saved,
        }),
        Err(e) => serde_json::json!({ "error": e.to_string() }),
    }
}

/// The default build's answer: it cannot say, and it says so.
#[cfg(not(feature = "trust"))]
fn the_key_in_json(
    _ctx: &Ctx,
    _alias: &str,
    _config: &emuterra_session::hosts::ConfigInHand<'_>,
) -> serde_json::Value {
    serde_json::Value::Null
}

/// The effective **syntax highlighting definition** for `alias`, and the layer
/// it came from.
///
/// * the **bookmark's** own `syntax` — the most specific, and it names a host;
/// * the **settings'** `terminal.syntax` — and only when the file actually
///   holds the key, because a `Settings` holds every key of the schema and
///   cannot tell "the file says so" from "the default is in force";
/// * the **schema's** default.
///
/// The **runtime** layer is not here: it is a pane's own choice, made in the
/// window with the right-click submenu and never written down.
fn the_effective_syntax(ctx: &Ctx, alias: &str) -> (String, SyntaxSource) {
    let bookmark = ctx.bookmarks_path.as_ref().and_then(|path| {
        let store = emuterra_session::bookmarks::BookmarkStore::new(path.clone());
        let loaded = store.load().ok()?;
        loaded
            .into_iter()
            .find(|b| b.name == alias)
            .and_then(|b| b.syntax().map(str::to_string))
    });
    let settings = ctx
        .settings_path
        .as_ref()
        .and_then(|path| emuterra_session::settings::file_string(path, "terminal.syntax"));
    effective_syntax(settings.as_deref(), bookmark.as_deref())
}
